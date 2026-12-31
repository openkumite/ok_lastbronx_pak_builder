//! A fighter of this game in a match with those of others. The one they face is known here only by what a `View` says
//! of them, which the second player of the fight, a shadow, stands for.
use super::*;
use crate::moves::{Blow, PARRY};
use crate::{Catalog, Pick, view};
use anyhow::{Context, Result, anyhow, ensure};
use glam::{Mat3, Mat4, Quat};
use kumite_assets::console::formats::gltf_model::ModelData;
use ok_pak_common::input::Pad;
use ok_pak_common::rig::{Joint, Rig};
use ok_pak_common::versus::{Attack, Contact, Grab, Impulse, Level, Phase, Sweep, View};

/// Basis points of health for one of this game's.
const POINT: f32 = 10000. / HEALTH as f32;
/// Model joints before the weapons.
const BODY: usize = 15;
const HEAD: usize = 1;
const PELVIS: usize = 8;
/// How far a neck turns, and the share of it in a tick.
const NECK: f32 = 1.2;
const TURNS: f32 = 0.12;

struct Data {
    code: String,
    voices: u32,
    model: Arc<ModelData>,
    rig: Rig,
    /// From the world to a joint of the rig, which has no scale.
    inverse_bind: Vec<Mat4>,
    /// Where the face looks in the head's joint, as they stand.
    face: Vec3,
    /// Hip height as they stand, in stage units.
    hips: f32,
}

/// A sound of this game's and how loud it is.
pub type Call = (String, f32);

#[derive(Clone)]
pub struct Guest {
    data: Arc<Data>,
    /// The guest, and the shadow of whom they face.
    fight: Fight,
    health: i32,
    /// Of the one in a throw.
    victim: i32,
    floor: f32,
    previous: Vec<Ball>,
    /// The head of whom they face, and how far the own one is on its way to them.
    seen: Option<Vec3>,
    look: f32,
    /// Ticks until a blow lets go.
    stun: u32,
    /// They want to throw. Not yet known whether the other lets them.
    asked: bool,
    /// The pounce comes down, and whether it met the other.
    stomp: Option<bool>,
    /// An entrance, a victory or a defeat goes on by itself.
    shows: bool,
    cpu: bool,
    calls: Vec<Call>,
}

fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}
/// Guard, punch and kick, in the order of the other games with three buttons. The fourth is this game's own.
fn read(p: Pad) -> u16 {
    [(p.up, UP), (p.down, DOWN), (p.left, LEFT), (p.right, RIGHT)]
        .into_iter()
        .chain([(1, 4), (2, 1), (4, 2), (8, 8)].map(|(bit, own)| (p.buttons & bit != 0, own)))
        .fold(0, |all, (on, bit)| if on { all | bit } else { all })
}

/// The disc's joints lie along one line. This is the same person upright, looking along +X, with arms and legs
/// hanging: a limb is along its own +X.
fn rest(model: &ModelData) -> Result<Vec<Mat4>> {
    let hang = Mat3::from_cols(Vec3::NEG_Y, Vec3::X, Vec3::Z);
    let up = Mat3::from_cols(Vec3::Y, Vec3::NEG_X, Vec3::Z);
    let at = |i: usize| model.inverse_bind[i].inverse().w_axis.truncate();
    let mut out: Vec<Mat4> = vec![];
    for i in 0..model.joints.len() {
        let turn = match i {
            0 => up,
            // Its crown is along -Z and its face along +X.
            HEAD => Mat3::from_cols(Vec3::X, Vec3::Z, Vec3::NEG_Y),
            11 | 14 => Mat3::IDENTITY,
            _ => hang,
        };
        let from = parent(model, i);
        ensure!(from.is_none_or(|p| p < i), "joints out of order");
        let place = from.map_or(Vec3::ZERO, |p| out[p].transform_point3(at(i) - at(p)));
        out.push(Mat4::from_rotation_translation(Quat::from_mat3(&turn), place));
    }
    // Metres, like everything outside the model.
    Ok(out.into_iter().map(|m| Mat4::from_translation(m.w_axis.truncate() * (UNIT - 1.)) * m).collect())
}
fn parent(model: &ModelData, i: usize) -> Option<usize> {
    let slot = |n: usize| model.joints.iter().position(|&j| j == n);
    // The hips are where the chest begins, and both hang on a node that is no joint.
    model.nodes[model.joints[i]].parent.and_then(slot).or((i == PELVIS).then_some(0))
}

impl Guest {
    /// The guest and the model to draw, from the files of this game's pak.
    pub fn load(read: &dyn Fn(&str) -> Result<Vec<u8>>, pick: Pick) -> Result<(Self, ModelData)> {
        let catalog = Catalog::parse(&read("assets/manifest.json")?)?;
        let fighter = catalog.fighters.get(pick.id).context("No such fighter")?;
        let file = &fighter.models.get(pick.costume).context("No such costume")?.file;
        let model = ModelData::from_glb(&read(file)?).map_err(|e| anyhow!("{file}: {e}"))?;
        ensure!(model.joints.len() > BODY, "{file} lacks joints");
        let mut bare = model.clone();
        (bare.vertices, bare.images, bare.indices, bare.prims) = (vec![], vec![], vec![], vec![]);
        let bare = Arc::new(bare);
        let style = catalog.combat[pick.id].clone();
        let body = view::body(bare.clone(), &style.spheres);
        let mut fight = Fight::new(Mode::Versus, [pick.id; 2], vec![style.clone(); 2], vec![body.clone(), body]);
        (fight.radius, fight.phase) = (f32::INFINITY, super::Phase::Play);

        use Joint::*;
        // (A is the side on their right)
        let kind =
            [Chest, Head, ArmL, ElbowL, HandL, ArmR, ElbowR, HandR, Hips, ThighL, KneeL, FootL, ThighR, KneeR, FootR];
        let mut bind = rest(&bare)?;
        let scale = |k: f32| Mat4::from_scale(Vec3::splat(k));
        let inverse_bind = bare.inverse_bind.iter().map(|m| scale(UNIT) * *m).collect();
        let parents = (0..bind.len()).map(|i| match i {
            0 => Some(PELVIS),
            PELVIS => None,
            _ => parent(&bare, i),
        });
        let parents: Vec<_> = parents.collect();
        let kinds = (0..bind.len()).map(|i| kind.get(i).copied()).collect();
        let rig = Rig::new(bind.clone(), parents.clone(), kinds, 1., None);
        let voices =
            (1..=3).take_while(|n| read(&format!("assets/voices/SR_{}W{n}.wav", fighter.code)).is_ok()).count();
        let mut data = Data {
            code: fighter.code.clone(),
            voices: voices as u32,
            model: bare,
            rig,
            inverse_bind,
            face: Vec3::NEG_Y,
            hips: style.action(act::IDLE).height(0.),
        };
        let clip = |d: &Data, p: &Player| d.joints(p, &style, None, Vec2::X);
        let stands = clip(&data, &fight.players[0]);
        // Weapons are in the hands as they stand, and the face looks at one as tall two metres away.
        for i in BODY..bind.len() {
            if let Some(on) = parents[i] {
                bind[i] = bind[on] * (stands[on].inverse() * stands[i]);
            }
        }
        data.face = stands[HEAD].to_scale_rotation_translation().1.inverse() * Vec3::X;
        let kinds = (0..bind.len()).map(|i| kind.get(i).copied()).collect();
        data.rig = Rig::new(bind, parents, kinds, 1., None);
        let mut guest = Self {
            data: Arc::new(data),
            fight,
            health: 10000,
            victim: 10000,
            floor: 0.,
            previous: vec![],
            seen: None,
            look: 0.,
            stun: 0,
            asked: false,
            stomp: None,
            shows: false,
            cpu: false,
            calls: vec![],
        };
        guest.reset(Vec3::ZERO, Vec3::X);
        Ok((guest, model))
    }

    pub fn rig(&self) -> Rig {
        self.data.rig.clone()
    }
    pub fn inverse_bind(&self) -> &[Mat4] {
        &self.data.inverse_bind
    }
    fn me(&self) -> &Player {
        &self.fight.players[0]
    }
    fn style(&self) -> &Style {
        &self.fight.styles[0]
    }
    pub fn position(&self) -> Vec3 {
        view::world(self.me().pos, self.floor)
    }
    fn forward(&self) -> Vec3 {
        view::world(self.me().facing(self.fight.axis()), 0.)
    }
    pub fn motion(&self) -> String {
        match self.fight.throw_pose(0) {
            Some((clip, ..)) => format!("bronx_{clip}"),
            None => format!("bronx_{:03}", self.me().motion(self.style()).0.clip),
        }
    }
    pub fn checksum(&self) -> u64 {
        u64::from(self.fight.hash()) << 32 | self.health as u64
    }
    pub fn set_cpu(&mut self, on: bool) {
        self.cpu = on;
    }
    /// They stand and may do as they please.
    pub fn free(&self) -> bool {
        self.health > 0 && self.stun == 0 && matches!(self.me().action, Action::Stance(_))
    }
    pub fn shift(&mut self, d: Vec3) {
        self.fight.players[0].pos += flat(d);
        for g in &mut self.fight.grapples {
            g.shift(flat(d));
        }
        self.floor += d.y;
    }
    pub fn set_floor(&mut self, y: f32) {
        self.floor = y;
    }

    fn stand(&mut self, at: Vec3, forward: Vec3) {
        let ahead = flat(forward).normalize_or(Vec2::X);
        for (p, pos) in self.fight.players.iter_mut().zip([flat(at), flat(at) + ahead * 2.]) {
            *p = Player { hp: p.hp, ..Player::new(p.fighter, pos, p.foe) };
        }
        self.fight.grapples.clear();
        self.fight.impact = None;
        self.fight.previous = [0; 4];
        self.floor = at.y;
        self.previous.clear();
        self.calls.clear();
        (self.stun, self.asked, self.stomp, self.shows) = (0, false, None, false);
    }
    pub fn pose(&mut self, at: Vec3, forward: Vec3) {
        self.stand(at, forward);
    }
    /// Plays one of the poses the disc has for before and after a fight. How long it takes, in ticks.
    fn show(&mut self, id: u8) -> u32 {
        self.fight.players[0].set(Action::Attack(id));
        self.fight.players[0].locked = self.fight.axis();
        (self.shows, self.look) = (true, 0.);
        self.style().get(id).frames.into()
    }
    pub fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.stand(at, forward);
        self.show(self.style().id(act::ENTRANCE))
    }
    pub fn win(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.stand(at, forward);
        // The disc does not say which of the three it is: by the time of the fight. Their words are among their sounds,
        // which data converted before 0.5 has not.
        let n = self.fight.ticks % 3;
        if self.data.voices > 0 && self.style().action(act::VICTORY + n as u8).cues.is_empty() {
            self.calls.push((format!("voices/SR_{}W{}", self.data.code, n % self.data.voices + 1), 0.94));
        }
        self.show(self.style().id(act::VICTORY + n as u8)) + 60
    }
    /// The time is up, and the other has more health.
    pub fn defeat(&mut self) -> u32 {
        self.stand(self.position(), self.forward());
        self.show(self.style().id(act::DEFEAT))
    }

    pub fn reset(&mut self, at: Vec3, other: Vec3) {
        self.health = 10000;
        self.fight.players.iter_mut().for_each(|p| p.hp = HEALTH);
        (self.fight.ticks, self.fight.quiet, self.look) = (0, 0, 0.);
        // Two of them in one match do not think alike.
        self.fight.seed = 9029 ^ (at.x * 1000.) as i32 as u32;
        (self.fight.think, self.fight.cpu) = ([0; 4], [0; 4]);
        self.stand(at, other - at);
    }

    /// Joint frames in the world: of the guest, or of the shadow while they throw it.
    fn joints(&self, i: usize) -> Vec<Mat4> {
        let f = &self.fight;
        let mut out = self.data.joints(&f.players[i], &f.styles[0], f.throw_pose(i), f.toward(i));
        for m in &mut out {
            m.w_axis.y += self.floor;
        }
        if let Some(seen) = self.seen.filter(|_| i == 0 && self.look > 0.) {
            let head = out[HEAD];
            let turn = head.to_scale_rotation_translation().1;
            let to = (seen - head.w_axis.truncate()).normalize_or(self.forward());
            let around = Quat::from_rotation_arc((turn * self.data.face).normalize(), to);
            let (axis, angle) = around.to_axis_angle();
            let around = Quat::from_axis_angle(axis, angle.min(NECK) * self.look);
            out[HEAD] = Mat4::from_rotation_translation(around * turn, head.w_axis.truncate());
        }
        out
    }
    pub fn matrices(&self) -> Vec<Mat4> {
        self.joints(0)
    }
    pub fn partner_pose(&self) -> Vec<Mat4> {
        self.joints(1)
    }

    /// Makes no sound, for whoever does not step now.
    pub fn hush(&mut self) {
        self.calls.clear();
    }
    pub fn calls(&self) -> &[Call] {
        &self.calls
    }
    /// Where the last blow of theirs landed.
    pub fn impact(&self) -> Option<Impact> {
        self.fight.impact.map(|i| Impact { point: i.point + Vec3::Y * self.floor, ..i })
    }

    /// The shadow does as the other does.
    fn watch(&mut self, other: &View, axis: Vec3) {
        let me = &mut self.fight.players[0];
        let to = flat(other.position) - me.pos;
        match to.dot(flat(axis)) {
            x if x > 0.05 => me.forward = RIGHT,
            x if x < -0.05 => me.forward = LEFT,
            _ => {}
        }
        self.seen = other.head;
        let s = &mut self.fight.players[1];
        s.pos = flat(other.position);
        s.hp = (other.health as f32 / POINT).ceil().clamp(0., HEALTH.into()) as u8;
        s.action = match (other.crouch, other.guard) {
            _ if other.down => Action::Lie,
            _ if other.air => Action::Fall(0x2c),
            _ if other.attacking => Action::Attack(0),
            (true, true) => Action::Stance(act::LOW_GUARD),
            (true, false) => Action::Stance(act::CROUCH),
            (false, true) => Action::Stance(act::GUARD),
            _ => Action::Stance(act::IDLE),
        };
        s.duck = if other.crouch { 20 } else { 0 };
    }

    pub fn step(&mut self, pad: Pad, other: &View, axis: Vec3, phase: Phase) {
        self.previous = self.balls();
        self.calls.clear();
        self.wane();
        self.watch(other, axis);
        // Whoever was thrown is on their own again.
        self.fight.grapples.clear();
        let miss = std::mem::take(&mut self.asked);
        let landed = self.stomp.take();
        let fights = phase == Phase::Fight && self.health > 0;
        if fights {
            self.fight.ticks += 1;
            let after = if miss {
                Some(self.style().id(act::MISSED_THROW))
            } else {
                landed.and_then(|hit| Some(self.style().action(act::POUNCE).pounce.as_ref()?.moves[usize::from(!hit)]))
            };
            if let Some(id) = after {
                self.fight.players[0].set(Action::Attack(id));
            }
        }
        let bits = match () {
            _ if !fights || self.stun > 0 => 0,
            _ if self.cpu => self.fight.ai(0),
            _ => read(pad),
        };
        if self.shows && self.linger() {
            return;
        }
        let f = &mut self.fight;
        f.players[0].listen(bits, bits & !f.previous[0]);
        let held = std::mem::replace(&mut f.previous[0], bits);
        f.busy = [false, true, true, true];
        f.advance([held, 0, 0, 0]);
        f.busy = [false; 4];
        self.asked = !f.grapples.is_empty();
        self.recover();
        let p = self.me();
        let (m, frame, _) = p.motion(self.style());
        let stomp = (p.action == Action::Pounce && frame >= m.last()).then_some(false);
        let looks = matches!(p.action, Action::Stance(_)) && !self.shows;
        self.stomp = stomp;
        self.look = (self.look + if looks { TURNS } else { -TURNS }).clamp(0., 1.);
        self.calls.extend(self.fight.heard(0));
    }
    fn wane(&mut self) {
        if let Some(i) = &mut self.fight.impact {
            i.age += 1;
        }
        self.fight.impact = self.fight.impact.filter(|i| i.age < 12);
    }
    /// The blow of another game holds as long as that game says.
    fn recover(&mut self) {
        let p = &mut self.fight.players[0];
        self.stun = self.stun.saturating_sub(1);
        if self.stun == 0 && matches!(p.action, Action::Hit(_)) {
            p.set(Action::Stance(act::IDLE));
        }
    }
    /// At the end of a pose: whether they stay in it.
    fn linger(&mut self) -> bool {
        let Action::Attack(id) = self.me().action else {
            self.shows = false;
            return false;
        };
        let style = self.fight.styles[0].clone();
        if self.me().frame < style.get(id).frames {
            return false;
        }
        if id == style.id(act::ENTRANCE) {
            self.shows = false;
            return false;
        }
        // The loop itself has none behind it, and begins again.
        let looped = !style.actions.contains(&id);
        if let Some(next) = if looped { Some(id) } else { style.hold(id) } {
            let p = &mut self.fight.players[0];
            let locked = p.locked;
            p.set(Action::Attack(next));
            p.locked = locked;
        }
        true
    }

    /// The collision spheres of the guest, in the world.
    fn balls(&self) -> Vec<Ball> {
        let (f, p) = (&self.fight, self.me());
        let (m, frame, _) = p.motion(&f.styles[0]);
        let mut all = (f.bodies[0])(p.pos, p.facing(f.axis()), m, frame, p.height(&f.styles[0]));
        all.iter_mut().for_each(|b| b.at.y += self.floor);
        all
    }
    fn sweeps(&self, now: &[Ball], wanted: impl Fn(u32) -> bool) -> Vec<Sweep> {
        let old = |i: usize| self.previous.get(i).map_or(now[i].at, |b| b.at);
        let all = now.iter().enumerate().filter(|(_, b)| wanted(b.joint.into()));
        all.map(|(i, b)| Sweep { from: old(i), to: b.at, radius: b.r }).collect()
    }
    /// Weapons are hit and get in the way as the body does, except during an attack that does not use them.
    fn solid(&self) -> Vec<Sweep> {
        let bare = self.me().attack().is_some_and(|(id, _)| {
            let hits = &self.style().get(id).hits;
            self.shows || !hits.is_empty() && hits.iter().all(|h| h.parts >> BODY == 0)
        });
        self.sweeps(&self.balls(), |j| (j as usize) < BODY || !bare)
    }
    /// What others bump into. Who comes down on somebody does not push them off.
    pub fn body(&self) -> Vec<Sweep> {
        if self.me().action == Action::Pounce {
            return vec![];
        }
        self.solid().into_iter().map(|s| Sweep { from: s.to, ..s }).collect()
    }

    /// The blow that lands now, and the one that is on its way with the ticks until then.
    fn blow(&self) -> (Option<usize>, Option<(usize, u32)>) {
        let p = self.me();
        let Some((id, frame)) = p.attack().filter(|_| !self.shows) else { return (None, None) };
        let hits = &self.style().get(id).hits;
        let fresh = |n: &usize| p.struck & 1 << (n + 4) == 0;
        let live = (0..hits.len()).find(|&n| frame > hits[n].start && frame <= hits[n].start + hits[n].active);
        let next = (0..hits.len()).find(|&n| frame <= hits[n].start);
        (live.filter(fresh), next.filter(|_| live.is_none()).map(|n| (n, u32::from(hits[n].start + 1 - frame))))
    }
    fn attack(&self, n: usize, volumes: Vec<Sweep>) -> Option<Attack> {
        let (id, _) = self.me().attack()?;
        let m = self.style().get(id);
        let blow = m.hits.get(n)?;
        let (full, level) = (f32::from(blow.damage), usize::from(blow.level));
        // How they take it: the push off, and for a launch the turn, the rise and the flight.
        let taken = |how: usize| match blow.reaction(m.flags, false, false, false) {
            Reaction::Stagger(r) => (self.style().action(r).frames, None, KNOCK * full, 0.),
            Reaction::Fall(_) => {
                let [along, up] = SPEED[(m.flags >> 18 & 7) as usize][how];
                let rise = full.sqrt() * up;
                let wide = if m.flags >> 21 & 15 >= 6 { 3. } else { 1. };
                let far = full * along * 25. / 6. * UNIT * 2. * rise / GRAVITY;
                (0, Some(rise * rise / (2. * GRAVITY) / self.data.hips), KNOCK * full + far, TURN[level] * wide)
            }
        };
        let (stun, rise, far, turn) = taken(0);
        let counter = taken(1);
        let way = |travel: f32| Impulse { speed: RELEASE, travel };
        let points = |v: u16| (f32::from(v) * POINT).round() as i32;
        let arms = blow.parts >> BODY != 0;
        Some(Attack {
            name: self.motion(),
            level: match () {
                _ if blow.low() => Level::Low,
                _ if blow.high() => Level::High,
                _ => Level::Mid,
            },
            damage: points(blow.damage.into()),
            native_damage: blow.damage.into(),
            impulses: Some([way(far), way(counter.2), way(KNOCK * full)]),
            turn: Some([turn.to_radians(), counter.3.to_radians(), 0.]),
            limb: blow.parts,
            kick: Some(!arms && blow.parts & 0x7e00 != 0),
            stun: stun.into(),
            knockdown: rise.is_some(),
            counter_knockdown: rise.is_some(),
            rise,
            counter_stun: stun.into(),
            guard_stun: guard_stun(blow.damage).into(),
            counter_damage: points(u16::from(blow.damage) * 3 / 2),
            unblockable: false,
            volumes,
        })
    }
    /// The end of a pounce, if the other still lies underneath.
    fn stomps(&self) -> Option<Attack> {
        self.stomp.filter(|hit| !hit)?;
        let under = self.fight.players[1].pos;
        if self.me().pos.distance(under) > STOMP {
            return None;
        }
        let damage = self.style().action(act::POUNCE).pounce.as_ref()?.damage;
        let at = view::world(under, self.floor);
        let points = (f32::from(damage) * POINT).round() as i32;
        Some(Attack {
            name: self.motion(),
            level: Level::Ground,
            damage: points,
            native_damage: damage.into(),
            impulses: Some([Impulse { speed: RELEASE, travel: KNOCK * f32::from(damage) }; 3]),
            turn: None,
            limb: 0,
            kick: Some(true),
            stun: self.style().action(act::STOMPED).frames.into(),
            knockdown: true,
            counter_knockdown: true,
            rise: Some(0.),
            counter_stun: 0,
            guard_stun: 0,
            counter_damage: points,
            unblockable: true,
            volumes: vec![Sweep { from: at, to: at, radius: 1. }],
        })
    }

    pub fn view(&self) -> View {
        let (p, balls) = (self.me(), self.balls());
        let (live, next) = self.blow();
        let parts = |n: usize| p.attack().map_or(0, |(id, _)| self.style().get(id).hits[n].parts);
        let live = live.and_then(|n| self.attack(n, self.sweeps(&balls, |j| parts(n) >> j & 1 != 0)));
        // A pounce still reaches who begins to get up.
        let rises = p.action == Action::Wake && p.frame < 5;
        View {
            position: self.position(),
            forward: self.forward(),
            health: self.health,
            crouch: p.crouched(),
            guard: p.blocks(false) || p.blocks(true) && p.crouched(),
            down: self.health == 0 || p.down() || rises,
            air: p.airborne() || p.action == Action::Pounce && p.height(self.style()).is_some(),
            attacking: p.attack().is_some() && !self.shows || p.action == Action::Pounce,
            invulnerable: p.action == Action::Wake && !rises || !self.fight.grapples.is_empty() && !self.asked,
            head: Some(self.matrices()[HEAD].w_axis.truncate()),
            hurt: self.solid(),
            attack: live.or_else(|| self.stomps()),
            windup: next.and_then(|(n, ticks)| Some((self.attack(n, vec![])?, ticks))),
        }
    }

    pub fn connected(&mut self, h: &Contact) {
        self.fight.impact = Some(Impact { point: h.point - Vec3::Y * self.floor, blocked: h.blocked, age: 0 });
        self.calls.push((if h.blocked { PARRY } else { thud(h.attack.native_damage.max(0) as u16) }.into(), 0.88));
        if self.stomp.is_some() {
            self.stomp = Some(true);
        } else if let (Some(n), _) = self.blow() {
            let p = &mut self.fight.players[0];
            p.struck |= 1 << (n + 4);
        }
    }

    pub fn hit(&mut self, h: &Contact, source: &View) {
        let ahead = (self.me().pos - flat(source.position)).normalize_or(-self.fight.axis());
        let level = match h.attack.level {
            Level::High => 8,
            Level::Mid => 3,
            _ => 0,
        };
        self.shows = false;
        let p = &mut self.fight.players[0];
        p.press = None;
        if h.blocked {
            let low = p.blocks(true);
            let level = if low { 0 } else { level.max(3) };
            p.set(Action::Block(BLOCK[level], h.attack.guard_stun.clamp(3, 30) as u16));
            p.duck = if low { 20 } else { 0 };
            return;
        }
        self.health = (self.health - h.attack.damage).max(0);
        let last = self.health == 0;
        p.hp = (self.health as f32 / POINT).ceil() as u8;
        if h.attack.level == Level::Ground {
            p.set(Action::Down(act::STOMPED));
            p.frame = 0;
            return;
        }
        let up = h.attack.rise.is_some_and(|r| r > 0.3);
        // What this game does with such a blow: a launch high, or a fall.
        let flags = if h.attack.knockdown { 0x0800_0000 } else { 0 } | if up { 0 } else { 2 << 18 };
        let damage = (h.attack.damage as f32 / POINT).clamp(1., 60.);
        let blow = Blow { start: 0, active: 0, level: level as u8, parts: 0, damage: damage.min(29.) as u8 };
        let was = *p;
        match blow.reaction(flags, was.crouched(), was.airborne(), last) {
            Reaction::Stagger(r) => {
                p.set(Action::Hit(r));
                self.stun = h.attack.stun.clamp(7, 75);
            }
            Reaction::Fall(r) => {
                let style = &self.fight.styles[0];
                let (m, frame, _) = was.motion(style);
                p.y = was.height(style).map_or(m.height(frame), |y| y / UNIT);
                p.launch(r, ahead, blow.level, damage, flags, if was.airborne() { 3 } else { 0 });
                self.stun = 0;
            }
        }
        p.frame = 0;
    }

    /// Goes on by themselves, after another game had them.
    pub fn release(&mut self, v: &View) {
        self.health = v.health;
        self.stand(v.position, v.forward);
        let p = &mut self.fight.players[0];
        p.hp = (v.health as f32 / POINT).ceil().clamp(0., HEALTH.into()) as u8;
        if v.health <= 0 || v.down {
            p.set(Action::Lie);
        }
    }

    pub fn grab(&self, other: &View) -> Option<Grab> {
        let at = other.hurt.first()?.to;
        self.asked.then(|| Grab {
            name: "bronx_throw".into(),
            low: self.fight.players[1].crouched(),
            volumes: vec![Sweep { from: at, to: at, radius: 0.3 }],
        })
    }
    pub fn begin_grab(&mut self, other: &View) {
        (self.asked, self.look) = (false, 0.);
        self.victim = other.health;
    }
    /// True when it is over: the other lies.
    pub fn step_grab(&mut self) -> bool {
        self.calls.clear();
        self.wane();
        let last = self.fight.grapples.clone();
        // Count what this tick takes.
        self.fight.players[1].hp = HEALTH;
        if let Event::Hit(sound) = self.fight.throw() {
            let taken = f32::from(HEALTH - self.fight.players[1].hp);
            self.victim = (self.victim - (taken * POINT).round() as i32).max(0);
            if !sound.is_empty() {
                self.calls.push((sound.into(), 0.88));
            }
        }
        self.calls.extend(self.fight.heard(0));
        let over = self.fight.grapples.is_empty();
        if over {
            // They stay as the throw left them until each goes on.
            self.fight.grapples = last;
        }
        over
    }
    pub fn victim(&self) -> View {
        let pose = self.partner_pose();
        let at = |n: usize| pose[n].w_axis.truncate();
        let down = self.fight.landed();
        let toward = view::world(self.fight.toward(1), 0.);
        // Who lies has their feet ahead of them, whichever way the motion lays them.
        let along = (at(PELVIS) - at(HEAD)).with_y(0.);
        View {
            health: self.victim,
            position: at(PELVIS).with_y(self.floor),
            forward: if down { along.normalize_or(toward) } else { toward },
            down,
            head: Some(at(HEAD)),
            ..View::default()
        }
    }
}

impl Data {
    /// Joint frames on a floor of height 0.
    fn joints(&self, p: &Player, style: &Style, thrown: Option<(&str, Vec2, usize)>, toward: Vec2) -> Vec<Mat4> {
        let bones = if let Some((clip, facing, frame)) = thrown {
            view::bones(&self.model, p.pos, facing, clip, None, |_| frame as f32)
        } else {
            let (m, frame, _) = p.motion(style);
            let clip = format!("BAS_{:03}", m.clip);
            view::bones(&self.model, p.pos, p.facing(toward), &clip, p.height(style), |last| frame.min(last))
        };
        // Clips were checked at load.
        let bones = bones.unwrap_or_else(|_| vec![Mat4::IDENTITY; self.model.joints.len()]);
        bones.iter().zip(&self.inverse_bind).map(|(m, b)| *m * b.inverse()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ok_pak_common::versus::{body_overlap, contacts};
    use std::{cell::RefCell, fs::File, io::BufReader};

    fn step(g: &mut [Guest; 2], pads: [Pad; 2]) {
        let seen = [g[0].view(), g[1].view()];
        for i in 0..2 {
            g[i].step(pads[i], &seen[1 - i], Vec3::X, Phase::Fight);
        }
        let seen = [g[0].view(), g[1].view()];
        for h in contacts([&seen[0], &seen[1]]) {
            g[h.attacker].connected(&h);
            g[1 - h.attacker].hit(&h, &seen[h.attacker]);
        }
        let by = Vec3::X * body_overlap(&g[0].body(), &g[1].body(), Vec3::X) / 2.;
        g[0].shift(-by);
        g[1].shift(by);
    }

    /// Everybody of the disc stands, strikes, throws, stomps, enters, wins and loses among others.
    #[test]
    fn everybody_fights_as_a_guest() -> Result<()> {
        let Some(path) = std::env::var_os("OK_LASTBRONX_PAK") else { return Ok(()) };
        let pak = RefCell::new(kumite_pak::Pak::open(BufReader::new(File::open(path)?))?);
        let read = |name: &str| -> Result<Vec<u8>> {
            let mut pak = pak.borrow_mut();
            let size = pak.size(name).with_context(|| name.to_string())?;
            pak.read_part(name, 0, size as _).with_context(|| name.to_string())
        };
        for (id, costume) in (0..9).flat_map(|id| (0..3).map(move |c| (id, c))) {
            let who = format!("{} {costume}", crate::NAMES[id]);
            let me = Guest::load(&read, Pick { id, costume })?.0;
            let foe = me.clone();
            let mut g = [me, foe];
            let place = |g: &mut [Guest; 2], apart: f32| {
                let at = [Vec3::X * -apart / 2., Vec3::X * apart / 2.];
                (0..2).for_each(|i| g[i].reset(at[i], at[1 - i]));
            };
            let rig = g[0].rig();
            let bone = |j| rig.bind[rig.slot(j).unwrap()].w_axis.truncate();
            let head = bone(Joint::Head) - bone(Joint::Hips);
            let foot = bone(Joint::FootL) - bone(Joint::Hips);
            assert!(head.y > 0.25 && foot.y < -1., "{who}: head {head}, foot {foot}");
            // As they stand it is the rest pose again, only bent.
            place(&mut g, 1.4);
            (0..40).for_each(|_| step(&mut g, [Pad::default(); 2]));
            let stands = g[0].matrices();
            let turn = |i: usize| (stands[i] * rig.bind[i].inverse()).to_scale_rotation_translation().1;
            for (joint, most) in [(Joint::Hips, 50f32), (Joint::Head, 50.), (Joint::FootL, 80.), (Joint::FootR, 80.)] {
                let i = rig.slot(joint).unwrap();
                let up = (turn(i) * Vec3::Y).angle_between(Vec3::Y).to_degrees();
                let front = turn(i) * Vec3::X;
                assert!(
                    up < most && front.x > if most > 60. { 0. } else { 0.3 },
                    "{who}: {joint:?} is {up} off, looks along {front}"
                );
            }
            let low = [11, 14].map(|i| stands[i].w_axis.y);
            assert!(low.iter().all(|y| (0.0..0.3).contains(y)), "{who}: feet at {low:?}");

            // Each button alone and crouched does at any distance what it does in a fight of this game's own.
            let mut other = 0;
            for (n, (buttons, down)) in [(2, false), (4, false), (2, true), (4, true)].into_iter().enumerate() {
                for (apart, guard) in (8..20).flat_map(|d| [(d as f32 / 10., false), (d as f32 / 10., true)]) {
                    place(&mut g, apart);
                    let mut own = g[0].fight.clone();
                    (own.radius, own.humans) = (9., 2);
                    (own.players[0], own.players[1]) = (*g[0].me(), *g[1].me());
                    own.players[1].foe = 0;
                    let duck = u16::from(down) * DOWN;
                    for t in 0..70 {
                        let p = Pad { buttons: if t == 20 { buttons } else { 0 }, down, ..Pad::default() };
                        let q = Pad { buttons: guard.into(), down: guard && down, ..Pad::default() };
                        step(&mut g, [p, q]);
                        let bits = if t == 20 { u16::from(buttons >> 1) } else { 0 } | duck;
                        own.tick(&crate::Input {
                            pads: [bits, if guard { 4 | duck } else { 0 }, 0, 0],
                            ..Default::default()
                        });
                    }
                    let harm = ((10000 - g[1].health) as f32 / POINT).round() as u8;
                    let native = HEALTH - own.players[1].hp;
                    if harm != native {
                        eprintln!("{who}: button {n} at {apart}, guard {guard}: {harm}, natively {native}");
                        other += 1;
                    }
                }
            }
            // (they part a tick later here, which the very edge of a reach shows)
            assert!(other < 6, "{who}: {other} of 96 blows differ");
            // A throw: the other sees it through and lies.
            place(&mut g, 0.9);
            let mut thrown = 0;
            for t in 0..400 {
                let pad = Pad { right: true, buttons: if t % 20 == 0 { 3 } else { 0 }, ..Pad::default() };
                if thrown == 0 {
                    step(&mut g, [pad, Pad::default()]);
                    let other = g[1].view();
                    if g[0].grab(&other).is_some_and(|grab| grab.touches(&other)) {
                        g[0].begin_grab(&other);
                        thrown = 1;
                    }
                } else if g[0].step_grab() {
                    break;
                } else {
                    thrown += 1;
                    assert!(g[0].partner_pose().iter().all(|m| m.is_finite()));
                }
            }
            let v = g[0].victim();
            assert!(thrown > 40 && v.health < 10000, "{who}: threw for {thrown}, {}", v.health);
            g[1].release(&v);
            let own = g[0].view();
            g[0].release(&own);
            eprintln!("{who}: threw for {thrown} ticks, took {}", 10000 - v.health);
            // They lie, and one comes down on them.
            place(&mut g, 1.6);
            for t in 0..90 {
                if t == 0 || t == 10 {
                    let lies = View {
                        position: Vec3::X * 0.8,
                        forward: Vec3::NEG_X,
                        health: 5000,
                        down: true,
                        ..View::default()
                    };
                    g[1].release(&lies);
                }
                step(&mut g, [Pad { up: t < 4, buttons: if t < 4 { 2 } else { 0 }, ..Pad::default() }, Pad::default()]);
            }
            assert!(g[1].health < 5000, "{who} missed who lies");
            for (what, mut frames) in [("enter", 0), ("win", 1), ("lose", 2)] {
                place(&mut g, 2.);
                frames = match frames {
                    0 => g[0].enter(Vec3::ZERO, Vec3::X),
                    1 => g[0].win(Vec3::ZERO, Vec3::X),
                    _ => g[0].defeat(),
                };
                assert!((20..900).contains(&frames), "{who}: {what} takes {frames}");
                let mut last = g[0].matrices();
                let mut jump = 0f32;
                for _ in 0..frames + 200 {
                    let other = g[1].view();
                    g[0].step(Pad::default(), &other, Vec3::X, Phase::Result);
                    let now = g[0].matrices();
                    jump =
                        now.iter().zip(&last).take(BODY).map(|(a, b)| a.w_axis.distance(b.w_axis)).fold(jump, f32::max);
                    last = now;
                }
                eprintln!("{who}: {what} {frames} ticks, jumps {jump:.2}, ends {:?}", g[0].me().action);
            }
            // Two computers go at it, and it is all the same again.
            let ends: Vec<_> = (0..2)
                .map(|_| {
                    place(&mut g, 2.);
                    g.iter_mut().for_each(|g| g.set_cpu(true));
                    (0..1200).for_each(|_| step(&mut g, [Pad::default(); 2]));
                    g.iter_mut().for_each(|g| g.set_cpu(false));
                    (g[0].checksum(), g[1].checksum())
                })
                .collect();
            assert_eq!(ends[0], ends[1], "{who}");
            eprintln!("{who}: computers left {} and {}", g[0].health, g[1].health);
        }
        Ok(())
    }
}

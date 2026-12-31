//! Synchronized close-range attacks. The two roots share a coordinate system
//! in which the receiving fighter starts at the origin looking along +X.
use crate::{
    fight::{Action, Event, Fight, Impact, Mode},
    moves::{Cue, UNIT, act, thud},
};
use glam::{Vec2, Vec3};
use serde::Deserialize;

const RANGE: f32 = 1.45;

#[derive(Clone, Deserialize)]
pub struct Pair {
    pub clips: [String; 2],
    pub paths: [Vec<[i32; 3]>; 2],
    /// Ticks on screen for both motions.
    pub frames: usize,
    /// Damage and its tick. Unused entries deal none.
    pub hits: Vec<[u16; 2]>,
    /// The attacker also ends up on the ground.
    pub down: bool,
    /// Sounds and their ticks.
    #[serde(default)]
    pub cues: Vec<Cue>,
}
impl Pair {
    pub fn valid(&self) -> bool {
        self.paths.iter().all(|p| (20..=360).contains(&p.len())) && (20..=800).contains(&self.frames)
    }
    /// Some attackers have a few frames of approach before the shared part starts.
    fn frame(&self, actor: usize, tick: usize) -> usize {
        let lead = self.paths[0].len().saturating_sub(self.paths[1].len());
        let frame = tick * self.paths[0].len() / self.frames;
        frame.saturating_sub(if actor == 1 { lead } else { 0 }).min(self.paths[actor].len() - 1)
    }
    fn position(&self, actor: usize, tick: usize) -> Vec2 {
        let [x, _, z] = self.paths[actor][self.frame(actor, tick)];
        Vec2::new(x as f32, z as f32) * (UNIT / 65536.)
    }
}

#[derive(Clone)]
pub struct Grapple {
    attacker: usize,
    victim: usize,
    code: u8,
    origin: Vec2,
    axis: Vec2,
    tick: usize,
}

impl Grapple {
    pub fn holds(&self, i: usize) -> bool {
        self.attacker == i || self.victim == i
    }
    pub fn shift(&mut self, by: Vec2) {
        self.origin += by;
    }
    pub fn camera_axis(&self) -> Vec2 {
        if self.attacker == 0 { -self.axis } else { self.axis }
    }
}

impl Fight {
    /// Try a throw command. Its top digit says whether it catches standing (1) or crouching (2) opponents.
    pub fn grab(&mut self, attacker: usize, id: u16) -> bool {
        let foe = self.players[attacker].foe;
        let victim = &self.players[foe];
        let stance = if victim.crouched() { 2 } else { 1 };
        if self.grapples.iter().any(|g| g.holds(attacker) || g.holds(foe))
            || victim.hp == 0
            || self.players[attacker].pos.distance(victim.pos) > RANGE
            || !matches!(victim.action, Action::Stance(_))
            || id >> 12 & stance == 0
        {
            return false;
        }
        let code = id as u8;
        let Some(pair) = self.styles[attacker].throws.get(&code) else { return false };
        let axis = self.between(foe, attacker);
        let mid = (self.players[attacker].pos + victim.pos) * 0.5;
        let origin = mid - axis.rotate(pair.position(0, 0)) * 0.5;
        self.grapples.push(Grapple { attacker, victim: foe, code, origin, axis, tick: 0 });
        true
    }

    fn pair(&self, g: &Grapple) -> Option<&Pair> {
        self.styles[g.attacker].throws.get(&g.code)
    }

    pub fn throw_pose(&self, i: usize) -> Option<(&str, Vec2, usize)> {
        let g = self.grapples.iter().find(|g| g.holds(i))?;
        let p = self.pair(g)?;
        let actor = usize::from(i != g.attacker);
        Some((&p.clips[actor], g.axis, p.frame(actor, g.tick)))
    }

    /// What the last tick has to hear of player `i`, and how loud.
    pub fn heard(&self, i: usize) -> Vec<(String, f32)> {
        let (p, style) = (&self.players[i], &self.styles[i]);
        let id = if p.action == Action::Pounce { Some((style.id(act::POUNCE), p.frame)) } else { p.attack() };
        let moves = id.into_iter().flat_map(|(id, tick)| style.heard(id, tick)).map(|(f, v)| (f.to_string(), v));
        let throw = self.grapples.iter().find(|g| g.attacker == i).and_then(|g| Some((self.pair(g)?, g.tick)));
        // (its tick is the next one already)
        let throws = throw.into_iter().flat_map(|(pair, tick)| {
            pair.cues.iter().filter(move |c| usize::from(c.0) + 1 == tick).map(|c| (c.1.clone(), 0.9))
        });
        moves.chain(throws).collect()
    }

    /// Whether the last blow of the first throw is done.
    pub fn landed(&self) -> bool {
        let hits = |g| Some(self.pair(g)?.hits.iter().filter(|h| h[0] > 0).map(|h| h[1].into()).max().unwrap_or(0));
        self.grapples.first().is_some_and(|g| hits(g).is_some_and(|last: usize| g.tick > last))
    }

    /// Advance the running throws.
    pub fn throw(&mut self) -> Event {
        let mut event = Event::None;
        for g in std::mem::take(&mut self.grapples) {
            if self.pull(&g, &mut event) {
                self.grapples.push(Grapple { tick: g.tick + 1, ..g });
            }
        }
        event
    }

    /// One tick of a throw. Returns whether it goes on.
    fn pull(&mut self, g: &Grapple, event: &mut Event) -> bool {
        let Some(pair) = self.pair(g) else { return false };
        let (attacker, victim, tick) = (g.attacker, g.victim, g.tick);
        let positions = [0, 1].map(|i| g.origin + g.axis.rotate(pair.position(i, tick)));
        let damage: u16 = pair.hits.iter().filter(|h| usize::from(h[1]) == tick).map(|h| h[0]).sum();
        let (over, down, silent) = (tick >= pair.frames, pair.down, !pair.cues.is_empty());
        // Shift the whole pair off the boundary without separating the hands.
        let mut offset = Vec2::ZERO;
        for point in positions {
            let at = point + offset;
            offset += at.clamp_length_max(self.radius) - at;
        }
        for (p, point) in [attacker, victim].into_iter().zip(positions) {
            self.players[p].reset_motion(point + offset);
        }
        if damage > 0 {
            let b = &mut self.players[victim];
            b.hp = b.hp.saturating_sub(damage as u8);
            if self.mode == Mode::Practice {
                b.hp = b.hp.max(1)
            }
            self.quiet = 0;
            self.impact = Some(Impact { point: Vec3::new(b.pos.x, 0.8, b.pos.y), blocked: false, age: 0 });
            // (a throw says itself what to hear)
            *event = Event::Hit(if silent { "" } else { thud(damage) });
        }
        if over {
            self.players[victim].set(Action::Lie);
            if down {
                self.players[attacker].set(Action::Lie);
            }
            self.settle();
        }
        !over
    }
}

//! 60 Hz matches of two to four fighters. Resolve everyone against the same positions so simultaneous attacks can
//! trade. Nothing here may depend on this computer: online, every player runs the same match from the same pads.
//! Timing follows traces of the original: a move starts two ticks after its button and lands on tick start + 1.
use crate::moves::{BLOCK, HISTORY, Move, Pounce, Reaction, SPEED, Style, TURN, UNIT, act, numpad, thud};
use glam::{Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::{Input, Key, button::*};
use std::sync::Arc;

mod guest;
pub use guest::Guest;

pub const CLOCK: u16 = 30 * 60;
pub const HEALTH: u8 = 144;
const READY: u16 = 80;
pub const RADIUS: f32 = 4.5;
const STUN: u16 = 40;
/// Knockback per point of damage, and the most that is released in a tick.
const KNOCK: f32 = 8.1 * UNIT;
const RELEASE: f32 = 30. * UNIT;
/// Fighters closer than this are pushed twice as hard.
const CROWDED: f32 = 176. * UNIT;
const CHORD: u8 = 2;
const BUFFER: u8 = 10;
const JUMP: u16 = 58;
const TAKEOFF: u16 = 6;
const LANDING: u16 = 36;
/// A jump attack asked for earlier waits for this tick of the jump.
const JUMP_ATTACK: u16 = 28;
const GRAVITY: f32 = 1.3;
/// Hip height at which a fall lands.
const FLOOR: f32 = 60.;
/// Ticks a pounce spends in the air.
const POUNCE: f32 = 27.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Arcade,
    Solo,
    Versus,
    Practice,
    Demo,
    /// The first two players against the other two.
    Teams,
    /// Everyone against everyone.
    Free,
}
impl Mode {
    pub fn group(self) -> bool {
        matches!(self, Self::Teams | Self::Free)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Standing, walking, dashing, crouching and guarding, by action index.
    Stance(u8),
    /// A jump, with the attack made during it and the tick it began.
    Air(u8, Option<(u8, u16)>),
    /// By move number.
    Attack(u8),
    Hit(u8),
    /// Reaction and how long it lasts.
    Block(u8, u16),
    /// Launched and in the air.
    Fall(u8),
    /// Landed, playing the rest of a fall, or stomped on.
    Down(u8),
    Pounce,
    Lie,
    Wake,
}

#[derive(Clone, Copy)]
struct Press {
    buttons: u8,
    age: u8,
}

#[derive(Clone, Copy)]
pub struct Player {
    pub fighter: usize,
    pub pos: Vec2,
    pub hp: u8,
    /// Health lost lately, drawn red while it drains.
    pub trail: u8,
    pub action: Action,
    /// Counts from 1.
    pub frame: u16,
    pub combo: u8,
    /// The opponent this fighter faces.
    pub foe: usize,
    /// The stick direction towards the foe on screen.
    forward: u16,
    chain: u16,
    locked: Vec2,
    press: Option<Press>,
    next: Option<u8>,
    /// Hits that already landed, three for each opponent.
    struck: u16,
    duck: u8,
    /// Ground velocity, upward speed and hip height of a fall, in stage units.
    drift: Vec2,
    rise: f32,
    y: f32,
    /// Hits taken since leaving the ground. Each one weakens the next.
    juggle: u8,
    /// Directions relative to the opponent, newest first.
    past: [u8; HISTORY],
}

impl Player {
    fn new(fighter: usize, pos: Vec2, foe: usize) -> Self {
        Self {
            fighter,
            pos,
            hp: HEALTH,
            trail: HEALTH,
            action: Action::Stance(act::IDLE),
            frame: 1,
            combo: 0,
            foe,
            forward: if pos.x < 0. { RIGHT } else { LEFT },
            chain: 0,
            locked: Vec2::X,
            press: None,
            next: None,
            struck: 0,
            duck: 0,
            drift: Vec2::ZERO,
            rise: 0.,
            y: 0.,
            juggle: 0,
            past: [0; HISTORY],
        }
    }
    pub fn reset_motion(&mut self, pos: Vec2) {
        self.pos = pos;
        self.set(Action::Stance(act::IDLE));
        self.press = None;
        self.combo = 0;
        self.chain = 0;
    }
    pub fn set(&mut self, action: Action) {
        self.frame = 1;
        self.action = action;
        self.next = None;
        self.struck = 0;
        if !matches!(action, Action::Stance(_)) {
            self.duck = 0;
        }
        if !matches!(action, Action::Fall(_)) {
            self.juggle = 0;
        }
    }
    fn stance(&mut self, stance: u8) {
        if self.action != Action::Stance(stance) {
            self.frame = 1;
            self.action = Action::Stance(stance);
        }
    }
    pub fn crouched(&self) -> bool {
        self.duck >= 10
    }
    fn airborne(&self) -> bool {
        match self.action {
            Action::Air(..) => (TAKEOFF..=LANDING).contains(&self.frame),
            Action::Fall(_) => true,
            _ => false,
        }
    }
    fn down(&self) -> bool {
        matches!(self.action, Action::Down(_) | Action::Lie)
    }
    /// Height of the hips while the original moves them by gravity instead of the motion.
    pub fn height(&self, style: &Style) -> Option<f32> {
        let y = match self.action {
            Action::Air(..) if self.airborne() => {
                let n = f32::from(self.frame) - 21.;
                732. - 1.75 * n * n
            }
            Action::Fall(_) => self.y,
            Action::Pounce => {
                let (m, frame, _) = self.motion(style);
                let p = m.pounce.as_ref()?;
                let n = (frame - f32::from(p.takeoff)) / p.rate();
                if !(0. ..POUNCE).contains(&n) {
                    return None;
                }
                654. - 1.64 * (n - 13.3) * (n - 13.3)
            }
            _ => return None,
        };
        Some(y * UNIT)
    }
    /// Throw the fighter into the air. `ahead` points away from the attacker.
    fn launch(&mut self, fall: u8, ahead: Vec2, level: u8, damage: f32, flags: u32, how: usize) {
        let [along, up] = SPEED[(flags >> 18 & 7) as usize][how];
        let wide = if flags >> 21 & 15 >= 6 { 3. } else { 1. };
        let turn = Vec2::from_angle(-(TURN[usize::from(level)] * wide).to_radians());
        let hits = self.juggle.saturating_add(1);
        self.set(Action::Fall(fall));
        self.juggle = hits;
        self.drift = ahead.rotate(turn) * (damage * along * 25. / 6.);
        self.rise = damage.sqrt() * up;
    }
    pub fn facing(&self, axis: Vec2) -> Vec2 {
        if matches!(self.action, Action::Attack(_) | Action::Pounce) { self.locked } else { axis }
    }
    /// The running attack and its tick.
    pub fn attack(&self) -> Option<(u8, u16)> {
        match self.action {
            Action::Attack(id) => Some((id, self.frame)),
            Action::Air(_, Some((id, from))) => Some((id, self.frame - from + 1)),
            _ => None,
        }
    }
    fn blocks(&self, low: bool) -> bool {
        match self.action {
            Action::Stance(s) => s == if low { act::LOW_GUARD } else { act::GUARD },
            Action::Block(b, _) => (b < 0x1b) == low,
            _ => false,
        }
    }
    fn listen(&mut self, pad: u16, press: u16) {
        let forward = self.forward;
        let held = |bit: u16| pad & bit != 0;
        let back = LEFT + RIGHT - forward;
        let dir =
            u8::from(held(UP)) | u8::from(held(DOWN)) << 1 | u8::from(held(back)) << 2 | u8::from(held(forward)) << 3;
        self.past.copy_within(..HISTORY - 1, 1);
        self.past[0] = dir;
        let (now, new) = (buttons(pad), buttons(press));
        match &mut self.press {
            Some(p) if p.age < CHORD => {
                p.buttons |= new;
                p.age += 1;
            }
            p if new & 3 != 0 || new != 0 && now != 4 => *p = Some(Press { buttons: now, age: 0 }),
            Some(p) if p.age < BUFFER => p.age += 1,
            p => *p = None,
        }
    }
    /// Buttons whose chord window has passed, and the direction history at the time.
    fn ready(&self) -> Option<(u8, usize)> {
        self.press.filter(|p| p.age >= CHORD).map(|p| (p.buttons, usize::from(p.age)))
    }
    /// Current motion, its frame, and the frame one tick earlier.
    pub fn motion<'a>(&self, style: &'a Style) -> (&'a Move, f32, f32) {
        let n = f32::from(self.frame);
        let (m, rate) = match self.action {
            Action::Stance(s) => (style.action(s), None),
            Action::Air(_, Some((id, from))) => {
                let m = style.get(id);
                let n = f32::from(self.frame - from + 1);
                return (m, n * m.rate(), (n - 1.) * m.rate());
            }
            Action::Air(a, _) => {
                let m = style.action(a);
                (m, Some(m.last() / f32::from(JUMP)))
            }
            Action::Attack(id) => (style.get(id), None),
            Action::Hit(r) => (style.action(r), None),
            Action::Block(r, stun) => {
                // The recoil starts with the arms already up and fits the stun.
                let at = |n: f32| 3. + 9.5 * n / f32::from(stun);
                return (style.action(r), at(n), at(n - 1.));
            }
            Action::Fall(r) => {
                let m = style.action(r);
                return (m, (n * m.rate()).min(m.land.into()), 0.);
            }
            Action::Down(r) => (style.action(r), None),
            Action::Pounce => {
                let m = style.action(act::POUNCE);
                (m, m.pounce.as_ref().map(Pounce::rate))
            }
            Action::Lie => (style.action(act::LIE), None),
            Action::Wake => (style.action(act::WAKE), None),
        };
        let rate = rate.unwrap_or(m.rate());
        // Holding a crouch or a guard keeps its last frame. Other stances repeat.
        let n = match self.action {
            Action::Stance(s) if !matches!(s, act::CROUCH | act::RISE | act::GUARD | act::LOW_GUARD) => {
                (n - 1.) % f32::from(m.frames) + 1.
            }
            Action::Lie => (n - 1.) % f32::from(m.frames) + 1.,
            _ => n,
        };
        (m, (n * rate).min(m.last()), ((n - 1.) * rate).min(m.last()))
    }
    /// One tick of the current action. Returns whether the player may start another.
    fn advance(&mut self, pad: u16, axis: Vec2, style: &Style) -> bool {
        self.frame = self.frame.saturating_add(1);
        self.chain = self.chain.saturating_sub(1);
        if self.chain == 0 {
            self.combo = 0;
        }
        let duration = match self.action {
            Action::Stance(_) => u16::MAX,
            Action::Air(_, Some((id, from))) => from + style.get(id).frames - 1,
            Action::Air(..) => JUMP,
            Action::Attack(id) => style.get(id).frames,
            Action::Hit(r) => style.action(r).frames,
            Action::Block(_, n) => n,
            // Contact ends a pounce and the ground ends a fall.
            Action::Fall(_) | Action::Pounce => u16::MAX,
            Action::Down(f) => style.action(f).frames,
            Action::Lie => 60,
            Action::Wake => style.action(act::WAKE).frames,
        };
        if self.frame > duration {
            match self.action {
                Action::Down(_) => self.set(Action::Lie),
                // A beaten fighter stays down.
                Action::Lie if self.hp == 0 => self.frame = 1,
                Action::Lie => self.set(Action::Wake),
                _ => self.set(Action::Stance(act::IDLE)),
            }
        }
        match self.action {
            Action::Stance(_) => self.walk(pad, style),
            Action::Air(act::JUMP, None) if self.frame == TAKEOFF => match self.past[1] & 12 {
                8 => self.action = Action::Air(act::JUMP_FORWARD, None),
                4 => self.action = Action::Air(act::JUMP_BACK, None),
                _ => {}
            },
            Action::Attack(id) => {
                let m = style.get(id);
                if let Some((buttons, age)) = self.ready() {
                    let dir = numpad(self.past[age]);
                    if let Some(n) = m.next.iter().find(|n| n.buttons == buttons & 3 && n.directions & dir != 0) {
                        self.next = Some(n.id as u8);
                        self.press = None;
                    }
                }
                if let Some(next) = self.next.filter(|_| f32::from(self.frame) * m.rate() >= f32::from(m.open)) {
                    self.set(Action::Attack(next));
                    self.locked = axis;
                }
            }
            Action::Fall(f) => {
                self.rise -= GRAVITY;
                self.y += self.rise;
                if self.y < FLOOR && self.rise < 0. {
                    let m = style.action(f);
                    self.set(Action::Down(f));
                    self.frame = (f32::from(m.land) / m.rate()) as u16;
                }
            }
            _ => {}
        }
        // Gravity moves the root during a fall, and carries a jump between take-off and landing.
        self.pos += match self.action {
            Action::Fall(_) => self.drift * UNIT,
            Action::Pounce if self.height(style).is_some() => self.drift * UNIT,
            Action::Air(a, _) if self.airborne() => {
                let ahead = match a {
                    // The first step also leaves the crouch behind.
                    act::JUMP_FORWARD if self.frame == TAKEOFF => 47.,
                    act::JUMP_FORWARD => 18.3,
                    act::JUMP_BACK => -18.3,
                    _ => 0.,
                };
                axis * (ahead * UNIT)
            }
            _ => {
                let (m, now, before) = self.motion(style);
                self.facing(axis).rotate(m.travel(before, now))
            }
        };
        matches!(self.action, Action::Stance(_) | Action::Air(act::JUMP, None)) && !self.airborne()
    }
    fn walk(&mut self, pad: u16, style: &Style) {
        let dir = self.past[1];
        let dashing = matches!(self.action, Action::Stance(s @ (act::DASH | act::BACK_DASH)) if self.frame <= style.action(s).frames);
        if dir & 1 != 0 {
            self.set(Action::Air(act::JUMP, None));
        } else if dir & 2 != 0 {
            self.duck = (self.duck + 1).min(20);
            self.stance(if buttons(pad) & 4 != 0 {
                act::LOW_GUARD
            } else if dir & 8 != 0 {
                act::LOW_FORWARD
            } else if dir & 4 != 0 {
                act::LOW_BACK
            } else {
                act::CROUCH
            });
        } else if buttons(pad) & 4 != 0 {
            self.duck = 0;
            self.stance(act::GUARD);
        } else if self.duck > 0 {
            // Rise from as deep as the crouch got.
            let rise = style.action(act::RISE).frames;
            if self.action != Action::Stance(act::RISE) {
                self.stance(act::RISE);
                self.frame = rise.saturating_sub(self.duck.into()).max(1);
            }
            self.duck -= 1;
        } else if !dashing {
            // The same direction twice, with the stick at rest between.
            let tapped = |d: u8| {
                let rest = (2..HISTORY).find(|&t| self.past[t] != 0).unwrap_or(HISTORY);
                dir == d && self.past[2] == 0 && self.past.get(rest) == Some(&d) && rest < 11
            };
            self.stance(match dir {
                8 if tapped(8) => act::DASH,
                4 if tapped(4) => act::BACK_DASH,
                8 => act::FORWARD,
                4 => act::BACK,
                _ => act::IDLE,
            });
        }
    }
}

/// Punch 1, kick 2 and guard 4. The other buttons are the original pad's chords.
pub fn buttons(pad: u16) -> u8 {
    let on = |bits: u16, value: u8| if pad & bits != 0 { value } else { 0 };
    (pad & 7) as u8 | on(8, 6) | on(TARGET | SHOULDERS[3], 4) | on(SHOULDERS[0], 5) | on(SHOULDERS[1], 7)
}

#[derive(Clone, Copy)]
pub struct Impact {
    pub point: Vec3,
    pub blocked: bool,
    pub age: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Ready(u16),
    Play,
    Result(u16),
}

#[derive(Clone, Copy)]
pub struct Ball {
    pub at: Vec3,
    pub r: f32,
    pub joint: u8,
}
/// Poses a fighter's collision spheres: position, facing, motion, frame and hip height.
pub type Body = Arc<dyn Fn(Vec2, Vec2, &Move, f32, Option<f32>) -> Vec<Ball> + Send + Sync>;

/// How near a pounce has to come down.
const STOMP: f32 = 1.4;

/// How long a guard shakes.
fn guard_stun(damage: u8) -> u16 {
    ((3 * u16::from(damage) + 23) / 4).clamp(11, 23)
}

/// Closest approach of two spheres over a tick, less their radii.
fn clearance(a: [&Ball; 2], b: [&Ball; 2]) -> f32 {
    let (from, to) = (b[0].at - a[0].at, b[1].at - a[1].at);
    let step = to - from;
    let t = if step == Vec3::ZERO { 1. } else { (-from.dot(step) / step.length_squared()).clamp(0., 1.) };
    (from + step * t).length() - a[1].r - b[1].r
}

#[derive(Clone)]
pub struct Fight {
    pub mode: Mode,
    /// How far from the middle the arena ends.
    pub radius: f32,
    pub players: Vec<Player>,
    /// Pads count for this many players. The computer plays the rest.
    pub humans: usize,
    /// Rounds won by each side.
    pub wins: Vec<u8>,
    pub phase: Phase,
    pub time: u16,
    pub paused: bool,
    pub impact: Option<Impact>,
    pub round: u16,
    pub ticks: u32,
    pub previous: [u16; 4],
    pub styles: Vec<Arc<Style>>,
    bodies: Vec<Body>,
    /// Last tick's spheres, because the original tests the path between two ticks.
    balls: Vec<Vec<Ball>>,
    /// Knockback still to be released between two fighters.
    knock: [[f32; 4]; 4],
    pub grapples: Vec<crate::grapple::Grapple>,
    /// Who was in a throw when this tick began.
    busy: [bool; 4],
    pub quiet: u16,
    seed: u32,
    cpu: [u16; 4],
    think: [u8; 4],
}

#[derive(PartialEq, Eq, Debug)]
pub enum Event {
    None,
    /// With its sound.
    Hit(&'static str),
    Guard,
    Round,
    /// A round is over, won by this player.
    Finish(usize),
    Continue,
    Leave,
}

impl Fight {
    pub fn new(
        mode: Mode,
        ids: impl Into<Vec<usize>>,
        styles: impl Into<Vec<Arc<Style>>>,
        bodies: impl Into<Vec<Body>>,
    ) -> Self {
        // Where they start, and whom they face.
        let spots: &[(f32, f32, usize)] = match mode {
            Mode::Teams => &[(-1.6, 0.9, 2), (-1.6, -0.9, 3), (1.6, 0.9, 0), (1.6, -0.9, 1)],
            Mode::Free => &[(-1.6, 0.9, 1), (1.6, 0.9, 0), (-1.6, -0.9, 3), (1.6, -0.9, 2)],
            _ => &[(-1.21, 0., 1), (1.21, 0., 0)],
        };
        let place = |(id, &(x, y, foe))| Player::new(id, Vec2::new(x, y), foe);
        let players: Vec<_> = ids.into().into_iter().zip(spots).map(place).collect();
        Self {
            mode,
            radius: RADIUS,
            styles: styles.into(),
            bodies: bodies.into(),
            balls: vec![vec![]; players.len()],
            knock: Default::default(),
            humans: match mode {
                Mode::Demo => 0,
                Mode::Versus | Mode::Practice => 2,
                _ => 1,
            },
            wins: vec![0; if mode == Mode::Teams { 2 } else { players.len() }],
            players,
            phase: if mode == Mode::Practice { Phase::Play } else { Phase::Ready(READY) },
            time: if mode.group() { 2 * CLOCK } else { CLOCK },
            paused: false,
            previous: [0; 4],
            grapples: vec![],
            busy: [false; 4],
            impact: None,
            round: 1,
            ticks: 0,
            quiet: 0,
            seed: 9029,
            cpu: [0; 4],
            think: [0; 4],
        }
    }
    pub fn side(&self, i: usize) -> usize {
        if self.mode == Mode::Teams { i / 2 } else { i }
    }
    /// Direction from one fighter to another.
    pub fn between(&self, i: usize, j: usize) -> Vec2 {
        (self.players[j].pos - self.players[i].pos).normalize_or(if i < j { Vec2::X } else { -Vec2::X })
    }
    pub fn toward(&self, i: usize) -> Vec2 {
        self.between(i, self.players[i].foe)
    }
    /// Line between the first fighter and the opponent, left to right on screen.
    pub fn axis(&self) -> Vec2 {
        self.toward(0)
    }
    /// The side with the most health left.
    pub fn winner(&self) -> Option<usize> {
        let mut total = vec![0u16; self.wins.len()];
        for (i, p) in self.players.iter().enumerate() {
            total[self.side(i)] += u16::from(p.hp);
        }
        let best = *total.iter().max()?;
        let mut leaders = (0..total.len()).filter(|&i| total[i] == best);
        leaders.next().filter(|_| leaders.next().is_none())
    }
    /// Fewer than two sides can still fight.
    fn over(&self) -> bool {
        let mut left = (0..self.players.len()).filter(|&i| self.players[i].hp > 0).map(|i| self.side(i));
        left.next().is_none_or(|first| left.all(|side| side == first))
    }
    pub fn finished(&self) -> bool {
        self.wins.contains(&2)
    }
    /// A number that differs when two computers disagree about the match.
    pub fn hash(&self) -> u32 {
        let words = self.players.iter().flat_map(|p| {
            [p.pos.x.to_bits(), p.pos.y.to_bits(), u32::from(p.hp) << 16 | u32::from(p.frame), p.foe as u32]
        });
        words.chain([self.ticks, self.seed]).fold(2166136261, |h, w| (h ^ w).wrapping_mul(16777619).rotate_left(5))
    }
    fn against(&self, i: usize, j: usize) -> bool {
        self.side(i) != self.side(j) && self.players[j].hp > 0
    }
    /// In a match of more than two, choose whom each fighter faces.
    fn aim(&mut self, pads: [u16; 4]) {
        if !self.mode.group() {
            return;
        }
        let count = self.players.len();
        for (i, pad) in pads.into_iter().enumerate().take(count) {
            let p = self.players[i];
            let pressed = pad & !self.previous[i] & TAG != 0 && matches!(p.action, Action::Stance(_));
            let next = if !self.against(i, p.foe) {
                let gap = |&j: &usize| self.players[j].pos.distance_squared(p.pos);
                (0..count).filter(|&j| self.against(i, j)).min_by(|a, b| gap(a).total_cmp(&gap(b)))
            } else if pressed {
                (1..count).map(|n| (p.foe + n) % count).find(|&j| self.against(i, j))
            } else {
                None
            };
            self.players[i].foe = next.unwrap_or(p.foe);
            // Keep the stick's meaning while the two are almost in line with the camera.
            match self.toward(i).x {
                x if x > 0.2 => self.players[i].forward = RIGHT,
                x if x < -0.2 => self.players[i].forward = LEFT,
                _ => {}
            }
        }
    }
    fn ai(&mut self, i: usize) -> u16 {
        if self.think[i] > 0 {
            self.think[i] -= 1;
            return self.cpu[i];
        }
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let r = (self.seed >> 16) % 100;
        let a = self.players[i];
        let b = self.players[a.foe];
        let gap = a.pos.distance(b.pos);
        let approach = a.forward;
        self.think[i] = 8 + (r % 9) as u8;
        self.cpu[i] = if gap < 1.42 && r < 7 {
            5
        } else if gap > 1.8 {
            approach
        } else if b.attack().is_some() && r < 45 {
            4 | if r < 13 { DOWN } else { 0 }
        } else {
            match r {
                0..=12 => approach,
                13..=20 => LEFT + RIGHT - approach,
                21..=23 => UP | approach,
                24..=34 => 4,
                35..=52 => 1,
                53..=64 => 2,
                65..=72 => approach | 1,
                73..=78 => DOWN | approach | 2,
                79..=84 => DOWN | 1,
                85..=91 => DOWN | 2,
                _ => 8,
            }
        };
        self.cpu[i]
    }
    /// Move two fighters apart along the line between them. What the edge of the
    /// arena takes from one goes to the other.
    fn part(&mut self, i: usize, j: usize, each: f32) {
        let axis = self.between(i, j);
        let (from, to) = (self.players[i].pos - axis * each, self.players[j].pos + axis * each);
        let a = from.clamp_length_max(self.radius);
        let b = (to + a - from).clamp_length_max(self.radius);
        self.players[i].pos = (a + b - (to + a - from)).clamp_length_max(self.radius);
        self.players[j].pos = b;
    }
    /// Bring everyone back inside the arena.
    pub fn settle(&mut self) {
        if self.players.len() == 2 {
            self.part(0, 1, 0.);
        } else {
            let radius = self.radius;
            self.players.iter_mut().for_each(|p| p.pos = p.pos.clamp_length_max(radius));
        }
    }
    pub fn posed(&self) -> Vec<Vec<Ball>> {
        let pose = |(i, p): (usize, &Player)| {
            let (m, frame, _) = p.motion(&self.styles[i]);
            (self.bodies[i])(p.pos, p.facing(self.toward(i)), m, frame, p.height(&self.styles[i]))
        };
        self.players.iter().enumerate().map(pose).collect()
    }
    /// Start whatever the buffered buttons ask for.
    fn command(&mut self, i: usize, axis: Vec2) {
        let Some((buttons, age)) = self.players[i].ready() else { return };
        let p = self.players[i];
        let past = |n: usize| p.past.get(n + age).copied().unwrap_or(0);
        let style = self.styles[i].clone();
        let low = usize::from(p.crouched());
        let rival = &self.players[p.foe];
        if buttons == 1 && matches!(p.action, Action::Air(..)) && rival.down() {
            let p = &mut self.players[i];
            p.press = None;
            p.set(Action::Pounce);
            p.locked = axis;
            return;
        }
        let mut id = 0;
        for c in style.commands.iter().filter(|c| c.buttons == buttons && c.moves[low] != 0 && c.matches(past)) {
            match c.moves[low] {
                throw @ 0x1000.. => {
                    if self.grab(i, throw) {
                        self.players[i].press = None;
                        return;
                    }
                }
                found => {
                    id = found as u8;
                    break;
                }
            }
        }
        if id == 0 {
            let base = if past(0) & 2 != 0 { act::CROUCHING } else { act::STANDING };
            id = match (style.id(base + buttons), buttons) {
                (0, 5) => style.id(act::MISSED_THROW),
                (0, 7) => style.id(act::EVADE),
                (id, _) => id,
            };
        }
        let p = &mut self.players[i];
        p.press = None;
        if id != 0 {
            p.set(Action::Attack(id));
            p.locked = axis;
            let (m, now, before) = p.motion(&style);
            p.pos += axis.rotate(m.travel(before, now));
        }
    }
    fn contact(&mut self) -> Event {
        let before = self.players.clone();
        let now = self.posed();
        let mut old = std::mem::take(&mut self.balls);
        for (old, now) in old.iter_mut().zip(&now) {
            if old.len() != now.len() {
                old.clone_from(now);
            }
        }
        let mut sound = Event::None;
        for i in 0..before.len() {
            if let Some(event) = self.stomp(i) {
                sound = event;
            }
        }
        for i in 0..before.len() {
            for j in i + 1..before.len() {
                let gone = |k: usize| self.busy[k] || before[k].hp == 0 && before[k].down();
                if !gone(i) && !gone(j) {
                    let event = self.meet([i, j], &before, &old, &now);
                    if event != Event::None {
                        sound = event;
                    }
                }
            }
        }
        self.balls = now;
        for ((p, was), balls) in self.players.iter().zip(&before).zip(&mut self.balls) {
            let moved = p.pos - was.pos;
            balls.iter_mut().for_each(|b| b.at += Vec3::new(moved.x, 0., moved.y));
        }
        sound
    }
    /// Hits and pushes between two fighters.
    fn meet(&mut self, pair: [usize; 2], before: &[Player], old: &[Vec<Ball>], now: &[Vec<Ball>]) -> Event {
        let friends = self.side(pair[0]) == self.side(pair[1]);
        let axis = self.between(pair[0], pair[1]);
        let blows = pair.map(|i| {
            let (id, frame) = before[i].attack().filter(|_| !friends)?;
            let m = self.styles[i].get(id);
            let (n, blow) = m.hits.iter().enumerate().find(|(_, h)| frame > h.start && frame <= h.start + h.active)?;
            Some((n, blow.clone(), m.flags))
        });
        // Weapons get in the way too, except during an attack that does not use them.
        let parts = pair.map(|i| {
            let m = before[i].attack().map(|(id, _)| self.styles[i].get(id));
            let bare = m.is_some_and(|m| !m.hits.is_empty() && m.hits.iter().all(|h| h.parts >> 15 == 0));
            if bare || friends { 0x7fff } else { u32::MAX }
        });
        let on = |parts: u32, b: &Ball| parts >> b.joint & 1 != 0;
        let mut depth = 0f32;
        let mut touch = [None; 2];
        for (a0, a) in old[pair[0]].iter().zip(&now[pair[0]]).filter(|(_, a)| on(parts[0], a)) {
            for (b0, b) in old[pair[1]].iter().zip(&now[pair[1]]).filter(|(_, b)| on(parts[1], b)) {
                let gap = clearance([a0, a], [b0, b]);
                if gap >= 0. {
                    continue;
                }
                depth = depth.max(-gap);
                for (touch, (blow, ball)) in touch.iter_mut().zip(blows.iter().zip([a, b])) {
                    if blow.as_ref().is_some_and(|w| on(w.1.parts, ball)) {
                        *touch = Some((a.at + b.at) * 0.5);
                    }
                }
            }
        }
        let mut sound = Event::None;
        for k in 0..2 {
            let (i, j) = (pair[k], pair[1 - k]);
            let (a, b) = (before[i], before[j]);
            let (Some((n, blow, flags)), Some(point)) = (&blows[k], touch[k]) else { continue };
            let ahead = if k == 0 { axis } else { -axis };
            let hit = 1 << (n + 4 * j);
            let open = match b.action {
                // Only a pounce reaches the ground.
                Action::Down(_) | Action::Lie | Action::Wake => false,
                _ if b.airborne() => !blow.low(),
                _ => !(b.crouched() && blow.high()),
            };
            if a.struck & hit != 0 || !open {
                continue;
            }
            self.players[i].struck |= hit;
            self.quiet = 0;
            // A guard only covers the front.
            let blocked = b.blocks(blow.low()) && self.toward(j).dot(ahead) < 0.;
            self.impact = Some(Impact { point, blocked, age: 0 });
            self.knock[pair[0]][pair[1]] += KNOCK * f32::from(blow.damage);
            let provoked = j >= self.humans && self.mode.group();
            let target = &mut self.players[j];
            if provoked {
                target.foe = i;
            }
            if blocked {
                let stun = guard_stun(blow.damage);
                target.set(Action::Block(BLOCK[usize::from(blow.level)], stun));
                target.duck = if blow.low() { 20 } else { 0 };
                sound = Event::Guard;
                continue;
            }
            let full = u16::from(blow.damage);
            // An attack in progress takes half as much again, and one that is over an eighth.
            let caught = b.attack().and_then(|(id, frame)| {
                let last = self.styles[j].get(id).hits.last()?;
                Some(frame <= last.start + last.active)
            });
            let (damage, force, how) = match caught {
                _ if matches!(b.action, Action::Fall(_)) => {
                    ((0..b.juggle).fold(full, |d, _| d * 4 / 5).max(1), full, 3)
                }
                Some(true) => (full * 3 / 2, full, 1),
                Some(false) => (full * 9 / 8 + 1, full * 9 / 8 + 1, 1),
                None => (full, full, 0),
            };
            target.hp = target.hp.saturating_sub(damage.min(255) as u8);
            if self.mode == Mode::Practice {
                target.hp = target.hp.max(1)
            }
            target.press = None;
            match blow.reaction(*flags, b.crouched(), b.airborne(), target.hp == 0) {
                Reaction::Stagger(r) => target.set(Action::Hit(r)),
                Reaction::Fall(r) => {
                    let style = &self.styles[j];
                    let (m, frame, _) = b.motion(style);
                    target.y = b.height(style).map_or(m.height(frame), |y| y / UNIT);
                    target.launch(r, ahead, blow.level, force.into(), *flags, how);
                }
            }
            // The reaction shows from the next tick.
            target.frame = 0;
            let attacker = &mut self.players[i];
            attacker.combo = attacker.combo.saturating_add(1);
            attacker.chain = STUN;
            sound = Event::Hit(thud(full));
        }
        // Two fighters on the ground may overlap until one gets up.
        if pair.iter().all(|&i| before[i].down()) {
            depth = 0.;
        }
        let [i, j] = pair;
        let release = self.knock[i][j].min(RELEASE);
        self.knock[i][j] -= release;
        let crowded = self.players[i].pos.distance(self.players[j].pos) < CROWDED;
        // A fighter on the ground holds still under a pounce, so the jumper gives way.
        if let Some(k) = pair.iter().position(|&i| before[i].action == Action::Pounce) {
            self.players[pair[k]].pos -= if k == 0 { axis } else { -axis } * depth;
            depth = 0.;
        }
        if depth + release > 0. || self.players.len() == 2 {
            self.part(i, j, (depth + release) * if crowded { 1. } else { 0.5 });
        }
        sound
    }
    /// The end of a pounce: a hit if the rival is still on the ground underneath.
    fn stomp(&mut self, i: usize) -> Option<Event> {
        let p = self.players[i];
        let rival = self.players[p.foe];
        if p.action != Action::Pounce {
            return None;
        }
        let (m, frame, _) = p.motion(&self.styles[i]);
        let pounce = m.pounce.as_ref().filter(|_| frame >= m.last())?;
        let near = p.pos.distance(rival.pos) < STOMP;
        let hit = near
            && !self.busy[p.foe]
            && rival.hp > 0
            && (rival.down() || rival.action == Action::Wake && rival.frame < 5);
        let (damage, next) = (pounce.damage, pounce.moves[usize::from(!hit)]);
        self.players[i].set(Action::Attack(next));
        if !hit {
            return None;
        }
        let target = &mut self.players[p.foe];
        target.hp = target.hp.saturating_sub(damage);
        if self.mode == Mode::Practice {
            target.hp = target.hp.max(1)
        }
        target.set(Action::Down(act::STOMPED));
        target.frame = 0;
        self.knock[i.min(p.foe)][i.max(p.foe)] += KNOCK * f32::from(damage);
        self.quiet = 0;
        self.impact = Some(Impact { point: rival.pos.extend(0.15).xzy(), blocked: false, age: 0 });
        Some(Event::Hit(thud(damage.into())))
    }
    fn fresh(&self) -> Self {
        let ids: Vec<_> = self.players.iter().map(|p| p.fighter).collect();
        let fight = Self::new(self.mode, ids, self.styles.clone(), self.bodies.clone());
        Self { humans: self.humans, ..fight }
    }
    fn next_round(&mut self) {
        let mut next = self.fresh();
        next.wins.clone_from(&self.wins);
        next.round = self.round.saturating_add(1);
        next.seed = self.seed;
        *self = next;
    }
    fn advance(&mut self, pads: [u16; 4]) {
        let axes: Vec<_> = (0..self.players.len()).map(|i| self.toward(i)).collect();
        for (i, axis) in axes.into_iter().enumerate().filter(|a| !self.busy[a.0]).collect::<Vec<_>>() {
            let style = self.styles[i].clone();
            let gap = self.players[i].pos.distance(self.players[self.players[i].foe].pos);
            let p = &mut self.players[i];
            if p.action == Action::Pounce && p.height(&style).is_none() {
                // Aim until take-off, to land just short of the body.
                p.drift = axis * ((gap - 0.6).max(0.) / (POUNCE * UNIT));
            }
            if self.players[i].advance(pads[i], axis, &style) {
                self.command(i, axis);
                continue;
            }
            let p = &mut self.players[i];
            if let (Action::Air(a, None), true) = (p.action, p.airborne()) {
                if let Some((b @ 1..=3, _)) = p.ready() {
                    p.press = None;
                    p.next = Some(style.id(act::AIR_ATTACK + b.min(2)));
                }
                if let Some(id) = p.next.filter(|_| p.frame >= JUMP_ATTACK) {
                    p.next = None;
                    p.action = Action::Air(a, Some((id, p.frame)));
                }
            }
        }
        self.settle();
    }
    pub fn tick(&mut self, input: &Input) -> Event {
        let key = |k| input.keys.iter().any(|v| v.1 == k);
        if key(Key::Back) {
            return Event::Leave;
        }
        if self.mode == Mode::Demo && key(Key::Start) {
            self.mode = Mode::Solo;
            self.humans = 1;
            self.paused = false;
            return Event::None;
        }
        if input.blurred {
            self.paused = true;
        } else if key(Key::Start) {
            if matches!(self.phase, Phase::Result(n) if n >= 45) && self.finished() {
                return Event::Continue;
            }
            if !matches!(self.phase, Phase::Result(_)) || self.paused {
                self.paused = !self.paused;
            }
            return Event::None;
        }
        if self.paused {
            if key(Key::Button(2)) {
                *self = self.fresh();
            }
            return Event::None;
        }
        self.ticks = self.ticks.wrapping_add(1);
        for p in &mut self.players {
            p.trail = p.trail.saturating_sub((self.ticks % 2) as u8).max(p.hp);
        }
        if let Some(h) = &mut self.impact {
            h.age += 1;
            if h.age >= 12 {
                self.impact = None
            }
        }
        match self.phase {
            Phase::Ready(n) => {
                self.phase = if n <= 1 { Phase::Play } else { Phase::Ready(n - 1) };
                for p in &mut self.players {
                    p.frame += 1;
                }
                return if n == 1 { Event::Round } else { Event::None };
            }
            Phase::Result(n) => {
                // Let falls and attacks finish.
                self.advance([0; 4]);
                self.phase = Phase::Result(n.saturating_add(1));
                if n >= 145 {
                    if !self.finished() {
                        self.next_round()
                    } else if self.mode == Mode::Demo {
                        return Event::Leave;
                    }
                }
                return Event::None;
            }
            Phase::Play => {}
        }
        let mut pads = input.pads;
        if self.mode == Mode::Practice {
            pads[1] = 0;
        }
        for i in 0..self.players.len() {
            if self.players[i].hp == 0 {
                pads[i] = 0;
            } else if i >= self.humans {
                pads[i] = self.ai(i);
            }
        }
        self.aim(pads);
        for (i, p) in self.players.iter_mut().enumerate() {
            p.listen(pads[i], pads[i] & !self.previous[i]);
        }
        // The original acts on the stick and guard a tick after they change.
        let held = std::mem::replace(&mut self.previous, pads);
        self.busy = [0, 1, 2, 3].map(|i| self.grapples.iter().any(|g| g.holds(i)));
        let thrown = self.throw();
        self.advance(held);
        let event = match self.contact() {
            Event::None => thrown,
            event => event,
        };
        self.busy = [false; 4];
        if self.mode == Mode::Practice {
            self.quiet = self.quiet.saturating_add(1);
            if self.quiet > 120 {
                self.players[1].hp = HEALTH;
            }
        } else {
            self.time = self.time.saturating_sub(1);
            if self.time == 0 || self.over() {
                if !std::mem::take(&mut self.grapples).is_empty() {
                    for p in self.players.iter_mut().filter(|p| p.hp == 0) {
                        p.set(Action::Lie);
                    }
                }
                self.phase = Phase::Result(0);
                if let Some(i) = self.winner() {
                    self.wins[i] += 1;
                    let standing = |&k: &usize| self.side(k) == i && self.players[k].hp > 0;
                    return Event::Finish((0..self.players.len()).find(standing).unwrap_or(0));
                }
            }
        }
        event
    }
}

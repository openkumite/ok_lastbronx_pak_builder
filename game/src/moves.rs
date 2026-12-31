//! Moves, throws and input commands as decoded from the disc by the builder.
use glam::Vec2;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Meters per stage unit.
pub const UNIT: f32 = 0.004;
/// Ticks of direction history. The longest command looks back 31.
pub const HISTORY: usize = 64;

/// `Move::kind` of an entrance, a victory or a defeat.
pub const POSE: u8 = 11;

/// Indices into `Style::actions`, which hides each fighter's own move numbers.
pub mod act {
    pub const IDLE: u8 = 0;
    pub const FORWARD: u8 = 1;
    pub const BACK: u8 = 2;
    pub const DASH: u8 = 5;
    pub const BACK_DASH: u8 = 6;
    pub const LOW_FORWARD: u8 = 8;
    pub const LOW_BACK: u8 = 9;
    pub const JUMP: u8 = 0x10;
    pub const CROUCH: u8 = 0x12;
    pub const RISE: u8 = 0x13;
    pub const GUARD: u8 = 0x16;
    pub const LOW_GUARD: u8 = 0x17;
    pub const ENTRANCE: u8 = 0x22;
    /// The first of three.
    pub const VICTORY: u8 = 0x28;
    pub const DEFEAT: u8 = 0x2b;
    pub const LIE: u8 = 0x38;
    /// Struck while lying down.
    pub const STOMPED: u8 = 0x3a;
    pub const WAKE: u8 = 0x4a;
    pub const JUMP_FORWARD: u8 = 0x5c;
    pub const JUMP_BACK: u8 = 0x5d;
    pub const AIR_ATTACK: u8 = 0x5d;
    pub const EVADE: u8 = 0x60;
    pub const MISSED_THROW: u8 = 0x61;
    pub const POUNCE: u8 = 0x6d;
    pub const STANDING: u8 = 0x73;
    pub const CROUCHING: u8 = 0x7a;
}

// The original's reaction tables, by hit level: 0-2 low, 3-7 middle, 8-12 high.
pub const BLOCK: [u8; 13] = [0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1b, 0x21, 0x1e, 0x1f, 0x20, 0x1e, 0x21];
pub const HIT: [u8; 13] = [0x44, 0x45, 0x46, 0x41, 0x42, 0x43, 0x3e, 0x3d, 0x3c, 0x3f, 0x40, 0x3e, 0x3d];
const HIT_LOW: [u8; 13] = [0x41, 0x42, 0x43, 0x41, 0x42, 0x43, 0x3e, 0x3d, 0x3c, 0x3f, 0x40, 0x3e, 0x3d];
const LAUNCH: [u8; 13] = [0x30, 0x30, 0x30, 0x2f, 0x2f, 0x2f, 0x2e, 0x2d, 0x2c, 0x2c, 0x2c, 0x2e, 0x2d];
const SPECIAL: [u8; 16] = [0, 0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0, 0, 0];

/// Launch speeds by class, then by how the hit landed: normal, against an attack,
/// unused, and against a falling fighter. Ground speed grows with the damage and
/// upward speed with its square root.
pub const SPEED: [[[f32; 2]; 4]; 8] = [
    [[0.0375, 5.3481], [0.0375, 5.5194], [0.05, 4.3884], [0.051, 4.0551]],
    [[0.09, 3.138], [0.085, 3.138], [0.06, 3.426], [0.1, 3.9378]],
    [[0.05, 2.8191]; 4],
    [[0.09, 3.6909], [0.08, 3.6909], [0.09, 3.6909], [0.09, 3.6909]],
    [[0.0375, 6.1569], [0.0375, 6.3549], [0.05, 4.3884], [0.051, 4.0551]],
    [[0.04, 3.6909]; 4],
    [[0.0005, 1.2486]; 4],
    [[0.07, 1.9302], [0.08, 1.8267], [0.07, 2.0283], [0.07, 2.2104]],
];
/// Degrees a launch turns off the line between the fighters, by hit level.
pub const TURN: [f32; 13] = [0., -11.2, 11.2, 0., -16.9, 16.9, 0., 0., 0., -22.5, 22.5, 0., 0.];

/// A tick, and the sound to hear then.
pub type Cue = (u16, String);

/// The sound of a blow. The disc names one for each blow of a throw: 6 for the light ones, 7, and 8 for the heaviest.
pub fn thud(damage: u16) -> &'static str {
    match damage {
        0..14 => "sfx/GAME_06",
        14..30 => "sfx/GAME_07",
        _ => "sfx/GAME_08",
    }
}
/// ... and of a weapon that is stopped.
pub const PARRY: &str = "sfx/GAME_12";

#[derive(Clone, Deserialize)]
pub struct Blow {
    pub start: u16,
    pub active: u16,
    pub level: u8,
    /// Bit n is joint n of the model, weapons after the 15 body joints.
    pub parts: u32,
    pub damage: u8,
}

pub enum Reaction {
    Stagger(u8),
    Fall(u8),
}
impl Blow {
    pub fn low(&self) -> bool {
        self.level < 3
    }
    pub fn high(&self) -> bool {
        self.level > 7
    }
    pub fn reaction(&self, flags: u32, crouched: bool, airborne: bool, last: bool) -> Reaction {
        let level = usize::from(self.level);
        let special = SPECIAL[(flags >> 21 & 15) as usize];
        if special != 0 {
            Reaction::Fall(special)
        } else if flags & 0x0800_0000 != 0 || self.damage >= 30 || airborne || last {
            Reaction::Fall(LAUNCH[level])
        } else {
            Reaction::Stagger(match flags >> 28 & 3 {
                2 => 0x47,
                3 => 0x49,
                _ if crouched => HIT_LOW[level],
                _ => HIT[level],
            })
        }
    }
}

#[derive(Clone, Deserialize)]
pub struct Next {
    pub directions: u16,
    pub buttons: u8,
    #[serde(rename = "move")]
    pub id: u16,
}

/// An attack that jumps onto a fighter on the ground.
#[derive(Clone, Deserialize)]
pub struct Pounce {
    /// Motion frames.
    pub takeoff: u8,
    pub land: u8,
    pub damage: u8,
    /// What follows a hit and a miss.
    pub moves: [u8; 2],
}

impl Pounce {
    /// Motion frames per tick: the flight always takes 27 ticks.
    pub fn rate(&self) -> f32 {
        (f32::from(self.land - self.takeoff) + 0.5) / 27.
    }
}

#[derive(Clone, Deserialize)]
pub struct Move {
    pub clip: usize,
    #[serde(default)]
    pub kind: u8,
    pub flags: u32,
    /// Ticks on screen. The motion plays faster or slower to fit.
    pub frames: u16,
    pub path: Vec<[i32; 3]>,
    #[serde(default)]
    pub hits: Vec<Blow>,
    /// Motion frame from which a follow-up can replace this move.
    #[serde(default)]
    pub open: u16,
    #[serde(default)]
    pub next: Vec<Next>,
    /// Motion frame a fall holds until it lands.
    #[serde(default)]
    pub land: u16,
    #[serde(default)]
    pub pounce: Option<Pounce>,
    /// Sounds and their ticks.
    #[serde(default)]
    pub cues: Vec<Cue>,
}
impl Move {
    pub fn last(&self) -> f32 {
        self.path.len().saturating_sub(1) as f32
    }
    pub fn rate(&self) -> f32 {
        self.last() / f32::from(self.frames.max(1))
    }
    fn at(&self, frame: f32) -> Vec2 {
        let frame = frame.clamp(0., self.last());
        let i = frame as usize;
        let point = |i: usize| self.path.get(i).map_or(Vec2::ZERO, |p| Vec2::new(p[0] as f32, p[2] as f32) / 65536.);
        let a = point(i);
        if i as f32 == frame { a } else { a.lerp(point(i + 1), frame - i as f32) }
    }
    /// Hip height in stage units.
    pub fn height(&self, frame: f32) -> f32 {
        self.path.get(frame.max(0.) as usize).or(self.path.last()).map_or(0., |p| p[1] as f32 / 65536.)
    }
    /// Root travel between two motion frames, in meters along the fighter's own facing.
    pub fn travel(&self, from: f32, to: f32) -> Vec2 {
        (self.at(to) - self.at(from)) * UNIT
    }
}

#[derive(Clone, Deserialize)]
pub struct Command {
    pub buttons: u8,
    pub window: u8,
    pub steps: Vec<u16>,
    /// Standing, then crouching. Zero is none and 0x1000 up is a throw.
    pub moves: [u16; 2],
}

/// Numpad digit of a direction nibble (1 up, 2 down, 4 back, 8 forward), as a bit.
const NUMPAD: [u16; 16] = [0x20, 0x100, 4, 0x20, 0x10, 0x80, 2, 0x10, 0x40, 0x200, 8, 0x40, 0x20, 0x100, 4, 0x20];

pub fn numpad(dir: u8) -> u16 {
    NUMPAD[usize::from(dir & 15)]
}
/// What may precede a diagonal while the pad rolls into it.
fn near(want: u8) -> u16 {
    match want {
        5 => 0x130,
        6 => 0x34,
        9 => 0x160,
        10 => 0x64,
        _ => 0x20,
    }
}

impl Command {
    /// `past(n)` is the direction n ticks before the button.
    pub fn matches(&self, past: impl Fn(usize) -> u8) -> bool {
        if self.window == 0 { self.taps(past) } else { self.motion(past) }
    }
    fn step(&self, i: usize) -> u16 {
        self.steps.get(i).copied().unwrap_or(0xffff)
    }
    /// Direction sets, newest first. Bit 0 makes one optional. A final 0 asks for
    /// the stick to have been at rest within the window.
    fn motion(&self, past: impl Fn(usize) -> u8) -> bool {
        let window = usize::from(self.window);
        let (mut t, mut i) = (0, 0);
        loop {
            let (dir, want) = (past(t), self.step(i));
            let seen = numpad(dir) & want != 0;
            if !seen && want & 1 == 0 {
                return false;
            }
            i += 1;
            match self.step(i) {
                0 => return (t..window).any(|t| past(t) == 0),
                w if w & 0x8000 != 0 => return true,
                _ if seen => {
                    let Some(change) = (t..window).find(|&t| past(t) != dir) else { return false };
                    t = change;
                }
                _ => {}
            }
        }
    }
    /// Fresh presses, newest first: the low nibble is a direction and the rest how
    /// many ticks it may have been held.
    fn taps(&self, past: impl Fn(usize) -> u8) -> bool {
        let (mut t, mut i) = (0, 0);
        loop {
            let word = self.step(i);
            if word == 0 || word == 0xffff {
                return i > 0;
            }
            let (want, mut hold) = ((word & 15) as u8, word >> 4);
            while past(t) != want {
                if i == 0 || hold == 0 || near(want) & numpad(past(t)) == 0 {
                    return false;
                }
                hold -= 1;
                t += 1;
            }
            let mut held = want;
            while held != 0 {
                if hold == 0 {
                    return false;
                }
                hold -= 1;
                t += 1;
                held &= past(t);
            }
            i += 1;
        }
    }
}

#[derive(Clone, Deserialize)]
pub struct Style {
    pub actions: Vec<u8>,
    pub commands: Vec<Command>,
    pub moves: Vec<Option<Move>>,
    pub throws: BTreeMap<u8, crate::grapple::Pair>,
    /// Collision spheres: x, y, z and radius in 16.16 stage units, then the joint they follow.
    pub spheres: Vec<[i32; 5]>,
    /// The sound of a swung weapon.
    #[serde(default)]
    pub swing: String,
}
impl Style {
    /// What move `id` has to hear at its tick `tick`, and how loud.
    pub fn heard(&self, id: u8, tick: u16) -> impl Iterator<Item = (&str, f32)> {
        let m = self.get(id);
        // (a move is first seen at its second tick)
        let now = move |t: u16| t.max(2) == tick;
        // The disc has no sound for the swing of an attack, only in the poses.
        let swing = |b: &Blow| if b.parts >> 15 == 0 { "sfx/GAME_09" } else { self.swing.as_str() };
        let swings = m.hits.iter().filter(move |b| now(b.start)).map(move |b| (swing(b), 0.6));
        m.cues.iter().filter(move |c| now(c.0)).map(|c| (c.1.as_str(), 0.9)).chain(swings)
    }
    /// The game indexes moves without checks, so reject bad data once at load.
    pub fn valid(&self, clips: usize) -> bool {
        let known = |id: usize| matches!(self.moves.get(id), Some(Some(_)));
        let action = |a: u8| self.actions.get(usize::from(a)).is_some_and(|&id| known(id.into()));
        let moves = self.moves.iter().flatten().all(|m| {
            m.clip < clips
                && (2..=800).contains(&m.path.len())
                && m.frames > 0
                && m.hits.iter().all(|h| h.level < 13)
                && m.next.iter().all(|n| known(n.id.into()))
                && m.pounce.iter().all(|p| p.takeoff < p.land && p.moves.iter().all(|&n| n == 0 || known(n.into())))
        });
        let fixed = [
            act::IDLE,
            act::FORWARD,
            act::BACK,
            act::DASH,
            act::BACK_DASH,
            act::LOW_FORWARD,
            act::LOW_BACK,
            act::JUMP,
            act::CROUCH,
            act::RISE,
            act::GUARD,
            act::LOW_GUARD,
            act::LIE,
            act::WAKE,
            act::JUMP_FORWARD,
            act::JUMP_BACK,
            act::AIR_ATTACK + 1,
            act::AIR_ATTACK + 2,
            act::EVADE,
            act::MISSED_THROW,
            act::STOMPED,
            act::POUNCE,
            0x47,
            0x49,
        ];
        let tables = [&BLOCK, &HIT, &HIT_LOW, &LAUNCH].into_iter().flatten().chain(&SPECIAL);
        moves
            && self.spheres.iter().all(|s| (0..18).contains(&s[4]))
            && self.actions.len() == 0xb3
            && self.actions.iter().all(|&id| id == 0 || known(id.into()))
            && fixed.iter().chain(tables).all(|&a| action(a))
            && self.commands.iter().flat_map(|c| c.moves).all(|id| match id {
                0 => true,
                0x1000.. => self.throws.contains_key(&(id as u8)),
                _ => known(id.into()),
            })
            && self.throws.values().all(crate::grapple::Pair::valid)
    }
    pub fn id(&self, action: u8) -> u8 {
        self.actions[usize::from(action)]
    }
    pub fn get(&self, id: u8) -> &Move {
        static NONE: Move = Move {
            clip: 0,
            kind: 0,
            flags: 0,
            frames: 1,
            path: vec![],
            hits: vec![],
            open: 0,
            next: vec![],
            land: 0,
            pounce: None,
            cues: Vec::new(),
        };
        self.moves.get(usize::from(id)).and_then(Option::as_ref).unwrap_or(&NONE)
    }
    pub fn action(&self, action: u8) -> &Move {
        self.get(self.id(action))
    }
    /// What repeats after a pose: the disc has it right behind, and in no table. Poses of one clip share it.
    pub fn hold(&self, pose: u8) -> Option<u8> {
        let clip = self.get(pose).clip;
        let same = (0..=u8::MAX).filter(|&id| self.get(id).kind == POSE && self.get(id).clip == clip);
        same.filter_map(|id| id.checked_add(1)).find(|id| self.get(*id).kind == POSE && !self.actions.contains(id))
    }
}

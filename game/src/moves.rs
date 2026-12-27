//! BAS numbers differ by fighter. Map the clips by their poses, foot travel and
//! hand/foot extension on the USA disc. Timings here are OpenKumite rules.
use crate::fight::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attack {
    Strike,
    Kick,
    Power,
    Sweep,
}

#[derive(Clone, Copy)]
pub struct Move {
    pub clip: u8,
    /// Frame in the disc motion at full extension.
    pub peak: u8,
    /// Simulation ticks before contact, then recovery.
    pub startup: u16,
    pub recovery: u16,
    pub reach: f32,
    pub damage: u8,
}

pub struct Style {
    pub idle: u8,
    guard: u8,
    duck: u8,
    back: u8,
    fall: u8,
    // (BAS number, extension frame) for the weapon strikes.
    fast: (u8, u8),
    heavy: (u8, u8),
    kick: u8,
    low: u8,
    blade: f32,
}

// The forward step immediately follows the retreat. Each falling pair is
// preceded by the reactions to blows, shared across the nine banks.
#[rustfmt::skip]
pub static STYLES: [Style;9] = [
    Style { idle:117, guard:2,  duck:6,  back:54, fall:18, fast:(105,15), heavy:(107,23), kick:35, low:77,  blade:0.28 },
    Style { idle:25,  guard:49, duck:47, back:73, fall:39, fast:(3,10),   heavy:(10,17),  kick:55, low:92,  blade:0.36 },
    Style { idle:11,  guard:12, duck:13, back:72, fall:27, fast:(135,12), heavy:(136,23), kick:47, low:85,  blade:0.26 },
    Style { idle:5,   guard:6,  duck:7,  back:46, fall:21, fast:(52,11),  heavy:(102,21), kick:29, low:59,  blade:0.56 },
    Style { idle:16,  guard:17, duck:18, back:73, fall:32, fast:(83,10),  heavy:(0,15),   kick:55, low:90,  blade:0.49 },
    Style { idle:25,  guard:27, duck:26, back:75, fall:39, fast:(22,10),  heavy:(11,23),  kick:57, low:94,  blade:0.62 },
    Style { idle:119, guard:22, duck:23, back:77, fall:37, fast:(89,7),   heavy:(19,22),  kick:58, low:88,  blade:0.39 },
    Style { idle:20,  guard:21, duck:22, back:74, fall:36, fast:(0,20),   heavy:(1,20),   kick:57, low:94,  blade:0.50 },
    Style { idle:2,   guard:50, duck:53, back:83, fall:65, fast:(39,15),  heavy:(40,23),  kick:74, low:102, blade:0.31 },
];

impl Style {
    pub fn attack(&self, kind: Attack) -> Move {
        let ((clip, peak), startup, recovery, reach, damage) = match kind {
            Attack::Strike => (self.fast, self.fast.1.clamp(8, 14) as u16, 15, 1.02 + self.blade, 9),
            Attack::Kick => ((self.kick, 16), 14, 21, 1.57, 14),
            Attack::Power => (self.heavy, 22, 30, 1.13 + self.blade, 24),
            Attack::Sweep => ((self.low, 27), 21, 25, 1.55, 16),
        };
        Move { clip, peak, startup, recovery, reach, damage }
    }

    pub fn clip(&self, action: Action) -> u8 {
        match action {
            Action::Idle => self.idle,
            Action::Step(forward) => self.back + u8::from(forward),
            Action::Block(false) => self.guard,
            Action::Block(true) => self.duck,
            Action::Attack(a) => self.attack(a).clip,
            Action::Hit => self.fall - 7,
            Action::Down => self.fall,
        }
    }

    pub fn frame(&self, action: Action, elapsed: u16, last: f32) -> f32 {
        let n = elapsed as f32;
        match action {
            Action::Attack(kind) => {
                // Hit on exactly the same tick as the visible strike, even when
                // two fighters use clips of different lengths.
                let m = self.attack(kind);
                let peak = m.peak as f32;
                if elapsed <= m.startup {
                    n * peak / m.startup as f32
                } else {
                    peak + (last - peak) * (n - m.startup as f32) / m.recovery as f32
                }
            }
            Action::Down => n.min(last),
            Action::Hit => (last * n / 16.).min(last),
            Action::Step(_) => n % 26. * last / 26.,
            _ => n % last.max(1.),
        }
    }
}

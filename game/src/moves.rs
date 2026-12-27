//! BAS numbers differ by fighter. Map the clips by their poses, foot travel and
//! hand/foot extension on the USA disc. The contact frames are estimates.
use crate::{banks::TRAVEL, fight::Action};
use glam::Vec2;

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
    pub startup: u16,
    pub reach: f32,
    pub damage: u8,
}

pub struct Style {
    pub idle: u8,
    guard: u8,
    duck: u8,
    fall: u8,
    clips: [u8; 6],
    peaks: [u8; 2],
    blade: f32,
}

#[rustfmt::skip]
pub static STYLES: [Style;9] = [
    Style { idle:117, guard:2, duck:6, fall:18, clips:TRAVEL[0], peaks:[15,23], blade:0.28 },
    Style { idle:25, guard:49, duck:47, fall:39, clips:TRAVEL[1], peaks:[10,17], blade:0.36 },
    Style { idle:11, guard:12, duck:13, fall:27, clips:TRAVEL[2], peaks:[12,23], blade:0.26 },
    Style { idle:5, guard:6, duck:7, fall:21, clips:TRAVEL[3], peaks:[11,21], blade:0.56 },
    Style { idle:16, guard:17, duck:18, fall:32, clips:TRAVEL[4], peaks:[10,15], blade:0.49 },
    Style { idle:25, guard:27, duck:26, fall:39, clips:TRAVEL[5], peaks:[10,23], blade:0.62 },
    Style { idle:119, guard:22, duck:23, fall:37, clips:TRAVEL[6], peaks:[7,22], blade:0.39 },
    Style { idle:20, guard:21, duck:22, fall:36, clips:TRAVEL[7], peaks:[20,20], blade:0.50 },
    Style { idle:2, guard:50, duck:53, fall:65, clips:TRAVEL[8], peaks:[15,23], blade:0.31 },
];

/// Authored horizontal root paths in signed 16.16 stage units. The simulator
/// consumes the same frame as the renderer, even when rendering skips a tick.
pub type Travel = [Vec<[i32; 2]>; 6];

pub fn travel(path: &[[i32; 2]], frame: usize, side: f32) -> Vec2 {
    let [Some(a), Some(b)] = [path.get(frame.saturating_sub(1)), path.get(frame)] else {
        return Vec2::ZERO;
    };
    let delta = |i: usize| (b[i] as f32 - a[i] as f32) * (0.004 / 65536.);
    Vec2::new(delta(0), side * delta(1))
}

impl Style {
    pub fn attack(&self, kind: Attack) -> Move {
        let (peak, reach, damage) = match kind {
            Attack::Strike => (self.peaks[0], 1.02 + self.blade, 9),
            Attack::Kick => (16, 1.57, 14),
            Attack::Power => (self.peaks[1], 1.13 + self.blade, 24),
            Attack::Sweep => (27, 1.55, 16),
        };
        Move { clip: self.clips[kind as usize], startup: u16::from(peak), reach, damage }
    }

    pub fn clip(&self, action: Action) -> u8 {
        match action {
            Action::Idle => self.idle,
            Action::Step(forward) => self.clips[4 + usize::from(forward)],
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
            Action::Attack(_) | Action::Down => n.min(last),
            Action::Hit => (last * n / 16.).min(last),
            _ => n % last.max(1.),
        }
    }
}

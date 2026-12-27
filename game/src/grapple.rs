//! Synchronized close-range attacks. The two roots share a coordinate system
//! in which the receiving fighter starts at the origin looking along +X.
use crate::fight::{Action, Event, Fight, Impact, Mode};
use glam::Vec2;
use kumite_sdk::button::{DOWN, LEFT, RIGHT};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
pub struct Pair {
    pub clips: [String; 2],
    pub paths: [Vec<[i32; 2]>; 2],
    pub land: usize,
}
impl Pair {
    pub fn valid(&self) -> bool {
        let [a, b] = &self.paths;
        (20..=360).contains(&a.len()) && (20..=360).contains(&b.len()) && self.land < b.len()
    }
    fn length(&self) -> usize {
        self.paths[0].len().max(self.paths[1].len())
    }
    fn position(&self, actor: usize, frame: usize) -> Vec2 {
        let path = &self.paths[actor];
        let [x, z] = path[frame.min(path.len() - 1)];
        Vec2::new(x as f32, z as f32) * (0.004 / 65536.)
    }
}

pub struct Grapple {
    attacker: usize,
    variant: usize,
    origin: Vec2,
    axis: Vec2,
    tick: usize,
}

impl Grapple {
    pub fn camera_axis(&self) -> Vec2 {
        if self.attacker == 0 { -self.axis } else { self.axis }
    }
}

impl Fight {
    fn check_grab(&self, pads: [u16; 2]) -> Option<Grapple> {
        if self.players[0].pos.distance(self.players[1].pos) > 1.39 {
            return None;
        }
        let can = [0, 1].map(|i| {
            let chord = 5; // strike + guard
            pads[i] & chord == chord
                && self.previous[i] & chord != chord
                && matches!(self.players[i].action, Action::Idle | Action::Step(_) | Action::Block(_))
        });
        let attacker = match can {
            [true, false] => 0,
            [false, true] => 1,
            _ => return None,
        };
        let defender = 1 - attacker;
        if matches!(self.players[defender].action, Action::Attack(_) | Action::Down) {
            return None;
        }
        let variant = if pads[attacker] & DOWN != 0 {
            2
        } else if pads[attacker] & (LEFT | RIGHT) != 0 {
            1
        } else {
            0
        };
        let pair = self.throws[attacker].get(variant)?;
        let axis = if attacker == 0 { -self.axis() } else { self.axis() };
        let mid = (self.players[0].pos + self.players[1].pos) * 0.5;
        let origin = mid - axis.rotate(pair.position(0, 0)) * 0.5;
        Some(Grapple { attacker, variant, origin, axis, tick: 0 })
    }

    pub fn throw_pose(&self, i: usize) -> Option<(&str, Vec2, usize)> {
        let g = self.grapple.as_ref()?;
        let p = &self.throws[g.attacker][g.variant];
        let actor = usize::from(i != g.attacker);
        Some((&p.clips[actor], g.axis, g.tick.min(p.paths[actor].len() - 1)))
    }

    pub fn grab(&mut self, pads: [u16; 2]) -> Option<Event> {
        if self.grapple.is_none() {
            self.grapple = self.check_grab(pads);
        } else if let Some(g) = &mut self.grapple {
            g.tick += 1;
        }
        let g = self.grapple.as_ref()?;
        let pair = &self.throws[g.attacker][g.variant];
        if g.tick >= pair.length() {
            self.grapple = None;
            self.space();
            return Some(Event::None);
        }
        let victim = 1 - g.attacker;
        let positions = [0, 1].map(|i| g.origin + g.axis.rotate(pair.position(i, g.tick)));
        // Shift the whole pair off the boundary without separating the hands.
        let mut offset = Vec2::ZERO;
        for point in positions {
            let at = point + offset;
            offset += at.clamp_length_max(crate::fight::RADIUS) - at;
        }
        for (p, point) in [g.attacker, victim].into_iter().zip(positions) {
            self.players[p].reset_motion(point + offset);
        }
        if g.tick != pair.land {
            return Some(Event::None);
        }
        let b = &mut self.players[victim];
        b.hp = b.hp.saturating_sub(30);
        if self.mode == Mode::Practice {
            b.hp = b.hp.max(1)
        }
        self.quiet = 0;
        self.impact = Some(Impact { point: b.pos, low: true, blocked: false, age: 0 });
        Some(Event::Hit)
    }
}

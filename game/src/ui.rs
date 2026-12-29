//! Project live contact effects and player tags with the same camera as the fighter meshes.
use crate::{
    Bronx,
    screens::{COLORS, SEATS},
    view::world,
};
use glam::{Vec2, Vec3};
use kumite_sdk::{Align, Draw, Row, scene::Scene};

pub fn draw(g: &Bronx, size: [f32; 2], camera: Option<&Scene>) -> Vec<Draw> {
    let mut draws = vec![];
    let [w, h] = size;
    if let (Some(scene), Some(f)) = (camera, &g.game) {
        let eye = Vec3::from(scene.eye);
        let forward = (Vec3::from(scene.target) - eye).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let project = |point: Vec3| {
            let spot = point - eye;
            let at = Vec2::new(spot.dot(right) * h / w, spot.dot(up)) / (spot.dot(forward) * (scene.fov * 0.5).tan());
            [(1. + at.x) * w * 0.5, (1. - at.y) * h * 0.5]
        };
        if let Some(hit) = f.impact {
            let [x, y] = project(hit.point);
            let r = h * 0.13;
            let light = Draw::Light {
                texture: 20 + u32::from(hit.age / 2) + if hit.blocked { 0 } else { 6 },
                from: [0., 0., 1., 1.],
                at: [x - r, y - r, 2. * r, 2. * r],
                tint: if hit.blocked { [90, 100, 255] } else { [255, 240, 120] },
            };
            // Twice, so that the middle burns out to white.
            draws.extend([light.clone(), light]);
        }
        for (i, p) in f.players.iter().enumerate().filter(|(_, p)| f.mode.group() && p.hp > 0) {
            let [x, y] = project(world(p.pos, 1.8));
            // A dark copy behind keeps the tag readable over a bright sky.
            for (shift, color) in [(h * 0.003, [0, 0, 0, 255]), (0., COLORS[i])] {
                draws.push(Draw::Text {
                    text: if i < f.humans { SEATS[i] } else { "CPU" }.into(),
                    at: [x + shift, y + shift],
                    size: h * 0.045,
                    align: Align::Center,
                    row: Row::Bottom,
                    mono: false,
                    color,
                });
            }
        }
    }
    crate::screens::draw(g, size, &mut draws);
    draws
}

//! Project live contact effects with the same camera as the fighter meshes.
use crate::Bronx;
use glam::{Vec2, Vec3};
use kumite_sdk::{Draw, scene::Scene};

pub fn draw(g: &Bronx, size: [f32; 2], camera: Option<&Scene>) -> Vec<Draw> {
    let mut draws = vec![];
    let [w, h] = size;
    if let (Some(scene), Some(hit)) = (camera, g.game.as_ref().and_then(|f| f.impact)) {
        let mid = w * 0.5;
        let eye = Vec3::from(scene.eye);
        let forward = (Vec3::from(scene.target) - eye).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let spot = Vec3::new(hit.point.x, if hit.low { 0.39 } else { 1.27 }, hit.point.y) - eye;
        let pt = Vec2::new(spot.dot(right) * h / w, spot.dot(up)) / (spot.dot(forward) * (scene.fov * 0.5).tan());
        let r = (84. - hit.age as f32 * 2.) * h / 720.;
        draws.push(Draw::Light {
            texture: 20 + u32::from(hit.age / 2),
            from: [0., 0., 1., 1.],
            at: [(1. + pt.x) * mid - r, (1. - pt.y) * h * 0.5 - r, 2. * r, 2. * r],
            tint: if hit.blocked { [104, 213, 255] } else { [255, 184, 55] },
        });
    }
    crate::screens::draw(g, size, &mut draws);
    draws
}

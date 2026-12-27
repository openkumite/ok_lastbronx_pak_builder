//! Stage slots 0..7 are the converter's GLB. Slots 8..10 are camera-relative
//! scrolling backgrounds. The four rails share a single texture in slot 15.
use crate::Arena;
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use kumite_sdk::{
    self as sdk,
    scene::{self, Filter, Scene, Surface, Vertex},
};

const QUAD: [u32; 6] = [0, 1, 2, 0, 2, 3];
const EDGE: f32 = crate::fight::RADIUS + 0.5;
const NORMALS: [Vec3; 4] = [Vec3::Z, Vec3::X, Vec3::NEG_Z, Vec3::NEG_X];

fn corner(pos: Vec3, u: f32, v: f32) -> Vertex {
    Vertex { pos: pos.to_array(), uv: [u, v], color: [1.; 4], normal: [0., 1., 0., 0.], ..Default::default() }
}

pub struct Scenery {
    planes: Vec<f32>,
}

impl Scenery {
    pub fn load(arena: &Arena, ground: &[f32]) -> Result<Self> {
        let bytes = sdk::file(&arena.rail).context("Missing stage barrier")?;
        let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?.into_rgba8();
        ensure!(img.dimensions() == (64, 32) && scene::material(15, [64, 32], Filter::Sharp, &img), "Invalid barrier");
        let stage = Self { planes: ground.to_vec() };
        for (i, n) in NORMALS.into_iter().enumerate() {
            let edge = n * EDGE;
            let side = n.cross(Vec3::Y) * EDGE;
            let top = Vec3::Y * 0.74;
            let vertices = [
                corner(edge - side, 0., 1.),
                corner(edge + side, 4., 1.),
                corner(edge + side + top, 4., 0.),
                corner(edge - side + top, 0., 0.),
            ];
            ensure!(scene::mesh(11 + i as u32, 15, Surface::Scenery, false, &vertices, &QUAD), "Rail rejected");
        }
        for i in 0..ground.len() as u32 {
            ensure!(
                scene::mesh(8 + i, 1 + i, Surface::Scenery, true, &[Vertex::default(); 4], &QUAD),
                "Background rejected"
            );
        }
        Ok(stage)
    }

    // Outdoors the three 2048-wide layers scroll at a fixed texel scale.
    // The indoor rooms retain the GLB walls to meet the ceiling.
    pub fn draw(&self, s: &mut Scene, aspect: f32) -> Result<()> {
        let eye = Vec3::from_array(s.eye);
        let forward = (Vec3::from_array(s.target) - eye).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        for (i, n) in NORMALS.into_iter().enumerate() {
            if eye.dot(n) < EDGE - 0.2 {
                s.meshes.push(11 + i as u32);
            }
        }
        if self.planes.is_empty() {
            return Ok(());
        }
        // Keep the floor, replace the wrapped preview geometry with flat layers.
        s.meshes.retain(|id| *id == 0 || *id > self.planes.len() as u32);
        let half = (s.fov * 0.5).tan();
        let heading = right.z.atan2(right.x) / std::f32::consts::TAU;
        for (i, &ground) in self.planes.iter().enumerate() {
            let depth = 23. + 3. * i as f32;
            let delta = eye.dot(right) * [14., 7., 0.][i];
            let center = [384., 371., 384.][i] + heading * 2048. + delta;
            let floor = (eye.y / depth + forward.y) / (up.y * half);
            let make = |x: f32, y: f32| {
                let pt = eye + (forward + half * (right * (x * aspect) - up * y)) * depth;
                corner(pt, (center + 176. * x) / 2048., ground + (y - floor) * 120. / 512.)
            };
            let vertices = [make(-1., 1.), make(1., 1.), make(1., -1.), make(-1., -1.)];
            let slot = i as u32 + 8;
            ensure!(scene::mesh_move(slot, &vertices), "Cannot scroll stage");
            s.meshes.push(slot);
        }
        Ok(())
    }
}

impl Drop for Scenery {
    fn drop(&mut self) {
        for i in 8..15 {
            scene::mesh(i, 0, Surface::Scenery, false, &[], &[]);
        }
        scene::material(15, [0, 0], Filter::Sharp, &[]);
    }
}

// Sharp materials repeat U but clamp V in the SDK. Each flat plane comes from
// a disc of triangles with affine UVs. After the arena's quarter turn V runs
// along X and U along -Z. Split on V boundaries so each row samples 0..1.
pub fn plane(vertices: &[Vertex], indices: &[u32]) -> Option<(Vec<Vertex>, Vec<u32>)> {
    let point = |i: u32| vertices.get(i as usize);
    let center = point(*indices.first()?)?;
    let [cx, y, cz] = center.pos;
    let [u, v] = center.uv;
    let mut x = center;
    let mut z = center;
    for &index in indices {
        let p = point(index)?;
        if p.pos[1] != y {
            return None;
        }
        if p.pos[0] > x.pos[0] {
            x = p;
        }
        if p.pos[2] > z.pos[2] {
            z = p;
        }
    }
    let radius = x.pos[0] - cx;
    let dv = x.uv[1] - v;
    let du = z.uv[0] - u;
    if radius <= 0. || dv <= 0. || dv > 32. || du >= 0. {
        return None;
    }
    let mut out = vec![];
    let mut order = vec![];
    for row in (v - dv).floor() as i32..(v + dv).ceil() as i32 {
        let top = (v - dv).max(row as f32);
        let bottom = (v + dv).min(row as f32 + 1.);
        let at = |t: f32, sign: f32| {
            corner(Vec3::new(cx + (t - v) * radius / dv, y, cz + radius * sign), u + sign * du, t - row as f32)
        };
        let base = out.len() as u32;
        out.extend([at(top, -1.), at(top, 1.), at(bottom, 1.), at(bottom, -1.)]);
        let quad = if y == 0. { QUAD } else { [0, 2, 1, 0, 3, 2] };
        order.extend(quad.map(|i| i + base));
    }
    Some((out, order))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ceiling_seams_share_geometry_but_restart_texture_rows() {
        let input = [
            corner(Vec3::new(0., 6., 0.), 0.5, 2.),
            corner(Vec3::new(4., 6., 0.), 0.5, 4.),
            corner(Vec3::new(0., 6., 4.), 0., 2.),
        ];
        let (v, i) = plane(&input, &[0, 1, 2]).unwrap();
        assert_eq!((v.len(), i.len()), (16, 24));
        for pair in v.as_chunks::<4>().0.windows(2) {
            assert_eq!(pair[0][2].pos, pair[1][1].pos);
            assert_eq!(pair[0][3].pos, pair[1][0].pos);
            assert_eq!(pair[0][2].uv[1], 1.);
            assert_eq!(pair[1][1].uv[1], 0.);
        }
        let mut wall = input;
        wall[1].pos[1] = 0.;
        assert!(plane(&wall, &[0, 1, 2]).is_none());
    }
}

//! Keep one arena and up to two skinned models resident. The converter emits
//! unindexed triangles and exactly one joint per vertex, including weapon parts.
use crate::{Catalog, Pick, fight::Fight, moves::STYLES};
use anyhow::{Context, Result, anyhow, ensure};
use glam::{Mat4, Vec2, Vec3};
use kumite_assets::console::formats::gltf_model::{self as glb, ModelData, Track};
use kumite_sdk::{
    self as sdk,
    scene::{self, Filter, Light, Scene, Shadow, Surface, Vertex},
};
use std::f32::consts::PI;

fn read(file: &str) -> Result<Vec<u8>> {
    sdk::file(file).with_context(|| format!("Missing {file}"))
}

pub fn image(id: u32, path: &str) -> Result<()> {
    let png = image::load_from_memory_with_format(&read(path)?, image::ImageFormat::Png)?.into_rgba8();
    ensure!(sdk::texture(id, [png.width(), png.height()], true, &png), "Cannot display {path}");
    Ok(())
}

struct Model {
    file: String,
    data: ModelData,
    mesh: Vec<u32>,
    textures: Vec<u32>,
    vertices: Vec<Vertex>,
    ground: Vec<f32>,
}

impl Drop for Model {
    fn drop(&mut self) {
        for &id in &self.mesh {
            scene::mesh(id, 0, Surface::Scenery, false, &[], &[]);
        }
        for &id in &self.textures {
            scene::material(id, [0, 0], Filter::Sharp, &[]);
        }
    }
}
impl Model {
    fn load(file: &str, slot: u32) -> Result<Self> {
        let data = ModelData::from_glb(&read(file)?).map_err(|e| anyhow!("{file}: {e}"))?;
        let actor = slot != 0;
        ensure!(!data.prims.is_empty() && data.prims.len() < 16 && data.images.len() < 16, "Invalid model {file}");
        let base = slot * 16;
        let mut model =
            Self { file: file.to_string(), data, mesh: vec![], textures: vec![], vertices: vec![], ground: vec![] };
        let m = &mut model.data;
        for (i, im) in m.images.drain(..).enumerate() {
            let id = base + i as u32;
            let filter = Filter::Sharp;
            ensure!(scene::material(id, [im.width, im.height], filter, &im.rgba), "Texture rejected in {file}");
            model.textures.push(id);
        }
        let vertices: Vec<_> = m
            .vertices
            .iter()
            .map(|v| Vertex {
                pos: if actor { v.pos } else { [v.pos[2], v.pos[1], -v.pos[0]] },
                uv: v.uv,
                color: [1.; 4],
                material: [0., 0., 0., f32::from(u8::from(actor))],
                normal: [0., 1., 0., 0.],
            })
            .collect();
        if actor {
            ensure!(
                model.textures.len() == 1
                    && !m.clips.is_empty()
                    && m.vertices.iter().all(|v| (v.joints[0] as usize) < m.joints.len() && v.weights[0] == 1.),
                "Bad skin in {file}"
            );
            // Both culling groups use the same atlas.
            ensure!(scene::mesh(base, base, Surface::Actor, true, &vertices, &m.indices), "Fighter rejected in {file}");
            model.mesh.push(base);
            model.vertices = vertices;
            m.indices.clear();
        } else {
            for (i, p) in m.prims.iter().enumerate() {
                let id = base + i as u32;
                let material = p.texture.and_then(|t| model.textures.get(t)).context("Missing arena layer")?;
                let from = p.first_index as usize;
                let indices = m.indices.get(from..from + p.count as usize).context("Invalid arena mesh")?;
                let tiled = crate::scenery::plane(&vertices, indices);
                let (points, order) =
                    tiled.as_ref().map_or((vertices.as_slice(), indices), |(v, i)| (v.as_slice(), i.as_slice()));
                ensure!(scene::mesh(id, *material, Surface::Scenery, false, points, order), "Arena rejected in {file}");
                if i > 0 {
                    let bottom =
                        indices.iter().filter_map(|&k| vertices.get(k as usize)).map(|v| v.uv[1]).fold(0., f32::max);
                    model.ground.push(bottom);
                }
                model.mesh.push(id);
            }
            model.data = ModelData::empty();
        }
        Ok(model)
    }

    fn pose(&mut self, pos: Vec2, facing: Vec2, mirror: bool, name: &str, time: impl FnOnce(f32) -> f32) -> Result<()> {
        let m = &self.data;
        let clip = m.clips.get(name).with_context(|| format!("Missing {name} in {}", self.file))?;
        let t = time(clip.duration * 60.) / 60.;
        // Suppress horizontal root travel. Simulation already accounts for it.
        // The second position track sometimes moves part of a weapon.
        let root = clip
            .channels
            .iter()
            .find_map(|c| {
                if c.node != 1 {
                    return None;
                }
                let Track::T(keys) = &c.track else { return None };
                let (a, b, f) = glb::sample_index(&c.times, t);
                Some(keys.get(a)?.lerp(*keys.get(b)?, f) * m.nodes.first()?.s)
            })
            .context("Missing motion root")?;
        let mut bones = glb::pose(m, Some(clip), t, false);
        // Mirror the second stance about the fight line to keep both torsos visible.
        let side = if mirror { -1. } else { 1. };
        let placement = Mat4::from_translation(world(pos, 0.))
            * Mat4::from_rotation_y(-facing.y.atan2(facing.x))
            * Mat4::from_scale(Vec3::new(1., 1., side))
            * Mat4::from_translation(Vec3::new(-root.x, 0., -root.z));
        for b in &mut bones {
            *b = placement * *b;
        }
        for (v, out) in m.vertices.iter().zip(&mut self.vertices) {
            out.pos = bones[v.joints[0] as usize].transform_point3(v.pos.into()).into();
        }
        // Flat shading follows the posed triangles, including the stitched joints.
        for tri in self.vertices.as_chunks_mut::<3>().0 {
            let [a, b, c] = tri.map(|v| Vec3::from(v.pos));
            let n = ((b - a).cross(c - a).normalize_or_zero() * side).extend(0.).to_array();
            for v in tri {
                v.normal = n;
            }
        }
        ensure!(scene::mesh_move(self.mesh[0], &self.vertices), "Cannot update fighter");
        Ok(())
    }
}

fn world(p: Vec2, y: f32) -> Vec3 {
    Vec3::new(p.x, y, p.y)
}
#[derive(Default)]
pub struct View {
    slots: [Option<Model>; 3],
    scenery: Option<(usize, crate::scenery::Scenery)>,
}

impl View {
    fn model(&mut self, slot: usize, file: &str) -> Result<&mut Model> {
        let entry = &mut self.slots[slot];
        if !entry.as_ref().is_some_and(|m| m.file == file) {
            *entry = None;
            *entry = Some(Model::load(file, slot as u32)?);
        }
        entry.as_mut().context("Model unavailable")
    }
    fn show(&self, eye: Vec3, aim: Vec3, actors: &[Vec2], tick: u32, aspect: f32) -> Result<Scene> {
        let mut s = Scene::new(eye.into(), aim.into(), 0.63);
        s.background = Some([20, 24, 39]);
        s.tick = tick;
        s.ambient = [0.78, 0.78, 0.77];
        let dir = [0.36, 0.84, 0.4];
        s.lights[0] = Light { toward: dir, color: [0.35, 0.33, 0.3] };
        if let Some(&first) = actors.first() {
            s.shadow = Some(Shadow {
                toward: dir,
                floor: 0.,
                alpha: 0.52,
                around: [first, *actors.last().unwrap_or(&first)].map(|p| world(p, 0.).to_array()),
            });
        }
        for model in self.slots.iter().take(1 + actors.len()).flatten() {
            s.meshes.extend_from_slice(&model.mesh);
        }
        if let Some((_, ref stage)) = self.scenery {
            stage.draw(&mut s, aspect)?;
        }
        scene::show(Some(s.clone()));
        Ok(s)
    }

    pub fn battle(
        &mut self,
        catalog: &Catalog,
        picks: [Pick; 2],
        arena: usize,
        f: &Fight,
        aspect: f32,
    ) -> Result<Scene> {
        if self.scenery.as_ref().is_none_or(|(i, _)| *i != arena) {
            self.scenery = None;
            let stage = &catalog.arenas[arena];
            let model = self.model(0, &stage.file)?;
            let ground = if !matches!(arena, 2 | 4 | 8) && model.ground.len() == 3 { &model.ground[..] } else { &[] };
            self.scenery = Some((arena, crate::scenery::Scenery::load(stage, ground)?));
        }
        let axis = f.grapple.as_ref().map_or_else(|| f.axis(), |g| g.camera_axis());
        let at = f.players.map(|p| p.pos);
        let mut height = 0.0f32;
        for (i, p) in f.players.iter().enumerate() {
            let model = self.model(i + 1, &catalog.model(picks[i]).file)?;
            if let Some((clip, direction, tick)) = f.throw_pose(i) {
                model.pose(p.pos, direction, false, clip, |_| tick as f32)?;
                height = model.vertices.iter().map(|v| v.pos[1]).fold(height, f32::max);
                continue;
            }
            let name = format!("BAS_{:03}", p.style().clip(p.action));
            let face = p.facing(if i == 0 { axis } else { -axis });
            model.pose(p.pos, face, i == 1, &name, |last| p.style().frame(p.action, p.frame, last))?;
        }
        let mid = (at[0] + at[1]) * 0.5;
        let distance = at[0].distance(at[1]);
        let d = ((distance + 1.56) / (aspect * 0.61)).max(4.25 + 0.30 * distance);
        // Leave room above both fighters during the inverted part of a throw.
        let d = d.max(height * 2.15);
        let aim = world(mid, 1.11f32.max(height * 0.54));
        self.show(world(mid + axis.perp() * d, 0.42 + (d - 4.6) * 0.08), aim, &at, f.ticks, aspect)
    }

    pub fn preview(
        &mut self,
        catalog: &Catalog,
        arena: usize,
        actor: Option<Pick>,
        clip: Option<usize>,
        camera: [f32; 3],
        tick: u32,
    ) -> Result<()> {
        self.scenery = None;
        let [yaw, d, offset] = camera;
        self.model(0, &catalog.arenas[arena].file)?;
        let forward = Vec2::from_angle(yaw + PI / 2.);
        let mut actors = vec![];
        if let Some(who) = actor {
            let file = catalog.model(who);
            let model = self.model(1, &file.file)?;
            let name = clip.map_or_else(|| format!("BAS_{:03}", STYLES[who.id].idle), |i| file.clips[i].0.clone());
            model.pose(Vec2::ZERO, Vec2::X, false, &name, |last| tick as f32 % last.max(1.))?;
            actors.push(Vec2::ZERO);
        }
        let aim = forward.perp() * offset;
        self.show(world(aim + forward * d, 1.22 + 0.07 * d), world(aim, 0.97), &actors, tick, 1.)?;
        Ok(())
    }
}

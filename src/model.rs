//! A rigged model loaded from GLB: bones, skinned meshes, face shapes and clips.
use glam::{Mat4, Quat, Vec2, Vec3};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct Trs { pub t: Vec3, pub r: Quat, pub s: Vec3 }
impl Trs {
    pub fn mat(&self) -> Mat4 { Mat4::from_scale_rotation_translation(self.s, self.r, self.t) }
}

#[derive(Clone, Debug)]
pub struct Node { pub name: String, pub parent: Option<usize>, pub rest: Trs }

pub struct Texture { pub w: usize, pub h: usize, pub rgb: Vec<[u8; 3]> }

pub struct Shape { pub name: String, pub delta: Vec<Vec3> }

pub struct Mesh {
    pub name: String,
    pub node: usize,
    pub pos: Vec<Vec3>,
    pub uv: Vec<Vec2>,
    /// Node index and weight, four per vertex. Empty for a mesh that is not skinned.
    pub skin: Vec<[(u32, f32); 4]>,
    pub tris: Vec<[u32; 3]>,
    pub color: [f32; 3],
    pub texture: Option<usize>,
    pub shapes: Vec<Shape>,
}

pub struct Clip { pub name: String, pub fps: f32, pub frames: Vec<Pose> }

/// Local transforms of every node plus the weights of the face shapes, by mesh.
#[derive(Clone)]
pub struct Pose { pub local: Vec<Trs>, pub shapes: Vec<Vec<f32>> }

pub struct Model {
    pub nodes: Vec<Node>,
    /// Parents always come before their children in this order.
    pub order: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
    pub is_bone: Vec<bool>,
    pub meshes: Vec<Mesh>,
    pub textures: Vec<Texture>,
    pub clips: Vec<Clip>,
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;

impl Model {
    pub fn load(path: &Path) -> Res<Self> {
        let (doc, buffers, images) = gltf::import(path)?;
        let mut nodes: Vec<Node> = doc.nodes().map(|n| {
            let (t, r, s) = n.transform().decomposed();
            Node { name: n.name().map(str::to_owned).unwrap_or_else(|| format!("node{}", n.index())), parent: None,
                rest: Trs { t: t.into(), r: Quat::from_array(r).normalize(), s: s.into() } }
        }).collect();
        for n in doc.nodes() { for c in n.children() { nodes[c.index()].parent = Some(n.index()); } }
        let order = topological(&nodes)?;
        let mut inverse_bind = vec![Mat4::IDENTITY; nodes.len()];
        let mut is_bone = vec![false; nodes.len()];
        for skin in doc.skins() {
            let binds: Vec<Mat4> = skin.reader(|b| Some(&buffers[b.index()])).read_inverse_bind_matrices()
                .map(|m| m.map(|m| Mat4::from_cols_array_2d(&m)).collect()).unwrap_or_default();
            for (i, j) in skin.joints().enumerate() {
                is_bone[j.index()] = true;
                if let Some(m) = binds.get(i) { inverse_bind[j.index()] = *m; }
            }
        }
        let textures = images.iter().map(to_rgb).collect();
        let mut meshes = Vec::new();
        for n in doc.nodes() {
            let Some(mesh) = n.mesh() else { continue };
            let joints: Option<Vec<u32>> = n.skin().map(|s| s.joints().map(|j| j.index() as u32).collect());
            for prim in mesh.primitives() {
                let rd = prim.reader(|b| Some(&buffers[b.index()]));
                let Some(p) = rd.read_positions() else { continue };
                let pos: Vec<Vec3> = p.map(Vec3::from).collect();
                let tris = match rd.read_indices() {
                    Some(i) => triples(i.into_u32()),
                    None => triples(0..pos.len() as u32),
                };
                let skin = match (&joints, rd.read_joints(0), rd.read_weights(0)) {
                    (Some(js), Some(j), Some(w)) => j.into_u16().zip(w.into_f32()).map(|(j, w)| {
                        let sum: f32 = w.iter().sum::<f32>().max(1e-6);
                        std::array::from_fn(|k| (js.get(j[k] as usize).copied().unwrap_or(0), w[k] / sum))
                    }).collect(),
                    _ => Vec::new(),
                };
                let names: Vec<String> = mesh.extras().as_ref().and_then(|e| serde_json::from_str::<serde_json::Value>(e.get()).ok())
                    .and_then(|v| v.get("targetNames").and_then(|t| serde_json::from_value(t.clone()).ok())).unwrap_or_default();
                let shapes = rd.read_morph_targets().enumerate().map(|(i, (d, _, _))| Shape {
                    name: names.get(i).cloned().unwrap_or_else(|| format!("shape{i}")),
                    delta: d.map(|d| d.map(Vec3::from).collect()).unwrap_or_else(|| vec![Vec3::ZERO; pos.len()]),
                }).collect();
                let pbr = prim.material().pbr_metallic_roughness();
                let c = pbr.base_color_factor();
                meshes.push(Mesh {
                    name: n.name().or(mesh.name()).unwrap_or("mesh").to_owned(), node: n.index(),
                    uv: rd.read_tex_coords(0).map(|t| t.into_f32().map(Vec2::from).collect()).unwrap_or_else(|| vec![Vec2::ZERO; pos.len()]),
                    pos, skin, tris, color: [c[0], c[1], c[2]],
                    texture: pbr.base_color_texture().map(|t| t.texture().source().index()), shapes,
                });
            }
        }
        let mut m = Model { nodes, order, inverse_bind, is_bone, meshes, textures, clips: Vec::new() };
        for a in doc.animations() { let c = read_clip(&m, &a, &buffers); m.clips.push(c); }
        Ok(m)
    }

    pub fn find(&self, name: &str) -> Option<usize> { self.nodes.iter().position(|n| n.name == name) }

    pub fn rest(&self) -> Pose {
        Pose { local: self.nodes.iter().map(|n| n.rest).collect(), shapes: self.meshes.iter().map(|m| vec![0.0; m.shapes.len()]).collect() }
    }

    pub fn world(&self, pose: &Pose) -> Vec<Mat4> {
        let mut w = vec![Mat4::IDENTITY; self.nodes.len()];
        for &i in &self.order {
            let l = pose.local[i].mat();
            w[i] = match self.nodes[i].parent { Some(p) => w[p] * l, None => l };
        }
        w
    }

    /// World positions of the vertices of one mesh in this pose.
    pub fn deform(&self, mesh: &Mesh, index: usize, pose: &Pose, world: &[Mat4]) -> Vec<Vec3> {
        let mut pos = mesh.pos.clone();
        for (s, &w) in mesh.shapes.iter().zip(&pose.shapes[index]) {
            if w.abs() > 1e-4 { for (p, d) in pos.iter_mut().zip(&s.delta) { *p += *d * w; } }
        }
        if mesh.skin.is_empty() {
            for p in &mut pos { *p = world[mesh.node].transform_point3(*p); }
            return pos;
        }
        let mats: Vec<Mat4> = world.iter().zip(&self.inverse_bind).map(|(w, b)| *w * *b).collect();
        for (p, sk) in pos.iter_mut().zip(&mesh.skin) {
            let mut q = Vec3::ZERO;
            for &(j, w) in sk { if w > 0.0 { q += mats[j as usize].transform_point3(*p) * w; } }
            *p = q;
        }
        pos
    }
}

fn topological(nodes: &[Node]) -> Res<Vec<usize>> {
    let mut kids = vec![Vec::new(); nodes.len()];
    let mut order = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() { match n.parent { Some(p) => kids[p].push(i), None => order.push(i) } }
    let mut k = 0;
    while k < order.len() { let i = order[k]; order.extend(&kids[i]); k += 1; }
    if order.len() == nodes.len() { Ok(order) } else { Err("the bone tree has a loop".into()) }
}

fn triples(it: impl Iterator<Item = u32>) -> Vec<[u32; 3]> {
    let v: Vec<u32> = it.collect();
    v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}

fn to_rgb(img: &gltf::image::Data) -> Texture {
    use gltf::image::Format::*;
    let step = match img.format { R8 => 1, R8G8 => 2, R8G8B8 => 3, R8G8B8A8 => 4, _ => 0 };
    let n = (img.width * img.height) as usize;
    let rgb = if step == 0 { vec![[180; 3]; n] } else {
        img.pixels.chunks_exact(step).map(|c| if step < 3 { [c[0]; 3] } else { [c[0], c[1], c[2]] }).collect()
    };
    Texture { w: img.width as usize, h: img.height as usize, rgb }
}

fn read_clip(m: &Model, a: &gltf::Animation, buffers: &[gltf::buffer::Data]) -> Clip {
    use gltf::animation::util::ReadOutputs;
    struct Track { times: Vec<f32>, node: usize, out: Out, step: bool }
    enum Out { T(Vec<Vec3>), R(Vec<Quat>), S(Vec<Vec3>), W(Vec<f32>) }
    let mut tracks = Vec::new();
    for ch in a.channels() {
        let rd = ch.reader(|b| Some(&buffers[b.index()]));
        let (Some(i), Some(o)) = (rd.read_inputs(), rd.read_outputs()) else { continue };
        let mode = ch.sampler().interpolation();
        let cubic = mode == gltf::animation::Interpolation::CubicSpline;
        fn mid<T>(v: Vec<T>, cubic: bool) -> Vec<T> { if cubic { v.into_iter().skip(1).step_by(3).collect() } else { v } }
        let out = match o {
            ReadOutputs::Translations(v) => Out::T(mid(v.map(Vec3::from).collect(), cubic)),
            ReadOutputs::Rotations(v) => Out::R(mid(v.into_f32().map(Quat::from_array).collect(), cubic)),
            ReadOutputs::Scales(v) => Out::S(mid(v.map(Vec3::from).collect(), cubic)),
            ReadOutputs::MorphTargetWeights(v) => Out::W(v.into_f32().collect()),
        };
        tracks.push(Track { times: i.collect(), node: ch.target().node().index(), out, step: mode == gltf::animation::Interpolation::Step });
    }
    let end = tracks.iter().filter_map(|t| t.times.last().copied()).fold(0.0f32, f32::max);
    let gap = tracks.iter().flat_map(|t| t.times.windows(2).map(|w| w[1] - w[0])).filter(|d| *d > 1e-4).fold(1.0f32, f32::min);
    let fps = [24.0, 25.0, 30.0, 50.0, 60.0, 120.0].into_iter().min_by(|a: &f32, b: &f32| (a - 1.0 / gap).abs().total_cmp(&(b - 1.0 / gap).abs())).unwrap_or(30.0);
    let n = (end * fps).round() as usize + 1;
    let frames = (0..n).map(|f| {
        let t = f as f32 / fps;
        let mut pose = m.rest();
        for tr in &tracks {
            let k = tr.times.partition_point(|x| *x <= t).clamp(1, tr.times.len().max(1)) - 1;
            let k1 = (k + 1).min(tr.times.len() - 1);
            let u = if tr.step || k1 == k { 0.0 } else { ((t - tr.times[k]) / (tr.times[k1] - tr.times[k])).clamp(0.0, 1.0) };
            let l = &mut pose.local[tr.node];
            match &tr.out {
                Out::T(v) => l.t = v[k].lerp(v[k1], u),
                Out::R(v) => l.r = v[k].slerp(v[k1], u),
                Out::S(v) => l.s = v[k].lerp(v[k1], u),
                Out::W(v) => for (i, mesh) in m.meshes.iter().enumerate().filter(|(_, x)| x.node == tr.node) {
                    let c = mesh.shapes.len();
                    if v.len() == c * tr.times.len() { for s in 0..c { pose.shapes[i][s] = v[k * c + s] * (1.0 - u) + v[k1 * c + s] * u; } }
                },
            }
        }
        pose
    }).collect();
    Clip { name: a.name().unwrap_or("clip").to_owned(), fps, frames }
}

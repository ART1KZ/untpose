//! How deep a point sits in the body, answered in nanoseconds: one small grid of distances per bone, measured once.
use crate::{limb::World, model::Model, rig::Rig, touch::{Body, Kind, Solid}};
use glam::{Mat4, UVec3, Vec3};
use rayon::prelude::*;

/// Raised when the way of measuring changes, so that old files are not used.
const FORMAT: u32 = 2;

struct Grid { bone: usize, part: usize, min: Vec3, step: f32, dim: UVec3, v: Vec<f32>, mid: Vec3, rad: f32 }

pub struct Fields { grids: Vec<Grid>, balls: Vec<(usize, usize, f32)>, rest: Vec<Mat4>,     /// Parts that only arms and held things have to respect as if they were solid: hair near the skull, a skirt, a bag.
    pub shells: u128,
    /// The bone each of them is fixed to.
    pub holders: Vec<(usize, usize)> }

/// The fields standing in one pose.
pub struct Placed<'a> { of: &'a Fields, to: Vec<Mat4>, mid: Vec<Vec3>, balls: Vec<Vec3> }

impl Fields {
    /// Measuring takes most of a second, so the result is kept until the shape of the model changes.
    pub fn of(m: &Model, r: &Rig, b: &Body) -> Fields {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        env!("CARGO_PKG_VERSION").hash(&mut h);
        FORMAT.hash(&mut h);
        for mesh in &m.meshes {
            if b.parts.iter().any(|p| p.kind == Kind::Prop && p.bones.contains(&mesh.node)) { continue; }
            for p in &mesh.pos { p.to_array().map(f32::to_bits).hash(&mut h); }
            for s in &mesh.skin { for x in s { (x.0, x.1.to_bits()).hash(&mut h); } }
            mesh.tris.hash(&mut h);
        }
        for p in b.parts.iter().filter(|p| p.kind != Kind::Prop) { (&p.name, &p.bones).hash(&mut h); }
        let file = std::env::temp_dir().join("livebone-fields").join(format!("{:016x}.bin", h.finish()));
        let rest = m.world(&m.rest());
        if let Some(f) = std::fs::read(&file).ok().and_then(|d| Fields::unpack(&d, &rest, b.parts.len(), m.nodes.len())) { return f; }
        let f = Fields::measure(m, r, b);
        // Only a convenience: a full or read-only disk changes nothing.
        if let Some(folder) = file.parent() { if std::fs::create_dir_all(folder).is_ok() {
            let mut all: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
            all.sort();
            for (_, p) in all.iter().take(all.len().saturating_sub(40)) { let _ = std::fs::remove_file(p); }
            let half = file.with_extension(std::process::id().to_string());
            if std::fs::write(&half, f.pack()).is_ok() { let _ = std::fs::rename(&half, &file); }
        } }
        f
    }

    fn pack(&self) -> Vec<u8> {
        let mut o: Vec<u8> = Vec::new();
        let int = |o: &mut Vec<u8>, v: usize| o.extend((v as u32).to_le_bytes());
        int(&mut o, self.grids.len()); int(&mut o, self.balls.len());
        o.extend(self.shells.to_le_bytes());
        int(&mut o, self.holders.len());
        for (a, b) in &self.holders { int(&mut o, *a); int(&mut o, *b); }
        for (a, b, r) in &self.balls { int(&mut o, *a); int(&mut o, *b); o.extend(r.to_le_bytes()); }
        for g in &self.grids {
            for v in [g.bone, g.part, g.dim.x as usize, g.dim.y as usize, g.dim.z as usize] { int(&mut o, v); }
            for v in [g.min.x, g.min.y, g.min.z, g.step, g.mid.x, g.mid.y, g.mid.z, g.rad].iter().chain(&g.v) { o.extend(v.to_le_bytes()); }
        }
        o
    }

    fn unpack(d: &[u8], rest: &[Mat4], parts: usize, nodes: usize) -> Option<Fields> {
        let mut at = 0;
        let mut take = |n: usize| -> Option<&[u8]> { let s = d.get(at..at + n)?; at += n; Some(s) };
        let int = |s: &[u8]| s.try_into().ok().map(|b| u32::from_le_bytes(b) as usize);
        let real = |s: &[u8]| s.try_into().ok().map(f32::from_le_bytes);
        let (n, k) = (int(take(4)?)?, int(take(4)?)?);
        let shells = u128::from_le_bytes(take(16)?.try_into().ok()?);
        let mut holders = Vec::new();
        for _ in 0..int(take(4)?)? { holders.push((int(take(4)?)?, int(take(4)?)?)); }
        let mut balls = Vec::new();
        for _ in 0..k { balls.push((int(take(4)?)?, int(take(4)?)?, real(take(4)?)?)); }
        let mut grids = Vec::new();
        for _ in 0..n {
            let (bone, part) = (int(take(4)?)?, int(take(4)?)?);
            let dim = UVec3::new(int(take(4)?)? as u32, int(take(4)?)? as u32, int(take(4)?)? as u32);
            let mut f = [0.0f32; 8];
            for x in &mut f { *x = real(take(4)?)?; }
            let size = (dim.x as usize).checked_mul(dim.y as usize)?.checked_mul(dim.z as usize)?;
            let v: Vec<f32> = take(size.checked_mul(4)?)?.chunks_exact(4).filter_map(real).collect();
            grids.push(Grid { bone, part, dim, min: Vec3::new(f[0], f[1], f[2]), step: f[3], mid: Vec3::new(f[4], f[5], f[6]), rad: f[7], v });
        }
        // A file from another model or a broken one is measured again.
        (at == d.len() && grids.iter().all(|g| g.bone < nodes && g.part < parts) && balls.iter().all(|b| b.0 < nodes && b.1 < parts)).then(|| Fields { grids, balls, rest: rest.to_vec(), shells, holders })
    }

    fn measure(m: &Model, r: &Rig, b: &Body) -> Fields {
        let rest = m.rest();
        let w = World::of(m, &rest);
        let shape = b.shape(m, &rest);
        let unit = r.height / 1.65;
        let mut jobs: Vec<(usize, usize, std::sync::Arc<(Solid, Solid)>, Vec<usize>)> = Vec::new(); // bone, part, surface, its own triangles
        let head = r.get("head");
        let (mut shells, mut holders) = (0u128, Vec::new());
        for (p, part) in b.parts.iter().enumerate().take(120) {
            // Hair turns with the head and a skirt with the pelvis; seen from outside both are one closed volume.
            let holder = match part.kind { Kind::Hair => head, Kind::Cloth => m.nodes[part.bones[0]].parent, _ => None };
            let shell = holder.is_some();
            if part.kind != Kind::Solid && !shell { continue; }
            let (s, mut owner) = Solid::owned(m, part, &shape);
            if let Some(h) = holder {
                shells |= 1 << p;
                holders.push((p, h));
                let c = w.at(h);
                let far = if part.kind == Kind::Hair { r.height * 0.17 } else { f32::MAX };
                owner = s.triangles().iter().map(|t| if t.iter().all(|v| v.distance(c + Vec3::Y * 0.06 * unit) < far) { h } else { usize::MAX }).collect();
            }
            let outer = s.outer(0.002 * unit);
            for (o, keep) in owner.iter_mut().zip(&outer) { if !keep { *o = usize::MAX; } }
            // What is inside is told by the whole surface, how far away the outside is only by its outer skin.
            let skin = if outer.contains(&true) { s.some(|i| outer[i]) } else { s.some(|_| true) };
            let s = std::sync::Arc::new((s, skin));
            let mut bones: Vec<usize> = owner.iter().copied().filter(|x| *x != usize::MAX).collect();
            bones.sort_unstable();
            bones.dedup();
            for bone in bones { jobs.push((bone, p, s.clone(), owner.clone())); }
        }
        let grids: Vec<Grid> = jobs.par_iter().filter_map(|(bone, part, s, owner)| {
            let (whole, skin) = &**s;
            let own = whole.some(|i| owner[i] == *bone);
            let (a, z) = own.triangles().iter().flatten().fold((Vec3::MAX, Vec3::MIN), |x, v| (x.0.min(*v), x.1.max(*v)));
            if a.x > z.x { return None; }
            let size = (z - a).max_element();
            let step = (size / 26.0).clamp(0.003 * unit, 0.011 * unit);
            let pad = Vec3::splat(step * 1.5);
            let (a, z) = (a - pad, z + pad);
            let dim = ((z - a) / step).ceil().as_uvec3() + UVec3::ONE;
            let n = (dim.x * dim.y * dim.z) as usize;
            let cell = |i: usize| { let i = i as u32; UVec3::new(i % dim.x, i / dim.x % dim.y, i / dim.x / dim.y) };
            let spot = |i: usize| a + cell(i).as_vec3() * step;
            let inside: Vec<bool> = (0..n).into_par_iter().map(|i| whole.holds(spot(i))).collect();
            // Exact distances matter inside and right at the skin; further out it is enough to know that it is outside.
            let v: Vec<f32> = (0..n).into_par_iter().map(|i| {
                let c = cell(i);
                if !inside[i] {
                    let near = |k: u32, m: u32| k.saturating_sub(1)..(k + 2).min(m);
                    let edge = near(c.z, dim.z).any(|z| near(c.y, dim.y).any(|y| near(c.x, dim.x).any(|x| inside[(x + dim.x * (y + dim.y * z)) as usize])));
                    return if edge { own.nearest(spot(i)).0 } else { step * 2.0 };
                }
                let d = own.nearest(spot(i)).0;
                if skin.nearer(spot(i), d * 0.9999) { d } else { -d }
            }).collect();
            if v.iter().all(|x| *x >= 0.0) { return None; }
            Some(Grid { bone: *bone, part: *part, min: a, step, dim, v, mid: (a + z) * 0.5, rad: (z - a).length() * 0.5 })
        }).collect();
        // Where two bones meet, bending opens a gap between their grids; a ball in the joint fills it.
        let mut balls = Vec::new();
        for (bone, part, s, _) in &jobs {
            if b.parts[*part].kind != Kind::Solid { continue; }
            let p = w.at(*bone);
            if s.0.holds(p) { balls.push((*bone, *part, s.1.nearest(p).0)); }
        }
        Fields { grids, balls, rest: w.m, shells, holders }
    }

    pub fn place(&self, w: &World) -> Placed<'_> { self.place_by(&|i| w.m[i]) }

    /// For a moment between two frames only the bones that carry a grid are asked for.
    pub fn place_by(&self, at: &dyn Fn(usize) -> Mat4) -> Placed<'_> {
        let from: Vec<Mat4> = self.grids.iter().map(|g| at(g.bone) * self.rest[g.bone].inverse()).collect();
        let mid = from.iter().zip(&self.grids).map(|(x, g)| x.transform_point3(g.mid)).collect();
        Placed { of: self, to: from.iter().map(|x| x.inverse()).collect(), mid, balls: self.balls.iter().map(|b| at(b.0).w_axis.truncate()).collect() }
    }

    /// The parts that already hold this point in the rest pose do not count for it later.
    pub fn held_at_rest(&self, rest: &Placed, x: Vec3, mut skip: u128) -> u128 {
        while let Some(d) = rest.deep(x, skip) { skip |= 1 << d.part; }
        skip
    }
}

impl Grid {
    fn at(&self, p: Vec3) -> Option<(f32, Vec3)> {
        let q = (p - self.min) / self.step;
        if q.cmplt(Vec3::ZERO).any() || q.cmpge((self.dim - UVec3::ONE).as_vec3()).any() { return None; }
        let c = q.as_uvec3();
        let t = q - c.as_vec3();
        let i = (c.x + self.dim.x * (c.y + self.dim.y * c.z)) as usize;
        let (dx, dy, dz) = (1usize, self.dim.x as usize, (self.dim.x * self.dim.y) as usize);
        let g = |a: usize| self.v[i + a];
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let (x00, x10, x01, x11) = (lerp(g(0), g(dx), t.x), lerp(g(dy), g(dy + dx), t.x), lerp(g(dz), g(dz + dx), t.x), lerp(g(dz + dy), g(dz + dy + dx), t.x));
        let (y0, y1) = (lerp(x00, x10, t.y), lerp(x01, x11, t.y));
        let d = lerp(y0, y1, t.z);
        if d >= 0.0 { return Some((d, Vec3::ZERO)); }
        let gx = lerp(lerp(g(dx) - g(0), g(dy + dx) - g(dy), t.y), lerp(g(dz + dx) - g(dz), g(dz + dy + dx) - g(dz + dy), t.y), t.z);
        let gy = lerp(x10 - x00, x11 - x01, t.z);
        Some((d, Vec3::new(gx, gy, y1 - y0)))
    }
}

impl Placed<'_> {
    /// The deepest any part holds this point. `skip` has a bit for every part that does not count.
    pub fn deep(&self, x: Vec3, skip: u128) -> Option<Deep> {
        let mut best: Option<Deep> = None;
        for (k, g) in self.of.grids.iter().enumerate() {
            if skip >> g.part & 1 == 1 || self.mid[k].distance_squared(x) > g.rad * g.rad { continue; }
            if let Some((d, n)) = g.at(self.to[k].transform_point3(x)) {
                if d < 0.0 && best.as_ref().is_none_or(|b| -d > b.depth) { best = Some(Deep { depth: -d, out: self.to[k].inverse().transform_vector3(n).normalize_or(Vec3::Y), part: g.part, bone: g.bone }); }
            }
        }
        for (c, (bone, part, r)) in self.balls.iter().zip(&self.of.balls) {
            if skip >> part & 1 == 1 { continue; }
            let d = r - c.distance(x);
            if d > 0.0 && best.as_ref().is_none_or(|b| d > b.depth) { best = Some(Deep { depth: d, out: (x - *c).normalize_or(Vec3::Y), part: *part, bone: *bone }); }
        }
        best
    }
}

/// How deep, which way is out, in which part and on which of its bones.
pub struct Deep { pub depth: f32, pub out: Vec3, pub part: usize, pub bone: usize }

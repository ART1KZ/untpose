//! How deep a point sits in the body, answered in nanoseconds: one small grid of distances per bone, measured once.
use crate::{limb::World, model::Model, rig::Rig, touch::{Body, Kind, Solid}};
use glam::{Mat4, UVec3, Vec3};
use rayon::prelude::*;

struct Grid { bone: usize, part: usize, min: Vec3, step: f32, dim: UVec3, v: Vec<f32>, mid: Vec3, rad: f32 }

pub struct Fields { grids: Vec<Grid>, balls: Vec<(usize, usize, f32)>, rest: Vec<Mat4>,     /// Parts that only arms and held things have to respect as if they were solid: hair near the skull, a skirt, a bag.
    pub shells: u128 }

/// The fields standing in one pose.
pub struct Placed<'a> { of: &'a Fields, to: Vec<Mat4>, mid: Vec<Vec3>, balls: Vec<Vec3> }

impl Fields {
    pub fn of(m: &Model, r: &Rig, b: &Body) -> Fields {
        let rest = m.rest();
        let w = World::of(m, &rest);
        let shape = b.shape(m, &rest);
        let unit = r.height / 1.65;
        let mut jobs: Vec<(usize, usize, std::sync::Arc<Solid>, Vec<usize>)> = Vec::new(); // bone, part, surface, its own triangles
        let head = r.get("head");
        let mut shells = 0u128;
        for (p, part) in b.parts.iter().enumerate().take(120) {
            // Hair turns with the head and a skirt with the pelvis; seen from outside both are one closed volume.
            let holder = match part.kind { Kind::Hair => head, Kind::Cloth => m.nodes[part.bones[0]].parent, _ => None };
            let shell = holder.is_some();
            if part.kind != Kind::Solid && !shell { continue; }
            let (mut s, mut owner) = Solid::owned(m, part, &shape);
            if let Some(h) = holder {
                shells |= 1 << p;
                let c = w.at(h);
                let far = if part.kind == Kind::Hair { r.height * 0.17 } else { f32::MAX };
                owner = s.triangles().iter().map(|t| if t.iter().all(|v| v.distance(c + Vec3::Y * 0.06 * unit) < far) { h } else { usize::MAX }).collect();
            }
            let outer = s.outer(0.002 * unit);
            for (o, keep) in owner.iter_mut().zip(&outer) { if !keep { *o = usize::MAX; } }
            s.only(&outer);
            let s = std::sync::Arc::new(s);
            let mut bones: Vec<usize> = owner.iter().copied().filter(|x| *x != usize::MAX).collect();
            bones.sort_unstable();
            bones.dedup();
            for bone in bones { jobs.push((bone, p, s.clone(), owner.clone())); }
        }
        let grids: Vec<Grid> = jobs.par_iter().filter_map(|(bone, part, s, owner)| {
            let own: Vec<bool> = owner.iter().map(|o| o == bone).collect();
            let (mut a, mut z) = (Vec3::MAX, Vec3::MIN);
            for (t, o) in s.triangles().iter().zip(&own) { if *o { for v in t { a = a.min(*v); z = z.max(*v); } } }
            if a.x > z.x { return None; }
            let size = (z - a).max_element();
            let step = (size / 26.0).clamp(0.003 * unit, 0.011 * unit);
            let pad = Vec3::splat(step * 1.5);
            let (a, z) = (a - pad, z + pad);
            let dim = ((z - a) / step).ceil().as_uvec3() + UVec3::ONE;
            let n = (dim.x * dim.y * dim.z) as usize;
            let v: Vec<f32> = (0..n).into_par_iter().map(|i| {
                let i = i as u32;
                let c = UVec3::new(i % dim.x, i / dim.x % dim.y, i / dim.x / dim.y);
                let p = a + c.as_vec3() * step;
                let (d, _, k) = s.nearest_of(p, None);
                if own[k] { if s.holds(p) { return -d; } return d; }
                s.nearest_of(p, Some(&own)).0
            }).collect();
            if v.iter().all(|x| *x >= 0.0) { return None; }
            Some(Grid { bone: *bone, part: *part, min: a, step, dim, v, mid: (a + z) * 0.5, rad: (z - a).length() * 0.5 })
        }).collect();
        // Where two bones meet, bending opens a gap between their grids; a ball in the joint fills it.
        let mut balls = Vec::new();
        for (bone, part, s, _) in &jobs {
            if b.parts[*part].kind != Kind::Solid { continue; }
            let p = w.at(*bone);
            if s.holds(p) { balls.push((*bone, *part, s.nearest_of(p, None).0)); }
        }
        Fields { grids, balls, rest: w.m, shells }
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

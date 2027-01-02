//! How deep a point sits in the body, answered in nanoseconds: one small grid of distances per bone, measured once.
use crate::{
    limb::World,
    model::Model,
    rig::Rig,
    touch::{Body, Kind, Solid},
};
use glam::{Mat4, Quat, UVec3, Vec3};
use rayon::prelude::*;

/// Raised when the way of measuring changes, so that old files are not used.
const FORMAT: u32 = 6;

fn checksum(d: &[u8]) -> u64 {
    d.chunks(8).fold(0xcbf2_9ce4_8422_2325, |h: u64, c| {
        let mut b = [0u8; 8];
        b[..c.len()].copy_from_slice(c);
        (h ^ u64::from_le_bytes(b)).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23)
    })
}

struct Grid {
    bone: usize,
    part: usize,
    min: Vec3,
    step: f32,
    dim: UVec3,
    v: Vec<f32>,
    mid: Vec3,
    rad: f32,
    /// The deepest value in every block of `BLOCK` cells a side and one cell around it: where even that is no touch, no point of the block is one.
    low: Vec<f32>,
    blocks: UVec3,
}

const BLOCK: u32 = 4;

pub struct Fields {
    grids: Vec<Grid>,
    balls: Vec<(usize, usize, f32)>,
    /// The way back to where the bone of every grid is at rest.
    home: Vec<Mat4>,
    /// Parts that only arms and held things have to respect as if they were solid: hair near the skull, a skirt, a bag.
    pub shells: u128,
    /// The bone each of them is fixed to.
    pub holders: Vec<(usize, usize)>,
}

/// The fields standing in one pose.
pub struct Placed<'a> {
    of: &'a Fields,
    to: Vec<Mat4>,
    /// A ball around every grid: its middle and the square of its size.
    mid: Vec<(Vec3, f32)>,
    balls: Vec<Vec3>,
}

impl Fields {
    /// Measuring takes most of a second, so the result is kept until the shape of the model changes.
    pub fn of(m: &Model, r: &Rig, b: &Body) -> Fields {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        env!("CARGO_PKG_VERSION").hash(&mut h);
        FORMAT.hash(&mut h);
        // Everything the grids are measured from: the skin as it stands in the rest pose, its bones and its parts.
        let rest = m.world(&m.rest());
        let bits = |h: &mut std::hash::DefaultHasher, v: &[f32]| {
            for x in v {
                x.to_bits().hash(h);
            }
        };
        bits(&mut h, &[r.height]);
        for (mesh, shape) in m.meshes.iter().zip(b.shape(m, &m.rest())) {
            if b.parts.iter().any(|p| p.kind == Kind::Prop && p.bones.contains(&mesh.node)) {
                continue;
            }
            for p in shape {
                bits(&mut h, &p.to_array());
            }
            for s in &mesh.skin {
                for x in s {
                    x.0.hash(&mut h);
                    bits(&mut h, &[x.1]);
                }
            }
            mesh.tris.hash(&mut h);
        }
        for p in b.parts.iter().filter(|p| p.kind != Kind::Prop) {
            (&p.name, &p.bones, p.kind as u8).hash(&mut h);
            for i in &p.bones {
                bits(&mut h, &rest[*i].to_cols_array());
            }
        }
        let file = crate::files::notes().join("untpose-fields").join(format!("{:016x}.bin", h.finish()));
        if let Some(f) = std::fs::read(&file).ok().and_then(|d| Fields::unpack(&d, &rest, b.parts.len(), m.nodes.len()))
        {
            // Used today is kept longest.
            if let Ok(f) = std::fs::File::options().write(true).open(&file) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
            return f;
        }
        let f = Fields::measure(m, r, b);
        // Only a convenience: a full or read-only disk changes nothing.
        if let Some(folder) = file.parent()
            && std::fs::create_dir_all(folder).is_ok()
        {
            let mut all: Vec<_> = std::fs::read_dir(folder)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect();
            all.sort();
            for (_, p) in all.iter().take(all.len().saturating_sub(40)) {
                let _ = std::fs::remove_file(p);
            }
            let half = file.with_extension(crate::files::run().to_string());
            if std::fs::write(&half, f.pack()).is_ok() {
                let _ = std::fs::rename(&half, &file);
            }
        }
        f
    }

    fn pack(&self) -> Vec<u8> {
        let mut o: Vec<u8> = Vec::new();
        let int = |o: &mut Vec<u8>, v: usize| o.extend((v as u32).to_le_bytes());
        int(&mut o, self.grids.len());
        int(&mut o, self.balls.len());
        o.extend(self.shells.to_le_bytes());
        int(&mut o, self.holders.len());
        for (a, b) in &self.holders {
            int(&mut o, *a);
            int(&mut o, *b);
        }
        for (a, b, r) in &self.balls {
            int(&mut o, *a);
            int(&mut o, *b);
            o.extend(r.to_le_bytes());
        }
        for g in &self.grids {
            for v in [g.bone, g.part, g.dim.x as usize, g.dim.y as usize, g.dim.z as usize] {
                int(&mut o, v);
            }
            for v in [g.min.x, g.min.y, g.min.z, g.step, g.mid.x, g.mid.y, g.mid.z, g.rad].iter().chain(&g.v) {
                o.extend(v.to_le_bytes());
            }
        }
        let sum = checksum(&o);
        o.extend(sum.to_le_bytes());
        o
    }

    fn unpack(d: &[u8], rest: &[Mat4], parts: usize, nodes: usize) -> Option<Fields> {
        let (d, sum) = d.split_at_checked(d.len().checked_sub(8)?)?;
        if u64::from_le_bytes(sum.try_into().ok()?) != checksum(d) {
            return None;
        }
        let mut at = 0;
        let mut take = |n: usize| -> Option<&[u8]> {
            let s = d.get(at..at + n)?;
            at += n;
            Some(s)
        };
        let int = |s: &[u8]| s.try_into().ok().map(|b| u32::from_le_bytes(b) as usize);
        let real = |s: &[u8]| s.try_into().ok().map(f32::from_le_bytes);
        let (n, k) = (int(take(4)?)?, int(take(4)?)?);
        let shells = u128::from_le_bytes(take(16)?.try_into().ok()?);
        let mut holders = Vec::new();
        for _ in 0..int(take(4)?)? {
            holders.push((int(take(4)?)?, int(take(4)?)?));
        }
        let mut balls = Vec::new();
        for _ in 0..k {
            balls.push((int(take(4)?)?, int(take(4)?)?, real(take(4)?)?));
        }
        let mut grids = Vec::new();
        for _ in 0..n {
            let (bone, part) = (int(take(4)?)?, int(take(4)?)?);
            let dim = UVec3::new(int(take(4)?)? as u32, int(take(4)?)? as u32, int(take(4)?)? as u32);
            let mut f = [0.0f32; 8];
            for x in &mut f {
                *x = real(take(4)?)?;
            }
            let size = (dim.x as usize).checked_mul(dim.y as usize)?.checked_mul(dim.z as usize)?;
            let v: Vec<f32> =
                take(size.checked_mul(4)?)?.as_chunks().0.iter().map(|x| f32::from_le_bytes(*x)).collect();
            grids.push(
                Grid {
                    bone,
                    part,
                    dim,
                    min: Vec3::new(f[0], f[1], f[2]),
                    step: f[3],
                    mid: Vec3::new(f[4], f[5], f[6]),
                    rad: f[7],
                    v,
                    low: Vec::new(),
                    blocks: UVec3::ZERO,
                }
                .in_blocks(),
            );
        }
        // A file from another model or a broken one is measured again.
        (at == d.len()
            && grids.iter().all(|g| g.bone < nodes && g.part < parts)
            && balls.iter().all(|b| b.0 < nodes && b.1 < parts)
            && holders.iter().all(|h| h.0 < parts && h.1 < nodes)
            && grids.iter().all(|g| g.dim.min_element() >= 2))
        .then(|| Fields { home: grids.iter().map(|g| rest[g.bone].inverse()).collect(), grids, balls, shells, holders })
    }

    fn measure(m: &Model, r: &Rig, b: &Body) -> Fields {
        let rest = m.rest();
        let w = World::of(m, &rest);
        let shape = b.shape(m, &rest);
        let unit = r.unit();
        let mut jobs: Vec<(usize, usize, std::sync::Arc<(Solid, Solid)>, Vec<usize>)> = Vec::new(); // bone, part, surface, its own triangles
        let (mut shells, mut holders) = (0u128, Vec::new());
        for (p, part) in b.parts.iter().enumerate().take(128) {
            // Hair turns with the head and a skirt with the pelvis; seen from outside both are one closed volume.
            let holder = part.holder;
            let shell = holder.is_some();
            if part.kind != Kind::Solid && !shell {
                continue;
            }
            let (s, mut owner) = Solid::owned(m, part, &shape);
            if let Some(h) = holder {
                shells |= bit(p);
                holders.push((p, h));
                let c = w.at(h);
                let far = if part.kind == Kind::Hair { r.height * 0.17 } else { f32::MAX };
                owner = s
                    .triangles()
                    .iter()
                    .map(|t| if t.iter().all(|v| v.distance(c + Vec3::Y * 0.06 * unit) < far) { h } else { usize::MAX })
                    .collect();
            }
            let outer = s.outer(0.002 * unit);
            for (o, keep) in owner.iter_mut().zip(&outer) {
                if !keep {
                    *o = usize::MAX;
                }
            }
            // What is inside is told by the whole surface, how far away the outside is only by its outer skin.
            let skin = if outer.contains(&true) { s.some(|i| outer[i]) } else { s.some(|_| true) };
            let s = std::sync::Arc::new((s, skin));
            let mut bones: Vec<usize> = owner.iter().copied().filter(|x| *x != usize::MAX).collect();
            bones.sort_unstable();
            bones.dedup();
            for bone in bones {
                jobs.push((bone, p, s.clone(), owner.clone()));
            }
        }
        let grids: Vec<Grid> = jobs
            .par_iter()
            .filter_map(|(bone, part, s, owner)| {
                let (whole, skin) = &**s;
                let own = whole.some(|i| owner[i] == *bone);
                let (a, z) =
                    own.triangles().iter().flatten().fold((Vec3::MAX, Vec3::MIN), |x, v| (x.0.min(*v), x.1.max(*v)));
                if a.x > z.x {
                    return None;
                }
                let size = (z - a).max_element();
                let step = (size / 26.0).clamp(0.003 * unit, 0.011 * unit);
                let pad = Vec3::splat(step * 1.5);
                let (a, z) = (a - pad, z + pad);
                let dim = ((z - a) / step).ceil().as_uvec3() + UVec3::ONE;
                let n = (dim.x * dim.y * dim.z) as usize;
                let cell = |i: usize| {
                    let i = i as u32;
                    UVec3::new(i % dim.x, i / dim.x % dim.y, i / dim.x / dim.y)
                };
                let spot = |i: usize| a + cell(i).as_vec3() * step;
                let inside: Vec<bool> = (0..n).into_par_iter().map(|i| whole.holds(spot(i))).collect();
                // Exact distances matter inside and right at the skin; further out it is enough to know that it is outside.
                let v: Vec<f32> = (0..n)
                    .into_par_iter()
                    .map(|i| {
                        let c = cell(i);
                        if !inside[i] {
                            let near = |k: u32, m: u32| k.saturating_sub(1)..(k + 2).min(m);
                            let edge = near(c.z, dim.z).any(|z| {
                                near(c.y, dim.y)
                                    .any(|y| near(c.x, dim.x).any(|x| inside[(x + dim.x * (y + dim.y * z)) as usize]))
                            });
                            return if edge { own.nearest(spot(i)).0 } else { step * 2.0 };
                        }
                        let d = own.nearest(spot(i)).0;
                        if skin.nearer(spot(i), d * 0.9999) { d } else { -d }
                    })
                    .collect();
                if v.iter().all(|x| *x >= 0.0) {
                    return None;
                }
                Some(
                    Grid {
                        bone: *bone,
                        part: *part,
                        min: a,
                        step,
                        dim,
                        v,
                        mid: (a + z) * 0.5,
                        rad: (z - a).length() * 0.5,
                        low: Vec::new(),
                        blocks: UVec3::ZERO,
                    }
                    .in_blocks(),
                )
            })
            .collect();
        // Where two bones meet, bending opens a gap between their grids; a ball in the joint fills it.
        let mut balls = Vec::new();
        for (bone, part, s, _) in &jobs {
            if b.parts[*part].kind != Kind::Solid {
                continue;
            }
            let p = w.at(*bone);
            if s.0.holds(p) {
                balls.push((*bone, *part, s.1.nearest(p).0));
            }
        }
        Fields { home: grids.iter().map(|g| w.m[g.bone].inverse()).collect(), grids, balls, shells, holders }
    }

    /// The bones that carry something of a body.
    pub fn bones(&self) -> impl Iterator<Item = usize> + '_ {
        self.grids.iter().map(|g| g.bone).chain(self.balls.iter().map(|b| b.0))
    }

    /// The bones that carry these parts.
    pub fn carriers(&self, parts: u128) -> Vec<usize> {
        self.grids.iter().filter(|g| parts & bit(g.part) != 0).map(|g| g.bone).collect()
    }

    pub fn place(&self, w: &World) -> Placed<'_> {
        self.place_by(&|i| w.m[i])
    }

    /// For a moment between two frames only the bones that carry a grid are asked for.
    pub fn place_by(&self, at: &dyn Fn(usize) -> Mat4) -> Placed<'_> {
        let mut p = Placed { of: self, to: Vec::new(), mid: Vec::new(), balls: Vec::new() };
        p.stand(at);
        p
    }

    /// The parts that already hold this point in the rest pose do not count for it later.
    pub fn held_at_rest(&self, rest: &Placed, x: Vec3, mut skip: u128) -> u128 {
        while let Some(d) = rest.deep(x, skip) {
            skip |= bit(d.part);
        }
        skip
    }
}

impl Grid {
    fn in_blocks(mut self) -> Grid {
        self.blocks = UVec3::new(self.dim.x.div_ceil(BLOCK), self.dim.y.div_ceil(BLOCK), self.dim.z.div_ceil(BLOCK));
        let of = |b: u32, n: u32| (b * BLOCK).saturating_sub(1)..(b * BLOCK + BLOCK + 2).min(n);
        for z in 0..self.blocks.z {
            for y in 0..self.blocks.y {
                for x in 0..self.blocks.x {
                    let mut low = f32::MAX;
                    for k in of(z, self.dim.z) {
                        for j in of(y, self.dim.y) {
                            let row = self.dim.x * (j + self.dim.y * k);
                            let i = of(x, self.dim.x);
                            low = self.v[(row + i.start) as usize..(row + i.end) as usize]
                                .iter()
                                .fold(low, |a, b| a.min(*b));
                        }
                    }
                    self.low.push(low);
                }
            }
        }
        self
    }

    /// Where a point is, counted in cells.
    fn cell(&self, p: Vec3) -> Option<Vec3> {
        let q = (p - self.min) / self.step;
        (!q.cmplt(Vec3::ZERO).any() && !q.cmpge((self.dim - UVec3::ONE).as_vec3()).any()).then_some(q)
    }

    /// Whether anything in the block around this cell may be deeper than `most`; a hair more, for what is computed another way is rounded another way.
    fn may(&self, cell: Vec3, most: f32) -> bool {
        let b = cell.as_uvec3() / BLOCK;
        self.low[(b.x + self.blocks.x * (b.y + self.blocks.y * b.z)) as usize] < most + 1e-4 * self.step
    }

    fn at(&self, p: Vec3) -> Option<(f32, Vec3)> {
        self.cell(p).map(|q| self.value(q, 0.0))
    }

    /// How far the skin is, less than nothing inside. The way out is told only for points that are deep in or closer to the skin than `air`.
    fn value(&self, q: Vec3, air: f32) -> (f32, Vec3) {
        let c = q.as_uvec3();
        let t = q - c.as_vec3();
        let i = (c.x + self.dim.x * (c.y + self.dim.y * c.z)) as usize;
        let (dx, dy, dz) = (1usize, self.dim.x as usize, (self.dim.x * self.dim.y) as usize);
        let g = |a: usize| self.v[i + a];
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let (x00, x10, x01, x11) = (
            lerp(g(0), g(dx), t.x),
            lerp(g(dy), g(dy + dx), t.x),
            lerp(g(dz), g(dz + dx), t.x),
            lerp(g(dz + dy), g(dz + dy + dx), t.x),
        );
        let (y0, y1) = (lerp(x00, x10, t.y), lerp(x01, x11, t.y));
        let d = lerp(y0, y1, t.z);
        if d >= air {
            return (d, Vec3::ZERO);
        }
        let gx = lerp(
            lerp(g(dx) - g(0), g(dy + dx) - g(dy), t.y),
            lerp(g(dz + dx) - g(dz), g(dz + dy + dx) - g(dz + dy), t.y),
            t.z,
        );
        let gy = lerp(x10 - x00, x11 - x01, t.z);
        (d, Vec3::new(gx, gy, y1 - y0))
    }
}

impl Placed<'_> {
    /// The same fields in another pose.
    pub fn stand(&mut self, at: &dyn Fn(usize) -> Mat4) {
        self.to.clear();
        self.mid.clear();
        for (g, home) in self.of.grids.iter().zip(&self.of.home) {
            let from = at(g.bone) * *home;
            self.to.push(from.inverse());
            self.mid.push((from.transform_point3(g.mid), g.rad * g.rad));
        }
        self.balls.clear();
        self.balls.extend(self.of.balls.iter().map(|b| at(b.0).w_axis.truncate()));
    }

    /// The deepest any part holds this point. `skip` has a bit for every part that does not count.
    pub fn deep(&self, x: Vec3, skip: u128) -> Option<Deep> {
        self.worst(x, skip, |_| 0.0)
    }

    /// The part that holds the point deepest beyond what is `free` in it. The depth told is what is too much.
    pub fn worst(&self, x: Vec3, skip: u128, free: impl Fn(usize) -> f32) -> Option<Deep> {
        self.pick(x, 0..self.mid.len(), 0..self.balls.len(), skip, 0.0, free)
    }

    /// Only what can be reached within `far` of `c`. Whoever asks about many points of one place asks this first.
    pub fn near(&self, c: Vec3, far: f32, skip: u128) -> Near<'_> {
        let close = |x: Vec3, r: f32| x.distance_squared(c) <= (r + far) * (r + far);
        Near {
            all: self,
            grids: self
                .of
                .grids
                .iter()
                .enumerate()
                .filter(|(k, g)| skip & bit(g.part) == 0 && close(self.mid[*k].0, g.rad))
                .map(|x| x.0 as u32)
                .collect(),
            balls: self
                .of
                .balls
                .iter()
                .enumerate()
                .filter(|(k, b)| skip & bit(b.1) == 0 && close(self.balls[*k], b.2))
                .map(|x| x.0 as u32)
                .collect(),
        }
    }

    /// How close outside of which part a point is, up to `most`.
    pub fn beside(&self, x: Vec3, most: f32) -> Vec<(usize, f32)> {
        let mut out: Vec<(usize, f32)> = Vec::new();
        for (k, g) in self.of.grids.iter().enumerate() {
            if self.beyond(k, x) {
                continue;
            }
            let Some((d, _)) = g.at(self.to[k].transform_point3(x)) else { continue };
            if d < 0.0 || d >= most {
                continue;
            }
            match out.iter_mut().find(|p| p.0 == g.part) {
                Some(p) => p.1 = p.1.min(d),
                None => out.push((g.part, d)),
            }
        }
        out
    }

    /// Where a point has gone that was fixed to a bone when the body stood as in `before`.
    pub fn carried(&self, before: &Placed, bone: usize, x: Vec3) -> Vec3 {
        self.of
            .grids
            .iter()
            .position(|g| g.bone == bone)
            .map_or(x, |k| self.to[k].inverse().transform_point3(before.to[k].transform_point3(x)))
    }

    /// How a bone is turned against its rest.
    /// A point of the room as the bone has it; nothing for a bone that carries no skin.
    pub fn inside(&self, bone: usize, x: Vec3) -> Option<Vec3> {
        self.of.grids.iter().position(|g| g.bone == bone).map(|k| self.to[k].transform_point3(x))
    }
    /// And where such a point is in the room.
    pub fn outside(&self, bone: usize, x: Vec3) -> Option<Vec3> {
        self.of.grids.iter().position(|g| g.bone == bone).map(|k| self.to[k].inverse().transform_point3(x))
    }
    pub fn turned(&self, bone: usize) -> Quat {
        self.of
            .grids
            .iter()
            .position(|g| g.bone == bone)
            .map_or(Quat::IDENTITY, |k| self.to[k].inverse().to_scale_rotation_translation().1)
    }

    /// Whether the point is out of reach of a grid.
    fn beyond(&self, k: usize, x: Vec3) -> bool {
        let (mid, most) = self.mid[k];
        mid.distance_squared(x) > most
    }

    /// The part that holds the point deepest, and which way is out of it.
    fn pick(
        &self,
        x: Vec3,
        grids: impl Iterator<Item = usize>,
        balls: impl Iterator<Item = usize>,
        skip: u128,
        air: f32,
        free: impl Fn(usize) -> f32,
    ) -> Option<Deep> {
        self.deepest::<true>(x, grids, balls, skip, air, free).map(|(which, depth, n, whole)| match which {
            Ok(k) => Deep {
                depth,
                whole,
                out: self.to[k].inverse().transform_vector3(n).normalize_or(Vec3::Y),
                part: self.of.grids[k].part,
                bone: self.of.grids[k].bone,
            },
            Err(k) => {
                Deep { depth, whole, out: n.normalize_or(Vec3::Y), part: self.of.balls[k].1, bone: self.of.balls[k].0 }
            }
        })
    }

    /// Which grid (`Ok`) or ball (`Err`) that is, how much too deep the point is there, the way out in the space of the grid if `OUT` asks for it, and how
    /// deep it is altogether. The bits of a mask are compared only for grids that are near enough.
    fn deepest<const OUT: bool>(
        &self,
        x: Vec3,
        grids: impl Iterator<Item = usize>,
        balls: impl Iterator<Item = usize>,
        skip: u128,
        air: f32,
        free: impl Fn(usize) -> f32,
    ) -> Option<(Result<usize, usize>, f32, Vec3, f32)> {
        let mut best: Option<(Result<usize, usize>, f32, Vec3, f32)> = None;
        for k in grids {
            if self.beyond(k, x) {
                continue;
            }
            let g = &self.of.grids[k];
            if skip & bit(g.part) != 0 {
                continue;
            }
            let free = free(g.part);
            let Some(cell) = g.cell(self.to[k].transform_point3(x)).filter(|c| g.may(*c, air.min(-free))) else {
                continue;
            };
            let (d, n) = g.value(cell, if OUT { air } else { f32::MIN });
            let over = -d - free;
            if d < air && over > 0.0 && best.is_none_or(|b| over > b.1) {
                best = Some((Ok(k), over, n, -d));
            }
        }
        for k in balls {
            let (c, (_, part, r)) = (self.balls[k], &self.of.balls[k]);
            if c.distance_squared(x) > (r + air) * (r + air) * 1.0001 || skip & bit(*part) != 0 {
                continue;
            }
            let d = r - c.distance(x);
            let over = d - free(*part);
            if d > -air && over > 0.0 && best.is_none_or(|b| over > b.1) {
                best = Some((Err(k), over, x - c, d));
            }
        }
        best
    }
}

/// The few parts of a body around one place.
pub struct Near<'a> {
    all: &'a Placed<'a>,
    grids: Vec<u32>,
    balls: Vec<u32>,
}

impl Near<'_> {
    pub fn worst(&self, x: Vec3, skip: u128, free: impl Fn(usize) -> f32) -> Option<Deep> {
        self.all.pick(
            x,
            self.grids.iter().map(|k| *k as usize),
            self.balls.iter().map(|k| *k as usize),
            skip,
            0.0,
            free,
        )
    }

    /// The same for something that keeps a distance: `free` may be less than nothing, but not less than `-air`, and the way out is told outside too.
    pub fn touches(&self, x: Vec3, air: f32, free: impl Fn(usize) -> f32) -> Option<Deep> {
        self.all.pick(x, self.grids.iter().map(|k| *k as usize), self.balls.iter().map(|k| *k as usize), 0, air, free)
    }

    /// What a point can meet on a straight way along `v`, and from where to where. Nothing else has to be asked on that way.
    pub fn along(&self, x: Vec3, v: Vec3, out: &mut Way) {
        out.0.clear();
        let a = v.length_squared().max(1e-12);
        let mut add = |k: Result<usize, usize>, c: Vec3, r: f32| {
            let m = x - c;
            let (b, c) = (m.dot(v), m.length_squared() - r * r * 1.001);
            let d = b * b - a * c;
            if d >= 0.0 {
                let d = d.sqrt();
                out.0.push((k, (-b - d) / a - 1e-3 * r, (-b + d) / a + 1e-3 * r));
            }
        };
        for k in &self.grids {
            let k = *k as usize;
            add(Ok(k), self.all.mid[k].0, self.all.of.grids[k].rad);
        }
        for k in &self.balls {
            let k = *k as usize;
            add(Err(k), self.all.balls[k], self.all.of.balls[k].2);
        }
    }

    /// On which of these steps along the way, a bit for each, the point may be deeper in something than what is `free`. On all others it surely is not: that
    /// is seen in blocks of the grids, at a tenth of the price.
    pub fn steps(&self, way: &Way, x: Vec3, v: Vec3, fars: &[f32], free: f32) -> u64 {
        let mut may = 0;
        for (which, from, to) in &way.0 {
            let on = fars.iter().enumerate().filter(|f| from <= f.1 && f.1 <= to);
            match which {
                Ok(k) => {
                    let (g, there) = (&self.all.of.grids[*k], &self.all.to[*k]);
                    let (start, go) =
                        ((there.transform_point3(x) - g.min) / g.step, there.transform_vector3(v) / g.step);
                    let end = (g.dim - UVec3::ONE).as_vec3();
                    for (i, far) in on {
                        let q = start + go * *far;
                        let close = q.cmpgt(Vec3::NEG_ONE).all() && q.cmplt(end + Vec3::ONE).all();
                        if close && g.may(q.clamp(Vec3::ZERO, end), 0.0f32.min(-free)) {
                            may |= 1 << i;
                        }
                    }
                }
                Err(_) => on.for_each(|(i, _)| may |= 1 << i),
            }
        }
        may
    }

    /// On which bone a point that has gone `far` on a way found by `along` is deepest, if it is deeper there than what is `free`.
    pub fn bone_on(&self, way: &Way, far: f32, x: Vec3, free: f32) -> Option<usize> {
        let here = || way.0.iter().filter(move |w| w.1 <= far && far <= w.2);
        let (grids, balls) = (here().filter_map(|w| w.0.ok()), here().filter_map(|w| w.0.err()));
        let deepest = self.all.deepest::<false>(x, grids, balls, 0, 0.0, |_| free)?;
        Some(match deepest.0 {
            Ok(k) => self.all.of.grids[k].bone,
            Err(k) => self.all.of.balls[k].0,
        })
    }

    /// Is the point deeper in any of them than it may be, or, where that is less than nothing, closer to its skin? The first
    /// one is enough. How far away the skin is, is known for the first centimetre.
    pub fn holds(&self, x: Vec3, free: impl Fn(usize) -> f32) -> bool {
        self.grids.iter().any(|k| {
            let k = *k as usize;
            let g = &self.all.of.grids[k];
            !self.all.beyond(k, x) && g.at(self.all.to[k].transform_point3(x)).is_some_and(|(d, _)| -d > free(g.part))
        }) || self.balls.iter().any(|k| {
            let (_, part, r) = self.all.of.balls[*k as usize];
            let d = r - self.all.balls[*k as usize].distance(x);
            d > free(part)
        })
    }
}

/// Grids (`Ok`) and balls (`Err`) on a straight way, each with the stretch where it is met.
#[derive(Default)]
pub struct Way(Vec<(Result<usize, usize>, f32, f32)>);

impl Way {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The bit of a part in a mask. Bodies with more parts than bits exist only in theory; the last parts are then not felt.
pub fn bit(part: usize) -> u128 {
    1u128.checked_shl(part as u32).unwrap_or(0)
}

#[derive(Clone, Copy)]
/// How deep, which way is out, in which part and on which of its bones.
pub struct Deep {
    pub depth: f32,
    /// The same without what was free.
    pub whole: f32,
    pub out: Vec3,
    pub part: usize,
    pub bone: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The blocks only save time: where they say that nothing can be touched, every single value of the grids says so too.
    #[test]
    fn what_a_block_rules_out_is_no_touch() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        let w = World::of(&m, &m.rest());
        let placed = fields.place(&w);
        let near = placed.near(w.at(r.roles["hips"]), 3.0 * r.height, 0);
        let fars: Vec<f32> = (0..33).map(|i| i as f32 * 0.004 * r.unit()).collect();
        let free = 0.006 * r.unit();
        let touched = |p: Vec3| {
            let grids = fields.grids.iter().zip(&placed.to);
            grids.into_iter().any(|(g, to)| g.at(to.transform_point3(p)).is_some_and(|(d, _)| -d > free))
                || fields.balls.iter().zip(&placed.balls).any(|(b, at)| b.2 - at.distance(p) > free)
        };
        let mut seed = 5u64;
        let mut dice = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f32 / (1u64 << 31) as f32 - 0.5
        };
        let (mut way, mut inside, mut spared) = (Way::default(), 0, 0);
        for _ in 0..4000 {
            let x = Vec3::new(dice() * 0.9, dice() + 0.5, dice() * 0.4) * r.height;
            let v = Vec3::new(dice(), dice(), dice()).normalize_or(Vec3::X);
            near.along(x, v, &mut way);
            let may = near.steps(&way, x, v, &fars, free);
            for (i, far) in fars.iter().enumerate() {
                let p = x + v * *far;
                let truth = touched(p);
                assert!(!truth || may >> i & 1 == 1, "step {i} from {x} along {v} is ruled out and touches");
                assert_eq!(near.bone_on(&way, *far, p, free).is_some(), truth, "step {i} from {x} along {v}");
                assert_eq!(near.worst(p, 0, |_| free).is_some(), truth, "{p}");
                inside += usize::from(truth);
                spared += usize::from(may >> i & 1 == 0);
            }
        }
        assert!(inside > 2000 && spared > 100_000, "{inside} steps inside, {spared} spared");
    }
}

//! Keeps arms and legs out of everything else: up to a touch, no further, and always past the same side.
//!
//! The clip is looked at three times as often as it is stored, so nothing slips through between two frames.
use crate::{arms::{ease, path_by}, field::{Fields, Placed}, limb::{World, set_rot}, model::{Clip, Model, Pose}, rig::Rig, touch::{Body, Kind}};
use glam::{Mat3, Quat, Vec3};
use rayon::prelude::*;

const FINE: usize = 3;

struct Limb { bones: [usize; 3], arm: bool, points: Vec<Point>, limits: [Vec<f32>; 4] }
/// A point of skin: which stretch of the limb carries it, the bone it moves with and the parts that already held it at rest.
struct Point { part: u8, bone: usize, at: Vec3, skip: u128 }

/// One moment of a limb: its three joints and its skin.
struct Now { s: Vec3, e: Vec3, h: Vec3, bent: f32, skin: Vec<Vec3> }

#[derive(Clone, Copy, Default, Debug)]
struct Fix { turn: f32, shift: Vec3 }

fn limbs(m: &Model, r: &Rig, b: &Body, fields: &Fields) -> Vec<Limb> {
    let rest = m.rest();
    let w = World::of(m, &rest);
    let placed = fields.place(&w);
    let shape = b.shape(m, &rest);
    let unit = r.height / 1.65;
    let part_of = |bone: usize| b.parts.iter().position(|p| p.bones.contains(&bone));
    let mut out = Vec::new();
    for (names, arm) in [(["arm.l", "forearm.l", "hand.l"], true), (["arm.r", "forearm.r", "hand.r"], true), (["thigh.l", "shin.l", "foot.l"], false), (["thigh.r", "shin.r", "foot.r"], false)] {
        let ids: Vec<usize> = names.iter().filter_map(|n| r.get(n)).collect();
        let Ok(bones) = <[usize; 3]>::try_from(ids) else { continue };
        let own: Vec<usize> = bones.iter().filter_map(|x| part_of(*x)).collect();
        if own.len() < 3 { continue; }
        // The thing in the hand belongs to the limb that holds it.
        let held = b.parts.iter().position(|p| p.kind == Kind::Prop && { let mut k = Some(p.bones[0]); while let Some(i) = k { if i == bones[2] { break; } k = m.nodes[i].parent; } k.is_some() });
        let mine: u128 = own.iter().fold(0, |x, p| x | 1 << p);
        let (root, bend) = (w.at(bones[0]), w.at(bones[1]));
        let mut points = Vec::new();
        for (k, p) in own.iter().copied().chain(held).enumerate() {
            let cell = r.height * if k == 2 && arm { 0.008 } else { 0.012 };
            let mut seen = std::collections::HashSet::new();
            for v in &b.parts[p].verts {
                let x = shape[v.0 as usize][v.1 as usize];
                // The first third next to the shoulder or hip always presses against the body.
                if k == 0 && (x - root).dot(bend - root) < (bend - root).length_squared() * 0.38 { continue; }
                let key = (x / cell).floor().as_ivec3();
                if !seen.insert((key.x, key.y, key.z)) { continue; }
                let skip = fields.held_at_rest(&placed, x, mine);
                let mesh = &m.meshes[v.0 as usize];
                let bone = mesh.skin.get(v.1 as usize).map_or(mesh.node, |s| s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(mesh.node, |x| x.0 as usize));
                points.push(Point { part: k.min(3) as u8, bone, at: w.m[bone].inverse().transform_point3(x), skip });
            }
        }
        // How deep is still a touch: flesh gives way, hair gives way more, steel does not.
        let limits = std::array::from_fn(|k| (0..b.parts.len()).map(|q| {
            if Some(q) == fields.hair { return 0.02 * unit; }
            if k == 3 { return 0.002 * unit; }
            if b.joined[own[k]][q] { 0.028 * unit } else { 0.006 * unit }
        }).collect());
        out.push(Limb { bones, arm, points, limits });
    }
    out
}

impl Limb {
    fn now(&self, w: &World) -> Now {
        let (s, e, h) = (w.at(self.bones[0]), w.at(self.bones[1]), w.at(self.bones[2]));
        let axis = (h - s).normalize_or(Vec3::Y);
        let out = (e - s) - axis * (e - s).dot(axis);
        Now { s, e, h, bent: (out.length() / (s.distance(e) * 0.25)).min(1.0), skin: self.points.iter().map(|p| w.m[p.bone].transform_point3(p.at)).collect() }
    }

    /// How the three bones turn and where the joints go when the end is shifted and the elbow or knee swings around.
    fn bend(n: &Now, x: Fix) -> (Quat, Quat, Vec3, Vec3) {
        let (l1, l2) = (n.s.distance(n.e), n.e.distance(n.h));
        let to = n.h + x.shift - n.s;
        let d = to.length().clamp((l1 - l2).abs() * 1.02 + 1e-4, (l1 + l2) * 0.9985);
        let dir = to.normalize_or(Vec3::NEG_Y);
        let line = (n.h - n.s).normalize_or(Vec3::NEG_Y);
        let b0 = n.e - n.s - line * (n.e - n.s).dot(line);
        let b0 = if b0.length() < 1e-4 * (l1 + l2) { line.any_orthonormal_vector() } else { b0 };
        let b = Quat::from_rotation_arc(line, dir) * b0;
        let b = Quat::from_axis_angle(dir, x.turn) * (b - dir * b.dot(dir)).normalize_or(dir.any_orthonormal_vector());
        let u = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
        let e = n.s + dir * u + b * (l1 * l1 - u * u).max(0.0).sqrt();
        let h = n.s + dir * d;
        let turn = |u0: Vec3, v0: Vec3, u1: Vec3, v1: Vec3| {
            let f = |u: Vec3, v: Vec3| { let z = u.cross(v).normalize_or_zero(); Mat3::from_cols(u, z.cross(u), z) };
            if u0.cross(v0).length() < 1e-4 || u1.cross(v1).length() < 1e-4 { Quat::from_rotation_arc(u0, u1) } else { Quat::from_mat3(&(f(u1, v1) * f(u0, v0).transpose())) }
        };
        let (u0, v0) = ((n.e - n.s).normalize_or_zero(), (n.h - n.e).normalize_or_zero());
        let (u1, v1) = ((e - n.s).normalize_or_zero(), (h - e).normalize_or_zero());
        (turn(u0, v0, u1, v1), turn(v0, u0, v1, u1), e, h)
    }

    /// The worst excess over a touch and the way out of it.
    fn worst(&self, n: &Now, x: Fix, p: &Placed) -> (f32, Vec3) {
        let still = x.turn == 0.0 && x.shift == Vec3::ZERO;
        let (q1, q2, e, h) = if still { (Quat::IDENTITY, Quat::IDENTITY, n.e, n.h) } else { Self::bend(n, x) };
        let mut worst = (0.0f32, Vec3::ZERO);
        for (k, v) in self.points.iter().zip(&n.skin) {
            let v = match k.part { 0 => n.s + q1 * (*v - n.s), 1 => e + q2 * (*v - n.e), _ => h + (*v - n.h) };
            if let Some((d, out, q)) = p.deep(v, k.skip) {
                let over = d - self.limits[k.part as usize][q];
                if over > worst.0 { worst = (over, out); }
            }
        }
        worst
    }

    fn put(&self, m: &Model, p: &mut Pose, x: Fix) {
        if x.turn.abs() < 1e-4 && x.shift.length() < 1e-5 { return; }
        let w = World::of(m, p);
        let (q1, q2, ..) = Self::bend(&self.now(&w), x);
        let (a, b, c) = (q1 * w.rot(self.bones[0]), q2 * w.rot(self.bones[1]), w.rot(self.bones[2]));
        set_rot(m, p, &w, self.bones[0], a);
        let w = World::of(m, p);
        set_rot(m, p, &w, self.bones[1], b);
        let w = World::of(m, p);
        set_rot(m, p, &w, self.bones[2], c);
    }
}

fn between(a: &Pose, b: &Pose, t: f32) -> Pose {
    let mut p = a.clone();
    for (x, y) in p.local.iter_mut().zip(&b.local) { x.r = x.r.slerp(y.r, t); x.t = x.t.lerp(y.t, t); }
    p
}

/// What a limb may do to get out of the way.
#[derive(Clone, Copy, PartialEq)]
pub enum Free { All, ArmsTurn }

/// Elbows and knees swing first, hands and feet move as little as they can. Returns how many limbs had to be moved.
pub fn clear(m: &Model, r: &Rig, c: &mut Clip, b: &Body, fields: &Fields, free: Free) -> usize {
    let all = limbs(m, r, b, fields);
    let n = c.frames.len();
    let fine = (n - 1) * FINE + 1;
    let fps = c.fps * FINE as f32;
    let unit = r.height / 1.65;
    let mut moved = 0;
    for l in all.iter().filter(|l| l.arm || free == Free::All) {
        let worlds: Vec<World> = (0..fine).into_par_iter().map(|i| { let (f, k) = (i / FINE, i % FINE); if k == 0 { World::of(m, &c.frames[f]) } else { World::of(m, &between(&c.frames[f], &c.frames[f + 1], k as f32 / FINE as f32)) } }).collect();
        let placed: Vec<Placed> = worlds.par_iter().map(|w| fields.place(w)).collect();
        let now: Vec<Now> = worlds.par_iter().map(|w| l.now(w)).collect();
        let mut fix = vec![Fix::default(); fine];
        let depth = |fix: &[Fix]| -> Vec<(f32, Vec3)> { (0..fine).into_par_iter().map(|i| l.worst(&now[i], fix[i], &placed[i])).collect() };
        let first = depth(&fix);
        if first.iter().all(|x| x.0 <= 0.0) { continue; }
        moved += 1;
        // Elbow or knee: the calmest path of angles that keeps out as much as possible.
        const K: usize = 21;
        let step = if l.arm { 0.14 } else { 0.05 };
        let angle = |i: usize| (i as f32 - (K / 2) as f32) * step;
        let near: Vec<bool> = { let k = (fps * 0.25) as usize; (0..fine).map(|i| (i.saturating_sub(k)..(i + k + 1).min(fine)).any(|j| first[j].0 > 0.0)).collect() };
        let cost: Vec<[f32; K]> = (0..fine).into_par_iter().map(|i| std::array::from_fn(|a| {
            let g = angle(a);
            let d = if near[i] { l.worst(&now[i], Fix { turn: g, shift: Vec3::ZERO }, &placed[i]).0 } else { 0.0 };
            d / unit * 55.0 + g.abs() * if l.arm { 0.3 } else { 0.8 } * now[i].bent
        })).collect();
        let pace = fps / 30.0;
        let way = path_by(&cost, &|_, a, z| { let d = (angle(a) - angle(z)).abs() * pace; 1.2 * d * d / pace });
        let turn: Vec<f32> = way.into_iter().map(angle).collect();
        let turn = smooth(&turn, (fps * 0.07) as usize);
        for (x, t) in fix.iter_mut().zip(&turn) { x.turn = *t; }
        // What is left has to move: for every event one direction, held from its start to its end.
        if free == Free::All {
            for round in 0..4 {
                let left = depth(&fix);
                let runs = runs(&left.iter().map(|x| x.0 > 0.001 * unit).collect::<Vec<_>>(), (fps * 0.1) as usize);
                if runs.is_empty() { break; }
                let mut add = vec![Vec3::ZERO; fine];
                for (a, z) in runs {
                    let look: Vec<usize> = { let k = ((z - a) / 10).max(1); (a..=z).step_by(k).chain([z]).collect() };
                    let mean = look.iter().map(|i| left[*i].1 * left[*i].0).sum::<Vec3>().normalize_or(Vec3::Y);
                    let mut ways = vec![mean];
                    for x in -1..=1 { for y in -1..=1 { for z in -1..=1 { let v = Vec3::new(x as f32, y as f32, z as f32); if v != Vec3::ZERO { ways.push(v.normalize()); } } } }
                    // A foot goes around, not into the ground.
                    if !l.arm { ways.retain(|v| v.y > -0.1); }
                    let need = |i: usize, v: Vec3| -> f32 {
                        for s in [0.0, 0.01, 0.02, 0.03, 0.045, 0.06, 0.08, 0.1, 0.13, 0.17, 0.21] {
                            if l.worst(&now[i], Fix { turn: fix[i].turn, shift: fix[i].shift + v * s * unit }, &placed[i]).0 <= 0.0 { return s * unit; }
                        }
                        0.6 * unit
                    };
                    let best = ways.par_iter().map(|v| {
                        let s: Vec<f32> = look.iter().map(|i| need(*i, *v)).collect();
                        (s.iter().sum::<f32>() / s.len() as f32 + s.iter().fold(0.0, |a: f32, b| a.max(*b)), *v)
                    }).min_by(|a, b| a.0.total_cmp(&b.0));
                    let Some((_, v)) = best else { continue };
                    let sizes: Vec<f32> = (a..=z).into_par_iter().map(|i| need(i, v)).collect();
                    for (k, s) in sizes.iter().enumerate() { if *s < 0.5 * unit { add[a + k] = v * (*s + 0.002 * unit); } }
                }
                let reach = (fps * if round == 0 { 0.16 } else { 0.1 }) as usize;
                let add = ease(&add, &|v: Vec3| v.length(), Vec3::ZERO, reach);
                for (x, v) in fix.iter_mut().zip(add) { x.shift = (x.shift + v).clamp_length_max(0.3 * unit); }
            }
        }
        for (f, p) in c.frames.iter_mut().enumerate() { l.put(m, p, fix[f * FINE]); }
    }
    moved
}

fn smooth(v: &[f32], k: usize) -> Vec<f32> {
    let mut v = v.to_vec();
    for _ in 0..2 {
        let old = v.clone();
        for i in 0..v.len() {
            let (a, z) = (i.saturating_sub(k), (i + k).min(v.len() - 1));
            v[i] = old[a..=z].iter().sum::<f32>() / (z - a + 1) as f32;
        }
    }
    v
}

fn runs(on: &[bool], gap: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, x) in on.iter().enumerate() {
        if !x { continue; }
        match out.last_mut() { Some(r) if i - r.1 <= gap => r.1 = i, _ => out.push((i, i)) }
    }
    out
}

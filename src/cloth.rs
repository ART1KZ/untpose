//! Hair, skirts, tails and straps: every chain of bones nobody animates follows the body and stays out of it.
use crate::{field::{Fields, Near, Placed, bit}, limb::World, model::{Clip, Model}, rig::Rig, touch::{self, Body, Kind}};
use glam::{Mat4, Quat, Vec3};
use rayon::prelude::*;

struct Chain { bones: Vec<usize>, parent: usize, ring: bool, inside: u128, trunk: u128, next: Option<usize>, rest: Vec<Vec3>,
    /// The bone whose turn the chain follows. For a strip of a skirt that is the pelvis, even if the file ties it to a thigh.
    hold: usize,
    /// The axis a strip of a skirt opens around, in the space of its parent at rest, and where around the body it hangs.
    hinge: Vec3, around: f32,
    /// The way straight out from the body and the way up there, in the same space.
    away: Vec3, up: Vec3 }

fn chains(m: &Model, r: &Rig, b: &Body) -> Vec<Chain> {
    let w = World::of(m, &m.rest());
    let loose = |i: usize| r.loose.contains(&i);
    let used: Vec<bool> = { // Only bones that move some skin are worth the time.
        let mut u = vec![false; m.nodes.len()];
        for mesh in &m.meshes { for s in &mesh.skin { for x in s { if x.1 > 0.02 { u[x.0 as usize] = true; } } } }
        u
    };
    // A bone from which several strands start only holds them, and so does everything above it.
    let mut kids = vec![Vec::new(); m.nodes.len()];
    for &i in &m.order { if let Some(p) = m.nodes[i].parent { if loose(i) && loose(p) { kids[p].push(i); } } }
    let mut stiff: Vec<bool> = kids.iter().map(|k| k.len() > 1).collect();
    for &i in m.order.iter().rev() { if let Some(p) = m.nodes[i].parent { if stiff[i] && loose(i) && loose(p) { stiff[p] = true; } } }
    let mut out: Vec<Chain> = Vec::new();
    for &i in &m.order {
        let Some(p) = m.nodes[i].parent else { continue };
        if !loose(i) || stiff[i] || loose(p) && !stiff[p] || touch::fleshy(&m.nodes[i].name) { continue; }
        let mut bones = vec![i];
        while let [k] = kids[bones[bones.len() - 1]][..] { bones.push(k); }
        if !bones.iter().any(|b| used[*b]) || bones.len() < 2 { continue; }
        let mut rest: Vec<Vec3> = bones.iter().map(|b| w.at(*b)).collect();
        let n = rest.len();
        rest.push(rest[n - 1] + (rest[n - 1] - rest[n - 2]) * 1.2);
        out.push(Chain { bones, parent: p, ring: false, inside: 0, trunk: 0, next: None, rest, hold: p, hinge: Vec3::X, around: 0.0, away: Vec3::Z, up: Vec3::Y });
    }
    // Chains that hang around one bone at the same height form a skirt.
    for i in 0..out.len() {
        // Files tie the strips of one skirt to the pelvis or to the nearer thigh; around the waist they are one thing.
        let waist = |k: usize| { let p = out[k].parent; if ["thigh.l", "thigh.r"].iter().any(|t| r.get(t) == Some(p)) { r.roles["hips"] } else { p } };
        let me = &out[i];
        let hold = waist(i);
        if Some(hold) == r.get("head") { continue; }
        let hangs = |h: &Chain| (h.rest[0] - h.rest[h.rest.len() - 1]).normalize_or_zero().y > 0.5;
        let group: Vec<usize> = (0..out.len()).filter(|k| { let o = &out[*k]; waist(*k) == hold && o.bones.len().abs_diff(me.bones.len()) <= 1 && (o.rest[0].y - me.rest[0].y).abs() < r.height * 0.05 && (o.rest[o.rest.len() - 1].y - me.rest[me.rest.len() - 1].y).abs() < r.height * 0.09 && hangs(o) == hangs(me) }).collect();
        if group.len() < 5 || !hangs(me) { continue; }
        let mid = group.iter().map(|k| out[*k].rest[0]).sum::<Vec3>() / group.len() as f32;
        let ang = |k: usize| { let d = out[k].rest[0] - mid; d.x.atan2(d.z) };
        let me = ang(i);
        let round = me;
        let next = group.iter().filter(|k| **k != i).min_by(|x, y| (ang(**x) - me).rem_euclid(std::f32::consts::TAU).total_cmp(&(ang(**y) - me).rem_euclid(std::f32::consts::TAU))).copied();
        // They have to go around it: strips across the back are a cape and lie on the body like any other strand.
        let mut turns: Vec<f32> = group.iter().map(|k| { let d = out[*k].rest[0] - w.at(hold); d.x.atan2(d.z) }).collect();
        turns.sort_by(f32::total_cmp);
        let widest = (0..turns.len()).map(|k| (turns[(k + 1) % turns.len()] - turns[k]).rem_euclid(std::f32::consts::TAU)).fold(0.0, f32::max);
        if widest > 2.6 { continue; }
        let (a, z) = (out[i].rest[0], out[i].rest[out[i].rest.len() - 1]);
        let away = Vec3::new(a.x - mid.x, 0.0, a.z - mid.z).normalize_or(Vec3::Z);
        out[i].hold = hold;
        let back = w.rot(out[i].parent).inverse();
        out[i].hinge = back * (z - a).cross(away).normalize_or(Vec3::X);
        (out[i].away, out[i].up) = (back * away, back * Vec3::Y);
        // Legs and the pelvis are inside the ring: below its top and closer to its middle than its hem.
        let wide = group.iter().map(|k| { let d = out[*k].rest[out[*k].rest.len() - 1] - mid; d.x.hypot(d.z) }).fold(0.0, f32::max);
        out[i].inside = b.parts.iter().enumerate().filter(|(_, p)| p.kind == Kind::Solid && { let x = w.at(p.bones[0]) - mid; x.x.hypot(x.z) < wide } && !p.bones.contains(&hold) && p.bones.iter().any(|b| w.at(*b).y < mid.y + r.height * 0.02)).fold(0, |s, (k, _)| s | bit(k));
        out[i].trunk = b.parts.iter().enumerate().filter(|(_, p)| p.bones.contains(&hold)).fold(0, |s, (k, _)| s | bit(k));
        out[i].around = round;
        out[i].ring = true;
        out[i].next = next;
    }
    out
}

/// One step of the simulation: the body as it stands then.
struct Moment<'a> { placed: Placed<'a>, root: Vec<(Vec3, Quat)>, real: Vec<Quat>, others: Vec<Mat4> }

/// A spot of the real surface: the chain bones that carry it (chain, bone, share, place in the space of the bone), the
/// other bones that hold it back, and how deep in which part it is drawn.
struct Spot { x: Vec3, chain: Vec<(usize, usize, f32, Vec3)>, other: Vec<(usize, f32, Vec3)>, rest: Vec<(usize, f32)>,
    /// Cloth that is drawn close to the skin may stay as close.
    beside: Vec<(usize, f32)> }

impl Spot {
    /// How deep the spot may be in a part; less than nothing is the distance it has to keep.
    fn free(&self, part: usize, unit: f32) -> f32 {
        if let Some(x) = self.rest.iter().find(|x| x.0 == part) { return x.1; }
        -self.beside.iter().find(|x| x.0 == part).map_or(AIR * unit, |x| x.1 * 0.9)
    }
}

/// Large triangles are pierced in the middle, where no corner is, so their insides count too. The second list names the
/// other bones.
fn surface(m: &Model, b: &Body, ch: &[Chain], fields: &Fields, rest_w: &World, unit: f32) -> (Vec<Spot>, Vec<usize>) {
    let shape = b.shape(m, &m.rest());
    let placed = fields.place(rest_w);
    let mut place = vec![None; m.nodes.len()];
    for (i, h) in ch.iter().enumerate() { for (k, b) in h.bones.iter().enumerate() { place[*b] = Some((i, k)); } }
    let (mut out, mut others): (Vec<Spot>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut seen = std::collections::HashSet::new();
    for (k, mesh) in m.meshes.iter().enumerate().filter(|x| !x.1.skin.is_empty()) {
        let mut spot = |corners: &[(usize, f32)]| {
            let x: Vec3 = corners.iter().map(|(i, b)| shape[k][*i] * *b).sum();
            let mut mix: Vec<(usize, f32)> = Vec::new();
            for (i, b) in corners { for (bone, w) in &mesh.skin[*i] { if *w > 0.0 { match mix.iter_mut().find(|x| x.0 == *bone as usize) { Some(x) => x.1 += w * b, None => mix.push((*bone as usize, w * b)) } } } }
            if mix.iter().filter(|x| place[x.0].is_some()).map(|x| x.1).sum::<f32>() < 0.2 { return; }
            let main = mix.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0);
            let c = (x / (0.014 * unit)).floor().as_ivec3();
            if !seen.insert((main, c.x, c.y, c.z)) { return; }
            let mut s = Spot { x, chain: Vec::new(), other: Vec::new(), rest: Vec::new(), beside: Vec::new() };
            for (bone, w) in mix {
                let at = rest_w.rot(bone).inverse() * (x - rest_w.at(bone));
                match place[bone] {
                    Some((i, j)) => s.chain.push((i, j, w, at)),
                    None => { let o = others.iter().position(|y| *y == bone).unwrap_or_else(|| { others.push(bone); others.len() - 1 }); s.other.push((o, w, rest_w.m[bone].inverse().transform_point3(x))); }
                }
            }
            s.rest = drawn(&placed, x, fields.shells, unit);
            s.beside = placed.beside(x, AIR * unit);
            out.push(s);
        };
        for i in 0..mesh.skin.len() { spot(&[(i, 1.0)]); }
        for t in &mesh.tris {
            let t = t.map(|i| i as usize);
            if !t.iter().any(|i| mesh.skin[*i].iter().any(|x| x.1 > 0.0 && place[x.0 as usize].is_some())) { continue; }
            let long = [(0, 1), (1, 2), (2, 0)].iter().map(|(a, b)| shape[k][t[*a]].distance(shape[k][t[*b]])).fold(0.0, f32::max);
            let n = ((long / (0.02 * unit)).ceil() as usize).min(12);
            for a in 1..n { for b in 1..n - a { let c = n - a - b; spot(&[(t[0], a as f32 / n as f32), (t[1], b as f32 / n as f32), (t[2], c as f32 / n as f32)]); } }
        }
    }
    (out, others)
}

/// How deep in which part a point is drawn: so deep it may stay.
fn drawn(placed: &Placed, x: Vec3, shells: u128, unit: f32) -> Vec<(usize, f32)> {
    let (mut rest, mut skip) = (Vec::new(), shells);
    while let Some(d) = placed.deep(x, skip) { skip |= bit(d.part); rest.push((d.part, d.depth + 0.001 * unit)); }
    rest
}

/// A spot of real hair on a bone of a strand, in the space of the bone. A sheet between two strands hangs on both: `w` is what
/// this bone carries of it, `share` how much of the way out it takes upon itself, the rest is held by the others.
struct Probe { at: Vec3, w: f32, share: f32, chain: Vec<(usize, usize, f32, Vec3)>, other: Vec<(usize, f32, Vec3)>, rest: Vec<(usize, f32)> }

/// A strand is a sheet, not a line: its edges have to stay out of the body too. Some spots far from each other tell enough.
/// Every bone also looks after the next one, as if that kept its drawn shape: so a strand passes a shoulder in a bow that
/// begins above it, instead of running into it and folding.
fn probes(ch: &[Chain], spots: &[Spot], fields: &Fields, rest_w: &World, unit: f32) -> Vec<Vec<Vec<Probe>>> {
    let placed = fields.place(rest_w);
    ch.par_iter().enumerate().map(|(i, h)| if h.ring { Vec::new() } else { (0..h.bones.len()).map(|k| {
        let back = rest_w.rot(h.bones[k]).inverse();
        let own = |x: &(usize, usize, f32, Vec3)| x.0 == i && (x.1 == k || x.1 == k + 1);
        let near: Vec<(&Spot, f32, Vec3)> = spots.iter().map(|s| (s, s.chain.iter().filter(|x| own(x)).map(|x| x.2).sum::<f32>(), back * (s.x - h.rest[k]))).filter(|x| x.1 > 0.15).collect();
        let line = [Some(h.rest[k].lerp(h.rest[k + 1], 0.5)), Some(h.rest[k + 1]), h.rest.get(k + 2).copied()];
        let mut keep: Vec<(Option<&Spot>, f32, Vec3)> = line.into_iter().flatten().map(|x| (None, 1.0, back * (x - h.rest[k]))).collect();
        while keep.len() < 28 {
            let far = |x: &Vec3| keep.iter().map(|y| y.2.distance(*x)).fold(f32::MAX, f32::min);
            match near.iter().max_by(|a, b| far(&a.2).total_cmp(&far(&b.2))) { Some(x) if far(&x.2) > 0.012 * unit => keep.push((Some(x.0), x.1, x.2)), _ => break }
        }
        keep.into_iter().map(|(s, w, at)| match s {
            None => Probe { at, w, share: 1.0, chain: Vec::new(), other: Vec::new(), rest: drawn(&placed, h.rest[k] + back.inverse() * at, fields.shells, unit) },
            Some(s) => Probe { at, w, share: w / (w * w + s.chain.iter().filter(|x| !own(x)).map(|x| x.2 * x.2).sum::<f32>()), chain: s.chain.iter().filter(|x| !own(x)).copied().collect(), other: s.other.clone(), rest: s.rest.clone() },
        }).collect()
    }).collect() }).collect()
}

/// One bone of a strand, a strip or a tail at one moment. `aim` is where it would point by itself.
struct Bone<'a> { most: f32, probes: &'a [Probe], still: Vec<Vec3>, base: Quat, p: Vec3, aim: Vec3, drawn: Vec3, near: Near<'a>, unit: f32 }

impl Bone<'_> {
    /// The spot that is deepest in the body when the end of the bone is at `y`: which, how deep, how far from the joint, and the way out.
    fn worst(&self, y: Vec3) -> Option<(f32, Vec3, Vec3, f32)> {
        let l = self.aim.length();
        let turn = Quat::from_rotation_arc(self.aim / l, (y - self.p).normalize_or(self.aim / l)) * self.base;
        self.probes.iter().zip(&self.still).filter_map(|(probe, still)| {
            let arm = turn * probe.at;
            let d = self.near.worst(*still + (self.p + arm) * probe.w, 0, |part| probe.rest.iter().find(|x| x.0 == part).map_or(-0.002 * self.unit, |x| x.1))?;
            Some((d.depth, arm, d.out, probe.share))
        }).max_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// What hangs freely turns the shortest way out of whatever it touches.
    fn clear(&self, y: Vec3) -> Vec3 {
        let mut y = self.p + bent(self.drawn, y - self.p, self.most);
        let mut best = (f32::MAX, y);
        for _ in 0..5 {
            let Some((depth, arm, out, share)) = self.worst(y) else { return y };
            if depth < best.0 { best = (depth, y); }
            // Right at the root there is no lever: such a spot cannot be freed by turning.
            let by = arm.cross(out * (depth + 0.001 * self.unit)) * share / (arm.length_squared() + (0.02 * self.unit).powi(2));
            y = self.p + bent(self.drawn, Quat::from_scaled_axis(by.clamp_length_max(0.4)) * (y - self.p), self.most);
        }
        best.1
    }
}

/// Hair does not turn over at its root, nor fold in the middle: so far a bone may leave its drawn direction.
fn bent(drawn: Vec3, way: Vec3, most: f32) -> Vec3 {
    let off = drawn.angle_between(way);
    if off <= most || !off.is_finite() { return way; }
    Quat::from_axis_angle(way.cross(drawn).normalize_or(drawn.any_orthonormal_vector()), off - most) * way
}

/// Strands that hang freely, and how the simulation turned their bones in every frame.
struct Strands<'a> { g: &'a [usize], ch: &'a [Chain], probes: &'a [Vec<Vec<Probe>>], local: &'a [(Vec3, Quat)], tip: &'a (dyn Fn(&Chain, usize) -> Vec3 + Sync), shells: u128, unit: f32, least: f32 }

impl Strands<'_> {
    /// Lays the strands on the body. Going out of it and staying smooth in time are asked for in turns until both hold: whatever
    /// a strand has to do for a shoulder it begins a little earlier and ends a little later, so nothing can throw it about.
    fn drape(&self, at: &[&Moment], swung: &mut [Vec<Vec<Quat>>], looped: bool) {
        let (free, n) = (swung.to_vec(), swung.len());
        let slot: Vec<Option<usize>> = (0..self.ch.len()).map(|c| self.g.iter().position(|x| *x == c)).collect();
        const ROUNDS: usize = 20;
        for round in 0..ROUNDS {
            // Every bone from the root to the tip, each around its own beginning; the next one keeps hanging as it hung.
            swung.par_iter_mut().zip(at).for_each(|(face, mo)| {
                let begins: Vec<Vec<Vec3>> = self.g.iter().enumerate().map(|(a, i)| self.begins(mo, *i, &face[a])).collect();
                let was = face.clone();
                for (a, i) in self.g.iter().enumerate() {
                    let h = &self.ch[*i];
                    let (mut p, mut q) = mo.root[*i];
                    for k in 0..h.bones.len() {
                        let (t, turn_) = self.local[h.bones[k]];
                        p += q * t;
                        q *= turn_;
                        let tip = (self.tip)(h, k);
                        if tip.length() < self.least { face[a][k] = q; continue; }
                        let still: Vec<Vec3> = self.probes[*i][k].iter().map(|x| {
                            let held: Vec3 = x.other.iter().map(|(o, w, at)| mo.others[*o].transform_point3(*at) * *w).sum();
                            held + x.chain.iter().filter_map(|(c, j, w, at)| slot[*c].map(|n| (begins[n][*j] + was[n][*j] * *at) * *w)).sum::<Vec3>()
                        }).collect();
                        // However the bone turns, its spots stay this close to where it begins.
                        let far = still.iter().zip(&self.probes[*i][k]).map(|(s, x)| (*s + p * x.w - p).length() + x.at.length() * x.w).fold(0.0, f32::max);
                        let near = mo.placed.near(p, far, self.shells);
                        let bone = Bone { most: if k == 0 { ROOT } else { FOLD }, probes: &self.probes[*i][k], still, base: face[a][k], p, aim: face[a][k] * tip, drawn: q * tip, near, unit: self.unit };
                        let y = bone.clear(p + bone.aim);
                        let by = turn(bone.aim, y - p, self.least);
                        face[a][k] = (by * face[a][k]).normalize();
                        q = face[a][k];
                    }
                }
            });
            if round + 1 == ROUNDS || n < 3 { break; }
            for _ in 0..if round < 8 { 2 } else { 1 } {
                let gone: Vec<Vec<Vec<Vec3>>> = (0..n).into_par_iter().map(|f| self.g.iter().enumerate().map(|(a, i)| {
                    let q = at[f].root[*i].1;
                    swung[f][a].iter().zip(&free[f][a]).map(|(x, y)| { let d = (q.inverse() * *x * y.inverse() * q).normalize(); if d.w < 0.0 { -d } else { d }.to_scaled_axis() }).collect()
                }).collect()).collect();
                let near = |f: usize, by: isize| if looped { (f as isize + by).rem_euclid(n as isize) as usize } else { (f as isize + by).clamp(0, n as isize - 1) as usize };
                swung.par_iter_mut().enumerate().for_each(|(f, face)| for (a, i) in self.g.iter().enumerate() {
                    let q = at[f].root[*i].1;
                    for k in 0..face[a].len() {
                        let v = gone[f][a][k] * 0.5 + (gone[near(f, -1)][a][k] + gone[near(f, 1)][a][k]) * 0.25;
                        face[a][k] = (q * Quat::from_scaled_axis(v) * q.inverse() * free[f][a][k]).normalize();
                    }
                });
            }
        }
    }

    fn begins(&self, mo: &Moment, i: usize, face: &[Quat]) -> Vec<Vec3> {
        let (mut p, q) = mo.root[i];
        self.ch[i].bones.iter().enumerate().map(|(k, b)| { p += if k == 0 { q } else { face[k - 1] } * self.local[*b].0; p }).collect()
    }
}

/// Where a bone points now that by itself would point along `aim`. Files are full of bones without length, two joints on
/// one spot; such a bone has no direction to turn to and only passes on what holds it.
fn turn(aim: Vec3, to: Vec3, least: f32) -> Quat {
    if aim.length() < least { return Quat::IDENTITY; }
    Quat::from_rotation_arc(aim.normalize(), to.normalize_or(aim.normalize()))
}

/// Cloth that goes around the legs: its strips, what it is made of and everything that moves under it.
/// Every spot comes with the level of the bone that has to free it.
struct Ring<'a> { g: &'a [usize], ch: &'a [Chain], spots: Vec<(&'a Spot, usize)>, moments: &'a [Moment<'a>], local: &'a [(Vec3, Quat)], rest_w: &'a World, shells: u128, unit: f32 }

/// One bone of a strip at one moment as if it hung straight: where it begins, how it is turned, the axis it opens around.
#[derive(Clone, Copy)]
struct Hang { p: Vec3, q: Quat, axis: Vec3 }

impl Ring<'_> {
    fn levels(&self) -> usize { self.g.iter().map(|i| self.ch[*i].bones.len()).max().unwrap_or(0) }

    /// The lowest bones that carry a fair share of a spot free it, unless it sits right at their joint: there a hair's
    /// breadth would cost them a wild turn, and it is the bone above that has the lever.
    fn level(ch: &[Chain], s: &Spot) -> usize {
        let mut k = s.chain.iter().filter(|x| x.2 > 0.15).map(|x| x.1).max().unwrap_or(0);
        let lever = |k: usize| s.chain.iter().map(|(c, ..)| { let h = &ch[*c]; if k + 1 >= h.rest.len() { return 1.0; } let (a, b) = (h.rest[k], h.rest[k + 1]); (s.x - a).dot(b - a) / a.distance_squared(b).max(1e-9) }).fold(0.0, f32::max);
        while k > 0 && lever(k) < 0.45 { k -= 1; }
        k
    }

    /// Bone `k` of strip `n`, when the bones above it are open by the given angles and its beginning is pushed away by `push`.
    fn hang(&self, mo: &Moment, n: usize, k: usize, above: &dyn Fn(usize) -> f32, push: Vec3) -> Hang {
        let h = &self.ch[self.g[n]];
        let (mut p, mut q) = mo.root[self.g[n]];
        let axis = q * h.hinge;
        for j in 0..=k {
            let (t, turn) = self.local[h.bones[j]];
            p += if j == 0 { q * t + push } else { Quat::from_axis_angle(axis, above(j - 1)) * (q * t) };
            q *= turn;
        }
        Hang { p, q, axis }
    }

    /// How far every strip has to be open at one moment so that its bones of one level lie on the legs, and how far it may be
    /// open before it runs into a hand. The place is looked for from outside inwards, so cloth never ends up between the legs
    /// or in them, whatever they do. A spot between two strips opens both alike. What the legs ask of every spot is told as
    /// well: as long as they stay as they are, it need not be looked for again.
    fn needs(&self, mo: &Moment, k: usize, above: &dyn Fn(usize, usize) -> f32, push: &[Vec3], known: Option<&Vec<f32>>) -> (Vec<(f32, f32)>, Vec<f32>) {
        const STEP: f32 = 0.13;
        let first = &self.ch[self.g[0]];
        let slot = |c: usize| self.g.iter().position(|x| *x == c);
        let hang: Vec<Option<Hang>> = (0..self.g.len()).map(|n| (k < self.ch[self.g[n]].bones.len()).then(|| self.hang(mo, n, k, &|j| above(n, j), push[n]))).collect();
        let mut out = vec![(0.0f32, MOST); self.g.len()];
        let mut lows: Vec<f32> = Vec::new();
        for (s, level) in &self.spots {
            if *level != k { continue; }
            let mut still: Vec3 = s.other.iter().map(|(o, w, at)| mo.others[*o].transform_point3(*at) * *w).sum();
            let mut moves: Vec<(usize, Hang, Vec3, f32)> = Vec::new();
            for (c, j, w, at) in &s.chain {
                let Some(n) = slot(*c) else { continue };
                if *j < k {
                    let b = self.hang(mo, n, *j, &|x| above(n, x), push[n]);
                    still += (b.p + Quat::from_axis_angle(b.axis, above(n, *j)) * (b.q * *at)) * *w;
                } else if let Some(b) = hang[n] {
                    let bone = self.ch[*c].bones[k];
                    moves.push((n, b, b.q * (self.rest_w.rot(bone).inverse() * (s.x - self.rest_w.at(bone))), *w));
                }
            }
            // A spot next to the hinge cannot be freed by opening.
            if moves.iter().map(|(_, b, v, w)| (*v - b.axis * v.dot(b.axis)).length() * w).sum::<f32>() < 0.03 * self.unit { continue; }
            let spot = lows.len() / 3;
            let (mid, far) = (still + moves.iter().map(|(_, b, _, w)| b.p * *w).sum::<Vec3>(), moves.iter().map(|(_, _, v, w)| v.length() * w).sum::<f32>());
            let legs = mo.placed.near(mid, far, self.shells | !first.inside);
            // The trunk the cloth is tied to neither opens it nor presses it in.
            let rest = mo.placed.near(mid, far, self.shells | first.inside | first.trunk);
            // Cloth swings to both sides a little, so the place has to be good for that too.
            for (i, side) in [-SWAY * 0.6, 0.0, SWAY * 0.6].into_iter().enumerate() {
                // Every point of it goes around in a circle when the strips open: `k0 + k1 cos + k2 sin`.
                let (mut k0, mut k1, mut k2) = (still, Vec3::ZERO, Vec3::ZERO);
                for (_, b, v, w) in &moves {
                    let v = Quat::from_axis_angle(b.axis.cross(*v).normalize_or(Vec3::X), side) * *v;
                    let along = b.axis * v.dot(b.axis);
                    k0 += (b.p + along) * *w;
                    k1 += (v - along) * *w;
                    k2 += b.axis.cross(v) * *w;
                }
                let held = |a: f32, what: &Near| { let (sin, cos) = a.sin_cos(); what.holds(k0 + k1 * cos + k2 * sin, |part| s.free(part, self.unit)) };
                let edge = |mut wet: f32, mut free: f32, what: &Near| { for _ in 0..4 { let m = (free + wet) * 0.5; if held(m, what) { wet = m; } else { free = m; } } free };
                let low = match known { Some(l) => l[spot * 3 + i], None => {
                    let mut a = MOST;
                    // Something may be in the way further out as well, the other knee for example: the cloth lies below that.
                    while a > 0.0 && held(a, &legs) { a -= STEP; }
                    if a <= 0.0 { -1.0 } else {
                        while a > 0.0 && !held(a, &legs) { a -= STEP; }
                        if a > 0.0 || held(0.0, &legs) { edge(a.max(0.0), a.max(0.0) + STEP, &legs) } else { 0.0 }
                    }
                } };
                lows.push(low);
                if low < 0.0 { continue; }
                let mut b = low;
                while b < MOST && !held(b, &rest) { b += STEP; }
                let high = if b >= MOST { MOST } else if b == low { low } else { edge(b, b - STEP, &rest) };
                for (n, _, _, w) in &moves { if *w > 0.08 { out[*n].0 = out[*n].0.max(low); out[*n].1 = out[*n].1.min(high); } }
            }
        }
        (out, lows)
    }

    /// Where the beginning of a strip goes that is open by `open`: away from what it lies on.
    fn off(&self, mo: &Moment, n: usize, open: f32) -> Vec3 {
        let (h, q) = (&self.ch[self.g[n]], mo.root[self.g[n]].1);
        Quat::from_axis_angle(q * h.hinge, open) * (q * h.away)
    }

    /// How far the beginning of every strip has to go away at one moment, when the strips are open by the given angles. A raised
    /// thigh comes out of the hip right where the cloth is tied; turning does not free the cloth there. What disappears in
    /// the belly on the way is free as well: nobody sees it.
    fn lifts(&self, mo: &Moment, open: &dyn Fn(usize) -> f32) -> Vec<f32> {
        const STEPS: usize = 16;
        let (first, most) = (&self.ch[self.g[0]], LIFT * self.unit);
        let strips: Vec<(Hang, Vec3)> = (0..self.g.len()).map(|n| (self.hang(mo, n, 0, &|_| 0.0, Vec3::ZERO), self.off(mo, n, open(n)))).collect();
        let mut out = vec![0.0f32; self.g.len()];
        for (s, level) in &self.spots {
            if *level != 0 { continue; }
            let mut at: Vec3 = s.other.iter().map(|(o, w, at)| mo.others[*o].transform_point3(*at) * *w).sum();
            let mut way = Vec3::ZERO;
            let mut on: Vec<(usize, f32)> = Vec::new();
            for (c, _, w, _) in &s.chain {
                let Some(n) = self.g.iter().position(|x| x == c) else { continue };
                let (b, to) = strips[n];
                let bone = self.ch[*c].bones[0];
                at += (b.p + Quat::from_axis_angle(b.axis, open(n)) * (b.q * (self.rest_w.rot(bone).inverse() * (s.x - self.rest_w.at(bone))))) * *w;
                way += to * *w;
                on.push((n, *w));
            }
            // What is sewn to the waist stays with it.
            if way.length() < 0.3 { continue; }
            let (mid, far) = (at + way * most * 0.5, way.length() * most * 0.5);
            let free = |part: usize| s.free(part, self.unit);
            let legs = mo.placed.near(mid, far, self.shells | !first.inside);
            if !legs.holds(at, free) { continue; }
            let rest = mo.placed.near(mid, far, self.shells | first.inside);
            let k = (1..STEPS).find(|k| { let x = at + way * (most * *k as f32 / STEPS as f32); !legs.holds(x, free) || rest.holds(x, |_| 0.0) }).unwrap_or(STEPS);
            for (n, w) in on { if w > 0.08 { out[n] = out[n].max(most * k as f32 / STEPS as f32); } }
        }
        out
    }

    /// The same for the whole clip, made smooth: cloth begins to open a little before the leg comes, and next to a strip that
    /// is open its neighbours are open too. Nothing under it can throw it about any more. The second list tells how far the
    /// beginning of every strip is pushed away and at which opening that was found.
    fn bounds(&self, sub: usize, fps: f32, legs: &mut Legs) -> (Vec<Open>, Vec<Vec<(f32, f32)>>) {
        let (strips, times) = (self.g.len(), self.moments.len() / sub * HALVES);
        let moment = |t: usize| &self.moments[(t + 1) * sub / HALVES - 1];
        let far = |a: usize, b: usize| { let d = (self.ch[self.g[a]].around - self.ch[self.g[b]].around).rem_euclid(std::f32::consts::TAU); d.min(std::f32::consts::TAU - d) };
        // Round at the top: cloth that rises and falls at full speed around one moment would twitch there.
        let round = 0.05 * fps * HALVES as f32;
        let gap = |t: usize, u: usize| { let d = t.abs_diff(u) as f32; d.hypot(round) - round };
        let near = |t: usize, most: f32, steep: f32| { let reach = (most / steep + round).ceil() as usize; t.saturating_sub(reach)..(t + reach + 1).min(times) };
        let smooth = |raw: Vec<Vec<(f32, f32)>>| -> Open {
            let steep = 11.0 / (fps * HALVES as f32);
            (0..times).into_par_iter().map(|t| (0..strips).map(|n| {
                let (mut low, mut high) = (0.0f32, MOST);
                for u in near(t, MOST, steep) {
                    let wait = steep * gap(t, u);
                    for (o, x) in raw[u].iter().enumerate() { low = low.max(x.0 - wait - 0.9 * far(n, o)); }
                    high = high.min(raw[u][n].1 + wait);
                }
                (low, high.max(low))
            }).collect()).collect()
        };
        if legs.lifted.is_empty() {
            let still = vec![Vec3::ZERO; strips];
            let open = smooth((0..times).into_par_iter().map(|t| self.needs(moment(t), 0, &|_, _| 0.0, &still, None).0).collect());
            let raw: Vec<Vec<f32>> = (0..times).into_par_iter().map(|t| self.lifts(moment(t), &|n| open[t][n].0)).collect();
            let steep = self.unit / (fps * HALVES as f32);
            legs.lifted = (0..times).into_par_iter().map(|t| (0..strips).map(|n| {
                let mut by = 0.0f32;
                for u in near(t, LIFT * self.unit, steep) { for (o, x) in raw[u].iter().enumerate() { if *x > 0.0 { by = by.max(x - steep * gap(t, u) - 0.09 * self.unit * far(n, o)); } } }
                (by, open[t][n].0)
            }).collect()).collect();
        }
        let lifted = legs.lifted.clone();
        let push: Vec<Vec<Vec3>> = (0..times).map(|t| (0..strips).map(|n| { let (by, open) = lifted[t][n]; if by > 0.0 { self.off(moment(t), n, open) * by } else { Vec3::ZERO } }).collect()).collect();
        // Cloth that went out of the way at the waist need not stand up to pass the leg: the opening is looked for again.
        let mut done: Vec<Open> = Vec::new();
        for k in 0..self.levels() {
            let known = legs.lows.get(k);
            let (raw, lows): (Vec<_>, Vec<_>) = (0..times).into_par_iter().map(|t| self.needs(moment(t), k, &|n, j| done[j][t][n].0, &push[t], known.map(|l| &l[t]))).unzip();
            if known.is_none() { legs.lows.push(lows); }
            done.push(smooth(raw));
        }
        (done, lifted)
    }
}

/// What the legs ask of a skirt: how far its strips are pushed away, and for every level, moment and spot how far it opens.
#[derive(Default)]
struct Legs { lifted: Vec<Vec<(f32, f32)>>, lows: Vec<Vec<Vec<f32>>> }

/// How far every strip has to be open and may be open, for every moment.
type Open = Vec<Vec<(f32, f32)>>;

/// How far a strand may turn at its root and fold between two bones, in radians.
const ROOT: f32 = 1.3;
const FOLD: f32 = 0.95;
/// So often in a frame the place of the cloth is looked for.
const HALVES: usize = 2;
/// How far to the side a strip may swing, in radians.
const SWAY: f32 = 0.22;

/// How far cloth around the legs stays off the skin: between two of its spots it is flat, and skin is not.
const AIR: f32 = 0.007;

/// How far the beginning of a strip may go away from what it lies on.
const LIFT: f32 = 0.10;

/// How far cloth around the legs may open, in radians: a knee at the chest takes it all the way up.
const MOST: f32 = 2.7;

/// The bones of one group in one frame: how they are turned and, at the beginning of a strip, how far it was pushed away.
type Turned = Vec<(usize, Quat, Option<Vec3>)>;

/// The strips of every skirt in their order around the body: their bones, and where the last one ends in its own space.
pub fn skirts(m: &Model, r: &Rig, b: &Body) -> Vec<Vec<(Vec<usize>, Vec3)>> {
    let ch = chains(m, r, b);
    let w = World::of(m, &m.rest());
    let mut left: Vec<usize> = (0..ch.len()).filter(|i| ch[*i].ring).collect();
    let mut out = Vec::new();
    while let Some(&first) = left.first() {
        let (mut one, mut at) = (Vec::new(), first);
        while let Some(k) = left.iter().position(|x| *x == at) {
            left.remove(k);
            let h = &ch[at];
            let last = h.bones[h.bones.len() - 1];
            one.push((h.bones.clone(), w.m[last].inverse().transform_point3(h.rest[h.rest.len() - 1])));
            match h.next { Some(n) => at = n, None => break }
        }
        if one.len() > 4 { out.push(one); }
    }
    out
}

/// Lays hair and cloth on the body. A hand that is where a skirt has to be for the legs goes aside, and the cloth falls again.
pub fn dress(m: &Model, r: &Rig, c: &mut Clip, looped: bool, b: &Body, fields: &Fields) -> usize {
    let mut legs = Vec::new();
    let n = follow(m, r, c, looped, b, fields, &mut legs);
    for _ in 0..2 { if !crate::aside::make_room(m, r, c, looped, b) { break; } follow(m, r, c, looped, b, fields, &mut legs); }
    n
}

/// With `looped` the cloth first plays the whole clip once, so its end flows into its start.
fn follow(m: &Model, r: &Rig, c: &mut Clip, looped: bool, b: &Body, fields: &Fields, legs: &mut Vec<Legs>) -> usize {
    let ch = chains(m, r, b);
    if ch.is_empty() { return 0; }
    let rest_w = World::of(m, &m.rest());
    let worlds: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    // Offsets in world size, whatever the scale of the root is.
    let local: Vec<(Vec3, Quat)> = (0..m.nodes.len()).map(|i| { let t = m.nodes[i].rest; let s = m.nodes[i].parent.map_or(Vec3::ONE, |p| rest_w.m[p].to_scale_rotation_translation().0); (t.t * s, t.r) }).collect();
    let tip = |h: &Chain, k: usize| -> Vec3 { if k + 1 < h.bones.len() { local[h.bones[k + 1]].0 } else { rest_w.rot(h.bones[k]).inverse() * (h.rest[k + 1] - h.rest[k]) } };
    let unit = r.height / 1.65;
    const SUB: usize = 8;
    let least = 0.002 * unit;
    let dt = 1.0 / (c.fps * SUB as f32);
    let steady = (240.0 / (c.fps * SUB as f32)).max(0.1);
    let weight = 9.8 * r.metre * dt * dt;
    // A fringe keeps the shape it was drawn with, hair down to the waist only hangs.
    let hold: Vec<f32> = ch.iter().map(|h| { let l: f32 = h.rest.windows(2).map(|x| x[0].distance(x[1])).sum(); if h.ring { 1.0 } else { (0.17 * unit / l.max(1e-4)).powi(2).clamp(0.05, 1.0) } }).collect();
    let (spots, others) = surface(m, b, &ch, fields, &rest_w, unit);
    // Drawn hair stands against its weight where it does not hang straight down: that much of the weight it carries itself, and it
    // turns with the head. Were it told by how every bone lies now, it would push the strand along itself, and
    // strands pushed like that flutter.
    let held: Vec<Vec<Vec3>> = ch.iter().map(|h| (0..h.bones.len()).map(|k| {
        let way = (h.rest[k + 1] - h.rest[k]).normalize_or(Vec3::NEG_Y);
        rest_w.rot(h.parent).inverse() * (Vec3::NEG_Y - way * way.dot(Vec3::NEG_Y))
    }).collect()).collect();
    let probes = probes(&ch, &spots, fields, &rest_w, unit);
    let still = (c.fps * 0.5) as usize;
    let seq: Vec<usize> = std::iter::repeat_n(0, still).chain(0..if looped { c.frames.len() } else { 0 }).chain(0..c.frames.len()).collect();
    let warm = seq.len() - c.frames.len();
    // Every moment between two frames, once for all chains.
    let moments: Vec<Moment> = (0..seq.len() * SUB).into_par_iter().map(|i| {
        let (n, s) = (i / SUB, i % SUB + 1);
        let (f, f0, t) = (seq[n], if n == 0 { 0 } else { seq[n - 1] }, s as f32 / SUB as f32);
        let mat = |i: usize| {
            if f == f0 { return worlds[f].m[i]; }
            let (sc, q0, p0) = worlds[f0].m[i].to_scale_rotation_translation();
            let (_, q1, p1) = worlds[f].m[i].to_scale_rotation_translation();
            Mat4::from_scale_rotation_translation(sc, q0.slerp(q1, t), p0.lerp(p1, t))
        };
        let of = |i: usize| { let x = mat(i); (x.w_axis.truncate(), x.to_scale_rotation_translation().1) };
        Moment { placed: fields.place_by(&mat), real: ch.iter().map(|h| of(h.parent).1).collect(), root: ch.iter().map(|h| {
            let (p, q) = of(h.parent);
            if h.hold == h.parent { return (p, q); }
            // It stays tied where the file ties it, but hangs from the bone it really hangs from.
            let tied = p + q * local[h.bones[0]].0;
            let q = of(h.hold).1 * rest_w.rot(h.hold).inverse() * rest_w.rot(h.parent);
            (tied - q * local[h.bones[0]].0, q)
        }).collect(), others: others.iter().map(|i| mat(*i)).collect() }
    }).collect();
    // Chains that share cloth or stand next to each other are one thing, the rest move on their own.
    let mut of: Vec<usize> = (0..ch.len()).collect();
    let mut tie = |a: usize, b: usize| { let (x, y) = (of[a].min(of[b]), of[a].max(of[b])); for v in of.iter_mut() { if *v == y { *v = x; } } };
    for (i, h) in ch.iter().enumerate() { if let Some(o) = h.next { tie(i, o); } }
    for s in &spots { if let Some(first) = s.chain.first() { for x in &s.chain { if x.2 > 0.1 && first.2 > 0.1 && ch[x.0].ring == ch[first.0].ring { tie(first.0, x.0); } } } }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..ch.len() { if of[i] == i { groups.push((0..ch.len()).filter(|k| of[*k] == i).collect()); } }
    if legs.is_empty() { legs.resize_with(groups.len(), Default::default); }
    let done: Vec<Vec<Turned>> = groups.par_iter().zip(legs.par_iter_mut()).map(|(g, mind)| {

        let mut now: Vec<Vec<Vec3>> = g.iter().map(|i| {
            let h = &ch[*i];
            let (mut p, mut q) = moments[0].root[*i];
            h.bones.iter().enumerate().map(|(k, b)| { p += q * local[*b].0; q *= local[*b].1; p + q * tip(h, k) }).collect()
        }).collect();
        let mut old = now.clone();
        let ring = ch[g[0]].ring.then(|| Ring { g, ch: &ch, spots: spots.iter().filter(|s| s.chain.iter().any(|x| g.contains(&x.0))).map(|s| (s, Ring::level(&ch, s))).collect(), moments: &moments, local: &local, rest_w: &rest_w, shells: fields.shells, unit });
        let bounds = ring.as_ref().map(|r| r.bounds(SUB, c.fps, mind));
        // How every bone is turned in the world, and for cloth around the legs how far it is open and swung aside.
        let mut face: Vec<Vec<Quat>> = g.iter().map(|i| vec![Quat::IDENTITY; ch[*i].bones.len()]).collect();
        let mut begin: Vec<Vec<Vec3>> = g.iter().map(|i| vec![Vec3::ZERO; ch[*i].bones.len()]).collect();
        let mut swing: Vec<Vec<(f32, f32)>> = g.iter().map(|i| vec![(0.0, 0.0); ch[*i].bones.len()]).collect();
        let beside: Vec<Vec<usize>> = g.iter().enumerate().map(|(a, i)| g.iter().enumerate().filter(|(b, j)| *b != a && (ch[*i].next == Some(**j) || ch[**j].next == Some(*i))).map(|x| x.0).collect()).collect();
        let mut swung: Vec<Vec<Vec<Quat>>> = Vec::with_capacity(seq.len() - warm);
        let mut away: Vec<Vec3> = vec![Vec3::ZERO; g.len()];
        let mut gone: Vec<Vec<Vec3>> = Vec::new();
        for (a, i) in g.iter().enumerate() {
            let (mut p, mut q) = moments[0].root[*i];
            for (k, b) in ch[*i].bones.iter().enumerate() { p += q * local[*b].0; q *= local[*b].1; (begin[a][k], face[a][k]) = (p, q); }
        }
        for n in 0..seq.len() {
            for s in 0..SUB {
                let mo = &moments[n * SUB + s];
                for (a, i) in g.iter().enumerate() {
                    let h = &ch[*i];
                    let (mut p, mut q) = mo.root[*i];
                    let axis = q * h.hinge;
                    for k in 0..h.bones.len() {
                        let b = h.bones[k];
                        // A strand continues the bone above it; a strip of a skirt hangs straight down from wherever that ends.
                        p += if h.ring && k > 0 { face[a][k - 1] } else { q } * local[b].0;
                        q *= local[b].1;
                        let t = ((n * SUB + s + 1) as f32 * HALVES as f32 / SUB as f32 - 1.0).max(0.0);
                        let (t0, u) = (t as usize, t.fract());
                        if let (0, Some(ring), Some((_, lift))) = (k, &ring, &bounds) {
                            let t1 = (t0 + 1).min(lift.len() - 1);
                            let (x, y) = (lift[t0][a], lift[t1][a]);
                            let by = x.0 + (y.0 - x.0) * u;
                            away[a] = if by > 0.0 { ring.off(mo, a, x.1 + (y.1 - x.1) * u) * by } else { Vec3::ZERO };
                            p += away[a];
                        }
                        begin[a][k] = p;
                        let aim = q * tip(h, k);
                        let l = aim.length();
                        if l < least { now[a][k] = p + aim; old[a][k] = p + aim; face[a][k] = q; continue; }
                        let x = now[a][k];
                        let keep = if h.ring { 0.91f32 } else { 0.95 }.powf(steady);
                        let drop = (Vec3::NEG_Y - mo.root[*i].1 * held[*i][k]) * weight;
                        let mut y = x + (x - old[a][k]) * keep + drop;
                        let pull = if h.ring { 0.17 - 0.07 * k.min(1) as f32 } else { 0.14 - 0.05 * k.min(1) as f32 };
                        y = y.lerp(p + aim, 1.0 - (1.0 - pull * hold[*i]).powf(steady));
                        let loose = y;
                        y = p + (y - p).normalize_or(aim / l) * l;
                        let free = y;
                        if let Some((bounds, _)) = &bounds {
                            let flat = |v: Vec3| (v - axis * v.dot(axis)).normalize_or(Vec3::NEG_Y);
                            let (from, to, lean) = (flat(aim), flat(y - p), axis.cross(aim).normalize_or(Vec3::X));
                            let mut open = from.cross(to).dot(axis).atan2(from.dot(to));
                            let mut side = (aim.dot(axis) / l).clamp(-1.0, 1.0).asin() - ((y - p).dot(axis) / l).clamp(-1.0, 1.0).asin();
                            // One cloth: a strip takes part in what its neighbours do.
                            let near: Vec<(f32, f32)> = beside[a].iter().filter_map(|b| swing[*b].get(k).copied()).collect();
                            if !near.is_empty() {
                                let many = near.len() as f32;
                                open += (near.iter().map(|x| x.0).sum::<f32>() / many - open) * 0.12;
                                side += (near.iter().map(|x| x.1).sum::<f32>() / many - side) * 0.12;
                            }
                            let t1 = (t0 + 1).min(bounds[k].len() - 1);
                            let (lo, hi) = (bounds[k][t0][a], bounds[k][t1][a]);
                            let least = lo.0 + (hi.0 - lo.0) * u;
                            let most = lo.1 + (hi.1 - lo.1) * u;
                            open = open.min(most).max(least);
                            side = side.clamp(-SWAY, SWAY);
                            swing[a][k] = (open, side);
                            let turned = Quat::from_axis_angle(axis, open) * Quat::from_axis_angle(lean, side);
                            face[a][k] = turned * q;
                            y = p + turned * aim;
                            // What came to lie on a leg does not press on into it; along it, it may slide.
                            old[a][k] = x + (y - free) * 0.95;
                            let way = axis.cross(y - p).normalize_or_zero();
                            if open <= least + 1e-4 { let into = (y - old[a][k]).dot(way).min(0.0); old[a][k] += way * into; }
                        } else {
                            // Here it only swings and hangs; `drape` lays it on the body afterwards, for the whole clip at once.
                            y = p + (bent(aim, y - p, if k == 0 { ROOT } else { FOLD })).normalize_or(aim / l) * l;
                            old[a][k] = x + (y - free) * 0.95;
                            // A bone that is dragged along pulls back at the one that drags it (Müller, Kim and Chentanez 2012);
                            // without that the tip of a strand cracks like a whip.
                            if k > 0 { old[a][k - 1] += (y - loose) * 0.9; }
                            q = turn(aim, y - p, least) * q;
                            face[a][k] = q;
                        }
                        now[a][k] = y;
                    }
                }
            }
            if n < warm { continue; }
            swung.push(face.clone());
            if ring.is_some() { gone.push(away.clone()); }
        }
        let ends: Vec<&Moment> = (warm..seq.len()).map(|n| &moments[n * SUB + SUB - 1]).collect();
        if ring.is_none() { Strands { g, ch: &ch, probes: &probes, local: &local, tip: &tip, shells: fields.shells, unit, least }.drape(&ends, &mut swung, looped); }
        let gone = &gone;
        let frames = ends.iter().zip(&swung).enumerate().map(|(f, (mo, face))| g.iter().enumerate().flat_map(|(a, i)| ch[*i].bones.iter().enumerate().map(move |(k, b)| {
            let up = if k == 0 { mo.real[*i] } else { face[a][k - 1] };
            // A strip of a skirt is tied where the file ties it, give or take what the leg pushed it away.
            let by = gone.get(f).filter(|_| k == 0).map(|x| up.inverse() * x[a]);
            (*b, (up.inverse() * face[a][k]).normalize(), by)
        })).collect()).collect::<Vec<Turned>>();
        frames
    }).collect();
    for g in done { for (f, pose) in g.into_iter().enumerate() { for (b, q, by) in pose {
        c.frames[f].local[b].r = q;
        if let Some(by) = by { let n = &m.nodes[b]; c.frames[f].local[b].t = n.rest.t + by / n.parent.map_or(Vec3::ONE, |p| rest_w.m[p].to_scale_rotation_translation().0); }
    } } }
    ch.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, demo};

    /// Lifts the right thigh, holds it and puts it down again; tells how deep it goes into the skirt, in centimetres, and
    /// whether the skirt twitches.
    fn lifted(angle: f32) -> (f32, bool) {
        let path = std::env::temp_dir().join(format!("livebone-skirt-{angle}.glb"));
        demo::write("person", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        let thigh = r.get("thigh.r").unwrap();
        let mut c = Clip::new("lift", 30.0, (0..40).map(|f| {
            let t = (f as f32 / 12.0).min((39 - f) as f32 / 12.0).min(1.0);
            let mut p = m.rest();
            let w = World::of(&m, &p);
            crate::limb::set_rot(&m, &mut p, &w, thigh, Quat::from_rotation_x(-(t * t * (3.0 - 2.0 * t)) * angle.to_radians()) * w.rot(thigh));
            p
        }).collect());
        let body = Body::of(&m, &r);
        dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body));
        let found = check::run(&m, &r, &c, &body);
        let deep = found.iter().filter(|p| p.part.contains("hangs from Hips") && p.into.as_ref().is_some_and(|x| x.contains("right thigh"))).map(|p| p.amount).fold(0.0, f32::max);
        (deep, found.iter().any(|p| p.what.contains("twitches")))
    }

    #[test]
    fn a_raised_thigh_stays_under_the_skirt() {
        for angle in [60.0, 95.0, 125.0] {
            let (deep, twitches) = lifted(angle);
            assert!(deep < 1.0 && !twitches, "thigh at {angle}: {deep:.1} cm through the skirt, twitches: {twitches}");
        }
    }
}

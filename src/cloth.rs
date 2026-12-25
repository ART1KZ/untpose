//! Hair, skirts, tails and straps: every chain of bones nobody animates follows the body and stays out of it.
use crate::{aside, field::{Fields, Near, Placed, bit}, limb::World, model::{Clip, Model, Pose}, rig::Rig, touch::{self, Body, Kind, Poke}};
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
    // A short skirt may be tied halfway down the thigh: what counts is where the skin of a leg is, not where its joint is.
    let shape = b.shape(m, &m.rest());
    let leg = |p: &touch::Part| p.bones.iter().any(|b| r.legs.iter().any(|l| l.bones.contains(b)));
    let lowest = |p: &touch::Part| p.verts.iter().map(|v| shape[v.0 as usize][v.1 as usize].y).fold(f32::MAX, f32::min);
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
        // A guitar or a bag hangs over the skirt: it presses the cloth in and never lifts it.
        out[i].inside = b.parts.iter().enumerate().filter(|(_, p)| p.kind == Kind::Solid && !p.carried && { let x = w.at(p.bones[0]) - mid; x.x.hypot(x.z) < wide } && !p.bones.contains(&hold) && (p.bones.iter().any(|b| w.at(*b).y < mid.y + r.height * 0.02) || leg(p) && lowest(p) < mid.y)).fold(0, |s, (k, _)| s | bit(k));
        out[i].trunk = b.parts.iter().enumerate().filter(|(_, p)| p.bones.contains(&hold)).fold(0, |s, (k, _)| s | bit(k));
        out[i].around = round;
        out[i].ring = true;
        out[i].next = next;
    }
    out
}

/// One step of the simulation: the body as it stands then.
struct Moment<'a> { /** Only for the moments at which the cloth looks for its place. */ field: Option<Placed<'a>>, root: Vec<(Vec3, Quat)>, /** How a skirt would stand if it were a stiff part of the pelvis. */ drawn: Vec<Quat>, real: Vec<Quat>, others: Vec<Mat4> }

impl<'a> Moment<'a> { fn placed(&self) -> &Placed<'a> { self.field.as_ref().expect("the fields stand at every moment that is asked for") } }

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
struct Strands<'a> { g: &'a [usize], ch: &'a [Chain], probes: &'a [Vec<Vec<Probe>>], local: &'a [(Vec3, Quat)], tip: &'a (dyn Fn(&Chain, usize) -> Vec3 + Sync), shells: u128, unit: f32, least: f32,
    /// How firm each strand is: 1 for a short cut that keeps its shape, near 0 for long hair that only hangs.
    firm: &'a [f32] }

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
                        let near = mo.placed().near(p, far, self.shells);
                        let bone = Bone { most: if k == 0 { ROOT } else { FOLD } * (1.0 - FIRM * self.firm[*i]), probes: &self.probes[*i][k], still, base: face[a][k], p, aim: face[a][k] * tip, drawn: q * tip, near, unit: self.unit };
                        let y = bone.clear(p + bone.aim);
                        let by = turn(bone.aim, y - p, self.least);
                        face[a][k] = (by * face[a][k]).normalize();
                        q = face[a][k];
                    }
                }
            });
            if n < 3 { break; }
            // The last word has smoothness: a strand that jumps from one side of a shoulder to the other is seen at once, a strand that
            // brushes the skin is not.
            for _ in 0..if round + 1 == ROUNDS { 4 } else if round < 8 { 2 } else { 1 } {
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
struct Ring<'a> { g: &'a [usize], ch: &'a [Chain], spots: Vec<(&'a Spot, usize)>, moments: &'a [Moment<'a>],
    /// Which moments are not as they were in the pass before, and how many at the beginning are one and the same.
    moved: &'a [bool], rest: usize, local: &'a [(Vec3, Quat)], rest_w: &'a World, shells: u128, unit: f32 }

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

    /// The bones of one level swing all the way up, once at every moment: where are they in a leg, and where in a hand? What the
    /// legs answer stays true as long as they stay as they are, and is not asked again when it is `known`. `by` is how far the
    /// whole strip goes off along its own way out besides.
    fn sweep(&self, mo: &Moment, k: usize, above: &dyn Fn(usize, usize) -> f32, push: &[Vec3], by: f32, known: Option<&[Sweep]>) -> Vec<Sweep> {
        let first = &self.ch[self.g[0]];
        let slot = |c: usize| self.g.iter().position(|x| *x == c);
        let hang: Vec<Option<Hang>> = (0..self.g.len()).map(|n| (k < self.ch[self.g[n]].bones.len()).then(|| self.hang(mo, n, k, &|j| above(n, j), push[n]))).collect();
        let mut out: Vec<Sweep> = match known { Some(s) => s.iter().map(|x| Sweep { arms: Way::default(), ..*x }).collect(), None => vec![Sweep::default(); self.g.len()] };
        let way: [(f32, f32); TURNS] = std::array::from_fn(|j| turn_of(j).sin_cos());
        // The trunk leans while the cloth hangs down: it lies on the seat just as it lies on a leg.
        let (all_legs, all_seat, all_rest) = (mo.placed().all(self.shells | !first.inside), mo.placed().all(self.shells | !first.trunk), mo.placed().all(self.shells | first.inside | first.trunk));
        for (n, s) in out.iter_mut().enumerate() { if let Some(b) = hang[n] {
            let (h, flat) = (&self.ch[self.g[n]], |v: Vec3| (v - b.axis * v.dot(b.axis)).normalize_or(Vec3::NEG_Y));
            let tip = h.rest[k + 1] - h.rest[k];
            let (from, to) = (flat(b.q * (self.rest_w.rot(h.bones[k]).inverse() * tip)), flat(mo.drawn[self.g[n]] * (self.rest_w.rot(h.parent).inverse() * tip)));
            s.most = from.cross(to).dot(b.axis).atan2(from.dot(to)).max(0.0) + 0.03;
        } }
        let (mut legs, mut seat, mut rest) = (mo.placed().all(!0), mo.placed().all(!0), mo.placed().all(!0));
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
            let (mid, far) = (still + moves.iter().map(|(_, b, _, w)| b.p * *w).sum::<Vec3>(), moves.iter().map(|(_, _, v, w)| v.length() * w).sum::<f32>());
            if known.is_none() { all_legs.within(mid, far, &mut legs); all_seat.within(mid, far, &mut seat); }
            all_rest.within(mid, far, &mut rest);
            let (legs, seat, rest) = ((known.is_none() && !legs.is_empty()).then_some(&legs), (known.is_none() && !seat.is_empty()).then_some(&seat), (!rest.is_empty()).then_some(&rest));
            if legs.is_none() && seat.is_none() && rest.is_none() { continue; }
            // Cloth swings to both sides a little, so the place has to be good for that too.
            for side in [-SWAY * 0.6, 0.0, SWAY * 0.6] {
                // Every point of it goes around in a circle when the strips open: `k0 + k1 cos + k2 sin`.
                let (mut k0, mut k1, mut k2) = (still, Vec3::ZERO, Vec3::ZERO);
                for (_, b, v, w) in &moves {
                    let v = Quat::from_axis_angle(b.axis.cross(*v).normalize_or(Vec3::X), side) * *v;
                    let along = b.axis * v.dot(b.axis);
                    k0 += (b.p + along) * *w;
                    k1 += (v - along) * *w;
                    k2 += b.axis.cross(v) * *w;
                }
                if by > 0.0 { for (n, b, _, w) in &moves { let out = self.off(mo, *n, 0.0) * by * *w; k1 += out; k2 += b.axis.cross(out); } }
                let round: [Vec3; TURNS] = std::array::from_fn(|j| k0 + k1 * way[j].1 + k2 * way[j].0);
                for (what, of) in [(legs, Of::Legs), (seat, Of::Seat), (rest, Of::Arms)] {
                    let Some(what) = what else { continue };
                    let held = |a: f32| { let (sin, cos) = a.sin_cos(); what.holds(k0 + k1 * cos + k2 * sin, |part| s.free(part, self.unit)) };
                    let row = what.round(&round, |part| s.free(part, self.unit));
                    // What no turn frees is not the business of turning.
                    if !row.contains(&true) || !row.contains(&false) { continue; }
                    let edge = |mut wet: f32, mut free: f32| { for _ in 0..4 { let m = (free + wet) * 0.5; if held(m) { wet = m; } else { free = m; } } free };
                    let mut mark = Sweep::default();
                    let side = of.way(&mut mark);
                    for j in 0..TURNS {
                        side.held[j] = row[j] as u16;
                        if j > 0 && row[j - 1] && !row[j] { side.after[j] = edge(turn_of(j - 1), turn_of(j)); }
                        if j + 1 < TURNS && !row[j] && row[j + 1] { side.before[j] = edge(turn_of(j + 1), turn_of(j)); }
                    }
                    for (n, _, _, w) in &moves { if *w > 0.08 { let from = *of.way(&mut mark); of.way(&mut out[*n]).add(&from); } }
                }
            }
        }
        out
    }

    /// Where the beginning of a strip goes that is open by `open`: away from what it lies on.
    fn off(&self, mo: &Moment, n: usize, open: f32) -> Vec3 {
        let (h, q) = (&self.ch[self.g[n]], mo.root[self.g[n]].1);
        Quat::from_axis_angle(q * h.hinge, open) * (q * h.away)
    }

    /// How far the beginning of every strip can go away before it sinks into the trunk for good. Between a thigh and a belly that
    /// are pressed together there is no place for cloth: a little of it may disappear there, a whole skirt may not.
    fn room(&self, mo: &Moment, open: &dyn Fn(usize) -> f32) -> Vec<f32> {
        const STEPS: usize = 10;
        let first = &self.ch[self.g[0]];
        let (most, deep) = (2.0 * LIFT * self.unit, SINK * self.unit);
        (0..self.g.len()).map(|n| {
            let (b, way) = (self.hang(mo, n, 0, &|_| 0.0, Vec3::ZERO), self.off(mo, n, open(n)));
            let i = self.g[n];
            let bone = self.ch[i].bones[0];
            let near = mo.placed().near(b.p + way * most * 0.5, most * 0.5 + 0.1 * self.unit, !first.trunk);
            let spots: Vec<(Vec3, f32)> = self.spots.iter().filter(|(s, l)| *l == 0 && s.chain.iter().any(|x| x.0 == i && x.2 > 0.5)).filter_map(|(s, _)| {
                let v = self.rest_w.rot(bone).inverse() * (s.x - self.rest_w.at(bone));
                (v.length() < 0.08 * self.unit).then(|| { let x = b.p + Quat::from_axis_angle(b.axis, open(n)) * (b.q * v); (x, near.worst(x, 0, |_| 0.0).map_or(0.0, |d| d.depth)) })
            }).collect();
            if spots.is_empty() { return most; }
            (1..=STEPS).map(|k| most * k as f32 / STEPS as f32).find(|by| spots.iter().filter(|(x, was)| near.holds(*x + way * *by, |_| was + deep)).count() * 4 > spots.len()).map_or(most, |by| by - most / STEPS as f32)
        }).collect()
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
            let legs = mo.placed().near(mid, far, self.shells | !first.inside);
            if !legs.holds(at, free) { continue; }
            let rest = mo.placed().near(mid, far, self.shells | first.inside);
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
        let index = |t: usize| (t + 1) * sub / HALVES - 1;
        let moment = |t: usize| &self.moments[index(t)];
        // The body waits before it begins: what holds for the first moment holds for all of them.
        let waits = |t: usize| t > 0 && index(t) < self.rest;
        let each = |f: &(dyn Fn(usize) -> Vec<Sweep> + Sync)| -> Vec<Vec<Sweep>> { let mut v: Vec<Vec<Sweep>> = (0..times).into_par_iter().map(|t| if waits(t) { Vec::new() } else { f(t) }).collect(); for t in 1..times { if waits(t) { v[t] = v[0].clone(); } } v };
        let first = legs.base.is_empty();
        let far = |a: usize, b: usize| { let d = (self.ch[self.g[a]].around - self.ch[self.g[b]].around).rem_euclid(std::f32::consts::TAU); d.min(std::f32::consts::TAU - d) };
        // Round at the top: cloth that rises and falls at full speed around one moment would twitch there.
        let round = 0.05 * fps * HALVES as f32;
        let gap = |t: usize, u: usize| { let d = t.abs_diff(u) as f32; d.hypot(round) - round };
        let near = |t: usize, most: f32, steep: f32| { let reach = (most / steep + round).ceil() as usize; t.saturating_sub(reach)..(t + reach + 1).min(times) };
        let steep = 11.0 / (fps * HALVES as f32);
        // A strip lies on a leg where all of it is free for the first time; what its neighbours or the next moment make of it
        // may be in the way again, so it is asked until all agree.
        let settle = |all: &[&[Sweep]]| -> Open {
            let mut low = vec![vec![0.0f32; strips]; times];
            for _ in 0..3 {
                let raw: Vec<Vec<f32>> = low.iter().zip(all).map(|(l, s)| l.iter().zip(s.iter()).map(|(l, s)| s.free_from(*l)).collect()).collect();
                low = (0..times).into_par_iter().map(|t| (0..strips).map(|n| near(t, MOST, steep).flat_map(|u| raw[u].iter().enumerate().map(move |(o, x)| (u, o, *x))).fold(0.0f32, |low, (u, o, x)| if x > low { low.max(x - steep * gap(t, u) - 1.5 * far(n, o)) } else { low })).collect()).collect();
            }
            // Between two peaks lies a sharp valley, and a leg that kicks goes through it in no time: the cloth does not follow.
            for _ in 0..3 { let was = low.clone(); for (t, l) in low.iter_mut().enumerate() { for (n, x) in l.iter_mut().enumerate() { *x = x.max((was[t.saturating_sub(2)][n] + was[(t + 2).min(times - 1)][n]) * 0.5); } } }
            let raw: Vec<Vec<f32>> = low.iter().zip(all).map(|(l, s)| l.iter().zip(s.iter()).map(|(l, s)| s.arms.free_to(*l)).collect()).collect();
            (0..times).into_par_iter().map(|t| (0..strips).map(|n| { let high = near(t, MOST, steep).map(|u| raw[u][n] + steep * gap(t, u)).fold(MOST, f32::min); (low[t][n], high.max(low[t][n])) }).collect()).collect()
        };
        if legs.base.is_empty() {
            let still = vec![Vec3::ZERO; strips];
            // Cloth goes where it has to move least: where turning a strip would throw it far, it goes off as a whole instead.
            let long: Vec<f32> = self.g.iter().map(|i| self.ch[*i].rest.windows(2).map(|x| x[0].distance(x[1])).sum()).collect();
            let hanging = each(&|t| self.sweep(moment(t), 0, &|_, _| 0.0, &still, 0.0, None));
            // Where turning costs next to nothing there is nothing to compare.
            let cheap: Vec<bool> = hanging.iter().map(|s| s.iter().zip(&long).all(|(s, l)| s.legs.free_from(0.0) * l * 0.5 < 0.02 * self.unit)).collect();
            let off = [0.3, 0.6, 1.0].map(|x| x * LIFT * self.unit).map(|by| (by, each(&|t| if cheap[t] { Vec::new() } else { self.sweep(moment(t), 0, &|_, _| 0.0, &still, by, None) })));
            let tried: Vec<(f32, Vec<Vec<Sweep>>)> = [(0.0, hanging)].into_iter().chain(off).collect();
            let many: Vec<usize> = self.g.iter().map(|i| self.spots.iter().filter(|(s, l)| *l == 0 && s.chain.iter().any(|x| x.0 == *i && x.2 > 0.08)).count()).collect();
            let best: Vec<Vec<usize>> = (0..times).map(|t| (0..strips).map(|n| {
                (0..if cheap[t] { 1 } else { tried.len() }).map(|d| { let way = &tried[d].1[t][n].legs; let a = way.free_from(0.0); // Turned, gone off, and what is still in the way: all in centimetres of cloth. Going off has to be worth it.
                    let stuck = way.least(0.0) as f32 / (3 * many[n]).max(1) as f32;
                    (d, a * long[n] * 0.5 + tried[d].0 + if d > 0 { 0.02 * self.unit } else { 0.0 } + stuck * 0.5 * self.unit) }).min_by(|x, y| x.1.total_cmp(&y.1)).map_or(0, |x| x.0)
            }).collect()).collect();
            let chosen: Vec<Vec<Sweep>> = (0..times).map(|t| (0..strips).map(|n| tried[best[t][n]].1[t][n]).collect()).collect();
            let open = settle(&chosen.iter().map(|x| &x[..]).collect::<Vec<_>>());
            legs.sweeps = vec![tried[0].1.iter().map(|s| Asked { push: still.clone(), above: Vec::new(), got: s.clone() }).collect()];
            legs.room = (0..times).into_par_iter().map(|t| self.room(moment(t), &|n| open[t][n].0)).collect();
            legs.base = (0..times).into_par_iter().map(|t| self.lifts(moment(t), &|n| open[t][n].0).into_iter().enumerate().map(|(n, x)| (x.max(tried[best[t][n]].0), open[t][n].0)).collect()).collect();
        }
        if legs.lifted.is_empty() {
            let steep = self.unit / (fps * HALVES as f32);
            let raw = |u: usize, n: usize| (legs.base[u][n].0 + legs.more.get(u).map_or(0.0, |x| x[n])).min(legs.room[u][n]).min(LIFT * self.unit);
            legs.lifted = (0..times).into_par_iter().map(|t| (0..strips).map(|n| {
                let mut by = 0.0f32;
                for u in near(t, 2.0 * LIFT * self.unit, steep) { for o in 0..strips { let x = raw(u, o); if x > 0.0 { by = by.max(x - steep * gap(t, u) - 0.12 * self.unit * far(n, o)); } } }
                (by, legs.base[t][n].1)
            }).collect()).collect();
        }
        let lifted = legs.lifted.clone();
        let push: Vec<Vec<Vec3>> = (0..times).map(|t| (0..strips).map(|n| { let (by, open) = lifted[t][n]; if by > 0.0 { self.off(moment(t), n, open) * by } else { Vec3::ZERO } }).collect()).collect();
        // Cloth that went out of the way at the waist need not stand up to pass the leg: the opening is looked for again.
        let mut done: Vec<Open> = Vec::new();
        for k in 0..self.levels() {
            let known = legs.sweeps.get(k);
            let above = |t: usize| -> Vec<f32> { (0..k).flat_map(|j| done[j][t].iter().map(|x| x.0)).collect() };
            let start = above(0);
            let mut all: Vec<Option<Asked>> = (0..times).into_par_iter().map(|t| {
                let above = above(t);
                if waits(t) && above == start && push[t] == push[0] { return None; }
                // The same question about the same body has the same answer; where only an arm has moved, that of the legs stays.
                let known = known.map(|s| &s[t]).filter(|s| s.above == above && s.push == push[t]);
                let got = match known { Some(s) if first || !self.moved[index(t)] => s.got.clone(), _ => self.sweep(moment(t), k, &|n, j| above[j * strips + n], &push[t], 0.0, known.map(|s| &s.got[..])) };
                Some(Asked { push: push[t].clone(), above, got })
            }).collect();
            for t in 1..times { if all[t].is_none() { all[t] = all[0].clone(); } }
            let all: Vec<Asked> = all.into_iter().flatten().collect();
            done.push(settle(&all.iter().map(|x| &x.got[..]).collect::<Vec<_>>()));
            if k < legs.sweeps.len() { legs.sweeps[k] = all; } else { legs.sweeps.push(all); }
        }
        (done, lifted)
    }
}

/// What the legs ask of a skirt: how far its strips are pushed away, and for every level, moment and strip where they are.
#[derive(Default)]
struct Legs { base: Vec<Vec<(f32, f32)>>, room: Vec<Vec<f32>>,
    /// What the real skin asked for on top, once the cloth lay on it.
    more: Vec<Vec<f32>>, asked: std::collections::BTreeMap<(usize, usize), f32>, lifted: Vec<Vec<(f32, f32)>>, sweeps: Vec<Vec<Asked>> }

/// What was asked about one level of the cloth at one moment, how far its strips are pushed away and how far the levels above
/// are open, and the answer.
#[derive(Clone)]
struct Asked { push: Vec<Vec3>, above: Vec<f32>, got: Vec<Sweep> }

/// So many openings are tried, from hanging straight down to all the way up.
const TURNS: usize = 22;
fn turn_of(j: usize) -> f32 { MOST * j as f32 / (TURNS - 1) as f32 }

/// For every opening how many spots are in something there, and exactly where it ends and begins around it.
#[derive(Clone, Copy)]
struct Way { held: [u16; TURNS], after: [f32; TURNS], before: [f32; TURNS] }

impl Default for Way { fn default() -> Way { Way { held: [0; TURNS], after: [0.0; TURNS], before: [MOST; TURNS] } } }

impl Way {
    fn add(&mut self, o: &Way) {
        for j in 0..TURNS {
            self.held[j] = self.held[j].saturating_add(o.held[j]);
            self.after[j] = self.after[j].max(o.after[j]);
            self.before[j] = self.before[j].min(o.before[j]);
        }
    }

    /// The smallest opening from `low` on where nothing is in the way, or nearly so. As far as a thigh goes in a chair that costs next to nothing;
    /// beyond it cloth would fly up over the belly. A leg that is kicked up there takes it along all the same, but in a deep squat, where thigh
    /// and belly are pressed together, it rather sinks in a little.
    fn free_from(&self, low: f32) -> f32 {
        let from = (0..TURNS).find(|j| turn_of(*j) >= low - 1e-4).unwrap_or(TURNS - 1);
        let worst = self.held.iter().copied().max().unwrap_or(0).max(1) as f32;
        let price = |j: usize| self.held[j] as f32 / worst + 0.04 * (turn_of(j) - low) + 1.5 * (turn_of(j) - LAID.max(low)).max(0.0);
        let Some(j) = (from..TURNS).min_by(|a, b| price(*a).total_cmp(&price(*b))) else { return low };
        low.max(self.after[j])
    }

    /// How many spots stay in something at the best opening from `low` on.
    fn least(&self, low: f32) -> u16 { (0..TURNS).filter(|j| turn_of(*j) >= low - 1e-4).map(|j| self.held[j]).min().unwrap_or(0) }

    /// How far it may open from `low` on before it meets something.
    fn free_to(&self, low: f32) -> f32 {
        let from = (0..TURNS).rev().find(|j| turn_of(*j) <= low + 1e-4).unwrap_or(0);
        if self.held[from] > 0 { return low; }
        (from..TURNS - 1).find(|j| self.held[*j + 1] > 0).map_or(MOST, |j| self.before[j].max(low))
    }
}

/// What a strip meets: a leg, the seat of the pelvis it hangs on, or anything else.
#[derive(Clone, Copy)]
enum Of { Legs, Seat, Arms }
impl Of { fn way(self, s: &mut Sweep) -> &mut Way { match self { Of::Legs => &mut s.legs, Of::Seat => &mut s.seat, Of::Arms => &mut s.arms } } }

/// Where the bones of a strip are in the legs, and where in anything else, hands above all.
#[derive(Clone, Copy, Default)]
struct Sweep { legs: Way, arms: Way, seat: Way, /** Open that far it stands as it is drawn on the pelvis: more is never needed to lie on the seat. */ most: f32 }

impl Sweep {
    /// The smallest opening from `low` on where neither a leg nor the seat is in the way.
    fn free_from(&self, low: f32) -> f32 { self.legs.free_from(low).max(self.seat.free_from(low.max(0.0)).min(self.most)).max(low) }
}

/// How far every strip has to be open and may be open, for every moment.
type Open = Vec<Vec<(f32, f32)>>;

/// How far a strand may turn at its root and fold between two bones, in radians.
const ROOT: f32 = 1.3;
const FOLD: f32 = 0.95;
/// So often in a frame the place of the cloth is looked for.
const HALVES: usize = 2;
/// So many steps the simulation takes from frame to frame.
const SUB: usize = 8;
/// How far to the side a strip may swing, in radians.
const SWAY: f32 = 0.22;

/// How deep cloth may sink into the trunk where a thigh is pressed against it.
const SINK: f32 = 0.05;

/// How much of its speed hair keeps from step to step, and how firmly it goes back to its cut. Short hair that swings like long hair
/// does not know where to go.
const HAIR_KEEP: f32 = 0.92;
const HAIR_PULL: f32 = 0.19;
/// A short cut is springy: it spreads on a shoulder and sinks into it a little, but does not break in the middle.
const FIRM: f32 = 0.7;

/// How far cloth around the legs stays off the skin: between two of its spots it is flat, and skin is not.
const AIR: f32 = 0.007;

/// How far the beginning of a strip may go away from what it lies on.
const LIFT: f32 = 0.10;

/// How far cloth around the legs may open, in radians: a knee at the chest takes it all the way up.
const MOST: f32 = 2.7;

/// So far a strip opens that lies on the thigh of somebody who sits, in radians.
const LAID: f32 = 1.95;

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

/// The chains that stay; whoever knows a neighbour by its number learns the new one.
fn without(ch: Vec<Chain>, off: impl Fn(&Chain) -> bool) -> Vec<Chain> {
    let stay: Vec<bool> = ch.iter().map(|h| !off(h)).collect();
    let new = |i: usize| stay[i].then(|| stay[..i].iter().filter(|x| **x).count());
    ch.into_iter().enumerate().filter(|(i, _)| stay[*i]).map(|(_, mut h)| { h.next = h.next.and_then(new); h }).collect()
}

/// Lays hair and cloth on the body. A hand that is where a skirt has to be for the legs goes aside, and the cloth falls again.
pub fn dress(m: &Model, r: &Rig, c: &mut Clip, looped: bool, b: &Body, fields: &Fields, off: crate::make::Off) -> usize {
    crate::follow::settle(m, c);
    let ch = without(chains(m, r, b), |h| { let hair = b.parts.iter().any(|p| p.kind == Kind::Hair && p.bones.contains(&h.bones[0])); if hair { off.hair } else { off.cloth } });
    if ch.is_empty() { return 0; }
    let wear = Wear::of(m, r, b, fields, ch);
    let mut last = Last::default();
    wear.follow(c, looped, &mut last, &[]);
    let mut before: (Vec<Pose>, Vec<Vec<Poke>>) = Default::default();
    for _ in 0..3 {
        let like = |a: &Pose, b: &Pose| a.shapes == b.shapes && a.local.iter().zip(&b.local).all(|(x, y)| x.t == y.t && x.r == y.r && x.s == y.s);
        let pokes = b.pokes(m, r, c, &|f| before.0.get(f).filter(|p| like(p, &c.frames[f])).map(|_| before.1[f].clone()));
        before = (c.frames.clone(), pokes.clone());
        if pokes.iter().all(|x| x.is_empty()) { break; }
        wear.follow(c, looped, &mut last, &pokes);
    }
    if c.origin.both_hands { return wear.ch.len(); }
    let room = aside::Room::of(m, r, b);
    for _ in 0..2 { if !aside::make_room(m, &room, c, looped) { break; } wear.follow(c, looped, &mut last, &[]); }
    wear.ch.len()
}

/// What hangs on a body and what it is made of: the same however often it falls.
struct Wear<'a> { m: &'a Model, fields: &'a Fields, unit: f32, metre: f32, ch: Vec<Chain>, groups: Vec<Vec<usize>>, rest_w: World,
    /// Offsets in world size, whatever the scale of the root is.
    local: Vec<(Vec3, Quat)>,
    /// How well a strand keeps the shape it was drawn with, and which part of its weight every bone carries itself.
    hold: Vec<f32>, held: Vec<Vec<Vec3>>, spots: Vec<Spot>, others: Vec<usize>, probes: Vec<Vec<Vec<Probe>>>,
    /// Every bone whose place matters to what hangs.
    asked: Vec<usize> }

/// What the pass before has seen: only what is different now is worked out again.
#[derive(Default)]
struct Last<'a> { body: Vec<Vec<Mat4>>, moments: Vec<Moment<'a>>, legs: Vec<Legs> }

impl<'a> Wear<'a> {
    fn of(m: &'a Model, r: &Rig, b: &Body, fields: &'a Fields, ch: Vec<Chain>) -> Wear<'a> {
        let rest_w = World::of(m, &m.rest());
        let local: Vec<(Vec3, Quat)> = (0..m.nodes.len()).map(|i| { let t = m.nodes[i].rest; let s = m.nodes[i].parent.map_or(Vec3::ONE, |p| rest_w.m[p].to_scale_rotation_translation().0); (t.t * s, t.r) }).collect();
        let unit = r.height / 1.65;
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
        // Chains that share cloth or stand next to each other are one thing, the rest move on their own.
        let mut of: Vec<usize> = (0..ch.len()).collect();
        let mut tie = |a: usize, b: usize| { let (x, y) = (of[a].min(of[b]), of[a].max(of[b])); for v in of.iter_mut() { if *v == y { *v = x; } } };
        for (i, h) in ch.iter().enumerate() { if let Some(o) = h.next { tie(i, o); } }
        for s in &spots { if let Some(first) = s.chain.first() { for x in &s.chain { if x.2 > 0.1 && first.2 > 0.1 && ch[x.0].ring == ch[first.0].ring { tie(first.0, x.0); } } } }
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for i in 0..ch.len() { if of[i] == i { groups.push((0..ch.len()).filter(|k| of[*k] == i).collect()); } }
        let mut asked: Vec<usize> = fields.bones().chain(others.iter().copied()).chain(ch.iter().flat_map(|h| [h.parent, h.hold])).collect();
        asked.sort_unstable();
        asked.dedup();
        Wear { m, fields, unit, metre: r.metre, groups, rest_w, local, hold, held, spots, others, probes, asked, ch }
    }

    fn tip(&self, h: &Chain, k: usize) -> Vec3 { if k + 1 < h.bones.len() { self.local[h.bones[k + 1]].0 } else { self.rest_w.rot(h.bones[k]).inverse() * (h.rest[k + 1] - h.rest[k]) } }

    /// One moment between two frames. Where the body stands still they are the same one.
    fn moment(&self, a: &World, b: &World, t: f32, still: bool, field: bool) -> Moment<'a> {
        let mat = |i: usize| {
            if still { return b.m[i]; }
            let (sc, q0, p0) = a.m[i].to_scale_rotation_translation();
            let (_, q1, p1) = b.m[i].to_scale_rotation_translation();
            Mat4::from_scale_rotation_translation(sc, q0.slerp(q1, t), p0.lerp(p1, t))
        };
        let of = |i: usize| { let x = mat(i); (x.w_axis.truncate(), x.to_scale_rotation_translation().1) };
        Moment { field: field.then(|| self.fields.place_by(&mat)), drawn: self.ch.iter().map(|h| of(h.hold).1 * self.rest_w.rot(h.hold).inverse() * self.rest_w.rot(h.parent)).collect(), real: self.ch.iter().map(|h| of(h.parent).1).collect(), root: self.ch.iter().map(|h| {
            let (p, q) = of(h.parent);
            if h.hold == h.parent && !h.ring { return (p, q); }
            // It stays tied where the file ties it, but hangs from the bone it really hangs from.
            let tied = p + q * self.local[h.bones[0]].0;
            let mut q = of(h.hold).1 * self.rest_w.rot(h.hold).inverse() * self.rest_w.rot(h.parent);
            // A skirt is drawn hanging down, and down it hangs however the pelvis leans: carried along like a stiff bell it would
            // stand out behind a body that bends or squats. Close to the ground it lies on it as it was drawn, and a
            // body that goes over its head takes it along.
            if h.ring {
                let up = q * h.up;
                let long: f32 = h.rest.windows(2).map(|x| x[0].distance(x[1])).sum();
                let lean = up.angle_between(Vec3::Y);
                let clear = ((tied.y - 0.3 * long) / (0.7 * long).max(1e-4)).clamp(0.0, 1.0);
                let over = ((170f32.to_radians() - lean) / 80f32.to_radians()).clamp(0.0, 1.0);
                if lean > 1e-3 { q = Quat::from_axis_angle(up.cross(Vec3::Y).normalize_or(Vec3::X), lean * clear * over) * q; }
            }
            (tied - q * self.local[h.bones[0]].0, q)
        }).collect(), others: self.others.iter().map(|i| mat(*i)).collect() }
    }

    /// With `looped` the cloth first plays the whole clip once, so its end flows into its start.
    fn follow(&self, c: &mut Clip, looped: bool, last: &mut Last<'a>, pokes: &[Vec<Poke>]) {
        let Wear { m, fields, unit, ch, rest_w, local, hold, held, spots, probes, groups, .. } = self;
        let (m, fields, unit) = (*m, *fields, *unit);
        let tip = |h: &Chain, k: usize| self.tip(h, k);
        let worlds: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
        let least = 0.002 * unit;
        let dt = 1.0 / (c.fps * SUB as f32);
        let steady = (240.0 / (c.fps * SUB as f32)).max(0.1);
        let weight = 9.8 * self.metre * dt * dt;
        let still = (c.fps * 0.5) as usize;
        let seq: Vec<usize> = std::iter::repeat_n(0, still).chain(0..if looped { c.frames.len() } else { 0 }).chain(0..c.frames.len()).collect();
        let warm = seq.len() - c.frames.len();
        // Every moment between two frames, once for all chains and all passes in which the body does the same.
        let body: Vec<Vec<Mat4>> = worlds.iter().map(|w| self.asked.iter().map(|i| w.m[*i]).collect()).collect();
        let moved: Vec<bool> = (0..body.len()).map(|f| last.body.get(f) != Some(&body[f])).collect();
        last.body = body;
        let one = |i: usize| {
            let (n, s) = (i / SUB, i % SUB + 1);
            let (f, f0) = (seq[n], if n == 0 { 0 } else { seq[n - 1] });
            (last.moments.len() != seq.len() * SUB || moved[f] || moved[f0]).then(|| self.moment(&worlds[f0], &worlds[f], s as f32 / SUB as f32, f == f0, s % (SUB / HALVES) == 0))
        };
        let fresh: Vec<Option<Moment>> = (0..seq.len() * SUB).into_par_iter().map(one).collect();
        let new: Vec<bool> = fresh.iter().map(|x| x.is_some()).collect();
        if last.moments.len() == fresh.len() { for (x, y) in last.moments.iter_mut().zip(fresh) { if let Some(y) = y { *x = y; } } } else { last.moments = fresh.into_iter().flatten().collect(); }
        let moments = &last.moments;
        if last.legs.is_empty() { last.legs.resize_with(groups.len(), Default::default); }
        let same = !moved.contains(&true);
        let done: Vec<Vec<Turned>> = groups.par_iter().zip(last.legs.par_iter_mut()).map(|(g, mind)| {
            // What hangs freely lies as it lay when the body did not move.
            if same && !ch[g[0]].ring { return Vec::new(); }
            let mut now: Vec<Vec<Vec3>> = g.iter().map(|i| {
                let h = &ch[*i];
                let (mut p, mut q) = moments[0].root[*i];
                h.bones.iter().enumerate().map(|(k, b)| { p += q * local[*b].0; q *= local[*b].1; p + q * tip(h, k) }).collect()
            }).collect();
            let mut old = now.clone();
            let ring = ch[g[0]].ring.then(|| Ring { g, ch, spots: spots.iter().filter(|s| s.chain.iter().any(|x| g.contains(&x.0))).map(|s| (s, Ring::level(ch, s))).collect(), moments, moved: &new, rest: (still + 1) * SUB, local, rest_w, shells: fields.shells, unit });
            if ring.is_some() && pokes.iter().any(|x| !x.is_empty()) {
                // The fields are stiff pieces of a leg; real skin folds. What still shows is asked to go further, right there.
                mind.more.resize(seq.len() * HALVES, vec![0.0; g.len()]);
                for (f, l) in pokes.iter().enumerate() { for (k, t, far) in l {
                    let mut share = vec![0.0f32; g.len()];
                    for i in t { for (bone, w) in &m.meshes[*k as usize].skin[*i as usize] { if let Some(n) = g.iter().position(|i| ch[*i].bones.contains(&(*bone as usize))) { share[n] += w / 3.0; } } }
                    let all: f32 = share.iter().sum();
                    if all < 0.15 { continue; }
                    let by = ((far + 0.003 * unit) / all).min(0.05 * unit);
                    for (n, w) in share.iter().enumerate() { if *w > 0.05 { for t in 0..HALVES { let x = &mut mind.asked.entry(((warm + f) * HALVES + t, n)).or_default(); **x = x.max(by); } } }
                } }
                for ((t, n), by) in std::mem::take(&mut mind.asked) { let x = &mut mind.more[t][n]; *x = (*x + by).min(LIFT * unit); }
                mind.lifted.clear();
            }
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
                            let keep = if h.ring { 0.91f32 } else { HAIR_KEEP }.powf(steady);
                            let drop = (Vec3::NEG_Y - mo.root[*i].1 * held[*i][k]) * weight;
                            let mut y = x + (x - old[a][k]) * keep + drop;
                            let pull = if h.ring { 0.17 - 0.07 * k.min(1) as f32 } else { HAIR_PULL - 0.05 * k.min(1) as f32 };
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
                                y = p + (bent(aim, y - p, if k == 0 { ROOT } else { FOLD } * (1.0 - FIRM * hold[*i]))).normalize_or(aim / l) * l;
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
            if ring.is_none() { Strands { g, ch, probes, local, tip: &tip, shells: fields.shells, unit, least, firm: hold }.drape(&ends, &mut swung, looped); }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, demo};

    #[test]
    fn what_is_switched_off_is_not_touched() {
        let path = std::env::temp_dir().join(format!("livebone-off-{}.glb", std::process::id()));
        crate::demo::write("person", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        let rest = m.rest();
        let moved = |off: crate::make::Off| -> (usize, usize) {
            let mut c = Clip::new("off", 30.0, (0..20).map(|f| { let mut p = m.rest(); p.local[r.roles["hips"]].r = Quat::from_rotation_y(f as f32 * 0.1) * p.local[r.roles["hips"]].r; p }).collect());
            dress(&m, &r, &mut c, false, &body, &fields, off);
            let of = |kind: Kind| body.parts.iter().filter(|p| p.kind == kind).flat_map(|p| &p.bones).filter(|b| c.frames[19].local[**b].r.angle_between(rest.local[**b].r) > 0.01).count();
            (of(Kind::Hair), of(Kind::Cloth))
        };
        let (hair, cloth) = moved(Default::default());
        assert!(hair > 0 && cloth > 0, "{hair} {cloth}");
        assert_eq!(moved(crate::make::Off { hair: true, ..Default::default() }).0, 0);
        assert!(moved(crate::make::Off { hair: true, ..Default::default() }).1 > 0);
        assert_eq!(moved(crate::make::Off { cloth: true, hair: true, ..Default::default() }), (0, 0));
    }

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
        dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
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

    /// Whoever bends over does not wear a bell: behind the body the cloth falls to the back of the legs, in front it hangs free.
    #[test]
    fn a_skirt_hangs_down_however_the_pelvis_leans() {
        let path = std::env::temp_dir().join("livebone-skirt-lean.glb");
        demo::write("person", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        let body = Body::of(&m, &r);
        let strips = skirts(&m, &r, &body);
        assert!(!strips.is_empty());
        for lean in [-25.0f32, 30.0, 55.0, 75.0] {
            let hips = r.roles["hips"];
            let mut c = Clip::new("lean", 30.0, (0..40).map(|f| {
                let t = (f as f32 / 25.0).min(1.0);
                let mut p = m.rest();
                let w = World::of(&m, &p);
                let turn = Quat::from_axis_angle(Vec3::Y.cross(r.forward), (t * t * (3.0 - 2.0 * t) * lean).to_radians());
                crate::limb::set_rot(&m, &mut p, &w, hips, turn * w.rot(hips));
                // The legs stay where they are.
                for l in &r.legs { let now = World::of(&m, &p); crate::limb::set_rot(&m, &mut p, &now, l.bones[0], w.rot(l.bones[0])); }
                p
            }).collect());
            dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
            let w = World::of(&m, &c.frames[39]);
            for (bones, end) in &strips[0] {
                let (a, z) = (w.at(bones[0]), w.m[bones[bones.len() - 1]].transform_point3(*end));
                let out = (z - a).normalize().angle_between(Vec3::NEG_Y).to_degrees();
                assert!(out < if lean > 60.0 { 60.0 } else { 45.0 }, "pelvis at {lean}: a strip stands {out:.0} degrees off");
            }
            let found = check::run(&m, &r, &c, &body);
            let deep = found.iter().filter(|p| p.part.contains("hangs from Hips")).map(|p| p.amount).fold(0.0, f32::max);
            assert!(deep < 2.0, "pelvis at {lean}: {deep:.1} cm through the skirt");
        }
    }

    #[test]
    fn a_thing_that_hangs_over_the_skirt_does_not_lift_it() {
        let path = std::env::temp_dir().join("livebone-skirt-thing.glb");
        demo::write("person", &path).unwrap();
        let hem = |thing: bool| {
            let mut m = Model::load(&path).unwrap();
            let r = Rig::detect(&m).unwrap();
            // A board across the front of the skirt, some of it inside the cloth.
            if thing { demo::hang(&mut m, &r, &[(-0.35, 0.12), (0.35, 0.12)], 60.0, Vec3::new(0.0, -0.05, 0.17)); }
            let mut c = Clip::new("still", 30.0, vec![m.rest(); 20]);
            let body = Body::of(&m, &r);
            dress(&m, &r, &mut c, false, &body, &Fields::of(&m, &r, &body), Default::default());
            let w = World::of(&m, &c.frames[10]);
            let ends: Vec<f32> = chains(&m, &r, &body).iter().filter(|c| c.ring).map(|c| w.at(*c.bones.last().unwrap()).y).collect();
            assert!(ends.len() > 3);
            ends
        };
        let (with, without) = (hem(true), hem(false));
        let most = with.iter().zip(&without).map(|(a, b)| a - b).fold(0.0, f32::max);
        assert!(most < 0.02, "the hem goes up by {:.1} cm", most * 100.0);
    }
}

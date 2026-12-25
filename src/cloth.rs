//! Hair, skirts, tails and straps: every chain of bones nobody animates follows the body and stays out of it.
use crate::{field::{Fields, Placed, bit}, limb::World, model::{Clip, Model}, rig::Rig, touch::{self, Body, Kind}};
use glam::{Mat4, Quat, Vec3};
use rayon::prelude::*;

struct Chain { bones: Vec<usize>, parent: usize, ring: bool, inside: u128, trunk: u128, next: Option<usize>, rest: Vec<Vec3>,
    /// The bone whose turn the chain follows. For a strip of a skirt that is the pelvis, even if the file ties it to a thigh.
    hold: usize,
    /// The axis a strip of a skirt opens around, in the space of its parent at rest.
    hinge: Vec3 }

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
        out.push(Chain { bones, parent: p, ring: false, inside: 0, trunk: 0, next: None, rest, hold: p, hinge: Vec3::X });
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
        let next = group.iter().filter(|k| **k != i).min_by(|x, y| (ang(**x) - me).rem_euclid(std::f32::consts::TAU).total_cmp(&(ang(**y) - me).rem_euclid(std::f32::consts::TAU))).copied();
        // They have to go around it: strips across the back are a cape and lie on the body like any other strand.
        let mut turns: Vec<f32> = group.iter().map(|k| { let d = out[*k].rest[0] - w.at(hold); d.x.atan2(d.z) }).collect();
        turns.sort_by(f32::total_cmp);
        let widest = (0..turns.len()).map(|k| (turns[(k + 1) % turns.len()] - turns[k]).rem_euclid(std::f32::consts::TAU)).fold(0.0, f32::max);
        if widest > 2.6 { continue; }
        let (a, z) = (out[i].rest[0], out[i].rest[out[i].rest.len() - 1]);
        let away = Vec3::new(a.x - mid.x, 0.0, a.z - mid.z).normalize_or(Vec3::Z);
        out[i].hold = hold;
        out[i].hinge = w.rot(out[i].parent).inverse() * (z - a).cross(away).normalize_or(Vec3::X);
        // Legs and the pelvis are inside the ring: below its top and closer to its middle than its hem.
        let wide = group.iter().map(|k| { let d = out[*k].rest[out[*k].rest.len() - 1] - mid; d.x.hypot(d.z) }).fold(0.0, f32::max);
        out[i].inside = b.parts.iter().enumerate().filter(|(_, p)| p.kind == Kind::Solid && { let x = w.at(p.bones[0]) - mid; x.x.hypot(x.z) < wide } && !p.bones.contains(&hold) && p.bones.iter().any(|b| w.at(*b).y < mid.y + r.height * 0.02)).fold(0, |s, (k, _)| s | bit(k));
        out[i].trunk = b.parts.iter().enumerate().filter(|(_, p)| p.bones.contains(&hold)).fold(0, |s, (k, _)| s | bit(k));
        out[i].ring = true;
        out[i].next = next;
    }
    out
}

/// One step of the simulation: the body as it stands then.
struct Moment<'a> { placed: Placed<'a>, root: Vec<(Vec3, Quat)>, real: Vec<Quat>, others: Vec<Mat4> }

/// A spot of the real surface: the chain bones that carry it (chain, bone, share, place in the space of the bone), the
/// other bones that hold it back, and how deep in which part it is drawn.
struct Spot { chain: Vec<(usize, usize, f32, Vec3)>, other: Vec<(usize, f32, Vec3)>, rest: Vec<(usize, f32)> }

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
            let mut s = Spot { chain: Vec::new(), other: Vec::new(), rest: Vec::new() };
            for (bone, w) in mix {
                let at = rest_w.rot(bone).inverse() * (x - rest_w.at(bone));
                match place[bone] {
                    Some((i, j)) => s.chain.push((i, j, w, at)),
                    None => { let o = others.iter().position(|y| *y == bone).unwrap_or_else(|| { others.push(bone); others.len() - 1 }); s.other.push((o, w, rest_w.m[bone].inverse().transform_point3(x))); }
                }
            }
            s.rest = drawn(&placed, x, fields.shells, unit);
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

/// A spot of real hair that a bone of a strand carries, in the space of the bone, and how deep in which part it is drawn.
struct Probe { at: Vec3, rest: Vec<(usize, f32)> }

/// A strand is a sheet, not a line: its edges have to stay out of the body too. A few spots far from each other tell enough.
fn probes(ch: &[Chain], spots: &[Spot], fields: &Fields, rest_w: &World, unit: f32) -> Vec<Vec<Vec<Probe>>> {
    let placed = fields.place(rest_w);
    ch.par_iter().enumerate().map(|(i, h)| (0..h.bones.len()).map(|k| {
        let turn = rest_w.rot(h.bones[k]);
        let tip = turn.inverse() * (h.rest[k + 1] - h.rest[k]);
        let near: Vec<Vec3> = spots.iter().flat_map(|s| s.chain.iter().filter(|x| x.0 == i && x.1 == k && x.2 > 0.35).map(|x| x.3)).collect();
        let mut keep = vec![tip, tip * 0.5];
        while keep.len() < 12 {
            let far = |x: &Vec3| keep.iter().map(|y| y.distance(*x)).fold(f32::MAX, f32::min);
            match near.iter().max_by(|a, b| far(a).total_cmp(&far(b))) { Some(x) if far(x) > 0.012 * unit => keep.push(*x), _ => break }
        }
        keep.into_iter().map(|at| {
            Probe { at, rest: drawn(&placed, h.rest[k] + turn * at, fields.shells, unit) }
        }).collect()
    }).collect()).collect()
}

/// One bone of a strand, a strip or a tail at one moment. `aim` is where it would point by itself.
struct Bone<'a> { probes: &'a [Probe], base: Quat, p: Vec3, aim: Vec3, placed: &'a Placed<'a>, shells: u128, unit: f32 }

impl Bone<'_> {
    /// The spot that is deepest in the body when the end of the bone is at `y`: how deep, where, and the way out.
    fn worst(&self, y: Vec3, skip: u128) -> Option<(f32, Vec3, Vec3)> {
        let l = self.aim.length();
        let turn = Quat::from_rotation_arc(self.aim / l, (y - self.p).normalize_or(self.aim / l)) * self.base;
        self.probes.iter().filter_map(|probe| {
            let at = self.p + turn * probe.at;
            let d = self.placed.worst(at, self.shells | skip, |part| probe.rest.iter().find(|x| x.0 == part).map_or(-0.002 * self.unit, |x| x.1))?;
            Some((d.depth, at, d.out))
        }).max_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// What hangs freely turns the shortest way out of whatever it touches.
    fn clear(&self, mut y: Vec3) -> Vec3 {
        let mut best = (f32::MAX, y);
        for _ in 0..10 {
            let Some((depth, at, out)) = self.worst(y, 0) else { return y };
            if depth < best.0 { best = (depth, y); }
            let arm = at - self.p;
            // Right at the root there is no lever: such a spot cannot be freed by turning.
            let by = arm.cross(out * (depth + 0.001 * self.unit)) / (arm.length_squared() + (0.02 * self.unit).powi(2));
            y = self.p + Quat::from_scaled_axis(by.clamp_length_max(0.4)) * (y - self.p);
        }
        best.1
    }

}

/// Where a bone points now that by itself would point along `aim`. Files are full of bones without length, two joints on
/// one spot; such a bone has no direction to turn to and only passes on what holds it.
fn turn(aim: Vec3, to: Vec3, least: f32) -> Quat {
    if aim.length() < least { return Quat::IDENTITY; }
    Quat::from_rotation_arc(aim.normalize(), to.normalize_or(aim.normalize()))
}

/// Joints and turns of one chain for given ends of its bones.
fn stand(h: &Chain, (mut p, mut q): (Vec3, Quat), local: &[(Vec3, Quat)], tip: &dyn Fn(&Chain, usize) -> Vec3, now: &[Vec3], least: f32) -> Vec<(Vec3, Quat)> {
    (0..h.bones.len()).map(|k| {
        p += q * local[h.bones[k]].0;
        q *= local[h.bones[k]].1;
        let aim = q * tip(h, k);
        q = turn(aim, now[k] - p, least) * q;
        (p, q)
    }).collect()
}

/// Cloth that goes around the legs at one moment.
struct Ring<'a> { g: &'a [usize], ch: &'a [Chain], spots: &'a [&'a Spot], mo: &'a Moment<'a>, shells: u128, unit: f32 }

impl Ring<'_> {
    /// What goes around the legs lies on them from outside. Every spot of the cloth looks for its place from outside inwards,
    /// so cloth never ends up between the legs or in them, whatever they do; a spot between two strips opens both alike.
    /// With `press` it is the other way round: what lies outside, a hand for example, presses the cloth in.
    /// Tells by what angle every strip has to turn.
    fn turns(&self, stands: &[Vec<(Vec3, Quat)>], press: bool, reach: f32) -> Vec<f32> {
        const STEP: f32 = 0.08;
        let (ch, mo) = (self.ch, self.mo);
        let slot = |c: usize| self.g.iter().position(|x| *x == c);
        let hinge: Vec<(Vec3, Vec3)> = self.g.iter().enumerate().map(|(n, i)| (stands[n][0].0, mo.root[*i].1 * ch[*i].hinge)).collect();
        let first = &ch[self.g[0]];
        // The trunk the cloth is tied to neither opens it nor presses it in.
        let skip = self.shells | if press { first.inside | first.trunk } else { !first.inside };
        let long = first.rest.windows(2).map(|x| x[0].distance(x[1])).sum::<f32>();
        let mut wish = vec![0.0f32; self.g.len()];
        for s in self.spots {
            let still: Vec3 = s.other.iter().map(|(o, w, at)| mo.others[*o].transform_point3(*at) * *w).sum();
            let arms: Vec<(usize, Vec3, f32)> = s.chain.iter().filter_map(|(c, k, w, at)| { let n = slot(*c)?; let (p, q) = stands[n][*k]; Some((n, p + q * *at - hinge[n].0, *w)) }).collect();
            // A spot next to the waist cannot be freed by opening.
            if arms.iter().map(|(n, v, w)| (*v - hinge[*n].1 * v.dot(hinge[*n].1)).length() * w).sum::<f32>() < long * 0.2 { continue; }
            let held = |by: f32| {
                let at = still + arms.iter().map(|(n, v, w)| (hinge[*n].0 + Quat::from_axis_angle(hinge[*n].1, by) * *v) * *w).sum::<Vec3>();
                mo.placed.worst(at, skip, |part| s.rest.iter().find(|x| x.0 == part).map_or(-0.002 * self.unit, |x| x.1)).is_some()
            };
            let by = if press {
                if !held(0.0) { continue; }
                let Some(a) = (1..=10).map(|k| k as f32 * -0.05).find(|a| !held(*a)) else { continue };
                a
            } else {
                let mut a = reach;
                while a > 0.0 && !held(a) { a -= STEP; }
                if a <= 0.0 { a = 0.0; if !held(a) { continue; } }
                let (mut wet, mut free) = (a, a + STEP);
                for _ in 0..3 { let m = (free + wet) * 0.5; if held(m) { wet = m; } else { free = m; } }
                free
            };
            for (n, _, w) in &arms { if *w > 0.08 { wish[*n] = if press { wish[*n].min(by) } else { wish[*n].max(by) }; } }
        }
        wish
    }
}

/// How far cloth around the legs may open, in radians: a knee at the chest takes it all the way up.
const MOST: f32 = 2.3;

/// With `looped` the cloth first plays the whole clip once, so its end flows into its start.
pub fn follow(m: &Model, r: &Rig, c: &mut Clip, looped: bool, b: &Body, fields: &Fields) -> usize {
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
    let gap: Vec<Vec<f32>> = ch.iter().map(|h| h.next.map_or(Vec::new(), |o| h.rest[1..].iter().zip(&ch[o].rest[1..]).map(|(a, b)| a.distance(*b)).collect())).collect();
    let (spots, others) = surface(m, b, &ch, fields, &rest_w, unit);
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
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..ch.len() { if of[i] == i { groups.push((0..ch.len()).filter(|k| of[*k] == i).collect()); } }
    let done: Vec<Vec<Vec<(usize, Quat)>>> = groups.par_iter().map(|g| {
        let mut now: Vec<Vec<Vec3>> = g.iter().map(|i| {
            let h = &ch[*i];
            let (mut p, mut q) = moments[0].root[*i];
            h.bones.iter().enumerate().map(|(k, b)| { p += q * local[*b].0; q *= local[*b].1; p + q * tip(h, k) }).collect()
        }).collect();
        let mut old = now.clone();
        let own: Vec<&Spot> = if ch[g[0]].ring { spots.iter().filter(|s| s.chain.iter().any(|x| g.contains(&x.0))).collect() } else { Vec::new() };
        let mut frames = Vec::with_capacity(seq.len() - warm);
        for n in 0..seq.len() {
            for s in 0..SUB {
                let mo = &moments[n * SUB + s];
                for (g, i) in g.iter().enumerate() {
                    let h = &ch[*i];
                    let hair = !h.ring;
                    let (mut p, mut q) = mo.root[*i];
                    for k in 0..h.bones.len() {
                        let b = h.bones[k];
                        p += q * local[b].0;
                        q *= local[b].1;
                        let aim = q * tip(h, k);
                        let l = aim.length();
                        if l < least { now[g][k] = p + aim; old[g][k] = p + aim; continue; }
                        let x = now[g][k];
                        let keep = if hair { 0.95f32 } else { 0.91 }.powf(steady);
                        // The drawn shape already hangs under its weight; only what has turned since then pulls it down.
                        let drop = (Vec3::NEG_Y - q * rest_w.rot(b).inverse() * Vec3::NEG_Y) * weight;
                        let mut y = x + (x - old[g][k]) * keep + drop;
                        let pull = if hair { 0.14 - 0.05 * k.min(1) as f32 } else { 0.17 - 0.07 * k.min(1) as f32 };
                        y = y.lerp(p + aim, 1.0 - (1.0 - pull * hold[*i]).powf(steady));
                        y = p + (y - p).normalize_or(aim / l) * l;
                        // From the root to the tip: every bone turns out of the body around its own beginning, and the next one
                        // starts from where it came to lie. So a strand drapes over a shoulder instead of standing off it.
                        let bone = Bone { probes: &probes[*i][k], base: q, p, aim, placed: &mo.placed, shells: fields.shells, unit };
                        let free = y;
                        if !h.ring { y = bone.clear(y); }
                        y = p + (y - p).normalize_or(aim / l) * l;
                        let before = x + (y - free) * 0.95;
                        old[g][k] = before;
                        now[g][k] = y;
                        q = turn(aim, y - p, least) * q;
                    }
                }
                if !ch[g[0]].ring { continue; }
                // The strips of a skirt are one cloth: neighbours neither part nor meet.
                for _ in 0..3 { for (a_i, i) in g.iter().enumerate() {
                    let Some(o) = ch[*i].next else { continue };
                    let Some(b_i) = g.iter().position(|x| *x == o) else { continue };
                    for k in 0..now[a_i].len().min(now[b_i].len()) {
                        let d = now[b_i][k] - now[a_i][k];
                        let n = d.length().max(1e-6);
                        let e = d / n * (n - n.clamp(gap[*i][k] * 0.7, gap[*i][k] * 1.35)) * 0.25;
                        now[a_i][k] += e;
                        now[b_i][k] -= e;
                    }
                } }
                let ring = Ring { g, ch: &ch, spots: &own, mo, shells: fields.shells, unit };
                // First a hand presses the cloth in; the leg under it has the last word. At the start nobody knows where it hangs.
                for (press, reach) in [(true, 0.0), (false, if n == 0 && s == 0 { MOST } else { 0.4 }), (false, 0.16)] {
                    let stands: Vec<Vec<(Vec3, Quat)>> = g.iter().enumerate().map(|(n, i)| stand(&ch[*i], mo.root[*i], &local, &tip, &now[n], least)).collect();
                    for (n, by) in ring.turns(&stands, press, reach).into_iter().enumerate() {
                        if by.abs() < 1e-3 { continue; }
                        let (o, q) = (stands[n][0].0, Quat::from_axis_angle(mo.root[g[n]].1 * ch[g[n]].hinge, by));
                        for k in 0..now[n].len() { let to = o + q * (now[n][k] - o); old[n][k] += (to - now[n][k]) * 0.95; now[n][k] = to; }
                    }
                }
            }
            if n < warm { continue; }
            let mo = &moments[n * SUB + SUB - 1];
            let mut pose = Vec::new();
            for (g, i) in g.iter().enumerate() {
                let h = &ch[*i];
                let (mut p, mut q) = mo.root[*i];
                for k in 0..h.bones.len() {
                    let b = h.bones[k];
                    p += q * local[b].0;
                    let base = q * local[b].1;
                    let aim = base * tip(h, k);
                    let turned = turn(aim, now[g][k] - p, least) * base;
                    let up = if k == 0 { mo.real[*i] } else { q };
                    pose.push((b, (up.inverse() * turned).normalize()));
                    q = turned;
                }
            }
            frames.push(pose);
        }
        frames
    }).collect();
    for g in done { for (f, pose) in g.into_iter().enumerate() { for (b, q) in pose { c.frames[f].local[b].r = q; } } }
    ch.len()
}

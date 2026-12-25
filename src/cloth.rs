//! Hair, skirts, tails and straps: every chain of bones nobody animates follows the body and stays out of it.
use crate::{field::{Fields, Placed, bit}, limb::World, model::{Clip, Model}, rig::Rig, touch::{self, Body, Kind}};
use glam::{Mat4, Quat, Vec3};
use rayon::prelude::*;

pub struct Capsule { pub a: usize, pub b: usize, pub ra: f32, pub rb: f32 }

struct Chain { bones: Vec<usize>, parent: usize, ring: bool, inside: u128, next: Option<usize>, rest: Vec<Vec3>,
    /// The bone whose turn the chain follows. For a strip of a skirt that is the pelvis, even if the file ties it to a thigh.
    hold: usize,
    /// The axis a strip of a skirt opens around, in the space of its parent at rest.
    hinge: Vec3 }

/// Body capsules measured on the skin itself.
pub fn body(m: &Model, r: &Rig) -> Vec<Capsule> {
    let rest = m.rest();
    let w = World::of(m, &rest);
    let skin: Vec<(usize, Vec3)> = m.meshes.iter().enumerate().flat_map(|(k, mesh)| {
        let v = m.deform(mesh, k, &rest, &w.m);
        mesh.skin.iter().zip(v).filter_map(|(s, p)| s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).filter(|x| x.1 > 0.55).map(|x| (x.0 as usize, p))).collect::<Vec<_>>()
    }).collect();
    let pairs = [("thigh.l", "shin.l"), ("thigh.r", "shin.r"), ("shin.l", "foot.l"), ("shin.r", "foot.r"), ("arm.l", "forearm.l"), ("arm.r", "forearm.r"), ("forearm.l", "hand.l"), ("forearm.r", "hand.r"), ("hips", "spine"), ("spine", "chest"), ("chest", "neck"), ("neck", "head")];
    pairs.iter().filter_map(|(a, b)| {
        let (a, b) = (r.get(a)?, r.get(b)?);
        let (pa, pb) = (w.at(a), w.at(b));
        let ax = pb - pa;
        let mut near = [Vec::new(), Vec::new()];
        for (bone, p) in &skin {
            if *bone != a { continue; }
            let u = (*p - pa).dot(ax) / ax.length_squared();
            if (0.0..=1.0).contains(&u) { near[usize::from(u > 0.5)].push((*p - pa - ax * u).length()); }
        }
        let mut size = |k: usize| { let v: &mut Vec<f32> = &mut near[k]; v.sort_by(f32::total_cmp); v.get(v.len() * 8 / 10).copied() };
        let (ra, rb) = (size(0), size(1));
        let ra = ra.or(rb)?;
        Some(Capsule { a, b, ra, rb: rb.unwrap_or(ra) })
    }).collect()
}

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
        out.push(Chain { bones, parent: p, ring: false, inside: 0, next: None, rest, hold: p, hinge: Vec3::X });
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
        let (a, z) = (out[i].rest[0], out[i].rest[out[i].rest.len() - 1]);
        let away = Vec3::new(a.x - mid.x, 0.0, a.z - mid.z).normalize_or(Vec3::Z);
        out[i].hold = hold;
        out[i].hinge = w.rot(out[i].parent).inverse() * (z - a).cross(away).normalize_or(Vec3::X);
        // Legs and the pelvis are inside the ring: below its top and closer to its middle than its hem.
        let wide = group.iter().map(|k| { let d = out[*k].rest[out[*k].rest.len() - 1] - mid; d.x.hypot(d.z) }).fold(0.0, f32::max);
        out[i].inside = b.parts.iter().enumerate().filter(|(_, p)| p.kind == Kind::Solid && { let x = w.at(p.bones[0]) - mid; x.x.hypot(x.z) < wide } && p.bones.iter().any(|b| w.at(*b).y < mid.y + r.height * 0.02)).fold(0, |s, (k, _)| s | bit(k));
        out[i].ring = true;
        out[i].next = next;
    }
    out
}

/// One step of the simulation: the body as it stands then.
struct Moment<'a> { placed: Placed<'a>, bars: Vec<Bar>, root: Vec<(Vec3, Quat)>, real: Vec<Quat>, others: Vec<Mat4> }

/// A point of real hair or cloth: the chain bones that carry it, seen from each, and the body bones that hold it back.
struct Skin { chain: Vec<(usize, usize, f32, Vec3)>, other: Vec<(usize, f32, Vec3)>, skip: u128, near: Vec<(usize, f32)> }

/// Points of the surface that chains can move, the chains they join together and the body bones they need.
fn samples(m: &Model, r: &Rig, b: &Body, fields: &Fields, ch: &[Chain], rest_w: &World) -> (Vec<Skin>, Vec<usize>) {
    let shape = b.shape(m, &m.rest());
    let placed = fields.place(rest_w);
    let own = fields.shells;
    let place: std::collections::HashMap<usize, (usize, usize)> = ch.iter().enumerate().flat_map(|(i, h)| h.bones.iter().enumerate().map(move |(k, b)| (*b, (i, k)))).collect();
    let cell = r.height * 0.0085;
    let mut out = Vec::new();
    let mut others: Vec<usize> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // A spot of the surface is a mix of the corners of its triangle, each with its own bones.
    let mut spot = |k: usize, corners: &[(usize, f32)]| {
        let mesh = &m.meshes[k];
        let mut mix: Vec<(usize, f32, Vec3)> = Vec::new();
        let x: Vec3 = corners.iter().map(|(i, b)| shape[k][*i] * *b).sum();
        for (i, b) in corners {
            let s = &mesh.skin[*i];
            let sum: f32 = s.iter().map(|x| x.1).sum::<f32>().max(1e-6);
            for (bone, w) in s.iter().filter(|x| x.1 > 0.0) {
                let (bone, w) = (*bone as usize, w / sum * b);
                match mix.iter_mut().find(|x| x.0 == bone) { Some(x) => { x.1 += w; x.2 += shape[k][*i] * w; } None => mix.push((bone, w, shape[k][*i] * w)) }
            }
        }
        if mix.iter().filter(|x| place.contains_key(&x.0)).map(|x| x.1).sum::<f32>() < 0.12 { return; }
        let main = mix.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0);
        let c = (x / cell).floor().as_ivec3();
        if !seen.insert((main, c.x, c.y, c.z)) { return; }
        let mut p = Skin { chain: Vec::new(), other: Vec::new(), skip: own, near: Vec::new() };
        // Roots sit inside the head for good. What only lies on the skin may lie as deep as at rest, but no deeper.
        while let Some(d) = placed.deep(x, p.skip) { p.skip |= bit(d.part); if d.depth < 0.008 * r.height / 1.65 { p.near.push((d.part, d.depth)); } }
        for (q, _) in &p.near { p.skip &= !bit(*q); }
        for (bone, w, sum) in mix {
            let at = sum / w;
            match place.get(&bone) {
                Some((c, k)) => p.chain.push((*c, *k, w, rest_w.rot(bone).inverse() * (at - rest_w.at(bone)))),
                None => { let o = others.iter().position(|y| *y == bone).unwrap_or_else(|| { others.push(bone); others.len() - 1 }); p.other.push((o, w, rest_w.m[bone].inverse().transform_point3(at))); }
            }
        }
        out.push(p);
    };
    for (k, mesh) in m.meshes.iter().enumerate() {
        if mesh.skin.is_empty() { continue; }
        for i in 0..mesh.skin.len() { spot(k, &[(i, 1.0)]); }
        // Large triangles are pierced in the middle, where no corner is.
        for t in &mesh.tris {
            let t = t.map(|i| i as usize);
            let long = [(0, 1), (1, 2), (2, 0)].iter().map(|(a, b)| shape[k][t[*a]].distance(shape[k][t[*b]])).fold(0.0, f32::max);
            let n = ((long / (cell * 1.4)).ceil() as usize).min(12);
            if n < 2 || !t.iter().any(|i| mesh.skin[*i].iter().any(|x| x.1 > 0.0 && place.contains_key(&(x.0 as usize)))) { continue; }
            for a in 0..=n { for b in 0..=n - a { let c = n - a - b; if a == n || b == n || c == n { continue; } spot(k, &[(t[0], a as f32 / n as f32), (t[1], b as f32 / n as f32), (t[2], c as f32 / n as f32)]); } }
        }
    }
    (out, others)
}

/// Takes every point of a group out of the body by turning the bones that carry it, the least that is enough.
#[allow(clippy::too_many_arguments)]
fn touch(g: &[usize], worn: &[&Skin], rounds: usize, mo: &Moment, ch: &[Chain], local: &[(Vec3, Quat)], tip: &dyn Fn(&Chain, usize) -> Vec3, gap: f32, soft: f32, now: &mut [Vec<Vec3>], old: &mut [Vec<Vec3>]) {
    let slot = |c: usize| g.iter().position(|x| *x == c);
    let mut look: Vec<usize> = (0..worn.len()).collect();
    let free = if ch[g[0]].ring { ch[g[0]].inside } else { 0 };
    for round in 0..rounds {
        // Where every bone of the group stands now.
        let bones: Vec<Vec<(Vec3, Quat)>> = g.iter().enumerate().map(|(n, i)| stand(&ch[*i], mo.root[*i], local, tip, &now[n])).collect();
        let mut wish: Vec<Vec<(Vec3, f32)>> = bones.iter().map(|b| vec![(Vec3::ZERO, 0.0); b.len()]).collect();
        let mut wet = Vec::new();
        for i in look {
            let s = worn[i];
            let mut x = Vec3::ZERO;
            for (c, k, w, at) in &s.chain { let Some(n) = slot(*c) else { continue }; let (p, q) = bones[n][*k]; x += (p + q * *at) * *w; }
            for (o, w, at) in &s.other { x += mo.others[*o].transform_point3(*at) * *w; }
            let Some((deep, out)) = s.deep(&mo.placed, x, free) else { continue };
            wet.push(i);
            let go = if ch[g[0]].ring {
                // A hand or an arm lies outside of a skirt: the cloth gives way towards the body, never around the arm.
                let mut way = mo.root[g[0]].0 - x;
                way.y = 0.0;
                let way = way.normalize_or(-out);
                let step = gap * 2.0;
                let far = (1..40).map(|k| k as f32 * step).find(|f| s.deep(&mo.placed, x + way * *f, free).is_none());
                match far { Some(f) => way * (f + gap), None => continue }
            } else { out * (deep + gap) };
            // A bone also moves what its children carry.
            let mut part: Vec<(usize, usize, f32)> = Vec::new();
            for (c, k, w, _) in &s.chain { let Some(n) = slot(*c) else { continue }; for up in 0..=*k {
                let w = w * if up == *k { 1.0 } else { 0.6 };
                match part.iter_mut().find(|x| (x.0, x.1) == (n, up)) { Some(x) => x.2 += w, None => part.push((n, up, w)) }
            } }
            let sum: f32 = part.iter().map(|(n, k, w)| w * w * (x - bones[*n][*k].0).length_squared()).sum();
            // Damped, so that a point right at a joint does not ask for a wild turn.
            let sum = sum + soft * soft;
            for (n, k, w) in part {
                let turn = (x - bones[n][k].0).cross(go) * (w / sum);
                let size = turn.length();
                let e = &mut wish[n][k];
                e.0 += turn * size;
                e.1 += size;
            }
        }
        if wet.is_empty() { break; }
        for (n, w) in wish.iter().enumerate() { for (k, (v, s)) in w.iter().enumerate() {
            if *s < 1e-6 { continue; }
            let turn = (*v / *s).clamp_length_max(0.35);
            let q = Quat::from_scaled_axis(turn);
            let p = bones[n][k].0;
            for j in k..now[n].len() { let to = p + q * (now[n][j] - p); let by = to - now[n][j]; now[n][j] = to; old[n][j] += by * 0.9; }
        } }
        look = if round == 0 { (0..worn.len()).collect() } else { wet };
    }
}

/// Cloth that hangs around the body only ever opens, like an umbrella, so its strips never pull against each other.
fn open(g: &[usize], worn: &[&Skin], mo: &Moment, ch: &[Chain], local: &[(Vec3, Quat)], tip: &dyn Fn(&Chain, usize) -> Vec3, now: &mut [Vec<Vec3>], old: &mut [Vec<Vec3>]) {
    let slot: Vec<Option<usize>> = (0..ch.len()).map(|c| g.iter().position(|x| *x == c)).collect();
    let hinge: Vec<(Vec3, Vec3)> = g.iter().map(|i| { let (p, q) = mo.root[*i]; (p + q * local[ch[*i].bones[0]].0, q * ch[*i].hinge) }).collect();
    let reach = ch[g[0]].rest[0].distance(ch[g[0]].rest[ch[g[0]].rest.len() - 1]);
    let mut look: Vec<usize> = (0..worn.len()).collect();
    for round in 0..5 {
        let bones: Vec<Vec<(Vec3, Quat)>> = g.iter().enumerate().map(|(n, i)| stand(&ch[*i], mo.root[*i], local, tip, &now[n])).collect();
        let mut wish = vec![0.0f32; g.len()];
        let mut wet = Vec::new();
        for i in look {
            let s = worn[i];
            let still: Vec3 = s.other.iter().map(|(o, w, at)| mo.others[*o].transform_point3(*at) * *w).sum();
            // The same point after its strips have opened by some angle.
            let at = |by: f32| s.chain.iter().filter_map(|(c, k, w, at)| { let n = slot[*c]?; let (p, q) = bones[n][*k]; let x = p + q * *at; let (o, a) = hinge[n]; Some((o + Quat::from_axis_angle(a, by) * (x - o)) * *w) }).sum::<Vec3>() + still;
            // A point next to the hinge cannot be freed by opening, only a point with a lever counts. A knee at the chest takes the cloth up with it.
            let x = at(0.0);
            let lever: f32 = s.chain.iter().filter_map(|(c, _, w, _)| slot[*c].map(|n| { let (o, a) = hinge[n]; let v = x - o; (v - a * v.dot(a)).length() * w })).sum();
            if lever < reach * 0.3 { continue; }
            // Only what is inside the ring, as legs are, opens it; an arm from outside presses it in.
            let within = !ch[g[0]].inside | s.skip;
            let Some(d0) = mo.placed.deep(x, within).map(|d| d.depth) else { continue };
            wet.push(i);
            let (mut by, mut best) = (0.0, (d0, 0.0));
            while by < 2.5 {
                by += 0.05;
                match mo.placed.deep(at(by), within) { None => { best = (0.0, by); break; } Some(d) => if d.depth < best.0 - 0.001 { best = (d.depth, by); } }
            }
            for (c, _, w, _) in &s.chain { if let Some(n) = slot[*c] { if *w > 0.08 { wish[n] = wish[n].max(best.1); } } }
        }
        if wet.is_empty() { break; }
        for (n, by) in wish.iter().enumerate() {
            if *by < 1e-3 { continue; }
            let (o, a) = hinge[n];
            let q = Quat::from_axis_angle(a, *by);
            for j in 0..now[n].len() { let to = o + q * (now[n][j] - o); old[n][j] += (to - now[n][j]) * 0.95; now[n][j] = to; }
        }
        look = if round % 2 == 0 { (0..worn.len()).collect() } else { wet };
    }
}

/// Joints and turns of one chain for given ends of its bones.
fn stand(h: &Chain, (mut p, mut q): (Vec3, Quat), local: &[(Vec3, Quat)], tip: &dyn Fn(&Chain, usize) -> Vec3, now: &[Vec3]) -> Vec<(Vec3, Quat)> {
    (0..h.bones.len()).map(|k| {
        p += q * local[h.bones[k]].0;
        q *= local[h.bones[k]].1;
        let aim = q * tip(h, k);
        q = Quat::from_rotation_arc(aim.normalize_or(Vec3::Y), (now[k] - p).normalize_or(Vec3::Y)) * q;
        (p, q)
    }).collect()
}

impl Skin {
    /// How far this point has to move and which way, if the body holds it deeper than it may.
    fn deep(&self, placed: &Placed, x: Vec3, but: u128) -> Option<(f32, Vec3)> {
        let d = placed.worst(x, self.skip | but, |part| self.near.iter().find(|n| n.0 == part).map_or(0.0, |n| n.1))?;
        Some((d.depth, d.out))
    }
}

/// A spot of real hair that a bone of a strand carries, in the space of the bone, and how deep in which part it is drawn.
struct Probe { at: Vec3, rest: Vec<(usize, f32)> }

/// A strand is a sheet, not a line: its edges have to stay out of the body too. A few spots far from each other tell enough.
fn probes(ch: &[Chain], skin: &[Skin], fields: &Fields, rest_w: &World, unit: f32) -> Vec<Vec<Vec<Probe>>> {
    let placed = fields.place(rest_w);
    ch.par_iter().enumerate().map(|(i, h)| if h.ring { Vec::new() } else { (0..h.bones.len()).map(|k| {
        let turn = rest_w.rot(h.bones[k]);
        let tip = turn.inverse() * (h.rest[k + 1] - h.rest[k]);
        let spots: Vec<Vec3> = skin.iter().flat_map(|s| s.chain.iter().filter(|x| x.0 == i && x.1 == k && x.2 > 0.35).map(|x| x.3)).collect();
        let mut keep = vec![tip, tip * 0.5];
        while keep.len() < 12 {
            let far = |x: &Vec3| keep.iter().map(|y| y.distance(*x)).fold(f32::MAX, f32::min);
            match spots.iter().max_by(|a, b| far(a).total_cmp(&far(b))) { Some(x) if far(x) > 0.012 * unit => keep.push(*x), _ => break }
        }
        keep.into_iter().map(|at| {
            let x = h.rest[k] + turn * at;
            let (mut rest, mut skip) = (Vec::new(), fields.shells);
            while let Some(d) = placed.deep(x, skip) { skip |= bit(d.part); rest.push((d.part, d.depth + 0.001 * unit)); }
            Probe { at, rest }
        }).collect()
    }).collect() }).collect()
}

struct Bar { p: Vec3, q: Vec3, ra: f32, rb: f32, turn: Quat, arm: bool }

/// With `looped` the cloth first plays the whole clip once, so its end flows into its start.
pub fn follow(m: &Model, r: &Rig, c: &mut Clip, looped: bool, b: &Body, fields: &Fields) -> usize {
    let ch = chains(m, r, b);
    if ch.is_empty() { return 0; }
    let caps = body(m, r);
    let arms: Vec<usize> = ["arm.l", "arm.r", "forearm.l", "forearm.r"].iter().filter_map(|x| r.get(x)).collect();
    let rest_w = World::of(m, &m.rest());
    let worlds: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    // The side of a limb a point hangs on at rest is the side it must be pushed to.
    let side = |x: Vec3, k: &Capsule| {
        let (a, b) = (rest_w.at(k.a), rest_w.at(k.b));
        let ax = (b - a).normalize_or_zero();
        let d = x - a;
        let d = d - ax * d.dot(ax);
        (rest_w.rot(k.a).inverse() * d.normalize_or_zero(), d.length())
    };
    let own: Vec<Vec<Vec<(Vec3, f32)>>> = ch.iter().map(|h| h.rest[1..].iter().map(|x| caps.iter().map(|k| side(*x, k)).collect()).collect()).collect();
    let mid: Vec<Vec<Vec<(Vec3, f32)>>> = ch.iter().map(|h| h.next.map_or(Vec::new(), |o| h.rest[1..].iter().zip(&ch[o].rest[1..]).map(|(x, y)| caps.iter().map(|k| side((*x + *y) * 0.5, k)).collect()).collect())).collect();
    // Offsets in world size, whatever the scale of the root is.
    let local: Vec<(Vec3, Quat)> = (0..m.nodes.len()).map(|i| { let t = m.nodes[i].rest; let s = m.nodes[i].parent.map_or(Vec3::ONE, |p| rest_w.m[p].to_scale_rotation_translation().0); (t.t * s, t.r) }).collect();
    let tip = |h: &Chain, k: usize| -> Vec3 { if k + 1 < h.bones.len() { local[h.bones[k + 1]].0 } else { rest_w.rot(h.bones[k]).inverse() * (h.rest[k + 1] - h.rest[k]) } };
    let unit = r.height / 1.65;
    let push = |x: Vec3, bars: &[Bar], sides: &[(Vec3, f32)], ring: bool, first: bool| {
        let mut x = x;
        for (b, (s, far)) in bars.iter().zip(sides) {
            // Legs open a skirt from inside. An arm is outside: it presses the cloth in, see `touch`.
            if ring && b.arm { continue; }
            let ab = b.q - b.p;
            let u = ((x - b.p).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let mut need = b.ra + (b.rb - b.ra) * u + if ring { 0.03 } else { 0.012 } * unit;
            if first { need = need.min(far + 0.004 * unit); }
            let on = b.p + ab * u;
            let d = x - on;
            let n = d.length().max(1e-6);
            let want = b.turn * *s;
            let facing = d.dot(want) / n;
            if ring && *far < need * 2.2 && facing < 0.3 && n < need + 0.02 * unit {
                let w = (d / n + want * (1.3 - facing)).normalize_or(want);
                x = x.lerp(on + w * need, 0.5);
            } else if n < need { x = on + d / n * need; }
        }
        x
    };
    const SUB: usize = 8;
    let dt = 1.0 / (c.fps * SUB as f32);
    let steady = (240.0 / (c.fps * SUB as f32)).max(0.1);
    let weight = 9.8 * r.metre * dt * dt;
    // A fringe keeps the shape it was drawn with, hair down to the waist only hangs.
    let hold: Vec<f32> = ch.iter().map(|h| { let l: f32 = h.rest.windows(2).map(|x| x[0].distance(x[1])).sum(); if h.ring { 1.0 } else { (0.17 * unit / l.max(1e-4)).powi(2).clamp(0.05, 1.0) } }).collect();
    let gap: Vec<Vec<f32>> = ch.iter().map(|h| h.next.map_or(Vec::new(), |o| h.rest[1..].iter().zip(&ch[o].rest[1..]).map(|(a, b)| a.distance(*b)).collect())).collect();
    let (skin, others) = samples(m, r, b, fields, &ch, &rest_w);
    let probes = probes(&ch, &skin, fields, &rest_w, unit);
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
        Moment { placed: fields.place_by(&mat), bars: caps.iter().map(|k| { let (p, turn) = of(k.a); Bar { p, q: of(k.b).0, ra: k.ra, rb: k.rb, turn, arm: arms.contains(&k.a) } }).collect(), real: ch.iter().map(|h| of(h.parent).1).collect(), root: ch.iter().map(|h| {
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
    for p in &skin { for x in &p.chain { if x.2 > 0.05 && p.chain[0].2 > 0.05 { tie(p.chain[0].0, x.0); } } }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..ch.len() { if of[i] == i { groups.push((0..ch.len()).filter(|k| of[*k] == i).collect()); } }
    let worn: Vec<Vec<&Skin>> = groups.iter().map(|g| skin.iter().filter(|p| p.chain.iter().any(|x| g.contains(&x.0) && x.2 > 0.05)).collect()).collect();
    let done: Vec<Vec<Vec<(usize, Quat)>>> = groups.par_iter().zip(&worn).map(|(g, worn)| {
        let mut now: Vec<Vec<Vec3>> = g.iter().map(|i| {
            let h = &ch[*i];
            let (mut p, mut q) = moments[0].root[*i];
            h.bones.iter().enumerate().map(|(k, b)| { p += q * local[*b].0; q *= local[*b].1; p + q * tip(h, k) }).collect()
        }).collect();
        let mut old = now.clone();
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
                        let l = aim.length().max(1e-5);
                        let x = now[g][k];
                        let keep = if hair { 0.95f32 } else { 0.91 }.powf(steady);
                        // The drawn shape already hangs under its weight; only what has turned since then pulls it down.
                        let drop = (Vec3::NEG_Y - q * rest_w.rot(b).inverse() * Vec3::NEG_Y) * weight;
                        let mut y = x + (x - old[g][k]) * keep + drop;
                        let pull = if hair { 0.14 - 0.05 * k.min(1) as f32 } else { 0.17 - 0.07 * k.min(1) as f32 };
                        y = y.lerp(p + aim, 1.0 - (1.0 - pull * hold[*i]).powf(steady));
                        if h.ring { for _ in 0..4 {
                            y = push(y, &mo.bars, &own[*i][k], true, k == 0);
                            y = p + (y - p).normalize_or(aim / l) * l;
                        } }
                        let mut before = x;
                        if hair {
                            y = p + (y - p).normalize_or(aim / l) * l;
                            // From the root to the tip: every bone turns out of the body around its own beginning, and the next one
                            // starts from where it came to lie. So a strand drapes over a shoulder instead of standing off it.
                            let free = y;
                            let gap = -0.002 * unit;
                            let mut best = (f32::MAX, y);
                            for _ in 0..8 {
                                let turn = Quat::from_rotation_arc(aim / l, (y - p) / l) * q;
                                let deepest = probes[*i][k].iter().filter_map(|probe| {
                                    let at = p + turn * probe.at;
                                    let d = mo.placed.worst(at, fields.shells, |part| probe.rest.iter().find(|x| x.0 == part).map_or(gap, |x| x.1))?;
                                    Some((d.depth, at, d.out))
                                }).max_by(|a, b| a.0.total_cmp(&b.0));
                                let Some((depth, at, out)) = deepest else { best = (0.0, y); break };
                                if depth < best.0 { best = (depth, y); }
                                let arm = at - p;
                                // Right at the root there is no lever: such a spot cannot be freed by turning.
                                let by = arm.cross(out * (depth - gap * 0.5)) / (arm.length_squared() + (0.02 * unit).powi(2));
                                y = p + Quat::from_scaled_axis(by.clamp_length_max(0.4)) * (y - p);
                            }
                            y = p + (best.1 - p).normalize_or(aim / l) * l;
                            before += (y - free) * 0.95;
                        }
                        old[g][k] = before;
                        now[g][k] = y;
                        q = Quat::from_rotation_arc(aim / l, (y - p) / l) * q;
                    }
                }
                if ch[g[0]].ring { for _ in 0..3 { for (a_i, i) in g.iter().enumerate() {
                    let Some(o) = ch[*i].next else { continue };
                    let Some(b_i) = g.iter().position(|x| *x == o) else { continue };
                    for k in 0..now[a_i].len() {
                        let (a, b) = (now[a_i][k], now[b_i][k]);
                        let d = b - a;
                        let n = d.length().max(1e-6);
                        let e = d / n * (n - n.clamp(gap[*i][k] * 0.7, gap[*i][k] * 1.35)) * 0.25;
                        let c0 = (a + b) * 0.5;
                        let out = (push(c0, &mo.bars, &mid[*i][k], true, false) - c0) * 0.6;
                        now[a_i][k] = a + e + out;
                        now[b_i][k] = b - e + out;
                    }
                } } }
                // The leg under a skirt has the last word over the hand on it.
                if ch[g[0]].ring {
                    touch(g, worn, 3, mo, &ch, &local, &tip, 0.0015 * unit, 0.03 * unit, &mut now, &mut old);
                    open(g, worn, mo, &ch, &local, &tip, &mut now, &mut old);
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
                    let turned = Quat::from_rotation_arc(aim.normalize_or(Vec3::Y), (now[g][k] - p).normalize_or(Vec3::Y)) * base;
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

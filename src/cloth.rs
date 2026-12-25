//! Hair, skirts, tails and straps: every chain of bones nobody animates follows the body and stays out of it.
use crate::{limb::World, model::{Clip, Model}, rig::Rig};
use glam::{Quat, Vec3};

pub struct Capsule { pub a: usize, pub b: usize, pub ra: f32, pub rb: f32 }

struct Chain { bones: Vec<usize>, parent: usize, ring: bool, next: Option<usize>, rest: Vec<Vec3> }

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

fn chains(m: &Model, r: &Rig) -> Vec<Chain> {
    let w = World::of(m, &m.rest());
    let loose = |i: usize| r.loose.contains(&i);
    let used: Vec<bool> = { // Only bones that move some skin are worth the time.
        let mut u = vec![false; m.nodes.len()];
        for mesh in &m.meshes { for s in &mesh.skin { for x in s { if x.1 > 0.02 { u[x.0 as usize] = true; } } } }
        u
    };
    let mut out: Vec<Chain> = Vec::new();
    for &i in &m.order {
        let Some(p) = m.nodes[i].parent else { continue };
        if !loose(i) || loose(p) || m.nodes[i].name.to_lowercase().contains("twist") || m.nodes[i].name.to_lowercase().contains("bust") { continue; }
        let mut bones = vec![i];
        while let Some(&k) = m.order.iter().find(|k| m.nodes[**k].parent == Some(bones[bones.len() - 1]) && loose(**k)) { bones.push(k); }
        if !bones.iter().any(|b| used[*b]) || bones.len() < 2 { continue; }
        let mut rest: Vec<Vec3> = bones.iter().map(|b| w.at(*b)).collect();
        let n = rest.len();
        rest.push(rest[n - 1] + (rest[n - 1] - rest[n - 2]) * 1.2);
        out.push(Chain { bones, parent: p, ring: false, next: None, rest });
    }
    // Chains that hang around one bone at the same height form a skirt.
    for i in 0..out.len() {
        let group: Vec<usize> = (0..out.len()).filter(|k| out[*k].parent == out[i].parent && out[*k].bones.len() == out[i].bones.len() && (out[*k].rest[0].y - out[i].rest[0].y).abs() < r.height * 0.03 && Some(out[i].parent) != r.get("head")).collect();
        if group.len() < 5 { continue; }
        let mid = group.iter().map(|k| out[*k].rest[0]).sum::<Vec3>() / group.len() as f32;
        let ang = |k: usize| { let d = out[k].rest[0] - mid; d.x.atan2(d.z) };
        let me = ang(i);
        let next = group.iter().filter(|k| **k != i).min_by(|x, y| (ang(**x) - me).rem_euclid(std::f32::consts::TAU).total_cmp(&(ang(**y) - me).rem_euclid(std::f32::consts::TAU))).copied();
        out[i].ring = true;
        out[i].next = next;
    }
    out
}

struct Bar { p: Vec3, q: Vec3, ra: f32, rb: f32, turn: Quat }

/// With `looped` the cloth first plays the whole clip once, so its end flows into its start.
pub fn follow(m: &Model, r: &Rig, c: &mut Clip, looped: bool) -> usize {
    let ch = chains(m, r);
    if ch.is_empty() { return 0; }
    let caps = body(m, r);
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
    let drop = Vec3::NEG_Y * 9.8 * dt * dt;
    let mut now: Vec<Vec<Vec3>> = Vec::new();
    for h in &ch {
        let (mut p, mut q) = (worlds[0].at(h.parent), worlds[0].rot(h.parent));
        let mut v = Vec::new();
        for (k, b) in h.bones.iter().enumerate() { p += q * local[*b].0; q *= local[*b].1; v.push(p + q * tip(h, k)); }
        now.push(v);
    }
    let mut old = now.clone();
    let gap: Vec<Vec<f32>> = ch.iter().map(|h| h.next.map_or(Vec::new(), |o| h.rest[1..].iter().zip(&ch[o].rest[1..]).map(|(a, b)| a.distance(*b)).collect())).collect();
    let still = (c.fps * 0.5) as usize;
    let seq: Vec<usize> = std::iter::repeat_n(0, still).chain(0..if looped { c.frames.len() } else { 0 }).chain(0..c.frames.len()).collect();
    let warm = seq.len() - c.frames.len();
    for (n, &f) in seq.iter().enumerate() {
        let f0 = if n == 0 { 0 } else { seq[n - 1] };
        for s in 1..=SUB {
            let t = s as f32 / SUB as f32;
            let at = |i: usize| worlds[f0].at(i).lerp(worlds[f].at(i), t);
            let rot = |i: usize| worlds[f0].rot(i).slerp(worlds[f].rot(i), t);
            let bars: Vec<Bar> = caps.iter().map(|k| Bar { p: at(k.a), q: at(k.b), ra: k.ra, rb: k.rb, turn: rot(k.a) }).collect();
            for (i, h) in ch.iter().enumerate() {
                let hair = !h.ring;
                let (mut p, mut q) = (at(h.parent), rot(h.parent));
                for k in 0..h.bones.len() {
                    let b = h.bones[k];
                    p += q * local[b].0;
                    q *= local[b].1;
                    let aim = q * tip(h, k);
                    let l = aim.length().max(1e-5);
                    let x = now[i][k];
                    let keep = if hair { 0.95f32 } else { 0.91 }.powf(steady);
                    let mut y = x + (x - old[i][k]) * keep + drop;
                    let pull = if hair { 0.14 - 0.05 * k.min(1) as f32 } else { 0.17 - 0.07 * k.min(1) as f32 };
                    y = y.lerp(p + aim, 1.0 - (1.0 - pull).powf(steady));
                    for _ in 0..4 {
                        y = push(y, &bars, &own[i][k], h.ring, k == 0);
                        y = p + (y - p).normalize_or(aim / l) * l;
                    }
                    old[i][k] = x;
                    now[i][k] = y;
                    q = Quat::from_rotation_arc(aim / l, (y - p) / l) * q;
                }
            }
            for _ in 0..3 {
                for i in 0..ch.len() {
                    let Some(o) = ch[i].next else { continue };
                    for k in 0..now[i].len() {
                        let (a, b) = (now[i][k], now[o][k]);
                        let d = b - a;
                        let n = d.length().max(1e-6);
                        let e = d / n * (n - n.clamp(gap[i][k] * 0.7, gap[i][k] * 1.35)) * 0.25;
                        let c0 = (a + b) * 0.5;
                        let out = (push(c0, &bars, &mid[i][k], true, false) - c0) * 0.6;
                        now[i][k] = a + e + out;
                        now[o][k] = b - e + out;
                    }
                }
            }
        }
        if n < warm { continue; }
        for (i, h) in ch.iter().enumerate() {
            let (mut p, mut q) = (worlds[f].at(h.parent), worlds[f].rot(h.parent));
            for k in 0..h.bones.len() {
                let b = h.bones[k];
                p += q * local[b].0;
                let base = q * local[b].1;
                let aim = base * tip(h, k);
                let turned = Quat::from_rotation_arc(aim.normalize_or(Vec3::Y), (now[i][k] - p).normalize_or(Vec3::Y)) * base;
                c.frames[f].local[b].r = (q.inverse() * turned).normalize();
                q = turned;
            }
        }
    }
    ch.len()
}

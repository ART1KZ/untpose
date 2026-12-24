//! Finds what the eye misses on a sheet of frames: sliding feet, sudden jumps, body and cloth going through each other.
use crate::{cloth, feet, limb::World, model::{Clip, Model}, rig::Rig};
use glam::Vec3;
use rayon::prelude::*;

#[derive(serde::Serialize)]
pub struct Problem { pub what: &'static str, pub part: String, pub frame: usize, pub amount: f32, pub unit: &'static str, pub hint: &'static str }

pub fn run(m: &Model, r: &Rig, c: &Clip) -> Vec<Problem> {
    let w: Vec<World> = c.frames.par_iter().map(|p| World::of(m, p)).collect();
    let n = w.len();
    let mut out = Vec::new();
    let mut add = |what, part: String, frame, amount, unit, hint| out.push(Problem { what, part, frame, amount, unit, hint });

    for (s, side) in feet::soles(m, r).iter().zip(["left foot", "right foot"]) {
        let runs = feet::standing(m, r, c, s, None, None);
        let mut slide = (0.0f32, 0);
        for (a, b) in runs {
            let from = s.ball_at(&w[a]);
            for (f, x) in w.iter().enumerate().take(b + 1).skip(a) { let d = s.ball_at(x) - from; let d = Vec3::new(d.x, 0.0, d.z).length(); if d > slide.0 { slide = (d, f); } }
        }
        if slide.0 > r.height * 0.02 { add("slides", side.into(), slide.1, slide.0 * 100.0, "cm", "run fix, or add a key where the foot lands"); }
        let (f, low) = (0..n).map(|f| (f, s.lowest(&w[f]))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
        if low < -r.height * 0.008 { add("under the ground", side.into(), f, -low * 100.0, "cm", "run fix, or raise the foot"); }
    }

    // A jump is a turn far larger than what the bone does right before and after it.
    let fast = 30.0 / c.fps;
    for (role, &b) in &r.roles {
        if role.contains(|c: char| c.is_ascii_digit()) || role.starts_with("eye") { continue; }
        let turn: Vec<f32> = w.windows(2).map(|x| x[0].rot(b).angle_between(x[1].rot(b)).to_degrees()).collect();
        for f in 0..turn.len() {
            let near = turn[f.saturating_sub(1)].min(*turn.get(f + 1).unwrap_or(&0.0));
            if turn[f] > 55.0 * fast && turn[f] > near * 2.5 + 10.0 { add("jumps", role.clone(), f + 1, turn[f], "deg in a frame", "the joint flips: give the elbow or knee a place in the keys around it"); break; }
        }
    }

    let caps = cloth::body(m, r);
    let pairs: Vec<(usize, usize)> = {
        let arm = |k: &cloth::Capsule| ["forearm.l", "forearm.r"].iter().any(|x| r.get(x) == Some(k.a));
        let trunk = |k: &cloth::Capsule| ["hips", "spine", "chest", "thigh.l", "thigh.r"].iter().any(|x| r.get(x) == Some(k.a));
        (0..caps.len()).flat_map(|i| (0..caps.len()).map(move |j| (i, j))).filter(|(i, j)| arm(&caps[*i]) && trunk(&caps[*j])).collect()
    };
    for (i, j) in pairs {
        let deep = |f: usize| { let (a, b) = (&caps[i], &caps[j]); a.ra.min(a.rb) + b.ra.min(b.rb) - between(w[f].at(a.a).lerp(w[f].at(a.b), 0.3), w[f].at(a.b), w[f].at(b.a), w[f].at(b.b)) };
        let (f, d) = (0..n).map(|f| (f, deep(f))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
        if d > r.height * 0.018 { add("goes through the body", format!("{} in {}", m.nodes[caps[i].a].name, m.nodes[caps[j].a].name), f, d * 100.0, "cm", "move the hand or the elbow outwards in the nearest key"); }
    }

    for (f, depth, bone) in cloth_depth(m, r, c, &w, &caps) { add("shows through the cloth", bone, f, depth * 100.0, "cm", "run fix; a larger miss means the cloth bones are too short for this pose"); }
    out.sort_by(|a, b| b.amount.total_cmp(&a.amount));
    out
}

fn between(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> f32 {
    let mut best = f32::MAX;
    for i in 0..=12 {
        let p = a.lerp(b, i as f32 / 12.0);
        let u = ((p - c).dot(d - c) / (d - c).length_squared().max(1e-9)).clamp(0.0, 1.0);
        best = best.min(p.distance(c.lerp(d, u)));
    }
    best
}

/// Deepest cloth vertex inside each thigh over the clip, against the true skin radius.
fn cloth_depth(m: &Model, r: &Rig, c: &Clip, w: &[World], caps: &[cloth::Capsule]) -> Vec<(usize, f32, String)> {
    let loose = |i: u32| r.loose.contains(&(i as usize));
    let picks: Vec<(usize, Vec<usize>)> = m.meshes.iter().enumerate().filter_map(|(k, mesh)| {
        let v: Vec<usize> = mesh.skin.iter().enumerate().filter(|(_, s)| s.iter().filter(|x| loose(x.0)).map(|x| x.1).sum::<f32>() > 0.6).map(|x| x.0).collect();
        (!v.is_empty()).then_some((k, v))
    }).collect();
    if picks.is_empty() { return Vec::new(); }
    let legs: Vec<&cloth::Capsule> = caps.iter().filter(|k| ["thigh.l", "thigh.r"].iter().any(|x| r.get(x) == Some(k.a))).collect();
    let worst: Vec<Vec<f32>> = c.frames.par_iter().zip(w).map(|(p, w)| {
        let mut deep = vec![0.0f32; legs.len()];
        for (k, list) in &picks {
            let v = m.deform(&m.meshes[*k], *k, p, &w.m);
            for i in list {
                for (l, cap) in legs.iter().enumerate() {
                    let (a, b) = (w.at(cap.a), w.at(cap.b));
                    let u = (v[*i] - a).dot(b - a) / (b - a).length_squared();
                    if (0.15..=1.0).contains(&u) { deep[l] = deep[l].max(cap.ra + (cap.rb - cap.ra) * u - v[*i].distance(a.lerp(b, u))); }
                }
            }
        }
        deep
    }).collect();
    legs.iter().enumerate().filter_map(|(l, cap)| {
        let (f, d) = worst.iter().enumerate().map(|(f, x)| (f, x[l])).max_by(|a, b| a.1.total_cmp(&b.1))?;
        (d > r.height * 0.008).then(|| (f, d, m.nodes[cap.a].name.clone()))
    }).collect()
}

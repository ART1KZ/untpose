//! Key poses to a full motion: asks the motion brain, then makes the result pass exactly through the keys.
use crate::{motion::Motion, solve::{self, Key, Solved}};
use glam::{Quat, Vec3};
use serde_json::{Value, json};
use std::{io::{Read, Write}, net::TcpStream, time::Duration};

pub const FPS: f32 = 30.0;

pub struct Options { pub seed: u64, pub steps: u32, pub follow: f32, pub brain: Option<String> }

/// Feet that were not mentioned stand under the body, unless the body is in the air.
pub fn ground(k: &mut Key) {
    let h = k.hips.unwrap_or([0.0, 1.0, 0.0]);
    if h[1] > 1.05 || (k.foot_l.is_some() && k.foot_r.is_some()) { return; }
    let yaw = k.hips_yaw.unwrap_or(0.0);
    let q = Quat::from_rotation_y(yaw.to_radians());
    let wide = 0.1 + (1.0 - h[1]).max(0.0) * 0.18;
    for (s, f) in [(1.0, &mut k.foot_l), (-1.0, &mut k.foot_r)] {
        if f.is_none() {
            let p = Vec3::new(h[0], 0.0, h[2]) + q * Vec3::new(wide * s, 0.0, 0.02);
            *f = Some(solve::Foot { at: [p.x, p.z], yaw: yaw + 12.0 * s, heel: if h[1] < 0.5 { 35.0 } else { 0.0 }, up: 0.0 });
        }
    }
}

pub fn solve_keys(keys: &[Key]) -> Vec<Solved> {
    keys.iter().map(|k| { let mut k = k.clone(); ground(&mut k); solve::solve(&k, None) }).collect()
}

pub fn fill(keys: &[Key], poses: &[Solved], o: &Options) -> Result<(Motion, String), Box<dyn std::error::Error>> {
    if keys.len() < 2 { return Err("a motion needs at least two keys".into()); }
    if keys.windows(2).any(|w| w[1].t <= w[0].t) { return Err("key times must grow".into()); }
    if keys.iter().any(|k| !k.t.is_finite()) { return Err("a key time is not a number".into()); }
    crate::memory::frames(keys[keys.len() - 1].t - keys[0].t, FPS, 200)?;
    let at: Vec<usize> = keys.iter().map(|k| ((k.t - keys[0].t) * FPS).round() as usize).collect();
    let n = at[at.len() - 1] + 1;
    if at.windows(2).any(|w| w[1] == w[0]) { return Err("two keys fall on one frame, move them at least 0.034 s apart".into()); }
    let mut note = "in-between by splines only (no motion brain)".to_owned();
    let mut mo = Motion { fps: FPS, roles: solve::roles(), rest: solve::rest(), hip_height: 1.0, root: Vec::new(), rotations: Vec::new(), contacts: Vec::new() };
    if let Some(addr) = &o.brain {
        if n > 300 { return Err(format!("{:.1} s is too long for the motion brain: at most 10 s at a time", n as f32 / FPS).into()); }
        let job = json!({"frames": n, "roles": mo.roles, "seed": o.seed, "steps": o.steps, "follow": o.follow, "keys":
            poses.iter().zip(&at).map(|(p, f)| json!({"frame": f, "root": p.root.to_array(), "rotations": p.world.iter().map(|q| q.to_array()).collect::<Vec<_>>(),
                "free": mo.roles.iter().zip(p.free).filter(|x| x.1).map(|x| x.0).collect::<Vec<_>>()})).collect::<Vec<_>>()});
        let a = post(addr, &job)?;
        mo.root = serde_json::from_value(a["root"].clone())?;
        mo.rotations = serde_json::from_value(a["rotations"].clone())?;
        mo.contacts = serde_json::from_value(a["contacts"].clone())?;
        note = format!("motion brain took {} s", a["seconds"]);
    } else {
        for f in 0..n {
            let i = at.partition_point(|x| *x <= f).clamp(1, at.len() - 1) - 1;
            let u = (f - at[i]) as f32 / (at[i + 1] - at[i]) as f32;
            let s = u * u * (3.0 - 2.0 * u);
            mo.root.push(poses[i].root.lerp(poses[i + 1].root, s).to_array());
            mo.rotations.push(poses[i].world.iter().zip(&poses[i + 1].world).map(|(a, b)| a.slerp(*b, s).to_array()).collect());
        }
    }
    warp(&mut mo, poses, &at);
    hold(&mut mo, poses, &at);
    Ok((mo, note))
}

/// Adds the leftover error of every key to the frames around it, so the detail in between survives.
fn warp(mo: &mut Motion, poses: &[Solved], at: &[usize]) {
    let q = |a: &[f32; 4]| Quat::from_array(*a).normalize();
    let joints = mo.roles.len();
    let parent = solve::parents();
    let local = |w: &dyn Fn(usize) -> Quat, j: usize| if j == 0 { w(0) } else { w(parent[j]).inverse() * w(j) };
    let mut turn = vec![vec![Vec3::ZERO; at.len()]; joints];
    let mut shift = vec![Vec3::ZERO; at.len()];
    for (k, (p, &f)) in poses.iter().zip(at).enumerate() {
        shift[k] = p.root - Vec3::from(mo.root[f]);
        for j in 0..joints {
            let have = local(&|i| q(&mo.rotations[f][i]), j);
            let want = local(&|i| p.world[i], j);
            let d = (have.inverse() * want).normalize();
            let mut v = if p.free[j] { Vec3::ZERO } else { if d.w < 0.0 { -d } else { d }.to_scaled_axis() };
            // Of the two ways round take the one closer to the key before.
            if k > 0 && v.length() > 1.6 {
                let other = v - v.normalize() * std::f32::consts::TAU;
                if other.distance(turn[j][k - 1]) < v.distance(turn[j][k - 1]) { v = other; }
            }
            turn[j][k] = v;
        }
    }
    let frames = mo.root.len();
    for f in 0..frames {
        let old: Vec<Quat> = mo.rotations[f].iter().map(q).collect();
        let mut new = old.clone();
        for j in 0..joints {
            let l = (local(&|i| old[i], j) * Quat::from_scaled_axis(smooth(&turn[j], at, f))).normalize();
            new[j] = if j == 0 { l } else { (new[parent[j]] * l).normalize() };
        }
        mo.rotations[f] = new.iter().map(|q| q.to_array()).collect();
        mo.root[f] = (Vec3::from(mo.root[f]) + smooth(&shift, at, f)).to_array();
    }
}

/// A short stretch between two similar keys is a hold: big swings there would undo the pose.
fn hold(mo: &mut Motion, poses: &[Solved], at: &[usize]) {
    for i in 0..at.len() - 1 {
        let (a, b) = (at[i], at[i + 1]);
        let time = (b - a) as f32 / mo.fps;
        let far = poses[i].world.iter().zip(&poses[i + 1].world).map(|(x, y)| x.angle_between(*y)).fold(0.0f32, f32::max).to_degrees() + poses[i].root.distance(poses[i + 1].root) * 100.0;
        let calm = (1.0 - time / 0.6).clamp(0.0, 1.0) * (1.0 - far / 45.0).clamp(0.0, 1.0);
        let calm = (calm * 2.2).min(0.85);
        if calm <= 0.0 { continue; }
        for f in a + 1..b {
            let u = (f - a) as f32 / (b - a) as f32;
            let s = u * u * (3.0 - 2.0 * u);
            for (q, (x, y)) in mo.rotations[f].iter_mut().zip(poses[i].world.iter().zip(&poses[i + 1].world)) { *q = Quat::from_array(*q).slerp(x.slerp(*y, s), calm).to_array(); }
            mo.root[f] = Vec3::from(mo.root[f]).lerp(poses[i].root.lerp(poses[i + 1].root, s), calm).to_array();
        }
    }
}

/// Feet the keys hold in one place must stand there, whatever the motion source thinks.
pub fn told(keys: &[Key], frames: usize) -> Vec<[bool; 2]> {
    let mut out = vec![[false; 2]; frames];
    let at = |k: &Key| ((k.t - keys[0].t) * FPS).round() as usize;
    let keys: Vec<Key> = keys.iter().map(|k| { let mut k = k.clone(); ground(&mut k); k }).collect();
    for s in 0..2 {
        let foot = |k: &Key| if s == 0 { k.foot_l } else { k.foot_r };
        for k in &keys { if foot(k).is_some_and(|f| f.up < 0.02) { out[at(k).min(frames - 1)][s] = true; } }
        for w in keys.windows(2) {
            let (Some(a), Some(b)) = (foot(&w[0]), foot(&w[1])) else { continue };
            if a.up < 0.02 && b.up < 0.02 && (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]) < 0.06 { for f in out.iter_mut().take(at(&w[1]) + 1).skip(at(&w[0])) { f[s] = true; } }
        }
    }
    out
}

/// Monotone cubic through the keys: no overshoot on holds.
fn smooth(v: &[Vec3], at: &[usize], f: usize) -> Vec3 {
    let i = at.partition_point(|x| *x <= f).clamp(1, at.len() - 1) - 1;
    let h = |k: usize| (at[k + 1] - at[k]) as f32;
    let slope = |k: usize| (v[k + 1] - v[k]) / h(k);
    let tangent = |k: usize| {
        if k == 0 || k + 1 == at.len() { return Vec3::ZERO; }
        let (a, b) = (slope(k - 1), slope(k));
        let m = |x: f32, y: f32| if x * y <= 0.0 { 0.0 } else { 2.0 * x * y / (x + y) };
        Vec3::new(m(a.x, b.x), m(a.y, b.y), m(a.z, b.z))
    };
    let u = (f.min(at[i + 1]) - at[i]) as f32 / h(i);
    let (u2, u3) = (u * u, u * u * u);
    v[i] * (2.0 * u3 - 3.0 * u2 + 1.0) + tangent(i) * h(i) * (u3 - 2.0 * u2 + u) + v[i + 1] * (3.0 * u2 - 2.0 * u3) + tangent(i + 1) * h(i) * (u3 - u2)
}

fn post(addr: &str, job: &Value) -> Result<Value, Box<dyn std::error::Error>> {
    let body = serde_json::to_vec(job)?;
    let mut s = TcpStream::connect(addr).map_err(|e| format!("the motion brain at {addr} does not answer ({e}); start brain/server.py or leave --brain out"))?;
    s.set_read_timeout(Some(Duration::from_secs(300)))?;
    write!(s, "POST /fill HTTP/1.0\r\nContent-Length: {}\r\n\r\n", body.len())?;
    s.write_all(&body)?;
    let mut all = Vec::new();
    s.read_to_end(&mut all)?;
    let cut = all.windows(4).position(|w| w == b"\r\n\r\n").ok_or("broken answer from the motion brain")?;
    let v: Value = serde_json::from_slice(&all[cut + 4..])?;
    match v.get("error") { Some(e) => Err(format!("motion brain: {e}").into()), None => Ok(v) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn holds_do_not_overshoot() {
        let at = [0, 16, 30, 34, 40];
        let v: Vec<Vec3> = [0.0, 1.0, 1.02, -1.0, -1.0].iter().map(|x| Vec3::splat(*x)).collect();
        for f in 0..=40 { let x = smooth(&v, &at, f).x; assert!((-1.001..=1.021).contains(&x), "frame {f}: {x}"); }
        for (k, f) in at.iter().enumerate() { assert!((smooth(&v, &at, *f) - v[k]).length() < 1e-5); }
    }
    #[test]
    fn the_motion_passes_through_its_keys() {
        let keys: Vec<Key> = serde_json::from_str(r#"[{"t":0,"hand.r":[-0.2,1.2,0.3]},{"t":0.5,"hips":[0,0.8,0.3],"hand.r":[0,1.3,0.8]},{"t":1}]"#).unwrap();
        let poses = solve_keys(&keys);
        let (mo, _) = fill(&keys, &poses, &Options { seed: 1, steps: 1, follow: 1.0, brain: None }).unwrap();
        for (f, p) in [(0, 0), (15, 1), (30, 2)] {
            for (_, (a, b)) in mo.rotations[f].iter().zip(&poses[p].world).enumerate().filter(|(j, _)| !poses[p].free[*j]) { assert!(Quat::from_array(*a).angle_between(*b) < 2e-3); }
        }
    }
}

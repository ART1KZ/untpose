//! Key poses to a full motion: asks the motion brain, then makes the result pass exactly through the keys.
use crate::{mind::{STEPS, Will, noise}, motion::Motion, solve::{self, Key, Solved}};
use glam::{Quat, Vec3};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{io::{Read, Write}, net::TcpStream, time::Duration};

pub const FPS: f32 = 30.0;

pub struct Options { pub seed: u64, pub takes: usize, pub steps: u32, pub follow: f32, pub brain: Brain, /** The last key is the first one again. */ pub round: bool }

/// Who invents what is between the keys: nobody, a server that speaks as `brain/server.py` does, or this program. Or nobody has to,
/// because somebody was recorded.
#[derive(Clone)]
pub enum Brain { Nobody, At(String), Here, Given(std::sync::Arc<Motion>) }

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
            *f = Some(solve::Foot { at: [p.x, p.z], yaw: yaw + 12.0 * s, heel: if h[1] < 0.5 { 35.0 } else { 0.0 }, up: 0.0, on: 0.0 });
        }
    }
}

/// Feet put under the body by `ground` only help to draw the pose; nobody asked for them, so the brain does not hear of them.
pub fn solve_keys(keys: &[Key]) -> Vec<Solved> {
    let hips = hips_of(keys);
    keys.par_iter().zip(hips).map(|(k, h)| {
        let mut full = k.clone();
        full.hips = full.hips.or(h);
        ground(&mut full);
        let mut s = solve::solve(&full, None);
        (s.points, s.turns) = solve::asked(k);
        s
    }).collect()
}

/// A key that says nothing about the hips takes them from the keys around it: the brain has to know where the body is.
fn hips_of(keys: &[Key]) -> Vec<Option<[f32; 3]>> {
    let known: Vec<(f32, Vec3)> = keys.iter().filter_map(|k| Some((k.t, Vec3::from(k.hips?)))).collect();
    keys.iter().map(|k| match (known.iter().rev().find(|x| x.0 <= k.t), known.iter().find(|x| x.0 >= k.t)) {
        (Some(a), Some(b)) if b.0 > a.0 => Some(a.1.lerp(b.1, (k.t - a.0) / (b.0 - a.0)).to_array()),
        (Some(a), _) | (None, Some(a)) => Some(a.1.to_array()),
        (None, None) => None,
    }).collect()
}

/// A first draft shows how a person would stand in every key; the key changes in it only what it speaks about.
fn redraw(keys: &[Key], at: &[usize], draft: &Motion) -> Vec<Solved> {
    keys.iter().zip(at).zip(hips_of(keys)).map(|((k, &f), h)| {
        let mut w: Vec<Quat> = draft.rotations[f].iter().map(|q| Quat::from_array(*q)).collect();
        let mut k = k.clone();
        k.hips = k.hips.or(h);
        // Arms that hold each other can do so anywhere, also in front of the face: they begin where a plain person has them.
        if crate::places::across(&k) {
            let plain = solve::solve(&k, None);
            let roles = solve::roles();
            if let Some(c) = roles.iter().position(|r| r == "chest").filter(|_| roles.len() == w.len()) {
                let turn = w[c] * plain.world[c].inverse();
                for (i, r) in roles.iter().enumerate() { if ["clavicle.", "arm.", "forearm.", "hand."].iter().any(|x| r.starts_with(x)) { w[i] = turn * plain.world[i]; } }
            }
        }
        let mut s = solve::solve(&k, Some((Vec3::from(draft.root[f]), &w)));
        (s.points, s.turns) = solve::asked(&k);
        s
    }).collect()
}

/// Several takes of the same idea. They pass near the keys, not through them: `whole` finishes that on the real body.
///
/// A body that stands at the end of a clip has come to rest there. The brain is told so: it hears the first and the last pose a little
/// longer than they are shown. Who runs through the picture goes on running.
pub fn fill(keys: &[Key], poses: &[Solved], o: &Options) -> Result<(Vec<Motion>, String), Box<dyn std::error::Error>> {
    if let Brain::Given(mo) = &o.brain { return Ok((vec![mo.as_ref().clone()], "from a recording".into())); }
    const REST: usize = 9;
    let n = keys.len();
    if matches!(o.brain, Brain::Nobody) || n < 2 || (keys[n - 1].t - keys[0].t) * FPS + 2.0 * REST as f32 > 299.0 { return through(keys, poses, o); }
    let at = hips_of(keys);
    let still = |a: usize, b: usize| match (at[a], at[b]) { (Some(p), Some(q)) => (p[0] - q[0]).hypot(p[2] - q[2]) < 0.4 * (keys[b].t - keys[a].t).abs(), _ => true };
    let long = REST as f32 / FPS;
    if o.round && n > 2 {
        // On a circle there is no rest: before the first key comes the last but one, and after the last the second.
        let (a, z) = (keys[n - 1].t - keys[n - 2].t, keys[1].t - keys[0].t);
        if (keys[n - 1].t - keys[0].t + a + z) * FPS < 299.0 {
            let (mut k, mut p) = (keys.to_vec(), poses.to_vec());
            let (mut before, mut after) = (keys[n - 2].clone(), keys[1].clone());
            (before.t, after.t) = (keys[0].t - a, keys[n - 1].t + z);
            k.insert(0, before); p.insert(0, poses[n - 2].clone());
            k.push(after); p.push(poses[1].clone());
            let (mut all, said) = through(&k, &p, o)?;
            let from = (a * FPS).round() as usize;
            let shown = ((keys[n - 1].t - keys[0].t) * FPS).round() as usize + 1;
            for mo in &mut all { cut(mo, from, shown); }
            return Ok((all, said));
        }
    }
    let (first, last) = (still(0, 1), still(n - 2, n - 1));
    let (mut k, mut p) = (keys.to_vec(), poses.to_vec());
    if last { let mut x = k[n - 1].clone(); x.t += long; k.push(x); p.push(p[n - 1].clone()); }
    if first { let mut x = k[0].clone(); x.t -= long; k.insert(0, x); p.insert(0, p[0].clone()); }
    let (mut all, said) = through(&k, &p, o)?;
    let shown = ((keys[n - 1].t - keys[0].t) * FPS).round() as usize + 1;
    let from = if first { REST } else { 0 };
    for mo in &mut all { cut(mo, from, shown); }
    Ok((all, said))
}

fn cut(mo: &mut Motion, from: usize, shown: usize) {
    let to = (from + shown).min(mo.root.len());
    mo.root = mo.root[from..to].to_vec();
    mo.rotations = mo.rotations[from..to].to_vec();
    if mo.contacts.len() >= to { mo.contacts = mo.contacts[from..to].to_vec(); }
}

fn through(keys: &[Key], poses: &[Solved], o: &Options) -> Result<(Vec<Motion>, String), Box<dyn std::error::Error>> {
    if keys.len() < 2 { return Err("a motion needs at least two keys".into()); }
    if keys.windows(2).any(|w| w[1].t <= w[0].t) { return Err("key times must grow".into()); }
    if keys.iter().any(|k| !k.t.is_finite()) { return Err("a key time is not a number".into()); }
    crate::memory::frames(keys[keys.len() - 1].t - keys[0].t, FPS, 200)?;
    let at: Vec<usize> = keys.iter().map(|k| ((k.t - keys[0].t) * FPS).round() as usize).collect();
    let n = at[at.len() - 1] + 1;
    if at.windows(2).any(|w| w[1] == w[0]) { return Err("two keys fall on one frame, move them at least 0.034 s apart".into()); }
    let mut why = String::new();
    if !matches!(o.brain, Brain::Nobody) {
        if n > 301 { return Err(format!("{:.1} s is too long for the motion brain: at most 10 s at a time", n as f32 / FPS).into()); }
        let start = std::time::Instant::now();
        let mut asked = false;
        let mut think = |poses: &[Solved], whole: bool, takes: usize| -> Result<Vec<Motion>, Box<dyn std::error::Error>> {
            // The weights are opened once; without them there is nothing to remember either.
            let known = if matches!(o.brain, Brain::Here) { crate::brain::sum() } else { None };
            let here = if matches!(o.brain, Brain::Here) && known.is_none() { match crate::brain::here()? { Some(m) => Some(m), None => { why = "it is not installed: untpose brain get".to_owned(); return Err(why.clone().into()); } } } else { None };
            let mut job = json!({"frames": n, "roles": solve::roles(), "seed": o.seed, "takes": takes, "steps": o.steps, "follow": o.follow, "brain": 4, "keys":
                poses.iter().zip(&at).map(|(p, f)| json!({"frame": f, "root": p.root.to_array(), "rotations": p.world.iter().map(|q| q.to_array()).collect::<Vec<_>>(),
                    "points": p.points, "turns": p.turns, "heading": p.heading, "whole": whole})).collect::<Vec<_>>()});
            if let Brain::At(b) = &o.brain { job["at"] = json!(b); }
            if let Some(s) = known.or(here.map(|m| m.sum)) { job["weights"] = json!(s); }
            remembered(&job.to_string(), || {
                asked = true;
                // Now they are needed, all of them, and whether they are whole is found out here.
                let here = if known.is_some() { crate::brain::here()? } else { here };
                match (&o.brain, here) {
                    (Brain::At(b), _) => {
                        let a = post(b, &job)?;
                        a["takes"].as_array().ok_or("this is not an answer of a motion brain")?.iter().map(|t| {
                            let mut mo = empty();
                            mo.root = serde_json::from_value(t["root"].clone())?;
                            mo.rotations = serde_json::from_value(t["rotations"].clone())?;
                            mo.contacts = serde_json::from_value(t["contacts"].clone())?;
                            if mo.root.len() != n || mo.rotations.len() != n || mo.rotations.iter().any(|r| r.len() != mo.roles.len()) { return Err("the motion brain sent an incomplete motion".into()); }
                            mo.calm();
                            Ok(mo)
                        }).collect()
                    }
                    (_, Some(m)) => Ok(m.invent(poses, &at, n, whole, takes, Will { steps: (o.steps as usize).clamp(1, STEPS), follow: o.follow }, &|take, window, n| noise(o.seed, take, window, n))),
                    _ => Err("no motion brain".into()),
                }
            })
        };
        // The brain knows hands, feet, the pelvis and whole poses. What a key says about the trunk, an elbow or a knee is
        // put into the pose the brain itself has drawn there, so that it comes back as something a body does. The other keys
        // then hold their drawn poses too: otherwise a bow that was asked for would begin long before its time.
        let done = if keys.iter().any(Key::whole) {
            think(poses, false, 1).and_then(|d| think(&redraw(keys, &at, &d[0]), true, o.takes))
        } else { think(poses, false, o.takes) };
        return match done {
            Err(_) if !why.is_empty() => Ok((vec![splines(poses, &at, n)], format!("no motion brain ({why}): plain curves between the keys, which look like a puppet"))),
            Err(e) => Err(e),
            Ok(takes) => Ok((takes, if asked { format!("motion brain took {:.1} s", start.elapsed().as_secs_f32()) } else { "same idea as before, the motion brain was not needed".to_owned() })),
        };
    }
    Ok((vec![splines(poses, &at, n)], "plain curves between the keys".to_owned()))
}

fn empty() -> Motion { Motion { fps: FPS, roles: solve::roles(), rest: solve::rest(), hip_height: 1.0, root: Vec::new(), rotations: Vec::new(), contacts: Vec::new(), near: Vec::new(), down: Vec::new() } }

/// The motion of somebody who has no idea what happens between two poses.
fn splines(poses: &[Solved], at: &[usize], n: usize) -> Motion {
    let mut mo = empty();
    for f in 0..n {
        let i = at.partition_point(|x| *x <= f).clamp(1, at.len() - 1) - 1;
        let u = (f - at[i]) as f32 / (at[i + 1] - at[i]) as f32;
        let s = u * u * (3.0 - 2.0 * u);
        mo.root.push(poses[i].root.lerp(poses[i + 1].root, s).to_array());
        mo.rotations.push(poses[i].world.iter().zip(&poses[i + 1].world).map(|(a, b)| a.slerp(*b, s).to_array()).collect());
    }
    mo
}

/// Feet the keys hold in one place must stand there, whatever the motion source thinks.
pub fn told(keys: &[Key], frames: usize) -> Vec<[bool; 2]> {
    let mut out = vec![[false; 2]; frames];
    let at = |k: &Key| ((k.t - keys[0].t) * FPS).round() as usize;
    for s in 0..2 {
        let foot = |k: &Key| if s == 0 { k.foot_l } else { k.foot_r };
        for k in keys { if foot(k).is_some_and(|f| f.stands()) { out[at(k).min(frames - 1)][s] = true; } }
        for w in keys.windows(2) {
            let (Some(a), Some(b)) = (foot(&w[0]), foot(&w[1])) else { continue };
            if a.stands() && b.stands() && (a.on - b.on).abs() < 0.02 && (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]) < 0.06 { for f in out.iter_mut().take(at(&w[1]) + 1).skip(at(&w[0])) { f[s] = true; } }
        }
    }
    out
}

/// Is this a motion at all: every joint in every frame, and no number that is nowhere?
fn sane(m: &Motion) -> bool {
    let n = m.roles.len();
    m.fps > 0.0 && m.hip_height > 0.0 && n > 0 && m.rest.len() == n && !m.root.is_empty() && m.root.len() == m.rotations.len() && m.rotations.iter().all(|r| r.len() == n)
        && m.root.iter().flatten().all(|x| x.abs() < 1e3) && m.rotations.iter().flatten().all(|q| (0.5..2.0).contains(&q.iter().map(|x| x * x).sum::<f32>()))
}

/// The same keys give the same motion, so an answer is kept: changing the face, the grip or the model costs no new thinking.
fn remembered(job: &str, ask: impl FnOnce() -> Result<Vec<Motion>, Box<dyn std::error::Error>>) -> Result<Vec<Motion>, Box<dyn std::error::Error>> {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    job.hash(&mut h);
    let folder = std::env::temp_dir().join("untpose-brain");
    let file = folder.join(format!("{:016x}.json", h.finish()));
    if let Some(v) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<(String, Vec<Motion>)>(&b).ok()).filter(|v| v.0 == job && !v.1.is_empty() && v.1.iter().all(sane)) { return Ok(v.1); }
    let v = ask()?;
    if !v.iter().all(sane) { return Err("the motion brain answered with something that is no motion; fetch its weights anew: untpose brain get --accept-license".into()); }
    // A cache is only a convenience: when the disk says no, the answer is still good.
    if std::fs::create_dir_all(&folder).is_ok() {
        let mut all: Vec<_> = std::fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        all.sort();
        for (_, p) in all.iter().take(all.len().saturating_sub(200)) { let _ = std::fs::remove_file(p); }
        if let Ok(text) = serde_json::to_vec(&(job, &v)) { let _ = crate::files::put(&file, &text); }
    }
    Ok(v)
}

fn post(addr: &str, job: &Value) -> Result<Value, Box<dyn std::error::Error>> {
    let body = serde_json::to_vec(job)?;
    let mut s = TcpStream::connect(addr).map_err(|e| format!("the motion brain at {addr} does not answer ({e}); leave --brain out to use the one of this computer"))?;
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
    fn without_a_brain_the_motion_passes_through_its_keys() {
        let keys: Vec<Key> = serde_json::from_str(r#"[{"t":0,"hand.r":[-0.2,1.2,0.3]},{"t":0.5,"hips":[0,0.8,0.3],"hand.r":[0,1.3,0.8]},{"t":1}]"#).unwrap();
        let poses = solve_keys(&keys);
        let (mo, _) = fill(&keys, &poses, &Options { seed: 1, takes: 1, steps: 1, follow: 1.0, brain: Brain::Nobody, round: false }).unwrap();
        for (f, p) in [(0, 0), (15, 1), (30, 2)] {
            for (a, b) in mo[0].rotations[f].iter().zip(&poses[p].world) { assert!(Quat::from_array(*a).angle_between(*b) < 2e-3); }
        }
    }
}

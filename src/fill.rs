//! Key poses to a full motion: asks the motion brain, then makes the result pass exactly through the keys.
use crate::{
    mind::{STEPS, Will, noise},
    motion::Motion,
    solve::{self, Key, Solved},
};
use glam::{Quat, Vec3};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpStream,
    time::Duration,
};

pub const FPS: f32 = 30.0;

pub struct Options {
    pub seed: u64,
    pub takes: usize,
    pub steps: u32,
    pub follow: f32,
    pub brain: Brain,
    /// The last key is the first one again.
    pub round: bool,
}

/// Who invents what is between the keys: nobody, a server that speaks as `brain/server.py` does, or this program. Or nobody has to,
/// because somebody was recorded.
#[derive(Clone)]
pub enum Brain {
    Nobody,
    At(String),
    Here,
    Given(std::sync::Arc<Motion>),
}

/// Feet that were not mentioned stand under the body, unless the body is in the air.
pub fn ground(k: &mut Key) {
    let h = k.hips.unwrap_or([0.0, 1.0, 0.0]);
    if h[1] > 1.05 || (k.foot_l.is_some() && k.foot_r.is_some()) {
        return;
    }
    let yaw = k.hips_yaw.unwrap_or(0.0);
    let q = Quat::from_rotation_y(yaw.to_radians());
    let wide = 0.1 + (1.0 - h[1]).max(0.0) * 0.18;
    for (s, f) in [(1.0, &mut k.foot_l), (-1.0, &mut k.foot_r)] {
        if f.is_none() {
            let p = Vec3::new(h[0], 0.0, h[2]) + q * Vec3::new(wide * s, 0.0, 0.02);
            *f = Some(solve::Foot {
                at: [p.x, p.z],
                yaw: yaw + 12.0 * s,
                heel: if h[1] < 0.5 { 35.0 } else { 0.0 },
                side: 0.0,
                up: 0.0,
                on: 0.0,
            });
        }
    }
}

/// Is there nobody here who thinks up what is between the keys?
pub fn alone(b: &Brain) -> bool {
    matches!(b, Brain::Nobody) || matches!(b, Brain::Here) && crate::brain::sum().is_none()
}

/// The keys before and after key `i` that speak about something this key is silent about, and how far it is from one to the other.
fn around<T>(keys: &[Key], i: usize, of: impl Fn(&Key) -> Option<T>) -> Option<(usize, T, usize, T, f32)> {
    if of(&keys[i]).is_some() {
        return None;
    }
    let (a, x) = (0..i).rev().find_map(|k| Some((k, of(&keys[k])?)))?;
    let (b, y) = (i + 1..keys.len()).find_map(|k| Some((k, of(&keys[k])?)))?;
    Some((a, x, b, y, (keys[i].t - keys[a].t) / (keys[b].t - keys[a].t)))
}

/// Without a net nobody invents what a key leaves out. A foot it is silent about stays where it stood, or is on its way to where it stands next.
pub fn keep_feet(keys: &mut [Key]) {
    let was = keys.to_vec();
    let hips = hips_of(&was);
    for i in 0..was.len() {
        for side in 0..2 {
            let of = |k: &Key| if side == 0 { k.foot_l } else { k.foot_r };
            let new = if let Some((_, a, _, b, u)) = around(&was, i, of) {
                let same = (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]) < 0.06 && (a.up - b.up).abs() < 0.04;
                let other = if side == 0 { was[i].foot_r } else { was[i].foot_l };
                let mix = |x: f32, y: f32| x + (y - x) * u;
                if same {
                    Some(a)
                } else if other.is_some_and(|f| f.stands()) {
                    Some(solve::Foot {
                        at: [mix(a.at[0], b.at[0]), mix(a.at[1], b.at[1])],
                        yaw: mix(a.yaw, b.yaw),
                        heel: mix(a.heel, b.heel),
                        side: mix(a.side, b.side),
                        up: mix(a.up, b.up).max(mix(a.on, b.on) + 0.05),
                        on: mix(a.on, b.on),
                    })
                } else {
                    None
                }
            } else if of(&was[i]).is_none() {
                // Behind the last word about it, as long as the body has not gone away from it or left the ground.
                (0..i)
                    .rev()
                    .find_map(|k| Some((k, of(&was[k])?)))
                    .filter(|(k, f)| {
                        f.stands()
                            && match (hips[*k], hips[i]) {
                                (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[2] - b[2]) < 0.15 && b[1] < 1.05,
                                _ => true,
                            }
                    })
                    .map(|x| x.1)
            } else {
                None
            };
            if let Some(f) = new {
                if side == 0 {
                    keys[i].foot_l = Some(f);
                } else {
                    keys[i].foot_r = Some(f);
                }
            }
        }
    }
}

/// The poses of keys nobody thinks about: what a key is silent about goes straight on from the key before that speaks of it to the one after.
fn whole_keys(keys: &[Key]) -> Vec<Solved> {
    let mut full = keys.to_vec();
    for i in 0..keys.len() {
        let mix = |a: Option<f32>, b: Option<f32>, u: f32| {
            (a.is_some() || b.is_some()).then(|| {
                let (a, b) = (a.unwrap_or(0.0), b.unwrap_or(0.0));
                a + (b - a) * u
            })
        };
        if let Some((_, a, _, b, u)) =
            around(keys, i, |k| k.trunk().then_some([k.chest_yaw, k.chest_lean, k.chest_side]))
        {
            [full[i].chest_yaw, full[i].chest_lean, full[i].chest_side] =
                [mix(a[0], b[0], u), mix(a[1], b[1], u), mix(a[2], b[2], u)];
        }
        if let Some((_, a, _, b, u)) =
            around(keys, i, |k| (k.hips_yaw.is_some() || k.hips_lean.is_some()).then_some([k.hips_yaw, k.hips_lean]))
        {
            [full[i].hips_yaw, full[i].hips_lean] = [mix(a[0], b[0], u), mix(a[1], b[1], u)];
        }
    }
    let mut out = solve_keys(&full);
    for (s, k) in out.iter_mut().zip(keys) {
        (s.points, s.turns) = solve::asked(k);
    }
    let roles = solve::roles();
    let find = |x: &str| roles.iter().position(|r| r == x);
    let drawn = out.clone();
    let arm = |k: &Key, left: bool| {
        if left {
            k.hand_l.is_some()
                || k.touch_l.is_some()
                || k.elbow_l.is_some()
                || k.fingers_l.is_some()
                || k.palm_l.is_some()
                || k.blade.is_some() && k.left_blade
        } else {
            k.hand_r.is_some()
                || k.touch_r.is_some()
                || k.elbow_r.is_some()
                || k.fingers_r.is_some()
                || k.palm_r.is_some()
                || k.blade.is_some() && !k.left_blade
        }
    };
    for i in 0..keys.len() {
        // From the joint nearest to the trunk outwards, each as it is turned on the one before.
        let mut go = |parts: &[&str], a: usize, b: usize, u: f32| {
            for p in parts.iter().filter_map(|p| find(p)) {
                let up = solve::parent(p);
                let on = |k: usize| drawn[k].world[up].inverse() * drawn[k].world[p];
                out[i].world[p] = (out[i].world[up] * on(a).slerp(on(b), u)).normalize();
            }
        };
        if let Some((a, _, b, _, u)) = around(keys, i, |k| arm(k, true).then_some(())) {
            go(&["clavicle.l", "arm.l", "forearm.l", "hand.l"], a, b, u);
        }
        if let Some((a, _, b, _, u)) = around(keys, i, |k| arm(k, false).then_some(())) {
            go(&["clavicle.r", "arm.r", "forearm.r", "hand.r"], a, b, u);
        }
        if let Some((a, _, b, _, u)) = around(keys, i, |k| (k.look.is_some() || k.head.is_some()).then_some(())) {
            go(&["neck", "head"], a, b, u);
        }
    }
    out
}

/// Feet put under the body by `ground` only help to draw the pose; nobody asked for them, so the brain does not hear of them.
pub fn solve_keys(keys: &[Key]) -> Vec<Solved> {
    let hips = hips_of(keys);
    keys.par_iter()
        .zip(hips)
        .map(|(k, h)| {
            let mut full = k.clone();
            full.hips = full.hips.or(h);
            ground(&mut full);
            let mut s = solve::solve(&full, None);
            (s.points, s.turns) = solve::asked(k);
            s
        })
        .collect()
}

/// A key that says nothing about the hips takes them from the keys around it: the brain has to know where the body is.
fn hips_of(keys: &[Key]) -> Vec<Option<[f32; 3]>> {
    let known: Vec<(f32, Vec3)> = keys.iter().filter_map(|k| Some((k.t, Vec3::from(k.hips?)))).collect();
    keys.iter()
        .map(|k| match (known.iter().rev().find(|x| x.0 <= k.t), known.iter().find(|x| x.0 >= k.t)) {
            (Some(a), Some(b)) if b.0 > a.0 => Some(a.1.lerp(b.1, (k.t - a.0) / (b.0 - a.0)).to_array()),
            (Some(a), _) | (None, Some(a)) => Some(a.1.to_array()),
            (None, None) => None,
        })
        .collect()
}

/// A first draft shows how a person would stand in every key; the key changes in it only what it speaks about.
fn redraw(keys: &[Key], at: &[usize], draft: &Motion) -> Vec<Solved> {
    keys.iter()
        .zip(at)
        .zip(hips_of(keys))
        .map(|((k, &f), h)| {
            let mut w: Vec<Quat> = draft.rotations[f].iter().map(|q| Quat::from_array(*q)).collect();
            let mut k = k.clone();
            k.hips = k.hips.or(h);
            // Arms that hold each other can do so anywhere, also in front of the face: they begin where a plain person has them.
            if crate::places::across(&k) {
                let plain = solve::solve(&k, None);
                let roles = solve::roles();
                if let Some(c) = roles.iter().position(|r| r == "chest").filter(|_| roles.len() == w.len()) {
                    let turn = w[c] * plain.world[c].inverse();
                    for (i, r) in roles.iter().enumerate() {
                        if ["clavicle.", "arm.", "forearm.", "hand."].iter().any(|x| r.starts_with(x)) {
                            w[i] = turn * plain.world[i];
                        }
                    }
                }
            }
            let mut s = solve::solve(&k, Some((Vec3::from(draft.root[f]), &w)));
            (s.points, s.turns) = solve::asked(&k);
            s
        })
        .collect()
}

/// Several takes of the same idea. They pass near the keys, not through them: `whole` finishes that on the real body.
///
/// A body that stands at the end of a clip has come to rest there. The brain is told so: it hears the first and the last pose a little
/// longer than they are shown. Who runs through the picture goes on running.
pub fn fill(keys: &[Key], poses: &[Solved], o: &Options) -> Result<(Vec<Motion>, String), Box<dyn std::error::Error>> {
    if let Brain::Given(mo) = &o.brain {
        return Ok((vec![mo.as_ref().clone()], "from a recording".into()));
    }
    const REST: usize = 9;
    let n = keys.len();
    if alone(&o.brain) {
        let (at, frames) = frames_of(keys)?;
        return Ok((
            vec![curves(&whole_keys(keys), &at, frames, o.round)],
            format!(
                "no motion brain{}: smooth curves from key to key, so every step, turn and shift of weight has to be in the keys; or start from a recorded person",
                if matches!(o.brain, Brain::Nobody) { "" } else { " here (untpose brain)" }
            ),
        ));
    }
    if n < 2 || (keys[n - 1].t - keys[0].t) * FPS + 2.0 * REST as f32 > 299.0 {
        return through(keys, poses, o);
    }
    let at = hips_of(keys);
    let still = |a: usize, b: usize| match (at[a], at[b]) {
        (Some(p), Some(q)) => (p[0] - q[0]).hypot(p[2] - q[2]) < 0.4 * (keys[b].t - keys[a].t).abs(),
        _ => true,
    };
    let long = REST as f32 / FPS;
    if o.round && n > 2 {
        // On a circle there is no rest: before the first key comes the last but one, and after the last the second.
        let (a, z) = (keys[n - 1].t - keys[n - 2].t, keys[1].t - keys[0].t);
        if (keys[n - 1].t - keys[0].t + a + z) * FPS < 299.0 {
            let (mut k, mut p) = (keys.to_vec(), poses.to_vec());
            let (mut before, mut after) = (keys[n - 2].clone(), keys[1].clone());
            (before.t, after.t) = (keys[0].t - a, keys[n - 1].t + z);
            k.insert(0, before);
            p.insert(0, poses[n - 2].clone());
            k.push(after);
            p.push(poses[1].clone());
            let (mut all, said) = through(&k, &p, o)?;
            let from = (a * FPS).round() as usize;
            let shown = ((keys[n - 1].t - keys[0].t) * FPS).round() as usize + 1;
            for mo in &mut all {
                cut(mo, from, shown);
            }
            return Ok((all, said));
        }
    }
    let (first, last) = (still(0, 1), still(n - 2, n - 1));
    let (mut k, mut p) = (keys.to_vec(), poses.to_vec());
    if last {
        let mut x = k[n - 1].clone();
        x.t += long;
        k.push(x);
        p.push(p[n - 1].clone());
    }
    if first {
        let mut x = k[0].clone();
        x.t -= long;
        k.insert(0, x);
        p.insert(0, p[0].clone());
    }
    let (mut all, said) = through(&k, &p, o)?;
    let shown = ((keys[n - 1].t - keys[0].t) * FPS).round() as usize + 1;
    let from = if first { REST } else { 0 };
    for mo in &mut all {
        cut(mo, from, shown);
    }
    Ok((all, said))
}

fn cut(mo: &mut Motion, from: usize, shown: usize) {
    let to = (from + shown).min(mo.root.len());
    mo.root = mo.root[from..to].to_vec();
    mo.rotations = mo.rotations[from..to].to_vec();
    if mo.contacts.len() >= to {
        mo.contacts = mo.contacts[from..to].to_vec();
    }
}

/// The frame of every key, counted from the first, and how many frames there are.
fn frames_of(keys: &[Key]) -> Result<(Vec<usize>, usize), Box<dyn std::error::Error>> {
    if keys.len() < 2 {
        return Err("a motion needs at least two keys".into());
    }
    if keys.windows(2).any(|w| w[1].t <= w[0].t) {
        return Err("key times must grow".into());
    }
    if keys.iter().any(|k| !k.t.is_finite()) {
        return Err("a key time is not a number".into());
    }
    crate::memory::frames(keys[keys.len() - 1].t - keys[0].t, FPS, 200)?;
    let at: Vec<usize> = keys.iter().map(|k| ((k.t - keys[0].t) * FPS).round() as usize).collect();
    let n = at[at.len() - 1] + 1;
    if at.windows(2).any(|w| w[1] == w[0]) {
        return Err("two keys fall on one frame, move them at least 0.034 s apart".into());
    }
    Ok((at, n))
}

fn through(keys: &[Key], poses: &[Solved], o: &Options) -> Result<(Vec<Motion>, String), Box<dyn std::error::Error>> {
    let (at, n) = frames_of(keys)?;
    if n > 301 {
        return Err(format!("{:.1} s is too long for the motion brain: at most 10 s at a time", n as f32 / FPS).into());
    }
    let start = std::time::Instant::now();
    let mut asked = false;
    let mut think = |poses: &[Solved], whole: bool, takes: usize| -> Result<Vec<Motion>, Box<dyn std::error::Error>> {
        // The weights are opened once; without them there is nothing to remember either.
        let known = if matches!(o.brain, Brain::Here) { crate::brain::sum() } else { None };
        let here = if matches!(o.brain, Brain::Here) && known.is_none() {
            Some(crate::brain::here()?.ok_or("the motion brain is not installed: untpose brain get")?)
        } else {
            None
        };
        let mut job = json!({"frames": n, "roles": solve::roles(), "seed": o.seed, "takes": takes, "steps": o.steps, "follow": o.follow, "brain": 4, "keys":
            poses.iter().zip(&at).map(|(p, f)| json!({"frame": f, "root": p.root.to_array(), "rotations": p.world.iter().map(|q| q.to_array()).collect::<Vec<_>>(),
                "points": p.points, "turns": p.turns, "heading": p.heading, "whole": whole})).collect::<Vec<_>>()});
        if let Brain::At(b) = &o.brain {
            job["at"] = json!(b);
        }
        if let Some(s) = known.or(here.map(|m| m.sum)) {
            job["weights"] = json!(s);
        }
        remembered(&job.to_string(), || {
            asked = true;
            // Now they are needed, all of them, and whether they are whole is found out here.
            let here = if known.is_some() { crate::brain::here()? } else { here };
            match (&o.brain, here) {
                (Brain::At(b), _) => {
                    let a = post(b, &job)?;
                    a["takes"]
                        .as_array()
                        .ok_or("this is not an answer of a motion brain")?
                        .iter()
                        .map(|t| {
                            let mut mo = empty();
                            mo.root = serde_json::from_value(t["root"].clone())?;
                            mo.rotations = serde_json::from_value(t["rotations"].clone())?;
                            mo.contacts = serde_json::from_value(t["contacts"].clone())?;
                            if mo.root.len() != n
                                || mo.rotations.len() != n
                                || mo.rotations.iter().any(|r| r.len() != mo.roles.len())
                            {
                                return Err("the motion brain sent an incomplete motion".into());
                            }
                            mo.calm();
                            Ok(mo)
                        })
                        .collect()
                }
                (_, Some(m)) => Ok(m.invent(
                    poses,
                    &at,
                    n,
                    whole,
                    takes,
                    Will { steps: (o.steps as usize).clamp(1, STEPS), follow: o.follow },
                    &|take, window, n| noise(o.seed, take, window, n),
                )),
                _ => Err("no motion brain".into()),
            }
        })
    };
    // The brain knows hands, feet, the pelvis and whole poses. What a key says about the trunk, an elbow or a knee is
    // put into the pose the brain itself has drawn there, so that it comes back as something a body does. The other keys
    // then hold their drawn poses too: otherwise a bow that was asked for would begin long before its time.
    let done = if keys.iter().any(Key::whole) {
        think(poses, false, 1).and_then(|d| think(&redraw(keys, &at, &d[0]), true, o.takes))
    } else {
        think(poses, false, o.takes)
    };
    match done {
        Err(e) => Err(e),
        Ok(takes) => Ok((
            takes,
            if asked {
                format!("motion brain took {:.1} s", start.elapsed().as_secs_f32())
            } else {
                "same idea as before, the motion brain was not needed".to_owned()
            },
        )),
    }
}

fn empty() -> Motion {
    Motion {
        fps: FPS,
        roles: solve::roles(),
        rest: solve::rest(),
        hip_height: 1.0,
        reach: None,
        root: Vec::new(),
        rotations: Vec::new(),
        contacts: Vec::new(),
        over: Vec::new(),
        near: Vec::new(),
        down: Vec::new(),
        feelings: Vec::new(),
    }
}

/// How fast a number passes through each of its keys. Where it turns back or stays it comes to rest, elsewhere it goes on without stopping and never
/// beyond the next key: an animator calls such a curve auto clamped. `ends` is what it does at the first and the last key.
fn slopes(v: &[f32], at: &[usize], ends: Ends) -> Vec<f32> {
    let n = v.len();
    let step = |i: usize| (at[i + 1] - at[i]) as f32;
    let way = |i: usize| (v[i + 1] - v[i]) / step(i);
    let through = |(a, x): (f32, f32), (b, y): (f32, f32)| {
        if x * y <= 0.0 { 0.0 } else { 3.0 * (a + b) / ((2.0 * b + a) / x + (b + 2.0 * a) / y) }
    };
    let mut out: Vec<f32> = (0..n)
        .map(|i| if i == 0 || i == n - 1 { 0.0 } else { through((step(i - 1), way(i - 1)), (step(i), way(i))) })
        .collect();
    match ends {
        Ends::Rest => {}
        Ends::Round => {
            let s = through((step(n - 2), way(n - 2)), (step(0), way(0)));
            (out[0], out[n - 1]) = (s, s);
        }
        Ends::Run(first, last) => {
            if first {
                out[0] = way(0);
            }
            if last {
                out[n - 1] = way(n - 2);
            }
        }
    }
    out
}
#[derive(Clone, Copy)]
enum Ends {
    Rest,
    /// The last key is the first one.
    Round,
    /// Who comes running into the picture or runs out of it.
    Run(bool, bool),
}

/// The motion of somebody who has no idea what happens between two poses, but does not stop at each of them either.
fn curves(poses: &[Solved], at: &[usize], n: usize, round: bool) -> Motion {
    let mut mo = empty();
    let last = at.len() - 1;
    let fast =
        |a: usize, b: usize| (poses[a].root - poses[b].root).with_y(0.0).length() * FPS / (at[b] - at[a]) as f32 > 0.4;
    let root_ends = if round { Ends::Round } else { Ends::Run(fast(0, 1), fast(last - 1, last)) };
    let ends = if round { Ends::Round } else { Ends::Rest };
    let of = |v: Vec<f32>, e: Ends| {
        let s = slopes(&v, at, e);
        (v, s)
    };
    let root: Vec<_> = (0..3).map(|k| of(poses.iter().map(|p| p.root[k]).collect(), root_ends)).collect();
    let limb: Vec<bool> = mo
        .roles
        .iter()
        .map(|r| ["clavicle.", "arm.", "forearm.", "hand.", "thigh.", "shin."].iter().any(|x| r.starts_with(x)))
        .collect();
    let turns: Vec<Vec<_>> = (0..mo.roles.len())
        .map(|b| {
            // The short way round from each key to the next. An arm and a leg turn in their joints: an elbow is a hinge, and a hand that goes to the neck
            // does not go there through the back.
            let mut q: Vec<Quat> = poses
                .iter()
                .map(|p| if limb[b] { p.world[solve::parent(b)].inverse() * p.world[b] } else { p.world[b] })
                .collect();
            for i in 1..q.len() {
                if q[i].dot(q[i - 1]) < 0.0 {
                    q[i] = -q[i];
                }
            }
            (0..4).map(|k| of(q.iter().map(|q| q.to_array()[k]).collect(), ends)).collect()
        })
        .collect();
    for f in 0..n {
        let i = at.partition_point(|x| *x <= f).clamp(1, last) - 1;
        let h = (at[i + 1] - at[i]) as f32;
        let u = (f - at[i]) as f32 / h;
        let (u2, u3) = (u * u, u * u * u);
        let get = |(v, s): &(Vec<f32>, Vec<f32>)| {
            v[i] * (2.0 * u3 - 3.0 * u2 + 1.0)
                + s[i] * h * (u3 - 2.0 * u2 + u)
                + v[i + 1] * (3.0 * u2 - 2.0 * u3)
                + s[i + 1] * h * (u3 - u2)
        };
        mo.root.push([get(&root[0]), get(&root[1]), get(&root[2])]);
        let mut world: Vec<Quat> = Vec::with_capacity(turns.len());
        for (b, t) in turns.iter().enumerate() {
            let q = Quat::from_xyzw(get(&t[0]), get(&t[1]), get(&t[2]), get(&t[3])).normalize();
            world.push(if limb[b] { (world[solve::parent(b)] * q).normalize() } else { q });
        }
        mo.rotations.push(world.iter().map(|q| q.to_array()).collect());
    }
    mo
}

/// Feet the keys hold in one place must stand there, whatever the motion source thinks.
pub fn told(keys: &[Key], frames: usize) -> Vec<[bool; 2]> {
    let mut out = vec![[false; 2]; frames];
    let at = |k: &Key| ((k.t - keys[0].t) * FPS).round() as usize;
    for s in 0..2 {
        let foot = |k: &Key| if s == 0 { k.foot_l } else { k.foot_r };
        for k in keys {
            if foot(k).is_some_and(|f| f.stands()) {
                out[at(k).min(frames - 1)][s] = true;
            }
        }
        for w in keys.windows(2) {
            let (Some(a), Some(b)) = (foot(&w[0]), foot(&w[1])) else { continue };
            if a.stands()
                && b.stands()
                && (a.on - b.on).abs() < 0.02
                && (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]) < 0.06
            {
                for f in out.iter_mut().take(at(&w[1]) + 1).skip(at(&w[0])) {
                    f[s] = true;
                }
            }
        }
    }
    out
}

/// The same keys give the same motion, so an answer is kept: changing the face, the grip or the model costs no new thinking.
fn remembered(
    job: &str,
    ask: impl FnOnce() -> Result<Vec<Motion>, Box<dyn std::error::Error>>,
) -> Result<Vec<Motion>, Box<dyn std::error::Error>> {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    job.hash(&mut h);
    let folder = crate::files::notes().join("untpose-brain");
    let file = folder.join(format!("{:016x}.json", h.finish()));
    if let Some(v) = std::fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice::<(String, Vec<Motion>)>(&b).ok())
        .filter(|v| v.0 == job && !v.1.is_empty() && v.1.iter().all(Motion::sane))
    {
        return Ok(v.1);
    }
    let v = ask()?;
    if !v.iter().all(Motion::sane) {
        return Err(
            "the motion brain answered with something that is no motion; fetch its weights anew: untpose brain get"
                .into(),
        );
    }
    // A cache is only a convenience: when the disk says no, the answer is still good.
    if std::fs::create_dir_all(&folder).is_ok() {
        let mut all: Vec<_> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        all.sort();
        for (_, p) in all.iter().take(all.len().saturating_sub(200)) {
            let _ = std::fs::remove_file(p);
        }
        if let Ok(text) = serde_json::to_vec(&(job, &v)) {
            let _ = crate::files::put(&file, &text);
        }
    }
    Ok(v)
}

fn post(addr: &str, job: &Value) -> Result<Value, Box<dyn std::error::Error>> {
    let body = serde_json::to_vec(job)?;
    let mut s = TcpStream::connect(addr).map_err(|e| {
        format!("the motion brain at {addr} does not answer ({e}); leave --brain out to use the one of this computer")
    })?;
    s.set_read_timeout(Some(Duration::from_secs(300)))?;
    write!(s, "POST /fill HTTP/1.0\r\nContent-Length: {}\r\n\r\n", body.len())?;
    s.write_all(&body)?;
    let mut all = Vec::new();
    s.read_to_end(&mut all)?;
    let cut = all.windows(4).position(|w| w == b"\r\n\r\n").ok_or("broken answer from the motion brain")?;
    let v: Value = serde_json::from_slice(&all[cut + 4..])?;
    match v.get("error") {
        Some(e) => Err(format!("motion brain: {e}").into()),
        None => Ok(v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn without_a_brain_the_motion_passes_through_its_keys() {
        let keys: Vec<Key> = serde_json::from_str(
            r#"[{"t":0,"hand.r":[-0.2,1.2,0.3]},{"t":0.5,"hips":[0,0.8,0.3],"hand.r":[0,1.3,0.8]},{"t":1}]"#,
        )
        .unwrap();
        let poses = solve_keys(&keys);
        let (mo, _) = fill(
            &keys,
            &poses,
            &Options { seed: 1, takes: 1, steps: 1, follow: 1.0, brain: Brain::Nobody, round: false },
        )
        .unwrap();
        for (f, p) in [(0, 0), (15, 1), (30, 2)] {
            for (a, b) in mo[0].rotations[f].iter().zip(&poses[p].world) {
                assert!(Quat::from_array(*a).angle_between(*b) < 2e-3);
            }
        }
    }

    /// A key that speaks of one arm says nothing about the other one: it does not drop and come back, and the foot stays where it stood.
    #[test]
    fn a_limb_left_out_goes_on_from_key_to_key() {
        let mut keys: Vec<Key> = serde_json::from_str(r#"[{"t":0,"hand.l":[0.2,1.5,0.4],"hand.r":[-0.2,1.2,0.3],"foot.l":{"at":[0.2,0.3],"yaw":10},"foot.r":{"at":[-0.2,0]}},{"t":0.5,"hand.r":[-0.1,1.4,0.6]},{"t":1,"hand.l":[0.2,1.5,0.4],"hand.r":[-0.2,1.2,0.3],"foot.l":{"at":[0.2,0.3],"yaw":10}},{"t":1.4}]"#).unwrap();
        keep_feet(&mut keys);
        assert_eq!(keys[1].foot_l.unwrap().at, [0.2, 0.3]);
        assert_eq!(keys[3].foot_r.unwrap().at, [-0.2, 0.0]);
        let (mo, _) = fill(
            &keys,
            &solve_keys(&keys),
            &Options { seed: 1, takes: 1, steps: 1, follow: 1.0, brain: Brain::Nobody, round: false },
        )
        .unwrap();
        let (chest, arm) = (
            mo[0].roles.iter().position(|r| r == "chest").unwrap(),
            mo[0].roles.iter().position(|r| r == "forearm.l").unwrap(),
        );
        let on = |f: usize| {
            Quat::from_array(mo[0].rotations[f][chest]).inverse() * Quat::from_array(mo[0].rotations[f][arm])
        };
        for f in 0..30 {
            assert!(
                on(f).angle_between(on(0)).to_degrees() < 12.0,
                "the arm goes {:.0} degrees away in frame {f}",
                on(f).angle_between(on(0)).to_degrees()
            );
        }
    }

    #[test]
    fn a_curve_does_not_stop_at_every_key_and_never_goes_beyond_one() {
        let at = [0, 10, 20, 30, 40];
        let s = slopes(&[0.0, 1.0, 2.0, 2.0, 1.0], &at, Ends::Rest);
        assert!((s[1] - 0.1).abs() < 1e-4 && s[0] == 0.0 && s[2] == 0.0 && s[3] == 0.0, "{s:?}");
        let r = slopes(&[1.0, 2.0, 1.0, 0.0, 1.0], &at, Ends::Round);
        assert!((r[0] - 0.1).abs() < 1e-4 && r[0] == r[4], "{r:?}");
    }
}

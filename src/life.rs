//! What nobody asks for and everybody misses: breath, and shoulders that rise with fear and sink with relief.
use crate::{
    hand::Hand,
    limb::{self, World},
    model::{Clip, Model},
    rig::Rig,
    solve::Key,
};
use glam::{Quat, Vec3};
use serde::Deserialize;

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Breath {
    pub t: f32,
    /// calm, deep, fast, pant, gasp, hold, out, sigh, sob or laugh.
    pub breath: String,
    #[serde(default = "one")]
    pub strength: f32,
}
fn one() -> f32 {
    1.0
}

const KINDS: [&str; 10] = ["calm", "deep", "fast", "pant", "gasp", "hold", "out", "sigh", "sob", "laugh"];

pub fn known(all: &[Breath]) -> Result<(), String> {
    match all.iter().find(|b| !KINDS.contains(&b.breath.as_str())) {
        Some(b) => Err(format!("no breath '{}', there are: {}", b.breath, KINDS.join(", "))),
        None => Ok(()),
    }
}

/// A chest that does not move.
pub fn none() -> Vec<Breath> {
    vec![Breath { t: f32::MIN, breath: "none".into(), strength: 0.0 }]
}

/// Who strikes breathes in before and out with it.
pub fn with_accents(keys: &[Key]) -> Vec<Breath> {
    keys.iter()
        .filter_map(|k| k.accent.filter(|a| *a >= 0.5).map(|a| (k.t, a)))
        .flat_map(|(t, a)| {
            [
                Breath { t: t - 0.45, breath: "gasp".into(), strength: 0.6 * a },
                Breath { t: t - 0.06, breath: "out".into(), strength: a },
            ]
        })
        .collect()
}

/// Shoulders for every frame: they arrive with their key within a third of a second and stay until the next one says otherwise.
pub fn shoulders(keys: &[Key], marks: &[usize], n: usize, fps: f32) -> Vec<[f32; 2]> {
    let told: Vec<(f32, [f32; 2])> =
        keys.iter().zip(marks).filter_map(|(k, f)| Some((*f as f32, k.shoulders?))).collect();
    let Some(first) = told.first() else { return Vec::new() };
    (0..n)
        .map(|f| {
            told.windows(2).fold(first.1, |now, x| {
                let long = (x[1].0 - x[0].0).min(0.33 * fps).max(1.0);
                let u = ((f as f32 - (x[1].0 - long)) / long).clamp(0.0, 1.0);
                let u = u * u * (3.0 - 2.0 * u);
                [0, 1].map(|i| now[i] + (x[1].1[i] - now[i]) * u)
            })
        })
        .collect()
}

/// How full the lungs are, frame by frame: 0 is the rest between two quiet breaths, 1 a chest full of air, below 0 pressed out.
fn lungs(all: &[Breath], n: usize, fps: f32) -> Vec<f32> {
    let ease = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    // In is quicker than out, and after out comes a rest.
    let wave = |t: f32, long: f32, low: f32, high: f32| {
        let u = (t / long).fract();
        low + (high - low) * if u < 0.38 { ease(u / 0.38) } else { 1.0 - ease((u - 0.38) / 0.47) }
    };
    let one = |kind: &str, s: f32, from: f32, t: f32| -> f32 {
        // Whatever comes goes on from where the breath was.
        let on = |to: f32, long: f32| from + (to - from) * ease(t / long);
        let into = |x: f32| from + (x - from) * ease(t / 0.3);
        match kind {
            "deep" => into(wave(t, 4.6, 0.0, 0.85 * s)),
            "fast" => into(wave(t, 1.5, 0.0, 0.6 * s)),
            "pant" => into(wave(t, 0.8, 0.05, 0.9 * s)),
            // Sharp: most of the air is in after a tenth of a second.
            "gasp" => {
                let x = (t / 0.2).min(1.0);
                from + (s - from) * (1.0 - (1.0 - x).powi(3))
            }
            "hold" => from,
            "none" => 0.0,
            "out" => on(-0.35 * s, 0.16),
            "sigh" => {
                if t < 0.7 {
                    on(0.8 * s, 0.7)
                } else {
                    let u = ease((t - 0.7) / 1.6);
                    0.8 * s + (-0.3 * s - 0.8 * s) * u
                }
            }
            // Air goes out in quick pushes, weaker and weaker, then comes back in one gulp.
            "laugh" => {
                let u = t % 1.9;
                if u < 1.45 {
                    let k = (u * 4.6).fract();
                    let left = 0.75 - 0.6 * u / 1.45;
                    into(s * (left + 0.42 * (1.0 - u / 2.2) * (1.0 - k).powi(2) - 0.12))
                } else {
                    s * (0.03 + 0.72 * ease((u - 1.45) / 0.4))
                }
            }
            "sob" => {
                let u = t % 2.2;
                if u < 0.7 {
                    let k = (u / 0.23).floor();
                    into(0.25 * s * (k + ease((u - k * 0.23) / 0.12)))
                } else {
                    0.75 * s * (1.0 - ease((u - 0.7) / 1.2))
                }
            }
            _ => into(wave(t, 3.8, 0.0, 0.4 * s)),
        }
    };
    let calm = [Breath { t: f32::MIN, breath: "calm".into(), strength: 1.0 }];
    let mut list: Vec<Breath> = calm.iter().chain(all).cloned().collect();
    list.sort_by(|a, b| a.t.total_cmp(&b.t));
    // Nobody holds the breath for ever: what happens once is followed by quiet breathing.
    for i in (0..list.len()).rev() {
        let Some(long) = [("gasp", 1.4), ("out", 0.45), ("sigh", 2.6), ("hold", 6.0)]
            .iter()
            .find(|x| x.0 == list[i].breath)
            .map(|x| x.1)
        else {
            continue;
        };
        let end = list[i].t + long;
        if list.get(i + 1).is_none_or(|n| n.t > end) {
            list.insert(i + 1, Breath { t: end, breath: "calm".into(), strength: 1.2 });
        }
    }
    let mut out: Vec<f32> = Vec::with_capacity(n);
    let mut now = (0, 0.0f32);
    for f in 0..n {
        let t = f as f32 / fps;
        let i = list.iter().rposition(|b| b.t <= t + 1e-4).unwrap_or(0);
        if i != now.0 {
            now = (i, out.last().copied().unwrap_or(0.0));
        }
        out.push(one(&list[i].breath, list[i].strength, now.1, t - list[i].t.max(0.0)));
    }
    out
}

/// What the lips do with the air, frame by frame: how far they open for a strong breath in, and how far they are pursed for a long one out.
/// A quiet breath goes through the nose.
pub fn lips(all: &[Breath], n: usize, fps: f32) -> Vec<[f32; 2]> {
    let full = lungs(all, n, fps);
    let ramp = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    // Who laughs keeps the mouth open: shut and opened again with every push of air it would clap.
    let laughs = |f: usize| all.iter().rev().find(|b| b.t <= f as f32 / fps).is_some_and(|b| b.breath == "laugh");
    (0..n)
        .map(|f| {
            if laughs(f) {
                return [0.0; 2];
            }
            let (a, z) = (f.saturating_sub(2), (f + 2).min(n - 1));
            let flow = (full[z] - full[a]) * fps / (z - a).max(1) as f32;
            [ramp((flow - 0.55) / 0.8), ramp((-flow - 0.42) / 0.35)]
        })
        .collect()
}

/// Breath and shoulders on top of a motion. Tells how the chest was turned in every frame. The head stays where it looks and the arms keep their turn in the room; only what
/// they hang on moves. `shoulders` are up and forward, from -1 to 1, one for every frame.
pub fn act(m: &Model, r: &Rig, c: &mut Clip, breath: &[Breath], shoulders: &[[f32; 2]]) -> Vec<Quat> {
    let Some(chest) = r.get("upperchest").or(r.get("chest")).or(r.get("spine")) else { return Vec::new() };
    let rest = World::of(m, &m.rest());
    let (up, fwd) = (Vec3::Y, r.forward);
    let left = up.cross(fwd).normalize_or(Vec3::X);
    let full = lungs(breath, c.frames.len(), c.fps);
    let keep: Vec<usize> = ["neck", "arm.l", "arm.r"].iter().filter_map(|x| r.get(x)).collect();
    let mut turned = Vec::with_capacity(c.frames.len());
    for (f, p) in c.frames.iter_mut().enumerate() {
        let (v, [high, front]) = (full[f], shoulders.get(f).copied().unwrap_or_default());
        let w = World::of(m, p);
        let held: Vec<Quat> = keep.iter().map(|i| w.rot(*i)).collect();
        // The axes of the trunk as it stands now.
        let turn = w.rot(chest) * rest.rot(chest).inverse();
        let (l, u, a) = (turn * left, turn * up, turn * fwd);
        // Full lungs open the chest; raised shoulders round the back a little.
        let by = Quat::from_axis_angle(l, (-4.0 * v + 3.0 * high.max(0.0) + 5.0 * front).to_radians());
        turned.push(by);
        limb::set_rot(m, p, &w, chest, by * w.rot(chest));
        let w = World::of(m, p);
        for (side, s) in [("clavicle.l", 1.0f32), ("clavicle.r", -1.0)] {
            let Some(i) = r.get(side) else { continue };
            // The bone may lie on the other side in the room when the names are swapped.
            let s = if (rest.at(i) - rest.at(chest)).dot(left).abs() > 1e-4 {
                (rest.at(i) - rest.at(chest)).dot(left).signum()
            } else {
                s
            };
            let lift = Quat::from_axis_angle(a, s * (5.0 * v + 17.0 * high).to_radians())
                * Quat::from_axis_angle(u, -s * (15.0 * front).to_radians());
            limb::set_rot(m, p, &w, i, lift * w.rot(i));
        }
        let mut now = World::of(m, p);
        for (i, q) in keep.iter().zip(held) {
            limb::set_rot(m, p, &now, *i, q);
            now = World::of(m, p);
        }
    }
    turned
}

/// How loose a wrist is with every shape of the hand; what holds or shows something is firm.
fn loose(grip: Option<&str>) -> f32 {
    match grip.and_then(|g| g.split_whitespace().next()) {
        None | Some("relaxed") => 1.0,
        Some("soft") => 0.7,
        Some("flat" | "spread" | "claw") => 0.55,
        Some("fist" | "point") => 0.35,
        _ => 0.0,
    }
}

/// Hands of living people hang from the arm: they come a little later, swing on when the arm stops, sink under their own weight, and
/// the fingers follow one after the other. Stiff hands look glued on. `busy` hands lie on something or hold it.
pub fn supple(m: &Model, r: &Rig, c: &mut Clip, keys: &[Key], marks: &[usize], busy: &dyn Fn(char, usize) -> bool) {
    let n = c.frames.len();
    if n < 3 {
        return;
    }
    let rest = World::of(m, &m.rest());
    for s in ['l', 'r'] {
        let (Some(h), Some(_)) = (Hand::of(m, r, s), r.get(&format!("forearm.{s}"))) else { continue };
        let told = |f: usize| -> (f32, bool) {
            let i = marks.iter().rposition(|k| *k <= f).unwrap_or(0);
            let grip =
                keys[..=i].iter().rev().find_map(|k| if s == 'l' { k.grip_l.as_deref() } else { k.grip_r.as_deref() });
            // A key that says where the palm or the fingers point means it.
            let shows = |k: &Key| {
                if s == 'l' {
                    k.palm_l.is_some() || k.fingers_l.is_some()
                } else {
                    k.palm_r.is_some() || k.fingers_r.is_some()
                }
            };
            // So do two in a row that say it: a phone does not tilt away from the ear in between.
            let shown = keys.iter().zip(marks).any(|(k, at)| at.abs_diff(f) < 3 && shows(k))
                || keys.get(i + 1).is_some_and(|k| shows(k) && shows(&keys[i]));
            (loose(grip), shown)
        };
        let raw: Vec<f32> = (0..n)
            .map(|f| {
                let (l, shown) = told(f);
                if busy(s, f) || shown { 0.0 } else { l }
            })
            .collect();
        // Nothing gets loose or firm at once.
        let wide = (0.12 * c.fps).ceil() as usize;
        let soft: Vec<f32> = (0..n)
            .map(|f| {
                let l = &raw[f.saturating_sub(wide)..(f + wide + 1).min(n)];
                l.iter().copied().fold(1.0, f32::min)
            })
            .collect();
        let soft: Vec<f32> = (0..n)
            .map(|f| {
                let l = &soft[f.saturating_sub(wide)..(f + wide + 1).min(n)];
                l.iter().sum::<f32>() / l.len() as f32
            })
            .collect();
        if soft.iter().all(|x| *x < 0.02) {
            continue;
        }
        let inv = rest.rot(h.bone).inverse();
        let (along, palm, side) = (inv * h.along, inv * h.palm, inv * h.side);
        let bend = along.cross(palm).normalize_or(side);
        let worlds: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
        // Where the hand would be by its own weight: it sinks most when the forearm is level.
        let goal: Vec<Quat> = worlds
            .iter()
            .map(|w| {
                let q = w.rot(h.bone);
                let v = q * along;
                let level = 1.0 - v.y.abs();
                let axis = v.cross(Vec3::NEG_Y).normalize_or_zero();
                // A wrist bends easily towards the palm and the back, hardly sideways.
                let easy = 0.35 + 0.65 * axis.dot(q * bend).abs();
                Quat::from_axis_angle(axis, (15.0f32.to_radians() * level * easy).max(0.0)) * q
            })
            .collect();
        const SUB: usize = 6;
        let dt = 1.0 / (c.fps * SUB as f32);
        let (stiff, damp) = ((std::f32::consts::TAU * 3.4).powi(2), 2.0 * 0.42 * std::f32::consts::TAU * 3.4);
        let (mut now, mut speed) = (goal[0], Vec3::ZERO);
        // The fingers are slower still, each a little more than the one before.
        let mut late = [0.0f32; 5];
        for f in 0..n {
            for k in 0..SUB {
                let to = goal[f.saturating_sub(1)].slerp(goal[f], (k + 1) as f32 / SUB as f32);
                let d = to * now.inverse();
                let d = if d.w < 0.0 { -d } else { d }.to_scaled_axis();
                speed += (d * stiff - speed * damp) * dt;
                now = (Quat::from_scaled_axis(speed * dt) * now).normalize();
            }
            let w = &worlds[f];
            let own = w.rot(h.bone);
            let off = now * own.inverse();
            let off = if off.w < 0.0 { -off } else { off }.to_scaled_axis().clamp_length_max(26f32.to_radians());
            limb::set_rot(m, &mut c.frames[f], w, h.bone, Quat::from_scaled_axis(off * soft[f]) * own);
            let swing = off.dot(own * bend);
            for (i, chain) in h.fingers().enumerate() {
                late[i.min(4)] += (swing - late[i.min(4)]) * (0.34 - 0.05 * i as f32);
                let t = f as f32 / c.fps;
                // Even a quiet hand is never quite still.
                let idle =
                    2.4f32.to_radians() * ((t * 1.3 + i as f32 * 0.7).sin() + 0.6 * (t * 2.1 + i as f32 * 1.9).sin());
                let curl = ((late[i.min(4)] * 0.55 + idle) * soft[f]).clamp(-0.3, 0.45);
                for b in chain {
                    let axis = rest.rot(b).inverse() * h.along.cross(h.palm).normalize_or(h.side);
                    let q = &mut c.frames[f].local[b].r;
                    *q = (*q * Quat::from_axis_angle(axis, curl * 0.6)).normalize();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn b(t: f32, breath: &str) -> Breath {
        Breath { t, breath: breath.into(), strength: 1.0 }
    }

    #[test]
    fn a_gasp_fills_at_once_and_a_sigh_empties() {
        let v = lungs(&[b(1.0, "gasp"), b(1.6, "hold"), b(2.4, "sigh")], 180, 30.0);
        assert!(v[29] < 0.5 && v[36] > 0.95, "{} {}", v[29], v[36]);
        assert!((v[70] - v[50]).abs() < 0.01, "held breath moves");
        assert!(v[140] < -0.2, "a sigh leaves nothing: {}", v[140]);
        // Nothing jumps, not even from one kind to the next.
        assert!(v.windows(2).all(|x| (x[0] - x[1]).abs() < 0.45));
    }

    #[test]
    fn only_a_strong_breath_opens_the_lips() {
        let most = |all: &[Breath], k: usize| lips(all, 120, 30.0).iter().map(|x| x[k]).fold(0.0, f32::max);
        assert!(
            most(&[], 0) < 0.05 && most(&[], 1) < 0.05,
            "quiet breath goes through the nose: {} {}",
            most(&[], 0),
            most(&[], 1)
        );
        assert!(most(&[b(1.0, "sigh")], 1) > 0.8, "nobody sees the sigh: {}", most(&[b(1.0, "sigh")], 1));
        assert!(most(&[b(1.0, "gasp")], 0) > 0.8, "nobody sees the gasp: {}", most(&[b(1.0, "gasp")], 0));
    }

    #[test]
    fn breath_moves_the_shoulders_and_not_the_head() {
        let path = std::env::temp_dir().join("untpose-breath.glb");
        crate::demo::write("person", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        let mut c = Clip::new("stand", 30.0, vec![m.rest(); 90]);
        act(&m, &r, &mut c, &[b(1.0, "gasp")], &vec![[1.0, 0.0]; 90]);
        let (w0, w) = (World::of(&m, &m.rest()), World::of(&m, &c.frames[40]));
        let arm = r.get("arm.l").unwrap();
        assert!(w.at(arm).y - w0.at(arm).y > 0.02, "the shoulder rose {:.3}", w.at(arm).y - w0.at(arm).y);
        assert!(w.rot(r.get("head").unwrap()).angle_between(w0.rot(r.get("head").unwrap())) < 0.01);
    }
}

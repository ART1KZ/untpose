//! How a motion feels: the same way through the same keys, but told with an accent.
//!
//! Drawn animation bursts where something matters and is calm elsewhere, so a style is two sets of numbers, for a burst and
//! for the rest, and every key says how much of a burst its arrival is. Nothing here moves a key in time or place. It is
//! done before contacts are solved: feet, flight and cloth then follow the new rhythm by themselves.
use crate::{
    Res,
    limb::{World, smooth},
    model::{Clip, Model, Pose, Trs},
    rig::Rig,
};
use glam::Quat;
use serde::Deserialize;

/// Every number is 0 for a plain motion and 1 for as much as a viewer still believes.
#[derive(Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Feel {
    /// Fast parts take less time, slow ones more.
    pub snap: f32,
    /// The body goes the other way first.
    pub windup: f32,
    /// It goes a little too far and comes back.
    pub overshoot: f32,
    /// Seconds the pose lives on after the key before the way back begins.
    pub hold: f32,
    /// Head and arms come later than the trunk that carries them.
    pub drag: f32,
}

#[derive(Deserialize, Clone, Copy, Default, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    pub burst: Feel,
    pub rest: Feel,
}

const KNOWN: [(&str, Style); 3] = [
    (
        "anime",
        Style {
            burst: Feel { snap: 0.7, windup: 0.5, overshoot: 0.5, hold: 0.2, drag: 0.0 },
            rest: Feel { snap: 0.0, windup: 0.0, overshoot: 0.0, hold: 0.0, drag: 0.4 },
        },
    ),
    (
        "heavy",
        Style {
            burst: Feel { snap: 0.35, windup: 0.9, overshoot: 0.2, hold: 0.15, drag: 0.2 },
            rest: Feel { snap: 0.0, windup: 0.2, overshoot: 0.0, hold: 0.0, drag: 0.7 },
        },
    ),
    (
        "gentle",
        Style {
            burst: Feel { snap: 0.1, windup: 0.2, overshoot: 0.25, hold: 0.1, drag: 0.5 },
            rest: Feel { snap: 0.0, windup: 0.0, overshoot: 0.15, hold: 0.0, drag: 0.6 },
        },
    ),
];

impl Style {
    /// The same rhythm everywhere: what `--snap` asks for.
    pub fn even(snap: f32) -> Style {
        let f = Feel { snap, ..Feel::default() };
        Style { burst: f, rest: f }
    }
    pub fn plain(&self) -> bool {
        *self == Style::default()
    }

    /// A name, or the numbers themselves.
    pub fn of(v: &serde_json::Value) -> Res<Style> {
        let s = match v.as_str() {
            Some(n) => KNOWN.iter().find(|k| k.0 == n).map(|k| k.1).ok_or_else(|| {
                format!("no style '{n}': there are {}, or write your own numbers", KNOWN.map(|k| k.0).join(", "))
            })?,
            None => serde_json::from_value(v.clone()).map_err(|e| format!("style: {e}"))?,
        };
        for (part, f) in [("burst", s.burst), ("rest", s.rest)] {
            for (name, x, most) in [
                ("snap", f.snap, 1.0),
                ("windup", f.windup, 1.0),
                ("overshoot", f.overshoot, 1.0),
                ("hold", f.hold, 0.5),
                ("drag", f.drag, 1.0),
            ] {
                if !(0.0..=most).contains(&x) {
                    return Err(format!("style: {name} of the {part} is {x}, it goes from 0 to {most}").into());
                }
            }
        }
        Ok(s)
    }

    /// A name, the numbers themselves or a file with them.
    pub fn read(word: &str) -> Res<Style> {
        if word.trim_start().starts_with('{') {
            return Style::of(&serde_json::from_str(word).map_err(|e| format!("style: {e}"))?);
        }
        if !word.ends_with(".json") {
            return Style::of(&word.into());
        }
        Style::of(&crate::files::json(std::path::Path::new(word))?).map_err(|e| format!("{word}: {e}").into())
    }
}

/// How far each part comes after the trunk, in links.
fn link(role: &str) -> f32 {
    match role.split_once('.').map_or(role, |x| x.0) {
        "chest" | "upperchest" => 0.5,
        "neck" | "clavicle" => 1.0,
        "head" | "arm" => 1.5,
        "forearm" => 2.0,
        "hand" => 2.5,
        _ => 0.0,
    }
}
const LINK: f32 = 0.033;
/// No joint is pushed further than this by a windup or an overshoot, in radians.
const PUSH: f32 = 0.18;
/// In a hold time does not stop, it creeps: a body that stands still is dead.
const CREEP: f32 = 0.2;

fn blend(a: &Pose, b: &Pose, u: f32) -> Pose {
    Pose {
        local: a.local.iter().zip(&b.local).map(|(x, y)| mix(x, y, u)).collect(),
        shapes: a
            .shapes
            .iter()
            .zip(&b.shapes)
            .map(|(x, y)| x.iter().zip(y).map(|(p, q)| p * (1.0 - u) + q * u).collect())
            .collect(),
    }
}
fn mix(x: &Trs, y: &Trs, u: f32) -> Trs {
    Trs { t: x.t.lerp(y.t, u), r: x.r.slerp(y.r, u), s: x.s.lerp(y.s, u) }
}
fn between(a: f32, b: f32, u: f32) -> f32 {
    a + (b - a) * u
}

/// The old moment, in frames, that every frame now shows. `speed` tells how fast each frame passes into the next, `flying`
/// which of them belong to a flight, where time belongs to gravity: `soft` frames around it the change fades out, so that a
/// body leaves the ground as fast as it flies. The keys at `at` stay where they are.
fn moments(speed: &[f32], flying: &[bool], at: &[usize], snap: &[f32], hold: &[f32], soft: f32) -> Vec<f32> {
    let n = speed.len() + 1;
    let up: Vec<usize> = (0..n - 1).filter(|j| flying[*j]).collect();
    let own = |j: usize| smooth(up.iter().map(|u| u.abs_diff(j)).min().map_or(1.0, |d| d as f32 / soft - 0.2));
    let mut when: Vec<f32> = (0..n).map(|f| f as f32).collect();
    for (i, w) in at.windows(2).enumerate() {
        let (a, z) = (w[0], w[1]);
        let free: Vec<usize> = (a..z).filter(|j| !flying[*j]).collect();
        if free.len() < 3 {
            continue;
        }
        let mut v: Vec<f32> = free.iter().map(|j| speed[*j]).collect();
        v.sort_by(f32::total_cmp);
        let mid = v[v.len() / 2].max(1e-5);
        let s = snap[i + 1];
        // A frame of fast motion takes less time than before, a frame of rest takes more, within limits an eye accepts.
        let raw: Vec<f32> = free
            .iter()
            .map(|j| (speed[*j].max(mid * 0.05) / mid).powf(-0.55 * s).clamp(1.0 - 0.6 * s, 1.0 + 0.9 * s).ln())
            .collect();
        let cost: Vec<f32> = (0..raw.len())
            .map(|k| {
                let (mut sum, mut all) = (0.0, 0.0);
                for d in -3i32..=3 {
                    let g = (-(d * d) as f32 / 4.5).exp();
                    if let Some(x) = usize::try_from(k as i32 + d).ok().and_then(|q| raw.get(q)) {
                        sum += g * x;
                        all += g;
                    }
                }
                (sum / all).exp()
            })
            .collect();
        // A pose is held right after its key; the way that follows gives the time for it, but never more than it can.
        let own: Vec<f32> = free.iter().map(|j| own(*j)).collect();
        let share = |long: f32| -> (Vec<f32>, f32, f32) {
            let slow: Vec<f32> =
                free.iter().zip(&own).map(|(j, g)| (long * CREEP - (j - a) as f32).clamp(0.0, 1.0) * g).collect();
            let held = slow.iter().sum::<f32>() / CREEP;
            let (mut others, mut fixed) = (0.0, 0.0);
            for ((c, o), g) in cost.iter().zip(&slow).zip(&own) {
                others += c * g * (1.0 - o);
                fixed += (1.0 - g) * (1.0 - o);
            }
            (slow, others, (free.len() as f32 - held - fixed) / others.max(1e-4))
        };
        let mut long = hold[i].min(free.len() as f32 * 0.4);
        while long > 0.2 && share(long).2 < 0.35 {
            long *= 0.7;
        }
        let (slow, others, scale) = share(if long > 0.2 { long } else { 0.0 });
        // Too little time to bend: it stays as it was.
        if others < 1.0 || scale < 0.2 {
            continue;
        }
        let mut t = a as f32;
        for j in a..z {
            t += match free.iter().position(|f| *f == j) {
                Some(k) => slow[k] / CREEP + (1.0 + own[k] * (cost[k] * scale - 1.0)) * (1.0 - slow[k]),
                None => 1.0,
            };
            when[j + 1] = t;
        }
        when[z] = z as f32;
    }
    (0..n)
        .map(|f| {
            let t = f as f32;
            let k = when.partition_point(|x| *x <= t).clamp(1, n - 1) - 1;
            k as f32 + ((t - when[k]) / (when[k + 1] - when[k]).max(1e-6)).clamp(0.0, 1.0)
        })
        .collect()
}

/// How fast a body goes from frame to frame, seen at its ends.
fn speeds(m: &Model, r: &Rig, c: &Clip) -> Vec<f32> {
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let tips: Vec<usize> =
        ["hips", "head", "hand.l", "hand.r", "foot.l", "foot.r"].iter().filter_map(|x| r.get(x)).collect();
    let tips =
        if tips.len() > 1 { tips } else { r.legs.iter().filter_map(|l| l.bones.last().copied()).chain(tips).collect() };
    let raw: Vec<f32> = w.windows(2).map(|x| tips.iter().map(|t| x[0].at(*t).distance(x[1].at(*t))).sum()).collect();
    (0..raw.len())
        .map(|f| {
            let (a, b) = (f.saturating_sub(1), (f + 2).min(raw.len()));
            raw[a..b].iter().sum::<f32>() / (b - a) as f32
        })
        .collect()
}

/// When no key names an accent, the fastest arrival is one: that is where a viewer looks.
fn guess(speed: &[f32], flying: &[bool], at: &[usize]) -> Vec<f32> {
    // Nobody arrives anywhere while flying or taking off.
    let lands = |f: usize| !flying[f.min(flying.len() - 1)] && !flying[(f + 1).min(flying.len() - 1)];
    let top: Vec<f32> = std::iter::once(0.0)
        .chain(
            at.windows(2)
                .map(|w| if lands(w[1]) { speed[w[0]..w[1]].iter().copied().fold(0.0, f32::max) } else { 0.0 }),
        )
        .collect();
    let most = top.iter().copied().fold(1e-6, f32::max);
    let near = |i: usize, j: usize| at[i].abs_diff(at[j]) < 10;
    // Of arrivals that follow each other closely only the strongest is meant.
    (0..at.len())
        .map(|i| {
            if (0..at.len()).any(|j| j != i && near(i, j) && (top[j], i) > (top[i], j)) {
                0.0
            } else {
                smooth((top[i] / most - 0.6) / 0.3)
            }
        })
        .collect()
}

/// Gives the clip its style. `at` are the frames of the keys, `accents` what they say. Returns the frames where the keys are
/// now and what has been done.
pub fn act(
    m: &Model,
    r: &Rig,
    c: &mut Clip,
    contacts: &mut [[bool; 2]],
    at: &[usize],
    accents: &[Option<f32>],
    s: &Style,
) -> Option<(Vec<usize>, String)> {
    let n = c.frames.len();
    if s.plain() || n < 6 || at.len() < 2 {
        return None;
    }
    let speed = speeds(m, r, c);
    let world: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let rest = World::of(m, &m.rest());
    // How far every leg is off the ground: 0 stands, 1 is well up.
    let legs: Vec<(Vec<usize>, Vec<f32>)> = r
        .legs
        .iter()
        .filter_map(|l| {
            let foot = *l.bones.last()?;
            Some((
                l.bones.clone(),
                world.iter().map(|w| smooth((w.at(foot).y - rest.at(foot).y) / (0.2 * r.hip_height) - 0.15)).collect(),
            ))
        })
        .collect();
    // Nothing on the ground is a flight here, even if it is slower than gravity wants it.
    let up: Vec<bool> = (0..n).map(|f| !legs.is_empty() && legs.iter().all(|l| l.1[f] > 0.0)).collect();
    let flying: Vec<bool> = (0..n - 1).map(|f| up[f] || up[f + 1]).collect();
    let told = accents.iter().any(|a| a.is_some());
    let all: Vec<f32> = if told {
        accents.iter().map(|a| a.unwrap_or(0.0).clamp(0.0, 1.0)).collect()
    }
    // A style without a burst of its own gets none: who sits down gently does not drop onto the bench.
    else if s.burst.snap - s.rest.snap < 0.2 {
        vec![0.0; at.len()]
    } else {
        guess(&speed, &flying, at)
    };
    let keys = at;
    // What stays where it is: the ends and the accents.
    let stay: Vec<usize> = (0..at.len()).filter(|i| *i == 0 || *i == at.len() - 1 || all[*i] > 0.05).collect();
    let (at, accent): (Vec<usize>, Vec<f32>) = stay.iter().map(|i| (keys[*i], all[*i])).unzip();
    let feel = |i: usize, f: fn(&Feel) -> f32| between(f(&s.rest), f(&s.burst), accent[i]);
    let before = c.frames.clone();
    // First the way itself: against the move before it, beyond it after it.
    let turn = |f: usize, b: usize| before[f].local[b].r;
    for i in 1..at.len() {
        let (back, over) = (feel(i, |f| f.windup), feel(i, |f| f.overshoot));
        if back + over < 0.02 || at[i] - at[i - 1] < 3 {
            continue;
        }
        let rush = &speed[at[i - 1]..at[i]];
        let (peak, top) = rush.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
        let long = rush.iter().filter(|x| **x > top * 0.5).count() as f32;
        let (peak, wide) = ((at[i - 1] + peak) as f32 + 0.5, (0.25 * long).max(0.6));
        let far = (wide * 3.0).ceil() as i32;
        let (from, to) = ((peak - 2.5 * long).max(0.0) as usize, ((peak + 2.5 * long) as usize).min(n - 1));
        for &b in r.roles.values() {
            if b == r.roles["hips"] {
                continue;
            }
            // A leg takes part only as far as its foot is off the ground, and the pelvis carries both.
            let leg = legs.iter().find(|l| l.0.contains(&b));
            for f in from..=to {
                let d = f as f32 - peak;
                let e = if d < 0.0 { back } else { over } * smooth(2.5 - d.abs() / long) * leg.map_or(1.0, |l| l.1[f]);
                if e < 0.01 {
                    continue;
                }
                let q = turn(f, b);
                let mut sum = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
                for k in -far..=far {
                    let p = turn((f as i32 + k).clamp(0, n as i32 - 1) as usize, b);
                    sum += (if p.dot(q) < 0.0 { -p } else { p }) * (-(k * k) as f32 / (2.0 * wide * wide)).exp();
                }
                let by = (sum.normalize().inverse() * q).normalize().to_scaled_axis();
                let x = &mut c.frames[f].local[b].r;
                *x = (*x * Quat::from_scaled_axis((by * e).clamp_length_max(PUSH))).normalize();
            }
        }
    }
    // Then its time.
    let (snap, hold): (Vec<f32>, Vec<f32>) =
        (0..at.len()).map(|i| (feel(i, |f| f.snap), feel(i, |f| f.hold) * c.fps)).unzip();
    let when = moments(&speed, &flying, &at, &snap, &hold, 0.2 * c.fps);
    let fps = c.fps;
    // What lies before or behind a piece that was cut out stays there: no frame of it has moved.
    c.retime(|t| {
        if !(0.0..=(n - 1) as f32 / fps).contains(&t) {
            return t;
        }
        let off = |f: &usize| (when[*f] - t * fps).abs();
        (0..n).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0) as f32 / fps
    });
    let way = c.frames.clone();
    let pick = |t: f32| -> (usize, f32) {
        let t = t.clamp(0.0, (n - 1) as f32);
        let k = (t as usize).min(n - 2);
        (k, t - k as f32)
    };
    let late: Vec<f32> = (0..n)
        .map(|f| {
            let i = at.partition_point(|x| *x <= f).clamp(1, at.len() - 1);
            let u = smooth((f - at[i - 1]) as f32 / (at[i] - at[i - 1]) as f32);
            between(feel(i - 1, |f| f.drag), feel(i, |f| f.drag), u)
        })
        .collect();
    let behind: Vec<(usize, f32)> = r.roles.iter().map(|(k, b)| (*b, link(k))).filter(|x| x.1 > 0.0).collect();
    c.frames = (0..n)
        .map(|f| {
            let (k, u) = pick(when[f]);
            let mut p = blend(&way[k], &way[k + 1], u);
            for (b, l) in &behind {
                // The first and the last pose are as they were.
                let lag = late[f] * l * LINK * c.fps * smooth(f.min(n - 1 - f) as f32 / (0.15 * c.fps));
                if lag > 0.01 {
                    let (k, u) = pick(when[f] - lag);
                    p.local[*b].r = way[k].local[*b].r.slerp(way[k + 1].local[*b].r, u);
                }
            }
            p
        })
        .collect();
    if contacts.len() == n {
        let old = contacts.to_vec();
        for (f, x) in contacts.iter_mut().enumerate() {
            *x = old[when[f].round() as usize];
        }
    }
    let sharp = |v: &[f32]| {
        let mut s = v.to_vec();
        s.sort_by(f32::total_cmp);
        s[s.len() * 98 / 100] / s[s.len() / 2].max(1e-5)
    };
    let named: Vec<String> = at
        .iter()
        .zip(&accent)
        .filter(|x| *x.1 > 0.3)
        .map(|(f, a)| format!("{:.2} s ({a:.1})", *f as f32 / c.fps))
        .collect();
    // A key is where its old moment has gone to, and no two share a frame.
    let mut now: Vec<usize> = keys
        .iter()
        .map(|k| {
            (0..n).min_by(|a, b| (when[*a] - *k as f32).abs().total_cmp(&(when[*b] - *k as f32).abs())).unwrap_or(*k)
        })
        .collect();
    for i in 1..now.len() {
        now[i] = now[i].max(now[i - 1] + 1);
    }
    for i in (0..now.len()).rev() {
        now[i] = now[i].min(n - now.len() + i);
    }
    Some((
        now,
        format!(
            "style: the fastest moment is now {:.1} times the usual speed, it was {:.1}; accents at {}{}",
            sharp(&speeds(m, r, c)),
            sharp(&speed),
            if named.is_empty() { "no key".to_owned() } else { named.join(", ") },
            if told { "" } else { ", found by speed: name your own with \"accent\": 1 in a key" }
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_is_bent_only_between_the_keys() {
        let speed: Vec<f32> = (0..40).map(|f| if (12..16).contains(&f) { 8.0 } else { 1.0 }).collect();
        let still = vec![false; 40];
        let at = [0, 20, 40];
        let w = moments(&speed, &still, &at, &[0.0, 0.8, 0.0], &[0.0, 8.0, 0.0], 6.0);
        assert!(w.windows(2).all(|x| x[1] > x[0] - 1e-4), "time never goes back");
        for k in at {
            assert!((w[k] - k as f32).abs() < 1e-3, "key {k} at {}", w[k]);
        }
        // The burst passes in fewer frames, the pose after the key stays.
        let inside = |a: f32, b: f32| w.iter().filter(|x| **x > a && **x < b).count();
        assert!(inside(12.0, 16.0) < 3, "{}", inside(12.0, 16.0));
        assert!(w[28] - 20.0 < 2.6, "{}", w[28]);
        let plain = moments(&speed, &still, &at, &[0.0; 3], &[0.0; 3], 6.0);
        assert!(plain.iter().enumerate().all(|(f, t)| (t - f as f32).abs() < 1e-3));
    }

    #[test]
    fn gravity_keeps_its_time() {
        let speed: Vec<f32> = (0..30).map(|f| 1.0 + f as f32 * 0.2).collect();
        let flying: Vec<bool> = (0..30).map(|f| (10..20).contains(&f)).collect();
        let w = moments(&speed, &flying, &[0, 30], &[0.0, 1.0], &[0.0; 2], 6.0);
        let f = (0..30).find(|f| w[*f] >= 10.0).unwrap();
        assert!((w[f + 6] - w[f] - 6.0).abs() < 1e-3);
    }

    #[test]
    fn a_style_is_a_name_or_numbers() {
        assert!(Style::of(&"anime".into()).is_ok() && Style::of(&"cool".into()).is_err());
        assert_eq!(Style::of(&serde_json::json!({"burst": {"snap": 0.5}})).unwrap().burst.snap, 0.5);
        for bad in [
            serde_json::json!({"burst": {"snap": 3}}),
            serde_json::json!({"burst": {"snpa": 0.3}}),
            serde_json::json!({"rest": {"hold": -1}}),
        ] {
            assert!(Style::of(&bad).is_err(), "{bad}");
        }
    }
}

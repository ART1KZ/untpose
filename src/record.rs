//! Recordings of people, from any rigged file with a clip or from a BVH file: how the body went, without the body that went.
use crate::limb::World;
use crate::model::{Clip, Model, Node, Pose, Trs};
use crate::motion::Motion;
use crate::rig::Rig;
use glam::{Quat, Vec3};
use std::path::Path;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// A piece of a recording to build on: the keys only say what is different from it.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    pub file: String,
    /// Which clip of the file; the longest by default.
    #[serde(default)]
    pub clip: Option<String>,
    /// Seconds of the recording.
    #[serde(default)]
    pub from: f32,
    #[serde(default)]
    pub to: Option<f32>,
    /// The left becomes the right: a right-handed player turns into a left-handed one.
    #[serde(default)]
    pub mirror: bool,
    /// The head is not taken along: it sits straight on this body and looks where the keys say. A violinist holds the violin with the chin.
    #[serde(default = "yes")]
    pub head: bool,
}

impl Recording {
    /// All of the longest clip of a file.
    pub fn whole(file: &str) -> Recording {
        Recording { file: file.to_owned(), clip: None, from: 0.0, to: None, mirror: false, head: true }
    }
}

fn yes() -> bool {
    true
}

/// How much of the way from the chest to the head the neck takes: so much it does in recordings that measured it.
const NECK: f32 = 0.4;

/// The file of a recording, the clip of it that is meant and the seconds that are taken.
pub struct Opened {
    pub m: Model,
    pub r: Rig,
    clip: usize,
    pub from: f32,
    pub to: f32,
}
impl Opened {
    pub fn clip(&self) -> &Clip {
        &self.m.clips[self.clip]
    }
}

pub fn open(w: &Recording) -> Res<Opened> {
    let path = Path::new(&w.file);
    let bvh = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bvh"));
    let wrong = |e: &dyn std::fmt::Display| format!("{}: {e}", w.file);
    let mut m = if let Some(n) = w.file.strip_prefix(crate::people::INSIDE) {
        Model::inside(
            crate::people::find(n)
                .ok_or_else(|| format!("nobody was recorded {n}, there are: {}", crate::people::names()))?
                .glb,
        )?
    } else if bvh {
        from_bvh(
            &String::from_utf8(crate::files::text(std::fs::read(path).map_err(|e| wrong(&e))?).map_err(|e| wrong(&e))?)
                .map_err(|e| wrong(&e))?,
        )
        .map_err(|e| wrong(&e))?
    } else {
        Model::load(path).map_err(|e| wrong(&e))?
    };
    m.join(&crate::rig::unjoined(&m));
    let r = Rig::detect(&m).map_err(|e| wrong(&e))?;
    let long = |i: &usize| m.clips[*i].frames.len() as f32 / m.clips[*i].fps;
    let clip = match &w.clip {
        None => (0..m.clips.len()).max_by(|a, b| long(a).total_cmp(&long(b))),
        Some(n) => {
            m.clips.iter().position(|c| &c.name == n).or_else(|| n.parse::<usize>().ok().filter(|i| *i < m.clips.len()))
        }
    }
    .ok_or_else(|| {
        wrong(&format!(
            "no such clip; there are: {}",
            m.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
        ))
    })?;
    let c = &m.clips[clip];
    let long = (c.frames.len().max(1) - 1) as f32 / c.fps;
    // Some programs read the rest pose from the first frame of a file, so there it is, arms out, and one frame later the dance goes on.
    let from = if w.from * c.fps < 1.0 && begins_at_rest(&m, c) {
        say!("  the recording begins with one frame of its pose at rest; it is left out");
        1.0 / c.fps
    } else {
        w.from
    };
    let to = w.to.unwrap_or(long).min(long);
    if !(from >= 0.0 && to - from >= 0.1) {
        return Err(
            wrong(&format!("this clip is {long:.2} s long, there is nothing from {:.2} to {to:.2} s", from)).into()
        );
    }
    Ok(Opened { m, r, clip, from, to })
}

pub fn read(w: &Recording, fps: f32) -> Res<Motion> {
    let all = open(w)?;
    let (m, c, from, to) = (&all.m, all.clip(), all.from, all.to);
    crate::memory::frames(to - from, fps, m.nodes.len())?;
    let mut mo = of(m, &all.r, c, from, to, fps);
    let moments: Vec<Pose> = (0..mo.root.len()).map(|f| at(c, from + f as f32 / fps)).collect();
    mo.feelings =
        m.feelings.iter().map(|(n, k)| (n.clone(), moments.iter().map(|p| p.local[*k].t.x).collect())).collect();
    let next = if doubled(&mo) { 2 } else { 1 };
    steady(&mut mo, next);
    palms(&mut mo);
    if w.mirror {
        mirror(&mut mo);
    }
    if !w.head {
        own_head(&mut mo);
    }
    Ok(mo)
}

/// Whether the first frame is the pose the skeleton was built in and the second one is somewhere else.
fn begins_at_rest(m: &Model, c: &Clip) -> bool {
    let [first, second, ..] = &c.frames[..] else { return false };
    let far =
        |a: &[Trs], b: &[Trs]| a.iter().zip(b).map(|(a, b)| a.r.angle_between(b.r)).fold(0.0, f32::max).to_degrees();
    far(&first.local, &m.rest().local) < 12.0 && far(&first.local, &second.local) > 45.0
}

/// How hard a joint may be pushed to and fro from one frame to the next, in degrees: a limb, and the trunk, which takes the head and both arms along.
const TREMBLE: (f32, f32) = (1.2, 0.4);
/// The same for the pelvis on its way, as a share of its height.
const JOLT: f32 = 0.005;

/// Some recordings tremble: set by hand in too few keys, or filmed and never cleaned. On a body with hair every bit of it shows. A fast movement speeds up
/// and brakes as hard, but takes several frames for each; a tremble is pushed back in the very next one. Only where a joint is pushed to and fro most of the
/// time it is smoothed until it is not, so that a strike keeps its speed. `next` frames lie between two pictures of the recording.
fn steady(mo: &mut Motion, next: usize) {
    let trunk = ["hips", "spine", "chest", "upperchest", "neck", "head"];
    let slow = (30.0 / mo.fps).powi(2);
    // All the frames around count, the near ones more: with every second one left out the others would go their own way.
    let share = |f: usize, k: usize| (next + 1 - f.abs_diff(k)) as f32;
    for _ in 0..12 {
        let was = mo.clone();
        for j in 0..mo.roles.len() {
            let least = if trunk.contains(&mo.roles[j].as_str()) { TREMBLE.1 } else { TREMBLE.0 };
            let q: Vec<Quat> = was.rotations.iter().map(|f| Quat::from_array(f[j])).collect();
            let way = |a: usize, b: usize| {
                let b = if q[a].dot(q[b]) < 0.0 { -q[b] } else { q[b] };
                (b * q[a].inverse()).to_scaled_axis()
            };
            for f in trembles(q.len(), &way, next, (least * slow).to_radians()) {
                let near = |x: Quat| if x.dot(q[f]) < 0.0 { -x } else { x };
                let sum = (f - next..=f + next)
                    .fold(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0), |a, k| a + near(q[k]) * share(f, k));
                mo.rotations[f][j] = sum.normalize().to_array();
            }
        }
        let x: Vec<Vec3> = was.root.iter().map(|x| Vec3::from(*x)).collect();
        for f in trembles(x.len(), &|a, b| x[b] - x[a], next, JOLT * slow * mo.hip_height) {
            let all: f32 = (f - next..=f + next).map(|k| share(f, k)).sum();
            mo.root[f] = ((f - next..=f + next).map(|k| x[k] * share(f, k)).sum::<Vec3>() / all).to_array();
        }
    }
}

/// Whether every other frame is made up, half way between its neighbours: the recording had 15 pictures in a second, and its tremble takes two frames.
fn doubled(mo: &Motion) -> bool {
    let bend = |f: usize, j: usize| {
        let [a, b, c] = [f - 1, f, f + 1].map(|f| Quat::from_array(mo.rotations[f][j]));
        let c = if a.dot(c) < 0.0 { -c } else { c };
        b.angle_between((a + c).normalize())
    };
    let [odd, even] = [1, 2].map(|first| -> f32 {
        let frames = (first..mo.rotations.len().saturating_sub(1)).step_by(2);
        frames.flat_map(|f| (0..mo.roles.len()).map(move |j| (f, j))).map(|(f, j)| bend(f, j)).sum()
    });
    odd.min(even) < 0.05 * odd.max(even)
}

/// The frames in which something trembles: in most of those around it the push is against the one before. `way` is how it goes from one frame to another.
fn trembles(long: usize, way: &dyn Fn(usize, usize) -> Vec3, next: usize, least: f32) -> Vec<usize> {
    const AROUND: usize = 3;
    let push: Vec<Vec3> = (next..long.saturating_sub(next)).map(|f| way(f, f + next) - way(f - next, f)).collect();
    let back = |f: usize| push.get(f).zip(push.get(f + next)).map(|(a, b)| -a.dot(*b) > least * least);
    (0..push.len())
        .filter(|f| {
            let near: Vec<bool> =
                (0..2 * AROUND).filter_map(|k| back((f + k * next).checked_sub(AROUND * next)?)).collect();
            near.iter().filter(|x| **x).count() * 2 > near.len()
        })
        .map(|f| f + next)
        .collect()
}

/// How far a forearm turns the palm out and in, counted from the palm that looks along the axis of the elbow, in degrees.
const ROLL: (f32, f32) = (-65.0, 95.0);

/// Where no finger was recorded, the hand hung on a marker or two, and which way the palm looked is half a guess: it may turn over from one frame to the
/// next. What the hand lies on tells it better. In between the palm goes the way it was measured, as far as a forearm can.
fn palms(mo: &mut Motion) {
    let find = |x: &str| mo.roles.iter().position(|r| r == x);
    if mo.roles.iter().any(|x| x.starts_with("index")) {
        return;
    }
    let n = mo.rotations.len();
    let (Some(chest), Some(hips)) = (find("upperchest").or(find("chest")), find("hips")) else { return };
    let head = find("head").unwrap_or(chest);
    let mut done: Vec<(usize, Vec<Quat>)> = Vec::new();
    for (side, s) in ["l", "r"].into_iter().enumerate() {
        let (Some(arm), Some(fore), Some(hand)) =
            (find(&format!("arm.{s}")), find(&format!("forearm.{s}")), find(&format!("hand.{s}")))
        else {
            continue;
        };
        let out = if side == 0 { Vec3::X } else { Vec3::NEG_X };
        // Turns are counted from the pose the recording rests in, and that may be one with hanging arms. A hand rests as its forearm does.
        let rest = |a: usize, b: usize| {
            Quat::from_rotation_arc(out, (Vec3::from(mo.rest[b]) - Vec3::from(mo.rest[a])).normalize_or(out))
        };
        let (upper, lower) = (rest(arm, fore), rest(fore, hand));
        let q = |f: usize, j: usize| {
            Quat::from_array(mo.rotations[f][j])
                * if j == arm {
                    upper
                } else if j == fore || j == hand {
                    lower
                } else {
                    Quat::IDENTITY
                }
        };
        // The hand goes on from the forearm, bent as far as wrists bend.
        let way: Vec<Vec3> = (0..n)
            .map(|f| {
                let (a, b) = (q(f, fore) * out, q(f, hand) * out);
                let over = a.angle_between(b) - 1.2;
                if over > 0.0 { Quat::from_axis_angle(b.cross(a).normalize_or(Vec3::Y), over) * b } else { b }
            })
            .collect();
        // The palm of an arm that is neither turned in nor out looks along the axis its elbow bends around.
        let zero: Vec<Vec3> = (0..n)
            .map(|f| {
                let (u, d) = (q(f, arm) * out, q(f, fore) * out);
                let bend = u.cross(d) * out.x;
                let sure = ((bend.length() - 0.25) / 0.3).clamp(0.0, 1.0);
                let axis = (q(f, arm) * Vec3::NEG_Y).lerp(bend.normalize_or_zero(), sure).normalize_or(Vec3::NEG_Y);
                (axis - way[f] * axis.dot(way[f])).normalize_or(way[f].any_orthonormal_vector())
            })
            .collect();
        let roll = |f: usize, palm: Vec3| {
            let p = (palm - way[f] * palm.dot(way[f])).normalize_or_zero();
            (zero[f].cross(p).dot(way[f]) * out.x).atan2(zero[f].dot(p)).to_degrees()
        };
        let (low, high) = ROLL;
        // What is measured, less what jumps: the middle one of a third of a second.
        let raw: Vec<f32> = (0..n)
            .map(|f| {
                let x = roll(f, q(f, hand) * Vec3::NEG_Y);
                if (low - 30.0..high + 30.0).contains(&x) { x.clamp(low, high) } else { f32::NAN }
            })
            .collect();
        let wide = (mo.fps * 0.17) as usize;
        let calm: Vec<f32> = (0..n)
            .map(|f| {
                let mut v: Vec<f32> = raw[f.saturating_sub(wide)..(f + wide + 1).min(n)]
                    .iter()
                    .copied()
                    .filter(|x| !x.is_nan())
                    .collect();
                v.sort_by(f32::total_cmp);
                v.get(v.len() / 2).copied().unwrap_or(30.0)
            })
            .collect();
        let mut turn: Vec<f32> = (0..n)
            .map(|f| {
                let (mut to, mut much, mut most) = (Vec3::ZERO, 0.0f32, 0.0f32);
                for x in mo.near.get(f).into_iter().flatten().filter(|x| x.hand == side && !x.arm && x.weight > 0.01) {
                    to -= q(f, x.seen_from(head, hips, chest)) * x.way * x.weight;
                    most = most.max(x.weight);
                }
                let floor = mo.down.get(f).map_or(0.0, |l| crate::rest::palm(l, side));
                to = to * (1.0 - floor) + Vec3::NEG_Y * floor;
                much += most.max(floor);
                // A palm cannot look along its own fingers.
                let flat = (to - way[f] * to.dot(way[f])).length() / to.length().max(1e-6);
                let much = much * ((flat - 0.3) / 0.3).clamp(0.0, 1.0);
                let there = if much > 0.0 { roll(f, to) } else { 0.0 };
                // Out of reach of the forearm the nearer end of its range does; the back of the hand lies there as well as the palm.
                let there = if there < low - 40.0 || there > high + 40.0 { calm[f] } else { there.clamp(low, high) };
                calm[f] + (there - calm[f]) * much
            })
            .collect();
        for _ in 0..6 {
            let was = turn.clone();
            for f in 1..n.saturating_sub(1) {
                turn[f] = (was[f - 1] + was[f] * 2.0 + was[f + 1]) * 0.25;
            }
        }
        done.push((
            hand,
            (0..n)
                .map(|f| {
                    let palm = Quat::from_axis_angle(way[f], (turn[f] * out.x).to_radians()) * zero[f];
                    // From fingers along `out` and the palm down to where they are now.
                    (Quat::from_mat3(&glam::Mat3::from_cols(way[f] * out.x, -palm, (way[f] * out.x).cross(-palm)))
                        * lower.inverse())
                    .normalize()
                })
                .collect(),
        ));
    }
    for (hand, all) in done {
        for (f, q) in all.into_iter().enumerate() {
            mo.rotations[f][hand] = q.to_array();
        }
    }
}

/// How a clip moves its body, told for a body that faces +Z.
pub fn of(m: &Model, r: &Rig, c: &Clip, from: f32, to: f32, fps: f32) -> Motion {
    let rest = World::of(m, &m.rest());
    let turn = r.facing().inverse();
    let hips = r.roles["hips"];
    // Bones that only share a turn with their neighbours have a number in their name; the ones that matter do not.
    let roles: Vec<(String, usize)> = r
        .roles
        .iter()
        .filter(|(k, _)| !k.split('.').any(|x| x.parse::<u32>().is_ok()))
        .map(|(k, b)| (k.clone(), *b))
        .collect();
    let n = ((to - from) * fps).round() as usize + 1;
    let worlds: Vec<World> = (0..n).map(|f| World::of(m, &at(c, from + f as f32 / fps))).collect();
    let face = r.facing();
    let people: Vec<crate::near::Stand> = worlds
        .iter()
        .map(|w| crate::near::Stand { w, rest: &rest, r, face, k: r.hip_height, skull: crate::near::SKULL })
        .collect();
    // The ground is where the feet get to, not where the file has its zero.
    let feet: Vec<usize> = ["foot.l", "foot.r", "toe.l", "toe.r"].iter().filter_map(|x| r.get(x)).collect();
    let low = |w: &World| feet.iter().map(|b| w.at(*b).y).fold(f32::MAX, f32::min);
    let level: Vec<f32> = if feet.is_empty() {
        vec![r.floor; n]
    } else {
        worlds.iter().map(|w| low(w) - (low(&rest) - r.floor)).collect()
    };
    let ground = crate::rest::floor(r, &people, &level, fps);
    Motion {
        fps,
        hip_height: r.hip_height,
        reach: crate::motion::reach(r, &|b| rest.at(b)),
        rest: roles.iter().map(|x| (turn * (rest.at(x.1) - rest.at(hips))).to_array()).collect(),
        root: worlds
            .iter()
            .zip(&ground)
            .map(|(w, ground)| {
                let p = turn * w.at(hips);
                [p.x, w.at(hips).y - ground, p.z]
            })
            .collect(),
        rotations: worlds
            .iter()
            .map(|w| {
                let of = |i: usize| (turn * w.rot(i) * rest.rot(i).inverse() * turn.inverse()).normalize();
                // A neck bends along with the head it carries. Recordings are of little help there: some skeletons have two necks, some have one
                // that nobody measured, and then a bowed head slides back over the shoulders.
                let neck = r
                    .get("upperchest")
                    .or(r.get("chest"))
                    .zip(r.get("head"))
                    .map(|(c, h)| of(c).slerp(of(h), NECK).normalize());
                roles.iter().map(|x| neck.filter(|_| x.0 == "neck").unwrap_or_else(|| of(x.1)).to_array()).collect()
            })
            .collect(),
        contacts: standing(r, &worlds, &ground, fps),
        over: over(r, &people, &ground),
        near: crate::near::seen(m, r, &worlds, fps),
        down: crate::rest::seen(r, &people, &ground, fps),
        feelings: Vec::new(),
        roles: roles.into_iter().map(|x| x.0).collect(),
    }
}

/// How high both feet are over where they stand. A foot that never comes down has no such place.
fn over(r: &Rig, people: &[crate::near::Stand], ground: &[f32]) -> Vec<[f32; 2]> {
    let [left, right] = [0, 1].map(|side| {
        let high: Vec<f32> = people
            .iter()
            .zip(ground)
            .map(|(s, g)| crate::rest::foot(r, s, side).map_or(f32::INFINITY, |h| h - g / r.hip_height))
            .collect();
        let rest = high.iter().copied().fold(f32::INFINITY, f32::min);
        let stands = rest < 0.16;
        high.iter().map(|h| if stands { h - rest } else { f32::INFINITY }).collect::<Vec<f32>>()
    });
    left.into_iter().zip(right).map(|(l, r)| [l, r]).collect()
}

/// Which feet stand. Markers sit on shoes and slip, so a foot that rests a few centimetres over the ground still stands on it.
fn standing(r: &Rig, w: &[World], ground: &[f32], fps: f32) -> Vec<[bool; 2]> {
    let ball = |s: &str| r.get(&format!("toe.{s}")).or(r.get(&format!("foot.{s}")));
    let (Some(l), Some(right)) = (ball("l"), ball("r")) else { return Vec::new() };
    let rest = |b: usize| w.iter().zip(ground).map(|(w, g)| w.at(b).y - g).fold(f32::MAX, f32::min).max(0.0);
    let one = |b: usize, f: usize| {
        let (a, z) = (f.saturating_sub(2), (f + 2).min(w.len() - 1));
        let speed = w[z].at(b).distance(w[a].at(b)) * fps / (z - a).max(1) as f32;
        speed < 0.15 * r.hip_height
            && w[f].at(b).y - ground[f] - rest(b) < 0.03 * r.hip_height
            && rest(b) < 0.16 * r.hip_height
    };
    let mut sides = [l, right].map(|b| (0..w.len()).map(|f| one(b, f)).collect::<Vec<bool>>());
    // Nobody lifts a foot for a quarter of a second without going anywhere.
    for on in &mut sides {
        crate::feet::fill_gaps(on, true, (fps * 0.25) as usize);
    }
    (0..w.len()).map(|f| [sides[0][f], sides[1][f]]).collect()
}

/// A clip at any second.
pub fn at(c: &Clip, t: f32) -> Pose {
    let x = (t * c.fps).clamp(0.0, (c.frames.len() - 1) as f32);
    let (i, u) = (x.floor() as usize, x.fract());
    let (a, b) = (&c.frames[i], &c.frames[(i + 1).min(c.frames.len() - 1)]);
    let mut p = a.clone();
    for (x, y) in p.local.iter_mut().zip(&b.local) {
        let q = if x.r.dot(y.r) < 0.0 { -y.r } else { y.r };
        *x = Trs { t: x.t.lerp(y.t, u), r: x.r.slerp(q, u).normalize(), s: x.s.lerp(y.s, u) };
    }
    p
}

/// The head goes along with the chest as far as it has to and stays upright otherwise.
fn own_head(mo: &mut Motion) {
    let find = |x: &str| mo.roles.iter().position(|r| r == x);
    let (Some(chest), Some(head)) = (find("upperchest").or(find("chest")), find("head")) else { return };
    let neck = find("neck");
    for f in &mut mo.rotations {
        let c = Quat::from_array(f[chest]);
        let ahead = c * Vec3::Z;
        let upright = Quat::from_rotation_y(ahead.x.atan2(ahead.z));
        let own = upright.slerp(c, 0.3);
        f[head] = own.to_array();
        if let Some(n) = neck {
            f[n] = c.slerp(own, 0.5).to_array();
        }
    }
}

pub fn mirror(mo: &mut Motion) {
    let other = |r: &str| match r.rsplit_once('.') {
        Some((a, "l")) => format!("{a}.r"),
        Some((a, "r")) => format!("{a}.l"),
        _ => r.to_owned(),
    };
    let from: Vec<usize> =
        mo.roles.iter().enumerate().map(|(i, r)| mo.roles.iter().position(|x| *x == other(r)).unwrap_or(i)).collect();
    let flip = |q: [f32; 4]| [q[0], -q[1], -q[2], q[3]];
    mo.rest = from
        .iter()
        .map(|i| {
            let p = mo.rest[*i];
            [-p[0], p[1], p[2]]
        })
        .collect();
    for p in &mut mo.root {
        p[0] = -p[0];
    }
    for c in &mut mo.contacts {
        c.swap(0, 1);
    }
    for h in &mut mo.over {
        h.swap(0, 1);
    }
    for x in &mut mo.feelings {
        x.0 = match x.0.as_str() {
            "blinkLeft" => "blinkRight".to_owned(),
            "blinkRight" => "blinkLeft".to_owned(),
            _ => std::mem::take(&mut x.0),
        };
    }
    crate::near::mirror(&mut mo.near);
    crate::rest::mirror(&mut mo.down);
    for f in &mut mo.rotations {
        *f = from.iter().map(|i| flip(f[*i])).collect();
    }
}

/// The format of nearly all free recordings: a tree of joints, then one line of numbers for every frame.
pub fn from_bvh(text: &str) -> Res<Model> {
    let mut words = text.split_whitespace();
    let mut nodes: Vec<Node> = Vec::new();
    // Which joint and which of its six numbers every column is: 0-2 move, 3-5 turn.
    let mut columns: Vec<(usize, usize)> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut fresh: Option<usize> = None;
    fn number<'a>(w: &mut impl Iterator<Item = &'a str>) -> Res<f32> {
        let x = w.next().ok_or("the file ends in the middle")?;
        x.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("'{x}' where a number should be").into())
    }
    if words.next() != Some("HIERARCHY") {
        return Err("this is no BVH file: it does not begin with HIERARCHY".into());
    }
    loop {
        let w = words.next().ok_or("the file ends before its motion")?;
        match w {
            "ROOT" | "JOINT" | "End" => {
                let name = words.next().ok_or("a joint without a name")?;
                let parent = open.last().copied();
                if w != "ROOT" && parent.is_none() {
                    return Err(format!("the joint '{name}' hangs on nothing").into());
                }
                if nodes.len() > 4000 {
                    return Err("more joints than any body has".into());
                }
                // Some programs put the name of the actor before the name of the joint.
                let name = if w == "End" {
                    format!("{}_end", nodes[parent.unwrap_or(0)].name)
                } else {
                    name.rsplit(':').next().unwrap_or(name).to_owned()
                };
                nodes.push(Node { name, parent, rest: Trs { t: Vec3::ZERO, r: Quat::IDENTITY, s: Vec3::ONE } });
                fresh = Some(nodes.len() - 1);
            }
            "{" => open.push(fresh.take().ok_or("a bracket without a joint")?),
            "}" => {
                open.pop().ok_or("one bracket too many")?;
            }
            "OFFSET" => {
                let v = Vec3::new(number(&mut words)?, number(&mut words)?, number(&mut words)?);
                let i = *open.last().ok_or("an offset without a joint")?;
                nodes[i].rest.t = v;
            }
            "CHANNELS" => {
                let i = *open.last().ok_or("channels without a joint")?;
                for _ in 0..number(&mut words)? as usize {
                    let c = words.next().ok_or("the file ends in the middle")?;
                    let k = ["Xposition", "Yposition", "Zposition", "Xrotation", "Yrotation", "Zrotation"]
                        .iter()
                        .position(|x| x.eq_ignore_ascii_case(c))
                        .ok_or_else(|| format!("an unknown channel '{c}'"))?;
                    columns.push((i, k));
                }
            }
            "MOTION" => break,
            x => return Err(format!("'{x}' where a joint should be").into()),
        }
    }
    let mut after = |label: &str| -> Res<f32> {
        for w in words.by_ref().take(3) {
            if let Ok(v) = w.trim_end_matches(':').parse::<f32>() {
                return Ok(v);
            }
        }
        Err(format!("no number after {label}").into())
    };
    let count = after("Frames:")? as usize;
    let step = after("Frame Time:")?;
    if count == 0 || !(1e-4..=1.0).contains(&step) || columns.is_empty() {
        return Err("there is no motion in it".into());
    }
    if count.saturating_mul(nodes.len()) > 4_000_000 {
        return Err("this recording is too long to be read at once".into());
    }
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    let mut bones = vec![true; nodes.len()];
    // Some programs write with z up. The way from the pelvis to the head tells it; a node that is no bone sets the body upright.
    let to_head = nodes
        .iter()
        .rposition(|n| n.name.to_lowercase().ends_with("head"))
        .map(|i| {
            let (mut v, mut k) = (Vec3::ZERO, i);
            while let Some(p) = nodes[k].parent {
                v += nodes[k].rest.t;
                k = p;
            }
            v
        })
        .unwrap_or(Vec3::Y);
    if to_head.z > 2.0 * to_head.y.abs().max(to_head.x.abs()) {
        let up = nodes.len();
        for n in nodes.iter_mut().filter(|n| n.parent.is_none()) {
            n.parent = Some(up);
        }
        nodes.push(Node {
            name: "upright".into(),
            parent: None,
            rest: Trs { t: Vec3::ZERO, r: Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2), s: Vec3::ONE },
        });
        order.insert(0, up);
        bones.push(false);
    }
    let mut m = Model {
        nodes,
        order,
        is_bone: bones,
        meshes: Vec::new(),
        apart: Vec::new(),
        textures: Vec::new(),
        clips: Vec::new(),
        looks: Vec::new(),
        room: Vec::new(),
        follows: Vec::new(),
        eyes: None,
        feelings: Vec::new(),
    };
    let mut frames = Vec::with_capacity(count);
    for f in 0..count {
        let mut p = m.rest();
        let mut turned = vec![false; m.nodes.len()];
        for (i, k) in &columns {
            let v = number(&mut words).map_err(|e| format!("frame {f}: {e}"))?;
            if *k < 3 {
                p.local[*i].t[*k] = v;
                continue;
            }
            if !turned[*i] {
                p.local[*i].r = Quat::IDENTITY;
                turned[*i] = true;
            }
            // The first turn named is the outermost one.
            p.local[*i].r =
                (p.local[*i].r * Quat::from_axis_angle([Vec3::X, Vec3::Y, Vec3::Z][k - 3], v.to_radians())).normalize();
        }
        frames.push(p);
    }
    m.clips.push(Clip::new("recording", 1.0 / step, frames));
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Many people were recorded at rest with legs apart or bent knees, and were taken for shorter than they are: the pelvis of a body that played them went
    /// too high and the standing feet hung over the ground by a hand.
    #[test]
    fn who_stands_in_a_recording_stands_on_every_body() {
        let (m, r) = crate::demo::body("man");
        let rest = World::of(&m, &m.rest());
        for name in ["worried", "crying", "grieving", "hurrying", "trudging", "staggering"] {
            let p = Model::inside(crate::people::find(name).unwrap().glb).unwrap();
            let (pr, c) = (Rig::detect(&p).unwrap(), &p.clips[0]);
            let mo = of(&p, &pr, c, 0.0, (c.frames.len() - 1) as f32 / c.fps, 30.0);
            let back = crate::motion::apply(&m, &r, &mo, "back").unwrap();
            let mut high: Vec<f32> = Vec::new();
            for (pose, on) in back.frames.iter().zip(&mo.contacts) {
                let w = World::of(&m, pose);
                for (_, foot) in on.iter().zip(["foot.l", "foot.r"].map(|x| r.roles[x])).filter(|x| *x.0) {
                    high.push((w.at(foot).y - rest.at(foot).y) / r.hip_height);
                }
            }
            high.sort_by(f32::total_cmp);
            let usual = high[high.len() / 2];
            assert!(
                usual.abs() < 0.025,
                "{name}: a standing foot is {usual:.3} of the height of the pelvis over the ground"
            );
        }
    }

    /// Everything that is said of the left foot is said of the right one.
    #[test]
    fn a_mirrored_recording_has_its_feet_the_other_way_round() {
        let m = Model::inside(crate::people::find("limping").unwrap().glb).unwrap();
        let (r, c) = (Rig::detect(&m).unwrap(), &m.clips[0]);
        let mo = of(&m, &r, c, 0.0, 2.0, 30.0);
        let mut other = of(&m, &r, c, 0.0, 2.0, 30.0);
        mirror(&mut other);
        assert!(mo.over.iter().any(|x| (x[0] - x[1]).abs() > 0.03));
        for (a, b) in mo.over.iter().zip(&other.over) {
            assert_eq!([a[1], a[0]], *b);
        }
        for (a, b) in mo.contacts.iter().zip(&other.contacts) {
            assert_eq!([a[1], a[0]], *b);
        }
    }

    /// The smallest body with a head, the way from the pelvis to it along the axis named.
    #[test]
    fn a_recording_with_z_up_stands() {
        for (far, up) in [("0 50 0", false), ("0 0 50", true)] {
            let m = from_bvh(&format!("HIERARCHY ROOT Hips {{ OFFSET 0 0 0 CHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation JOINT Head {{ OFFSET {far} CHANNELS 3 Zrotation Xrotation Yrotation End Site {{ OFFSET 0 1 0 }} }} }} MOTION Frames: 1 Frame Time: 0.0333 0 0 0 0 0 0 0 0 0")).unwrap();
            let w = World::of(&m, &m.clips[0].frames[0]);
            assert!((w.at(1) - w.at(0) - Vec3::Y * 50.0).length() < 1e-3, "{:?}", w.at(1));
            assert_eq!(m.nodes.iter().any(|n| n.name == "upright"), up);
        }
    }

    /// A wave with a bow and a step to the side.
    fn acted(m: &Model, r: &Rig) -> Clip {
        Clip::new(
            "acted",
            60.0,
            (0..61)
                .map(|f| {
                    let u = (f as f32 / 60.0 * std::f32::consts::PI).sin();
                    let mut p = m.rest();
                    p.local[r.roles["hips"]].t += Vec3::new(0.2, -0.03, 0.1) * u;
                    for (role, q) in [
                        ("arm.l", Quat::from_rotation_z(-1.1 * u)),
                        ("forearm.l", Quat::from_rotation_y(-1.4 * u)),
                        ("arm.r", Quat::from_rotation_z(0.9 * u)),
                        ("spine", Quat::from_rotation_x(0.5 * u)),
                        ("head", Quat::from_rotation_y(0.6 * u)),
                    ] {
                        let b = r.roles[role];
                        p.local[b].r = (p.local[b].r * q).normalize();
                    }
                    p
                })
                .collect(),
        )
    }

    /// The room of these recordings is not level: the walking lost its first four steps, for they were four centimetres over the lowest one.
    #[test]
    fn who_walks_has_a_foot_on_the_ground() {
        for name in ["walking", "trudging", "swaying"] {
            let m = Model::inside(crate::people::find(name).unwrap().glb).unwrap();
            let r = Rig::detect(&m).unwrap();
            let c = &m.clips[0];
            let mo = of(&m, &r, c, 0.0, (c.frames.len() - 1) as f32 / c.fps, 30.0);
            let air: Vec<bool> = mo.contacts.iter().map(|x| !x[0] && !x[1]).collect();
            let longest = crate::feet::runs(&air, 0).iter().map(|x| x.1 - x.0 + 1).max().unwrap_or(0);
            assert!(longest <= 8, "{name}: nobody stands for {longest} frames of 30 a second");
        }
    }

    #[test]
    fn a_clip_taken_off_a_body_and_put_back_is_the_same() {
        let (m, r) = crate::demo::body("person");
        let c = acted(&m, &r);
        let mo = of(&m, &r, &c, 0.0, 1.0, 30.0);
        let back = crate::motion::apply(&m, &r, &mo, "back").unwrap();
        assert_eq!(back.frames.len(), 31);
        let mut far = 0.0f32;
        for f in 0..31 {
            let (a, b) = (World::of(&m, &c.frames[f * 2]), World::of(&m, &back.frames[f]));
            for x in ["head", "hand.l", "hand.r", "foot.l", "forearm.r", "chest"] {
                let b_ = r.roles[x];
                far = far.max((a.at(b_) - a.at(r.roles["hips"])).distance(b.at(b_) - b.at(r.roles["hips"])));
            }
            far = far.max(
                ((a.at(r.roles["hips"]) - World::of(&m, &c.frames[0]).at(r.roles["hips"]))
                    - (b.at(r.roles["hips"]) - World::of(&m, &back.frames[0]).at(r.roles["hips"])))
                .length(),
            );
        }
        assert!(far < 0.004, "something is {:.1} cm away from where it was", far * 100.0);
    }

    #[test]
    fn a_bvh_file_becomes_the_same_motion() {
        // The skeleton of the demo person written as BVH, in centimetres and with the usual order of turns.
        let (m, r) = crate::demo::body("person");
        let c = acted(&m, &r);
        let rest = World::of(&m, &m.rest());
        let keep: Vec<usize> = m
            .order
            .iter()
            .copied()
            .filter(|i| r.roles.iter().any(|(k, b)| b == i && !k.contains(|c: char| c.is_ascii_digit())))
            .collect();
        let up = |i: usize| m.up(i).skip(1).find(|p| keep.contains(p));
        let name = |i: usize| m.nodes[i].name.clone();
        let mut head = String::from("HIERARCHY\n");
        let mut columns = Vec::new();
        fn joint(
            i: usize,
            up: &dyn Fn(usize) -> Option<usize>,
            keep: &[usize],
            rest: &World,
            name: &dyn Fn(usize) -> String,
            out: &mut String,
            columns: &mut Vec<usize>,
        ) {
            let v = up(i).map_or(Vec3::ZERO, |p| (rest.at(i) - rest.at(p)) * 100.0);
            let (word, channels) = if up(i).is_none() {
                ("ROOT", "CHANNELS 6 Xposition Yposition Zposition Zrotation Xrotation Yrotation")
            } else {
                ("JOINT", "CHANNELS 3 Zrotation Xrotation Yrotation")
            };
            *out += &format!("{word} {}\n{{\nOFFSET {} {} {}\n{channels}\n", name(i), v.x, v.y, v.z);
            columns.push(i);
            let below: Vec<usize> = keep.iter().copied().filter(|k| up(*k) == Some(i)).collect();
            for k in &below {
                joint(*k, up, keep, rest, name, out, columns);
            }
            if below.is_empty() {
                *out += "End Site\n{\nOFFSET 0 5 0\n}\n";
            }
            *out += "}\n";
        }
        joint(r.roles["hips"], &up, &keep, &rest, &name, &mut head, &mut columns);
        head += &format!("MOTION\nFrames: {}\nFrame Time: {}\n", c.frames.len(), 1.0 / c.fps);
        for p in &c.frames {
            let w = World::of(&m, p);
            let whole = |i: usize| w.rot(i) * rest.rot(i).inverse();
            for i in &columns {
                if up(*i).is_none() {
                    let h = w.at(*i) * 100.0;
                    head += &format!("{} {} {} ", h.x, h.y, h.z);
                }
                let q = up(*i).map_or(whole(*i), |p| whole(p).inverse() * whole(*i));
                let (z, x, y) = q.to_euler(glam::EulerRot::ZXY);
                head += &format!("{} {} {} ", z.to_degrees(), x.to_degrees(), y.to_degrees());
            }
            head += "\n";
        }
        let b = from_bvh(&head).unwrap();
        let q = Rig::detect(&b).unwrap();
        let mo = of(&b, &q, &b.clips[0], 0.0, 1.0, 30.0);
        let back = crate::motion::apply(&m, &r, &mo, "back").unwrap();
        let mut far = 0.0f32;
        for f in 0..31 {
            let (a, b) = (World::of(&m, &c.frames[f * 2]), World::of(&m, &back.frames[f]));
            for x in ["head", "hand.l", "hand.r", "foot.l", "forearm.r"] {
                let i = r.roles[x];
                far = far.max((a.at(i) - a.at(r.roles["hips"])).distance(b.at(i) - b.at(r.roles["hips"])));
            }
        }
        assert!(far < 0.02, "something is {:.1} cm away from where it was", far * 100.0);
        for bad in [
            "",
            "HIERARCHY",
            "HIERARCHY ROOT a { OFFSET 0 0",
            "HIERARCHY ROOT a { OFFSET 0 0 0 CHANNELS 1 Xrotation } MOTION Frames: 2 Frame Time: 0.03 1",
        ] {
            assert!(from_bvh(bad).is_err(), "{bad}");
        }
    }

    /// A file that begins with its T-pose began the clip with it, for one frame (#11).
    #[test]
    fn a_rest_pose_before_the_recording_is_left_out() {
        let (m, r) = crate::demo::body("person");
        let mut moved = m.rest();
        for side in ["l", "r"] {
            moved.local[r.roles[&format!("arm.{side}")]].r *=
                Quat::from_rotation_z(if side == "l" { -1.2 } else { 1.2 });
        }
        let mut c = Clip::new("dance", 30.0, vec![moved; 30]);
        assert!(!begins_at_rest(&m, &c));
        c.frames[0] = m.rest();
        assert!(begins_at_rest(&m, &c));
        // Somebody who begins in a T-pose and goes on from there is no such file.
        c.frames[1] = m.rest();
        assert!(!begins_at_rest(&m, &c));
    }

    /// Boxing was taken for a tremble because it is quick, and lost a quarter of its speed. Of a recording with 15 pictures in a second every other frame is
    /// made up in between, and its tremble takes two frames.
    #[test]
    fn a_tremble_is_smoothed_and_a_quick_swing_is_not() {
        let w = Recording::whole("people:walking");
        let real = read(&w, 30.0).unwrap();
        let [swings, shakes] = ["arm.l", "arm.r"].map(|x| real.roles.iter().position(|r| r == x).unwrap());
        for next in [1, 2] {
            let mut mo = real.clone();
            for (f, r) in mo.rotations.iter_mut().enumerate() {
                r[swings] = Quat::from_rotation_x((f as f32 * 0.6 / next as f32).sin()).to_array();
                let side = [0.05, -0.05].map(|x| x * next as f32);
                let way = if next == 1 { side[f % 2] } else { [side[0], 0.0, side[1], 0.0][f % 4] };
                r[shakes] = Quat::from_rotation_x(way).to_array();
            }
            let wide = |mo: &Motion, j: usize| {
                let turn = |f: usize| {
                    Quat::from_array(mo.rotations[f][j]).angle_between(Quat::from_array(mo.rotations[f + 1][j]))
                };
                (8..25).map(turn).fold(0.0, f32::max)
            };
            // Of the other joints the walk stays: a whole recording has as many pictures.
            if next == 2 {
                let whole = mo.rotations.clone();
                for (f, r) in mo.rotations.iter_mut().enumerate().filter(|x| x.0 % 2 == 1 && x.0 + 1 < whole.len()) {
                    for (j, q) in r.iter_mut().enumerate() {
                        let [a, b] = [f - 1, f + 1].map(|f| Quat::from_array(whole[f][j]));
                        *q = a.slerp(if a.dot(b) < 0.0 { -b } else { b }, 0.5).to_array();
                    }
                }
            }
            assert_eq!(doubled(&mo), next == 2);
            let was = [swings, shakes].map(|j| wide(&mo, j));
            steady(&mut mo, next);
            let now = [swings, shakes].map(|j| wide(&mo, j));
            assert!(now[0] > 0.98 * was[0], "the swing, {next}: {was:?} -> {now:?}");
            assert!(now[1] < 0.4 * was[1], "the tremble, {next}: {was:?} -> {now:?}");
        }
    }

    /// Cleaned of its tremble no recorded person shakes, pelvis, head or hands. Told by what the check would say of the bare motion.
    #[test]
    fn nobody_shakes_who_was_recorded() {
        let (m, r) = crate::demo::body("man");
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/people");
        let files = std::fs::read_dir(dir).unwrap().map(|x| x.unwrap().path().to_string_lossy().into_owned());
        let all = files.filter(|x| x.ends_with(".glb"));
        let mut bad = Vec::new();
        for file in all.chain(crate::people::PIECES.iter().map(|p| format!("people:{}", p.name))) {
            let c = crate::motion::apply(&m, &r, &read(&Recording::whole(&file), 30.0).unwrap(), "clip").unwrap();
            let w: Vec<World> = c.frames.iter().map(|p| World::of(&m, p)).collect();
            for part in ["hips", "head", "hand.l", "hand.r"] {
                let at: Vec<Vec3> = w.iter().map(|w| w.at(r.roles[part])).collect();
                let n = crate::check::shaking(&at, c.fps, r.height).0.iter().filter(|x| **x).count();
                // A landing or a fall may jolt once.
                if n * 20 > at.len() {
                    bad.push(format!("{file}: {part} in {n} frames of {}", at.len()));
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}

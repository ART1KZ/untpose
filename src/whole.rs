//! One calculation for the whole motion. Keys, standing feet, the ground, flight, balance, a second hand on a handle
//! and bodies that must not pass through themselves are weighed together over all frames, so no wish undoes another.
use crate::{
    air, balance,
    band::Band,
    feet,
    field::{Deep, Fields, Near, Placed, Way, bit},
    hand::Hand,
    joint::{self, Range},
    limb::World,
    model::{Clip, Model, Pose},
    prop::Prop,
    rest,
    rig::Rig,
    room::Ground,
    solve::Key,
    touch::{self, Body, Kind},
};
use glam::{Mat3, Quat, Vec3};
use rayon::prelude::*;
use std::collections::HashMap;

/// Between two frames the body is looked at this many times, so nothing slips through unseen.
const FINE: usize = 3;

pub struct Point {
    pub frame: usize,
    pub bone: usize,
    pub at: Vec3,
    pub to: Vec3,
    pub weight: f32,
    /** So far from the place it may be without being pulled. */
    pub slack: f32,
    pub name: String,
}
pub struct Axis {
    pub frame: usize,
    pub bone: usize,
    pub at: Vec3,
    pub to: Vec3,
    pub weight: f32,
}
/// A foot that stands: the ball stays on its spot, the heel is down unless it was raised on purpose.
pub struct Stand {
    pub foot: usize,
    pub from: usize,
    pub to: usize,
    pub spot: Vec3,
}
/// A foot that lies on a wall, and which way its sole looks away from it.
#[derive(Clone)]
pub struct Wall {
    pub foot: usize,
    pub from: usize,
    pub to: usize,
    pub away: Vec3,
}
/// The other hand on a handle: a point and an axis of the hand lie on a point and the axis of the thing.
#[derive(Clone)]
pub struct Second {
    hand: usize,
    at: Vec3,
    axis: Vec3,
    thing: usize,
    down: Vec3,
}

/// A place in the room, or one that hangs on a bone.
pub type Seen = (Option<usize>, Vec3);

/// What the motion has to do. Everything it leaves open stays as the source moves.
#[derive(Default)]
pub struct Plan {
    pub points: Vec<Point>,
    pub axes: Vec<Axis>,
    /** How high a standing heel is raised by the keys that speak of the foot: frame and height, left and right. */
    pub heels: [Vec<(usize, f32)>; 2],
    /** An arm that hangs swings: the hand, and in every frame how far it is from where it would come to rest. */
    pub sway: Vec<(usize, Vec<Vec3>)>,
    /** Frame, what the eyes come from and what they go to, how far on the way, how firmly. */
    pub looks: Vec<(usize, [Seen; 2], f32, f32)>,
    pub stands: Vec<Stand>,
    /** A foot against a wall: it carries the body as one on the ground does. */
    pub walls: Vec<Wall>,
    /// Hands that lie on the own body, from one frame to another.
    pub lays: Vec<(usize, usize, crate::places::Lay)>,
    pub second: Option<Second>,
    /// Where a held thing points between two keys that say it, within a cone: the source knows nothing of a sword in the hand.
    pub blades: Vec<(usize, usize, Vec3)>,
    /// On which side of the trunk and the head the arms of a recorded person are: frame, bone, bone of the other part, the way out seen from there.
    pub sides: Vec<(usize, usize, usize, Vec3)>,
    /// What of a recorded person lies on the ground besides the feet, by frame.
    pub rests: Vec<Vec<rest::Lies>>,
    /// The frames are separate poses, not a motion.
    pub apart: bool,
    /// Seconds of the clip before the part somebody will see, and how long that part is; notes speak about it only.
    pub before: f32,
    pub shown: Option<f32>,
    /// Hands that this body cannot bring where the keys want them: name, frame, how far they stay away.
    pub short: Vec<(String, usize, f32)>,
    /// A hand or a foot and a frame somebody wants to know about: every round says where it is and what pushes it.
    pub why: Option<(usize, usize)>,
}

impl Plan {
    /// What a key says about a hand or a foot comes before where the recorded person had it on the ground.
    pub fn rests_give_way(&mut self, m: &Model, near: usize) {
        let told: Vec<(usize, usize, usize)> = self
            .points
            .iter()
            .filter(|p| !p.name.is_empty())
            .map(|p| (p.bone, p.frame, p.frame))
            .chain(self.lays.iter().map(|l| (l.2.hand, l.0, l.1)))
            .collect();
        for (f, l) in self.rests.iter_mut().enumerate() {
            l.retain(|x| {
                !told.iter().any(|(b, from, to)| {
                    f + near >= *from && f <= to + near && chain_up(m, *b).take(3).any(|k| k == x.bone)
                })
            });
        }
    }
    /// Without a net nobody knows how a foot gets from one key to the next: it stands, comes off with the heel first, goes in an arc over what lies in between
    /// and is set down. When both feet have to go, the one that is behind goes first. A foot that is up in one of the two keys kicks or is held there on purpose.
    pub fn step(&mut self, keys: &[Key], marks: &[usize], fps: f32, k: f32, flies: &[bool]) {
        let mut more = Vec::new();
        for (x, w) in keys.windows(2).zip(marks.windows(2)) {
            let (a, b) = (w[0], w[1]);
            let stands = |name: &str| {
                x.iter().all(|k| if name == "foot.l" { k.foot_l } else { k.foot_r }.is_some_and(|f| f.stands()))
            };
            if b - a < 4 || flies.get(a..=b).is_none_or(|x| x.iter().any(|x| *x)) {
                continue;
            }
            // Ball and heel of a foot in a key.
            let foot = |f: usize, name: &str| {
                let i = self.points.iter().position(|p| p.frame == f && p.name == name)?;
                Some((
                    &self.points[i],
                    self.points.get(i + 1).filter(|p| p.frame == f && p.bone == self.points[i].bone)?,
                ))
            };
            let mut go: Vec<(&Point, &Point, Vec3, Vec3)> = ["foot.l", "foot.r"]
                .iter()
                .filter(|n| stands(n))
                .filter_map(|n| {
                    let ((p, h), (q, g)) = (foot(a, n)?, foot(b, n)?);
                    (p.to.distance(q.to) > 0.06 * k).then_some((p, h, q.to, g.to))
                })
                .collect();
            let pelvis = |f: usize| self.points.iter().find(|p| p.frame == f && p.name == "hips").map(|p| p.to);
            let way = pelvis(a).zip(pelvis(b)).map_or(Vec3::ZERO, |(p, q)| (q - p).with_y(0.0));
            go.sort_by(|x, y| x.0.to.dot(way).total_cmp(&y.0.to.dot(way)));
            let both = go.len() > 1;
            for (i, (ball, heel, ball_to, heel_to)) in go.into_iter().enumerate() {
                let far = (ball_to - ball.to).with_y(0.0).length() / k;
                let (from, to) = match (both, i) {
                    (false, _) => (0.06, 0.94),
                    (true, 0) => (0.02, 0.52),
                    _ => (0.48, 0.98),
                };
                let (from, to) = (a as f32 + (b - a) as f32 * from, a as f32 + (b - a) as f32 * to);
                // A step takes as long as a step does, whatever time there is.
                let long = (to - from).min((0.4 + 0.4 * far) * fps);
                let from = (from + to - long) * 0.5;
                let lift = (0.05 + 0.08 * far.min(1.0)) * k;
                let sole = heel.to.with_y(0.0).distance(ball.to.with_y(0.0));
                for f in a + 1..b {
                    let u = ((f as f32 - from) / long).clamp(0.0, 1.0);
                    let s = u * u * (3.0 - 2.0 * u);
                    // Up before it goes over an edge, and down only behind it.
                    let rise = ball_to.y - ball.to.y;
                    let h = if rise > 0.0 { (s * 2.0).min(1.0) } else { ((s - 0.5) * 2.0).max(0.0) };
                    let y = ball.to.y + rise * h * h * (3.0 - 2.0 * h) + lift * (std::f32::consts::PI * u).sin();
                    let at = ball.to.lerp(ball_to, s).with_y(y);
                    // The heel comes off first and is set down first when the step goes forward.
                    let tilt = if u <= 0.0 || u >= 1.0 {
                        0.0
                    } else {
                        0.5 * (std::f32::consts::PI * (u * 1.6).min(1.0)).sin()
                            - 0.15 * (std::f32::consts::PI * ((u - 0.6) / 0.4).clamp(0.0, 1.0)).sin()
                    };
                    let back = (heel.to - ball.to).lerp(heel_to - ball_to, s);
                    let stands = u <= 0.0 || u >= 1.0;
                    more.push(Point {
                        frame: f,
                        bone: ball.bone,
                        at: ball.at,
                        to: at,
                        weight: if stands { 30.0 } else { 14.0 },
                        slack: 0.0,
                        name: String::new(),
                    });
                    more.push(Point {
                        frame: f,
                        bone: heel.bone,
                        at: heel.at,
                        to: at + back + Vec3::Y * sole * tilt,
                        weight: if stands { 15.0 } else { 7.0 },
                        slack: 0.0,
                        name: String::new(),
                    });
                }
            }
        }
        self.points.extend(more);
    }

    /// Takes the pelvis of a recorded person where the keys want it and bends the legs under it, with the feet where they were. Who is set down on a bench
    /// bends the knees from the start then; left to the calculation, which likes the straight legs of the recording, the body tips over like a plank.
    pub fn set_down(&self, m: &Model, r: &Rig, c: &mut Clip, marks: &[usize]) {
        let hips = r.roles["hips"];
        let at: Vec<Vec3> = c.frames.iter().map(|p| World::of(m, p).at(hips)).collect();
        let told: Vec<(usize, Vec3)> = self
            .points
            .iter()
            .filter(|p| p.bone == hips && p.name == "hips")
            .map(|p| (p.frame, p.to - at[p.frame]))
            .collect();
        if told.iter().all(|x| x.1.length() < 0.04 * r.hip_height) {
            return;
        }
        let smooth = |u: f32| {
            let u = u.clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        let fade = |x: &(usize, Vec3), f: usize| x.1 * (1.0 - smooth(x.0.abs_diff(f) as f32 / (0.33 * c.fps)));
        let next = |f: usize| marks.iter().find(|k| **k > f).copied();
        let off: Vec<Vec3> = (0..c.frames.len())
            .map(|f| match (told.iter().rev().find(|x| x.0 <= f), told.iter().find(|x| x.0 > f)) {
                (Some(a), Some(b)) if next(a.0) == Some(b.0) => {
                    a.1.lerp(b.1, smooth((f - a.0) as f32 / (b.0 - a.0) as f32))
                }
                (a, b) => a.map_or(Vec3::ZERO, |x| fade(x, f)) + b.map_or(Vec3::ZERO, |x| fade(x, f)),
            })
            .collect();
        let legs: Vec<[usize; 3]> = feet::soles(m, r).iter().map(|s| s.limb).collect();
        c.frames.par_iter_mut().zip(off).for_each(|(p, d)| {
            if d.length() < 1e-5 {
                return;
            }
            let w = World::of(m, p);
            let up = m.nodes[hips].parent.map_or(glam::Mat4::IDENTITY, |k| w.m[k]);
            p.local[hips].t = up.inverse().transform_point3(w.at(hips) + d);
            for l in &legs {
                crate::limb::reach(m, r, p, *l, w.at(l[2]), w.rot(l[2]));
            }
        });
    }

    /// Over a recorded person a key is a difference. Between two keys in a row that speak of the same part the difference goes on, from the one to the other;
    /// else somebody who was set down on a bench stands up again between the two keys that say so.
    pub fn goes_on(&mut self, m: &Model, c: &Clip, marks: &[usize], r: &Rig) {
        let worlds: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
        let (mut points, mut axes) = (Vec::new(), Vec::new());
        for w in marks.windows(2) {
            let (a, b) = (w[0], w[1]);
            let ease = |f: usize| {
                let u = (f - a) as f32 / (b - a) as f32;
                u * u * (3.0 - 2.0 * u)
            };
            for (role, weight) in [("hips", 12.0), ("hand.l", 10.0), ("hand.r", 10.0), ("head", 6.0)] {
                let Some(bone) = r.get(role) else { continue };
                let at = |f: usize| {
                    self.points
                        .iter()
                        .find(|p| p.frame == f && p.bone == bone && p.name == role)
                        .map(|p| p.to - worlds[f].at(bone))
                };
                let (Some(x), Some(y)) = (at(a), at(b)) else { continue };
                // The same place in both keeps it there already.
                if self.points.iter().any(|p| p.frame == a + 1 && p.bone == bone) {
                    continue;
                }
                points.extend((a + 1..b).map(|f| Point {
                    frame: f,
                    bone,
                    at: Vec3::ZERO,
                    to: worlds[f].at(bone) + x.lerp(y, ease(f)),
                    weight,
                    slack: 0.0,
                    name: String::new(),
                }));
            }
            for x in self
                .axes
                .iter()
                .filter(|x| x.frame == a && (Some(x.bone) == r.get("chest") || Some(x.bone) == r.get("hips")))
            {
                let Some(y) = self.axes.iter().find(|y| y.frame == b && y.bone == x.bone && y.at.distance(x.at) < 1e-3)
                else {
                    continue;
                };
                let off =
                    |x: &Axis| Quat::from_rotation_arc((worlds[x.frame].rot(x.bone) * x.at).normalize_or(x.to), x.to);
                let (p, q) = (off(x), off(y));
                axes.extend((a + 1..b).map(|f| Axis {
                    frame: f,
                    bone: x.bone,
                    at: x.at,
                    to: p.slerp(q, ease(f)) * (worlds[f].rot(x.bone) * x.at),
                    weight: 2.0,
                }));
            }
        }
        self.points.extend(points);
        self.axes.extend(axes);
    }

    /// The numbers of the keys are those of an average person. Where the arm of this body is shorter, the hand goes as far
    /// as it goes in that direction; the trunk does not bend double for a few centimetres nobody meant.
    pub fn within_reach(&mut self, m: &Model, r: &Rig, c: &Clip, body: &Body, fields: &Fields) {
        let (rest, unit) = (World::of(m, &m.rest()), r.height / 1.65);
        let limbs: Vec<[usize; 3]> = [
            ["arm.l", "forearm.l", "hand.l"],
            ["arm.r", "forearm.r", "hand.r"],
            ["thigh.l", "shin.l", "foot.l"],
            ["thigh.r", "shin.r", "foot.r"],
        ]
        .iter()
        .filter_map(|x| Some([r.get(x[0])?, r.get(x[1])?, r.get(x[2])?]))
        .collect();
        let hips: Vec<(usize, Vec3)> =
            self.points.iter().filter(|p| p.name == "hips").map(|p| (p.frame, p.to)).collect();
        // An arm may touch the other one, and what it holds is its own.
        let arms: u128 = body
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.kind == Kind::Prop
                    || limbs.iter().take(2).any(|l| {
                        l[0] != l[1]
                            && l.iter().any(|b| p.bones.contains(b))
                            && !p.name.contains("thigh")
                            && !p.name.contains("shin")
                            && !p.name.contains("foot")
                    })
            })
            .fold(0, |x, (k, _)| x | bit(k));
        let mut short = Vec::new();
        // A thing held with two hands has to be near enough for both.
        let blades: Vec<(usize, Vec3)> = self
            .axes
            .iter()
            .filter(|a| self.second.as_ref().is_some_and(|s| s.thing == a.bone))
            .map(|a| (a.frame, a.to))
            .collect();
        for p in &mut self.points {
            let Some((l, elbow)) = limbs.iter().find_map(|l| {
                (l[1] == p.bone)
                    .then_some((l, true))
                    .or((l[2] == p.bone && !p.name.starts_with("foot")).then_some((l, false)))
            }) else {
                continue;
            };
            if p.at != Vec3::ZERO {
                continue;
            }
            let w = World::of(m, &c.frames[p.frame]);
            let root =
                w.at(l[0]) + hips.iter().find(|h| h.0 == p.frame).map_or(Vec3::ZERO, |h| h.1 - w.at(r.roles["hips"]));
            let (upper, lower) = (rest.at(l[0]).distance(rest.at(l[1])), rest.at(l[1]).distance(rest.at(l[2])));
            let d = p.to - root;
            // An elbow or a knee only tells the side.
            if elbow {
                p.to = root + d.normalize_or(Vec3::NEG_Y) * upper;
                continue;
            }
            let most = (upper + lower) * 0.985 + 0.02 * unit;
            let mut to = root + d * (most / d.length()).min(1.0);
            if let (Some(s), Some(way)) = (&self.second, blades.iter().find(|b| b.0 == p.frame)) {
                if let Some(o) = limbs.iter().find(|x| x[2] == s.hand && x[2] != p.bone) {
                    let other = w.at(o[0]) + root - w.at(l[0]);
                    let far = (rest.at(o[0]).distance(rest.at(o[1])) + rest.at(o[1]).distance(rest.at(o[2]))) * 0.985
                        + 0.02 * unit;
                    let below = way.1 * s.down.y;
                    // Both spheres in turn: a few rounds end where both hands can be.
                    for _ in 0..8 {
                        let e = to + below - other;
                        to = other + e * (far / e.length()).min(1.0) - below;
                        let e = to - root;
                        to = root + e * (most / e.length()).min(1.0);
                    }
                }
            }
            // The place may be taken on this body, by a wider hip, a belly or a scabbard: the hand lies beside it then. Without
            // this the whole body would bend to let it in.
            let shift = root - w.at(l[0]);
            let placed = fields.place(&w);
            for _ in 0..12 {
                let Some(d) = placed.worst(to - shift, arms | fields.shells, |_| -0.004 * unit) else { break };
                if d.depth > 0.25 * unit {
                    break;
                }
                to += d.out * (d.depth + 0.028 * unit);
                let e = to - root;
                to = root + e * (most / e.length().max(1e-6)).min(1.0);
            }
            let miss = to.distance(p.to);
            if miss < 1e-4 * unit {
                continue;
            }
            if !p.name.is_empty() {
                short.push((p.name.clone(), p.frame, miss));
            }
            p.to = to;
        }
        self.short = short;
    }

    /// A foot that a key speaks about stands where the key says, every other one where the source puts it.
    /// Two keys with two places mean a step between them, whatever the source thinks.
    pub fn stand(&mut self, stands: Vec<(usize, usize, usize, Vec3)>, ground: &Ground, unit: f32) {
        for (foot, from, to, spot) in stands {
            let name = if foot == 0 { "foot.l" } else { "foot.r" };
            let mut told: Vec<(usize, Vec3)> = self
                .points
                .iter()
                .filter(|p| p.name == name && p.frame >= from && p.frame <= to)
                .map(|p| (p.frame, p.to))
                .collect();
            told.sort_by_key(|x| x.0);
            if told.is_empty() {
                self.stands.push(Stand { foot, from, to, spot });
                continue;
            }
            let up = |p: Vec3| p.y > ground.at(p) + 0.05 * unit;
            let same =
                |a: Vec3, b: Vec3| Vec3::new(a.x - b.x, 0.0, a.z - b.z).length() < 0.04 * unit && !up(a) && !up(b);
            let mut k = 0;
            while k < told.len() {
                let a = k;
                while k + 1 < told.len() && same(told[a].1, told[k + 1].1) {
                    k += 1;
                }
                let first = if a == 0 { from } else { told[a].0 };
                let last = if k + 1 == told.len() { to } else { told[k].0 };
                if !up(told[a].1) && last > first {
                    self.stands.push(Stand {
                        foot,
                        from: first,
                        to: last,
                        spot: told[a..=k].iter().map(|x| x.1).sum::<Vec3>() / (k + 1 - a) as f32,
                    });
                }
                k += 1;
            }
        }
    }
}

struct Joint {
    node: usize,
    stay: Mat3,
}

/// Skin of an arm or a leg that must stay out of everything else.
struct Limb {
    skin: Vec<Skin>,
    /** Where it begins. */
    root: usize,
}
struct Skin {
    bone: usize,
    at: Vec3,
    skip: u128,
    limits: usize,
    part: usize,
}

struct Body1 {
    joints: Vec<Joint>,
    chain: Vec<Vec<usize>>,
    hips: usize,
    limbs: Vec<Limb>,
    limits: Vec<Vec<f32>>,
    bends: Vec<([usize; 3], Vec3)>,
    ranges: Vec<Range>,
    sticks: Vec<Option<(usize, Vec3)>>,
    roots: Vec<usize>,
    /** Two legs that begin side by side: a part of each, the two hips, and whether both are thighs. */
    beside: Vec<((usize, usize), [usize; 2], bool)>,
    /** For every bone of an arm the last joint of the trunk above it. */
    shoulder: Vec<Option<usize>>,
    soles: Vec<feet::Sole>,
    unit: f32,
    ground: Ground,
    /** Skin of the trunk and the head, for what stands in the room. */
    trunk: Vec<(usize, Vec3)>,
}

fn stiff(role: &str) -> Option<[f32; 3]> {
    let base = role.split('.').next().unwrap_or(role);
    // About the hinge, along the bone, sideways: what a joint does not like is expensive.
    Some(match base {
        "hips" => [0.5; 3],
        "spine" | "chest" | "upperchest" => [0.45; 3],
        "neck" | "head" => [0.35; 3],
        "clavicle" => [2.0, 1.6, 1.6],
        "arm" => [0.15; 3],
        "forearm" => [0.12, 0.3, 3.0],
        "hand" => [0.3; 3],
        "thigh" => [0.25; 3],
        "shin" => [0.2, 2.5, 3.0],
        "foot" => [0.35; 3],
        "toe" => [0.8; 3],
        _ => return None,
    })
}

fn chain_up(m: &Model, i: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(i), |k| m.nodes[*k].parent)
}

impl Body1 {
    fn of(m: &Model, r: &Rig, b: &Body, fields: &Fields, lays: &[(usize, usize, crate::places::Lay)]) -> Body1 {
        let rest = m.rest();
        let w = World::of(m, &rest);
        let unit = r.height / 1.65;
        let mut weight: std::collections::BTreeMap<usize, ([f32; 3], Option<usize>)> = Default::default();
        for (role, &i) in &r.roles {
            if let Some(s) = stiff(role) {
                weight.insert(i, (s, None));
            }
        }
        for l in &r.legs {
            for (k, i) in l.bones.iter().enumerate() {
                weight.entry(*i).or_insert(([0.3; 3], None));
                if k == 1 {
                    if let Some(x) = weight.get_mut(i) {
                        x.1 = Some(l.bones[0]);
                    }
                }
            }
        }
        for s in ["l", "r"] {
            if let (Some(a), Some(f)) = (r.get(&format!("arm.{s}")), r.get(&format!("forearm.{s}"))) {
                if let Some(x) = weight.get_mut(&f) {
                    x.1 = Some(a);
                }
            }
        }
        let hips = r.roles["hips"];
        let order: Vec<usize> = m
            .order
            .iter()
            .copied()
            .filter(|i| {
                weight.contains_key(i) && {
                    let mut k = Some(*i);
                    while let Some(j) = k {
                        if j == hips {
                            break;
                        }
                        k = m.nodes[j].parent;
                    }
                    k.is_some()
                }
            })
            .collect();
        let joints: Vec<Joint> = order
            .iter()
            .map(|&i| {
                let (s, upper) = weight[&i];
                let parent = m.nodes[i].parent.map_or(Quat::IDENTITY, |p| w.rot(p));
                let stay = match upper.and_then(|u| Some((u, *r.hinge.get(&u)?))) {
                    Some((u, h)) => {
                        let along = (w.at(i) - w.at(u)).normalize_or(Vec3::Y);
                        let hinge = along.cross(w.rot(u) * h).normalize_or(along.any_orthonormal_vector());
                        let axes = Mat3::from_cols(
                            parent.inverse() * hinge,
                            parent.inverse() * along,
                            parent.inverse() * hinge.cross(along),
                        );
                        axes * Mat3::from_diagonal(Vec3::from(s) * Vec3::from(s)) * axes.transpose()
                    }
                    None => Mat3::from_diagonal(Vec3::from(s) * Vec3::from(s)),
                };
                Joint { node: i, stay }
            })
            .collect();
        let chain = (0..m.nodes.len())
            .map(|i| {
                let mut v = Vec::new();
                let mut k = Some(i);
                while let Some(j) = k {
                    if let Some(x) = joints.iter().position(|x| x.node == j) {
                        v.push(x);
                    }
                    k = m.nodes[j].parent;
                }
                v.reverse();
                v
            })
            .collect();

        let mut chains: Vec<Vec<usize>> = ["l", "r"]
            .iter()
            .filter_map(|s| {
                ["arm", "forearm", "hand"].iter().map(|x| r.get(&format!("{x}.{s}"))).collect::<Option<Vec<_>>>()
            })
            .collect();
        let arms = chains.len();
        chains.extend(r.legs.iter().map(|l| l.bones.clone()));
        let bends = chains
            .iter()
            .filter(|c| c.len() > 2)
            .filter_map(|c| Some(([c[0], c[1], c[2]], *r.hinge.get(&c[0])?)))
            .collect();
        let placed = fields.place(&w);
        let shape = b.shape(m, &rest);
        let part_of = |bone: usize| b.parts.iter().position(|p| p.bones.contains(&bone));
        let mut limits: Vec<Vec<f32>> = Vec::new();
        let limbs = chains
            .iter()
            .enumerate()
            .filter_map(|(ci, c)| {
                let mut own: Vec<usize> = Vec::new();
                for p in c.iter().filter_map(|x| part_of(*x)) {
                    if !own.contains(&p) {
                        own.push(p);
                    }
                }
                if own.is_empty() || c.len() < 2 {
                    return None;
                }
                // The thing in a hand belongs to the limb that holds it.
                let held = b.parts.iter().position(|p| {
                    p.kind == Kind::Prop && {
                        let mut k = Some(p.bones[0]);
                        while let Some(i) = k {
                            if c.contains(&i) {
                                break;
                            }
                            k = m.nodes[i].parent;
                        }
                        k.is_some()
                    }
                });
                // Legs live inside a skirt; only arms go around what hangs there.
                // A sleeve is part of the arm that wears it.
                let worn = fields.holders.iter().filter(|h| c.contains(&h.1)).fold(0u128, |x, h| x | bit(h.0));
                // A hand may close around the neck of a guitar; one that lies on its strings has to come over the top.
                let carried = b.parts.iter().enumerate().filter(|(_, p)| p.carried).fold(0u128, |x, (i, _)| x | bit(i));
                let mine: u128 = own.iter().fold(if ci < arms { worn } else { fields.shells }, |x, p| x | bit(*p));
                let (root, bend) = (w.at(c[0]), w.at(c[1]));
                let mut skin = Vec::new();
                for (k, p) in own.iter().copied().chain(held).enumerate() {
                    let prop = Some(p) == held;
                    let sewn = (0..b.parts.len()).filter(|q| b.sewn[p][*q]).fold(0u128, |s, q| s | bit(q));
                    // How deep is still a touch: flesh gives way, hair gives way more, steel does not. A skirt stands off further than at
                    // rest as soon as a leg bends, so a hand stays on top of it.
                    limits.push(
                        (0..b.parts.len())
                            .map(|q| {
                                unit * if fields.shells & bit(q) != 0 {
                                    if b.parts[q].kind == Kind::Hair { 0.02 } else { 0.004 }
                                } else if prop {
                                    0.003
                                } else if b.joined[p][q] {
                                    0.028
                                } else {
                                    0.006
                                } + if prop || fields.shells & bit(q) != 0 { 0.0 } else { b.gives(p, q) }
                            })
                            .collect(),
                    );
                    let cell = r.height * if ci < arms && k == 2 { 0.008 } else { 0.012 };
                    let mut seen = std::collections::HashSet::new();
                    for v in &b.parts[p].verts {
                        let x = shape[v.0 as usize][v.1 as usize];
                        // The first third next to the shoulder or hip always presses against the body.
                        if k == 0 && (x - root).dot(bend - root) < (bend - root).length_squared() * 0.38 {
                            continue;
                        }
                        let key = (x / cell).floor().as_ivec3();
                        if !seen.insert((key.x, key.y, key.z)) {
                            continue;
                        }
                        let mesh = &m.meshes[v.0 as usize];
                        let bone = mesh.skin.get(v.1 as usize).map_or(mesh.node, |s| {
                            s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(mesh.node, |x| x.0 as usize)
                        });
                        skin.push(Skin {
                            bone,
                            at: w.m[bone].inverse().transform_point3(x),
                            skip: fields.held_at_rest(
                                &placed,
                                x,
                                mine | sewn
                                    | if ci < arms
                                        && lays.iter().any(|l| l.2.around && b.parts[p].bones.contains(&l.2.hand))
                                    {
                                        carried
                                    } else {
                                        0
                                    },
                            ),
                            limits: limits.len() - 1,
                            part: p,
                        });
                    }
                }
                Some(Limb { skin, root: c[0] })
            })
            .collect();
        let mut ranges = joint::ranges(m, r);
        // A knee or an elbow closes until calf meets thigh: how far that is depends on how thick this body is.
        for c in chains.iter().filter(|c| c.len() > 2) {
            let (up, low) = (c[0], c[1]);
            let Some(h) = r.hinge.get(&up) else { continue };
            let (Some(pu), Some(pl)) = (part_of(up), part_of(low)) else { continue };
            let along = (w.at(low) - w.at(up)).normalize_or(Vec3::Y);
            let hinge = along.cross(w.rot(up) * *h).normalize_or(along.any_orthonormal_vector());
            let skin: Vec<Vec3> = b.parts[pl]
                .verts
                .iter()
                .step_by(3)
                .map(|v| shape[v.0 as usize][v.1 as usize] - w.at(low))
                .filter(|x| x.length() > 0.15 * unit)
                .collect();
            let shut = |deg: f32| {
                let q = Quat::from_axis_angle(hinge, -deg.to_radians());
                skin.iter()
                    .filter_map(|x| placed.deep(w.at(low) + q * *x, !bit(pu)))
                    .map(|d| d.depth)
                    .fold(0.0, f32::max)
            };
            // The hinge axis points either way; the right one takes the end of the limb away from where the joint sticks out.
            let end = w.at(c[2]) - w.at(low);
            let side = if (Quat::from_axis_angle(hinge, -1.0) * end).dot(w.rot(up) * *h) < 0.0 { 1.0 } else { -1.0 };
            let most =
                (18..=33).map(|k| k as f32 * 5.0).find(|a| shut(*a * side) > 0.024 * unit).unwrap_or(165.0) - 3.0;
            let dir = end.normalize_or(Vec3::Y);
            ranges.push(Range {
                roll: false,
                name: String::new(),
                bone: low,
                base: up,
                axis: w.rot(low).inverse() * dir,
                from: w.rot(up).inverse() * along,
                most: most.to_radians(),
                firm: joint::HARD,
            });
        }
        let across = Vec3::Y.cross(r.forward).normalize_or(Vec3::X);
        let mut beside: Vec<((usize, usize), [usize; 2], bool)> = Vec::new();
        for (x, y) in r
            .legs
            .iter()
            .flat_map(|x| r.legs.iter().map(move |y| (x, y)))
            .filter(|(x, y)| (w.at(x.bones[0]) - w.at(y.bones[0])).normalize_or_zero().dot(across).abs() > 0.8)
        {
            for (i, j) in (0..x.bones.len()).flat_map(|i| (0..y.bones.len()).map(move |j| (i, j))) {
                let (Some(p), Some(q)) = (part_of(x.bones[i]), part_of(y.bones[j])) else { continue };
                if p != q && !b.sewn[p][q] && !beside.iter().any(|x| x.0 == (p, q)) {
                    beside.push(((p, q), [x.bones[0], y.bones[0]], i + j == 0));
                }
            }
        }
        let mut trunk = Vec::new();
        if !m.room.is_empty() {
            let mut seen = std::collections::HashSet::new();
            for p in ["hips", "head"].iter().filter_map(|x| part_of(r.get(x)?)) {
                for v in &b.parts[p].verts {
                    let x = shape[v.0 as usize][v.1 as usize];
                    let key = (x / (0.03 * r.height)).floor().as_ivec3();
                    if !seen.insert((key.x, key.y, key.z)) {
                        continue;
                    }
                    let mesh = &m.meshes[v.0 as usize];
                    let bone = mesh.skin.get(v.1 as usize).map_or(mesh.node, |s| {
                        s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(mesh.node, |x| x.0 as usize)
                    });
                    trunk.push((bone, w.m[bone].inverse().transform_point3(x)));
                }
            }
        }
        // Legs carry the body: with everything that hangs from them.
        let under = |roots: &[usize]| -> Vec<bool> {
            (0..m.nodes.len())
                .map(|i| {
                    let mut k = Some(i);
                    while let Some(j) = k {
                        if roots.contains(&j) {
                            return true;
                        }
                        k = m.nodes[j].parent;
                    }
                    false
                })
                .collect()
        };
        let arm = under(&["arm.l", "arm.r"].iter().filter_map(|x| r.get(x)).collect::<Vec<_>>());
        let collar: Vec<usize> = ["clavicle.l", "clavicle.r"].iter().filter_map(|x| r.get(x)).collect();
        let shoulder = (0..m.nodes.len())
            .map(|i| {
                arm[i]
                    .then(|| {
                        chain_up(m, i).find(|k| !arm[*k] && !collar.contains(k) && joints.iter().any(|j| j.node == *k))
                    })
                    .flatten()
            })
            .collect();
        Body1 {
            beside,
            shoulder,
            joints,
            chain,
            hips,
            limbs,
            limits,
            bends,
            ranges,
            sticks: b.sticks(m),
            roots: b.parts.iter().map(|p| p.bones[0]).collect(),
            soles: feet::soles(m, r).to_vec(),
            unit,
            ground: Ground::of(m, r),
            trunk,
        }
    }

    fn size(&self) -> usize {
        3 + self.joints.len() * 3
    }
}

/// One wish in one direction: how it answers to every joint, each told by the place of its first number.
struct Row {
    on: Vec<(usize, Vec3)>,
}

/// The joints of one moment.
struct Stance<'a> {
    b: &'a Body1,
    at: Vec<Vec3>,
    inv: Vec<Quat>,
}

impl<'a> Stance<'a> {
    fn of(m: &Model, b: &'a Body1, w: &World) -> Stance<'a> {
        Stance {
            b,
            at: b.joints.iter().map(|j| w.at(j.node)).collect(),
            inv: b
                .joints
                .iter()
                .map(|j| m.nodes[j.node].parent.map_or(Quat::IDENTITY, |p| w.rot(p)).inverse())
                .collect(),
        }
    }
    fn row(&self) -> Row {
        Row { on: Vec::with_capacity(24) }
    }
    fn put(row: &mut Row, base: usize, v: Vec3) {
        match row.on.iter_mut().find(|x| x.0 == base) {
            Some(x) => x.1 += v,
            None => row.on.push((base, v)),
        }
    }
    /// A point `x` that moves with `bone`, along `n`.
    fn point(&self, row: &mut Row, bone: usize, x: Vec3, n: Vec3) {
        Self::put(row, 0, n);
        for &j in &self.b.chain[bone] {
            Self::put(row, 3 + j * 3, self.inv[j] * (x - self.at[j]).cross(n));
        }
    }
    /// A direction `v` that turns with `bone`, along `n`. `last` limits it to the last joints of the chain.
    fn turn(&self, row: &mut Row, bone: usize, v: Vec3, n: Vec3, last: usize) {
        let c = &self.b.chain[bone];
        for &j in &c[c.len().saturating_sub(last)..] {
            Self::put(row, 3 + j * 3, self.inv[j] * v.cross(n));
        }
    }
}

/// Everything one pair of neighbouring frames adds to the system. What belongs to the first of them goes right to its place;
/// what the next one gets waits, for that place is somebody else's at the moment.
struct Sum<'a> {
    b: usize,
    d: &'a mut [f64],
    e: &'a mut [f64],
    g: &'a mut [f64],
    next: &'a mut Next,
    c: Vec<(usize, f64)>,
}

#[derive(Default)]
struct Next {
    d: Vec<f64>,
    g: Vec<f64>,
    some: bool,
}

impl Sum<'_> {
    /// `u` is the share of the next frame.
    fn add(&mut self, row: &Row, need: f32, weight: f32, u: f32) {
        let b = self.b;
        let k = (weight * weight) as f64;
        let mut c = std::mem::take(&mut self.c);
        c.clear();
        for (s, v) in &row.on {
            for i in 0..3 {
                let v = v[i] as f64;
                if v != 0.0 {
                    c.push((s + i, v));
                }
            }
        }
        // In their order, so that only what is under the diagonal is added up.
        c.sort_unstable_by_key(|x| x.0);
        let (p, q) = ((1.0 - u) as f64, u as f64);
        let need = need as f64;
        for (n, (i, x)) in c.iter().enumerate() {
            self.g[*i] += x * k * need * p;
            let to = &mut self.d[i * b..(i + 1) * b];
            for (j, y) in &c[..=n] {
                to[*j] += x * y * k * p * p;
            }
        }
        if u > 0.0 {
            let next = &mut *self.next;
            if !next.some {
                next.some = true;
                next.d.clear();
                next.d.resize(b * b, 0.0);
                next.g.clear();
                next.g.resize(b, 0.0);
            }
            for (n, (i, x)) in c.iter().enumerate() {
                next.g[*i] += x * k * need * q;
                let (to, by) = (&mut next.d[i * b..(i + 1) * b], &mut self.e[i * b..(i + 1) * b]);
                for (j, y) in &c[..=n] {
                    to[*j] += x * y * k * q * q;
                }
                for (j, y) in &c {
                    by[*j] += x * y * k * p * q;
                }
            }
        }
        self.c = c;
    }
}

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

fn between(a: &Pose, b: &Pose, t: f32) -> Pose {
    let mut p = a.clone();
    for (x, y) in p.local.iter_mut().zip(&b.local) {
        x.r = x.r.slerp(y.r, t);
        x.t = x.t.lerp(y.t, t);
    }
    p
}

/// The height of a heel between the keys that tell it; after the last one and before the first it comes down.
fn raised(told: &[(usize, f32)], f: usize, fade: usize) -> f32 {
    let (a, z) = (told.iter().rev().find(|x| x.0 <= f), told.iter().find(|x| x.0 >= f));
    match (a, z) {
        (Some(a), Some(z)) => {
            if z.0 == a.0 {
                a.1
            } else {
                a.1 + (z.1 - a.1) * (f - a.0) as f32 / (z.0 - a.0) as f32
            }
        }
        (Some(x), None) | (None, Some(x)) => x.1 * (1.0 - x.0.abs_diff(f) as f32 / fade.max(1) as f32).max(0.0),
        _ => 0.0,
    }
}

/// By which side one part passes another, moment by moment; the key is (moving part, other part).
/// The nearest way out changes sides in the middle of a crossing, so one side is chosen for all of it.
/// In order, so that sums come out the same every time.
type Sides = std::collections::BTreeMap<(usize, usize), Vec<Option<Vec3>>>;

/// Most of the body is nowhere near one part of a limb: only what is within `more` of it is asked.
fn close<'a>(b: &Body1, l: usize, part: usize, w: &World, p: &'a Placed, more: f32, skip: u128) -> Near<'a> {
    let at: Vec<Vec3> =
        b.limbs[l].skin.iter().filter(|s| s.part == part).map(|s| w.m[s.bone].transform_point3(s.at)).collect();
    around(&at, p, more, skip)
}

fn around<'a>(at: &[Vec3], p: &'a Placed, more: f32, skip: u128) -> Near<'a> {
    let mid = at.iter().sum::<Vec3>() / at.len().max(1) as f32;
    p.near(mid, at.iter().map(|x| x.distance(mid)).fold(0.0, f32::max) + more, skip)
}

struct Hit {
    over: f32,
    n: Vec3,
    x: Vec3,
    bone: usize,
    other: usize,
}

/// How far a point is kept away from what it may just touch.
const MARGIN: f32 = 0.003;

/// The skin of one limb at one moment: where every point is, and those that are deeper in something than they may be, `MARGIN` included.
#[derive(Default)]
struct Felt {
    at: Vec<Vec3>,
    deep: Vec<(usize, Deep)>,
}

/// The body at one moment. It is kept from round to round, for asking for memory all the time takes longer than the sums.
struct Now<'a> {
    w: World,
    placed: Placed<'a>,
    felt: Vec<Felt>,
    /** What was in the way of every limb, and by which sides it was told to go around. */
    hits: Vec<Vec<Hit>>,
    by: Vec<((usize, usize), Option<Vec3>)>,
    moved: bool,
}

fn feel(b: &Body1, l: usize, w: &World, p: &Placed, Felt { at, deep }: &mut Felt) {
    let skin = &b.limbs[l].skin;
    at.clear();
    at.extend(skin.iter().map(|s| w.m[s.bone].transform_point3(s.at)));
    deep.clear();
    // The skin of a part is one piece of the list.
    let mut from = 0;
    while from < skin.len() {
        let to = from + skin[from..].iter().take_while(|s| s.part == skin[from].part).count();
        let near = around(&at[from..to], p, 0.0, 0);
        for i in from..to {
            let limits = &b.limits[skin[i].limits];
            if let Some(d) = near.worst(at[i], skin[i].skip, |part| limits[part] - MARGIN * b.unit) {
                deep.push((i, d));
            }
        }
        from = to;
    }
}

fn hits(b: &Body1, l: usize, p: &Placed, felt: &Felt, sides: &Sides, moment: usize) -> Vec<Hit> {
    let margin = MARGIN * b.unit;
    // How far through a limb may have come and still be brought back to the side it belongs to.
    let reach = 0.13 * b.unit;
    let mut by: Vec<(usize, Vec<Hit>)> = Vec::new();
    let mut add = |part: usize, h: Hit| match by.iter_mut().find(|y| y.0 == part) {
        Some(y) => y.1.push(h),
        None => by.push((part, vec![h])),
    };
    let skin = &b.limbs[l].skin;
    // Of a part that has to be passed by a certain side only what lies on the way there is asked.
    let chosen: Vec<(usize, usize, Vec3, Near)> = sides
        .iter()
        .filter_map(|(k, v)| {
            let at: Vec<Vec3> = skin.iter().zip(&felt.at).filter(|s| s.0.part == k.0).map(|s| *s.1).collect();
            Some((k.0, k.1, v[moment]?, around(&at, p, reach, !bit(k.1)))).filter(|_| !at.is_empty())
        })
        .collect();
    let mut deep = felt.deep.iter().peekable();
    let mut way = Way::default();
    for (i, s) in skin.iter().enumerate() {
        let d = deep.next_if(|d| d.0 == i).map(|d| d.1);
        if d.is_none() && chosen.is_empty() {
            continue;
        }
        let x = felt.at[i];
        let mut mask = 0u128;
        for (_, q, v, there) in chosen.iter().filter(|c| c.0 == s.part) {
            mask |= bit(*q);
            if s.skip & bit(*q) != 0 {
                continue;
            }
            there.along(x, *v, &mut way);
            if way.is_empty() {
                continue;
            }
            let limit = b.limits[s.limits][*q];
            // On the way to its side the point leaves the other part once: that is how far it has to go, whether it is
            // still inside or has already come out behind.
            let inside = |far: f32| there.worst_on(&way, far, x + *v * far, |_| limit).map(|d| d.bone);
            let step = 0.004 * b.unit;
            let mut left = None;
            let mut far = 0.0;
            while far < reach {
                match inside(far) {
                    Some(bone) => left = Some((far + step, bone)),
                    None if left.is_some() => break,
                    None => {}
                }
                far += step;
            }
            if left.is_none() {
                left = inside(-margin).map(|bone| (0.0, bone));
            }
            if let Some((far, other)) = left {
                add(*q, Hit { over: far + margin, n: *v, x, bone: s.bone, other });
            }
        }
        let limits = &b.limits[s.limits];
        // Where the deepest one has a side of its own, the next one counts.
        let d = if d.is_some_and(|d| mask & bit(d.part) != 0) {
            p.worst(x, s.skip | mask, |part| limits[part] - margin)
        } else {
            d
        };
        if let Some(d) = d {
            add(d.part, Hit { over: d.depth, n: d.out, x, bone: s.bone, other: d.bone });
        }
    }
    by.into_iter()
        .flat_map(|(_, mut v)| {
            v.sort_by(|a, b| b.over.total_cmp(&a.over));
            let mut keep: Vec<Hit> = Vec::new();
            for h in v {
                if keep.len() >= 7 {
                    break;
                }
                if keep.iter().all(|k| k.x.distance(h.x) > 0.015 * b.unit) {
                    keep.push(h);
                }
            }
            keep
        })
        .collect()
}

fn choose_sides(b: &Body1, now: &[Now], fps: f32, old: &Sides, own_side: &[Vec<bool>]) -> Sides {
    let n = now.len();
    let mut out = Sides::new();
    let own: Vec<Vec<usize>> = b
        .limbs
        .iter()
        .map(|l| {
            let mut v: Vec<usize> = Vec::new();
            for s in &l.skin {
                if !v.contains(&s.part) {
                    v.push(s.part);
                }
            }
            v
        })
        .collect();
    let line =
        |q: usize, i: usize| b.sticks[q].map(|(bone, end)| (now[i].w.at(bone), now[i].w.m[bone].transform_point3(end)));
    let gap = (fps * 0.08) as usize;
    // Two sticks can only pass across both of them. What is remembered is which one is on top, not a direction in the room.
    let pairs: Vec<(usize, usize)> = own
        .iter()
        .flat_map(|mine| {
            mine.iter().flat_map(move |p| {
                (0..b.sticks.len())
                    .filter(move |q| !mine.contains(q) && b.sticks[*p].is_some() && b.sticks[*q].is_some())
                    .map(move |q| (*p, q))
            })
        })
        .collect();
    let passed: Vec<Option<Vec<Option<Vec3>>>> = pairs
        .par_iter()
        .map(|&(p, q)| {
            let near = 0.11 * b.unit;
            let seen: Vec<Option<(f32, Vec3)>> = (0..n)
                .map(|i| {
                    let (x, y) = (line(p, i)?, line(q, i)?);
                    let across = (x.1 - x.0).normalize_or_zero().cross((y.1 - y.0).normalize_or_zero());
                    let (g, far, cross) = touch::side(x, y);
                    (across.length() > 0.3 && cross && far < near).then(|| (g, across.normalize()))
                })
                .collect();
            let mut way: Option<Vec<Option<Vec3>>> = None;
            for (a, z) in feet::runs(&seen.iter().map(|x| x.is_some()).collect::<Vec<_>>(), gap) {
                let before = old
                    .get(&(p, q))
                    .map_or(0.0, |v| (a..=z).filter_map(|i| Some(v[i]?.dot(seen[i]?.1).signum())).sum::<f32>());
                let price = |s: f32| {
                    (a..=z).filter_map(|i| seen[i]).map(|x| (near * 0.7 - s * x.0).max(0.0)).sum::<f32>()
                        * if before * s > 0.0 { 0.6 } else { 1.0 }
                };
                let s = if price(1.0) <= price(-1.0) { 1.0 } else { -1.0 };
                let e = way.get_or_insert_with(|| vec![None; n]);
                for i in a..=z {
                    if let Some(x) = seen[i] {
                        e[i] = Some(x.1 * s);
                    }
                }
            }
            way
        })
        .collect();
    out.extend(pairs.into_iter().zip(passed).filter_map(|(k, v)| Some((k, v?))));
    // Two legs that begin side by side go past each other each on the side of its own hip, until the motion itself has one crossed over. Left to the
    // nearest way out they stay wound around each other and pull the pelvis down.
    for (&((p, q), [hip, other], _), own) in b.beside.iter().zip(own_side) {
        let way = out.entry((p, q)).or_insert_with(|| vec![None; n]);
        for (i, x) in way.iter_mut().enumerate() {
            if own[i / FINE] {
                *x = Some((now[i].w.at(hip) - now[i].w.at(other)).normalize_or(Vec3::X));
            }
        }
    }
    // The trunk and the head: only when a limb goes so deep that the nearest way out turns around on the way.
    for (l, mine) in own.iter().enumerate() {
        for &p in mine {
            let seen: Vec<Vec<(usize, f32, Vec3)>> = (0..n)
                .map(|i| {
                    let mut v: Vec<(usize, f32, Vec3)> = Vec::new();
                    for (k, d) in now[i].felt[l].deep.iter().filter(|x| b.limbs[l].skin[x.0].part == p) {
                        let over = d.whole - b.limits[b.limbs[l].skin[*k].limits][d.part];
                        if over <= 0.0 {
                            continue;
                        }
                        if b.sticks[d.part].is_some() {
                            continue;
                        }
                        // Seen from the other part, so that the side turns with it.
                        let away = now[i].w.rot(b.roots[d.part]).inverse() * d.out;
                        match v.iter_mut().find(|y| y.0 == d.part) {
                            Some(y) => {
                                y.1 = y.1.max(over);
                                y.2 += away * over;
                            }
                            None => v.push((d.part, over, away * over)),
                        }
                    }
                    v
                })
                .collect();
            for q in seen.iter().flatten().map(|x| x.0).collect::<std::collections::BTreeSet<usize>>() {
                let at = |i: usize| seen[i].iter().find(|x| x.0 == q);
                for (a, z) in feet::runs(&(0..n).map(|i| at(i).is_some()).collect::<Vec<_>>(), gap) {
                    let (sum, all) = (a..=z)
                        .filter_map(at)
                        .fold((Vec3::ZERO, 0.0), |s, x| (s.0 + x.2.normalize_or_zero() * x.1, s.1 + x.1));
                    let deepest = (a..=z).filter_map(at).map(|x| x.1).fold(0.0, f32::max);
                    if sum.length() > all * 0.6 || deepest < 0.02 * b.unit {
                        continue;
                    }
                    let turn = |i: usize| now[i].w.rot(b.roots[q]);
                    let look: Vec<usize> = {
                        let k = ((z - a) / 8).max(1);
                        (a..=z).step_by(k).chain([z]).collect()
                    };
                    let mut ways = vec![sum.normalize_or(Vec3::Y)];
                    for x in -1..=1 {
                        for y in -1..=1 {
                            for z in -1..=1 {
                                let v = Vec3::new(x as f32, y as f32, z as f32);
                                if v != Vec3::ZERO {
                                    ways.push(v.normalize());
                                }
                            }
                        }
                    }
                    let round: HashMap<usize, Near> = look
                        .iter()
                        .map(|i| (*i, close(b, l, p, &now[*i].w, &now[*i].placed, 0.21 * b.unit, 0)))
                        .collect();
                    let need = |i: usize, v: Vec3| -> f32 {
                        for s in [0.0, 0.01, 0.02, 0.03, 0.045, 0.06, 0.08, 0.1, 0.13, 0.17, 0.21] {
                            let s = s * b.unit;
                            let free = b.limbs[l].skin.iter().filter(|k| k.part == p).all(|k| {
                                round[&i]
                                    .worst(
                                        now[i].w.m[k.bone].transform_point3(k.at) + turn(i) * v * s,
                                        k.skip,
                                        |part| b.limits[k.limits][part],
                                    )
                                    .is_none()
                            });
                            if free {
                                return s;
                            }
                        }
                        0.5 * b.unit
                    };
                    let v = ways
                        .par_iter()
                        .map(|v| {
                            let s: Vec<f32> = look.iter().map(|i| need(*i, *v)).collect();
                            (s.iter().sum::<f32>() / s.len() as f32 + s.iter().fold(0.0, |a: f32, b| a.max(*b)), *v)
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map_or(Vec3::Y, |x| x.1);
                    let e = out.entry((p, q)).or_insert_with(|| vec![None; n]);
                    for i in a.saturating_sub(gap)..=(z + gap).min(n - 1) {
                        e[i] = Some(turn(i) * v);
                    }
                }
            }
        }
    }
    out
}

/// How far a pose is from another one: the largest turn of a joint, and a millimetre of the pelvis counts as much as two thousandths of a turn.
fn went(p: &Pose, q: &Pose, joints: &[usize], hair: f32) -> f32 {
    joints
        .iter()
        .map(|&i| {
            let (x, y) = (glam::Vec4::from(p.local[i].r), glam::Vec4::from(q.local[i].r));
            (x.distance(y).min(x.distance(-y)) * 2.0).max(p.local[i].t.distance(q.local[i].t) / hair * 4e-4)
        })
        .fold(0.0, f32::max)
}

/// Whether a pose is the same for the skin: less than half a millimetre at the end of a stretched arm.
fn still(p: &Pose, q: &Pose, joints: &[usize], hair: f32) -> bool {
    joints.iter().all(|&i| {
        p.local[i].t.distance_squared(q.local[i].t) < hair * hair && {
            let (x, y) = (glam::Vec4::from(p.local[i].r), glam::Vec4::from(q.local[i].r));
            x.distance_squared(y).min(x.distance_squared(-y)) < 2.9e-4f32.powi(2)
        }
    })
}

fn turned(p: &Pose, q: &Pose, i: usize) -> Vec3 {
    let d = (p.local[i].r * q.local[i].r.inverse()).normalize();
    if d.w < 0.0 { -d } else { d }.to_scaled_axis()
}

/// A loop has no first and no last frame: it is solved with a piece of itself on both sides, so its ends meet by themselves.
pub fn solve_loop(m: &Model, r: &Rig, c: &mut Clip, body: &Body, fields: &Fields) -> Vec<String> {
    let n = c.frames.len();
    let extra = ((c.fps * 0.5) as usize).min(n - 1);
    let hips = r.roles["hips"];
    let gone = c.frames[n - 1].local[hips].t - c.frames[0].local[hips].t;
    let moved = |p: &Pose, by: Vec3| {
        let mut p = p.clone();
        p.local[hips].t += by;
        p
    };
    let mut long = c.with(Vec::new());
    // The last frame is the first one again, so it is left out where the copies meet.
    long.frames.extend(c.frames[n - 1 - extra..n - 1].iter().map(|p| moved(p, -gone)));
    long.frames.extend(c.frames.iter().cloned());
    long.frames.extend(c.frames[1..=extra].iter().map(|p| moved(p, gone)));
    let mut p = Plan::default();
    p.stand(feet::stands(m, r, &long, &[], &[]), &Ground::of(&m, &r), r.height / 1.65);
    // The same step on both ends of the loop stands on the same spot.
    let world = |v: Vec3| {
        let w = World::of(m, &c.frames[0]);
        m.nodes[hips].parent.map_or(v, |k| w.m[k].transform_vector3(v))
    };
    let step = world(gone);
    let spots: Vec<(usize, usize, usize, Vec3)> = p.stands.iter().map(|s| (s.foot, s.from, s.to, s.spot)).collect();
    for s in &mut p.stands {
        let twins: Vec<Vec3> = spots
            .iter()
            .filter_map(|t| {
                [(-1i64, -1.0f32), (0, 0.0), (1, 1.0)]
                    .iter()
                    .find(|(k, _)| {
                        let by = *k * (n as i64 - 1);
                        t.0 == s.foot && t.1 as i64 + by <= s.to as i64 && t.2 as i64 + by >= s.from as i64
                    })
                    .map(|(_, k)| t.3 + step * *k)
            })
            .collect();
        if !twins.is_empty() {
            s.spot = twins.iter().sum::<Vec3>() / twins.len() as f32;
        }
    }
    (p.before, p.shown) = (extra as f32 / c.fps, Some(n as f32 / c.fps));
    let notes = solve(m, r, &mut long, body, fields, &p);
    c.frames.clone_from_slice(&long.frames[extra..extra + n]);
    notes
}

/// A clip made of keys whose end is its beginning: solved with a piece of itself on both sides, and the plan goes on there too.
pub fn solve_round(m: &Model, r: &Rig, c: &mut Clip, body: &Body, fields: &Fields, plan: &Plan) -> Vec<String> {
    let n = c.frames.len();
    let extra = ((c.fps * 0.5) as usize).min(n - 1);
    let mut long = c.with(Vec::new());
    long.frames.extend_from_slice(&c.frames[n - 1 - extra..n - 1]);
    long.frames.extend_from_slice(&c.frames);
    long.frames.extend_from_slice(&c.frames[1..=extra]);
    let last = long.frames.len() - 1;
    // Where a moment of the clip is in the long one: once in the middle, and again at an end if that piece is there.
    let places = |f: usize| -> Vec<usize> {
        let mut v = vec![f + extra];
        if f + extra >= n {
            v.push(f + extra + 1 - n);
        }
        if f + extra + n - 1 <= last && f > 0 {
            v.push(f + extra + n - 1);
        }
        v
    };
    // A stretch that goes over an end is cut there.
    let spans = |a: usize, z: usize| -> Vec<(usize, usize)> {
        [-(n as i64 - 1), 0, n as i64 - 1]
            .iter()
            .filter_map(|by| {
                let (x, y) = (a as i64 + extra as i64 + by, z as i64 + extra as i64 + by);
                (y >= 0 && x <= last as i64).then(|| (x.max(0) as usize, y.min(last as i64) as usize))
            })
            .collect()
    };
    let wrap = |v: &[Vec3]| -> Vec<Vec3> {
        (0..=last)
            .map(|i| {
                let k = (i as i64 - extra as i64).rem_euclid(n as i64 - 1) as usize;
                v.get(k).copied().unwrap_or_default()
            })
            .collect()
    };
    let mut p = Plan {
        before: extra as f32 / c.fps,
        shown: Some(n as f32 / c.fps),
        second: plan.second.clone(),
        short: plan.short.clone(),
        rests: if plan.rests.is_empty() {
            Vec::new()
        } else {
            (0..=last)
                .map(|i| plan.rests[(i as i64 - extra as i64).rem_euclid(n as i64 - 1) as usize].clone())
                .collect()
        },
        why: plan.why.map(|(b, f)| (b, f + extra)),
        ..Default::default()
    };
    for x in &plan.points {
        for (i, f) in places(x.frame).into_iter().enumerate() {
            p.points.push(Point {
                frame: f,
                bone: x.bone,
                at: x.at,
                to: x.to,
                weight: x.weight,
                slack: x.slack,
                name: if i == 0 || x.name.starts_with("elbow") || x.name.starts_with("knee") {
                    x.name.clone()
                } else {
                    String::new()
                },
            });
        }
    }
    for x in &plan.axes {
        for f in places(x.frame) {
            p.axes.push(Axis { frame: f, bone: x.bone, at: x.at, to: x.to, weight: x.weight });
        }
    }
    for x in &plan.looks {
        for f in places(x.0) {
            p.looks.push((f, x.1, x.2, x.3));
        }
    }
    for x in &plan.sides {
        for f in places(x.0) {
            p.sides.push((f, x.1, x.2, x.3));
        }
    }
    for x in &plan.blades {
        for f in places(x.0) {
            p.blades.push((f, x.1, x.2));
        }
    }
    for x in &plan.lays {
        for (a, z) in spans(x.0, x.1) {
            p.lays.push((a, z, x.2.clone()));
        }
    }
    for x in &plan.stands {
        for (a, z) in spans(x.from, x.to) {
            p.stands.push(Stand { foot: x.foot, from: a, to: z, spot: x.spot });
        }
    }
    for x in &plan.walls {
        for (a, z) in spans(x.from, x.to) {
            p.walls.push(Wall { from: a, to: z, ..x.clone() });
        }
    }
    for (to, from) in p.heels.iter_mut().zip(&plan.heels) {
        for x in from {
            for f in places(x.0) {
                to.push((f, x.1));
            }
        }
        to.sort_by_key(|x| x.0);
    }
    p.sway = plan.sway.iter().map(|(b, v)| (*b, wrap(v))).collect();
    let notes = solve(m, r, &mut long, body, fields, &p);
    c.frames.clone_from_slice(&long.frames[extra..extra + n]);
    crate::limb::close_loop(c);
    notes
}

/// What is lifted off its place goes with the hands that hold it: its own way says only where it is meant to go. Two hands also turn it.
/// `home` is that way, frame by frame.
struct Carried {
    node: usize,
    home: Vec<(Vec3, Quat)>,
    /** Between these it is off the ground. */
    from: usize,
    to: usize,
}

impl Carried {
    fn all(m: &Model, plan: &Plan, c: &Clip) -> Vec<Carried> {
        if plan.apart {
            return Vec::new();
        }
        m.room
            .iter()
            .filter(|b| b.lifted() && plan.lays.iter().any(|l| l.2.thing == Some(b.node)))
            .map(|b| {
                let home: Vec<(Vec3, Quat)> = c
                    .frames
                    .iter()
                    .map(|p| {
                        let x = p.local[b.node];
                        (x.t, x.r)
                    })
                    .collect();
                let same =
                    |a: &(Vec3, Quat), z: &(Vec3, Quat)| a.0.distance(z.0) < 1e-4 && a.1.angle_between(z.1) < 1e-3;
                let last = home.len() - 1;
                let from = home.iter().position(|x| !same(x, &home[0])).map_or(last, |f| f.saturating_sub(1));
                // It is put down where its way ends, if the hands leave it there.
                let ends = home.iter().rposition(|x| !same(x, &home[last])).map_or(0, |f| f + 1);
                let left = plan.lays.iter().filter(|l| l.2.thing == Some(b.node)).map(|l| l.1).max().unwrap_or(last);
                Carried { node: b.node, home, from, to: if left < last { ends } else { usize::MAX } }
            })
            .collect()
    }

    /// `all` of the way to the hands, or a part of it: then the hands and what they hold meet each other half way, and it stays near where it is
    /// meant to be instead of being drawn into the belly.
    fn go(&self, m: &Model, c: &mut Clip, plan: &Plan, unit: f32, all: f32) {
        let n = self.home.len();
        let soft = 0.2 * c.fps;
        let ease = |x: f32| {
            let u = x.clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        let mut off: Vec<(Vec3, Vec3)> = (0..n)
            .map(|f| {
                let u = all
                    * ease((f as f32 - self.from as f32) / soft)
                    * if self.to == usize::MAX { 1.0 } else { ease((self.to as f32 - f as f32) / soft) };
                if u <= 0.0 {
                    return Default::default();
                }
                let w = World::of(m, &c.frames[f]);
                let (t, q) = self.home[f];
                let hands: Vec<(Vec3, Vec3)> = plan
                    .lays
                    .iter()
                    .filter(|l| l.2.thing == Some(self.node) && f >= l.0 && f <= l.1)
                    .map(|l| (t + q * l.2.spot, w.m[l.2.hand].transform_point3(l.2.at)))
                    .collect();
                if hands.is_empty() {
                    return Default::default();
                }
                let many = hands.len() as f32;
                let (is, to) =
                    (hands.iter().map(|x| x.0).sum::<Vec3>() / many, hands.iter().map(|x| x.1).sum::<Vec3>() / many);
                let turn = if hands.len() < 2 {
                    Vec3::ZERO
                } else {
                    Quat::from_rotation_arc(
                        (hands[1].0 - hands[0].0).normalize_or(Vec3::X),
                        (hands[1].1 - hands[0].1).normalize_or(Vec3::X),
                    )
                    .to_scaled_axis()
                };
                // Turned about the plumb line it goes along, but nobody carries a box aslant.
                let turn = Vec3::new(turn.x * 0.3, turn.y, turn.z * 0.3).clamp_length_max(0.35);
                let move_ = to - is + (is - t) - Quat::from_scaled_axis(turn) * (is - t);
                (move_.clamp_length_max(0.35 * unit) * u, turn * u)
            })
            .collect();
        for _ in 0..2 {
            let was = off.clone();
            for f in 1..n.saturating_sub(1) {
                off[f] = (
                    (was[f - 1].0 + was[f].0 * 2.0 + was[f + 1].0) * 0.25,
                    (was[f - 1].1 + was[f].1 * 2.0 + was[f + 1].1) * 0.25,
                );
            }
        }
        for (f, (p, (by, turn))) in c.frames.iter_mut().zip(off).enumerate() {
            let (t, q) = self.home[f];
            let x = &mut p.local[self.node];
            (x.t, x.r) = (t + by, (Quat::from_scaled_axis(turn) * q).normalize());
        }
    }
}

/// Bends the motion as little and as smoothly as it takes to fulfil the plan. Returns what could not be fulfilled.
pub fn solve(m: &Model, r: &Rig, c: &mut Clip, body: &Body, fields: &Fields, plan: &Plan) -> Vec<String> {
    let carried = Carried::all(m, plan, c);
    let b = Body1::of(m, r, body, fields, &plan.lays);
    let (n, size, unit) = (c.frames.len(), b.size(), b.unit);
    if n < 2 && !plan.apart {
        return Vec::new();
    }
    let source = c.frames.clone();
    let parent = |w: &World, i: usize| m.nodes[i].parent.map_or(glam::Mat4::IDENTITY, |p| w.m[p]);
    let start: Vec<Vec3> = source.iter().map(|p| World::of(m, p).at(b.hips)).collect();
    // Unless the source flies, something of it is always on the ground.
    let flies = if plan.apart {
        source
            .iter()
            .map(|p| {
                let w = World::of(m, p);
                b.soles.iter().all(|s| s.lowest(&w) > r.hip_height * 0.05)
            })
            .collect()
    } else {
        balance::flies(m, r, c)
    };
    // Whoever has a foot against a wall is carried by it, however high the feet are and however fast the pelvis comes down.
    let held: Vec<bool> = (0..source.len()).map(|f| plan.walls.iter().any(|x| f >= x.from && f <= x.to)).collect();
    let flies: Vec<bool> = flies.into_iter().zip(&held).map(|(x, held)| x && !held).collect();
    // A body whose soles are far from the ground climbs, swims, sits or hangs: it is not pulled down. One that lies or kneels is.
    let skins = rest::skins(m, r);
    let stands: Vec<bool> = source
        .iter()
        .map(|p| {
            let w = World::of(m, p);
            b.soles.iter().any(|s| s.lowest(&w) < r.hip_height * 0.1)
                || !b.soles.is_empty()
                    && skins.iter().any(|s| s.may(&w, r) && s.low(&w).first().is_some_and(|x| x.0 < r.hip_height * 0.1))
        })
        .collect();
    // A palm that carries lies as flat as that of the recorded person, whatever this arm has to do to get there.
    let flat: Vec<Vec<(usize, Quat, f32)>> = plan
        .rests
        .iter()
        .zip(&source)
        .map(|(l, p)| {
            let on: Vec<&rest::Lies> = l.iter().filter(|x| skins[x.skin].hand() && x.weight > 0.2).collect();
            if on.is_empty() {
                return Vec::new();
            }
            let w = World::of(m, p);
            on.iter().map(|x| (skins[x.skin].bone, w.rot(skins[x.skin].bone), x.weight)).collect()
        })
        .collect();
    // Whether a part of one leg goes past the other leg on the side of its own hip. Thighs always do. The rest does until the source has it across, and
    // also then where a foot overtakes the other one: on a catwalk it comes down beyond the middle, and still the leg swings around on its own side.
    let own_side: Vec<Vec<bool>> = {
        let w: Vec<World> = source.iter().map(|p| World::of(m, p)).collect();
        b.beside
            .iter()
            .map(|&((p, q), [hip, other], thighs)| {
                let out = |w: &World| (w.at(hip) - w.at(other)).normalize_or(Vec3::X);
                let line = |w: &World, q: usize| {
                    b.sticks[q].map(|(bone, end)| [w.at(bone), w.m[bone].transform_point3(end)].map(|x| x.dot(out(w))))
                };
                let clear: Vec<f32> = w
                    .iter()
                    .map(|w| {
                        line(w, p).zip(line(w, q)).map_or(f32::MIN, |(x, y)| (x[0].min(x[1]) - y[0].max(y[1])) / unit)
                    })
                    .collect();
                let foot = |hip: usize| {
                    r.legs.iter().find(|l| l.bones[0] == hip).and_then(|l| l.bones.last()).copied().unwrap_or(hip)
                };
                let ahead: Vec<f32> = w
                    .iter()
                    .map(|w| {
                        (w.at(foot(hip)) - w.at(foot(other))).dot(Vec3::Y.cross(out(w)).normalize_or_zero()) / unit
                    })
                    .collect();
                let past: Vec<(usize, usize)> = feet::overtakes(&ahead, 0.02)
                    .into_iter()
                    .filter(|(a, z)| clear[*a..=*z].iter().all(|x| *x > -feet::ASTRIDE))
                    .collect();
                (0..w.len())
                    .map(|f| thighs || clear[f] > -feet::CROSSED || past.iter().any(|(a, z)| (*a..=*z).contains(&f)))
                    .collect()
            })
            .collect()
    };
    let rest = World::of(m, &m.rest());
    let height: Vec<(f32, f32)> = b.soles.iter().map(|s| (s.ball_at(&rest).y, s.heel_at(&rest).y)).collect();
    // A correction spreads over about a third of a second.
    let long = if plan.apart { 0.0 } else { (0.17 * c.fps).powi(4) as f64 };
    let root_stay = (0.8f32 / unit).powi(2) as f64;
    let head = r.get("head").map(|h| (h, rest.rot(h).inverse() * r.forward));
    // The chest and how a person who faces +Z sits in it.
    let ribs = r
        .get("upperchest")
        .or(r.get("chest"))
        .map(|c| (c, rest.rot(c).inverse() * Quat::from_rotation_y(r.forward.x.atan2(r.forward.z))));
    let above = head.map_or(0, |(h, _)| {
        let c = &b.chain[h];
        let top = ribs.and_then(|x| c.iter().position(|j| b.joints[*j].node == x.0));
        top.map_or(2, |t| c.len() - 1 - t).max(1)
    });
    // Whatever the pelvis has to do for the legs, the back makes up for it: the chest stays in the room as the source has it.
    let chest = r
        .get("upperchest")
        .or(r.get("chest"))
        .map(|c| (c, source.iter().map(|p| World::of(m, p).rot(c)).collect::<Vec<Quat>>()));
    // The toes of a foot that stands lie on the ground however high the heel is; a stiff foot would stand on its very tip.
    let toes: Vec<Option<(usize, Vec3)>> = b
        .soles
        .iter()
        .map(|s| {
            r.get(["toe.l", "toe.r"][s.side])
                .filter(|t| b.joints.iter().any(|j| j.node == *t))
                .map(|t| (t, rest.rot(t).inverse() * Vec3::Y))
        })
        .collect();
    let (mut sides, mut weight, mut notes) = (Sides::new(), Vec::new(), Vec::new());
    let mut notes_why: Vec<String> = Vec::new();
    let mut swings: Vec<Swing> = Vec::new();
    let (mut system, mut next) = (Band::new(n, size), (0..n).map(|_| Next::default()).collect::<Vec<_>>());
    let fine = (n - 1) * FINE + 1;
    let mut now: Vec<Now> = (0..fine)
        .map(|_| Now {
            w: World::default(),
            placed: fields.place_by(&|_| glam::Mat4::IDENTITY),
            felt: b.limbs.iter().map(|_| Felt::default()).collect(),
            hits: Vec::new(),
            by: Vec::new(),
            moved: true,
        })
        .collect();
    // How far every joint was turned from the source a round ago, and the step that was taken then.
    let (mut before, mut last): (Option<Vec<Vec<Vec3>>>, Vec<f64>) = (None, Vec::new());
    // Each arm goes at its own pace, and the rest of the body at another: a foot that rocks on the ground does not stop a hand on its way out of a thigh.
    let arm = |j: usize| {
        ["l", "r"]
            .iter()
            .position(|s| {
                ["clavicle", "arm", "forearm", "hand"]
                    .iter()
                    .any(|x| r.get(&format!("{x}.{s}")) == Some(b.joints[j].node))
            })
            .map_or(0, |k| k + 1)
    };
    let group: Vec<usize> = (0..size).map(|i| if i < 3 { 0 } else { arm((i - 3) / 3) }).collect();
    // Who takes hold of a thing does it with the whole body, and the whole body keeps one pace then.
    let together: Vec<bool> =
        (0..n).map(|f| plan.lays.iter().any(|l| l.2.thing.is_some() && f + 8 >= l.0 && f <= l.1 + 8)).collect();
    let mut pace = vec![[1.0f64; 3]; n];
    // An arm on a body thicker than that of the recorded person is pushed out here and let in there, and jumps in between. A viewer sees a jump sooner than a
    // finger's breadth of cloth: how much harder than the source each arm is thrown about, frame by frame, and there it goes smoothly rather than clear.
    let wings: Vec<[usize; 3]> = ["l", "r"]
        .iter()
        .filter_map(|s| {
            Some([r.get(&format!("arm.{s}"))?, r.get(&format!("forearm.{s}"))?, r.get(&format!("hand.{s}"))?])
        })
        .collect();
    let wing: Vec<Option<usize>> =
        (0..m.nodes.len()).map(|i| wings.iter().position(|w| chain_up(m, i).any(|k| k == w[0]))).collect();
    let fps = c.fps;
    let thrown = |w: &[&World]| -> Vec<Vec<f32>> {
        wings
            .iter()
            .map(|x| {
                let way: Vec<[Vec3; 2]> = w
                    .iter()
                    .map(|w| {
                        [(w.at(x[1]) - w.at(x[0])).normalize_or_zero(), (w.at(x[2]) - w.at(x[1])).normalize_or_zero()]
                    })
                    .collect();
                (0..way.len())
                    .map(|f| {
                        if f == 0 || f + 1 >= way.len() {
                            0.0
                        } else {
                            [0, 1]
                                .map(|k| (way[f + 1][k] - way[f][k] * 2.0 + way[f - 1][k]).length())
                                .into_iter()
                                .fold(0.0, f32::max)
                                * fps
                                * fps
                        }
                    })
                    .collect()
            })
            .collect()
    };
    let calm_source: Vec<Vec<f32>> = {
        let w: Vec<World> = source.par_iter().map(|p| World::of(m, p)).collect();
        thrown(&w.iter().collect::<Vec<_>>())
            .into_iter()
            .map(|v| {
                (0..n).map(|f| v[f.saturating_sub(3)..(f + 4).min(n)].iter().copied().fold(0.0, f32::max)).collect()
            })
            .collect()
    };
    let mut rough = vec![vec![0.0f32; n]; wings.len()];
    // Frames that still go somewhere: what only trembles to and fro ends where it began. The others are left alone for some rounds, for solving for them
    // costs as much as for the rest.
    let (mut busy, mut kept) = (vec![true; n], Vec::new());
    // How every frame stood when its skin was last felt, and the joints that tell whether it still does.
    let mut felt: Vec<Option<Pose>> = vec![None; n];
    // The pelvis moves in the measure of what it hangs on.
    let hair = 2e-4 * unit / m.nodes[b.hips].parent.map_or(1.0, |p| rest.m[p].x_axis.truncate().length()).max(1e-6);
    let watched: Vec<usize> = std::iter::once(b.hips).chain(b.joints.iter().map(|j| j.node)).collect();
    for round in 0..ROUNDS {
        // Most of the time goes into feeling every point of the skin. Where nothing has moved by more than a hair since that was last done, it still holds.
        let fresh: Vec<bool> = c
            .frames
            .par_iter()
            .zip(&felt)
            .map(|(p, was)| was.as_ref().is_none_or(|q: &Pose| !still(p, q, &watched, hair)))
            .collect();
        for (f, x) in fresh.iter().enumerate() {
            if *x {
                felt[f] = Some(c.frames[f].clone());
            }
        }
        now.par_iter_mut().enumerate().for_each(|(i, x)| {
            let (f, k) = (i / FINE, i % FINE);
            x.w.between(m, &c.frames[f], &c.frames[(f + 1).min(n - 1)], k as f32 / FINE as f32);
            x.moved = fresh[f] || k > 0 && fresh[(f + 1).min(n - 1)];
            if !x.moved {
                return;
            }
            x.placed.stand(&|i| x.w.m[i]);
            for (l, felt) in x.felt.iter_mut().enumerate() {
                feel(&b, l, &x.w, &x.placed, felt);
            }
        });
        if !plan.apart {
            sides = choose_sides(&b, &now, c.fps * FINE as f32, &sides, &own_side);
        }
        // A hand on a thing is on the side it was told, and the forearm comes from there too: there is nothing to choose.
        let way_in = (0.3 * c.fps) as usize;
        // A hand on the own chest or on the other arm has come past the front of the trunk. Where a bust or a jacket is in the way there the
        // nearest free place is behind the back, and nobody crosses the arms there.
        for (from, to, l) in plan.lays.iter().filter(|x| x.2.front) {
            let Some((c, _)) = ribs else { continue };
            let ahead = rest.rot(c).inverse() * r.forward;
            for bone in [l.hand, l.arm[1]] {
                let Some(part) = body.parts.iter().position(|p| p.bones.contains(&bone)) else { continue };
                for trunk in [b.hips, head.map_or(b.hips, |h| h.0)] {
                    let Some(other) = body.parts.iter().position(|p| p.bones.contains(&trunk)) else { continue };
                    let way = sides.entry((part, other)).or_insert_with(|| vec![None; fine]);
                    for i in from.saturating_sub(way_in) * FINE..=((to + way_in) * FINE).min(fine - 1) {
                        way[i] = Some(now[i].w.rot(c) * ahead);
                    }
                }
            }
        }
        for (f, bone, other, out) in &plan.sides {
            let of = |b: usize| body.parts.iter().position(|p| p.bones.contains(&b));
            let (Some(part), Some(to)) = (of(*bone), of(*other)) else { continue };
            // What a key says about this hand comes first.
            if *f >= n
                || plan
                    .lays
                    .iter()
                    .any(|l| f + way_in >= l.0 && *f <= l.1 + way_in && (l.2.hand == *bone || l.2.arm[1] == *bone))
            {
                continue;
            }
            let way = sides.entry((part, to)).or_insert_with(|| vec![None; fine]);
            for i in f * FINE..((f + 1) * FINE).min(fine) {
                way[i] = Some(now[i].w.rot(*other) * *out);
            }
        }
        for (from, to, l) in &plan.lays {
            let Some(thing) = l.thing.and_then(|t| body.parts.iter().position(|p| p.bones.contains(&t))) else {
                continue;
            };
            for bone in [l.hand, l.arm[1]] {
                let Some(part) = body.parts.iter().position(|p| p.bones.contains(&bone)) else { continue };
                let way = sides.entry((part, thing)).or_insert_with(|| vec![None; fine]);
                // On the way there and back it is so already, unless another place comes first.
                let near = |f: usize| {
                    plan.lays
                        .iter()
                        .filter(|x| x.2.hand == l.hand)
                        .map(|x| x.0.saturating_sub(f).max(f.saturating_sub(x.1)))
                        .min()
                        .unwrap_or(0)
                };
                for i in from.saturating_sub(way_in) * FINE..=((to + way_in) * FINE).min(fine - 1) {
                    let f = i / FINE;
                    if from.saturating_sub(f).max(f.saturating_sub(*to)) == near(f) {
                        let w = &now[i].w;
                        let out = w.rot(l.bone) * l.out;
                        // The forearm comes over the edge that is nearer to the shoulder, so its way out is aslant.
                        let to = w.at(l.arm[0]) - w.m[l.bone].transform_point3(l.spot);
                        let along = w.rot(l.bone) * l.axis;
                        let edge = (to - along * to.dot(along) - out * to.dot(out)).normalize_or_zero();
                        way[i] = Some(if bone == l.hand { out } else { (out + edge).normalize() });
                    }
                }
            }
        }
        if round > 7 && !plan.apart {
            let now: Vec<&World> = now.iter().step_by(FINE).map(|x| &x.w).collect();
            for ((v, was), rough) in thrown(&now).iter().zip(&calm_source).zip(&mut rough) {
                let more: Vec<f32> =
                    (0..n).map(|f| ((v[f] - was[f] * 1.3 - ROUGH * 0.5) / ROUGH).clamp(0.0, 4.0)).collect();
                for (f, x) in rough.iter_mut().enumerate() {
                    *x = (*x * 0.8).max(
                        (0..n)
                            .skip(f.saturating_sub(4))
                            .take(f + 5 - f.saturating_sub(4))
                            .map(|k| more[k] * (1.0 - k.abs_diff(f) as f32 * 0.18))
                            .fold(0.0, f32::max),
                    );
                }
            }
        }
        let rough_at = |bone: usize, f: usize| wing[bone].map_or(0.0, |s| rough[s][f]);
        // Looking for the way out of a body costs more than all the sums together.
        now.par_iter_mut().enumerate().for_each(|(i, x)| {
            let mut by: Vec<((usize, usize), Option<Vec3>)> = sides.iter().map(|(k, v)| (*k, v[i])).collect();
            by.sort_by_key(|x| x.0);
            let same = |(a, b): (&((usize, usize), Option<Vec3>), &((usize, usize), Option<Vec3>))| {
                a.0 == b.0
                    && match (a.1, b.1) {
                        (Some(p), Some(q)) => p.distance_squared(q) < 1e-5,
                        (None, None) => true,
                        _ => false,
                    }
            };
            if !x.moved && by.len() == x.by.len() && by.iter().zip(&x.by).all(same) {
                return;
            }
            x.hits = (0..b.limbs.len()).map(|l| hits(&b, l, &x.placed, &x.felt[l], &sides, i)).collect();
            x.by = by;
        });
        if matches!(round, 0 | 1 | 3 | 6) {
            if let Some(ribs) = ribs {
                swings = choose_elbows(&b, body, fields.shells, plan, ribs, &now, r, n);
            }
        }
        if round % 3 == 0 && round < ROUNDS - 3 && !plan.apart {
            // Where the weight has to be: on a parabola in the air, over the feet on the ground.
            let (fly, told) = air::flight(m, r, c, &held);
            notes = told
                .into_iter()
                .filter(|(t, _)| *t >= plan.before && plan.shown.is_none_or(|l| *t <= plan.before + l))
                .map(|(t, text)| format!("the flight at {:.2} s {text}", t - plan.before))
                .collect();
            let mut goals: Vec<(usize, Vec3, f32)> = fly.into_iter().map(|(f, p)| (f, p, 12.0)).collect();
            for (f, d) in balance::lean(m, r, c).into_iter().enumerate() {
                if d.length() > 1e-4 * unit && !held[f] {
                    goals.push((f, air::centre(r, &now[f * FINE].w) + d, 4.0));
                }
            }
            for g in weight {
                let g: (usize, Vec3, f32) = g;
                if !goals.iter().any(|x| x.0 == g.0) {
                    goals.push(g);
                }
            }
            weight = goals;
        }
        // A foot on its way somewhere else is carried, not dragged, as long as something else stands or the body flies.
        let speed: Vec<Vec<f32>> = b
            .soles
            .iter()
            .map(|s| {
                (0..n)
                    .map(|f| {
                        let (p, q) = (
                            s.ball_at(&now[f.saturating_sub(1) * FINE].w),
                            s.ball_at(&now[(f + 1).min(n - 1) * FINE].w),
                        );
                        Vec3::new(q.x - p.x, 0.0, q.z - p.z).length() * c.fps * 0.5 / r.hip_height
                    })
                    .collect()
            })
            .collect();
        let carry: Vec<Vec<f32>> = (0..b.soles.len())
            .map(|k| {
                (0..n)
                    .map(|f| {
                        if plan.apart
                            || plan.stands.iter().any(|x| x.foot == b.soles[k].side && f >= x.from && f <= x.to)
                        {
                            return 0.0;
                        }
                        if plan.walls.iter().any(|x| x.foot == b.soles[k].side && f >= x.from && f <= x.to) {
                            return r.hip_height * 0.05;
                        }
                        let other = plan.stands.iter().any(|x| x.foot != b.soles[k].side && f >= x.from && f <= x.to)
                            || held[f];
                        // With nothing standing the slower foot stays down.
                        if !flies[f]
                            && !other
                            && speed.iter().enumerate().any(|(j, s)| j != k && s[f] * 1.3 > speed[k][f])
                        {
                            return 0.0;
                        }
                        r.hip_height * 0.05 * ((speed[k][f] - 0.06) / 0.22).clamp(0.0, 1.0)
                    })
                    .collect()
            })
            .collect();
        system.columns().zip(&mut next).enumerate().for_each(|(f, ((col, g), next))| {
            col.fill(0.0);
            g.fill(0.0);
            next.some = false;
            let (d, e) = col.split_at_mut(size * size);
            let mut sum = Sum { b: size, d, e: &mut e[..size * size], g, next, c: Vec::with_capacity(64) };
            for k in 0..FINE {
                let i = f * FINE + k;
                if i >= fine || k > 0 && plan.apart {
                    break;
                }
                let u = k as f32 / FINE as f32;
                let w = &now[i].w;
                let st = Stance::of(m, &b, w);
                for h in now[i].hits.iter().flatten() {
                    let mut row = st.row();
                    // An arm gives way to the trunk and to the legs, whichever of the two noticed the other: they carry the body. Only
                    // what the arm does from its shoulder on counts, for the trunk takes the arm along wherever it goes.
                    let arm = match (b.shoulder[h.bone], b.shoulder[h.other]) {
                        (Some(s), None) => Some((h.bone, s, h.n)),
                        (None, Some(s)) => Some((h.other, s, -h.n)),
                        _ => None,
                    };
                    if let Some((arm, shoulder, n)) = arm {
                        st.point(&mut row, arm, h.x, n);
                        st.point(&mut row, shoulder, h.x, -n);
                    } else {
                        st.point(&mut row, h.bone, h.x, h.n);
                        st.point(&mut row, h.other, h.x, -h.n);
                    }
                    let soft = rough_at(h.bone, f).max(rough_at(h.other, f));
                    sum.add(&row, h.over, 22.0 / (1.0 + 3.0 * soft * soft) / unit, u);
                }
                if k > 0 {
                    continue;
                }
                let pin = |sum: &mut Sum, bone: usize, at: Vec3, to: Vec3, weight: f32| {
                    let x = w.m[bone].transform_point3(at);
                    for a in AXES {
                        let mut row = st.row();
                        st.point(&mut row, bone, x, a);
                        sum.add(&row, (to - x).dot(a), weight / unit, 0.0);
                    }
                };
                for p in plan.points.iter().filter(|p| p.frame == f) {
                    // Where an elbow or a knee points is a matter of that limb alone: the trunk does not bend for it.
                    let base = if p.name.starts_with("elbow") {
                        b.shoulder[p.bone]
                    } else if p.name.starts_with("knee") {
                        Some(b.hips)
                    } else {
                        None
                    };
                    if let Some(base) = base {
                        let x = w.m[p.bone].transform_point3(p.at);
                        for a in AXES {
                            let mut row = st.row();
                            st.point(&mut row, p.bone, x, a);
                            st.point(&mut row, base, x, -a);
                            sum.add(&row, (p.to - x).dot(a), p.weight / unit, 0.0);
                        }
                        continue;
                    }
                    let off = w.m[p.bone].transform_point3(p.at) - p.to;
                    if off.length() >= p.slack {
                        pin(&mut sum, p.bone, p.at, p.to + off.clamp_length_max(p.slack), p.weight);
                    }
                }
                // Who reaches for something does not mind how he was told to stand.
                let reach =
                    plan.lays.iter().filter(|l| f >= l.0 && f <= l.1).map(|l| l.2.help(w, unit)).fold(0.0, f32::max);
                for p in plan.axes.iter().filter(|p| p.frame == f) {
                    let weight =
                        if ribs.is_some_and(|c| c.0 == p.bone) { p.weight * (1.0 - 0.8 * reach) } else { p.weight };
                    let v = w.rot(p.bone) * p.at;
                    for a in AXES {
                        let mut row = st.row();
                        st.turn(&mut row, p.bone, v, a, 99);
                        sum.add(&row, (p.to - v).dot(a), weight, 0.0);
                    }
                }
                for (_, node, to) in plan.blades.iter().filter(|x| x.0 == f) {
                    let v = w.m[*node].transform_vector3(Vec3::Y).normalize_or(*to);
                    let off = v.angle_between(*to) - CONE;
                    if off <= 0.0 {
                        continue;
                    }
                    let to =
                        Quat::from_axis_angle(v.cross(*to).normalize_or(v.any_orthonormal_vector()), off.min(0.6)) * v;
                    for a in AXES {
                        let mut row = st.row();
                        st.turn(&mut row, *node, v, a, 99);
                        sum.add(&row, (to - v).dot(a), 4.0, 0.0);
                    }
                }
                if let Some((c, was)) = &chest {
                    for axis in [Vec3::Y, Vec3::Z] {
                        let (v, to) = (w.rot(*c) * axis, was[f] * axis);
                        for a in AXES {
                            let mut row = st.row();
                            st.turn(&mut row, *c, v, a, 99);
                            sum.add(&row, (to - v).dot(a), UPRIGHT, 0.0);
                        }
                    }
                }
                if let Some((h, axis)) = head {
                    for (_, [from, to], u, weight) in plan.looks.iter().filter(|x| x.0 == f) {
                        let now = |s: &Seen| s.0.map_or(s.1, |b| w.m[b].transform_point3(s.1));
                        let to = &now(from).lerp(now(to), *u);
                        let v = w.rot(h) * axis;
                        let to = (*to - w.at(h) - Vec3::Y * 0.08 * unit).normalize_or(v);
                        let to = ribs.map_or(to, |(c, _)| {
                            crate::solve::head_way(w.rot(c) * (rest.rot(c).inverse() * r.forward), to)
                        });
                        // Only the neck and the head follow the eyes, and not beyond what a neck can do: a chest that goes along wrings the waist.
                        for a in AXES {
                            let mut row = st.row();
                            st.turn(&mut row, h, v, a, above);
                            sum.add(&row, (to - v).clamp_length_max(0.6).dot(a), *weight, 0.0);
                        }
                        // And the horizon stays level, as far as the body stands: a direction alone lets the head fall to a shoulder.
                        let side = w.rot(h) * (rest.rot(h).inverse() * Vec3::Y.cross(r.forward));
                        let up =
                            ribs.map_or(1.0, |(c, _)| (w.rot(c) * (rest.rot(c).inverse() * Vec3::Y)).y).clamp(0.0, 1.0);
                        let mut row = st.row();
                        st.turn(&mut row, h, side, Vec3::Y, above);
                        sum.add(&row, (-side.y).clamp(-0.5, 0.5), *weight * 0.8 * up, 0.0);
                    }
                }
                for s in plan.stands.iter().filter(|s| f >= s.from && f <= s.to) {
                    let Some(k) = b.soles.iter().position(|x| x.side == s.foot) else { continue };
                    let (sole, (ball, heel)) = (&b.soles[k], height[k]);
                    let foot = sole.limb[2];
                    // On a step it is as high over it as over the floor.
                    let high = |x: Vec3| b.ground.at(x) - b.ground.floor;
                    let (ball, heel) =
                        (ball + high(Vec3::new(s.spot.x, sole.ball_at(w).y, s.spot.z)), heel + high(sole.heel_at(w)));
                    pin(&mut sum, foot, sole.ball, Vec3::new(s.spot.x, ball, s.spot.z), 40.0);
                    if let Some((toe, up)) = toes[k] {
                        let v = w.rot(toe) * up;
                        for a in AXES {
                            let mut row = st.row();
                            st.turn(&mut row, toe, v, a, 1);
                            sum.add(&row, (Vec3::Y - v).clamp_length_max(1.0).dot(a), 2.5, 0.0);
                        }
                    }
                    let x = sole.heel_at(w);
                    // Down, unless the keys have raised it: between two of them it goes from one height to the other.
                    let asked = raised(&plan.heels[sole.side], f, (0.2 * c.fps) as usize);
                    if asked > 0.0 || x.y - heel < 0.05 * unit {
                        let mut row = st.row();
                        st.point(&mut row, foot, x, Vec3::Y);
                        sum.add(&row, heel + asked - x.y, 12.0 / unit, 0.0);
                    }
                }
                // Nothing goes under the ground.
                for (k, sole) in b.soles.iter().enumerate() {
                    // How far every point is under what it should be on.
                    let mut low: Vec<(f32, usize, Vec3, f32)> = sole
                        .points()
                        .map(|(bone, p)| {
                            let x = w.m[bone].transform_point3(p);
                            (x.y, bone, x, b.ground.at(x) + 0.001 * unit + carry[k][f])
                        })
                        .filter(|x| x.0 < x.3)
                        .collect();
                    low.sort_by(|a, b| (a.0 - a.3).total_cmp(&(b.0 - b.3)));
                    for (y, bone, x, ground) in low.into_iter().take(4) {
                        let mut row = st.row();
                        st.point(&mut row, bone, x, Vec3::Y);
                        sum.add(&row, ground - y, 25.0 / unit, 0.0);
                    }
                }
                // What else comes down there lies on it: it does not sink in, does not hang over it, and does not slide unless the person did.
                let told = plan.rests.get(f).map_or(&[][..], |x| &x[..]);
                let mut lowest: Option<(f32, usize, Vec3)> = None;
                for (k, s) in skins.iter().enumerate() {
                    let on = told.iter().find(|x| x.skin == k);
                    if if s.foot().is_some() {
                        on.is_none() || plan.stands.iter().any(|x| Some(x.foot) == s.foot() && f >= x.from && f <= x.to)
                    } else {
                        on.is_none() && !s.may(w, r)
                    } {
                        continue;
                    }
                    let low = s.low(w);
                    let Some(first) = low.first().map(|x| (x.0 + s.soft, x.1, x.2)) else { continue };
                    if lowest.is_none_or(|x| first.0 < x.0) {
                        lowest = Some(first);
                    }
                    let mut taken: Vec<Vec3> = Vec::new();
                    for (y, bone, x) in low.into_iter().take_while(|x| x.0 < -s.soft) {
                        if taken.len() == 4 {
                            break;
                        }
                        if taken.iter().any(|t| t.distance(x) < 0.06 * unit) {
                            continue;
                        }
                        taken.push(x);
                        let mut row = st.row();
                        st.point(&mut row, bone, x, Vec3::Y);
                        sum.add(&row, -s.soft - y, 15.0 / unit, 0.0);
                    }
                    let Some(on) = on else { continue };
                    let over = first.0 - on.gap;
                    if over > 0.0 {
                        let mut row = st.row();
                        st.point(&mut row, first.1, first.2, Vec3::Y);
                        sum.add(&row, -over, 14.0 * on.weight / unit, 0.0);
                    }
                    if let Some(spot) = on.spot {
                        let x = w.at(s.bone);
                        for a in [Vec3::X, Vec3::Z] {
                            let mut row = st.row();
                            st.point(&mut row, s.bone, x, a);
                            sum.add(&row, (spot - x).dot(a), 8.0 * on.weight / unit, 0.0);
                        }
                    }
                }
                for (bone, was, weight) in flat.get(f).into_iter().flatten() {
                    for axis in [Vec3::Y, Vec3::Z] {
                        let (v, to) = (w.rot(*bone) * axis, *was * axis);
                        for a in AXES {
                            let mut row = st.row();
                            st.turn(&mut row, *bone, v, a, 99);
                            sum.add(&row, (to - v).dot(a), 3.0 * weight, 0.0);
                        }
                    }
                }
                if !flies[f]
                    && stands[f]
                    && !plan.stands.iter().any(|x| f >= x.from && f <= x.to)
                    && !held[f]
                    && !told.iter().any(|x| x.weight > 0.5)
                {
                    let sole = b
                        .soles
                        .iter()
                        .enumerate()
                        .filter(|(k, _)| carry[*k][f] <= 0.0)
                        .flat_map(|(_, s)| s.points())
                        .map(|(bone, p)| {
                            let x = w.m[bone].transform_point3(p);
                            (x.y - b.ground.at(x), bone, x)
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0));
                    if let Some((y, bone, x)) = sole.into_iter().chain(lowest).min_by(|a, b| a.0.total_cmp(&b.0)) {
                        let mut row = st.row();
                        st.point(&mut row, bone, x, Vec3::Y);
                        sum.add(&row, -y, 12.0 / unit, 0.0);
                    }
                }
                for l in &b.limbs {
                    if let Some((x, bone)) = l
                        .skin
                        .iter()
                        .map(|s| (w.m[s.bone].transform_point3(s.at), s.bone))
                        .min_by(|a, b| a.0.y.total_cmp(&b.0.y))
                        .filter(|x| x.0.y < b.ground.floor)
                    {
                        let mut row = st.row();
                        st.point(&mut row, bone, x, Vec3::Y);
                        sum.add(&row, b.ground.floor - x.y, 15.0 / unit, 0.0);
                    }
                }
                // Nor into what stands in the room. Flesh gives way a little where it lies on something.
                for block in &m.room {
                    // What is carried makes way for the body more than the body for it.
                    let hard = if block.path.is_empty() { 18.0 } else { 7.0 };
                    let block = &block.now(w);
                    let mut push =
                        |skin: &mut dyn Iterator<Item = (usize, Vec3)>, root: Vec3, soft: f32, held: Option<Vec3>| {
                            let mut deep: Vec<(f32, Vec3, usize, Vec3)> = skin
                                .filter_map(|(bone, at)| {
                                    let x = w.m[bone].transform_point3(at);
                                    let (d, n) = match held {
                                        Some(out) => block.by(x, out),
                                        None => block.inside(x, root),
                                    }?;
                                    (d > soft).then_some((d - soft, n, bone, x))
                                })
                                .collect();
                            deep.sort_by(|a, b| b.0.total_cmp(&a.0));
                            // A few of them, not all at one spot.
                            let mut taken: Vec<Vec3> = Vec::new();
                            for (d, n, bone, x) in deep {
                                if taken.len() == 6 {
                                    break;
                                }
                                if taken.iter().any(|t| t.distance(x) < 0.05 * unit) {
                                    continue;
                                }
                                taken.push(x);
                                let mut row = st.row();
                                st.point(&mut row, bone, x, n);
                                sum.add(&row, d, hard / unit, 0.0);
                            }
                        };
                    for l in &b.limbs {
                        // An arm whose hand holds a side of it is on that side, and has come there from outside.
                        let way_in = (0.3 * c.fps) as usize;
                        let held = plan
                            .lays
                            .iter()
                            .filter(|x| {
                                x.2.thing == Some(block.node)
                                    && x.2.arm[0] == l.root
                                    && f + way_in >= x.0
                                    && f <= x.1 + way_in
                            })
                            .map(|x| w.rot(x.2.bone) * x.2.out)
                            .next()
                            .filter(|o| o.y.abs() < 0.7);
                        push(&mut l.skin.iter().map(|s| (s.bone, s.at)), w.at(l.root), 0.004 * unit, held);
                    }
                    let middle = b.chain[b.hips].first().map_or(w.at(b.hips), |_| w.at(ribs.map_or(b.hips, |x| x.0)));
                    push(&mut b.trunk.iter().copied(), middle, 0.012 * unit, None);
                }
                // Elbows and knees bend one way only.
                for ([a, j, z], hinge) in &b.bends {
                    let (pa, pj, pz) = (w.at(*a), w.at(*j), w.at(*z));
                    let line = (pz - pa).normalize_or(Vec3::Y);
                    let way = w.rot(*a) * *hinge;
                    let way = (way - line * way.dot(line)).normalize_or_zero();
                    let least = (pa.distance(pj) + pj.distance(pz)) * 0.012;
                    let have = (pj - pa).dot(way);
                    if have < least {
                        let mut row = st.row();
                        st.point(&mut row, *j, pj, way);
                        st.point(&mut row, *a, pa, way * -0.5);
                        st.point(&mut row, *z, pz, way * -0.5);
                        // The joint is unbent by its own limb. The trunk turns the whole limb and its hinge along, which changes nothing;
                        // left in, it looked like help, and the back wound itself up round after round.
                        if let Some(base) = b.chain[*a].iter().rev().nth(1).map(|k| b.joints[*k].node) {
                            for (x, share) in [(pj, -1.0), (pa, 0.5), (pz, 0.5)] {
                                st.point(&mut row, base, x, way * share);
                            }
                        }
                        sum.add(&row, least - have, 15.0 / unit, 0.0);
                    }
                }
                for x in &b.ranges {
                    if x.roll && plan.walls.is_empty() {
                        continue;
                    }
                    let over = x.over(w);
                    if over <= 0.0 {
                        continue;
                    }
                    let (v, home) = x.now(w);
                    let to = Quat::from_axis_angle(v.cross(home).normalize_or(Vec3::Y), over) * v;
                    for a in AXES {
                        let mut row = st.row();
                        st.turn(&mut row, x.bone, v, a, 99);
                        st.turn(&mut row, x.base, v, -a, 99);
                        sum.add(&row, (to - v).dot(a), x.firm, 0.0);
                    }
                }
                for (_, _, l) in plan.lays.iter().filter(|l| f >= l.0 && f <= l.1) {
                    let sway = if l.hangs.is_some() {
                        plan.sway.iter().find(|s| s.0 == l.hand).and_then(|s| s.1.get(f)).copied().unwrap_or_default()
                    } else {
                        Vec3::ZERO
                    };
                    let (x, y) = (w.m[l.hand].transform_point3(l.at), l.goal(w) + sway);
                    // The last joint of the trunk before the arm begins.
                    let both = b.shoulder[l.hand].unwrap_or(b.hips);
                    let (palm, out) = (w.rot(l.hand) * l.palm, w.rot(l.bone) * -l.out);
                    let (along, fingers) = (w.rot(l.hand) * l.along, w.rot(l.bone) * l.fingers);
                    let help = l.help(w, unit);
                    for a in AXES {
                        let mut row = st.row();
                        st.point(&mut row, l.hand, x, a);
                        // Only the arm that touches moves: nobody turns the head to suit a palm or folds the back to help it down. What
                        // the trunk does is taken away where the hand is now; taken away where it goes, a far hand would rock the back.
                        // Only for something out of reach in the room the whole body goes along.
                        st.point(&mut row, both, x, a * (help - 1.0));
                        sum.add(&row, (y - x).dot(a), 32.0 / unit, 0.0);
                        for (v, to, weight) in [(palm, out, 3.0), (along, fingers, 0.6)] {
                            let mut row = st.row();
                            st.turn(&mut row, l.hand, v, a, 3);
                            sum.add(&row, (to - v).dot(a), weight, 0.0);
                        }
                    }
                }
                // A hand that lies somewhere leaves the elbow free to go around: it goes where people have it. A wish, not a law: with the
                // hand in one place the elbows of people are still some twenty degrees apart.
                for (arm, at, deg) in swings.iter().filter_map(|x| Some((&x.0, x.1, x.2[f]?))) {
                    let Some(around) = ribs.and_then(|c| Around::of(w, c, *arm)) else { continue };
                    let e = w.at(arm[1]);
                    let to = around.elbow(deg);
                    for a in AXES {
                        let mut row = st.row();
                        st.point(&mut row, arm[1], e, a);
                        st.point(&mut row, at, e, -a);
                        sum.add(&row, (to - e).clamp_length_max(0.12 * unit).dot(a), 5.0 * around.firm / unit, 0.0);
                    }
                }
                if let Some(s) = &plan.second {
                    let (x, y) = (w.m[s.hand].transform_point3(s.at), w.m[s.thing].transform_point3(s.down));
                    let (v, along) =
                        (w.rot(s.hand) * s.axis, w.m[s.thing].transform_vector3(Vec3::Y).normalize_or(Vec3::Y));
                    for a in AXES {
                        let mut row = st.row();
                        st.point(&mut row, s.hand, x, a);
                        st.point(&mut row, s.thing, y, -a);
                        sum.add(&row, (y - x).dot(a), 30.0 / unit, 0.0);
                        let mut row = st.row();
                        st.turn(&mut row, s.hand, v, a, 99);
                        st.turn(&mut row, s.thing, along, -a, 99);
                        sum.add(&row, (along - v).dot(a), 5.0, 0.0);
                    }
                }
                for (_, to, weight) in weight.iter().filter(|x| x.0 == f) {
                    let x = air::centre(r, w);
                    // On the ground only the lean matters, the height is free.
                    for a in AXES {
                        if a == Vec3::Y && *weight < 10.0 {
                            continue;
                        }
                        let mut row = st.row();
                        // Arms are no ballast. They are the lightest to move, so left to themselves they would be thrown up and out for a
                        // centimetre of height nobody sees; they go along with the trunk, and the pelvis finds the way.
                        for (bone, x, share) in air::parts(r, w) {
                            st.point(&mut row, b.shoulder[bone].unwrap_or(bone), x, a * share);
                        }
                        sum.add(&row, (*to - x).dot(a), *weight / unit, 0.0);
                    }
                }
            }
        });
        // Stay with the source, and where that is impossible, leave it and come back smoothly.
        let gone: Vec<Vec<Vec3>> = (0..n)
            .into_par_iter()
            .map(|f| {
                std::iter::once(now[f * FINE].w.at(b.hips) - start[f])
                    .chain(b.joints.iter().map(|j| turned(&c.frames[f], &source[f], j.node)))
                    .collect()
            })
            .collect();
        let near = if round < 4 { 1e-3 } else { PROX };
        // Staying near the round before makes the way back to the source a crawl, a seventh of it in a round. What goes the same way for
        // several rounds takes a longer step: the place it stays near lies a little further on.
        let on: Option<Vec<Vec<Vec3>>> = before.as_ref().filter(|_| round > 4).map(|b| {
            gone.iter().zip(b).map(|(x, y)| x.iter().zip(y).map(|(x, y)| (*x - *y) * SWING).collect()).collect()
        });
        before = Some(gone.clone());
        // A frame bends away from the straight way between its neighbours; the first and the last one have none.
        let inner = |f: usize| f >= 1 && f + 1 < n;
        system.columns().enumerate().for_each(|(f, (col, g))| {
            if let Some(x) = f.checked_sub(1).map(|p| &next[p]).filter(|x| x.some) {
                for (a, b) in col.iter_mut().zip(&x.d) {
                    *a += b;
                }
                for (a, b) in g.iter_mut().zip(&x.g) {
                    *a += b;
                }
            }
            for j in 0..=b.joints.len() {
                let w = if j == 0 { Mat3::IDENTITY } else { b.joints[j - 1].stay };
                let k = if j == 0 { root_stay } else { 1.0 };
                let thrown = |f: usize| if j == 0 { 0.0 } else { rough_at(b.joints[j - 1].node, f) as f64 };
                let long = |f: usize| long * (1.0 + 2.0 * thrown(f));
                // What the recorded person did there was smooth, so the way back to it is the way out.
                // Clothes give way sooner than that an elbow flies up like a wing: what the arms of a recorded person did is worth more than a guess.
                let home =
                    if j > 0 && !plan.sides.is_empty() && wing[b.joints[j - 1].node].is_some() { 3.0 } else { 1.0 }
                        + 10.0 * thrown(f);
                let mut put = |d: usize, x: f64| {
                    for p in 0..3 {
                        for q in 0..3 {
                            col[(d * size + j * 3 + p) * size + j * 3 + q] += w.col(q)[p] as f64 * k * x;
                        }
                    }
                };
                // Later rounds also stay near the round before: a wish that is just fulfilled does not let everything spring back.
                put(0, home + near);
                // The bend around the frame before, around this one and around the next one.
                if f > 0 && inner(f - 1) {
                    put(0, long(f - 1));
                }
                if inner(f) {
                    put(0, 4.0 * long(f));
                    put(1, -2.0 * long(f));
                }
                if inner(f + 1) {
                    put(0, long(f + 1));
                    put(1, -2.0 * long(f + 1));
                    put(2, long(f + 1));
                }
                let mut less = |v: Vec3, by: [f64; 2]| {
                    for p in 0..3 {
                        g[j * 3 + p] -= v[p] as f64 * k * by[0] * by[1];
                    }
                };
                less(w * gone[f][j], [home, 1.0]);
                if let Some(on) = &on {
                    less(w * on[f][j], [near, -1.0]);
                }
                for (c, a) in [(f.wrapping_sub(1), 1.0), (f, -2.0), (f + 1, 1.0)] {
                    if c < n && inner(c) {
                        less(w * (gone[c - 1][j] - gone[c][j] * 2.0 + gone[c + 1][j]), [long(c), a]);
                    }
                }
            }
        });
        // Every few rounds all of them are asked again.
        let whole = round < 9 || round % 4 == 0 || !busy.contains(&true);
        let runs = if whole {
            vec![(0, n - 1)]
        } else {
            feet::runs(
                &(0..n).map(|f| busy[f.saturating_sub(8)..(f + 9).min(n)].contains(&true)).collect::<Vec<_>>(),
                2,
            )
        };
        let Some(x) = system.solve_only(&runs) else {
            notes.push(format!(
                "the calculation gave up in round {round}: the clip or the keys hold something impossible"
            ));
            break;
        };
        // A step too long for the equations is made shorter as a whole: cut joint by joint, the shoulder would stop half way while the
        // elbow goes all of it, and the hand would land anywhere. Neighbours go together, or the motion would tear between them.
        let share: Vec<f64> = (0..n)
            .map(|f| {
                (STEP
                    / x[f * size + 3..(f + 1) * size]
                        .chunks(3)
                        .map(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
                        .fold(1e-9, f64::max))
                .min(1.0)
            })
            .collect();
        // The ground pushes only what is under it: in one round a foot is pushed out, in the next one nothing holds it there. An arm between the
        // body and the other arm is pushed by both in turns. So whatever goes back on its own step takes smaller ones from then on, until it
        // rests in the middle; what goes its way takes longer ones again.
        if round > 6 && last.len() == n * size {
            for (f, pace) in pace.iter_mut().enumerate() {
                for (g, pace) in pace.iter_mut().enumerate() {
                    let (pq, pp, qq) = (0..size)
                        .filter(|i| together[f] || group[*i] == g)
                        .map(|i| (x[f * size + i], last[f * size + i]))
                        .fold((0.0, 1e-18, 1e-18), |s, (p, q)| (s.0 + p * q, s.1 + p * p, s.2 + q * q));
                    let same = pq / (pp * qq).sqrt();
                    *pace = if same < -0.1 {
                        (*pace * CALM).max(if round < 24 { 0.25 } else { 0.06 })
                    } else if same > 0.3 {
                        (*pace * 1.25).min(1.0)
                    } else {
                        *pace
                    };
                }
            }
        }
        let calm: Vec<[f64; 3]> = (0..n)
            .map(|f| {
                let near = &pace[f.saturating_sub(2)..(f + 3).min(n)];
                [0, 1, 2].map(|g| near.iter().map(|p| p[g]).sum::<f64>() / near.len() as f64)
            })
            .collect();
        last.clear();
        last.extend_from_slice(x);
        let share: Vec<f64> = (0..n)
            .map(|f| {
                let near = &share[f.saturating_sub(4)..(f + 5).min(n)];
                near.iter().sum::<f64>() / near.len() as f64
            })
            .collect();
        let mut big = 0.0f32;
        // How many frames are not at rest yet.
        let mut moving = 0usize;
        for (f, p) in c.frames.iter_mut().enumerate() {
            let x: Vec<f64> =
                x[f * size..(f + 1) * size].iter().zip(&group).map(|(v, g)| v * share[f] * calm[f][*g]).collect();
            let v = |i: usize| Vec3::new(x[i] as f32, x[i + 1] as f32, x[i + 2] as f32);
            let w = &now[f * FINE].w;
            let by = v(0).clamp_length_max(0.3 * unit);
            // A small step only counts as rest if a small one was wanted.
            let mut most = by.length() / unit / calm[f][0] as f32;
            p.local[b.hips].t = parent(w, b.hips).inverse().transform_point3(w.at(b.hips) + by);
            for (j, joint) in b.joints.iter().enumerate() {
                let u = v(3 + j * 3).clamp_length_max(STEP as f32);
                most = most.max(u.length() / calm[f][group[3 + j * 3]] as f32);
                p.local[joint.node].r = (Quat::from_scaled_axis(u) * p.local[joint.node].r).normalize();
            }
            big = big.max(most);
            moving += usize::from(most > 0.004);
        }
        for x in &carried {
            x.go(m, c, plan, unit, 0.5);
        }
        if let Some((bone, f)) = plan.why.filter(|x| x.1 < n) {
            notes_why.push(why(
                m,
                r,
                &b,
                fields,
                plan,
                &World::of(m, &c.frames[f]),
                &sides,
                (bone, f),
                round,
                &x[f * size..(f + 1) * size],
            ));
        }
        if whole && ((big < 0.004 && round > 6) || (moving * 50 < n && round > 12)) {
            break;
        }
        if round >= 8 && round % 4 == 0 && !plan.apart {
            if !kept.is_empty() {
                let went: Vec<f32> = c.frames.par_iter().zip(&kept).map(|(p, q)| went(p, q, &watched, hair)).collect();
                if went.iter().filter(|x| **x > 0.006).count() * 50 < n {
                    break;
                }
                for (b, x) in busy.iter_mut().zip(&went) {
                    *b = *x > 0.002;
                }
            }
            kept.clone_from(&c.frames);
        }
    }
    for x in &carried {
        x.go(m, c, plan, unit, 1.0);
    }
    // Rounds that change nothing are left out, but the last one is always told.
    let place = |x: &str| x.split_once(": ").and_then(|x| x.1.split(',').next()).unwrap_or_default().to_owned();
    let last = notes_why.len().saturating_sub(1);
    let told: Vec<String> = (0..notes_why.len())
        .filter(|i| *i == 0 || *i == last || place(&notes_why[*i]) != place(&notes_why[i - 1]))
        .map(|i| notes_why[i].clone())
        .collect();
    notes.extend(told);
    // The numbers of the keys are those of an average person: a hand that stops a little earlier goes where it was meant to go.
    let mut names: Vec<&String> = plan.short.iter().filter(|x| x.2 / r.metre > 0.04).map(|x| &x.0).collect();
    names.sort();
    names.dedup();
    for name in names {
        let Some(far) = plan.short.iter().filter(|x| x.0 == *name).max_by(|a, b| a.2.total_cmp(&b.2)) else { continue };
        let when = if plan.apart { format!("in pose {}", far.1) } else { format!("at {:.2} s", far.1 as f32 / c.fps) };
        notes.push(format!("{name} {when} ends {:.0} cm from where it was asked: the limb is too short for it, or the body or clothes are in the way; bring the place nearer, lean there or move it off the body", far.2 / r.metre * 100.0));
    }
    let mut told: Vec<usize> = Vec::new();
    for (from, _, l) in &plan.lays {
        if told.contains(&l.hand) {
            continue;
        }
        let w = World::of(m, &c.frames[*from]);
        let far = if l.far { w.m[l.hand].transform_point3(l.at) } else { l.goal(&w) }
            .distance(w.m[l.bone].transform_point3(l.spot))
            / r.metre
            * 100.0;
        // In a motion the check tells how far it stays away, moment by moment.
        if far > 4.0 && l.hangs.is_none() && (plan.apart || !l.far) {
            told.push(l.hand);
            notes.push(format!(
                "the arm is {far:.0} cm too short for the place it should touch {}: lean that way",
                if plan.apart { format!("in pose {from}") } else { format!("at {:.2} s", *from as f32 / c.fps) }
            ));
        }
    }
    // A loop is solved with a piece of itself on both sides: the time is that of the clip somebody will see, and what is said once is not said again.
    let at = |f: usize| f as f32 / c.fps - plan.before;
    let seen = |a: usize, z: usize| at(z) >= 0.0 && plan.shown.is_none_or(|l| at(a) <= l);
    // A key is looked at together with the stretch that goes on from it: what a foot does between two keys is seen as well as what it does in them.
    for x in plan.walls.iter().filter(|x| seen(x.from, x.to)).filter(|x| {
        x.from < x.to
            || !plan.walls.iter().any(|y| y.foot == x.foot && y.from < y.to && x.from >= y.from && x.from <= y.to)
    }) {
        let Some(s) = b.soles.iter().find(|s| s.side == x.foot) else { continue };
        let (bone, name) = (s.limb[2], if x.foot == 0 { "foot.l" } else { "foot.r" });
        let sole: Vec<(Vec3, f32)> = c.frames[x.from..=x.to]
            .iter()
            .map(|p| {
                let w = World::of(m, p);
                (s.ball_at(&w), (w.rot(bone) * (rest.rot(bone).inverse() * Vec3::Y)).angle_between(x.away).to_degrees())
            })
            .collect();
        let when = |f: usize| {
            if plan.apart { format!("in pose {}", x.from + f) } else { format!("at {:.2} s", at(x.from + f)) }
        };
        let long = (sole.len() - 1).max(1) as f32;
        let (f, far) = sole
            .iter()
            .enumerate()
            .map(|(f, p)| (f, p.0.distance(sole[0].0.lerp(sole[sole.len() - 1].0, f as f32 / long))))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, 0.0));
        if far > 0.03 * unit {
            notes.push(format!(
                "{name} {} is {:.0} cm off its place on the wall: move the hips a little in the keys around it",
                when(f),
                far / r.metre * 100.0
            ));
        }
        let (f, off) =
            sole.iter().enumerate().map(|(f, p)| (f, p.1)).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
        if off > 20.0 {
            notes.push(format!("{name} {} does not lie flat on the wall, {off:.0} degrees off: no ankle turns that far, the leg has to reach over to it, so move the hips further from the wall", when(f)));
        }
    }
    for p in plan.points.iter().filter(|p| seen(p.frame, p.frame)) {
        let when = if plan.apart { format!("in pose {}", p.frame) } else { format!("at {:.2} s", at(p.frame)) };
        let far = World::of(m, &c.frames[p.frame]).m[p.bone].transform_point3(p.at).distance(p.to);
        // An elbow or a knee is a hint about the side, a hand or a foot is a promise.
        let most = if p.name.starts_with("elbow") || p.name.starts_with("knee") { 0.12 } else { 0.03 };
        if far > most * unit && !p.name.is_empty() {
            notes.push(format!("{} {when} stays {:.0} cm away from where it was asked: {}", p.name, far / r.metre * 100.0, if most > 0.1 { "it fights the hand or the foot of that limb and spoils the motion around it, so leave it out or move it" } else { "out of reach, or the body is in the way" }));
        }
    }
    if !plan.apart {
        let keys: Vec<(usize, f32)> = {
            let mut v: Vec<(usize, f32)> =
                plan.points.iter().filter(|p| p.name == "hips").map(|p| (p.frame, p.to.y)).collect();
            v.sort_by_key(|x| x.0);
            v
        };
        let high: Vec<f32> = c.frames.iter().map(|p| World::of(m, p).at(b.hips).y).collect();
        let was: Vec<f32> = start.iter().map(|x| x.y).collect();
        for (f, far) in sinks(&keys, &was, &high, 0.1 * r.hip_height) {
            notes.push(format!("hips at {:.2} s are {:.0} cm lower than both keys around it ask: the legs are in each other's way there or a foot cannot reach its place; add a key at that moment and say where both feet are", at(f), far / r.metre * 100.0));
        }
    }
    notes
}

/// Where the pelvis sinks between two keys, more than `most` below both of them and below the motion they were laid over: when and how far below the keys.
fn sinks(keys: &[(usize, f32)], was: &[f32], now: &[f32], most: f32) -> Vec<(usize, f32)> {
    keys.windows(2)
        .filter_map(|k| {
            let ask = k[0].1.min(k[1].1);
            (k[0].0..=k[1].0)
                .filter(|f| was[*f] - now[*f] > most)
                .map(|f| (f, ask - now[f]))
                .filter(|x| x.1 > most)
                .max_by(|a, b| a.1.total_cmp(&b.1))
        })
        .collect()
}

/// What the eyes are on at every moment, if the keys say so.
pub fn sight(m: &Model, c: &Clip, plan: &Plan) -> Vec<Option<Vec3>> {
    let mut out = vec![None; c.frames.len()];
    for (f, [from, to], u, _) in &plan.looks {
        let Some(p) = c.frames.get(*f) else { continue };
        let w = World::of(m, p);
        let now = |s: &Seen| s.0.map_or(s.1, |b| w.m[b].transform_point3(s.1));
        out[*f] = Some(now(from).lerp(now(to), *u));
    }
    out
}

/// An arm between its shoulder and its wrist: the elbow can be anywhere on a circle around that line.
struct Around {
    shoulder: Vec3,
    mid: Vec3,
    axis: Vec3,
    top: Vec3,
    side: Vec3,
    round: f32,
    out: Vec3,
    up: Vec3,
    front: Vec3,
    long: f32,
    /// The straighter the arm, the less the place of its elbow means.
    firm: f32,
}

impl Around {
    /// `ribs` is the chest and how a person who faces +Z sits in it.
    fn of(w: &World, ribs: (usize, Quat), arm: [usize; 3]) -> Option<Around> {
        let (s, e, h) = (w.at(arm[0]), w.at(arm[1]), w.at(arm[2]));
        let (upper, lower, far) = (s.distance(e), e.distance(h), s.distance(h));
        if far < 1e-4 || upper < 1e-4 || lower < 1e-4 {
            return None;
        }
        let q = w.rot(ribs.0) * ribs.1;
        let (front, up, left) = (q * Vec3::Z, q * Vec3::Y, q * Vec3::X);
        let out = if (s - w.at(ribs.0)).dot(left) >= 0.0 { left } else { -left };
        let axis = (h - s) / far;
        let c = ((upper * upper + far * far - lower * lower) / (2.0 * far)).clamp(-upper, upper);
        let round = (upper * upper - c * c).max(0.0).sqrt();
        let top = (up - axis * axis.dot(up)).normalize_or(front);
        let side = {
            let x = top.cross(axis);
            if x.dot(out) < 0.0 { -x } else { x }
        };
        Some(Around {
            shoulder: s,
            mid: s + axis * c,
            axis,
            top,
            side,
            round,
            out,
            up,
            front,
            long: upper + lower,
            firm: ((round / upper.min(lower) - 0.15) / 0.35).clamp(0.0, 1.0),
        })
    }
    /// Zero is up, ninety outwards, a hundred and eighty down.
    fn elbow(&self, deg: f32) -> Vec3 {
        let (s, c) = deg.to_radians().sin_cos();
        self.mid + (self.top * c + self.side * s) * self.round
    }
}

/// The bones of an arm, the joint of the trunk it hangs on, and the angle of its elbow in every frame where the hand has a place.
type Swing = ([usize; 3], usize, Vec<Option<f32>>);

/// Chooses the way of each elbow for the whole clip at once: near to where people have it for such a wrist, with a wrist that is not
/// broken, a forearm that is not wrung, out of the body and the thing, and without jumps. Frame by frame it would creep into the
/// end of a joint and stay there.
fn choose_elbows(
    b: &Body1,
    body: &Body,
    shells: u128,
    plan: &Plan,
    ribs: (usize, Quat),
    now: &[Now],
    r: &Rig,
    n: usize,
) -> Vec<Swing> {
    const STEPS: usize = 72;
    let wide = 360.0 / STEPS as f32;
    let cm = r.metre / 100.0;
    let mut out: Vec<Swing> = Vec::new();
    for side in ["l", "r"] {
        let Some(hand) = r.get(&format!("hand.{side}")) else { continue };
        let lay_at: Vec<Option<&crate::places::Lay>> = (0..n)
            .map(|f| {
                plan.lays.iter().find(|l| l.2.hand == hand && l.2.hangs.is_none() && f >= l.0 && f <= l.1).map(|l| &l.2)
            })
            .collect();
        let Some(first) = lay_at.iter().flatten().next() else { continue };
        let arm = [first.arm[0], first.arm[1], hand];
        let Some(at) = b.shoulder[arm[0]] else { continue };
        let own = body
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.bones.iter().any(|x| arm.contains(x)))
            .fold(0u128, |s, (i, _)| s | bit(i));
        // What every angle costs in every frame.
        let cost: Vec<Option<(f32, Vec<f32>)>> = (0..n)
            .into_par_iter()
            .map(|f| {
                let l = lay_at[f]?;
                let w = &now[f * FINE].w;
                let a = Around::of(w, ribs, arm)?;
                let (palm, fingers) = (w.rot(l.bone) * -l.out, w.rot(l.bone) * l.fingers);
                let h = w.at(hand);
                let seen = |v: Vec3| Vec3::new(v.dot(a.front), v.dot(a.out), v.dot(a.up));
                let told = crate::elbow::guess(&crate::elbow::Arm {
                    wrist: seen(h - a.shoulder) / a.long,
                    palm: seen(palm),
                    fingers: seen(fingers),
                    upper: a.shoulder.distance(w.at(arm[1])) / a.long,
                    down: seen(Vec3::NEG_Y),
                });
                let near = &now[f * FINE].placed;
                Some((
                    a.round,
                    (0..STEPS)
                        .map(|i| {
                            let deg = i as f32 * wide;
                            let e = a.elbow(deg);
                            let off = (deg - told.turn + 180.0).rem_euclid(360.0) - 180.0;
                            let fore = (h - e).normalize_or(a.axis);
                            let bend = fingers.angle_between(fore).to_degrees();
                            // The palm of a hand held out to be shaken looks to the middle of the body, along the hinge of the elbow.
                            let hinge =
                                fore.cross(a.shoulder - e).normalize_or_zero() * if side == "l" { 1.0 } else { -1.0 };
                            let flat = (palm - fore * palm.dot(fore)).normalize_or_zero();
                            let wrung = if hinge == Vec3::ZERO || flat == Vec3::ZERO {
                                0.0
                            } else {
                                hinge.angle_between(flat).to_degrees()
                            };
                            let deep = [(a.shoulder, e, [0.55, 0.75, 0.95]), (e, h, [0.2, 0.45, 0.7])]
                                .iter()
                                .flat_map(|(p, q, u)| u.iter().map(move |u| p.lerp(*q, *u)))
                                .filter_map(|x| near.worst(x, own | shells, |_| -3.0 * cm))
                                .map(|d| (d.depth / cm).powi(2))
                                .sum::<f32>();
                            // The net knows how the palm is held; the two prices for a wrist only speak where nobody ever was.
                            2.0 * a.firm * told.sure.powi(2) * (off / 25.0).powi(2)
                                + 0.25
                                    * (((wrung - 45.0).max(0.0) / 20.0).powi(2)
                                        + ((bend - 35.0).max(0.0) / 15.0).powi(2))
                                + deep
                        })
                        .collect(),
                ))
            })
            .collect();
        // The cheapest way through the clip.
        let most = cost.iter().flatten().map(|c| c.0).fold(1e-6, f32::max);
        let mut angle = vec![None; n];
        for (from, to) in feet::runs(&cost.iter().map(Option::is_some).collect::<Vec<_>>(), 0) {
            let Some((_, c)) = &cost[from] else { continue };
            let mut sum = c.clone();
            let mut back: Vec<Vec<u8>> = Vec::new();
            for c in cost[from + 1..=to].iter().flatten() {
                let turn = (wide / 10.0 * c.0 / most).powi(2);
                let mut way = vec![0u8; STEPS];
                sum = (0..STEPS)
                    .map(|i| {
                        let (k, best) = (0..=8usize)
                            .map(|k| {
                                let j = (i + STEPS + k - 4) % STEPS;
                                (k, sum[j] + (k as f32 - 4.0).powi(2) * turn)
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .unwrap_or((4, f32::MAX));
                        way[i] = k as u8;
                        best + c.1[i]
                    })
                    .collect();
                back.push(way);
            }
            let mut i = (0..STEPS).min_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap_or(0);
            for f in (from..=to).rev() {
                angle[f] = Some(i as f32 * wide);
                if f > from {
                    i = (i + STEPS + back[f - from - 1][i] as usize - 4) % STEPS;
                }
            }
        }
        // The steps of five degrees are smoothed away.
        let even: Vec<Option<f32>> = (0..n)
            .map(|f| {
                let mid: f32 = angle[f]?;
                let near: Vec<f32> = (f.saturating_sub(4)..(f + 5).min(n))
                    .filter_map(|g| angle[g])
                    .map(|x: f32| (x - mid + 180.0).rem_euclid(360.0) - 180.0)
                    .collect();
                Some(mid + near.iter().sum::<f32>() / near.len() as f32)
            })
            .collect();
        out.push((arm, at, even));
    }
    out
}

/// One round of the calculation in words, for a hand or a foot that does not go where it should.
fn why(
    m: &Model,
    r: &Rig,
    b: &Body1,
    fields: &Fields,
    plan: &Plan,
    w: &World,
    sides: &Sides,
    (bone, f): (usize, usize),
    round: usize,
    step: &[f64],
) -> String {
    let cm = 100.0 / r.metre;
    let place = plan
        .lays
        .iter()
        .find(|l| l.2.hand == bone && f >= l.0 && f <= l.1)
        .map(|l| (w.m[bone].transform_point3(l.2.at), l.2.goal(w)))
        .or_else(|| {
            plan.points
                .iter()
                .find(|p| p.bone == bone && p.frame == f)
                .map(|p| (w.m[bone].transform_point3(p.at), p.to))
        });
    let place = place.map_or("no key and no touch holds it at this moment".to_owned(), |(at, to)| {
        if at.distance(to) * cm < 1.0 {
            "in its place".into()
        } else {
            format!("{:.0} cm off, it has to go {}", at.distance(to) * cm, r.toward(to - at))
        }
    });
    let mut turns: Vec<(f64, usize)> = b
        .joints
        .iter()
        .enumerate()
        .filter(|(_, j)| b.chain[bone].iter().any(|k| b.joints[*k].node == j.node))
        .map(|(i, j)| (step[3 + i * 3..6 + i * 3].iter().map(|x| x * x).sum::<f64>().sqrt().to_degrees(), j.node))
        .collect();
    turns.sort_by(|a, b| b.0.total_cmp(&a.0));
    let turns: Vec<String> =
        turns.iter().take(3).filter(|x| x.0 > 1.0).map(|x| format!("{} {:.0}", m.nodes[x.1].name, x.0)).collect();
    let limb = b.limbs.iter().position(|l| l.skin.iter().any(|s| s.bone == bone));
    let mut push: Vec<(String, f32, Vec3)> = Vec::new();
    let (placed, mut felt) = (fields.place(w), Felt::default());
    if let Some(l) = limb {
        feel(b, l, w, &placed, &mut felt);
    }
    for h in limb.map_or(Vec::new(), |l| hits(b, l, &placed, &felt, sides, f * FINE)) {
        let name = format!("{} on {}", m.nodes[h.other].name, m.nodes[h.bone].name);
        match push.iter_mut().find(|x| x.0 == name) {
            Some(x) => {
                if h.over > x.1 {
                    (x.1, x.2) = (h.over, h.n);
                }
            }
            None => push.push((name, h.over, h.n)),
        }
    }
    push.sort_by(|a, b| b.1.total_cmp(&a.1));
    let push: Vec<String> = push
        .iter()
        .take(3)
        .filter(|x| x.1 * cm > 0.3)
        .map(|x| format!("{} {:.1} cm {}", x.0, x.1 * cm, r.toward(x.2)))
        .collect();
    format!(
        "why {}, round {round}: {place}; turned in degrees: {}; pushed by: {}",
        m.nodes[bone].name,
        if turns.is_empty() { "nothing".into() } else { turns.join(", ") },
        if push.is_empty() { "nothing".into() } else { push.join(", ") }
    )
}

/// It ends by itself when nothing moves any more, after 25 to 40 of them.
const ROUNDS: usize = 40;
const SWING: f32 = 0.7;
/// So much harder than the recorded person an arm may be thrown about before that counts, per second and second: a lively gesture has as much.
const ROUGH: f32 = 22.0;
const CALM: f64 = 0.6;
/// The most a joint turns in one round, in radians.
const STEP: f64 = 0.6;
const PROX: f64 = 6.0;
/// How firmly the chest keeps its turn in the room; keys that speak about it are three times as strong.
const UPRIGHT: f32 = 1.3;
/// How freely a held thing may move between its keys, in radians.
const CONE: f32 = 0.7;

impl Second {
    pub fn of(m: &Model, r: &Rig, p: &Prop, node: usize) -> Option<Second> {
        let h = Hand::of(m, r, if p.hand == 'r' { 'l' } else { 'r' })?;
        let rest = World::of(m, &m.rest());
        let inv = rest.m[h.bone].inverse();
        Some(Second {
            hand: h.bone,
            at: inv.transform_vector3(h.handle(p.radius * r.metre / 100.0)),
            axis: rest.rot(h.bone).inverse() * h.side,
            thing: node,
            down: Vec3::NEG_Y * p.second? * r.metre / 100.0,
        })
    }
}

/// What the motion does at a key although nobody asked for it, when it is large enough to look like a mistake.
pub fn unasked(m: &Model, r: &Rig, keys: &[Key], marks: &[usize], c: &Clip, busy: Option<char>) -> Vec<String> {
    let rest = World::of(m, &m.rest());
    let w: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
    let mut out = Vec::new();
    if let Some(chest) = r.get("chest") {
        let up = rest.rot(chest).inverse() * Vec3::Y;
        out.extend(keys.iter().zip(marks).filter(|(k, _)| k.chest_lean.is_none() && k.hips_lean.is_none() && k.chest_side.is_none() && k.hips.is_none_or(|h| h[1] > 0.85)).filter_map(|(k, f)| {
            let lean = (w.get(*f)?.rot(chest) * up).angle_between(Vec3::Y).to_degrees();
            (lean > 38.0).then(|| format!("at {:.2} s the trunk leans {lean:.0} degrees although no key asks for it: say chest_lean, or bring the hands closer", k.t))
        }));
    }
    // Arms swing by themselves, but a hand that stays up says something, and nobody wanted to say it.
    for (side, name) in [("l", "left"), ("r", "right")] {
        if busy.is_some_and(|b| side.starts_with(b)) {
            continue;
        }
        let (Some(hand), Some(arm)) = (r.get(&format!("hand.{side}")), r.get(&format!("arm.{side}"))) else { continue };
        let spoken: Vec<usize> = keys
            .iter()
            .zip(marks)
            .filter(|(k, _)| {
                let (hand, touch) = if side == "l" { (&k.hand_l, &k.touch_l) } else { (&k.hand_r, &k.touch_r) };
                hand.is_some() || touch.as_deref().is_some_and(|t| t != crate::places::REST)
            })
            .map(|x| *x.1)
            .collect();
        let up: Vec<bool> = w.iter().map(|w| w.at(hand).y > w.at(arm).y).collect();
        for (a, z) in feet::runs(&up, 1) {
            let long = (z - a) as f32 / c.fps;
            // Between two keys that speak of it somebody did say it.
            let told = |f: usize| spoken.iter().any(|x| *x <= f) && spoken.iter().any(|x| *x >= f);
            if long > 0.4 && !spoken.iter().any(|f| (a..=z).contains(f)) && !(told(a) && told(z)) {
                out.push(format!("from {:.2} to {:.2} s nobody said where the {name} hand is, and it went up by itself, perhaps to the face or the chest: say hand.{side} there, or \"touch.{side}\": \"rest\" to let it hang", keys[0].t + a as f32 / c.fps, keys[0].t + z as f32 / c.fps));
            }
        }
    }
    out
}

/// A long recording is solved in pieces that overlap, so that its length costs time but no memory.
pub fn solve_long(m: &Model, r: &Rig, c: &mut Clip, body: &Body, fields: &Fields) -> Vec<String> {
    const PIECE: usize = 1200;
    let (n, over) = (c.frames.len(), ((c.fps * 0.6) as usize).clamp(8, 200));
    let mut notes = Vec::new();
    let source = c.frames.clone();
    let mut a = 0;
    loop {
        let z = (a + PIECE).min(n);
        let mut piece = c.with(source[a..z].to_vec());
        let mut plan = Plan { before: 0.0, ..Default::default() };
        plan.stand(feet::stands(m, r, &piece, &[], &[]), &Ground::of(&m, &r), r.height / 1.65);
        for x in solve(m, r, &mut piece, body, fields, &plan) {
            if !notes.contains(&x) {
                notes.push(x);
            }
        }
        for (k, p) in piece.frames.into_iter().enumerate() {
            // Where two pieces overlap one fades into the other.
            let u = if a == 0 || k >= over { 1.0 } else { k as f32 / over as f32 };
            c.frames[a + k] = if u < 1.0 { between(&c.frames[a + k], &p, u * u * (3.0 - 2.0 * u)) } else { p };
        }
        if z == n {
            return notes;
        }
        a = z - over;
    }
}

/// Turns that did not come out as they were asked for, one line for each part of the body.
pub fn unturned(m: &Model, r: &Rig, c: &Clip, plan: &Plan) -> Vec<String> {
    let mut far: std::collections::BTreeMap<&str, (f32, f32, f32)> = Default::default();
    for a in &plan.axes {
        let Some((role, _)) =
            r.roles.iter().find(|x| *x.1 == a.bone && matches!(x.0.as_str(), "hips" | "chest" | "hand.l" | "hand.r"))
        else {
            continue;
        };
        let now = World::of(m, &c.frames[a.frame]).rot(a.bone) * a.at;
        let off = now.angle_between(a.to).to_degrees();
        let up = |v: Vec3| -v.y.clamp(-1.0, 1.0).asin().to_degrees();
        if off > 18.0 && far.get(role.as_str()).is_none_or(|x| off > x.0) {
            far.insert(role, (off, a.frame as f32, up(now) - up(a.to)));
        }
    }
    far.into_iter().map(|(role, (off, f, lean))| {
        let when = if plan.apart { format!("in pose {f:.0}") } else { format!("at {:.2} s", f / c.fps) };
        if matches!(role, "hips" | "chest") && lean.abs() > 10.0 { format!("the {role} {when} leans {:.0} degrees {} than asked: hands, feet or the head pull it there; move them, or say head too", lean.abs(), if lean > 0.0 { "further" } else { "less" }) }
        else { format!("{role} {when} is turned {off:.0} degrees away from what was asked: something else in this key pulls at it") }
    }).collect()
}

/// How far the head is from the pelvis on the person of the keys.
const HEAD: f32 = 0.6;

/// Where keys lay a hand on the body. The same place in two keys in a row keeps it there all the time between.
pub fn lays(m: &Model, r: &Rig, body: &Body, keys: &[Key], marks: &[usize]) -> Vec<(usize, usize, crate::places::Lay)> {
    let rest = World::of(m, &m.rest());
    let mut out: Vec<(usize, usize, crate::places::Lay)> = Vec::new();
    for s in ['l', 'r'] {
        let mut last: Option<&str> = None;
        // The touch of this hand that goes on.
        let mut open: Option<usize> = None;
        let hand = Hand::of(m, r, s);
        for (k, f) in keys.iter().zip(marks) {
            let now = if s == 'l' { k.touch_l.as_deref() } else { k.touch_r.as_deref() };
            match now {
                Some(_) if last == now => {
                    if let Some(l) = open.and_then(|i: usize| out.get_mut(i)) {
                        l.1 = *f;
                    }
                }
                Some(n) => {
                    let l = match if s == 'l' { &k.spot_l } else { &k.spot_r } {
                        Some(spot) => crate::places::Lay::on(m, r, spot, s),
                        None => crate::places::Lay::of(m, r, body, n, s),
                    };
                    if let Some(mut l) = l {
                        l.soft = !l.around
                            && l.hangs.is_none()
                            && if s == 'l' { &k.grip_l } else { &k.grip_r }.as_deref() == Some("soft");
                        // Curled fingers touch first: then the palm stands off, as over the strings of a guitar.
                        if let (false, Some(g), Some(h)) =
                            (l.around || l.hangs.is_some(), if s == 'l' { &k.grip_l } else { &k.grip_r }, &hand)
                        {
                            l.at += rest.m[h.bone].inverse().transform_vector3(h.palm * h.stands_off(m, g, r.metre));
                        }
                        // A hand that holds something touches with it: a phone lies on the ear, the palm does not go through both.
                        if let (None, None, Some(h)) = (l.thing, l.hangs, &hand) {
                            let palm = rest.m[h.bone].transform_point3(l.at);
                            let near = 0.055 * r.height;
                            let far = m
                                .meshes
                                .iter()
                                .filter(|x| x.skin.is_empty() && chain_up(m, x.node).any(|b| b == h.bone))
                                .flat_map(|x| x.pos.iter().map(move |p| (x.node, *p)))
                                .filter_map(|(n, p)| {
                                    let d = rest.m[n].transform_point3(p) - palm;
                                    let up = d.dot(h.palm);
                                    ((d - h.palm * up).length() < near && up < near).then_some(up)
                                })
                                .fold(0.0, f32::max);
                            l.at += rest.m[h.bone].inverse().transform_vector3(h.palm * far);
                        }
                        // From one place of a thing to the next the hand slides along it.
                        if let Some((_, end, was)) = out
                            .last()
                            .filter(|o| {
                                o.2.hand == l.hand
                                    && last.is_some_and(|x| {
                                        x.split(':').next() == n.split(':').next() && n.contains(':')
                                            || k.slid[usize::from(s == 'r')] && o.2.bone == l.bone
                                    })
                            })
                            .cloned()
                        {
                            for g in end + 1..*f {
                                let u = (g - end) as f32 / (*f - end) as f32;
                                out.push((g, g, was.toward(&l, u * u * (3.0 - 2.0 * u))));
                            }
                        }
                        open = Some(out.len());
                        out.push((*f, *f, l));
                    } else {
                        open = None;
                    }
                }
                None => open = None,
            }
            last = now;
        }
    }
    out
}

/// Turns keys, told in metres of a person facing +Z, into wishes for this body.
pub fn plan(m: &Model, r: &Rig, keys: &[Key], marks: &[usize], start: Vec3, thing: Option<usize>, apart: bool) -> Plan {
    let rest = World::of(m, &m.rest());
    let hips = r.roles["hips"];
    let turn = Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
    let (k, floor) = (r.hip_height, rest.at(hips).y - r.hip_height);
    let place = |p: [f32; 3]| {
        let d = Vec3::from(p) - Vec3::new(start.x, 0.0, start.z);
        turn * (d * k) + Vec3::new(rest.at(hips).x, floor, rest.at(hips).z)
    };
    let local = |bone: usize, v: Vec3| rest.rot(bone).inverse() * v;
    let aim = |yaw: f32, lean: f32| {
        let (y, l) = (yaw.to_radians(), lean.to_radians());
        turn * Vec3::new(y.sin() * l.cos(), -l.sin(), y.cos() * l.cos())
    };
    let soles = feet::soles(m, r);
    let mut p = Plan { apart, ..Default::default() };
    // Where each foot stood last: a foot that stays on its spot turns on its ball, not around its middle.
    let mut stood: [Option<([f32; 2], Vec3)>; 2] = [None; 2];
    for (key, &frame) in keys.iter().zip(marks) {
        for (role, to, weight, name) in [
            ("hips", key.hips, 20.0, "hips"),
            ("head", key.head, 15.0, "head"),
            ("hand.l", key.hand_l, 30.0, "hand.l"),
            ("hand.r", key.hand_r, 30.0, "hand.r"),
            ("forearm.l", key.elbow_l, 8.0, "elbow.l"),
            ("forearm.r", key.elbow_r, 8.0, "elbow.r"),
            ("shin.l", key.knee_l, 8.0, "knee.l"),
            ("shin.r", key.knee_r, 8.0, "knee.r"),
        ] {
            let (Some(to), Some(bone)) = (to, r.get(role)) else { continue };
            if name == "hand.l" && key.touch_l.is_some() || name == "hand.r" && key.touch_r.is_some() {
                continue;
            }
            let mut to = place(to);
            // The head is as far from the pelvis as it is on this body.
            if let (Some(hips_at), Some(h)) = (key.hips, key.head.filter(|_| name == "head")) {
                to = place(hips_at)
                    + turn * (Vec3::from(h) - Vec3::from(hips_at)) * rest.at(hips).distance(rest.at(bone)) / HEAD;
            }
            p.points.push(Point { frame, bone, at: Vec3::ZERO, to, weight, slack: 0.0, name: name.into() });
        }
        let mut axis = |bone: Option<usize>, v: Vec3, to: Vec3, weight: f32| {
            if let Some(bone) = bone {
                p.axes.push(Axis { frame, bone, at: local(bone, v), to: to.normalize_or(v), weight });
            }
        };
        if key.hips_yaw.is_some() || key.hips_lean.is_some() {
            axis(Some(hips), r.forward, aim(key.hips_yaw.unwrap_or(0.0), key.hips_lean.unwrap_or(0.0)), 4.0);
        }
        if key.chest_yaw.is_some() || key.chest_lean.is_some() {
            axis(
                r.get("chest"),
                r.forward,
                aim(key.chest_yaw.or(key.hips_yaw).unwrap_or(0.0), key.chest_lean.unwrap_or(0.0)),
                4.0,
            );
        }
        if let Some(s) = key.chest_side {
            axis(
                r.get("chest"),
                turn * Vec3::X,
                turn * Quat::from_rotation_y(key.chest_yaw.or(key.hips_yaw).unwrap_or(0.0).to_radians())
                    * Quat::from_rotation_z(-s.to_radians())
                    * Vec3::X,
                3.0,
            );
        }
        for (s, fingers, palm) in [('l', key.fingers_l, key.palm_l), ('r', key.fingers_r, key.palm_r)] {
            let Some(h) = Hand::of(m, r, s) else { continue };
            if let Some(d) = fingers {
                axis(Some(h.bone), h.along, turn * Vec3::from(d), 5.0);
            }
            if let Some(d) = palm {
                axis(Some(h.bone), h.palm, turn * Vec3::from(d), 4.0);
            }
        }
        if let (Some(d), Some(node)) = (key.blade, thing) {
            p.axes.push(Axis {
                frame,
                bone: node,
                at: Vec3::Y,
                to: (turn * Vec3::from(d)).normalize_or(Vec3::Y),
                weight: 6.0,
            });
        }
        for (i, f) in [key.foot_l, key.foot_r].into_iter().enumerate() {
            let (Some(f), Some(s)) = (f, soles.iter().find(|s| s.side == i)) else { continue };
            let (ball, heel) = (s.ball_at(&rest), s.heel_at(&rest));
            let long = Vec3::new(ball.x - heel.x, 0.0, ball.z - heel.z).length();
            let tipped = turn * f.turn();
            let (way, tip) = (tipped * Vec3::Z, turn * f.tip());
            let mid = place([f.at[0], 0.0, f.at[1]]) + Vec3::Y * f.up * k;
            let mut at = mid + way * long * 0.5;
            if f.stands() {
                match stood[i] {
                    Some((spot, ball))
                        if !apart
                            && (ball.y - at.y).abs() < 0.02 * k
                            && (spot[0] - f.at[0]).hypot(spot[1] - f.at[1]) < 0.02 =>
                    {
                        at = ball
                    }
                    _ => stood[i] = Some((f.at, at)),
                }
            } else {
                stood[i] = None;
            }
            let raise = f.heel.to_radians();
            if f.stands() {
                p.heels[i].push((frame, long * raise.sin().max(0.0)));
            }
            let bone = s.limb[2];
            let name = if i == 0 { "foot.l" } else { "foot.r" };
            p.points.push(Point {
                frame,
                bone,
                at: s.ball,
                to: Vec3::new(at.x, at.y - floor + ball.y, at.z) + tip * (ball.y - floor),
                weight: 30.0,
                slack: 0.0,
                name: name.into(),
            });
            let back = at - way * long * raise.cos();
            p.points.push(Point {
                frame,
                bone,
                at: s.heel,
                to: Vec3::new(back.x, at.y - floor + heel.y + long * raise.sin(), back.z)
                    + tip * (heel.y - floor + long * raise.sin()),
                weight: 15.0,
                slack: 0.0,
                name: String::new(),
            });
            p.axes.push(Axis { frame, bone, at: local(bone, turn * Vec3::X), to: tipped * Vec3::X, weight: 3.0 });
            if f.side != 0.0 && !f.stands() {
                p.walls.push(Wall {
                    foot: i,
                    from: frame,
                    to: frame,
                    away: tipped * Quat::from_rotation_x(raise) * Vec3::Y,
                });
            }
        }
    }
    // The same place in two keys in a row keeps a hand there, as it keeps a foot. The pelvis of somebody who sits, kneels or only stands
    // stays too, but it is never dead still.
    if !apart {
        for (x, at) in keys.windows(2).zip(marks.windows(2)) {
            for (role, a, b) in [
                ("hand.l", x[0].hand_l, x[1].hand_l),
                ("hand.r", x[0].hand_r, x[1].hand_r),
                ("hips", x[0].hips, x[1].hips),
            ] {
                let (Some(a), Some(b), Some(bone)) = (a, b, r.get(role)) else { continue };
                let still = role == "hips";
                if Vec3::from(a).distance(b.into()) > if still { 0.025 } else { 0.05 } {
                    continue;
                }
                for frame in at[0] + 1..at[1] {
                    let u = (frame - at[0]) as f32 / (at[1] - at[0]) as f32;
                    p.points.push(Point {
                        frame,
                        bone,
                        at: Vec3::ZERO,
                        to: place(a).lerp(place(b), u),
                        weight: if still { 16.0 } else { 10.0 },
                        slack: if still { 0.015 * k } else { 0.0 },
                        name: String::new(),
                    });
                }
            }
        }
    }
    // A foot that lies against a wall on the same spot in both keys stays there as well. One that is only held in the air goes on as it always did.
    if !apart {
        for (x, at) in keys.windows(2).zip(marks.windows(2)) {
            for (foot, name, a, b) in [(0, "foot.l", x[0].foot_l, x[1].foot_l), (1, "foot.r", x[0].foot_r, x[1].foot_r)]
            {
                let (Some(a), Some(b)) = (a, b) else { continue };
                if a.side == 0.0
                    || b.side == 0.0
                    || a.stands()
                    || b.stands()
                    || Vec3::new(a.at[0], a.up, a.at[1]).distance(Vec3::new(b.at[0], b.up, b.at[1])) > 0.03
                {
                    continue;
                }
                // The ball of the foot, and the heel right behind it.
                let pair = |f: usize| {
                    let i = p.points.iter().position(|p| p.frame == f && p.name == name)?;
                    Some([i, i + 1].map(|i| (p.points[i].bone, p.points[i].at, p.points[i].to)))
                };
                let (Some(from), Some(to)) = (pair(at[0]), pair(at[1])) else { continue };
                let bone = from[0].0;
                let across = |f: usize| p.axes.iter().find(|a| a.frame == f && a.bone == bone).map(|a| (a.at, a.to));
                let breadth = across(at[0]).zip(across(at[1]));
                if let Some(w) = p.walls.iter().find(|w| w.foot == foot && w.from == at[0]).cloned() {
                    p.walls.push(Wall { to: at[1], ..w });
                }
                for frame in at[0] + 1..at[1] {
                    let u = (frame - at[0]) as f32 / (at[1] - at[0]) as f32;
                    if let Some(((at, a), (_, b))) = breadth {
                        p.axes.push(Axis { frame, bone, at, to: a.lerp(b, u).normalize_or(a), weight: 3.0 });
                    }
                    for ((a, b), weight) in from.iter().zip(&to).zip([20.0, 10.0]) {
                        p.points.push(Point {
                            frame,
                            bone: a.0,
                            at: a.1,
                            to: a.2.lerp(b.2, u),
                            weight,
                            slack: 0.0,
                            name: String::new(),
                        });
                    }
                }
            }
        }
    }
    // And it goes on pointing where both say it points.
    let mut plan_axes: Vec<Axis> = Vec::new();
    if !apart {
        for (x, at) in keys.windows(2).zip(marks.windows(2)) {
            for (s, a, b, ways) in [
                ('l', x[0].hand_l, x[1].hand_l, [(x[0].fingers_l, x[1].fingers_l), (x[0].palm_l, x[1].palm_l)]),
                ('r', x[0].hand_r, x[1].hand_r, [(x[0].fingers_r, x[1].fingers_r), (x[0].palm_r, x[1].palm_r)]),
            ] {
                let (Some(a), Some(b), Some(h)) = (a, b, Hand::of(m, r, s)) else { continue };
                if Vec3::from(a).distance(b.into()) > 0.05 {
                    continue;
                }
                for ((p, q), v) in ways.into_iter().zip([h.along, h.palm]) {
                    let (Some(p), Some(q)) = (p, q) else { continue };
                    let (p, q) = (Vec3::from(p).normalize_or(Vec3::Y), Vec3::from(q).normalize_or(Vec3::Y));
                    for frame in at[0] + 1..at[1] {
                        plan_axes.push(Axis {
                            frame,
                            bone: h.bone,
                            at: local(h.bone, v),
                            to: turn * p.slerp(q, (frame - at[0]) as f32 / (at[1] - at[0]) as f32),
                            weight: 4.0,
                        });
                    }
                }
            }
        }
    }
    p.axes.extend(plan_axes);
    if let (Some(node), false) = (thing, apart) {
        let told: Vec<(usize, Vec3)> = keys
            .iter()
            .zip(marks)
            .filter_map(|(k, f)| Some((*f, turn * Vec3::from(k.blade?).normalize_or_zero())))
            .collect();
        for x in told.windows(2) {
            for f in x[0].0 + 1..x[1].0 {
                let u = (f - x[0].0) as f32 / (x[1].0 - x[0].0) as f32;
                p.blades.push((f, node, x[0].1.slerp(x[1].1, u * u * (3.0 - 2.0 * u))));
            }
        }
    }
    // The eyes go from one thing to the next; between two looks they are on the way.
    let looks: Vec<(usize, Seen)> = keys
        .iter()
        .zip(marks)
        .filter_map(|(k, f)| {
            Some((
                *f,
                match k.look.as_ref()? {
                    crate::solve::Look::Point(p) => (None, place(*p)),
                    crate::solve::Look::At(_) => {
                        let (b, x) = k.look_on?;
                        (Some(b), x)
                    }
                },
            ))
        })
        .collect();
    if apart {
        p.looks = looks.into_iter().map(|x| (x.0, [x.1; 2], 1.0, 2.5)).collect();
        return p;
    }
    for x in looks.windows(2) {
        for f in x[0].0..x[1].0 {
            let u = (f - x[0].0) as f32 / (x[1].0 - x[0].0) as f32;
            let near = (u.min(1.0 - u) * 4.0).min(1.0);
            p.looks.push((f, [x[0].1, x[1].1], u * u * (3.0 - 2.0 * u), 2.5 - 1.7 * near));
        }
    }
    if let Some(x) = looks.last() {
        p.looks.push((x.0, [x.1; 2], 1.0, 2.5));
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, demo, make};

    fn person(name: &str) -> (Model, Rig) {
        let path = std::env::temp_dir().join(format!("untpose-{name}.glb"));
        demo::write("person", &path).unwrap();
        let m = Model::load(&path).unwrap();
        let r = Rig::detect(&m).unwrap();
        (m, r)
    }

    fn act(m: &Model, r: &Rig, keys: &str) -> (Clip, Vec<String>, Body) {
        let s = make::Script::parse(keys.as_bytes()).unwrap();
        let poses = crate::fill::solve_keys(&s.keys);
        let (mo, _) = crate::fill::fill(
            &s.keys,
            &poses,
            &crate::fill::Options {
                seed: 1,
                takes: 1,
                steps: 1,
                follow: 1.0,
                brain: crate::fill::Brain::Nobody,
                round: false,
            },
        )
        .unwrap();
        let mut c = crate::motion::apply(m, r, &mo[0], "move").unwrap();
        let body = Body::of(m, r);
        let fields = Fields::of(m, r, &body);
        let marks: Vec<usize> = s.keys.iter().map(|k| ((k.t - s.keys[0].t) * 30.0).round() as usize).collect();
        let mut p = plan(m, r, &s.keys, &marks, Vec3::from(mo[0].root[0]), None, false);
        p.within_reach(m, r, &c, &body, &fields);
        p.stand(
            feet::stands(m, r, &c, &[], &crate::fill::told(&s.keys, c.frames.len())),
            &Ground::of(&m, &r),
            r.height / 1.65,
        );
        let notes = solve(m, r, &mut c, &body, &fields, &p);
        (c, notes, body)
    }

    #[test]
    fn a_hand_told_to_pass_through_the_head_goes_around_it() {
        let (m, r) = person("head");
        // Straight from one ear to the other.
        let (c, _, body) = act(
            &m,
            &r,
            r#"[{"t":0,"hips":[0,1,0],"hand.r":[-0.35,1.6,0.05]},{"t":0.6,"hips":[0,1,0],"hand.r":[0.3,1.6,0.05]},{"t":1,"hips":[0,1,0],"hand.r":[0.3,1.6,0.3]}]"#,
        );
        let bad: Vec<String> = check::run(&m, &r, &c, &body)
            .iter()
            .filter(|p| {
                p.amount > 2.5
                    && p.unit == "cm"
                    && p.part.contains("right")
                    && p.into.as_ref().is_some_and(|x| x.contains("head"))
            })
            .map(|p| format!("{} {} {:?} {:.1}", p.part, p.what, p.into, p.amount))
            .collect();
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    fn hands_and_feet_reach_what_is_possible_and_say_what_is_not() {
        let (m, r) = person("reach");
        let (c, notes, _) = act(
            &m,
            &r,
            r#"[{"t":0,"hips":[0,0.95,0],"foot.l":{"at":[0.12,0]},"foot.r":{"at":[-0.12,0]}},{"t":0.6,"hips":[0,0.8,0.2],"hand.r":[-0.1,1.1,0.6],"foot.l":{"at":[0.12,0.5]},"foot.r":{"at":[-0.12,0]}}]"#,
        );
        assert!(notes.is_empty(), "{notes:?}");
        let k = r.hip_height;
        let w = World::of(&m, &c.frames[18]);
        assert!(w.at(r.get("hand.r").unwrap()).distance(Vec3::new(-0.1, 1.1, 0.6) * k + Vec3::Y * r.floor) < 0.03);
        let (_, notes, _) = act(&m, &r, r#"[{"t":0},{"t":0.6,"hips":[0,0.95,0],"hand.r":[-0.1,1.1,2.5]}]"#);
        assert!(notes.iter().any(|n| n.contains("hand.r")), "{notes:?}");
    }

    #[test]
    fn nobody_bends_double_because_an_arm_is_short() {
        let (mut m, r) = person("short");
        for x in ["forearm.l", "hand.l", "forearm.r", "hand.r"] {
            m.nodes[r.get(x).unwrap()].rest.t *= 0.6;
        }
        let r = Rig::detect(&m).unwrap();
        let (c, notes, _) = act(
            &m,
            &r,
            r#"[{"t":0,"hips":[0,0.98,0],"hand.l":[0.2,0.89,0.04],"hand.r":[-0.2,0.89,0.04]},{"t":0.6,"hips":[0,0.98,0]}]"#,
        );
        assert!(notes.iter().any(|n| n.contains("too short")), "{notes:?}");
        let chest = r.get("chest").unwrap();
        let up = World::of(&m, &m.rest()).rot(chest).inverse() * Vec3::Y;
        assert!((World::of(&m, &c.frames[0]).rot(chest) * up).angle_between(Vec3::Y) < 0.35);
    }

    /// As recorded people have it: nearly straight, a little away from the body, and plumb although the trunk leans.
    #[test]
    fn an_arm_that_hangs_hangs_from_the_shoulder() {
        let (m, r) = person("hangs");
        let key = |t: f32, lean: f32| {
            format!(
                r#"{{"t":{t},"hips":[0,0.98,0],"chest_lean":{lean},"touch.l":"rest","touch.r":"rest","foot.l":{{"at":[0.1,0]}},"foot.r":{{"at":[-0.1,0]}}}}"#
            )
        };
        let (c, ..) = laid(&m, &r, &format!("[{},{},{}]", key(0.0, 0.0), key(1.0, 0.0), key(2.0, 25.0)));
        for f in [15, 60] {
            let w = World::of(&m, &c.frames[f]);
            for s in ["l", "r"] {
                let at = |x: &str| w.at(r.get(&format!("{x}.{s}")).unwrap());
                let (a, e, h) = (at("arm"), at("forearm"), at("hand"));
                let (elbow, ahead) =
                    ((e - a).angle_between(h - e).to_degrees(), (h - a).dot(r.forward).atan2(a.y - h.y).to_degrees());
                // To the side a skirt may push it, and one centimetre at the wrist of a straight arm is ten degrees at the elbow.
                assert!(
                    (6.0..32.0).contains(&elbow) && (-5.0..25.0).contains(&ahead),
                    "frame {f}, {s}: the elbow is bent by {elbow:.0}, the arm {ahead:.0} degrees ahead of the plumb line"
                );
            }
        }
    }

    /// The brain likes to wander off between two keys that say the same: somebody who sits has to stay on the seat.
    #[test]
    fn the_same_pelvis_in_two_keys_stays() {
        let (m, r) = person("seat");
        let key = r#""hips":[0,0.55,0],"hips_lean":0,"foot.l":{"at":[0.1,0.35]},"foot.r":{"at":[-0.1,0.35]}"#;
        let k: Vec<Key> = serde_json::from_str(&format!("[{{\"t\":0,{key}}},{{\"t\":1,{key}}}]")).unwrap();
        let (mo, _) = crate::fill::fill(
            &k,
            &crate::fill::solve_keys(&k),
            &crate::fill::Options {
                seed: 1,
                takes: 1,
                steps: 1,
                follow: 1.0,
                brain: crate::fill::Brain::Nobody,
                round: false,
            },
        )
        .unwrap();
        let mut c = crate::motion::apply(&m, &r, &mo[0], "seat").unwrap();
        let hips = r.roles["hips"];
        // As the brain does it: a quarter of a metre forward and back again.
        for (f, p) in c.frames.iter_mut().enumerate() {
            p.local[hips].t.z += 0.22 * (f as f32 / 30.0 * std::f32::consts::PI).sin();
        }
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        let mut p = plan(&m, &r, &k, &[0, 30], Vec3::from(mo[0].root[0]), None, false);
        p.stand(
            feet::stands(&m, &r, &c, &[], &crate::fill::told(&k, c.frames.len())),
            &Ground::of(&m, &r),
            r.height / 1.65,
        );
        solve(&m, &r, &mut c, &body, &fields, &p);
        let at = |f: usize| World::of(&m, &c.frames[f]).at(hips);
        let far = (0..=30).map(|f| at(f).distance(at(0))).fold(0.0, f32::max);
        assert!(far < 0.04, "the pelvis leaves the seat by {far:.3} m");
    }

    /// A pelvis that goes down between two keys because the legs got in each other's way is told, one that goes down in the motion itself is not.
    #[test]
    fn a_pelvis_that_sinks_between_the_keys_is_told() {
        let keys = [(0, 1.0), (4, 0.9), (8, 1.0)];
        let flat = [1.0, 0.98, 0.95, 0.92, 0.9, 0.92, 0.95, 0.98, 1.0];
        let mut sunk = flat;
        sunk[6] = 0.6;
        assert!(matches!(sinks(&keys, &flat, &sunk, 0.1)[..], [(6, far)] if (far - 0.3).abs() < 1e-5));
        assert!(sinks(&keys, &flat, &flat, 0.1).is_empty() && sinks(&keys, &sunk, &sunk, 0.1).is_empty());
    }

    #[test]
    fn a_heel_goes_from_key_to_key() {
        let k = [(10, 0.0), (20, 0.06), (30, 0.06)];
        for (f, y) in [(15, 0.03), (25, 0.06), (33, 0.03)] {
            assert!((raised(&k, f, 6) - y).abs() < 1e-5, "frame {f}: {}", raised(&k, f, 6));
        }
        assert_eq!((raised(&k, 40, 6), raised(&k, 2, 6), raised(&[], 5, 6)), (0.0, 0.0, 0.0));
    }

    /// The last frame is the first one, and the body goes over the seam as fast as it came to it.
    #[test]
    fn a_loop_has_no_seam() {
        let (m, r) = person("round");
        let text = r#"{"loop":2.0,"keys":[{"t":0,"hips":[0.03,0.98,0],"hand.r":[-0.2,1.2,0.3],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":1.0,"hips":[-0.04,0.95,0],"hand.r":[-0.25,1.0,0.25],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}}]}"#;
        let s = make::Script::parse(text.as_bytes()).unwrap();
        assert!(s.round && s.keys.len() == 3 && s.keys[2].t == 2.0 && s.keys[2].hand_r == s.keys[0].hand_r);
        let (mo, _) = crate::fill::fill(
            &s.keys,
            &crate::fill::solve_keys(&s.keys),
            &crate::fill::Options {
                seed: 1,
                takes: 1,
                steps: 1,
                follow: 1.0,
                brain: crate::fill::Brain::Nobody,
                round: true,
            },
        )
        .unwrap();
        let mut c = crate::motion::apply(&m, &r, &mo[0], "round").unwrap();
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        let mut p = plan(&m, &r, &s.keys, &[0, 30, 60], Vec3::from(mo[0].root[0]), None, false);
        p.stand(
            feet::stands(&m, &r, &c, &[], &crate::fill::told(&s.keys, c.frames.len())),
            &Ground::of(&m, &r),
            r.height / 1.65,
        );
        solve_round(&m, &r, &mut c, &body, &fields, &p);
        assert!(crate::limb::is_loop(&c));
        let hand = r.get("hand.r").unwrap();
        let at = |f: usize| World::of(&m, &c.frames[f]).at(hand);
        assert!(at(0).distance(at(60)) < 1e-3, "{} m apart", at(0).distance(at(60)));
        let (last, first) = (at(60) - at(59), at(1) - at(0));
        assert!(
            (last - first).length() < 0.012,
            "over the seam the hand changes its speed by {} m in a frame",
            (last - first).length()
        );
    }

    /// While one foot is on a wall and the other one swings, nothing stands on the ground, and nothing has to: neither of them is pulled down to it.
    #[test]
    fn a_foot_on_a_wall_carries_the_body() {
        // The last ones are the key of the guide and the heights of the pelvis around it: legs that hardly reach the ground tangled there.
        for (body, up, hips) in [
            ("person", 0.5, 1.05),
            ("man", 0.5, 1.05),
            ("man", 0.8, 1.05),
            ("man", 0.6, 1.1),
            ("person", 0.6, 1.1),
            ("man", 0.6, 1.08),
            ("man", 0.6, 1.07),
        ] {
            let path = std::env::temp_dir().join(format!("untpose-wall-{body}-{up}-{hips}.glb"));
            demo::write(body, &path).unwrap();
            let m = Model::load(&path).unwrap();
            let r = Rig::detect(&m).unwrap();
            let (c, ..) = act(
                &m,
                &r,
                &format!(
                    r#"[{{"t":0,"hips":[0,1.0,0],"foot.l":{{"at":[0.1,0]}},"foot.r":{{"at":[-0.1,0]}}}},{{"t":0.5,"hips":[0,{hips},0],"foot.l":{{"at":[0.4,0.1],"up":{up},"side":90}}}},{{"t":0.8,"hips":[0,{hips},0],"foot.l":{{"at":[0.4,0.1],"up":{up},"side":90}}}},{{"t":1.2,"hips":[0,1.0,0.3],"foot.l":{{"at":[0.1,0.3]}},"foot.r":{{"at":[-0.1,0.3]}}}}]"#
                ),
            );
            let sole = feet::soles(&m, &r).into_iter().find(|s| s.side == 0).unwrap();
            let at: Vec<Vec3> = (15..=24).map(|f| sole.ball_at(&World::of(&m, &c.frames[f]))).collect();
            let far = at.iter().map(|p| p.distance(at[0])).fold(0.0, f32::max) / r.metre;
            assert!(far < 0.04, "{body}, {up} m up, pelvis at {hips}: the foot wanders {far:.3} m on the wall");
        }
    }

    /// Running along a wall, a push off it: the sole lies on what is beside the body, and stays there while both keys say so.
    #[test]
    fn a_sole_lies_flat_on_a_wall_beside_the_body() {
        for (side, x) in [(-90.0f32, -0.34f32), (90.0, 0.34)] {
            let (m, r) = person("wall");
            let (near, far) = if x < 0.0 { ("foot.r", "foot.l") } else { ("foot.l", "foot.r") };
            let (c, ..) = act(
                &m,
                &r,
                &format!(
                    r#"[{{"t":0,"hips":[0,0.97,0]}},{{"t":0.4,"hips":[0,1.0,0],"{near}":{{"at":[{x},0.1],"up":0.5,"side":{side}}},"{far}":{{"at":[{},0]}}}},{{"t":0.6,"hips":[0,1.0,0.05],"{near}":{{"at":[{x},0.1],"up":0.5,"side":{side}}},"{far}":{{"at":[{},0]}}}},{{"t":1.0,"hips":[0,0.97,0]}}]"#,
                    -0.1 * x.signum(),
                    -0.1 * x.signum()
                ),
            );
            let (bone, rest) = (r.get(near).unwrap(), World::of(&m, &m.rest()));
            let turn = Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
            let up = rest.rot(bone).inverse() * Vec3::Y;
            let sole = feet::soles(&m, &r).into_iter().find(|s| s.limb[2] == bone).unwrap();
            let at: Vec<(Vec3, Vec3)> = (12..=18)
                .map(|f| {
                    let w = World::of(&m, &c.frames[f]);
                    (sole.ball_at(&w), w.rot(bone) * up)
                })
                .collect();
            let away = turn * Vec3::X * -x.signum();
            assert!(
                at.iter().all(|a| a.1.dot(away) > 0.9),
                "{near} is {:.0} degrees off the wall",
                at.iter().map(|a| a.1.dot(away).clamp(-1.0, 1.0).acos()).fold(0.0, f32::max).to_degrees()
            );
            assert!(
                at.iter().all(|a| a.0.distance(at[0].0) < 0.03),
                "{near} wanders {:.3} m on the wall",
                at.iter().map(|a| a.0.distance(at[0].0)).fold(0.0, f32::max)
            );
        }
    }

    #[test]
    fn the_same_place_in_two_keys_keeps_a_hand_there() {
        let (m, r) = person("hold");
        let (c, ..) = act(
            &m,
            &r,
            r#"[{"t":0,"hips":[0,0.97,0],"hand.r":[-0.2,1.2,0.4]},{"t":0.8,"hips":[0.1,0.9,0],"chest_lean":20,"hand.r":[-0.2,1.2,0.4]},{"t":1.2,"hips":[0,0.97,0]}]"#,
        );
        let h = r.get("hand.r").unwrap();
        let at: Vec<Vec3> = c.frames[..=24].iter().map(|p| World::of(&m, p).at(h)).collect();
        assert!(
            at.iter().all(|x| x.distance(at[0]) < 0.03),
            "{:?}",
            at.iter().map(|x| x.distance(at[0])).fold(0.0, f32::max)
        );
    }

    /// Plays keys with the hands laid where they say.
    fn laid(m: &Model, r: &Rig, keys: &str) -> (Clip, Plan, Body) {
        let mut k = make::Script::parse(keys.as_bytes()).unwrap().keys;
        crate::places::find(m, r, &mut k).unwrap();
        let poses = crate::fill::solve_keys(&k);
        let (mo, _) = crate::fill::fill(
            &k,
            &poses,
            &crate::fill::Options {
                seed: 1,
                takes: 1,
                steps: 1,
                follow: 1.0,
                brain: crate::fill::Brain::Nobody,
                round: false,
            },
        )
        .unwrap();
        let mut c = crate::motion::apply(m, r, &mo[0], "move").unwrap();
        let body = Body::of(m, r);
        let fields = Fields::of(m, r, &body);
        let marks: Vec<usize> = k.iter().map(|x| ((x.t - k[0].t) * 30.0).round() as usize).collect();
        let mut p = plan(m, r, &k, &marks, Vec3::from(mo[0].root[0]), None, false);
        p.lays = lays(m, r, &body, &k, &marks);
        p.stand(
            feet::stands(m, r, &c, &[], &crate::fill::told(&k, c.frames.len())),
            &Ground::of(&m, &r),
            r.height / 1.65,
        );
        solve(m, r, &mut c, &body, &fields, &p);
        (c, p, body)
    }

    /// How far each hand is from its place at worst, in centimetres, and how deep an arm is in the thing.
    fn hold(m: &Model, r: &Rig, keys: &str) -> (f32, f32, Vec<String>) {
        let (c, p, body) = laid(m, r, keys);
        let (far, when) = p
            .lays
            .iter()
            .flat_map(|(a, z, l)| {
                let c = &c;
                (*a..=*z).map(move |f| {
                    let w = World::of(m, &c.frames[f]);
                    let (x, y) = (w.m[l.hand].transform_point3(l.at), l.goal(&w));
                    (
                        x.distance(y),
                        format!(
                            "frame {f} {} at {x:.2} not {y:.2}, elbow {:.2}, shoulder {:.2}",
                            m.nodes[l.hand].name,
                            w.at(l.arm[1]),
                            w.at(l.arm[0])
                        ),
                    )
                })
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        let bad: Vec<_> = check::run(m, r, &c, &body)
            .into_iter()
            .filter(|p| {
                p.unit == "cm"
                    && (p.part.contains("Thing") && p.into.as_ref().is_some_and(|x| x.contains("arm"))
                        || p.into.as_deref() == Some("Thing"))
            })
            .collect();
        (
            far * 100.0,
            bad.iter().map(|p| p.amount).fold(0.0, f32::max),
            std::iter::once(when)
                .chain(bad.iter().map(|p| format!("frame {} {} in {:?} {:.1}", p.frame, p.part, p.into, p.amount)))
                .collect(),
        )
    }

    /// Eighteen things and tilts; half a minute, so only when asked: cargo test --release any_thing -- --ignored --nocapture
    #[test]
    #[ignore = "takes half a minute"]
    fn any_thing_can_be_held() {
        use rayon::prelude::*;
        let lute: &[(f32, f32)] = &[(-0.2, 0.05), (-0.12, 0.17), (0.12, 0.13), (0.18, 0.025), (0.8, 0.025)];
        let bar: &[(f32, f32)] = &[(-0.4, 0.05), (0.4, 0.05)];
        let club: &[(f32, f32)] = &[(-0.4, 0.09), (0.0, 0.05), (0.5, 0.02)];
        let mut all = Vec::new();
        for (n, rings, mid) in [("lute", lute, 0.12), ("bar", bar, 0.0), ("club", club, 0.05)] {
            for tilt in [62.0f32, 90.0, 40.0] {
                for side in [1.0f32, -1.0] {
                    all.push((n, rings, tilt * side, -mid * side, side));
                }
            }
        }
        let out: Vec<String> = all.par_iter().map(|(n, rings, tilt, x, side)| {
            let (mut m, r) = person(&format!("grid{n}{tilt}{}", std::process::id()));
            demo::hang(&mut m, &r, rings, *tilt, Vec3::new(*x, 0.08, 0.2));
            let r = Rig::detect(&m).unwrap();
            let (h, l) = if *side > 0.0 { ("l", "r") } else { ("r", "l") };
            let swap = *n == "bar" && *side < 0.0;
            let (near, far, lie) = if swap { (0.4, 0.25, 0.75) } else { (0.6, 0.78, 0.25) };
            let key = |t: f32, sway: f32, u: f32| format!(r#"{{"t":{t},"hips":[{sway},0.98,0],"touch.{h}":"Thing:{u}:under","touch.{l}":"Thing:{lie}:front","foot.l":{{"at":[0.13,0.04]}},"foot.r":{{"at":[-0.13,-0.02]}}}}"#);
            let (off, deep, said) = hold(&m, &r, &format!("[{},{},{}]", key(0.0, 0.0, far), key(1.0, 0.03, near), key(2.0, -0.03, far)));
            if off > 4.0 { eprintln!("BAD {n}{tilt:.0} {}", said[0]); }
            format!("{n}{tilt:.0}:{off:.1}/{deep:.1}")
        }).collect();
        eprintln!("GRID {}", out.join(" "));
        assert!(out.iter().all(|x| x.split([':', '/']).nth(1).unwrap().parse::<f32>().unwrap() < 4.0));
    }

    #[test]
    fn hands_stay_on_a_thing_whatever_it_is_and_whoever_plays_it() {
        // A thing with a neck to the left, the same one for a left-handed player, and a plain thick bar carried level.
        let lute: &[(f32, f32)] = &[(-0.2, 0.05), (-0.12, 0.17), (0.12, 0.13), (0.18, 0.025), (0.8, 0.025)];
        let bar: &[(f32, f32)] = &[(-0.4, 0.05), (0.4, 0.05)];
        for (name, rings, tilt, x, near, far, hold_, lie) in [
            ("lute", lute, 62.0, -0.12, 0.6, 0.78, "l", "r"),
            ("lute of a left-handed player", lute, -62.0, 0.12, 0.6, 0.78, "r", "l"),
            ("bar", bar, 90.0, 0.0, 0.7, 0.85, "l", "r"),
        ] {
            let (mut m, r) = person(&format!("thing{tilt}{x}"));
            demo::hang(&mut m, &r, rings, tilt, Vec3::new(x, 0.08, 0.2));
            let r = Rig::detect(&m).unwrap();
            let key = |t: f32, sway: f32, u: f32| {
                format!(
                    r#"{{"t":{t},"hips":[{sway},0.98,0],"touch.{hold_}":"Thing:{u}:under","touch.{lie}":"Thing:0.25:front","foot.l":{{"at":[0.13,0.04]}},"foot.r":{{"at":[-0.13,-0.02]}}}}"#
                )
            };
            let (off, deep, bad) = hold(
                &m,
                &r,
                &format!(
                    "[{},{},{},{}]",
                    key(0.0, 0.0, far),
                    key(1.0, 0.03, near),
                    key(2.0, -0.03, near),
                    key(3.0, 0.02, far)
                ),
            );
            assert!(
                off < 4.0 && deep < 2.5,
                "{name}: a hand is {off:.1} cm off its place, an arm {deep:.1} cm in it {bad:?}"
            );
        }
    }

    #[test]
    fn a_straight_arm_does_not_wind_up_the_back() {
        let (m, r) = person("windup");
        // Both elbows are bent a little the wrong way, as in a bad recording. Nothing else is wrong with this body.
        let mut p = m.rest();
        for side in ["l", "r"] {
            let (arm, fore) = (r.get(&format!("arm.{side}")).unwrap(), r.get(&format!("forearm.{side}")).unwrap());
            let w = World::of(&m, &p);
            crate::limb::set_rot(
                &m,
                &mut p,
                &w,
                fore,
                Quat::from_axis_angle(w.rot(arm) * r.hinge[&arm], 0.35) * w.rot(fore),
            );
        }
        let mut c = Clip::new("stiff", 30.0, vec![p; 24]);
        let body = Body::of(&m, &r);
        let chest = r.get("chest").unwrap();
        let was = World::of(&m, &c.frames[12]).rot(chest);
        solve_long(&m, &r, &mut c, &body, &Fields::of(&m, &r, &body));
        let turned = World::of(&m, &c.frames[12]).rot(chest).angle_between(was).to_degrees();
        assert!(turned < 4.0, "the chest turned by {turned:.0} degrees");
    }

    #[test]
    fn arms_give_way_to_legs() {
        let (m, r) = person("yield");
        // Both arms hang so far inwards that the hands are in the thighs. Alike on both sides, so nothing else moves the legs.
        let mut p = m.rest();
        let at = |p: &Pose, x: &str| World::of(&m, p).at(r.get(x).unwrap());
        for side in ["l", "r"] {
            let w = World::of(&m, &p);
            let (arm, hand) = (r.get(&format!("arm.{side}")).unwrap(), r.get(&format!("hand.{side}")).unwrap());
            let down = at(&p, &format!("shin.{side}")) - w.at(arm);
            crate::limb::set_rot(
                &m,
                &mut p,
                &w,
                arm,
                Quat::from_rotation_arc((w.at(hand) - w.at(arm)).normalize(), down.normalize()) * w.rot(arm),
            );
        }
        let wide = |p: &Pose| at(p, "shin.l").distance(at(p, "shin.r"));
        let was = wide(&p);
        let mut c = Clip::new("hang", 30.0, vec![p; 30]);
        let body = Body::of(&m, &r);
        let deep = |c: &Clip| {
            check::run(&m, &r, c, &body)
                .iter()
                .filter(|p| p.part.contains("hand") && p.into.as_ref().is_some_and(|x| x.contains("thigh")))
                .map(|p| p.amount)
                .fold(0.0, f32::max)
        };
        assert!(deep(&c) > 3.0, "the hands have to begin in the thighs: {}", deep(&c));
        solve_long(&m, &r, &mut c, &body, &Fields::of(&m, &r, &body));
        let moved = (wide(&c.frames[15]) - was).abs() * 100.0;
        assert!(
            deep(&c) < 1.5 && moved < 1.5,
            "the hands are still {:.1} cm deep, the knees moved {moved:.1} cm",
            deep(&c)
        );
    }

    #[test]
    fn a_standing_foot_does_not_slide() {
        let (m, r) = person("feet");
        let (c, ..) = act(
            &m,
            &r,
            r#"[{"t":0,"hips":[0,0.95,0],"foot.l":{"at":[0.12,0.1]},"foot.r":{"at":[-0.12,-0.1]}},{"t":0.5,"hips":[0.08,0.8,0.1],"hips_yaw":40,"foot.l":{"at":[0.12,0.1]},"foot.r":{"at":[-0.12,-0.1]}},{"t":1,"hips":[0,0.95,0],"foot.l":{"at":[0.12,0.1]},"foot.r":{"at":[-0.12,-0.1]}}]"#,
        );
        for s in feet::soles(&m, &r) {
            let at: Vec<Vec3> = c.frames.iter().map(|p| s.ball_at(&World::of(&m, p))).collect();
            assert!(
                at.iter().all(|x| x.distance(at[0]) < 0.012),
                "{:?}",
                at.iter().map(|x| x.distance(at[0])).fold(0.0, f32::max)
            );
        }
    }
}

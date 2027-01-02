//! What a motion has to do: the wishes of the keys, of standing feet and of hands that lie somewhere.
use crate::{
    feet,
    field::Fields,
    field::bit,
    hand::Hand,
    limb::{World, smooth},
    model::Clip,
    model::Model,
    prop::Prop,
    rest,
    rig::Rig,
    room::Ground,
    solve::Key,
    touch::Body,
    touch::Kind,
};
use glam::{Quat, Vec3};
use rayon::prelude::*;

pub struct Point {
    pub frame: usize,
    pub bone: usize,
    pub at: Vec3,
    pub to: Vec3,
    pub weight: f32,
    /// So far from the place it may be without being pulled.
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
    pub hand: usize,
    pub at: Vec3,
    pub axis: Vec3,
    pub thing: usize,
    pub down: Vec3,
}

/// A place in the room, or one that hangs on a bone.
pub type Seen = (Option<usize>, Vec3);

/// What the motion has to do. Everything it leaves open stays as the source moves.
#[derive(Default)]
pub struct Plan {
    pub points: Vec<Point>,
    pub axes: Vec<Axis>,
    /// How high a standing heel is raised by the keys that speak of the foot: frame and height, left and right. Below zero it is
    /// the toes that are up, by so much, and the heel stands.
    pub heels: [Vec<(usize, f32)>; 2],
    /// An arm that hangs swings: the hand, and in every frame how far it is from where it would come to rest.
    pub sway: Vec<(usize, Vec<Vec3>)>,
    /// Frame, what the eyes come from and what they go to, how far on the way, how firmly.
    pub looks: Vec<(usize, [Seen; 2], f32, f32)>,
    pub stands: Vec<Stand>,
    /// A foot against a wall: it carries the body as one on the ground does.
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
    /// How high the feet of a recorded person are over where they stand, by frame, left and right, as a share of the height of the pelvis: a foot that
    /// slides or turns on its ball stands nowhere and is on the ground all the same.
    pub over: Vec<[f32; 2]>,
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

/// How much higher than the recorded person had it a foot may be, as a share of the height of the pelvis: shoes and floors differ, and who walks with feet
/// that low needs room to swing them.
const SPARE: f32 = 0.03;

/// How high the pelvis comes on the tips of the toes, as a share of its height.
const TIPTOE: f32 = 1.12;

/// People who stand quite still in a recording have their heels up by so much, as a part of a body of 1.65 m: rest poses and shoes are not exact.
const QUIET: f32 = 0.015;

impl Plan {
    /// The heels a recorded person has up while the ball stands, as in a cross or on tiptoe, for feet the keys say nothing of. Only the ball of a standing
    /// foot is held, so the heel came down. Of somebody on the way to the ground nothing is said: the feet are under and over each other there.
    pub fn heels_up(&mut self, m: &Model, r: &Rig, c: &Clip) {
        let (rest, unit, hips) = (World::of(m, &m.rest()), r.unit(), r.roles["hips"]);
        let worlds: Vec<World> = c.frames.iter().map(|p| World::of(m, p)).collect();
        let stands = |w: &World| smooth(((w.at(hips).y - r.floor) / r.hip_height - 0.65) / 0.15);
        for sole in feet::soles(m, r) {
            if !self.heels[sole.side].is_empty() {
                continue;
            }
            let over = |w: &World| sole.heel_at(w).y - sole.ball_at(w).y;
            let up = |w: &World| {
                let x = over(w) - over(&rest);
                x * smooth((x / unit - QUIET) / QUIET) * stands(w)
            };
            self.heels[sole.side] = worlds.iter().map(up).enumerate().collect();
        }
    }
    /// The height over the ground that is too much for a foot in this frame, as a share of the height of the pelvis.
    pub fn too_high(&self, f: usize, side: usize) -> f32 {
        self.over.get(f).map_or(f32::INFINITY, |x| x[side] + SPARE)
    }
    /// A jump may be told by the pelvis alone: where a key has it higher than tiptoes reach and higher than the recorded person had it, the feet leave the
    /// ground before that key and come back behind it, and nobody was recorded doing so. Who only straightens up keeps the feet where they were, and so does
    /// everybody more than `long` away. `pelvis` is that of the recorded person, as a share of the height of the pelvis.
    pub fn over_lets_jump(&mut self, r: &Rig, pelvis: &[f32], long: usize, marks: &[usize]) {
        let mut told: Vec<(usize, bool)> = self
            .points
            .iter()
            .filter(|p| p.name == "hips")
            .filter_map(|p| {
                let high = (p.to.y - r.floor) / r.hip_height;
                Some((p.frame, high >= TIPTOE && high - pelvis.get(p.frame)? >= SPARE))
            })
            .collect();
        told.sort_unstable();
        // Who is up in two keys in a row, lifted or floating, is up all the way between them. Past a key that says nothing of the pelvis the recording goes on.
        let next = |a: usize, b: usize| !marks.iter().any(|k| a < *k && *k < b);
        let stays = told.windows(2).filter(|k| k[0].1 && k[1].1 && next(k[0].0, k[1].0)).map(|k| (k[0].0, k[1].0));
        let free: Vec<(usize, usize)> =
            told.iter().filter(|k| k.1).map(|k| (k.0.saturating_sub(long), k.0 + long)).chain(stays).collect();
        for (from, to) in free {
            self.over.iter_mut().take(to + 1).skip(from).for_each(|x| *x = [f32::INFINITY; 2]);
        }
    }
    /// A foot the keys speak of goes where they say, and so does one between two keys that both do.
    pub fn over_gives_way(&mut self, near: usize, marks: &[usize]) {
        for (side, name) in ["foot.l", "foot.r"].iter().enumerate() {
            let told: Vec<usize> = self.points.iter().filter(|p| p.name == *name).map(|p| p.frame).collect();
            let both =
                |f: usize| marks.windows(2).any(|w| w[0] <= f && f <= w[1] && w.iter().all(|k| told.contains(k)));
            for (f, x) in self.over.iter_mut().enumerate() {
                if told.iter().any(|t| t.abs_diff(f) < near) || both(f) {
                    x[side] = f32::INFINITY;
                }
            }
        }
    }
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
                !told
                    .iter()
                    .any(|(b, from, to)| f + near >= *from && f <= to + near && m.up(*b).take(3).any(|k| k == x.bone))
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
                    (self.lying(p, h).distance(self.lying(q, g)) > 0.06 * k).then_some((p, h, q.to, g.to))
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
                    let s = smooth(u);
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
                    // Toes that are up when the heel comes down were up already on the way.
                    let early = if heel_to.y < ball_to.y - 0.02 * k { smooth((u * 1.5).min(1.0)) } else { s };
                    let back = (heel.to - ball.to).lerp(heel_to - ball_to, early);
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

    /// Where the ball of a foot would be if it lay flat on its heel: a foot that lets go its toes stays where it is.
    fn lying(&self, ball: &Point, heel: &Point) -> Vec3 {
        let side = usize::from(ball.name == "foot.r");
        let up = self.heels[side].iter().find(|x| x.0 == ball.frame).map_or(0.0, |x| -x.1.min(0.0));
        if up == 0.0 {
            return ball.to;
        }
        let way = ball.to - heel.to;
        heel.to.with_y(ball.to.y - up) + way.with_y(0.0).normalize_or_zero() * way.length()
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
                smooth(u)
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
        let (rest, unit) = (World::of(m, &m.rest()), r.unit());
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
            if let (Some(s), Some(way)) = (&self.second, blades.iter().find(|b| b.0 == p.frame))
                && let Some(o) = limbs.iter().find(|x| x[2] == s.hand && x[2] != p.bone)
            {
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
                .windows(2)
                .filter(|p| p[0].name == name && p[0].frame >= from && p[0].frame <= to)
                .map(|p| (p[0].frame, self.lying(&p[0], &p[1])))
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
                                .filter(|x| x.skin.is_empty() && m.up(x.node).any(|b| b == h.bone))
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
                                out.push((g, g, was.toward(&l, smooth(u))));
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
    let turn = r.facing();
    let floor = rest.at(hips).y - r.hip_height;
    let to = Reader { m, r, rest, hips, turn, k: r.hip_height, floor, start };
    let mut p = Plan { apart, ..Default::default() };
    // Where each foot stood last: a foot that stays on its spot turns on its ball, not around its middle.
    let mut stood: [Option<([f32; 2], Vec3)>; 2] = [None; 2];
    for (key, &frame) in keys.iter().zip(marks) {
        to.spots(&mut p, key, frame);
        to.aims(&mut p, key, frame, thing);
        to.feet(&mut p, key, frame, &mut stood);
    }
    if !apart {
        for (x, at) in keys.windows(2).zip(marks.windows(2)) {
            to.stays(&mut p, x, at);
        }
        for (x, at) in keys.windows(2).zip(marks.windows(2)) {
            to.stays_on_the_wall(&mut p, x, at);
        }
        for (x, at) in keys.windows(2).zip(marks.windows(2)) {
            to.goes_on_pointing(&mut p, x, at);
        }
        if let Some(node) = thing {
            to.blade(&mut p, keys, marks, node);
        }
    }
    to.looks(&mut p, keys, marks);
    p
}

/// Reads keys for one body: where a place that a key names is for it, and which way it means.
struct Reader<'a> {
    m: &'a Model,
    r: &'a Rig,
    rest: World,
    hips: usize,
    turn: Quat,
    /// A metre of the keys, in units of the model.
    k: f32,
    floor: f32,
    start: Vec3,
}

impl Reader<'_> {
    fn place(&self, p: [f32; 3]) -> Vec3 {
        let d = Vec3::from(p) - Vec3::new(self.start.x, 0.0, self.start.z);
        self.turn * (d * self.k) + Vec3::new(self.rest.at(self.hips).x, self.floor, self.rest.at(self.hips).z)
    }
    fn local(&self, bone: usize, v: Vec3) -> Vec3 {
        self.rest.rot(bone).inverse() * v
    }
    fn aim(&self, yaw: f32, lean: f32) -> Vec3 {
        let (y, l) = (yaw.to_radians(), lean.to_radians());
        self.turn * Vec3::new(y.sin() * l.cos(), -l.sin(), y.cos() * l.cos())
    }

    /// Where the pelvis, the head, hands, elbows and knees should be.
    fn spots(&self, p: &mut Plan, key: &Key, frame: usize) {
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
            let (Some(to), Some(bone)) = (to, self.r.get(role)) else { continue };
            if name == "hand.l" && key.touch_l.is_some() || name == "hand.r" && key.touch_r.is_some() {
                continue;
            }
            let mut to = self.place(to);
            // The head is as far from the pelvis as it is on this body.
            if let (Some(hips_at), Some(h)) = (key.hips, key.head.filter(|_| name == "head")) {
                to = self.place(hips_at)
                    + self.turn
                        * (Vec3::from(h) - Vec3::from(hips_at))
                        * self.rest.at(self.hips).distance(self.rest.at(bone))
                        / HEAD;
            }
            p.points.push(Point { frame, bone, at: Vec3::ZERO, to, weight, slack: 0.0, name: name.into() });
        }
    }

    /// Which way the trunk, the hands and a blade should look.
    fn aims(&self, p: &mut Plan, key: &Key, frame: usize, thing: Option<usize>) {
        let mut axis = |bone: Option<usize>, v: Vec3, to: Vec3, weight: f32| {
            if let Some(bone) = bone {
                p.axes.push(Axis { frame, bone, at: self.local(bone, v), to: to.normalize_or(v), weight });
            }
        };
        if key.hips_yaw.is_some() || key.hips_lean.is_some() {
            axis(
                Some(self.hips),
                self.r.forward,
                self.aim(key.hips_yaw.unwrap_or(0.0), key.hips_lean.unwrap_or(0.0)),
                4.0,
            );
        }
        if key.chest_yaw.is_some() || key.chest_lean.is_some() {
            axis(
                self.r.get("chest"),
                self.r.forward,
                self.aim(key.chest_yaw.or(key.hips_yaw).unwrap_or(0.0), key.chest_lean.unwrap_or(0.0)),
                4.0,
            );
        }
        if let Some(s) = key.chest_side {
            axis(
                self.r.get("chest"),
                self.turn * Vec3::X,
                self.turn
                    * Quat::from_rotation_y(key.chest_yaw.or(key.hips_yaw).unwrap_or(0.0).to_radians())
                    * Quat::from_rotation_z(-s.to_radians())
                    * Vec3::X,
                3.0,
            );
        }
        for (s, fingers, palm) in [('l', key.fingers_l, key.palm_l), ('r', key.fingers_r, key.palm_r)] {
            let Some(h) = Hand::of(self.m, self.r, s) else { continue };
            if let Some(d) = fingers {
                axis(Some(h.bone), h.along, self.turn * Vec3::from(d), 5.0);
            }
            if let Some(d) = palm {
                axis(Some(h.bone), h.palm, self.turn * Vec3::from(d), 4.0);
            }
        }
        if let (Some(d), Some(node)) = (key.blade, thing) {
            p.axes.push(Axis {
                frame,
                bone: node,
                at: Vec3::Y,
                to: (self.turn * Vec3::from(d)).normalize_or(Vec3::Y),
                weight: 6.0,
            });
        }
    }

    fn feet(&self, p: &mut Plan, key: &Key, frame: usize, stood: &mut [Option<([f32; 2], Vec3)>; 2]) {
        let soles = feet::soles(self.m, self.r);
        for (i, f) in [key.foot_l, key.foot_r].into_iter().enumerate() {
            let (Some(f), Some(s)) = (f, soles.iter().find(|s| s.side == i)) else { continue };
            let (ball, heel) = (s.ball_at(&self.rest), s.heel_at(&self.rest));
            let long = Vec3::new(ball.x - heel.x, 0.0, ball.z - heel.z).length();
            let tipped = self.turn * f.turn();
            let (way, tip) = (tipped * Vec3::Z, self.turn * f.tip());
            let mid = self.place([f.at[0], 0.0, f.at[1]]) + Vec3::Y * f.up * self.k;
            let mut at = mid + way * long * 0.5;
            if f.stands() {
                match stood[i] {
                    Some((spot, ball))
                        if !p.apart
                            && (ball.y - at.y).abs() < 0.02 * self.k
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
                p.heels[i].push((frame, long * raise.sin()));
            }
            // The heel comes up over the ball, the toes come up over the heel.
            let toes = if f.stands() { (-raise).max(0.0) } else { 0.0 };
            let at = at - way * long * (1.0 - toes.cos()) + Vec3::Y * long * toes.sin();
            let bone = s.limb[2];
            let name = if i == 0 { "foot.l" } else { "foot.r" };
            p.points.push(Point {
                frame,
                bone,
                at: s.ball,
                to: Vec3::new(at.x, at.y - self.floor + ball.y, at.z) + tip * (ball.y - self.floor),
                weight: 30.0,
                slack: 0.0,
                name: name.into(),
            });
            let back = at - way * long * raise.cos();
            p.points.push(Point {
                frame,
                bone,
                at: s.heel,
                to: Vec3::new(back.x, at.y - self.floor + heel.y + long * raise.sin(), back.z)
                    + tip * (heel.y - self.floor + long * raise.sin()),
                weight: 15.0,
                slack: 0.0,
                name: String::new(),
            });
            p.axes.push(Axis {
                frame,
                bone,
                at: self.local(bone, self.turn * Vec3::X),
                to: tipped * Vec3::X,
                weight: 3.0,
            });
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

    /// The same place in two keys in a row keeps a hand there, as it keeps a foot. The pelvis of somebody who sits, kneels or only stands
    /// stays too, but it is never dead still.
    fn stays(&self, p: &mut Plan, x: &[Key], at: &[usize]) {
        for (role, a, b) in
            [("hand.l", x[0].hand_l, x[1].hand_l), ("hand.r", x[0].hand_r, x[1].hand_r), ("hips", x[0].hips, x[1].hips)]
        {
            let (Some(a), Some(b), Some(bone)) = (a, b, self.r.get(role)) else { continue };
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
                    to: self.place(a).lerp(self.place(b), u),
                    weight: if still { 16.0 } else { 10.0 },
                    slack: if still { 0.015 * self.k } else { 0.0 },
                    name: String::new(),
                });
            }
        }
    }

    /// A foot that lies against a wall on the same spot in both keys stays there as well. One that is only held in the air goes on as it always did.
    fn stays_on_the_wall(&self, p: &mut Plan, x: &[Key], at: &[usize]) {
        for (foot, name, a, b) in [(0, "foot.l", x[0].foot_l, x[1].foot_l), (1, "foot.r", x[0].foot_r, x[1].foot_r)] {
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

    /// Hands that stay go on pointing where both keys say they point.
    fn goes_on_pointing(&self, p: &mut Plan, x: &[Key], at: &[usize]) {
        for (s, a, b, ways) in [
            ('l', x[0].hand_l, x[1].hand_l, [(x[0].fingers_l, x[1].fingers_l), (x[0].palm_l, x[1].palm_l)]),
            ('r', x[0].hand_r, x[1].hand_r, [(x[0].fingers_r, x[1].fingers_r), (x[0].palm_r, x[1].palm_r)]),
        ] {
            let (Some(a), Some(b), Some(h)) = (a, b, Hand::of(self.m, self.r, s)) else { continue };
            if Vec3::from(a).distance(b.into()) > 0.05 {
                continue;
            }
            for ((from, to), v) in ways.into_iter().zip([h.along, h.palm]) {
                let (Some(from), Some(to)) = (from, to) else { continue };
                let [from, to] = [from, to].map(|x| Vec3::from(x).normalize_or(Vec3::Y));
                for frame in at[0] + 1..at[1] {
                    p.axes.push(Axis {
                        frame,
                        bone: h.bone,
                        at: self.local(h.bone, v),
                        to: self.turn * from.slerp(to, (frame - at[0]) as f32 / (at[1] - at[0]) as f32),
                        weight: 4.0,
                    });
                }
            }
        }
    }

    /// A blade turns from key to key.
    fn blade(&self, p: &mut Plan, keys: &[Key], marks: &[usize], node: usize) {
        let told: Vec<(usize, Vec3)> = keys
            .iter()
            .zip(marks)
            .filter_map(|(k, f)| Some((*f, self.turn * Vec3::from(k.blade?).normalize_or_zero())))
            .collect();
        for x in told.windows(2) {
            for f in x[0].0 + 1..x[1].0 {
                let u = (f - x[0].0) as f32 / (x[1].0 - x[0].0) as f32;
                p.blades.push((f, node, x[0].1.slerp(x[1].1, smooth(u))));
            }
        }
    }

    /// The eyes go from one thing to the next; between two looks they are on the way.
    fn looks(&self, p: &mut Plan, keys: &[Key], marks: &[usize]) {
        let looks: Vec<(usize, Seen)> = keys
            .iter()
            .zip(marks)
            .filter_map(|(k, f)| {
                Some((
                    *f,
                    match k.look.as_ref()? {
                        crate::solve::Look::Point(p) => (None, self.place(*p)),
                        crate::solve::Look::At(_) => {
                            let (b, x) = k.look_on?;
                            (Some(b), x)
                        }
                    },
                ))
            })
            .collect();
        if p.apart {
            p.looks = looks.into_iter().map(|x| (x.0, [x.1; 2], 1.0, 2.5)).collect();
            return;
        }
        for x in looks.windows(2) {
            for f in x[0].0..x[1].0 {
                let u = (f - x[0].0) as f32 / (x[1].0 - x[0].0) as f32;
                let near = (u.min(1.0 - u) * 4.0).min(1.0);
                p.looks.push((f, [x[0].1, x[1].1], smooth(u), 2.5 - 1.7 * near));
            }
        }
        if let Some(x) = looks.last() {
            p.looks.push((x.0, [x.1; 2], 1.0, 2.5));
        }
    }
}

//! Finds what the eye misses on a sheet of frames: sliding feet, sudden jumps, body and cloth going through each other.
use crate::{
    air, balance, feet, joint,
    limb::World,
    model::{Clip, Model, main_bone},
    rig::Rig,
    touch::{self, Body, Kind},
};
use glam::Vec3;
use rayon::prelude::*;

#[derive(serde::Serialize)]
pub struct Problem {
    pub what: &'static str,
    pub part: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    pub frame: usize,
    pub frames: usize,
    pub amount: f32,
    pub unit: &'static str,
    pub hint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bone: Option<String>,
    #[serde(skip)]
    pub at: Vec3,
    /// A stretch that needs more time: from, to in seconds, and how many times as long.
    #[serde(skip)]
    pub time: Option<(f32, f32, f32)>,
}

/// A clip under examination, with every frame of it worked out.
struct Exam<'a> {
    m: &'a Model,
    r: &'a Rig,
    c: &'a Clip,
    body: &'a Body,
    w: Vec<World>,
    soles: &'a [feet::Sole],
    /// Everything is told in centimetres of a real room, whatever the units of the file are.
    cm: f32,
    /// How far the recorded person drags a foot from every frame to the next; empty when nobody knows.
    drags: &'a [[f32; 2]],
}

pub fn run(m: &Model, r: &Rig, c: &Clip, body: &Body) -> Vec<Problem> {
    run_beside(m, r, c, body, &[])
}

/// The same for a clip whose recording is at hand: what the person did is no flaw. `drags` is how far that one drags a foot along the ground from every frame
/// to the next, left and right, in heights of the pelvis.
pub fn run_beside(m: &Model, r: &Rig, c: &Clip, body: &Body, drags: &[[f32; 2]]) -> Vec<Problem> {
    // A clip that runs in place is judged on the ground that moves under it.
    let way = feet::treadmill(m, r, c);
    let mut along = c.with(c.frames.clone());
    if let Some(w) = &way {
        feet::walk_along(m, r, &mut along, w, 1.0);
    }
    let c = &along;
    let w: Vec<World> = c.frames.par_iter().map(|p| World::of(m, p)).collect();
    let n = w.len();
    let x = Exam { m, r, c, body, w, soles: feet::soles(m, r), cm: 100.0 / r.metre, drags };
    let mut out = [
        x.feet(),
        x.joints(),
        x.second_hand(),
        x.floating(),
        x.balance(),
        x.shakes(),
        x.twitches(),
        x.jumps(),
        x.haste(),
        x.quick_falls(),
        x.room(),
        x.held_things(),
        x.itself(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<Problem>>();
    // Pictures are taken of the clip as it is.
    if let Some(g) = &way {
        for p in &mut out {
            p.at -= g[p.frame.min(n - 1)];
        }
    }
    for p in &mut out {
        p.hint = advice(&c.origin.by, &p.hint);
    }
    out.sort_by(|a, b| b.weight().total_cmp(&a.weight()));
    out
}

/// Advice for what this clip is: keys can only be changed where there are keys, and what was cleaned is not cleaned again.
fn advice(by: &str, hint: &str) -> String {
    match by {
        "move" => hint.replace("run fix; if it stays, ", "").replace("run fix, or ", ""),
        "fix" => {
            "it is in the clip itself; another recording, another --seed of walk, or a new motion with move".to_owned()
        }
        // Its steps have been through the calculation that fix would send them to.
        "walk" if hint.starts_with("run fix") || hint.starts_with("keys do not move") => {
            "another --seed may help; paws that slip by a few centimetres are a known fault".to_owned()
        }
        _ => {
            let h = hint.split_once("; if it stays").or(hint.split_once(", or ")).map_or(hint, |x| x.0);
            if h.starts_with("run fix") { "run fix".to_owned() } else { hint.to_owned() }
        }
    }
}

impl Exam<'_> {
    /// How much of the weight a foot carries. A trailing foot without weight on it may drag along, a loaded one may not.
    fn load(&self, name: &str, f: usize) -> f32 {
        let (m, r, w, soles) = (self.m, self.r, &self.w, self.soles);
        let Some(k) = soles.iter().position(|s| m.nodes[s.limb[2]].name == name) else { return 1.0 };
        let Some(o) = soles.get(1 - k.min(1)).filter(|_| soles.len() == 2) else { return 1.0 };
        let (a, b) = (soles[k].ball_at(&w[f]), o.ball_at(&w[f]));
        if o.lowest(&w[f]) > r.hip_height * 0.03 {
            return 1.0;
        }
        let (d, c) = (a - b, air::centre(r, &w[f]) - b);
        let long = d.x * d.x + d.z * d.z;
        if long < (r.hip_height * 0.12).powi(2) {
            return 1.0;
        }
        if (c.x * d.x + c.z * d.z) / long < 0.42 { 0.3 } else { 1.0 }
    }

    /// Feet that travel while they are down, and feet under the ground.
    fn feet(&self) -> Vec<Problem> {
        let (m, r, c, w, n, cm, soles) = (self.m, self.r, self.c, &self.w, self.w.len(), self.cm, self.soles);
        let mut out = Vec::new();
        let low = |points: &[(usize, Vec3)], f: usize| {
            points
                .iter()
                .map(|(b, p)| w[f].m[*b].transform_point3(*p))
                .min_by(|a, b| a.y.total_cmp(&b.y))
                .unwrap_or_default()
        };
        let ground = crate::room::Ground::of(m, r);
        // Who crawls or lies drags the feet along; the weight is elsewhere.
        let carried: Vec<bool> = w
            .iter()
            .map(|w| {
                w.at(r.roles["hips"]).y - r.floor < r.hip_height * 0.7 && !crate::rest::carries(m, r, w).is_empty()
            })
            .collect();
        for (name, points) in touching(m, r) {
            let at: Vec<Vec3> = (0..n).map(|f| low(&points, f)).collect();
            // From here on the height is counted from what is under it, a step or the floor.
            let near = r.floor + r.hip_height * 0.022;
            let high = |x: Vec3| x.y - (ground.at(x) - r.floor);
            // A tip that rests on the ground for a while may roll, but not travel.
            let (mut worst, mut f) = ((0.0f32, 0), 0);
            while f < n {
                if high(at[f]) > near {
                    f += 1;
                    continue;
                }
                let a = f;
                while f + 1 < n && high(at[f + 1]) <= near {
                    f += 1;
                }
                if (f - a) as f32 >= c.fps * 0.1 {
                    let side = soles.iter().find(|s| m.nodes[s.limb[2]].name == name).map(|s| s.side);
                    let dragged =
                        |k: usize| side.and_then(|s| Some(self.drags.get(k)?[s] * r.hip_height)).unwrap_or(0.0);
                    // A foot that turns on its ball or rolls over its toes has a spot that stays; one that slides has none.
                    let steps: Vec<f32> = (a..f)
                        .map(|k| {
                            let still = points
                                .iter()
                                .filter_map(|(bone, p)| {
                                    let (x, y) =
                                        (w[k].m[*bone].transform_point3(*p), w[k + 1].m[*bone].transform_point3(*p));
                                    (high(x) <= near).then(|| Vec3::new(y.x - x.x, 0.0, y.z - x.z).length())
                                })
                                .fold(f32::MAX, f32::min);
                            if still == f32::MAX {
                                0.0
                            } else {
                                if carried[k] { 0.0 } else { (still * self.load(&name, k) - dragged(k)).max(0.0) }
                            }
                        })
                        .collect();
                    let way: f32 = steps.iter().filter(|d| **d * c.fps > r.hip_height * 0.12).sum();
                    // Step by step a slow slide is lost in the noise, and a foot without weight counts for less. From the first frame of the
                    // stand to its last neither hides it. A little of that is allowed: whoever stands for long shifts about.
                    let far = points
                        .iter()
                        .map(|(bone, p)| [a, f].map(|k| w[k].m[*bone].transform_point3(*p)))
                        .filter(|x| x.iter().all(|x| high(*x) <= near))
                        .map(|[x, y]| Vec3::new(y.x - x.x, 0.0, y.z - x.z).length())
                        .fold(f32::MAX, f32::min);
                    let far = if far < f32::MAX { far - (a..f).map(dragged).sum::<f32>() } else { far };
                    let slow = far < f32::MAX && far > r.hip_height * 0.1 && !carried[a..=f].contains(&true);
                    let way = if slow { way.max(far) } else { way };
                    if way > worst.0 {
                        // The moment to look at is the one where it slides most, not the end of a stand that may last.
                        let most = steps.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).map_or(0, |x| x.0);
                        worst = (way, a + most);
                    }
                }
                f += 1;
            }
            if worst.0 > r.hip_height * 0.045 {
                // Somebody has to stand while a foot moves; two moving feet are a jump, or one of them is dragged.
                let f = worst.1.min(n - 1);
                let speed =
                    |s: &feet::Sole| s.ball_at(&w[f]).distance(s.ball_at(&w[f.saturating_sub(2)])) * c.fps / 2.0;
                let both = soles.iter().any(|s| m.nodes[s.limb[2]].name == name)
                    && soles.iter().filter(|s| m.nodes[s.limb[2]].name != name).any(|s| speed(s) > r.hip_height * 0.5);
                out.push(Problem::new(
                    "slides",
                    name.clone(),
                    f,
                    worst.0 * cm,
                    "cm",
                    if soles.is_empty() {
                        "keys do not move these legs: `untpose walk` does"
                    } else if both {
                        "run fix; if it stays, both feet move at once here: keep one of them on its spot in both keys"
                    } else {
                        "run fix, or add a key where the foot lands"
                    },
                    at[f],
                ));
            }
            let (f, y) = at
                .iter()
                .enumerate()
                .map(|(f, p)| (f, high(*p) - r.floor))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0));
            if y < -r.height * 0.008 {
                out.push(Problem::new("under the ground", name, f, -y * cm, "cm", "run fix, or raise the foot", at[f]));
            }
        }
        out
    }

    /// A joint past its range looks broken, even for a moment.
    fn joints(&self) -> Vec<Problem> {
        let (m, r, w) = (self.m, self.r, &self.w);
        let mut out = Vec::new();
        let ranges: Vec<joint::Range> = joint::ranges(m, r).into_iter().filter(|x| x.firm >= joint::HARD).collect();
        let mut names: Vec<&str> = ranges.iter().map(|x| x.name.as_str()).collect();
        names.dedup();
        for name in names {
            // One joint may be held by several limits: the worst of them at every moment is what shows.
            let all: Vec<&joint::Range> = ranges.iter().filter(|x| x.name == name).collect();
            let over: Vec<f32> =
                w.iter().map(|w| all.iter().map(|x| x.over(w)).fold(0.0, f32::max).to_degrees()).collect();
            let (f, d) = over.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
            let how = if name == "the waist" {
                "run fix, or let the hips lean as well: hips_lean in the nearest key"
            } else if all.iter().any(|x| x.roll && x.over(&w[f]) > 0.0) {
                "set this foot down flatter in the nearest key, or lean the shin over it"
            } else if name.ends_with("ankle") {
                "run fix, or turn this foot less in the nearest key, or lean the shin over it"
            } else {
                "run fix, or give this hand or head another direction in the nearest key"
            };
            if d > 12.0 {
                out.push(
                    Problem::new(
                        "bends too far",
                        name.to_owned(),
                        f,
                        d,
                        "deg past what a human joint does",
                        how,
                        w[f].at(all[0].bone),
                    )
                    .lasting(over.iter().filter(|o| **o > 6.0).count()),
                );
            }
        }
        for h in joint::knees(r) {
            let past: Vec<f32> = w.iter().map(|w| h.past(w)).collect();
            let (f, d) = past.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
            if d > 20.0 {
                out.push(
                    Problem::new(
                        "bends the wrong way",
                        h.name.to_owned(),
                        f,
                        d,
                        "deg past straight",
                        "run fix, or give this knee a place in the nearest key",
                        w[f].at(h.limb[1]),
                    )
                    .lasting(past.iter().filter(|x| **x > 10.0).count()),
                );
            }
        }
        out
    }

    /// The other hand on a held thing.
    fn second_hand(&self) -> Vec<Problem> {
        let (m, r, c, w, cm) = (self.m, self.r, self.c, &self.w, self.cm);
        let mut out = Vec::new();
        if let Some((hand, far)) = crate::prop::loose_hand(m, r, w).filter(|_| c.origin.both_hands) {
            let (f, d) = far.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
            if d > r.height * 0.02 {
                out.push(
                    Problem::new(
                        "lets go of the held thing",
                        "the second hand".into(),
                        f,
                        d * cm,
                        "cm away",
                        "bring the hands closer in the nearest key, or take another --seed",
                        w[f].at(hand),
                    )
                    .lasting(far.iter().filter(|x| **x > r.height * 0.015).count()),
                );
            }
        }
        out
    }

    /// Standing still in the air is no jump: in a jump the body falls.
    fn floating(&self) -> Vec<Problem> {
        let (m, r, c, w, cm) = (self.m, self.r, self.c, &self.w, self.cm);
        let mut out = Vec::new();
        if let Some((f, up, long)) = balance::floating(m, r, c) {
            out.push(
                Problem::new(
                    "floats",
                    "the body".into(),
                    f,
                    up * cm,
                    "cm over the ground",
                    "run fix, or lower the hips; ignore it if the body hangs, climbs, sits or runs along a wall",
                    r.get("hips").map_or(Vec3::ZERO, |h| w[f].at(h)),
                )
                .lasting(long),
            );
        }
        out
    }

    /// Losing balance for a moment is part of a strike; standing like that is not.
    fn balance(&self) -> Vec<Problem> {
        let (m, r, c, w, cm) = (self.m, self.r, self.c, &self.w, self.cm);
        let mut out = Vec::new();
        let (f, d) = balance::lasting(&balance::outside(m, r, c), c.fps);
        if d > r.hip_height * balance::LIMIT {
            out.push(Problem::new(
                "would fall over",
                "the body".into(),
                f,
                d * cm,
                "cm outside the feet",
                "lean less, move the pelvis against the lean, or let a foot step; ignore it while a hand or a foot leans on something",
                r.get("hips").map_or(Vec3::ZERO, |h| w[f].at(h)),
            ));
        }
        out
    }

    /// A heavy body moves in one sweep. Up and down again within a few frames is a shake, however small: an eye sees two
    /// centimetres of it at once.
    fn shakes(&self) -> Vec<Problem> {
        let (r, c, w, n, cm) = (self.r, self.c, &self.w, self.w.len(), self.cm);
        let mut out = Vec::new();
        for role in ["hips", "head"] {
            let Some(b) = r.get(role) else { continue };
            let (turns, off) = shaking(&w.iter().map(|w| w.at(b)).collect::<Vec<_>>(), c.fps, r.height);
            let many = turns.iter().filter(|x| **x).count();
            if many * 30 < 2 * c.fps as usize {
                continue;
            }
            let at: Vec<Vec3> = w.iter().map(|w| w.at(b)).collect();
            let (f, d) = (0..n)
                .filter(|f| turns[*f])
                .map(|f| (f, off[f].length() * 2.0))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0));
            out.push(
                Problem::new(
                    "shakes",
                    if role == "hips" { "the body" } else { "the head" }.into(),
                    f,
                    d * cm,
                    "cm to and fro",
                    "run fix; if it stays, give the landing more time or take another --seed",
                    at[f],
                )
                .lasting(many),
            );
        }
        out
    }

    /// Hair and cloth swing, they do not twitch: there and back again within a tenth of a second is a glitch.
    fn twitches(&self) -> Vec<Problem> {
        let (m, r, c, w, cm) = (self.m, self.r, self.c, &self.w, self.cm);
        let mut out = Vec::new();
        let mut twitch: Vec<(f32, usize, usize, usize)> = r
            .loose
            .par_iter()
            .filter(|b| m.nodes[**b].parent.is_some_and(|p| r.loose.contains(&p)))
            .filter_map(|&b| {
                let mut top = m.nodes[b].parent?;
                while let Some(p) = m.nodes[top].parent.filter(|p| r.loose.contains(p)) {
                    top = p;
                }
                let hold = m.nodes[top].parent?;
                let at: Vec<Vec3> = w
                    .iter()
                    .map(|w| {
                        w.m[hold].inverse().transform_point3(w.at(b)) * w.m[hold].to_scale_rotation_translation().0
                    })
                    .collect();
                let way: Vec<Vec3> = at.windows(2).map(|x| x[1] - x[0]).collect();
                let step = 0.03 * r.unit() * 30.0 / c.fps;
                // It may fly, but not be somewhere else at once.
                let leap = (0..way.len())
                    .map(|f| {
                        (
                            f + 1,
                            way[f].length(),
                            if f > 0 { way[f - 1].length() } else { 0.0 }
                                .max(way.get(f + 1).map_or(0.0, |x| x.length())),
                        )
                    })
                    .filter(|(_, d, near)| *d > 6.0 * step && *d > near * 2.2)
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((f, d, _)) = leap {
                    return Some((d, f, 0, b));
                }
                let bad: Vec<(usize, f32)> = way
                    .windows(2)
                    .enumerate()
                    .filter(|(_, x)| {
                        x[0].length() > step && x[1].length() > step && x[0].normalize().dot(x[1].normalize()) < -0.3
                    })
                    .map(|(f, x)| (f + 1, x[0].length().min(x[1].length())))
                    .collect();
                let (f, d) = bad.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
                Some((d, f, bad.len(), b))
            })
            .collect();
        twitch.sort_by(|a, b| b.0.total_cmp(&a.0));
        if let Some(&(d, f, _, b)) = twitch.first() {
            let many: usize = twitch.iter().map(|x| x.2).max().unwrap_or(1);
            let once = twitch[0].2 == 0;
            let found = Problem::new(
                if once { "leaps" } else { "twitches" },
                format!("what hangs at {}", m.nodes[b].name),
                f,
                d * cm,
                if once { "cm in one frame" } else { "cm there and back" },
                if once { "give the leg or arm next to it more time or room there" } else { "run fix" },
                w[f].at(b),
            );
            out.push(Problem { bone: Some(m.nodes[b].name.clone()), ..found.lasting(many.max(1)) });
        }
        out
    }

    /// A strike speeds up over several frames and may stop dead; a glitch comes out of nowhere, or is faster than any arm.
    fn jumps(&self) -> Vec<Problem> {
        let (r, c, w) = (self.r, self.c, &self.w);
        let mut out = Vec::new();
        let fast = 30.0 / c.fps;
        for (role, &b) in &r.roles {
            if role.contains(|c: char| c.is_ascii_digit()) || role.starts_with("eye") {
                continue;
            }
            let turn: Vec<f32> = w.windows(2).map(|x| x[0].rot(b).angle_between(x[1].rot(b)).to_degrees()).collect();
            for f in 0..turn.len() {
                let near = if f > 0 { turn[f - 1] } else { 0.0 }.max(*turn.get(f + 1).unwrap_or(&0.0));
                if turn[f] > 55.0 * fast && turn[f] > near * 2.5 + 10.0 || turn[f] > 100.0 * fast {
                    let hint = "the joint flips: say palm and fingers in the keys around it, or give the elbow or knee a place there";
                    out.push(Problem::new(
                        "jumps",
                        role.clone(),
                        f + 1,
                        turn[f],
                        "deg in a frame",
                        hint,
                        w[f + 1].at(b),
                    ));
                    break;
                }
            }
        }
        // Away and back makes two equal turns side by side, and each of them excuses the other above.
        for (role, b) in joint::steady(self.m, r) {
            if out.iter().any(|p| p.part == role) {
                continue;
            }
            if let Some((f, d)) = joint::astray(c, b).max_by(|x, y| x.1.total_cmp(&y.1)) {
                let hint = "one frame of the clip is wrong: run fix";
                out.push(Problem::new("jumps", role.clone(), f, d, "deg away for one frame", hint, w[f].at(b)));
            }
        }
        out
    }

    /// A pelvis that is thrown about harder than legs can push.
    fn haste(&self) -> Vec<Problem> {
        let (m, r, c, w) = (self.m, self.r, self.c, &self.w);
        let mut out = Vec::new();
        if let Some((a, z, v)) = balance::hardest(m, r, c) {
            let hips = r.get("hips").map_or(Vec3::ZERO, |h| w[a].at(h));
            // Twice the time needs a quarter of the push; three and a bit is what fighters keep up for a quarter of a second.
            let v = v / 3.2;
            let (from, to, by) = (c.second(a), c.second(z), v.sqrt());
            let hint = format!(
                "it has no weight from {from:.2} to {to:.2} s: give this stretch {by:.1} times as long (--natural does it), or move the hips less"
            );
            out.push(Problem {
                what: "speeds up",
                part: "the body".into(),
                into: None,
                frame: a,
                frames: z - a + 1,
                amount: v,
                unit: "times harder than legs can push",
                hint,
                bone: None,
                at: hips,
                time: Some((from, to, by)),
            });
        }
        out
    }

    /// A jump that is over too soon for its height.
    fn quick_falls(&self) -> Vec<Problem> {
        let (m, r, c, w) = (self.m, self.r, self.c, &self.w);
        let carried: Vec<bool> = (0..c.frames.len()).map(|f| c.carried(f)).collect();
        air::flights(m, r, c, &carried)
            .into_iter()
            .filter(|x| x.too_fast(r))
            .map(|x| {
                let (from, to) = (c.second(x.from), c.second(x.to));
                let hint = format!(
                    "a real jump of this height takes {:.2} s, this one {:.2}: move the keys from {to:.2} s on later, or jump lower",
                    x.real(c.fps),
                    to - from
                );
                let hips = r.get("hips").map_or(Vec3::ZERO, |h| w[x.from].at(h));
                Problem::new("falls", "the body".into(), x.from, x.haste, "times as fast as on Earth", &hint, hips)
                    .lasting(x.to - x.from + 1)
            })
            .collect()
    }

    /// What stands in the room is hard: flesh gives way by a finger's breadth, not more.
    fn room(&self) -> Vec<Problem> {
        let (m, r, body, w, cm) = (self.m, self.r, self.body, &self.w, self.cm);
        let mut out = Vec::new();
        for block in &m.room {
            for p in body.parts.iter().filter(|p| p.kind == Kind::Solid) {
                let skin: Vec<(usize, Vec3)> = {
                    let rest = World::of(m, &m.rest());
                    let mut seen = std::collections::HashSet::new();
                    p.verts
                        .iter()
                        .filter_map(|v| {
                            let mesh = &m.meshes[v.0 as usize];
                            let bone = main_bone(mesh.skin.get(v.1 as usize)?);
                            let x = (rest.m[bone] * *mesh.bind.get(bone)?).transform_point3(mesh.pos[v.1 as usize]);
                            let k = (x / (0.02 * r.height)).floor().as_ivec3();
                            seen.insert((k.x, k.y, k.z)).then(|| (bone, rest.m[bone].inverse().transform_point3(x)))
                        })
                        .collect()
                };
                let deep: Vec<(f32, Vec3)> = w
                    .par_iter()
                    .map(|w| {
                        let here = block.now(w);
                        skin.iter()
                            .map(|(b, at)| {
                                let x = w.m[*b].transform_point3(*at);
                                (here.deep(x), x)
                            })
                            .max_by(|a, b| a.0.total_cmp(&b.0))
                            .unwrap_or((0.0, Vec3::ZERO))
                    })
                    .collect();
                let (f, (d, x)) = deep
                    .iter()
                    .copied()
                    .enumerate()
                    .max_by(|a, b| a.1.0.total_cmp(&b.1.0))
                    .unwrap_or((0, (0.0, Vec3::ZERO)));
                if d > r.height * 0.017 {
                    out.push(Problem {
                        what: "goes into",
                        part: p.name.clone(),
                        into: Some(block.name.clone()),
                        frame: f,
                        frames: deep.iter().filter(|x| x.0 > r.height * 0.017).count(),
                        amount: d * cm,
                        unit: "cm",
                        hint: "raise it, move it aside, or move the thing in \"room\"".into(),
                        bone: Some(m.nodes[p.bones[0]].name.clone()),
                        at: x,
                        time: None,
                    });
                }
            }
        }
        out
    }

    /// A hand that holds something touches it: what rises between two hands that hang in the air is no box but a ghost.
    fn held_things(&self) -> Vec<Problem> {
        let (m, r, c, body, w, cm) = (self.m, self.r, self.c, self.body, &self.w, self.cm);
        let mut out = Vec::new();
        for block in &m.room {
            for (from, to, s) in c.origin.room.iter().filter(|b| b.name == block.name).flat_map(|b| &b.held) {
                let Some(hand) = r.get(&format!("hand.{s}")) else { continue };
                let skin: Vec<(usize, Vec3)> = body
                    .parts
                    .iter()
                    .filter(|p| p.kind == Kind::Solid && p.bones.contains(&hand))
                    .flat_map(|p| p.verts.iter().step_by(4))
                    .filter_map(|v| {
                        let mesh = &m.meshes[v.0 as usize];
                        let bone = main_bone(mesh.skin.get(v.1 as usize)?);
                        Some((bone, mesh.bind.get(bone)?.transform_point3(mesh.pos[v.1 as usize])))
                    })
                    .collect();
                if skin.is_empty() {
                    continue;
                }
                let (a, z) = (
                    ((from * c.fps).round() as usize).min(w.len() - 1),
                    ((to * c.fps).round() as usize).min(w.len() - 1),
                );
                let gap: Vec<f32> = w[a..=z]
                    .par_iter()
                    .map(|w| {
                        let here = block.now(w);
                        skin.iter().map(|(b, x)| here.gap(w.m[*b].transform_point3(*x))).fold(f32::MAX, f32::min)
                    })
                    .collect();
                let (f, d) = gap.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
                let most = r.height * 0.009;
                if d > most {
                    out.push(Problem {
                    what: "does not touch",
                    part: if *s == 'l' { "the left hand" } else { "the right hand" }.into(),
                    into: Some(block.name.clone()),
                    frame: a + f,
                    frames: gap.iter().filter(|x| **x > most).count(),
                    amount: d * cm,
                    unit: "cm away",
                    hint:
                        "it should hold it there: lean or crouch further in the nearest key, or bring the thing nearer"
                            .into(),
                    bone: Some(m.nodes[hand].name.clone()),
                    at: w[a + f].at(hand),
                    time: None,
                });
                }
            }
        }
        out
    }

    /// Parts of the body, hair, cloth and held things inside each other.
    fn itself(&self) -> Vec<Problem> {
        let (m, r, c, body, cm) = (self.m, self.r, self.c, self.body, self.cm);
        let mut out = Vec::new();
        for h in body.hits(m, r, c) {
            let (a, b) = (&body.parts[h.a], &body.parts[h.b]);
            let soft = |p: &touch::Part| matches!(p.kind, Kind::Hair | Kind::Cloth);
            let hint = if soft(a) || soft(b) {
                "run fix; if it stays, move the limb away from the hair or cloth in the nearest key"
            } else if a.kind == Kind::Prop || b.kind == Kind::Prop {
                "turn or move the held thing in the nearest key"
            } else {
                "run fix; if it stays, give both parts more room in the nearest key"
            };
            out.push(Problem {
                what: h.how,
                part: a.name.clone(),
                into: Some(b.name.clone()),
                frame: h.frame,
                frames: h.frames,
                amount: h.depth * cm,
                unit: "cm",
                hint: hint.to_owned(),
                bone: Some(m.nodes[h.bone].name.clone()),
                at: h.at,
                time: None,
            });
        }
        out
    }
}

/// The largest turn of a main bone between two frames.
pub fn sharpest(m: &Model, r: &Rig, c: &Clip) -> Option<(String, usize, f32)> {
    let w: Vec<World> = c.frames.par_iter().map(|p| World::of(m, p)).collect();
    r.roles
        .iter()
        .filter(|(k, _)| !k.contains(|c: char| c.is_ascii_digit()) && !k.starts_with("eye"))
        .flat_map(|(k, b)| {
            w.windows(2)
                .enumerate()
                .map(move |(f, x)| (k.clone(), f + 1, x[0].rot(*b).angle_between(x[1].rot(*b)).to_degrees()))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
}

/// Where a path trembles, and how far every frame is off the way between its neighbours. A strike speeds up and brakes, a hop
/// bounces, but both take several frames for it; a tremble is pushed the other way in every single one.
pub fn shaking(at: &[Vec3], fps: f32, height: f32) -> (Vec<bool>, Vec<Vec3>) {
    let n = at.len();
    let k = ((fps / 30.0).round() as usize).max(1);
    let off: Vec<Vec3> =
        (0..n).map(|f| if f < k || f + k >= n { Vec3::ZERO } else { at[f] - (at[f - k] + at[f + k]) * 0.5 }).collect();
    let least = 0.007 * height / 1.65;
    let against =
        |a: Vec3, b: Vec3| a.length() > least && b.length() > least && a.normalize().dot(b.normalize()) < -0.5;
    ((0..n).map(|f| f >= k && f + k < n && against(off[f - k], off[f]) && against(off[f], off[f + k])).collect(), off)
}

impl Problem {
    fn new(
        what: &'static str,
        part: String,
        frame: usize,
        amount: f32,
        unit: &'static str,
        hint: &str,
        at: Vec3,
    ) -> Problem {
        let hint = hint.to_owned();
        Problem { what, part, into: None, frame, frames: 1, amount, unit, hint, bone: None, at, time: None }
    }
    fn lasting(self, frames: usize) -> Problem {
        Problem { frames, ..self }
    }

    /// How much it hurts the eye: a deep or long miss more than a short one.
    pub fn weight(&self) -> f32 {
        (1.0 + self.amount
            / if self.unit.starts_with("cm") {
                3.0
            } else if self.unit.starts_with("times") {
                0.5
            } else {
                60.0
            })
            * (self.frames as f32).sqrt().min(5.0)
    }
}

/// Name of every foot or paw with the skin points that can touch the ground. The first point stands for the whole.
fn touching(m: &Model, r: &Rig) -> Vec<(String, Vec<(usize, Vec3)>)> {
    let soles = feet::soles(m, r);
    if !soles.is_empty() {
        return soles
            .iter()
            .map(|s| {
                let mut v = vec![(s.limb[2], s.ball)];
                v.extend(s.points());
                (m.nodes[s.limb[2]].name.clone(), v)
            })
            .collect();
    }
    let w = World::of(m, &m.rest());
    r.legs
        .iter()
        .map(|l| {
            let tip = l.bones[l.bones.len() - 1];
            let mut v: Vec<(usize, Vec3)> = m
                .meshes
                .iter()
                .enumerate()
                .flat_map(|(k, mesh)| {
                    let pos = m.deform(mesh, k, &m.rest(), &w.m);
                    mesh.skin.iter().zip(pos).filter(|(s, _)| main_bone(s) == tip).map(|x| x.1).collect::<Vec<_>>()
                })
                .map(|p| (tip, w.m[tip].inverse().transform_point3(p)))
                .collect();
            v.sort_by(|a, b| w.m[tip].transform_point3(a.1).y.total_cmp(&w.m[tip].transform_point3(b.1).y));
            if v.is_empty() {
                v.push((tip, Vec3::ZERO));
            }
            (format!("{} (leg)", m.nodes[tip].name), v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    /// The steps of `walk` have been through the calculation of `fix` already, which left them as they are. To send anybody there is a circle (#4).
    #[test]
    fn a_walk_is_not_sent_to_fix() {
        for hint in ["run fix", "run fix, or raise the foot", "run fix; if it stays, take another --seed"] {
            assert!(!advice("walk", hint).contains("fix"), "{hint}");
            assert!(advice("", hint).starts_with("run fix"), "{hint}");
        }
        assert_eq!(advice("walk", "lower the hips"), "lower the hips");
    }

    /// A forearm inside a belly shows nothing of itself: that is no reason to be silent about it.
    #[test]
    fn an_arm_that_is_gone_in_the_body_is_named() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        let mut p = m.rest();
        let w = World::of(&m, &p);
        let arm = [r.roles["arm.l"], r.roles["forearm.l"], r.roles["hand.l"]];
        let belly = w.at(r.roles["spine"]) - Vec3::X * 0.04 * r.height;
        crate::limb::reach(&m, &r, &mut p, arm, belly, w.rot(arm[2]));
        let found = run(&m, &r, &Clip::new("in", 30.0, vec![p; 12]), &body);
        assert!(
            found.iter().any(|x| x.what == "is inside" && x.part.contains("left")),
            "{:?}",
            found.iter().map(|x| format!("{} {}", x.part, x.what)).collect::<Vec<_>>()
        );
    }

    /// #16: somebody glides a metre over the floor in ten seconds, or leans and glides, and neither foot is let off.
    #[test]
    fn a_slow_slide_is_told_in_full() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        for (seconds, lean) in [(2.0f32, 0.0f32), (10.0, 0.0), (2.0, 0.09)] {
            let n = (seconds * 30.0) as usize;
            let mut c = Clip::new("glide", 30.0, vec![m.rest(); n]);
            for (f, p) in c.frames.iter_mut().enumerate() {
                let hips = r.roles["hips"];
                p.local[hips].t.x += f as f32 / (n - 1) as f32 * r.metre;
                p.local[r.roles["spine"]].r *= glam::Quat::from_rotation_z(lean * 5.0);
            }
            let told: Vec<_> =
                run(&m, &r, &c, &body).into_iter().filter(|p| p.what == "slides").map(|p| p.amount).collect();
            assert!(
                told.len() == 2 && told.iter().all(|x| (95.0..105.0).contains(x)),
                "{seconds} s, {lean}: {told:.0?}"
            );
        }
    }

    /// A hand's breadth in a fifth of a second is seen, two centimetres are not. Where the limit lies nothing else said: four times as wide it passed all tests.
    #[test]
    fn a_short_slide_is_told_and_a_shuffle_is_not() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        for (far, seen) in [(0.08, true), (0.02, false)] {
            let mut c = Clip::new("slip", 30.0, vec![m.rest(); 40]);
            for (f, p) in c.frames.iter_mut().enumerate() {
                p.local[r.roles["hips"]].t.x += (f as f32 - 10.0).clamp(0.0, 6.0) / 6.0 * far * r.metre;
            }
            assert_eq!(run(&m, &r, &c, &body).iter().any(|p| p.what == "slides"), seen, "{far} m");
        }
    }

    /// A walk made by `walk` was sent to `walk` (#17).
    #[test]
    fn a_walk_is_not_sent_to_itself() {
        let hint = "keys do not move these legs: `untpose walk` does";
        assert!(advice("move", hint).contains("untpose walk") && !advice("walk", hint).contains("untpose walk"));
    }

    /// #10: a foot lands, slides and then stands for a second. The moment that is told is the slide.
    #[test]
    fn a_slide_is_told_where_it_happens() {
        let (m, r) = crate::demo::body("person");
        let mut c = Clip::new("late", 30.0, vec![m.rest(); 60]);
        for (f, p) in c.frames.iter_mut().enumerate() {
            p.local[r.roles["hips"]].t.x += (f as f32 - 10.0).clamp(0.0, 5.0) * 0.04 * r.metre;
        }
        let told: Vec<_> = run(&m, &r, &c, &Body::of(&m, &r)).into_iter().filter(|p| p.what == "slides").collect();
        assert!(
            !told.is_empty() && told.iter().all(|p| (10..16).contains(&p.frame)),
            "{:?}",
            told.iter().map(|p| p.frame).collect::<Vec<_>>()
        );
    }

    /// The same hop of 40 cm in the time it needs, and squeezed into a third of it.
    #[test]
    fn a_jump_that_is_over_too_soon_is_told() {
        let (m, r) = crate::demo::body("person");
        let told = |air: usize, carried: &[[f32; 2]]| {
            let mut c = Clip::new("hop", 30.0, vec![m.rest(); 50]);
            for f in 0..=air {
                let s = f as f32 / air as f32;
                c.frames[15 + f].local[r.roles["hips"]].t.y += 0.4 * 4.0 * s * (1.0 - s) * r.metre;
            }
            c.begin = 60;
            c.origin.carried = carried.to_vec();
            run(&m, &r, &c, &Body::of(&m, &r)).into_iter().find(|p| p.what == "falls").map(|p| p.hint)
        };
        assert_eq!(told(17, &[]), None);
        // The moments are those of the whole clip, two seconds of which are not looked at.
        assert!(told(9, &[]).is_some_and(|hint| hint.contains("from 2.80 s on")), "{:?}", told(9, &[]));
        // A foot on a wall carries the body for a tenth of a second: what is left are two short hops.
        assert_eq!(told(9, &[[2.6, 2.7]]), None);
        // A quick jump, and the same one up to a wall: how high that would have gone without it nobody knows.
        assert_eq!(told(11, &[]), None);
        assert_eq!(told(11, &[[2.66, 9.0]]), None);
    }

    /// #15: one wrong frame in a quiet clip. #14: a shin that points forward like the leg of a bird.
    #[test]
    fn a_wrong_frame_and_a_knee_of_a_bird_are_told() {
        let (m, r) = crate::demo::body("person");
        let body = Body::of(&m, &r);
        let told = |c: &Clip| {
            run(&m, &r, c, &body).into_iter().map(|p| format!("{} {}", p.part, p.what)).collect::<Vec<_>>().join(", ")
        };
        let still = Clip::new("still", 30.0, vec![m.rest(); 40]);
        assert!(!told(&still).contains("jumps") && !told(&still).contains("wrong way"), "{}", told(&still));
        for deg in [40.0f32, 90.0] {
            let mut pop = still.clone();
            let arm = &mut pop.frames[20].local[r.roles["arm.l"]].r;
            *arm *= glam::Quat::from_rotation_x(deg.to_radians());
            assert!(told(&pop).contains("arm.l jumps"), "{deg}: {}", told(&pop));
            crate::arms::mend(&m, &r, &mut pop);
            assert!(!told(&pop).contains("jumps"), "{deg}: fix leaves it");
        }
        // An arm that turns by so much in each frame, and whether it is told and mended.
        let arm = |turns: &[(usize, f32)]| {
            let mut c = still.clone();
            for (f, deg) in turns {
                c.frames[*f].local[r.roles["arm.l"]].r *= glam::Quat::from_rotation_x(deg.to_radians());
            }
            let mut mended = c.clone();
            crate::arms::mend(&m, &r, &mut mended);
            let far =
                |f: usize| mended.frames[f].local[r.roles["arm.l"]].r.angle_between(m.rest().local[r.roles["arm.l"]].r);
            let off = (0..40).map(|f| far(f).to_degrees()).collect::<Vec<_>>();
            (joint::astray(&c, r.roles["arm.l"]).next().is_some(), off)
        };
        // A jab is as far off where it turns back, and stays what it is.
        let jab = arm(&[(18, 20.0), (19, 60.0), (20, 100.0), (21, 60.0), (22, 20.0)]);
        assert!(!jab.0 && jab.1[20] > 99.0, "{:?}", jab);
        // Two wrong frames, or the first one, are not one frame between good ones: the good ones beside them are left alone.
        for (turns, good) in
            [(&[(20, 90.0), (21, 90.0)][..], [19, 22]), (&[(0, 90.0)], [1, 2]), (&[(39, 90.0)], [38, 37])]
        {
            let (one, off) = arm(turns);
            assert!(!one && good.iter().all(|f| off[*f] < 1.0), "{turns:?}: {off:?}");
        }
        // Heels under the thighs: a knee may go that far, the right way.
        let shins = |deg: f32| {
            let mut c = still.clone();
            for p in &mut c.frames {
                let w = World::of(&m, p);
                let shin = r.roles["shin.l"];
                let turned =
                    glam::Quat::from_axis_angle(Vec3::Y.cross(r.forward).normalize(), deg.to_radians()) * w.rot(shin);
                p.local[shin].r = (w.rot(r.roles["thigh.l"]).inverse() * turned).normalize();
            }
            told(&c)
        };
        for deg in [60.0f32, 120.0, 165.0] {
            assert!(!shins(deg).contains("wrong way"), "{deg}: {}", shins(deg));
        }
        let mut bird = still.clone();
        for p in &mut bird.frames {
            let w = World::of(&m, p);
            let (thigh, shin) = (r.roles["thigh.l"], r.roles["shin.l"]);
            let forward = Vec3::Y.cross(r.forward).normalize();
            let turned = glam::Quat::from_axis_angle(forward, -40f32.to_radians()) * w.rot(shin);
            p.local[shin].r = (w.rot(thigh).inverse() * turned).normalize();
        }
        assert!(told(&bird).contains("the left knee bends the wrong way"), "{}", told(&bird));
    }

    #[test]
    fn a_hop_is_no_tremble() {
        let up = |y: &[f32]| y.iter().map(|y| Vec3::Y * *y * 0.01).collect::<Vec<_>>();
        let any = |v: &[f32]| shaking(&up(v), 30.0, 1.65).0.contains(&true);
        assert!(!any(&[
            102.0, 100.0, 96.0, 92.0, 94.0, 107.0, 135.0, 152.0, 160.0, 162.0, 165.0, 164.0, 150.0, 130.0, 112.0,
            102.0, 97.0, 96.0
        ]));
        assert!(any(&[71.0, 64.0, 60.0, 57.0, 54.0, 50.0, 47.0, 49.0, 46.0, 48.0, 47.0, 45.0, 46.0]));
        // One frame that is out of place pushes both ways only once.
        assert!(!any(&[90.0, 90.0, 90.0, 90.4, 90.0, 90.0, 90.0]));
    }
}

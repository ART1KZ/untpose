//! What could not be fulfilled, in words.
use super::body::Figure;
use super::feel::{FINE, Felt, feel, hits};
use super::plan::Plan;
use super::setup::Setup;
use super::sides::Sides;
use crate::{feet, field::Fields, limb::World, model::Clip, model::Model, rig::Rig, solve::Key};
use glam::Vec3;

/// Where the pelvis sinks between two keys, more than `most` below both of them and below the motion they were laid over: when and how far below the keys.
pub fn sinks(keys: &[(usize, f32)], was: &[f32], now: &[f32], most: f32) -> Vec<(usize, f32)> {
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

/// One round of the calculation in words, for a hand or a foot that does not go where it should.
pub fn why(
    m: &Model,
    r: &Rig,
    b: &Figure,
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

/// What the plan asked for and the clip does not do, in words.
pub fn unfulfilled(s: &Setup, c: &Clip) -> Vec<String> {
    let mut notes = short_limbs(s, c);
    // A loop is solved with a piece of itself on both sides: the time is that of the clip somebody will see, and what is said once is not said again.
    let t = Time { fps: c.fps, before: s.plan.before, shown: s.plan.shown };
    notes.extend(short_touches(s, c, &t));
    notes.extend(walls(s, c, &t));
    notes.extend(places(s, c, &t));
    if !s.plan.apart {
        notes.extend(sunk(s, c, &t));
    }
    notes
}

/// Rounds that change nothing are left out, but the last one is always told.
pub fn told_rounds(why: &[String]) -> Vec<String> {
    let place = |x: &str| x.split_once(": ").and_then(|x| x.1.split(',').next()).unwrap_or_default().to_owned();
    let last = why.len().saturating_sub(1);
    (0..why.len())
        .filter(|i| *i == 0 || *i == last || place(&why[*i]) != place(&why[i - 1]))
        .map(|i| why[i].clone())
        .collect()
}

struct Time {
    fps: f32,
    before: f32,
    shown: Option<f32>,
}

impl Time {
    fn at(&self, f: usize) -> f32 {
        f as f32 / self.fps - self.before
    }
    fn seen(&self, a: usize, z: usize) -> bool {
        self.at(z) >= 0.0 && self.shown.is_none_or(|l| self.at(a) <= l)
    }
}

/// The numbers of the keys are those of an average person: a hand that stops a little earlier goes where it was meant to go.
fn short_limbs(s: &Setup, c: &Clip) -> Vec<String> {
    let (plan, r) = (s.plan, s.r);
    let mut notes = Vec::new();
    let mut names: Vec<&String> = plan.short.iter().filter(|x| x.2 / r.metre > 0.04).map(|x| &x.0).collect();
    names.sort();
    names.dedup();
    for name in names {
        let Some(far) = plan.short.iter().filter(|x| x.0 == *name).max_by(|a, b| a.2.total_cmp(&b.2)) else { continue };
        let when = if plan.apart { format!("in pose {}", far.1) } else { format!("at {:.2} s", far.1 as f32 / c.fps) };
        notes.push(format!("{name} {when} ends {:.0} cm from where it was asked: the limb is too short for it, or the body or clothes are in the way; bring the place nearer, lean there or move it off the body", far.2 / r.metre * 100.0));
    }
    notes
}

fn short_touches(s: &Setup, c: &Clip, t: &Time) -> Vec<String> {
    let (plan, r, m) = (s.plan, s.r, s.m);
    let mut notes = Vec::new();
    let mut told: Vec<usize> = Vec::new();
    for (from, _, l) in plan.lays.iter().filter(|x| t.seen(x.0, x.1)) {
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
                if plan.apart { format!("in pose {from}") } else { format!("at {:.2} s", t.at(*from).max(0.0)) }
            ));
        }
    }
    notes
}

/// A key is looked at together with the stretch that goes on from it: what a foot does between two keys is seen as well as what it does in them.
fn walls(s: &Setup, c: &Clip, t: &Time) -> Vec<String> {
    let (plan, b, m, r, rest, unit) = (s.plan, &s.b, s.m, s.r, &s.rest, s.unit);
    let mut notes = Vec::new();
    for x in plan.walls.iter().filter(|x| t.seen(x.from, x.to)).filter(|x| {
        x.from < x.to
            || !plan.walls.iter().any(|y| y.foot == x.foot && y.from < y.to && x.from >= y.from && x.from <= y.to)
    }) {
        let Some(foot) = b.soles.iter().find(|s| s.side == x.foot) else { continue };
        let (bone, name) = (foot.limb[2], if x.foot == 0 { "foot.l" } else { "foot.r" });
        let sole: Vec<(Vec3, f32)> = c.frames[x.from..=x.to]
            .iter()
            .map(|p| {
                let w = World::of(m, p);
                (
                    foot.ball_at(&w),
                    (w.rot(bone) * (rest.rot(bone).inverse() * Vec3::Y)).angle_between(x.away).to_degrees(),
                )
            })
            .collect();
        let when = |f: usize| {
            if plan.apart { format!("in pose {}", x.from + f) } else { format!("at {:.2} s", t.at(x.from + f)) }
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
    notes
}

fn places(s: &Setup, c: &Clip, t: &Time) -> Vec<String> {
    let (plan, m, r, unit) = (s.plan, s.m, s.r, s.unit);
    let mut notes = Vec::new();
    for p in plan.points.iter().filter(|p| t.seen(p.frame, p.frame)) {
        let when = if plan.apart { format!("in pose {}", p.frame) } else { format!("at {:.2} s", t.at(p.frame)) };
        let far = World::of(m, &c.frames[p.frame]).m[p.bone].transform_point3(p.at).distance(p.to);
        // An elbow or a knee is a hint about the side, a hand or a foot is a promise.
        let most = if p.name.starts_with("elbow") || p.name.starts_with("knee") { 0.12 } else { 0.03 };
        if far > most * unit && !p.name.is_empty() {
            notes.push(format!("{} {when} stays {:.0} cm away from where it was asked: {}", p.name, far / r.metre * 100.0, if most > 0.1 { "it fights the hand or the foot of that limb and spoils the motion around it, so leave it out or move it" } else { "out of reach, or the body is in the way" }));
        }
    }
    notes
}

fn sunk(s: &Setup, c: &Clip, t: &Time) -> Vec<String> {
    let (plan, b, m, r) = (s.plan, &s.b, s.m, s.r);
    let keys: Vec<(usize, f32)> = {
        let mut v: Vec<(usize, f32)> =
            plan.points.iter().filter(|p| p.name == "hips").map(|p| (p.frame, p.to.y)).collect();
        v.sort_by_key(|x| x.0);
        v
    };
    let high: Vec<f32> = c.frames.iter().map(|p| World::of(m, p).at(b.hips).y).collect();
    let was: Vec<f32> = s.start.iter().map(|x| x.y).collect();
    sinks(&keys, &was, &high, 0.1 * r.hip_height).into_iter().map(|(f, far)| format!("hips at {:.2} s are {:.0} cm lower than both keys around it ask: the legs are in each other's way there or a foot cannot reach its place; add a key at that moment and say where both feet are", t.at(f), far / r.metre * 100.0)).collect()
}

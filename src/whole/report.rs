//! What could not be fulfilled, in words.
use super::body::Body1;
use super::feel::{FINE, Felt, feel, hits};
use super::plan::Plan;
use super::sides::Sides;
use crate::{feet, field::Fields, limb::World, model::Clip, model::Model, rig::Rig, solve::Key};
use glam::Vec3;

/// Where the pelvis sinks between two keys, more than `most` below both of them and below the motion they were laid over: when and how far below the keys.
pub(super) fn sinks(keys: &[(usize, f32)], was: &[f32], now: &[f32], most: f32) -> Vec<(usize, f32)> {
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
pub(super) fn why(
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

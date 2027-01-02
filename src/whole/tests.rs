//! The calculation on whole bodies: what a viewer would see of it.
use super::plan::Point;
use super::report::sinks;
use super::*;
use crate::{check, demo, feet, room::Ground, script, solve::Key};
use glam::Quat;

fn act(m: &Model, r: &Rig, keys: &str) -> (Clip, Vec<String>, Body) {
    let s = script::Script::parse(keys.as_bytes()).unwrap();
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
    p.stand(feet::stands(m, r, &c, &[], &crate::fill::told(&s.keys, c.frames.len())), &Ground::of(m, r), r.unit());
    let notes = solve(m, r, &mut c, &body, &fields, &p);
    (c, notes, body)
}

#[test]
fn a_hand_told_to_pass_through_the_head_goes_around_it() {
    let (m, r) = demo::body("person");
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
    let (m, r) = demo::body("person");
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
    let (mut m, r) = demo::body("person");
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
    let (m, r) = demo::body("person");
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
    let (m, r) = demo::body("person");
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
    p.stand(feet::stands(&m, &r, &c, &[], &crate::fill::told(&k, c.frames.len())), &Ground::of(&m, &r), r.unit());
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

/// Below zero it is the toes that come up, and the heel stands: that is how a step lands.
#[test]
fn a_step_lands_on_its_heel() {
    for body in ["person", "man"] {
        let (m, r) = demo::body(body);
        let sole = feet::soles(&m, &r).iter().find(|s| s.side == 0).unwrap();
        let look = |c: &Clip, f: usize| {
            let w = World::of(&m, &c.frames[f]);
            let (ball, heel) = (sole.ball_at(&w), sole.heel_at(&w));
            let rest = World::of(&m, &m.rest());
            let flat = sole.ball_at(&rest).y - sole.heel_at(&rest).y;
            (((ball.y - heel.y - flat) / ball.distance(heel)).asin().to_degrees(), heel)
        };
        // It stands so.
        let (c, ..) = act(
            &m,
            &r,
            r#"[{"t":0,"hips":[0,0.93,0.1],"foot.l":{"at":[0.1,0.35],"heel":-25},"foot.r":{"at":[-0.1,0]}},{"t":1,"hips":[0,0.93,0.1],"foot.l":{"at":[0.1,0.35],"heel":-25},"foot.r":{"at":[-0.1,0]}}]"#,
        );
        for f in [0, 15, 30] {
            let (up, heel) = look(&c, f);
            assert!((18.0..30.0).contains(&up), "{body}, frame {f}: the toes are {up:.0} degrees up");
            let low = (heel.y - look(&c, 0).1.y).abs() / r.metre;
            assert!(low < 0.02, "{body}, frame {f}: the heel is {low:.3} m off");
        }
        // And it lands so and rolls down, the heel where it came to the ground.
        let (c, ..) = act(
            &m,
            &r,
            r#"[{"t":0,"hips":[0,0.95,0],"foot.l":{"at":[0.1,-0.25],"heel":20},"foot.r":{"at":[-0.1,0]}},{"t":0.5,"hips":[0,0.94,0.15],"foot.l":{"at":[0.1,0.35],"heel":-25},"foot.r":{"at":[-0.1,0],"heel":15}},{"t":0.7,"hips":[0,0.95,0.25],"foot.l":{"at":[0.1,0.35]},"foot.r":{"at":[-0.1,0],"heel":30}},{"t":1.0,"hips":[0,0.97,0.33],"foot.l":{"at":[0.1,0.35]}}]"#,
        );
        let (up, spot) = look(&c, 15);
        assert!(up > 9.0, "{body}: it comes down with its toes {up:.0} degrees up");
        assert!(look(&c, 22).0.abs() < 5.0, "{body}: and lies {:.0} degrees up", look(&c, 22).0);
        let far = (15..=24).map(|f| look(&c, f).1.with_y(0.0).distance(spot.with_y(0.0))).fold(0.0, f32::max) / r.metre;
        assert!(far < 0.015, "{body}: the heel slides {far:.3} m while the foot rolls down");
    }
}

/// The last frame is the first one, and the body goes over the seam as fast as it came to it.
#[test]
fn a_loop_has_no_seam() {
    let (m, r) = demo::body("person");
    let text = r#"{"loop":2.0,"keys":[{"t":0,"hips":[0.03,0.98,0],"hand.r":[-0.2,1.2,0.3],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":1.0,"hips":[-0.04,0.95,0],"hand.r":[-0.25,1.0,0.25],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}}]}"#;
    let s = script::Script::parse(text.as_bytes()).unwrap();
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
    p.stand(feet::stands(&m, &r, &c, &[], &crate::fill::told(&s.keys, c.frames.len())), &Ground::of(&m, &r), r.unit());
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
        let (m, r) = crate::demo::body(body);
        let (c, ..) = act(
            &m,
            &r,
            &format!(
                r#"[{{"t":0,"hips":[0,1.0,0],"foot.l":{{"at":[0.1,0]}},"foot.r":{{"at":[-0.1,0]}}}},{{"t":0.5,"hips":[0,{hips},0],"foot.l":{{"at":[0.4,0.1],"up":{up},"side":90}}}},{{"t":0.8,"hips":[0,{hips},0],"foot.l":{{"at":[0.4,0.1],"up":{up},"side":90}}}},{{"t":1.2,"hips":[0,1.0,0.3],"foot.l":{{"at":[0.1,0.3]}},"foot.r":{{"at":[-0.1,0.3]}}}}]"#
            ),
        );
        let sole = feet::soles(&m, &r).iter().find(|s| s.side == 0).unwrap();
        let at: Vec<Vec3> = (15..=24).map(|f| sole.ball_at(&World::of(&m, &c.frames[f]))).collect();
        let far = at.iter().map(|p| p.distance(at[0])).fold(0.0, f32::max) / r.metre;
        assert!(far < 0.04, "{body}, {up} m up, pelvis at {hips}: the foot wanders {far:.3} m on the wall");
    }
}

/// A pelvis that a key has up in the air takes the feet along, for as long as a jump lasts. Somebody who only straightens up, even to the tips of the toes,
/// keeps the feet where the recorded person had them: one such key let both go for the whole clip, and a dragged leg was kicked up again.
#[test]
fn only_a_jump_lets_the_feet_go() {
    let (_, r) = crate::demo::body("person");
    let free = |keys: &[(usize, f32)], marks: &[usize]| {
        let hips = |(frame, high): &(usize, f32)| Point {
            frame: *frame,
            bone: r.roles["hips"],
            at: Vec3::ZERO,
            to: Vec3::new(0.0, r.floor + high * r.hip_height, 0.0),
            weight: 1.0,
            slack: 0.0,
            name: "hips".into(),
        };
        let mut plan =
            Plan { points: keys.iter().map(hips).collect(), over: vec![[0.01; 2]; 120], ..Default::default() };
        plan.over_lets_jump(&r, &[0.97; 120], 15, marks);
        (0..120).filter(|f| plan.too_high(*f, 0).is_infinite()).collect::<Vec<usize>>()
    };
    assert!(free(&[(60, 1.05)], &[60]).is_empty());
    assert_eq!(free(&[(60, 1.3)], &[60]), (45..=75).collect::<Vec<usize>>());
    // Somebody who is lifted and hangs there for more than a second sank in the middle.
    assert_eq!(free(&[(40, 1.5), (80, 1.5)], &[40, 80]), (25..=95).collect::<Vec<usize>>());
    // With a key for the eyes between them these are two jumps, and a walk as recorded in the middle.
    assert_eq!(free(&[(20, 1.5), (100, 1.5)], &[20, 60, 100]), (5..=35).chain(85..=115).collect::<Vec<usize>>());
}

/// Running along a wall, a push off it: the sole lies on what is beside the body, and stays there while both keys say so.
#[test]
fn a_sole_lies_flat_on_a_wall_beside_the_body() {
    for (side, x) in [(-90.0f32, -0.34f32), (90.0, 0.34)] {
        let (m, r) = demo::body("person");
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
        let turn = r.facing();
        let up = rest.rot(bone).inverse() * Vec3::Y;
        let sole = feet::soles(&m, &r).iter().find(|s| s.limb[2] == bone).unwrap();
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
    let (m, r) = demo::body("person");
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
    let mut k = script::Script::parse(keys.as_bytes()).unwrap().keys;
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
    p.stand(feet::stands(m, r, &c, &[], &crate::fill::told(&k, c.frames.len())), &Ground::of(m, r), r.unit());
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
        let (mut m, r) = demo::body("person");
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
        let (mut m, r) = demo::body("person");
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
    let (m, r) = demo::body("person");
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
    let (m, r) = demo::body("person");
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
    let (m, r) = demo::body("person");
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

/// How far the lower half of a limb may close was sought from the rest pose and then counted from a straight limb. The hind leg of a dog stands bent by
/// sixty degrees: it was taken for shut 53 degrees too soon and pushed open at every step (#4).
#[test]
fn a_leg_that_is_bent_at_rest_closes_until_calf_meets_thigh() {
    let (m, r) = demo::body("dog");
    let body = Body::of(&m, &r);
    let b = body::Figure::of(&m, &r, &body, &Fields::of(&m, &r, &body), &[]);
    let w = World::of(&m, &m.rest());
    for l in &r.legs {
        let knee = b.ranges.iter().find(|x| (x.base, x.bone) == (l.bones[0], l.bones[1])).unwrap();
        let (now, straight) = knee.now(&w);
        let (bent, most) = (now.angle_between(straight).to_degrees(), knee.most.to_degrees());
        assert!(most - bent > 70.0, "{} is bent by {bent:.0} and may only reach {most:.0}", m.nodes[l.bones[1]].name);
    }
}

/// The steps of a dog were clean until the calculation pushed its legs (#4).
#[test]
fn the_paws_of_a_dog_stay_where_they_stand() {
    let (m, r) = demo::body("dog");
    let body = Body::of(&m, &r);
    let o = crate::gait::Walk { gait: "walk".into(), speed: 1.0, time: 2.0, seed: 1 };
    let mut c = crate::gait::walk(&m, &r, &o).unwrap();
    solve_long(&m, &r, &mut c, &body, &Fields::of(&m, &r, &body));
    let bad: Vec<String> = check::run(&m, &r, &c, &body)
        .iter()
        .filter(|p| p.what == "slides")
        .map(|p| format!("{} {:.1} cm", p.part, p.amount))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

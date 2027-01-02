//! Clips that are longer than one calculation, or have no beginning and no end.
use super::plan::{Axis, Plan, Point, Stand, Wall};
use super::{between, solve};
use crate::{
    feet,
    field::Fields,
    limb::{World, smooth},
    model::Clip,
    model::Model,
    model::Pose,
    rig::Rig,
    room::Ground,
    touch::Body,
};
use glam::Vec3;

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
    p.stand(feet::stands(m, r, &long, &[], &[]), &Ground::of(m, r), r.unit());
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
        over: if plan.over.is_empty() {
            Vec::new()
        } else {
            (0..=last).map(|i| plan.over[(i as i64 - extra as i64).rem_euclid(n as i64 - 1) as usize]).collect()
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
        plan.stand(feet::stands(m, r, &piece, &[], &[]), &Ground::of(m, r), r.unit());
        for x in solve(m, r, &mut piece, body, fields, &plan) {
            if !notes.contains(&x) {
                notes.push(x);
            }
        }
        for (k, p) in piece.frames.into_iter().enumerate() {
            // Where two pieces overlap one fades into the other.
            let u = if a == 0 || k >= over { 1.0 } else { k as f32 / over as f32 };
            c.frames[a + k] = if u < 1.0 { between(&c.frames[a + k], &p, smooth(u)) } else { p };
        }
        if z == n {
            return notes;
        }
        a = z - over;
    }
}

//! One calculation for the whole motion. Keys, standing feet, the ground, flight, balance, a second hand on a handle
//! and bodies that must not pass through themselves are weighed together over all frames, so no wish undoes another.
mod body;
mod carried;
mod clips;
mod elbows;
mod equations;
mod feel;
mod plan;
mod report;
mod rounds;
mod setup;
mod sides;
mod step;
#[cfg(test)]
mod tests;
mod wishes;

use crate::{band::Band, field::Fields, limb::World, model::Clip, model::Model, model::Pose, rig::Rig, touch::Body};
use carried::Carried;
pub use clips::{solve_long, solve_loop, solve_round};
use equations::{Next, Stance, Sum};
use feel::FINE;
use glam::Vec3;
pub use plan::{Plan, Second, Seen, lays, plan};
use rayon::prelude::*;
use report::{told_rounds, unfulfilled, why};
pub use report::{unasked, unturned};
use rounds::Rounds;
use setup::Setup;
use step::Stepper;
use wishes::Frame;

fn chain_up(m: &Model, i: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(i), |k| m.nodes[*k].parent)
}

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

/// Bends the motion as little and as smoothly as it takes to fulfil the plan. Returns what could not be fulfilled.
pub fn solve(m: &Model, r: &Rig, c: &mut Clip, body: &Body, fields: &Fields, plan: &Plan) -> Vec<String> {
    if c.frames.len() < 2 && !plan.apart {
        return Vec::new();
    }
    let carried = Carried::all(m, plan, c);
    let s = Setup::of(m, r, c, body, fields, plan);
    let (mut look, mut stepper) = (Rounds::new(&s), Stepper::new(s.n));
    let (mut system, mut next) = (Band::new(s.n, s.size), (0..s.n).map(|_| Next::default()).collect::<Vec<_>>());
    let (mut whys, mut gave_up) = (Vec::new(), None);
    for round in 0..ROUNDS {
        look.look(&s, c, round);
        write_down(&s, &look, &mut system, &mut next);
        stepper.stay_near(&s, &look, c, &mut system, &next, round);
        let (whole, runs) = stepper.runs(s.n, round);
        let Some(x) = system.solve_only(&runs) else {
            gave_up = Some(format!(
                "the calculation gave up in round {round}: the clip or the keys hold something impossible"
            ));
            break;
        };
        let moved = stepper.take(&s, &look, c, x, round);
        for x in &carried {
            x.go(m, c, plan, s.unit, 0.5);
        }
        if let Some((bone, f)) = plan.why.filter(|x| x.1 < s.n) {
            let w = World::of(m, &c.frames[f]);
            whys.push(why(
                m,
                r,
                &s.b,
                fields,
                plan,
                &w,
                &look.sides,
                (bone, f),
                round,
                &x[f * s.size..(f + 1) * s.size],
            ));
        }
        if stepper.done(&s, c, &moved, whole, round) {
            break;
        }
    }
    for x in &carried {
        x.go(m, c, plan, s.unit, 1.0);
    }
    let mut notes = look.flight;
    notes.extend(gave_up);
    notes.extend(told_rounds(&whys));
    notes.extend(unfulfilled(&s, c));
    notes
}

/// Every wish of every frame as rows of the system.
fn write_down(s: &Setup, look: &Rounds, system: &mut Band, next: &mut [Next]) {
    let size = s.size;
    system.columns().zip(next).enumerate().for_each(|(f, ((col, g), next))| {
        col.fill(0.0);
        g.fill(0.0);
        next.some = false;
        let (d, e) = col.split_at_mut(size * size);
        let mut sum = Sum { b: size, d, e: &mut e[..size * size], g, next, c: Vec::with_capacity(64) };
        for k in 0..FINE {
            let i = f * FINE + k;
            if i >= look.now.len() || k > 0 && s.plan.apart {
                break;
            }
            let now = &look.now[i];
            let frame = Frame { s, f, w: &now.w, st: Stance::of(s.m, &s.b, &now.w), aims: &look.aims };
            frame.contacts(&mut sum, now, k as f32 / FINE as f32);
            if k == 0 {
                frame.wishes(&mut sum);
            }
        }
    });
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

/// It ends by itself when nothing moves any more, after 25 to 40 of them.
const ROUNDS: usize = 40;

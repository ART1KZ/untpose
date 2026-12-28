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
mod sides;
#[cfg(test)]
mod tests;

use crate::{
    air, balance, band::Band, feet, field::Fields, limb::World, model::Clip, model::Model, model::Pose, rest, rig::Rig,
    touch::Body,
};
use body::Body1;
use carried::Carried;
pub use clips::{solve_long, solve_loop, solve_round};
use elbows::{Around, Swing, choose_elbows};
use equations::{AXES, Next, Stance, Sum};
use feel::{FINE, Felt, Now, feel, hits};
use glam::{Mat3, Quat, Vec3};
pub use plan::{Plan, Second, Seen, lays, plan};
use rayon::prelude::*;
use report::{sinks, why};
pub use report::{unasked, unturned};
use sides::{Sides, choose_sides};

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
        if matches!(round, 0 | 1 | 3 | 6)
            && let Some(ribs) = ribs
        {
            swings = choose_elbows(&b, body, fields.shells, plan, ribs, &now, r, n);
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

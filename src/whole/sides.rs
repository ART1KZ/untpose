//! By which side one part of the body goes past another.
use super::body::Figure;
use super::feel::{FINE, Now, close};
use super::setup::Setup;
use crate::{feet, field::Near, places::Lay, touch};
use glam::Vec3;
use rayon::prelude::*;
use std::collections::HashMap;

/// By which side one part passes another, moment by moment; the key is (moving part, other part).
/// The nearest way out changes sides in the middle of a crossing, so one side is chosen for all of it.
/// In order, so that sums come out the same every time.
pub type Sides = std::collections::BTreeMap<(usize, usize), Vec<Option<Vec3>>>;

pub fn choose_sides(b: &Figure, now: &[Now], fps: f32, old: &Sides, own_side: &[Vec<bool>]) -> Sides {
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
    let gap = (fps * 0.08) as usize;
    passing(b, now, &own, gap, old, &mut out);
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
    around_the_trunk(b, now, &own, gap, &mut out);
    out
}

/// Two sticks can only pass across both of them. What is remembered is which one is on top, not a direction in the room.
fn passing(b: &Figure, now: &[Now], own: &[Vec<usize>], gap: usize, old: &Sides, out: &mut Sides) {
    let n = now.len();
    let line =
        |q: usize, i: usize| b.sticks[q].map(|(bone, end)| (now[i].w.at(bone), now[i].w.m[bone].transform_point3(end)));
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
}

/// The trunk and the head: only when a limb goes so deep that the nearest way out turns around on the way.
fn around_the_trunk(b: &Figure, now: &[Now], own: &[Vec<usize>], gap: usize, out: &mut Sides) {
    let n = now.len();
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
}

/// A hand that a key lays on a leg is not held on the other side of it, where the source had it: one that hung behind the thigh was held there and drawn to
/// the front at once, and the arm turned over. It is let go and not pushed to its side: that was 14 cm right through the thigh, and wrung the arms of other
/// bodies. What draws it to its place finds the way around by itself. Of two arms both move, and the place with them: there it helped nobody.
fn laid_on_legs(s: &Setup, now: &[Now], sides: &mut Sides) {
    let (way_in, gap) = ((0.3 * s.fps) as usize, (s.fps * FINE as f32 * 0.08) as usize);
    let on_leg = |l: &Lay| l.thing.is_none() && l.hangs.is_none() && s.r.legs.iter().any(|x| x.bones.contains(&l.bone));
    for (from, to, l) in s.plan.lays.iter().filter(|x| on_leg(&x.2)) {
        let (Some(hand), Some(leg)) = (s.part(l.hand), s.part(l.bone)) else { continue };
        let (from, to) = (from.saturating_sub(way_in) * FINE, ((to + way_in) * FINE).min(now.len() - 1));
        for (pair, out) in [((hand, leg), l.out), ((leg, hand), -l.out)] {
            let Some(way) = sides.get_mut(&pair) else { continue };
            let with: Vec<Option<f32>> =
                (from..=to).map(|i| way[i].map(|v| v.dot(now[i].w.rot(l.bone) * out))).collect();
            for (a, z) in feet::runs(&with.iter().map(Option::is_some).collect::<Vec<_>>(), gap) {
                if with[a..=z].iter().flatten().sum::<f32>() < 0.0 {
                    way[from + a..=from + z].fill(None);
                }
            }
        }
    }
}

/// By which side a hand has come is not always a matter of what is near: the keys and the recorded person say it. What comes later here wins.
pub fn told_sides(s: &Setup, now: &[Now], sides: &mut Sides) {
    laid_on_legs(s, now, sides);
    let (plan, b, r, rest, ribs, head, n, fine) = (s.plan, &s.b, s.r, &s.rest, s.ribs, s.head, s.n, now.len());
    // A hand on a thing is on the side it was told, and the forearm comes from there too: there is nothing to choose.
    let way_in = (0.3 * s.fps) as usize;
    // A hand on the own chest or on the other arm has come past the front of the trunk. Where a bust or a jacket is in the way there the
    // nearest free place is behind the back, and nobody crosses the arms there.
    for (from, to, l) in plan.lays.iter().filter(|x| x.2.front) {
        let Some((c, _)) = ribs else { continue };
        let ahead = rest.rot(c).inverse() * r.forward;
        for bone in [l.hand, l.arm[1]] {
            let Some(part) = s.part(bone) else { continue };
            for trunk in [b.hips, head.map_or(b.hips, |h| h.0)] {
                let Some(other) = s.part(trunk) else { continue };
                let way = sides.entry((part, other)).or_insert_with(|| vec![None; fine]);
                for i in from.saturating_sub(way_in) * FINE..=((to + way_in) * FINE).min(fine - 1) {
                    way[i] = Some(now[i].w.rot(c) * ahead);
                }
            }
        }
    }
    for (f, bone, other, out) in &plan.sides {
        let (Some(part), Some(to)) = (s.part(*bone), s.part(*other)) else { continue };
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
        let Some(thing) = l.thing.and_then(|t| s.part(t)) else {
            continue;
        };
        for bone in [l.hand, l.arm[1]] {
            let Some(part) = s.part(bone) else { continue };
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
}

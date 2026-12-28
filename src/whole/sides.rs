//! By which side one part of the body goes past another.
use super::body::Body1;
use super::feel::{FINE, Now, close};
use crate::{feet, field::Near, touch};
use glam::Vec3;
use rayon::prelude::*;
use std::collections::HashMap;

/// By which side one part passes another, moment by moment; the key is (moving part, other part).
/// The nearest way out changes sides in the middle of a crossing, so one side is chosen for all of it.
/// In order, so that sums come out the same every time.
pub(super) type Sides = std::collections::BTreeMap<(usize, usize), Vec<Option<Vec3>>>;

pub(super) fn choose_sides(b: &Body1, now: &[Now], fps: f32, old: &Sides, own_side: &[Vec<bool>]) -> Sides {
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

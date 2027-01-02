//! Arms make room for a skirt. It opens for the legs, and an arm that hangs where the cloth has to be goes aside a little.
use crate::{
    cloth,
    field::{Fields, bit},
    limb::{self, World},
    model::{Clip, Model},
    rig::Rig,
    touch::{Body, Kind, Part, closest},
};
use glam::{Quat, Vec3};
use rayon::prelude::*;

/// So far an arm goes aside, in radians. Where a skirt flies up further than that, it is the skirt that is in the way.
const MOST: f32 = 0.2;

/// A skirt as a few flat pieces between the bones of its strips. The real cloth lies on them, up to `thick` further out.
struct Skirt {
    strips: Vec<(Vec<usize>, Vec3)>,
    sign: f32,
    thick: Vec<Vec<f32>>,
    unit: f32,
}

/// One flat piece: its two triangles, the way out, how far out the cloth is, and whether the hem or the waist is at its lower and upper edge.
struct Piece {
    tris: [[Vec3; 3]; 2],
    /// A ball around both.
    mid: Vec3,
    rad: f32,
    out: Vec3,
    thick: f32,
    hem: Option<[Vec3; 2]>,
    top: Option<[Vec3; 2]>,
}

impl Skirt {
    fn pieces(&self, w: &World) -> Vec<Piece> {
        let lines: Vec<Vec<Vec3>> = self
            .strips
            .iter()
            .map(|(b, tip)| b.iter().map(|i| w.at(*i)).chain([w.m[b[b.len() - 1]].transform_point3(*tip)]).collect())
            .collect();
        let mut out = Vec::new();
        for (n, a) in lines.iter().enumerate() {
            let b = &lines[(n + 1) % lines.len()];
            let last = a.len().min(b.len()) - 1;
            for k in 0..last {
                let q = [a[k], b[k], b[k + 1], a[k + 1]];
                let mid = (q[0] + q[1] + q[2] + q[3]) * 0.25;
                out.push(Piece {
                    mid,
                    rad: q.iter().map(|v| v.distance(mid)).fold(0.0, f32::max) * 1.0001,
                    tris: [[q[0], q[1], q[2]], [q[0], q[2], q[3]]],
                    out: (q[2] - q[0]).cross(q[3] - q[1]).normalize_or_zero() * self.sign,
                    thick: self.thick.get(n).and_then(|t| t.get(k)).copied().unwrap_or(0.0),
                    hem: (k + 1 == last).then_some([q[3], q[2]]),
                    top: (k == 0).then_some([q[0], q[1]]),
                });
            }
        }
        out
    }

    /// How far a point has to go, and where to, so that the cloth fits under it. Nothing for what is beside the skirt or far inside it.
    fn wants(&self, x: Vec3, pieces: &[Piece]) -> Option<(f32, Vec3)> {
        // Pieces that are further away than the nearest one so far are not looked at.
        let mut best: Option<(f32, Vec3, &Piece)> = None;
        for p in pieces {
            if best.is_some_and(|b| {
                let far = p.mid.distance(x) - p.rad;
                far > 0.0 && far * far > b.0 * 1.0001
            }) {
                continue;
            }
            for t in &p.tris {
                let c = closest(x, *t);
                let d = c.distance_squared(x);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, c, p));
                }
            }
        }
        let (_, c, p) = best?;
        let off = x - c;
        let high = off.dot(p.out);
        let at = |e: &Option<[Vec3; 2]>| {
            e.is_some_and(|[a, b]| (c - a).cross(b - a).length() < 1e-4 * (b - a).length().max(1e-6))
        };
        if (at(&p.hem) || at(&p.top)) && (off - p.out * high).length() > high.abs() * 0.5 {
            return None;
        }
        let need = p.thick + 0.004 * self.unit - high;
        (need > 0.0 && high > -0.09 * self.unit).then_some((need, p.out))
    }
}

fn skirts(m: &Model, r: &Rig, b: &Body) -> Vec<Skirt> {
    let rest = World::of(m, &m.rest());
    let shape = b.shape(m, &m.rest());
    let unit = r.unit();
    cloth::skirts(m, r, b)
        .into_iter()
        .map(|strips| {
            let mut s = Skirt { sign: 1.0, thick: Vec::new(), unit, strips };
            let mid = s.strips.iter().map(|x| rest.at(x.0[0])).sum::<Vec3>() / s.strips.len() as f32;
            // The pieces follow each other around the body, so one of them tells the way out for all.
            let turn: f32 = s
                .pieces(&rest)
                .iter()
                .map(|p| {
                    let v = p.tris[0][0] - mid;
                    p.out.dot(Vec3::new(v.x, 0.0, v.z))
                })
                .sum();
            s.sign = if turn < 0.0 { -1.0 } else { 1.0 };
            let pieces = s.pieces(&rest);
            let deep = s.strips.iter().map(|x| x.0.len()).max().unwrap_or(1);
            let mut thick = vec![vec![0.0f32; deep]; s.strips.len()];
            let of: Vec<(usize, usize)> = {
                let len: Vec<usize> = s.strips.iter().map(|x| x.0.len()).collect();
                (0..len.len()).flat_map(|n| (0..len[n].min(len[(n + 1) % len.len()])).map(move |k| (n, k))).collect()
            };
            let bones: Vec<usize> = s.strips.iter().flat_map(|x| x.0.iter().copied()).collect();
            for (k, mesh) in m.meshes.iter().enumerate() {
                for (i, w) in mesh.skin.iter().enumerate() {
                    if w.iter().filter(|x| bones.contains(&(x.0 as usize))).map(|x| x.1).sum::<f32>() < 0.6 {
                        continue;
                    }
                    let x = shape[k][i];
                    let Some((_, j, high)) = pieces
                        .iter()
                        .enumerate()
                        .flat_map(|(j, p)| {
                            p.tris.iter().map(move |t| {
                                let c = closest(x, *t);
                                (c.distance(x), j, (x - c).dot(p.out))
                            })
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                    else {
                        continue;
                    };
                    let t = &mut thick[of[j].0][of[j].1];
                    *t = t.max(high.min(0.03 * unit));
                }
            }
            s.thick = thick;
            s
        })
        .collect()
}

/// The skirts of a body, and its arms.
pub struct Room {
    skirts: Vec<Skirt>,
    arms: Vec<Arm>,
    unit: f32,
}

struct Arm {
    side: char,
    /// Its upper bone.
    bone: usize,
    /// Some spots of the skin from the elbow to the finger tips, each on the bone that carries it.
    skin: Vec<(usize, Vec3)>,
    /// What it must not go into: every part of the body but itself and what hangs there.
    free: u128,
}

impl Room {
    pub fn of(m: &Model, r: &Rig, b: &Body) -> Room {
        let (skirts, unit) = (skirts(m, r, b), r.unit());
        if skirts.is_empty() {
            return Room { skirts, arms: Vec::new(), unit };
        }
        let rest = World::of(m, &m.rest());
        let shape = b.shape(m, &m.rest());
        let arms = ['l', 'r']
            .into_iter()
            .filter_map(|side| {
                let (arm, fore) = (r.get(&format!("arm.{side}"))?, r.get(&format!("forearm.{side}"))?);
                let under = |mut i: usize| loop {
                    if i == fore {
                        return true;
                    }
                    match m.nodes[i].parent {
                        Some(p) => i = p,
                        None => return false,
                    }
                };
                let mut seen = std::collections::HashSet::new();
                let mut skin: Vec<(usize, Vec3)> = Vec::new();
                for p in b.parts.iter().filter(|p| p.bones.iter().any(|b| under(*b))) {
                    for v in &p.verts {
                        let (mesh, x) = (&m.meshes[v.0 as usize], shape[v.0 as usize][v.1 as usize]);
                        let bone = mesh.bone_at(v.1 as usize);
                        let k = (x / (0.012 * unit)).floor().as_ivec3();
                        if under(bone) && seen.insert((k.x, k.y, k.z)) {
                            skin.push((bone, rest.m[bone].inverse().transform_point3(x)));
                        }
                    }
                }
                let own = |p: &Part| p.kind != Kind::Solid || p.bones.iter().any(|b| *b == arm || under(*b));
                let free = b.parts.iter().enumerate().take(128).filter(|p| own(p.1)).fold(0, |a, p| a | bit(p.0));
                Some(Arm { side, bone: arm, skin, free })
            })
            .collect();
        Room { skirts, arms, unit }
    }
}

/// Numbers that come and go softly over time, around the end of a loop as well.
fn eased<T: Copy + std::ops::Add<Output = T> + std::ops::Mul<f32, Output = T>>(
    v: &[T],
    size: &dyn Fn(T) -> f32,
    zero: T,
    long: usize,
    looped: bool,
) -> Vec<T> {
    let n = v.len();
    if !looped {
        return crate::arms::ease(v, size, zero, long);
    }
    let round: Vec<T> = v.iter().cycle().skip(n - long.min(n)).take(n + 2 * long.min(n)).copied().collect();
    crate::arms::ease(&round, size, zero, long)[long.min(n)..][..n].to_vec()
}

/// Turns the arms aside at the shoulder as far as the skirt needs, softly over time. Tells whether anything had to move.
pub fn make_room(m: &Model, room: &Room, fields: &Fields, c: &mut Clip, looped: bool) -> bool {
    let Room { skirts, arms, unit } = room;
    let (unit, n) = (*unit, c.frames.len());
    if c.origin.both_hands || n == 0 || skirts.is_empty() {
        return false;
    }
    let worlds: Vec<World> = c.frames.par_iter().map(|p| World::of(m, p)).collect();
    let pieces: Vec<Vec<Vec<Piece>>> =
        worlds.par_iter().map(|w| skirts.iter().map(|s| s.pieces(w)).collect()).collect();
    let mut moved = false;
    for Arm { side, bone, skin, free } in arms {
        let arm = *bone;
        // A hand that carries a thing stays on it, there the cloth gives way.
        let busy: Vec<bool> = (0..n)
            .map(|f| {
                let t = f as f32 / c.fps;
                c.origin.room.iter().any(|b| {
                    !b.path.is_empty() && b.held.iter().any(|h| h.2 == *side && h.0 - 0.1 <= t && t <= h.1 + 0.1)
                })
            })
            .collect();
        let mut turn = vec![Vec3::ZERO; n];
        const ROUNDS: usize = 14;
        // With which turn nothing was in the way. As long as that stays, there is nothing to look for again.
        let mut calm: Vec<Option<Vec3>> = vec![None; n];
        for round in 0..ROUNDS {
            turn.par_iter_mut().zip(&mut calm).enumerate().for_each(|(f, (t, calm))| {
                if busy[f] {
                    *t = Vec3::ZERO;
                    return;
                }
                if *calm == Some(*t) {
                    return;
                }
                let root = worlds[f].at(arm);
                for _ in 0..4 {
                    let q = Quat::from_scaled_axis(*t);
                    let worst = skin
                        .iter()
                        .flat_map(|(bone, at)| {
                            let x = root + q * (worlds[f].m[*bone].transform_point3(*at) - root);
                            skirts
                                .iter()
                                .zip(&pieces[f])
                                .filter_map(move |(s, p)| s.wants(x, p).map(|(need, out)| (need, out, x - root)))
                        })
                        .max_by(|a, b| a.0.total_cmp(&b.0));
                    let Some((need, out, lever)) = worst else {
                        *calm = Some(*t);
                        break;
                    };
                    let by = lever.cross(out) / (lever.cross(out).length_squared() + (0.05 * unit).powi(2)) * need;
                    *t = (Quat::from_scaled_axis(by.clamp_length_max(0.2)) * q).to_scaled_axis().clamp_length_max(MOST);
                }
            });
            if round + 1 == ROUNDS || n < 3 {
                break;
            }
            let was = turn.clone();
            let near = |f: usize, by: isize| {
                if looped {
                    (f as isize + by).rem_euclid(n as isize) as usize
                } else {
                    (f as isize + by).clamp(0, n as isize - 1) as usize
                }
            };
            for (f, t) in turn.iter_mut().enumerate() {
                *t = was[f] * 0.5 + (was[near(f, -1)] + was[near(f, 1)]) * 0.25;
            }
        }
        if turn.iter().all(|t| t.length() < 0.01) {
            continue;
        }
        // An arm that has come around the skirt does not fall back at once: it goes aside before it has to, and comes back as slowly.
        let long = (0.25 * c.fps) as usize;
        turn = eased(&turn, &|v| v.length(), Vec3::ZERO, long, looped);
        // Where the chest is in the way it stays: cloth on an arm is seen less than an arm in the body.
        let back: Vec<f32> = turn
            .par_iter()
            .enumerate()
            .map(|(f, t)| {
                let (root, body) = (worlds[f].at(arm), fields.place(&worlds[f]));
                let deep = |share: f32| {
                    let q = Quat::from_scaled_axis(*t * share);
                    skin.iter()
                        .map(|(bone, at)| root + q * (worlds[f].m[*bone].transform_point3(*at) - root))
                        .filter_map(|x| body.worst(x, *free, |_| 0.0))
                        .map(|d| d.depth)
                        .fold(0.0, f32::max)
                };
                if t.length() < 1e-3 {
                    return 0.0;
                }
                let most = deep(0.0) + 0.002 * unit;
                let (mut free, mut shut) = (0.0, 1.0);
                if deep(1.0) <= most {
                    return 0.0;
                }
                for _ in 0..5 {
                    let half = (free + shut) * 0.5;
                    *(if deep(half) <= most { &mut free } else { &mut shut }) = half;
                }
                1.0 - free
            })
            .collect();
        for (t, b) in turn.iter_mut().zip(eased(&back, &|b| b, 0.0, 2 * long, looped)) {
            // Softened it is lower where it was highest. Twice as long as the way aside: both at once threw the arm.
            *t *= 1.0 - (b * 1.2).min(1.0);
        }
        for f in 0..n {
            if let Some(d) = (0..n).filter(|k| busy[*k]).map(|k| k.abs_diff(f)).min() {
                turn[f] *= (d as f32 / long.max(1) as f32).min(1.0);
            }
        }
        moved = true;
        for (f, t) in turn.iter().enumerate() {
            let w = &worlds[f];
            limb::set_rot(m, &mut c.frames[f], w, arm, Quat::from_scaled_axis(*t) * w.rot(arm));
        }
    }
    moved
}

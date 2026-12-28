//! Where an elbow goes when the hand leaves it free.
use super::body::Body1;
use super::feel::{FINE, Now};
use super::plan::Plan;
use crate::{feet, field::bit, limb::World, rig::Rig, touch::Body};
use glam::{Quat, Vec3};
use rayon::prelude::*;

/// An arm between its shoulder and its wrist: the elbow can be anywhere on a circle around that line.
pub(super) struct Around {
    pub(super) shoulder: Vec3,
    pub(super) mid: Vec3,
    pub(super) axis: Vec3,
    pub(super) top: Vec3,
    pub(super) side: Vec3,
    pub(super) round: f32,
    pub(super) out: Vec3,
    pub(super) up: Vec3,
    pub(super) front: Vec3,
    pub(super) long: f32,
    /// The straighter the arm, the less the place of its elbow means.
    pub(super) firm: f32,
}

impl Around {
    /// `ribs` is the chest and how a person who faces +Z sits in it.
    pub(super) fn of(w: &World, ribs: (usize, Quat), arm: [usize; 3]) -> Option<Around> {
        let (s, e, h) = (w.at(arm[0]), w.at(arm[1]), w.at(arm[2]));
        let (upper, lower, far) = (s.distance(e), e.distance(h), s.distance(h));
        if far < 1e-4 || upper < 1e-4 || lower < 1e-4 {
            return None;
        }
        let q = w.rot(ribs.0) * ribs.1;
        let (front, up, left) = (q * Vec3::Z, q * Vec3::Y, q * Vec3::X);
        let out = if (s - w.at(ribs.0)).dot(left) >= 0.0 { left } else { -left };
        let axis = (h - s) / far;
        let c = ((upper * upper + far * far - lower * lower) / (2.0 * far)).clamp(-upper, upper);
        let round = (upper * upper - c * c).max(0.0).sqrt();
        let top = (up - axis * axis.dot(up)).normalize_or(front);
        let side = {
            let x = top.cross(axis);
            if x.dot(out) < 0.0 { -x } else { x }
        };
        Some(Around {
            shoulder: s,
            mid: s + axis * c,
            axis,
            top,
            side,
            round,
            out,
            up,
            front,
            long: upper + lower,
            firm: ((round / upper.min(lower) - 0.15) / 0.35).clamp(0.0, 1.0),
        })
    }
    /// Zero is up, ninety outwards, a hundred and eighty down.
    pub(super) fn elbow(&self, deg: f32) -> Vec3 {
        let (s, c) = deg.to_radians().sin_cos();
        self.mid + (self.top * c + self.side * s) * self.round
    }
}

/// The bones of an arm, the joint of the trunk it hangs on, and the angle of its elbow in every frame where the hand has a place.
pub(super) type Swing = ([usize; 3], usize, Vec<Option<f32>>);

/// Chooses the way of each elbow for the whole clip at once: near to where people have it for such a wrist, with a wrist that is not
/// broken, a forearm that is not wrung, out of the body and the thing, and without jumps. Frame by frame it would creep into the
/// end of a joint and stay there.
pub(super) fn choose_elbows(
    b: &Body1,
    body: &Body,
    shells: u128,
    plan: &Plan,
    ribs: (usize, Quat),
    now: &[Now],
    r: &Rig,
    n: usize,
) -> Vec<Swing> {
    const STEPS: usize = 72;
    let wide = 360.0 / STEPS as f32;
    let cm = r.metre / 100.0;
    let mut out: Vec<Swing> = Vec::new();
    for side in ["l", "r"] {
        let Some(hand) = r.get(&format!("hand.{side}")) else { continue };
        let lay_at: Vec<Option<&crate::places::Lay>> = (0..n)
            .map(|f| {
                plan.lays.iter().find(|l| l.2.hand == hand && l.2.hangs.is_none() && f >= l.0 && f <= l.1).map(|l| &l.2)
            })
            .collect();
        let Some(first) = lay_at.iter().flatten().next() else { continue };
        let arm = [first.arm[0], first.arm[1], hand];
        let Some(at) = b.shoulder[arm[0]] else { continue };
        let own = body
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.bones.iter().any(|x| arm.contains(x)))
            .fold(0u128, |s, (i, _)| s | bit(i));
        // What every angle costs in every frame.
        let cost: Vec<Option<(f32, Vec<f32>)>> = (0..n)
            .into_par_iter()
            .map(|f| {
                let l = lay_at[f]?;
                let w = &now[f * FINE].w;
                let a = Around::of(w, ribs, arm)?;
                let (palm, fingers) = (w.rot(l.bone) * -l.out, w.rot(l.bone) * l.fingers);
                let h = w.at(hand);
                let seen = |v: Vec3| Vec3::new(v.dot(a.front), v.dot(a.out), v.dot(a.up));
                let told = crate::elbow::guess(&crate::elbow::Arm {
                    wrist: seen(h - a.shoulder) / a.long,
                    palm: seen(palm),
                    fingers: seen(fingers),
                    upper: a.shoulder.distance(w.at(arm[1])) / a.long,
                    down: seen(Vec3::NEG_Y),
                });
                let near = &now[f * FINE].placed;
                Some((
                    a.round,
                    (0..STEPS)
                        .map(|i| {
                            let deg = i as f32 * wide;
                            let e = a.elbow(deg);
                            let off = (deg - told.turn + 180.0).rem_euclid(360.0) - 180.0;
                            let fore = (h - e).normalize_or(a.axis);
                            let bend = fingers.angle_between(fore).to_degrees();
                            // The palm of a hand held out to be shaken looks to the middle of the body, along the hinge of the elbow.
                            let hinge =
                                fore.cross(a.shoulder - e).normalize_or_zero() * if side == "l" { 1.0 } else { -1.0 };
                            let flat = (palm - fore * palm.dot(fore)).normalize_or_zero();
                            let wrung = if hinge == Vec3::ZERO || flat == Vec3::ZERO {
                                0.0
                            } else {
                                hinge.angle_between(flat).to_degrees()
                            };
                            let deep = [(a.shoulder, e, [0.55, 0.75, 0.95]), (e, h, [0.2, 0.45, 0.7])]
                                .iter()
                                .flat_map(|(p, q, u)| u.iter().map(move |u| p.lerp(*q, *u)))
                                .filter_map(|x| near.worst(x, own | shells, |_| -3.0 * cm))
                                .map(|d| (d.depth / cm).powi(2))
                                .sum::<f32>();
                            // The net knows how the palm is held; the two prices for a wrist only speak where nobody ever was.
                            2.0 * a.firm * told.sure.powi(2) * (off / 25.0).powi(2)
                                + 0.25
                                    * (((wrung - 45.0).max(0.0) / 20.0).powi(2)
                                        + ((bend - 35.0).max(0.0) / 15.0).powi(2))
                                + deep
                        })
                        .collect(),
                ))
            })
            .collect();
        // The cheapest way through the clip.
        let most = cost.iter().flatten().map(|c| c.0).fold(1e-6, f32::max);
        let mut angle = vec![None; n];
        for (from, to) in feet::runs(&cost.iter().map(Option::is_some).collect::<Vec<_>>(), 0) {
            let Some((_, c)) = &cost[from] else { continue };
            let mut sum = c.clone();
            let mut back: Vec<Vec<u8>> = Vec::new();
            for c in cost[from + 1..=to].iter().flatten() {
                let turn = (wide / 10.0 * c.0 / most).powi(2);
                let mut way = vec![0u8; STEPS];
                sum = (0..STEPS)
                    .map(|i| {
                        let (k, best) = (0..=8usize)
                            .map(|k| {
                                let j = (i + STEPS + k - 4) % STEPS;
                                (k, sum[j] + (k as f32 - 4.0).powi(2) * turn)
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .unwrap_or((4, f32::MAX));
                        way[i] = k as u8;
                        best + c.1[i]
                    })
                    .collect();
                back.push(way);
            }
            let mut i = (0..STEPS).min_by(|a, b| sum[*a].total_cmp(&sum[*b])).unwrap_or(0);
            for f in (from..=to).rev() {
                angle[f] = Some(i as f32 * wide);
                if f > from {
                    i = (i + STEPS + back[f - from - 1][i] as usize - 4) % STEPS;
                }
            }
        }
        // The steps of five degrees are smoothed away.
        let even: Vec<Option<f32>> = (0..n)
            .map(|f| {
                let mid: f32 = angle[f]?;
                let near: Vec<f32> = (f.saturating_sub(4)..(f + 5).min(n))
                    .filter_map(|g| angle[g])
                    .map(|x: f32| (x - mid + 180.0).rem_euclid(360.0) - 180.0)
                    .collect();
                Some(mid + near.iter().sum::<f32>() / near.len() as f32)
            })
            .collect();
        out.push((arm, at, even));
    }
    out
}

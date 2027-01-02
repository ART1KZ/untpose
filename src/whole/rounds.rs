//! What changes from round to round, and is found out anew before the equations are written.
use super::elbows::{Swing, choose_elbows};
use super::feel::{FINE, Felt, Now, feel, hits};
use super::setup::{Setup, thrown};
use super::sides::{Sides, choose_sides, told_sides};
use super::{ROUNDS, still};
use crate::{air, balance, limb::World, model::Clip, model::Pose};
use glam::Vec3;
use rayon::prelude::*;

/// So much harder than the recorded person an arm may be thrown about before that counts, per second and second: a lively gesture has as much.
const ROUGH: f32 = 22.0;

/// The state of the calculation between two rounds.
pub struct Rounds<'a> {
    pub now: Vec<Now<'a>>,
    pub sides: Sides,
    pub aims: Aims,
    /// What the flight does otherwise than somebody asked.
    pub flight: Vec<String>,
    /// How every frame stood when its skin was last felt.
    felt: Vec<Option<Pose>>,
}

/// Where parts of the body should go that no key speaks about.
#[derive(Default)]
pub struct Aims {
    /// How much harder than the source each arm is thrown about, frame by frame.
    pub rough: Vec<Vec<f32>>,
    pub swings: Vec<Swing>,
    /// Where the centre of mass has to be in a frame, and how much that matters.
    pub weight: Vec<(usize, Vec3, f32)>,
    /// How high every sole is carried while it goes somewhere else.
    pub carry: Vec<Vec<f32>>,
}

impl Aims {
    pub fn rough_at(&self, s: &Setup, bone: usize, f: usize) -> f32 {
        s.wing[bone].map_or(0.0, |k| self.rough[k][f])
    }
}

impl<'a> Rounds<'a> {
    pub fn new(s: &Setup<'a>) -> Rounds<'a> {
        let fine = (s.n - 1) * FINE + 1;
        let now = (0..fine)
            .map(|_| Now {
                w: World::default(),
                placed: s.fields.place_by(&|_| glam::Mat4::IDENTITY),
                felt: s.b.limbs.iter().map(|_| Felt::default()).collect(),
                hits: Vec::new(),
                by: Vec::new(),
                moved: true,
            })
            .collect();
        let aims = Aims { rough: vec![vec![0.0; s.n]; s.wings.len()], ..Aims::default() };
        Rounds { now, sides: Sides::new(), aims, flight: Vec::new(), felt: vec![None; s.n] }
    }

    /// Everything the equations of this round want to know.
    pub fn look(&mut self, s: &Setup, c: &Clip, round: usize) {
        self.feel(s, c);
        if !s.plan.apart {
            self.sides = choose_sides(&s.b, &self.now, c.fps * FINE as f32, &self.sides, &s.own_side);
        }
        told_sides(s, &self.now, &mut self.sides);
        if round > 7 && !s.plan.apart {
            self.compare_arms(s);
        }
        self.find_contacts(s);
        if matches!(round, 0 | 1 | 3 | 6)
            && let Some(ribs) = s.ribs
        {
            self.aims.swings = choose_elbows(&s.b, s.body, s.fields.shells, s.plan, ribs, &self.now, s.r, s.n);
        }
        if round.is_multiple_of(3) && round < ROUNDS - 3 && !s.plan.apart {
            self.balance(s, c);
        }
        self.aims.carry = self.carried_feet(s);
    }

    /// Most of the time goes into feeling every point of the skin. Where nothing has moved by more than a hair since that was last done, it still holds.
    fn feel(&mut self, s: &Setup, c: &Clip) {
        let (m, b, n, hair, watched) = (s.m, &s.b, s.n, s.hair, &s.watched);
        let felt = &mut self.felt;
        let fresh: Vec<bool> = c
            .frames
            .par_iter()
            .zip(&*felt)
            .map(|(p, was)| was.as_ref().is_none_or(|q: &Pose| !still(p, q, watched, hair)))
            .collect();
        for (f, x) in fresh.iter().enumerate() {
            if *x {
                felt[f] = Some(c.frames[f].clone());
            }
        }
        self.now.par_iter_mut().enumerate().for_each(|(i, x)| {
            let (f, k) = (i / FINE, i % FINE);
            x.w.between(m, &c.frames[f], &c.frames[(f + 1).min(n - 1)], k as f32 / FINE as f32);
            x.moved = fresh[f] || k > 0 && fresh[(f + 1).min(n - 1)];
            if !x.moved {
                return;
            }
            x.placed.stand(&|i| x.w.m[i]);
            for (l, felt) in x.felt.iter_mut().enumerate() {
                feel(b, l, &x.w, &x.placed, felt);
            }
        });
    }

    fn compare_arms(&mut self, s: &Setup) {
        let n = s.n;
        let now: Vec<&World> = self.now.iter().step_by(FINE).map(|x| &x.w).collect();
        for ((v, was), rough) in thrown(&s.wings, s.fps, &now).iter().zip(&s.calm_source).zip(&mut self.aims.rough) {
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

    /// Looking for the way out of a body costs more than all the sums together.
    fn find_contacts(&mut self, s: &Setup) {
        let (b, sides) = (&s.b, &self.sides);
        self.now.par_iter_mut().enumerate().for_each(|(i, x)| {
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
            x.hits = (0..b.limbs.len()).map(|l| hits(b, l, &x.placed, &x.felt[l], sides, i)).collect();
            x.by = by;
        });
    }

    /// Where the weight has to be: on a parabola in the air, over the feet on the ground.
    fn balance(&mut self, s: &Setup, c: &Clip) {
        let (m, r, plan, unit, held, now) = (s.m, s.r, s.plan, s.unit, &s.held, &self.now);
        let (fly, told) = air::flight(m, r, c, held);
        // A flaw is told with the flaws. Over the seam of a loop nobody but this calculation sees the whole jump.
        let seen = |x: &air::Odd| x.from > plan.before && plan.shown.is_none_or(|l| x.to < plan.before + l);
        self.flight = told
            .into_iter()
            .filter(|x| x.from >= plan.before && plan.shown.is_none_or(|l| x.from <= plan.before + l))
            .filter(|x| !x.flaw || !seen(x))
            .map(|x| format!("the flight at {:.2} s {}", x.from - plan.before, x.text))
            .collect();
        let mut goals: Vec<(usize, Vec3, f32)> = fly.into_iter().map(|(f, p)| (f, p, 12.0)).collect();
        for (f, d) in balance::lean(m, r, c).into_iter().enumerate() {
            if d.length() > 1e-4 * unit && !held[f] {
                goals.push((f, air::centre(r, &now[f * FINE].w) + d, 4.0));
            }
        }
        for g in std::mem::take(&mut self.aims.weight) {
            if !goals.iter().any(|x| x.0 == g.0) {
                goals.push(g);
            }
        }
        self.aims.weight = goals;
    }

    /// A foot on its way somewhere else is carried, not dragged, as long as something else stands or the body flies.
    fn carried_feet(&self, s: &Setup) -> Vec<Vec<f32>> {
        let (b, plan, r, n, flies, held, now) = (&s.b, s.plan, s.r, s.n, &s.flies, &s.held, &self.now);
        let speed: Vec<Vec<f32>> = b
            .soles
            .iter()
            .map(|sole| {
                (0..n)
                    .map(|f| {
                        let (p, q) = (
                            sole.ball_at(&now[f.saturating_sub(1) * FINE].w),
                            sole.ball_at(&now[(f + 1).min(n - 1) * FINE].w),
                        );
                        Vec3::new(q.x - p.x, 0.0, q.z - p.z).length() * s.fps * 0.5 / r.hip_height
                    })
                    .collect()
            })
            .collect();
        (0..b.soles.len())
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
                        let swing = 0.05 * ((speed[k][f] - 0.06) / 0.22).clamp(0.0, 1.0);
                        r.hip_height * swing.min(plan.too_high(f, b.soles[k].side))
                    })
                    .collect()
            })
            .collect()
    }
}

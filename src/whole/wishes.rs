//! The wishes of one frame, each a function of its own. All of them are weighed together, so the numbers beside `sum.add` say which one gives way.
//! They are added up in this order: another one changes the last digits of every motion.
use super::elbows::Around;
use super::equations::{AXES, Stance, Sum};
use super::feel::Now;
use super::plan::Seen;
use super::raised;
use super::rounds::Aims;
use super::setup::Setup;
use crate::{air, limb::World, rest::Lies};
use glam::{Quat, Vec3};

/// How firmly the chest keeps its turn in the room; keys that speak about it are three times as strong.
const UPRIGHT: f32 = 1.3;
/// How freely a held thing may move between its keys, in radians.
const CONE: f32 = 0.7;

/// A foot that may be as high as this is on its way through the air and goes as it likes; a share of the height of the pelvis.
const LOW: f32 = 0.08;

/// One frame of the clip in one round of the calculation.
pub struct Frame<'a> {
    pub s: &'a Setup<'a>,
    pub f: usize,
    pub w: &'a World,
    pub st: Stance<'a>,
    pub aims: &'a Aims,
}

impl Frame<'_> {
    /// What only the frame itself is asked. Contacts are asked between the frames too.
    pub fn wishes(&self, sum: &mut Sum) {
        self.points(sum);
        self.axes(sum);
        self.blades(sum);
        self.chest(sum);
        self.looks(sum);
        self.standing_feet(sum);
        self.low_feet(sum);
        self.ground(sum);
        let lowest = self.lying(sum);
        self.flat_palms(sum);
        self.somebody_stands(sum, lowest);
        self.limbs_above_floor(sum);
        self.room(sum);
        self.hinges(sum);
        self.ranges(sum);
        self.touches(sum);
        self.elbows(sum);
        self.second_hand(sum);
        self.weight(sum);
    }

    /// Two parts of the body do not go through each other. `u` is how far the moment is on its way to the next frame.
    pub fn contacts(&self, sum: &mut Sum, now: &Now, u: f32) {
        let (b, st, unit) = (&self.s.b, &self.st, self.s.unit);
        for h in now.hits.iter().flatten() {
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
            let soft = self.aims.rough_at(self.s, h.bone, self.f).max(self.aims.rough_at(self.s, h.other, self.f));
            sum.add(&row, h.over, 22.0 / (1.0 + 3.0 * soft * soft) / unit, u);
        }
    }

    /// What the keys want to lie on the ground in this frame.
    fn lies(&self) -> &[Lies] {
        self.s.plan.rests.get(self.f).map_or(&[], |x| x)
    }

    fn pin(&self, sum: &mut Sum, bone: usize, at: Vec3, to: Vec3, weight: f32) {
        let (w, st, unit) = (self.w, &self.st, self.s.unit);
        let x = w.m[bone].transform_point3(at);
        for a in AXES {
            let mut row = st.row();
            st.point(&mut row, bone, x, a);
            sum.add(&row, (to - x).dot(a), weight / unit, 0.0);
        }
    }

    /// A point that should be somewhere.
    fn points(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, plan, b, unit) = (self.f, self.w, &self.st, s.plan, &s.b, s.unit);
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
                self.pin(sum, p.bone, p.at, p.to + off.clamp_length_max(p.slack), p.weight);
            }
        }
    }

    /// A direction somebody asked for.
    fn axes(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, plan, unit, ribs) = (self.f, self.w, &self.st, s.plan, s.unit, s.ribs);
        // Who reaches for something does not mind how he was told to stand.
        let reach = plan.lays.iter().filter(|l| f >= l.0 && f <= l.1).map(|l| l.2.help(w, unit)).fold(0.0, f32::max);
        for p in plan.axes.iter().filter(|p| p.frame == f) {
            let weight = if ribs.is_some_and(|c| c.0 == p.bone) { p.weight * (1.0 - 0.8 * reach) } else { p.weight };
            let v = w.rot(p.bone) * p.at;
            for a in AXES {
                let mut row = st.row();
                st.turn(&mut row, p.bone, v, a, 99);
                sum.add(&row, (p.to - v).dot(a), weight, 0.0);
            }
        }
    }

    /// Where a held thing points, within a cone.
    fn blades(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, plan) = (self.f, self.w, &self.st, s.plan);
        for (_, node, to) in plan.blades.iter().filter(|x| x.0 == f) {
            let v = w.m[*node].transform_vector3(Vec3::Y).normalize_or(*to);
            let off = v.angle_between(*to) - CONE;
            if off <= 0.0 {
                continue;
            }
            let to = Quat::from_axis_angle(v.cross(*to).normalize_or(v.any_orthonormal_vector()), off.min(0.6)) * v;
            for a in AXES {
                let mut row = st.row();
                st.turn(&mut row, *node, v, a, 99);
                sum.add(&row, (to - v).dot(a), 4.0, 0.0);
            }
        }
    }

    /// The chest stays in the room as the source has it.
    fn chest(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, chest) = (self.f, self.w, &self.st, &s.chest);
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
    }

    /// The eyes go where they were told, as far as a neck goes.
    fn looks(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, plan, unit, ribs, rest, r, head, above) =
            (self.f, self.w, &self.st, s.plan, s.unit, s.ribs, &s.rest, s.r, s.head, s.above);
        if let Some((h, axis)) = head {
            for (_, [from, to], u, weight) in plan.looks.iter().filter(|x| x.0 == f) {
                let now = |s: &Seen| s.0.map_or(s.1, |b| w.m[b].transform_point3(s.1));
                let to = &now(from).lerp(now(to), *u);
                let v = w.rot(h) * axis;
                let to = (*to - w.at(h) - Vec3::Y * 0.08 * unit).normalize_or(v);
                let to = ribs
                    .map_or(to, |(c, _)| crate::solve::head_way(w.rot(c) * (rest.rot(c).inverse() * r.forward), to));
                // Only the neck and the head follow the eyes, and not beyond what a neck can do: a chest that goes along wrings the waist.
                for a in AXES {
                    let mut row = st.row();
                    st.turn(&mut row, h, v, a, above);
                    sum.add(&row, (to - v).clamp_length_max(0.6).dot(a), *weight, 0.0);
                }
                // And the horizon stays level, as far as the body stands: a direction alone lets the head fall to a shoulder.
                let side = w.rot(h) * (rest.rot(h).inverse() * Vec3::Y.cross(r.forward));
                let up = ribs.map_or(1.0, |(c, _)| (w.rot(c) * (rest.rot(c).inverse() * Vec3::Y)).y).clamp(0.0, 1.0);
                let mut row = st.row();
                st.turn(&mut row, h, side, Vec3::Y, above);
                sum.add(&row, (-side.y).clamp(-0.5, 0.5), *weight * 0.8 * up, 0.0);
            }
        }
    }

    /// A foot that stands stays on its spot.
    fn standing_feet(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, plan, b, unit, height, toes) =
            (self.f, self.w, &self.st, s.plan, &s.b, s.unit, &s.height, &s.toes);
        for stand in plan.stands.iter().filter(|x| f >= x.from && f <= x.to) {
            let Some(k) = b.soles.iter().position(|x| x.side == stand.foot) else { continue };
            let (sole, (ball, heel)) = (&b.soles[k], height[k]);
            let foot = sole.limb[2];
            // On a step it is as high over it as over the floor.
            let high = |x: Vec3| b.ground.at(x) - b.ground.floor;
            let (ball, heel) =
                (ball + high(Vec3::new(stand.spot.x, sole.ball_at(w).y, stand.spot.z)), heel + high(sole.heel_at(w)));
            // Down, unless the keys have raised it: between two of them it goes from one height to the other.
            let asked = raised(&plan.heels[sole.side], f, (0.2 * s.fps) as usize);
            let x = sole.heel_at(w);
            // A foot whose toes are up stands on its heel, and the ball goes in an arc over it.
            let (long, up) = (sole.ball_at(w) - x, (-asked).max(0.0));
            let short = long.length() - (long.length_squared() - up * up).max(0.0).sqrt();
            let spot = stand.spot - long.with_y(0.0).normalize_or_zero() * short;
            self.pin(sum, foot, sole.ball, Vec3::new(spot.x, ball + up, spot.z), 40.0);
            if let (Some((toe, top)), true) = (toes[k], up == 0.0) {
                let v = w.rot(toe) * top;
                for a in AXES {
                    let mut row = st.row();
                    st.turn(&mut row, toe, v, a, 1);
                    sum.add(&row, (Vec3::Y - v).clamp_length_max(1.0).dot(a), 2.5, 0.0);
                }
            }
            if asked != 0.0 || x.y - heel < 0.05 * unit {
                let mut row = st.row();
                st.point(&mut row, foot, x, Vec3::Y);
                sum.add(&row, heel + asked.max(0.0) - x.y, 12.0 / unit, 0.0);
            }
        }
    }

    /// A foot that slides or turns on its ball stands nowhere and goes where the motion takes it, but hardly higher than the recorded person had it: with a
    /// shorter foot or a thicker sole it would hang there. The lowest point of the sole is drawn down, so a step still lands on its heel.
    fn low_feet(&self, sum: &mut Sum) {
        let (s, f, w, st) = (self.s, self.f, self.w, &self.st);
        for sole in &s.b.soles {
            let most = s.plan.too_high(f, sole.side);
            if most >= LOW || s.held[f] || s.plan.stands.iter().any(|x| x.foot == sole.side && f >= x.from && f <= x.to)
            {
                continue;
            }
            let low = sole
                .points()
                .map(|(bone, p)| (bone, w.m[bone].transform_point3(p)))
                .map(|(bone, x)| (x.y - s.b.ground.at(x) - most * s.r.hip_height, bone, x))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((high, bone, x)) = low.filter(|x| x.0 > 0.0) {
                let mut row = st.row();
                st.point(&mut row, bone, x, Vec3::Y);
                sum.add(&row, -high, 12.0 / s.unit, 0.0);
            }
        }
    }

    /// The soles.
    fn ground(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, b, unit, carry) = (self.f, self.w, &self.st, &s.b, s.unit, &self.aims.carry);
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
    }

    /// Knees, elbows, hands and the seat of somebody who is down there.
    fn lying(&self, sum: &mut Sum) -> Option<(f32, usize, Vec3)> {
        let s = self.s;
        let (f, w, st, plan, unit, r, skins) = (self.f, self.w, &self.st, s.plan, s.unit, s.r, s.skins);
        // What else comes down there lies on it: it does not sink in, does not hang over it, and does not slide unless the person did.
        let told = self.lies();
        let mut lowest: Option<(f32, usize, Vec3)> = None;
        for (k, skin) in skins.iter().enumerate() {
            let on = told.iter().find(|x| x.skin == k);
            if if skin.foot().is_some() {
                on.is_none() || plan.stands.iter().any(|x| Some(x.foot) == skin.foot() && f >= x.from && f <= x.to)
            } else {
                on.is_none() && !skin.may(w, r)
            } {
                continue;
            }
            let low = skin.low(w);
            let Some(first) = low.first().map(|x| (x.0 + skin.soft, x.1, x.2)) else { continue };
            if lowest.is_none_or(|x| first.0 < x.0) {
                lowest = Some(first);
            }
            let mut taken: Vec<Vec3> = Vec::new();
            for (y, bone, x) in low.into_iter().take_while(|x| x.0 < -skin.soft) {
                if taken.len() == 4 {
                    break;
                }
                if taken.iter().any(|t| t.distance(x) < 0.06 * unit) {
                    continue;
                }
                taken.push(x);
                let mut row = st.row();
                st.point(&mut row, bone, x, Vec3::Y);
                sum.add(&row, -skin.soft - y, 15.0 / unit, 0.0);
            }
            let Some(on) = on else { continue };
            let over = first.0 - on.gap;
            if over > 0.0 {
                let mut row = st.row();
                st.point(&mut row, first.1, first.2, Vec3::Y);
                sum.add(&row, -over, 14.0 * on.weight / unit, 0.0);
            }
            if let Some(spot) = on.spot {
                let x = w.at(skin.bone);
                for a in [Vec3::X, Vec3::Z] {
                    let mut row = st.row();
                    st.point(&mut row, skin.bone, x, a);
                    sum.add(&row, (spot - x).dot(a), 8.0 * on.weight / unit, 0.0);
                }
            }
        }
        lowest
    }

    /// A palm that carries stays flat.
    fn flat_palms(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, flat) = (self.f, self.w, &self.st, &s.flat);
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
    }

    /// Something of a body that does not fly is on the ground.
    fn somebody_stands(&self, sum: &mut Sum, lowest: Option<(f32, usize, Vec3)>) {
        let s = self.s;
        let (f, w, st, plan, b, unit, flies, stands, held, carry) =
            (self.f, self.w, &self.st, s.plan, &s.b, s.unit, &s.flies, &s.stands, &s.held, &self.aims.carry);
        if !flies[f]
            && stands[f]
            && !plan.stands.iter().any(|x| f >= x.from && f <= x.to)
            && !held[f]
            && !self.lies().iter().any(|x| x.weight > 0.5)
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
    }

    /// No skin of an arm or a leg is under the floor.
    fn limbs_above_floor(&self, sum: &mut Sum) {
        let s = self.s;
        let (w, st, b, unit) = (self.w, &self.st, &s.b, s.unit);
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
    }

    /// What stands around the body.
    fn room(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, plan, b, unit, ribs, m) = (self.f, self.w, &self.st, s.plan, &s.b, s.unit, s.ribs, s.m);
        // Flesh gives way a little where it lies on something.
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
                let way_in = (0.3 * s.fps) as usize;
                let held = plan
                    .lays
                    .iter()
                    .filter(|x| {
                        x.2.thing == Some(block.node) && x.2.arm[0] == l.root && f + way_in >= x.0 && f <= x.1 + way_in
                    })
                    .map(|x| w.rot(x.2.bone) * x.2.out)
                    .next()
                    .filter(|o| o.y.abs() < 0.7);
                push(&mut l.skin.iter().map(|s| (s.bone, s.at)), w.at(l.root), 0.004 * unit, held);
            }
            let middle = b.chain[b.hips].first().map_or(w.at(b.hips), |_| w.at(ribs.map_or(b.hips, |x| x.0)));
            push(&mut b.trunk.iter().copied(), middle, 0.012 * unit, None);
        }
    }

    /// Elbows and knees bend one way only.
    fn hinges(&self, sum: &mut Sum) {
        let s = self.s;
        let (w, st, b, unit) = (self.w, &self.st, &s.b, s.unit);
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
    }

    /// Joints that turn only so far.
    fn ranges(&self, sum: &mut Sum) {
        let s = self.s;
        let (w, st, plan, b) = (self.w, &self.st, s.plan, &s.b);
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
    }

    /// Hands that lie on something.
    fn touches(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, plan, b, unit) = (self.f, self.w, &self.st, s.plan, &s.b, s.unit);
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
    }

    /// Where the elbow of such a hand goes.
    fn elbows(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, unit, ribs, swings) = (self.f, self.w, &self.st, s.unit, s.ribs, &self.aims.swings);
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
    }

    /// The other hand on a handle.
    fn second_hand(&self, sum: &mut Sum) {
        let s = self.s;
        let (w, st, plan, unit) = (self.w, &self.st, s.plan, s.unit);
        if let Some(second) = &plan.second {
            let (x, y) =
                (w.m[second.hand].transform_point3(second.at), w.m[second.thing].transform_point3(second.down));
            let (v, along) =
                (w.rot(second.hand) * second.axis, w.m[second.thing].transform_vector3(Vec3::Y).normalize_or(Vec3::Y));
            for a in AXES {
                let mut row = st.row();
                st.point(&mut row, second.hand, x, a);
                st.point(&mut row, second.thing, y, -a);
                sum.add(&row, (y - x).dot(a), 30.0 / unit, 0.0);
                let mut row = st.row();
                st.turn(&mut row, second.hand, v, a, 99);
                st.turn(&mut row, second.thing, along, -a, 99);
                sum.add(&row, (along - v).dot(a), 5.0, 0.0);
            }
        }
    }

    /// Where the weight has to be.
    fn weight(&self, sum: &mut Sum) {
        let s = self.s;
        let (f, w, st, b, unit, r, weight) = (self.f, self.w, &self.st, &s.b, s.unit, s.r, &self.aims.weight);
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
}

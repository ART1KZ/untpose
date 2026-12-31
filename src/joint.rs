//! How far a human joint goes.
use crate::{
    limb::World,
    model::{Clip, Model},
    rig::Rig,
};
use glam::{Quat, Vec3};

/// How far a bone may turn away from where its neighbour carries it: `from` is that direction seen from the neighbour.
pub struct Range {
    pub name: String,
    pub bone: usize,
    pub base: usize,
    pub axis: Vec3,
    pub from: Vec3,
    pub most: f32,
    /// How hard it is. A comfortable range is a wish, the end of a joint is not.
    pub firm: f32,
    /// How far a foot is rolled over. The check always looks at it; a motion is only held to it if a foot lies on a wall somewhere in it: recorded
    /// people stay inside it by themselves, and one more wish changes how all the others are met.
    pub roll: bool,
}

impl Range {
    /// The direction of the bone and the one it would have at rest, both in the world.
    pub fn now(&self, w: &World) -> (Vec3, Vec3) {
        (w.rot(self.bone) * self.axis, w.rot(self.base) * self.from)
    }
    /// Radians past the limit, zero inside it.
    pub fn over(&self, w: &World) -> f32 {
        let (v, home) = self.now(w);
        (v.angle_between(home) - self.most).max(0.0)
    }
}

pub const HARD: f32 = 6.0;

/// A joint that is somewhere else for one frame and back in the next: every such frame, and how far it is from half way between its two neighbours,
/// in degrees and seen from the bone that carries it. How far alone says nothing: a jab is 70 degrees off where it turns back. But a jab comes
/// and goes, and a wrong frame stands between quiet ones: the frames around it, and the gap it left, turn by far less than it does. In 250 clips
/// of six makers that share was never under 0.4, in a wrong frame it is near zero.
pub fn astray(c: &Clip, bone: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
    let at = move |f: usize| c.frames[f].local[bone].r;
    let turn = move |a: usize, b: usize| at(a).angle_between(at(b)).to_degrees();
    let last = c.frames.len().saturating_sub(1);
    (1..last)
        // Three frames are a pose, not a motion.
        .filter(move |_| last > 3)
        .map(move |f| (f, at(f).angle_between(between(at(f - 1), at(f + 1))).to_degrees()))
        .filter(move |&(f, off)| {
            let around = [turn(f - 1, f + 1), turn(f.saturating_sub(2), f - 1), turn(f + 1, (f + 2).min(last))];
            off > 20.0 && around.iter().all(|x| *x < off * 0.35)
        })
}

/// Half way from one turn to the other, the short way round.
pub fn between(a: Quat, b: Quat) -> Quat {
    a.slerp(if a.dot(b) < 0.0 { -b } else { b }, 0.5)
}

/// The joints that can be astray: toes snap up as they leave the ground, fingers and eyes may.
pub fn steady(m: &Model, r: &Rig) -> Vec<(String, usize)> {
    let quick =
        |role: &str| role.contains(|c: char| c.is_ascii_digit()) || role.starts_with("eye") || role.starts_with("toe");
    let mut all: Vec<_> = r.roles.iter().filter(|x| !quick(x.0)).map(|x| (x.0.clone(), *x.1)).collect();
    // A back has joints between the ones with a name of their own, and it folds in any of them.
    let hips = r.get("hips");
    let line = r.get("head").into_iter().flat_map(|h| m.up(h)).take_while(|b| Some(*b) != hips);
    for b in line.collect::<Vec<_>>() {
        if all.iter().all(|x| x.1 != b) {
            all.push((m.nodes[b].name.clone(), b));
        }
    }
    all
}

/// A knee: the two bones, the end, where the joint sticks out as seen from the upper one, and what to call it. An elbow is not looked at: an upper
/// arm turns nearly half a circle around its own length, and one that chops wood is 42 degrees past straight by its bone and right to the eye.
pub struct Knee {
    pub limb: [usize; 3],
    way: Vec3,
    pub name: &'static str,
}

impl Knee {
    /// How far the shin is past straight, in degrees.
    pub fn past(&self, w: &World) -> f32 {
        let [a, j, z] = self.limb.map(|b| w.at(b));
        let (thigh, shin) = ((j - a).normalize_or(Vec3::Y), (z - j).normalize_or(Vec3::Y));
        // Both are seen along the thigh: along the line from hip to ankle a leg folded under the body turns its sign.
        let flat = |v: Vec3| (v - thigh * v.dot(thigh)).normalize_or_zero();
        let front = flat(shin).dot(flat(w.rot(self.limb[0]) * self.way));
        thigh.angle_between(shin).to_degrees() * front.max(0.0)
    }
}

pub fn knees(r: &Rig) -> Vec<Knee> {
    [("l", "the left knee"), ("r", "the right knee")]
        .into_iter()
        .filter_map(|(s, name)| {
            let limb = [r.get(&format!("thigh.{s}"))?, r.get(&format!("shin.{s}"))?, r.get(&format!("foot.{s}"))?];
            Some(Knee { limb, way: *r.hinge.get(&limb[0])?, name })
        })
        .collect()
}

/// Wrists, neck, waist, ankles and shoulders turn only so far, whatever the source or a wish says.
pub fn ranges(m: &Model, r: &Rig) -> Vec<Range> {
    let w = World::of(m, &m.rest());
    [
        ("hand.l", "forearm.l", 62.0f32, "the left wrist"),
        ("hand.r", "forearm.r", 62.0, "the right wrist"),
        ("foot.l", "shin.l", 48.0, "the left ankle"),
        ("foot.r", "shin.r", 48.0, "the right ankle"),
    ]
    .iter()
    .filter_map(|(a, z, most, name)| {
        let (bone, base) = (r.get(a)?, r.get(z)?);
        // A hand is watched along its length, a foot by where it faces, and by its breadth: that is how far it is rolled over and turned in or
        // out. In thirty-nine recorded pieces it never went further than 56 degrees from the shin, and in 999 moments of a thousand not beyond 48.
        let ways = if a.starts_with("hand") {
            vec![((w.at(bone) - w.at(base)).normalize_or(Vec3::Y), *most, false)]
        } else {
            vec![(r.forward, *most, false), (Vec3::Y.cross(r.forward).normalize_or(Vec3::X), 56.0, true)]
        };
        Some(ways.into_iter().map(move |(dir, most, roll)| (bone, base, dir, most, roll, *name)))
    })
    .flatten()
    .map(|(bone, base, dir, most, roll, name)| Range {
        roll,
        name: name.to_owned(),
        bone,
        base,
        axis: w.rot(bone).inverse() * dir,
        from: w.rot(base).inverse() * dir,
        most: most.to_radians(),
        firm: HARD,
    })
    .chain(["l", "r"].into_iter().flat_map(|s| shoulder(r, &w, s)))
    .chain(back(r, &w))
    .collect()
}

/// The upper arm goes nearly everywhere in front and to the side, but not behind the back towards the other side, and not backwards
/// when it is raised. In recorded people and in good motions of this program it never does. Both are cones around a direction
/// told from the chest: outwards, up, forward.
fn shoulder(r: &Rig, w: &World, s: &str) -> Vec<Range> {
    let (Some(bone), Some(end), Some(base)) =
        (r.get(&format!("arm.{s}")), r.get(&format!("forearm.{s}")), r.get("upperchest").or(r.get("chest")))
    else {
        return Vec::new();
    };
    let left = Vec3::Y.cross(r.forward);
    let (out, word) = if s == "l" { (left, "left") } else { (-left, "right") };
    let dir = (w.at(end) - w.at(bone)).normalize_or(out);
    let mut all: Vec<Range> = [((0.82, 0.0, 0.57), 104.5f32), ((0.0, -0.45, 0.89), 148.0)]
        .into_iter()
        .map(|((o, u, f), most)| {
            let to = (out * o + Vec3::Y * u + r.forward * f).normalize();
            Range {
                roll: false,
                name: format!("the {word} shoulder"),
                bone,
                base,
                axis: w.rot(bone).inverse() * dir,
                from: w.rot(base).inverse() * to,
                most: most.to_radians(),
                firm: HARD,
            }
        })
        .collect();
    if let Some(c) = r.get(&format!("clavicle.{s}")) {
        let dir = (w.at(bone) - w.at(c)).normalize_or(out);
        all.push(Range {
            roll: false,
            name: format!("the {word} collarbone"),
            bone: c,
            base,
            axis: w.rot(c).inverse() * dir,
            from: w.rot(base).inverse() * dir,
            most: 45f32.to_radians(),
            firm: HARD,
        });
    }
    all
}

/// How far a joint of the back goes, in degrees: backwards, forwards, to a side, round.
#[derive(Clone, Copy)]
struct Bend {
    back: f32,
    forward: f32,
    aside: f32,
    twist: f32,
}

/// Measured on fourteen recorded people in seventy takes. A trunk stays in 999 moments of a thousand within 26 degrees back, 21 to a side
/// and 24 of twist, and goes 80 forward; a head goes 41 down, further when somebody weeps, and back by as much as the trunk leans to look ahead.
const TRUNK: Bend = Bend { back: 25.0, forward: 80.0, aside: 32.0, twist: 45.0 };
const NECK: Bend = Bend { back: 55.0, forward: 55.0, aside: 34.0, twist: 75.0 };

impl Bend {
    fn ranges(self, w: &World, r: &Rig, name: &str, base: usize, bone: usize) -> Vec<Range> {
        let (up, left) = (Vec3::Y, Vec3::Y.cross(r.forward).normalize_or(Vec3::X));
        let one = |axis: Vec3, from: Vec3, most: f32| Range {
            roll: false,
            name: name.to_owned(),
            bone,
            base,
            axis: w.rot(bone).inverse() * axis,
            from: w.rot(base).inverse() * from,
            most: most.to_radians(),
            firm: HARD,
        };
        let mid = ((self.forward - self.back) * 0.5).to_radians();
        let mut v = vec![
            one(up, up * mid.cos() + r.forward * mid.sin(), (self.forward + self.back) * 0.5),
            one(left, left, self.twist),
        ];
        for s in [left, -left] {
            v.push(one(up, s, 90.0 + self.aside));
        }
        v
    }
    /// What one of `many` joints may take of it: more than its share, but not everything.
    fn share(self, many: usize) -> Bend {
        let of = |all: f32, more: f32| (all * more / many as f32).min(all);
        Bend {
            back: of(self.back, 1.5),
            forward: of(self.forward, 1.4),
            aside: of(self.aside, 1.5),
            twist: of(self.twist, 1.5),
        }
    }
}

fn back(r: &Rig, w: &World) -> Vec<Range> {
    let line: Vec<usize> = ["hips", "spine", "chest", "upperchest"].iter().filter_map(|x| r.get(x)).collect();
    let (Some(&hips), Some(&chest)) = (line.first(), line.last()) else { return Vec::new() };
    let mut all = Vec::new();
    // An animal carries its back lengthwise.
    if r.legs.len() != 2 {
        for (bone, base, most, name) in
            [(Some(chest), hips, 48.0f32, "the waist"), (r.get("head"), chest, 68.0, "the neck")]
        {
            if let Some(bone) = bone.filter(|b| *b != base) {
                all.push(Range {
                    roll: false,
                    name: name.to_owned(),
                    bone,
                    base,
                    axis: w.rot(bone).inverse() * r.forward,
                    from: w.rot(base).inverse() * r.forward,
                    most: most.to_radians(),
                    firm: HARD,
                });
            }
        }
        return all;
    }
    if chest != hips {
        all.extend(TRUNK.ranges(w, r, "the waist", hips, chest));
    }
    // Half of all people never arch back by more than nine degrees in a whole take: further than that somebody has to ask for it.
    if chest != hips {
        all.extend(
            Bend { back: 10.0, forward: 180.0, aside: 90.0, twist: 180.0 }
                .ranges(w, r, "the waist", hips, chest)
                .into_iter()
                .take(1)
                .map(|x| Range { firm: 1.5, ..x }),
        );
    }
    if line.len() > 2 {
        for x in line.windows(2) {
            all.extend(TRUNK.share(line.len() - 1).ranges(w, r, "the waist", x[0], x[1]));
        }
    }
    if let Some(h) = r.get("head").filter(|_| chest != hips) {
        all.extend(NECK.ranges(w, r, "the neck", chest, h));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    /// A foot rolls over sideways only so far, however well its toes still point ahead.
    #[test]
    fn an_ankle_does_not_roll_over() {
        let (m, r) = crate::demo::body("person");
        let foot = r.get("foot.l").unwrap();
        let over = |angle: f32| {
            let mut p = m.rest();
            let w = World::of(&m, &p);
            crate::limb::set_rot(
                &m,
                &mut p,
                &w,
                foot,
                Quat::from_axis_angle(r.forward, angle.to_radians()) * w.rot(foot),
            );
            let w = World::of(&m, &p);
            ranges(&m, &r)
                .iter()
                .filter(|x| x.name == "the left ankle")
                .map(|x| x.over(&w).to_degrees())
                .fold(0.0, f32::max)
        };
        assert!(over(35.0) < 1.0 && over(-35.0) < 1.0);
        assert!(over(85.0) > 25.0 && over(-85.0) > 25.0);
    }

    /// People fold forward to pick something up and hardly arch backwards, and no single joint does it alone.
    #[test]
    fn a_back_folds_forward_and_not_backwards() {
        let (m, r) = crate::demo::body("person");
        let left = Vec3::Y.cross(r.forward).normalize();
        let line: Vec<usize> = ["spine", "chest", "upperchest"].iter().filter_map(|x| r.get(x)).collect();
        let over = |axis: Vec3, all: f32, bones: &[usize]| {
            let mut p = m.rest();
            for b in bones {
                let w = World::of(&m, &p);
                crate::limb::set_rot(
                    &m,
                    &mut p,
                    &w,
                    *b,
                    Quat::from_axis_angle(axis, (all / bones.len() as f32).to_radians()) * w.rot(*b),
                );
            }
            let w = World::of(&m, &p);
            ranges(&m, &r)
                .iter()
                .filter(|x| x.name == "the waist" && x.firm >= HARD)
                .map(|x| x.over(&w).to_degrees())
                .fold(0.0, f32::max)
        };
        assert!(over(left, 70.0, &line) < 1.0 && over(left, 100.0, &line) > 10.0);
        assert!(over(left, -20.0, &line) < 1.0 && over(left, -45.0, &line) > 15.0);
        assert!(over(r.forward, 28.0, &line) < 1.0 && over(r.forward, 60.0, &line) > 15.0);
        assert!(over(Vec3::Y, 40.0, &line) < 1.0 && over(Vec3::Y, 75.0, &line) > 15.0);
        if line.len() > 1 {
            assert!(over(left, -25.0, &line[..1]) > 2.0);
        }
    }
}

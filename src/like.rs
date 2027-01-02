//! How much of a recorded person is left in a clip that was made of them. The check finds what is broken; a strike without its lean and its speed is not
//! broken, it is dull. Both bodies are measured at their joints, so a turn that is lost where a recording is read is missed here as well.
use crate::{
    Res, feet,
    limb::World,
    model::{Clip, Model},
    record::{self, Recording},
    rig::Rig,
};
use glam::{Quat, Vec3};
use std::collections::BTreeMap;

/// What is compared as a direction. The trunk is told from how it stands at rest, for the joints of two skeletons sit in other places. Of the head it is the
/// way it faces: from the shoulders to its joint are a dozen centimetres, and a shrug turns that line by half a right angle.
const PARTS: [(&str, &[&str]); 7] = [
    ("trunk", &["trunk"]),
    ("head", &["head"]),
    ("shoulders", &["shoulders"]),
    ("hips", &["hips"]),
    ("arms", &["arm.l", "forearm.l", "arm.r", "forearm.r"]),
    ("thighs", &["thigh.l", "thigh.r"]),
    ("shins", &["shin.l", "shin.r"]),
];

/// A foot of a person that is lower than this over where it stands, as a share of the height of the pelvis, is down or dragged along.
const LOW: f32 = 0.02;
/// Slower than this, in lengths of the limb in a second, nothing is a swing.
const SWING: f32 = 2.5;

#[derive(serde::Serialize)]
pub struct Like {
    /// Degrees between the person and this body: the mean of a part, the worst tenth of its frames and the second of the worst.
    pub parts: BTreeMap<&'static str, Off>,
    /// The mean of all parts.
    pub degrees: f32,
    /// How much of the speed of the fastest hand and foot is there; nothing when nobody swings anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f32>,
    /// How often a foot stands when the one of the person does and is up when that one is, from 0 to 1.
    pub stands: f32,
    /// How high the soles are over the ground where the person had a foot down or dragged it, in centimetres.
    pub hangs: f32,
    /// Thirty times in a second, how far the person drags a foot along the ground until the next time, left and right, in heights of the pelvis.
    #[serde(skip)]
    drags: Vec<[f32; 2]>,
}

#[derive(serde::Serialize)]
pub struct Off {
    pub mean: f32,
    pub most: f32,
    pub at: f32,
}

/// Where the joints of a body are in one frame, as if it faced +Z.
struct Joints {
    at: BTreeMap<String, Vec3>,
    face: Option<Vec3>,
    /// How far the trunk leans at rest, around the line through both sides.
    rest: f32,
}

impl Joints {
    fn of(r: &Rig, w: &World, still: &World, rest: f32, mirrored: bool) -> Joints {
        let turn = r.facing().inverse();
        let other = |k: &str| match k.rsplit_once('.') {
            Some((a, "l")) if mirrored => format!("{a}.r"),
            Some((a, "r")) if mirrored => format!("{a}.l"),
            _ => k.to_owned(),
        };
        let seen = |p: Vec3| {
            let p = turn * p;
            if mirrored { Vec3::new(-p.x, p.y, p.z) } else { p }
        };
        let face = r.get("head").map(|b| seen(w.rot(b) * still.rot(b).inverse() * (r.facing() * Vec3::Z)));
        Joints { at: r.roles.iter().map(|(k, b)| (other(k), seen(w.at(*b)))).collect(), face, rest }
    }
    fn middle(&self, a: &str) -> Option<Vec3> {
        Some((self.get(&format!("{a}.l"))? + self.get(&format!("{a}.r"))?) * 0.5)
    }
    fn get(&self, a: &str) -> Option<Vec3> {
        self.at.get(a).copied()
    }
    /// From the right side to the left one.
    fn across(&self, a: &str) -> Option<Vec3> {
        Some(self.get(&format!("{a}.l"))? - self.get(&format!("{a}.r"))?)
    }
    /// How a part points.
    fn way(&self, part: &str) -> Option<Vec3> {
        let way = match part {
            "trunk" => {
                let side = self.across("arm")?.normalize_or_zero() + self.across("thigh")?.normalize_or_zero();
                let way = self.middle("arm")? - self.middle("thigh")?;
                Quat::from_axis_angle(side.try_normalize()?, -self.rest) * way
            }
            "head" => self.face?,
            "shoulders" => self.across("arm")?,
            "hips" => self.across("thigh")?,
            limb => {
                let (bone, side) = limb.split_once('.')?;
                let next = match bone {
                    "arm" => "forearm",
                    "forearm" => "hand",
                    "thigh" => "shin",
                    _ => "foot",
                };
                self.get(&format!("{next}.{side}"))? - self.get(limb)?
            }
        };
        way.try_normalize()
    }
}

/// A clip from one second to another, looked at thirty times in each.
struct Seen {
    joints: Vec<Joints>,
    motion: crate::motion::Motion,
}

const FPS: f32 = 30.0;

fn see(m: &Model, r: &Rig, c: &Clip, from: f32, to: f32, mirrored: bool) -> Seen {
    let worlds = |n: usize| (0..n).map(move |f| World::of(m, &record::at(c, from + f as f32 / FPS)));
    let still = World::of(m, &m.rest());
    let lean = Joints::of(r, &still, &still, 0.0, false).way("trunk").map_or(0.0, |v| v.z.atan2(v.y));
    let mut motion = record::of(m, r, c, from, to, FPS);
    if mirrored {
        record::mirror(&mut motion);
    }
    Seen { joints: worlds(motion.root.len()).map(|w| Joints::of(r, &w, &still, lean, mirrored)).collect(), motion }
}

/// Sets a clip beside the recording it was made of, at the same seconds. Of a blink there is nothing to tell.
pub fn compare(m: &Model, r: &Rig, c: &Clip, w: &Recording) -> Res<Option<Like>> {
    let all = record::open(w)?;
    // Of a clip that was cut the seconds before are gone.
    let from = all.from + c.begin as f32 / c.fps;
    let long = (all.to - from).min((c.frames.len().max(1) - 1) as f32 / c.fps);
    if long < 0.1 {
        return Ok(None);
    }
    let person = see(&all.m, &all.r, all.clip(), from, from + long, w.mirror);
    let own = see(m, r, c, 0.0, long, false);
    let mut parts = BTreeMap::new();
    for (name, pieces) in PARTS.into_iter().filter(|x| w.head || x.0 != "head") {
        let off: Vec<f32> = person
            .joints
            .iter()
            .zip(&own.joints)
            .filter_map(|(a, b)| {
                let each: Vec<f32> =
                    pieces.iter().filter_map(|x| Some(a.way(x)?.angle_between(b.way(x)?).to_degrees())).collect();
                (!each.is_empty()).then(|| each.iter().sum::<f32>() / each.len() as f32)
            })
            .collect();
        if off.is_empty() {
            continue;
        }
        let mut sorted = off.clone();
        sorted.sort_by(f32::total_cmp);
        let worst = (0..off.len()).max_by(|a, b| off[*a].total_cmp(&off[*b])).unwrap_or(0);
        parts.insert(
            name,
            Off {
                mean: off.iter().sum::<f32>() / off.len() as f32,
                most: sorted[(off.len() - 1) * 9 / 10],
                at: worst as f32 / FPS,
            },
        );
    }
    let degrees = parts.values().map(|x| x.mean).sum::<f32>() / parts.len().max(1) as f32;
    Ok(Some(Like {
        parts,
        degrees,
        speed: speed(&person.joints, &own.joints),
        stands: stands(&person, &own),
        hangs: hangs(m, r, c, &person),
        // In place the ground goes along under the feet of both, and how far that of the person was dragged nobody can tell.
        drags: if feet::treadmill(m, r, c).is_some() { Vec::new() } else { drags(&person, all.r.hip_height) },
    }))
}

/// How fast the end of a limb goes around its beginning at most, in lengths of the limb in a second, and when.
fn swing(x: &[Joints], [from, over, end]: [&str; 3], near: Option<usize>) -> Option<(f32, usize)> {
    let way = |j: &Joints| Some(j.get(end)? - j.get(from)?);
    let long = x[0].get(from)?.distance(x[0].get(over)?) + x[0].get(over)?.distance(x[0].get(end)?);
    (1..x.len().saturating_sub(1))
        .filter(|f| near.is_none_or(|n| n.abs_diff(*f) <= 3))
        .filter_map(|f| Some((way(&x[f + 1])?.distance(way(&x[f - 1])?) * FPS * 0.5 / long, f)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

/// What is left of the fastest swing of every limb of the person, around the same moment.
fn speed(person: &[Joints], own: &[Joints]) -> Option<f32> {
    let limbs = [
        ["arm.l", "forearm.l", "hand.l"],
        ["arm.r", "forearm.r", "hand.r"],
        ["thigh.l", "shin.l", "foot.l"],
        ["thigh.r", "shin.r", "foot.r"],
    ];
    let left: Vec<f32> = limbs
        .into_iter()
        .filter_map(|l| {
            let (theirs, f) = swing(person, l, None).filter(|x| x.0 > SWING)?;
            Some(swing(own, l, Some(f))?.0 / theirs)
        })
        .collect();
    (!left.is_empty()).then(|| left.iter().sum::<f32>() / left.len() as f32)
}

fn stands(person: &Seen, own: &Seen) -> f32 {
    let pairs =
        || person.motion.contacts.iter().zip(&own.motion.contacts).flat_map(|(a, b)| [(a[0], b[0]), (a[1], b[1])]);
    pairs().filter(|(a, b)| a == b).count() as f32 / pairs().count().max(1) as f32
}

fn hangs(m: &Model, r: &Rig, c: &Clip, person: &Seen) -> f32 {
    let over: Vec<f32> = person
        .motion
        .over
        .iter()
        .enumerate()
        .filter(|(_, x)| x.iter().any(|h| *h < LOW))
        .flat_map(|(f, x)| {
            let w = World::of(m, &record::at(c, f as f32 / FPS));
            feet::soles(m, r).iter().filter(|s| x[s.side] < LOW).map(|s| s.lowest(&w).max(0.0)).collect::<Vec<_>>()
        })
        .collect();
    over.iter().sum::<f32>() / over.len().max(1) as f32 * 100.0 / r.metre
}

/// How far a foot is dragged from one frame to the next while it is down. One that rolls from the heel to the toes has a joint that stays, as in the check.
fn drags(person: &Seen, hips: f32) -> Vec<[f32; 2]> {
    let way = |f: usize, side: usize| {
        let down = |f: usize| person.motion.over.get(f).is_some_and(|x| x[side] < LOW);
        let step = |name: &&str| {
            let [a, b] = [f, f + 1].map(|f| person.joints.get(f).and_then(|x| x.get(name)));
            Some((b? - a?).with_y(0.0).length() / hips)
        };
        // Without toes nobody knows whether a foot was dragged or rolled.
        let [foot, toe] = [["foot.l", "toe.l"], ["foot.r", "toe.r"]][side].map(|x| step(&x));
        let least = foot.zip(toe).map_or(0.0, |(a, b)| a.min(b));
        if down(f) && down(f + 1) && least * FPS > 0.12 { least } else { 0.0 }
    };
    (0..person.joints.len()).map(|f| [way(f, 0), way(f, 1)]).collect()
}

impl Like {
    /// The same for the frames of a clip. This body may do it a moment earlier or later.
    pub fn dragged(&self, fps: f32, frames: usize) -> Vec<[f32; 2]> {
        let near = |f: usize, side: usize| {
            let at = (f as f32 / fps * FPS).round() as usize;
            let all = self.drags.get(at.saturating_sub(2)..(at + 3).min(self.drags.len())).unwrap_or_default();
            all.iter().map(|x| x[side]).fold(0.0, f32::max) * FPS / fps
        };
        (0..frames).map(|f| [near(f, 0), near(f, 1)]).collect()
    }
    pub fn tell(&self) {
        let parts: Vec<String> = self
            .parts
            .iter()
            .map(|(k, x)| format!("{k} {:.0} (most {:.0} at {:.2} s)", x.mean, x.most, x.at))
            .collect();
        say!("  beside the recording: {:.1} degrees off; {}", self.degrees, parts.join(", "));
        say!(
            "  {}feet stand as the person's did {:.0} % of the time, and hang {:.1} cm where that one dragged or stood",
            self.speed.map_or(String::new(), |x| format!("{:.0} % of the speed of the fastest swings; ", x * 100.0)),
            self.stands * 100.0,
            self.hangs
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recorded person beside a copy of himself in which something was spoiled.
    fn beside(spoil: impl Fn(&Model, &Rig, &mut Clip)) -> Like {
        let w = Recording::whole("people:hurrying");
        let o = record::open(&w).unwrap();
        let mut c = o.clip().with(o.clip().frames.clone());
        spoil(&o.m, &o.r, &mut c);
        compare(&o.m, &o.r, &c, &w).unwrap().unwrap()
    }

    #[test]
    fn a_copy_is_like_its_recording() {
        let x = beside(|_, _, _| ());
        assert!(
            x.degrees < 0.1 && x.stands == 1.0 && x.speed.is_none_or(|s| (s - 1.0).abs() < 0.01),
            "{:.2}",
            x.degrees
        );
    }

    #[test]
    fn a_trunk_that_lost_its_lean_is_told() {
        let x = beside(|m, r, c| {
            let spine = r.roles["spine"];
            for p in &mut c.frames {
                let w = World::of(m, p);
                let side = (w.at(r.roles["arm.l"]) - w.at(r.roles["arm.r"])).normalize();
                let back = Quat::from_axis_angle(side, -10f32.to_radians()) * w.rot(spine);
                crate::limb::set_rot(m, p, &w, spine, back);
            }
        });
        let most =
            x.parts.iter().filter(|p| ["thighs", "shins", "hips"].contains(p.0)).map(|p| p.1.mean).fold(0.0, f32::max);
        assert!((6.0..12.0).contains(&x.parts["trunk"].mean) && most < 0.5, "trunk {:.1}", x.parts["trunk"].mean);
    }

    #[test]
    fn a_swing_at_half_the_speed_is_told() {
        let x = beside(|_, _, c| {
            // Every frame is held for two: the same way takes twice as long.
            let slow: Vec<_> = (0..c.frames.len()).map(|f| record::at(c, f as f32 * 0.5 / c.fps)).collect();
            c.frames = slow;
        });
        assert!(x.speed.is_some_and(|s| s < 0.75) && x.stands < 0.95, "{:?}", x.speed);
    }

    #[test]
    fn feet_over_the_ground_are_told() {
        // On a body with soles, for a recorded person has none.
        let (m, r) = crate::demo::body("person");
        let w = Recording::whole("people:hurrying");
        let mo = record::read(&w, FPS).unwrap();
        let mut c = crate::motion::apply(&m, &r, &mo, "clip").unwrap();
        let low = compare(&m, &r, &c, &w).unwrap().unwrap().hangs;
        for p in &mut c.frames {
            p.local[r.roles["hips"]].t.y += 0.05;
        }
        let high = compare(&m, &r, &c, &w).unwrap().unwrap().hangs;
        assert!((3.0..6.0).contains(&(high - low)), "{low:.1} -> {high:.1}");
    }

    /// What a strike loses on the way to another body makes it look limp.
    #[test]
    fn a_recorded_strike_keeps_its_speed() {
        for who in ["person", "man"] {
            let (m, r) = crate::demo::body(who);
            for name in ["boxing", "chop", "jump-kick", "sword-cut"] {
                let w = Recording::whole(&format!("{}/tests/people/{name}.glb", env!("CARGO_MANIFEST_DIR")));
                let c = crate::motion::apply(&m, &r, &record::read(&w, FPS).unwrap(), "clip").unwrap();
                let left = compare(&m, &r, &c, &w).unwrap().unwrap().speed.unwrap();
                assert!((0.9..1.1).contains(&left), "{name} on {who}: {left}");
            }
        }
    }

    /// Who limps pulls the hurt leg over the floor, and the check blamed the body for doing the same. Who walks rolls over the feet: that is no drag,
    /// and a body that is carried away sideways meanwhile still slides.
    #[test]
    fn a_foot_dragged_like_that_of_the_person_does_not_slide() {
        let (m, r) = crate::demo::body("man");
        let (soles, body) = (feet::soles(&m, &r), crate::touch::Body::of(&m, &r));
        // How far the feet slide in the bare motion, set on the ground and carried away by so many metres in a second: alone, and beside the recording.
        let told = |file: &str, away: f32| {
            let w = Recording::whole(file);
            let mut c = crate::motion::apply(&m, &r, &record::read(&w, FPS).unwrap(), "clip").unwrap();
            for (f, p) in c.frames.iter_mut().enumerate() {
                let x = World::of(&m, p);
                let low = soles.iter().map(|s| s.lowest(&x)).fold(f32::MAX, f32::min);
                p.local[r.roles["hips"]].t += Vec3::new(away * r.metre * f as f32 / FPS, -low, 0.0);
            }
            let drags = compare(&m, &r, &c, &w).unwrap().unwrap().dragged(c.fps, c.frames.len());
            [&[][..], &drags].map(|d| {
                let found = crate::check::run_beside(&m, &r, &c, &body, d);
                found.iter().filter(|p| p.what == "slides").map(|p| p.amount).sum::<f32>()
            })
        };
        let limps = told("people:limping", 0.0);
        assert!(limps[0] > 50.0 && limps[1] < 0.4 * limps[0], "the person dragged that leg: {limps:?}");
        for (file, away) in [("people:walking", 0.15), ("people:thinking-man", 0.15)] {
            let slides = told(file, away);
            assert!(slides[1] > 0.7 * slides[0] && slides[0] > 5.0, "{file}: nobody was dragged here: {slides:?}");
        }
    }

    /// A clip that was cut is set beside the seconds it was cut from.
    #[test]
    fn a_piece_of_a_clip_is_like_its_piece_of_the_recording() {
        let w = Recording::whole("people:hurrying");
        let o = record::open(&w).unwrap();
        let mut c = o.clip().with(o.clip().frames[o.clip().fps as usize..].to_vec());
        c.begin = o.clip().fps as usize;
        let x = compare(&o.m, &o.r, &c, &w).unwrap().unwrap();
        assert!(x.degrees < 1.0 && x.stands > 0.95, "{:.1} degrees off, stands {:.2}", x.degrees, x.stands);
        // What is over before anybody moves is no reason to say nothing about the rest.
        c.frames.truncate(2);
        assert!(compare(&o.m, &o.r, &c, &w).unwrap().is_none());
    }
}

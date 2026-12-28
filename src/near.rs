//! What the hand of a recorded person was near to, the hand of this body is near to as well. Angles alone do not carry that over: on a body
//! with short arms and a large head the palm that lay on a cheek ends up inside of the skull, or hangs in the air before it.
use crate::{
    check::Problem,
    field::{Fields, bit},
    limb::{self, World},
    model::{Clip, Model},
    rig::Rig,
    touch::{Body, Kind},
};
use glam::{Quat, Vec3};
use rayon::prelude::*;

/// One point of a hand at one moment and the part of the body it is near to. Lengths are shares of the height of the pelvis.
#[derive(Clone, Debug)]
pub struct Near {
    /** 0 is the left hand. */
    pub hand: usize,
    /** The palm, or the ends of the fingers. */
    pub tip: bool,
    /** No hand at all but the middle of its forearm: that only tells on which side it is. */
    pub arm: bool,
    pub to: Part,
    /// How far along the part, and the way out of it, seen from the part: left, up, forward.
    pub along: f32,
    pub way: Vec3,
    /// How far from the skin, and how much that matters: a hand a span away from the face is only on its way.
    pub gap: f32,
    pub weight: f32,
}

/// A part of the body between two joints. `side` is the one it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Head,
    Trunk,
    Thigh(usize),
    Upper(usize),
    Fore(usize),
    /** The other hand: here `way` is the whole distance between them. */
    Hand,
}

/// Of a person the chin is as far below the joint of the head as the middle of the skull is above it, and more.
pub const SKULL: Vec3 = Vec3::new(0.0, 0.035, 0.02);
const PALM: f32 = 0.09;
const TIP: f32 = 0.17;
/// Nearer than this it touches.
const TOUCH: f32 = 0.015;
/// No touch is mended by more than this: a hand that is further off was somewhere else.
const MOST: f32 = 0.16;
const SIDES: [&str; 2] = ["l", "r"];

impl Near {
    /// Whose turn `way` is told in: of the head, the hips or the chest.
    pub fn seen_from(&self, head: usize, hips: usize, chest: usize) -> usize {
        match self.to {
            Part::Head => head,
            Part::Thigh(_) => hips,
            _ => chest,
        }
    }
}

impl Part {
    fn all(hand: usize) -> [Part; 7] {
        let o = 1 - hand;
        [Part::Head, Part::Trunk, Part::Thigh(0), Part::Thigh(1), Part::Upper(o), Part::Fore(o), Part::Hand]
    }
    /// The other way round: what a mirror makes of it.
    fn mirrored(self) -> Part {
        match self {
            Part::Thigh(s) => Part::Thigh(1 - s),
            Part::Upper(s) => Part::Upper(1 - s),
            Part::Fore(s) => Part::Fore(1 - s),
            p => p,
        }
    }
    /// How thick a person is there: to the side, up, forward. Nobody films the skin of a recorded person.
    fn thick(self) -> Vec3 {
        match self {
            Part::Head => Vec3::new(0.082, 0.12, 0.102),
            Part::Trunk => Vec3::new(0.165, 0.1, 0.12),
            Part::Thigh(_) => Vec3::splat(0.08),
            Part::Upper(_) => Vec3::splat(0.05),
            Part::Fore(_) => Vec3::splat(0.04),
            Part::Hand => Vec3::ZERO,
        }
    }
    /// Beyond this a hand has nothing to do with it. Everybody's hands hang close to the hips, and mean nothing by it.
    fn far(self) -> f32 {
        match self {
            Part::Head => 0.13,
            Part::Hand => 0.1,
            Part::Upper(_) | Part::Fore(_) => 0.07,
            Part::Trunk | Part::Thigh(_) => 0.05,
        }
    }
    fn bones(self) -> [String; 2] {
        let two = |a: &str, b: &str, s: usize| [format!("{a}.{}", SIDES[s]), format!("{b}.{}", SIDES[s])];
        match self {
            Part::Head => ["head".into(), "head".into()],
            Part::Trunk => ["hips".into(), "neck".into()],
            Part::Thigh(s) => two("thigh", "shin", s),
            Part::Upper(s) => two("arm", "forearm", s),
            Part::Fore(s) => two("forearm", "hand", s),
            Part::Hand => ["hand.l".into(), "hand.r".into()],
        }
    }
}

/// A body as it stands at one moment, told alike for the recorded person and for the one who plays it.
pub struct Stand<'a> {
    pub w: &'a World,
    pub rest: &'a World,
    pub r: &'a Rig,
    /** From facing +Z to how this body faces. */
    pub face: Quat,
    pub k: f32,
    /** The middle of the skull from its joint. */
    pub skull: Vec3,
}

impl Stand<'_> {
    pub fn turned(&self, bone: usize) -> Quat {
        self.w.rot(bone) * self.rest.rot(bone).inverse() * self.face
    }
    /// Where the part begins, where it ends, and how it is turned. The thickest part of a trunk is where its chest is.
    fn part(&self, p: Part) -> Option<(Vec3, Vec3, Quat)> {
        let [a, b] = p.bones();
        let (a, b) = (self.r.get(&a)?, self.r.get(&b)?);
        // Which side of an arm or a leg that is, is told by the trunk it belongs to: how a skeleton rolls its forearms is anybody's guess.
        let q = self.turned(match p {
            Part::Head => a,
            Part::Thigh(_) => self.r.get("hips")?,
            _ => self.r.get("upperchest").or(self.r.get("chest"))?,
        });
        if p == Part::Head {
            let mid = self.w.at(a) + q * self.skull * self.k;
            return Some((mid, mid, q));
        }
        Some((self.w.at(a), self.w.at(b), q))
    }
    pub fn hand(&self, s: usize, tip: bool) -> Option<Vec3> {
        let (hand, fore) = (self.r.get(&format!("hand.{}", SIDES[s]))?, self.r.get(&format!("forearm.{}", SIDES[s]))?);
        let along = (self.rest.at(hand) - self.rest.at(fore)).normalize_or(Vec3::X);
        Some(
            self.w.at(hand)
                + self.w.rot(hand) * self.rest.rot(hand).inverse() * along * (if tip { TIP } else { PALM }) * self.k,
        )
    }
}

/// What the hands are near to in every frame of a recording.
pub fn seen(m: &Model, r: &Rig, worlds: &[World], fps: f32) -> Vec<Vec<Near>> {
    let rest = World::of(m, &m.rest());
    let face = Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
    let mut all: Vec<Vec<Near>> = worlds
        .par_iter()
        .map(|w| {
            let s = Stand { w, rest: &rest, r, face, k: r.hip_height, skull: SKULL };
            let mut out = Vec::new();
            for hand in 0..2 {
                for tip in [false, true] {
                    let Some(x) = s.hand(hand, tip) else { continue };
                    for to in Part::all(hand) {
                        if to == Part::Hand {
                            let Some((other, chest)) = s.hand(1 - hand, tip).zip(s.part(Part::Trunk)) else { continue };
                            let way = chest.2.inverse() * (x - other) / s.k;
                            let gap = (way.length() - 0.05).max(0.0);
                            push(
                                &mut out,
                                Near { hand, tip, arm: false, to, along: 0.0, way, gap, weight: near(gap, to) },
                            );
                            continue;
                        }
                        let Some((a, b, q)) = s.part(to) else { continue };
                        let line = b - a;
                        let along = if line == Vec3::ZERO {
                            0.0
                        } else {
                            ((x - a).dot(line) / line.length_squared()).clamp(0.0, 1.0)
                        };
                        let off = q.inverse() * (x - a - line * along) / s.k;
                        let way = off.normalize_or(Vec3::Z);
                        // How thick the hair of a recorded person is and where the skull begins nobody has measured: so close to a head means on it.
                        let gap = (off.length()
                            - 1.0 / (way / to.thick()).length()
                            - if to == Part::Head { 0.03 } else { 0.0 })
                        .max(0.0);
                        push(&mut out, Near { hand, tip, arm: false, to, along, way, gap, weight: near(gap, to) });
                    }
                }
            }
            for hand in 0..2 {
                for to in [Part::Head, Part::Trunk] {
                    let at = |x: &str| r.get(&format!("{x}.{}", SIDES[hand])).map(|b| w.at(b));
                    let (Some(x), Some((a, b, q))) =
                        (at("forearm").zip(at("hand")).map(|(a, b)| (a + b) * 0.5), s.part(to))
                    else {
                        continue;
                    };
                    let line = b - a;
                    let along = if line == Vec3::ZERO {
                        0.0
                    } else {
                        ((x - a).dot(line) / line.length_squared()).clamp(0.0, 1.0)
                    };
                    let off = q.inverse() * (x - a - line * along) / s.k;
                    push(
                        &mut out,
                        Near {
                            hand,
                            tip: false,
                            arm: true,
                            to,
                            along,
                            way: off.normalize_or(Vec3::Z),
                            gap: off.length(),
                            weight: 0.0,
                        },
                    );
                }
            }
            out
        })
        .collect();
    rested(r, worlds, &mut all, fps);
    all
}

/// Nobody holds a hand still a finger's breadth away from the own cheek or hip: it lies there, and what is between them is the flesh nobody has measured.
fn rested(r: &Rig, worlds: &[World], all: &mut [Vec<Near>], fps: f32) {
    let n = all.len();
    for hand in 0..2 {
        let g = |x: &str| r.get(&format!("{x}.{}", SIDES[hand]));
        let (Some(a), Some(b), Some(c)) = (g("arm"), g("forearm"), g("hand")) else { continue };
        // An arm that hangs is near to the hip all the time and means nothing by it.
        let bent: Vec<bool> =
            worlds.iter().map(|w| (w.at(b) - w.at(a)).angle_between(w.at(c) - w.at(b)) > 0.6).collect();
        // Where the other arm is depends on how long both are: two short arms would pull each other about.
        let own = || [Part::Head, Part::Trunk, Part::Thigh(0), Part::Thigh(1)];
        for to in own() {
            for tip in [false, true] {
                let at = |l: &[Near]| l.iter().position(|x| x.hand == hand && x.tip == tip && !x.arm && x.to == to);
                // On the side of the hips a hand has a whole waist between itself and the bones.
                let most = |x: &Near| match to {
                    Part::Head => 0.1,
                    Part::Trunk if x.along < 0.4 && x.way.x.abs() > 0.6 => 0.13,
                    Part::Trunk => 0.07,
                    _ => to.far(),
                };
                let place: Vec<Option<(Vec3, f32)>> = all
                    .iter()
                    .zip(&bent)
                    .map(|(l, bent)| {
                        let x = &l[at(l)?];
                        (*bent && x.gap < most(x))
                            .then(|| (x.way * (x.gap + 1.0 / (x.way / to.thick()).length()), x.along))
                    })
                    .collect();
                let still: Vec<bool> = (0..n)
                    .map(|f| {
                        let (p, q) = (f.saturating_sub(3), (f + 3).min(n - 1));
                        place[f].is_some()
                            && place[p].zip(place[q]).is_some_and(|(x, y)| {
                                (x.0.distance(y.0) + (x.1 - y.1).abs() * 0.5) * fps / (q - p).max(1) as f32 <= 0.12
                            })
                    })
                    .collect();
                for (from, last) in crate::feet::runs(&still, (fps * 0.15) as usize)
                    .into_iter()
                    .filter(|x| (x.1 - x.0) as f32 > fps * 0.4)
                {
                    for (f, l) in all.iter_mut().enumerate().take(last + 1).skip(from) {
                        let Some(i) = at(l) else { continue };
                        // A hand that lies there from the first frame on has come there before.
                        let (since, until) =
                            (if from == 0 { n } else { f - from }, if last + 1 == n { n } else { last - f });
                        let u = (since.min(until) as f32 / (fps * 0.35)).min(1.0);
                        let u = u * u * (3.0 - 2.0 * u);
                        l[i].gap *= 1.0 - u;
                        l[i].weight += (1.0 - l[i].weight) * u;
                    }
                }
            }
        }
        // Of the palm and the finger tips the nearer one lies there, and takes the other one along.
        for l in all.iter_mut() {
            for to in own() {
                let gap = |tip: bool| {
                    l.iter().find(|x| x.hand == hand && x.tip == tip && !x.arm && x.to == to).map(|x| x.gap)
                };
                if let (Some(p), Some(t)) = (gap(false), gap(true)) {
                    let far = p <= t;
                    if (p - t).abs() > 0.05 {
                        for x in l.iter_mut().filter(|x| x.hand == hand && x.tip == far && !x.arm && x.to == to) {
                            x.weight *= 0.3;
                        }
                    }
                }
            }
        }
    }
}

fn near(gap: f32, to: Part) -> f32 {
    let u = ((to.far() - gap) / (to.far() - TOUCH)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}
/// Of the trunk and the head it counts from further away on which side of them a hand is.
fn push(all: &mut Vec<Near>, x: Near) {
    if x.weight > 0.01 || matches!(x.to, Part::Trunk | Part::Head) && !x.tip && x.gap < 0.35 {
        all.push(x);
    }
}

pub fn mirror(all: &mut [Vec<Near>]) {
    for x in all.iter_mut().flatten() {
        x.hand = 1 - x.hand;
        x.to = x.to.mirrored();
        x.way.x = -x.way.x;
    }
}

/// Moves the arms of a clip until its hands are as near to the same places as those of the recorded person. The elbow keeps its side.
pub fn keep(m: &Model, r: &Rig, c: &mut Clip, all: &[Vec<Near>], body: &Body, fields: &Fields) {
    let rest = World::of(m, &m.rest());
    let face = Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
    let part = |b: Option<usize>| b.and_then(|b| body.parts.iter().position(|p| p.bones.contains(&b)));
    let hair = body.parts.iter().enumerate().filter(|(_, p)| p.kind == Kind::Hair).fold(0u128, |s, (i, _)| s | bit(i));
    let limbs: Vec<Option<[usize; 3]>> = SIDES
        .iter()
        .map(|s| Some([r.get(&format!("arm.{s}"))?, r.get(&format!("forearm.{s}"))?, r.get(&format!("hand.{s}"))?]))
        .collect();
    // Drawn heads have their joint anywhere, so the middle is taken from the skin.
    let shape = body.shape(m, &m.rest());
    let skull = r
        .get("head")
        .and_then(|h| {
            let p = body.parts.iter().find(|p| p.bones.contains(&h))?;
            let (lo, hi) = p
                .verts
                .iter()
                .map(|v| face.inverse() * (shape[v.0 as usize][v.1 as usize] - rest.at(h)))
                .fold((Vec3::MAX, Vec3::MIN), |b, x| (b.0.min(x), b.1.max(x)));
            (p.verts.len() > 20).then(|| (lo + hi) * 0.5 / r.hip_height)
        })
        .unwrap_or(SKULL);
    // Two hands that hold each other both move, so it is looked at again after each step.
    let was = c.frames.clone();
    let mut all_go = vec![[Vec3::ZERO; 2]; was.len()];
    // What an arm holds on to first finds its own place: the hand under an elbow follows when the other one lies on the chin.
    for step in 0..5 {
        let go: Vec<[Vec3; 2]> = c
            .frames
            .par_iter()
            .enumerate()
            .map(|(f, p)| {
                let w = World::of(m, p);
                let s = Stand { w: &w, rest: &rest, r, face, k: r.hip_height, skull };
                let placed = fields.place(&w);
                let (mut sum, mut much, mut most) = ([Vec3::ZERO; 2], [0.0f32; 2], [0.0f32; 2]);
                for n in all.get(f).into_iter().flatten().filter(|n| {
                    n.weight > 0.01 && (step > 1 || !matches!(n.to, Part::Upper(_) | Part::Fore(_) | Part::Hand))
                }) {
                    let Some(x) = s.hand(n.hand, n.tip) else { continue };
                    let to = if n.to == Part::Hand {
                        let Some((other, chest)) = s.hand(1 - n.hand, n.tip).zip(s.part(Part::Trunk)) else { continue };
                        // Each of them goes half of the way.
                        x + (other + chest.2 * n.way * s.k - x) * 0.5
                    } else {
                        let Some((a, b, q)) = s.part(n.to) else { continue };
                        let Some(k) = part(r.get(&n.to.bones()[0])) else { continue };
                        let (from, way) = (a + (b - a) * n.along, q * n.way);
                        // From outside in, to where the skin of this body begins.
                        let skin = placed.near(from, 0.45 * s.k, !bit(k));
                        let far = (0..90)
                            .rev()
                            .map(|i| i as f32 * 0.005 * s.k)
                            .find(|d| skin.holds(from + way * *d, |_| 0.0))
                            .unwrap_or(0.0);
                        // A hand on a head lies on the hair: drawn hair is stiff, and what sinks into it comes out again as single fingers.
                        let locks = if n.to == Part::Head && hair != 0 {
                            let hair = placed.near(from, 0.45 * s.k, !hair);
                            (0..90)
                                .rev()
                                .map(|i| i as f32 * 0.005 * s.k)
                                .find(|d| hair.holds(from + way * *d, |_| 0.0))
                                .unwrap_or(0.0)
                        } else {
                            0.0
                        };
                        let far = far + (locks - far).clamp(0.0, 0.08 * s.k);
                        from + way * (far + n.gap * s.k)
                    };
                    let weight = n.weight * n.weight;
                    sum[n.hand] += (to - x) * weight;
                    much[n.hand] += weight;
                    most[n.hand] = most[n.hand].max(n.weight);
                }
                [0, 1].map(|h| if much[h] > 0.0 { sum[h] / much[h] * most[h] } else { Vec3::ZERO })
            })
            .collect();
        for (x, y) in all_go.iter_mut().zip(go) {
            for h in 0..2 {
                x[h] = (x[h] + y[h]).clamp_length_max(MOST * r.hip_height);
            }
        }
        // A hand does not jump because it came near to something: a touch is prepared for a fifth of a second and left as slowly.
        let mut even = all_go.clone();
        for _ in 0..14 {
            let was = even.clone();
            for f in 1..was.len().saturating_sub(1) {
                for h in 0..2 {
                    even[f][h] = (was[f - 1][h] + was[f][h] * 2.0 + was[f + 1][h]) * 0.25;
                }
            }
        }
        // Always from the pose of the person, never from the one just made: so the elbow stays near theirs.
        c.frames.par_iter_mut().zip(&was).zip(&even).for_each(|((p, was), go)| {
            p.clone_from(was);
            for (h, limb) in limbs.iter().enumerate() {
                let Some(limb) = limb else { continue };
                if go[h].length() < 1e-4 * r.hip_height {
                    continue;
                }
                let w = World::of(m, p);
                reach(m, r, p, &w, *limb, w.at(limb[2]) + go[h]);
            }
        });
    }
}

/// On which side of the trunk and of the head an arm is: frame, bone of the arm, bone of the other part, and the way out seen from there. Where a
/// slim body leaves the arm inside of itself, the shortest way out may be the wrong one, and the arm ends up behind the back.
pub fn sides(m: &Model, r: &Rig, all: &[Vec<Near>]) -> Vec<(usize, usize, usize, Vec3)> {
    let rest = World::of(m, &m.rest());
    let face = Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
    let mut out = Vec::new();
    for hand in 0..2 {
        for part in [Part::Trunk, Part::Head] {
            for (bone, arm) in [("hand", false), ("forearm", true)] {
                let to = match part {
                    Part::Head => r.get("head"),
                    _ => r.get("upperchest").or(r.get("chest")),
                };
                let Some(to) = to else { continue };
                let mut way: Vec<Option<Vec3>> = all
                    .iter()
                    .map(|l| {
                        l.iter().find(|n| n.hand == hand && !n.tip && n.arm == arm && n.to == part).map(|n| {
                            // Across the front of a trunk goes the whole forearm, whatever side of it the hand has reached. An arm that hangs is beside it.
                            let front =
                                if part == Part::Trunk { ((n.way.z - 0.35) / 0.35).clamp(0.0, 1.0) } else { 0.0 };
                            n.way.lerp(Vec3::new(n.way.x * 0.3, 0.0, 1.0).normalize(), front).normalize_or(n.way)
                        })
                    })
                    .collect();
                // A hand goes around a body, it does not change sides from one moment to the next.
                for _ in 0..6 {
                    let was = way.clone();
                    for f in 1..was.len().saturating_sub(1) {
                        if let (Some(a), Some(b), Some(c)) = (was[f - 1], was[f], was[f + 1]) {
                            way[f] = Some((a + b * 2.0 + c).normalize_or(b));
                        }
                    }
                }
                let turn = rest.rot(to).inverse() * face;
                let Some(bone) = r.get(&format!("{bone}.{}", SIDES[hand])) else { continue };
                for (f, v) in way.into_iter().enumerate() {
                    if let Some(v) = v {
                        out.push((f, bone, to, turn * v));
                    }
                }
            }
        }
    }
    out
}

/// Brings the wrist to `target`; of all the places the elbow may be in then it takes the one nearest to where it was. Were the whole arm
/// turned after its hand, a hand close to the shoulder would throw the elbow over the head for the sake of a few centimetres.
fn reach(m: &Model, r: &Rig, p: &mut crate::model::Pose, w: &World, limb: [usize; 3], target: Vec3) {
    let [a, b, c] = limb.map(|i| w.at(i));
    let (l1, l2) = (a.distance(b), b.distance(c));
    let to = target - a;
    let dir = to.normalize_or(Vec3::NEG_Y);
    // An elbow leaves a stretched arm with a snap, so none is stretched: from nine tenths on every centimetre counts for less, and an arm
    // that the person had stretched further stays as it was.
    let (all, had) = (l1 + l2, a.distance(c));
    let (soft, end) = ((all * 0.9).max(had), (all * 0.965).max(had));
    let d = to.length();
    let d = if d > soft {
        soft + (end - soft) * (1.0 - (-(d - soft) / (end - soft).max(1e-5)).exp())
    } else {
        d.max((l1 - l2).abs() * 1.02 + 1e-4)
    };
    let across = |v: Vec3| v - dir * v.dot(dir);
    let hinge = w.rot(limb[0]) * r.hinge.get(&limb[0]).copied().unwrap_or(Vec3::Z);
    let own = across(b - a);
    let side = (own + across(hinge).normalize_or_zero() * ((l1 + l2) * 0.05 - own.length()).max(0.0))
        .normalize_or(dir.any_orthonormal_vector());
    let u = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
    let (joint, end) = (a + dir * u + side * (l1 * l1 - u * u).max(0.0).sqrt(), a + dir * d);
    let arc = |from: Vec3, to: Vec3| Quat::from_rotation_arc(from.normalize_or(dir), to.normalize_or(dir));
    limb::turn(
        m,
        p,
        w,
        limb,
        &limb::Bend { upper: arc(b - a, joint - a), lower: arc(c - b, end - joint), end },
        w.rot(limb[2]),
    );
}

/// Where the finished motion has left the recorded person: the check knows what a body can do, but only the person knows what they did.
/// `person` is the recording on this body with its hands where they belong; `free` tells whether the keys ask nothing else there of a side, or, with 2, of the head.
pub fn astray(m: &Model, r: &Rig, c: &Clip, person: &Clip, free: &dyn Fn(usize, usize) -> bool) -> Vec<Problem> {
    let n = c.frames.len().min(person.frames.len());
    if n < 5 {
        return Vec::new();
    }
    let (now, was): (Vec<World>, Vec<World>) = (
        c.frames[..n].par_iter().map(|p| World::of(m, p)).collect(),
        person.frames[..n].par_iter().map(|p| World::of(m, p)).collect(),
    );
    let mut out = Vec::new();
    let lines = [
        ("neck", "head", "the neck", 2),
        ("arm.l", "forearm.l", "the left upper arm", 0),
        ("forearm.l", "hand.l", "the left forearm", 0),
        ("arm.r", "forearm.r", "the right upper arm", 1),
        ("forearm.r", "hand.r", "the right forearm", 1),
    ];
    for (a, b, name, side) in lines {
        let (Some(a), Some(b)) = (r.get(a), r.get(b)) else { continue };
        let way = |w: &World| (w.at(b) - w.at(a)).normalize_or(Vec3::Y);
        let (x, y): (Vec<Vec3>, Vec<Vec3>) = (now.iter().map(&way).collect(), was.iter().map(&way).collect());
        let mine = |f: usize| free(side, f);
        let mut tell = |what: &'static str, v: Vec<f32>, most: f32, unit: &'static str, hint: &str| {
            let Some((f, d)) = v.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { return };
            let frames = v.iter().filter(|x| **x > most).count();
            if frames > 0 {
                out.push(Problem {
                    what,
                    part: name.to_owned(),
                    into: None,
                    frame: f,
                    frames,
                    amount: d,
                    unit,
                    hint: hint.to_owned(),
                    bone: Some(m.nodes[a].name.clone()),
                    at: now[f].at(a),
                    time: None,
                });
            }
        };
        let off: Vec<f32> = (0..n).map(|f| if mine(f) { x[f].angle_between(y[f]).to_degrees() } else { 0.0 }).collect();
        tell(
            "leaves the recorded person",
            off,
            if side == 2 { 14.0 } else { 40.0 },
            "deg",
            "something is in its way there: look at that moment, and say in the keys where the hand should be",
        );
        // How hard it is thrown about, in degrees per second and second; people do it too, but not here.
        let hard = |v: &[Vec3], f: usize| {
            if f == 0 || f + 1 >= n {
                0.0
            } else {
                (v[f + 1] - v[f] * 2.0 + v[f - 1]).length().to_degrees() * c.fps * c.fps
            }
        };
        let jerk: Vec<f32> = (0..n)
            .map(|f| {
                if mine(f) {
                    hard(&x, f) - (f.saturating_sub(4)..(f + 5).min(n)).map(|k| hard(&y, k)).fold(0.0, f32::max) * 1.5
                } else {
                    0.0
                }
            })
            .collect();
        tell(
            "jerks where the recorded person does not",
            jerk.into_iter().map(|j| j / 1000.0).collect(),
            3.0,
            "thousand deg/s2 more",
            "something throws it from one side to the other there: look at that moment, and say in the keys where the hand should be",
        );
    }
    out
}

//! From a few hints about a body to a whole pose.
//!
//! Space: metres of a person whose pelvis stands at 1.0. +Y up, +Z forward, +X to the left of the body.
use glam::{Mat3, Quat, Vec3};
use serde::Deserialize;

/// Name, parent, rest offset from the pelvis, stiffness about the bone's x, y and z axes.
const BODY: [(&str, usize, [f32; 3], [f32; 3]); 22] = [
    ("hips", 0, [0.0, 0.0, 0.0], [0.15, 0.05, 0.15]),
    ("spine", 0, [0.0, 0.05, 0.0], [0.7, 0.9, 0.9]),
    ("spine2", 1, [0.0, 0.12, 0.0], [0.7, 0.8, 0.9]),
    ("chest", 2, [0.0, 0.2, -0.01], [0.7, 0.7, 0.9]),
    ("neck", 3, [0.0, 0.46, -0.01], [0.7, 0.6, 0.8]),
    ("head", 4, [0.0, 0.6, 0.03], [0.5, 0.5, 0.7]),
    ("clavicle.l", 3, [0.02, 0.43, 0.04], [2.0, 1.2, 1.2]),
    ("arm.l", 6, [0.17, 0.43, -0.01], [0.25, 0.12, 0.12]),
    ("forearm.l", 7, [0.45, 0.43, -0.01], [0.12, 0.06, 1.5]),
    ("hand.l", 8, [0.72, 0.43, -0.01], [0.4, 0.22, 0.22]),
    ("clavicle.r", 3, [-0.02, 0.43, 0.04], [2.0, 1.2, 1.2]),
    ("arm.r", 10, [-0.17, 0.43, -0.01], [0.25, 0.12, 0.12]),
    ("forearm.r", 11, [-0.45, 0.43, -0.01], [0.12, 0.06, 1.5]),
    ("hand.r", 12, [-0.72, 0.43, -0.01], [0.4, 0.22, 0.22]),
    ("thigh.l", 0, [0.1, -0.08, 0.03], [0.08, 0.35, 0.25]),
    ("shin.l", 14, [0.1, -0.52, 0.02], [0.05, 1.0, 2.0]),
    ("foot.l", 15, [0.1, -0.92, -0.02], [0.2, 0.6, 0.6]),
    ("toe.l", 16, [0.1, -0.97, 0.12], [0.5, 3.0, 3.0]),
    ("thigh.r", 0, [-0.1, -0.08, 0.03], [0.08, 0.35, 0.25]),
    ("shin.r", 18, [-0.1, -0.52, 0.02], [0.05, 1.0, 2.0]),
    ("foot.r", 19, [-0.1, -0.92, -0.02], [0.2, 0.6, 0.6]),
    ("toe.r", 20, [-0.1, -0.97, 0.12], [0.5, 3.0, 3.0]),
];
const N: usize = BODY.len();
const DOF: usize = N * 3 + 3;

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Foot {
    /// Where the middle of the sole is: left, forward.
    pub at: [f32; 2],
    /// Degrees outwards from straight ahead; positive turns the toes to the left.
    #[serde(default)]
    pub yaw: f32,
    /// Degrees the heel is raised while the toes stay down, or below zero the toes while the heel stays down.
    #[serde(default)]
    pub heel: f32,
    /// Degrees the sole is tipped sideways: 90 lies flat on a wall at the left, -90 on one at the right.
    #[serde(default)]
    pub side: f32,
    /// Height of the whole foot over the ground.
    #[serde(default)]
    pub up: f32,
    /// How high what it stands on is over the floor: a step, a bench. Found in the room, not told.
    #[serde(skip)]
    pub on: f32,
}

impl Foot {
    pub fn stands(&self) -> bool {
        self.up - self.on < 0.02
    }
    /// The way the foot points and how far it is tipped, without the raised heel. A foot that is not tipped is reckoned as it always
    /// was, to the last bit: the net makes another motion of the smallest difference.
    pub fn turn(&self) -> Quat {
        let yaw = Quat::from_rotation_y(self.yaw.to_radians());
        if self.side == 0.0 { yaw } else { yaw * Quat::from_rotation_z(self.side.to_radians()) }
    }
    /// Where a point goes that is one metre over the sole, seen from where it would be over a foot that is not tipped.
    pub fn tip(&self) -> Vec3 {
        if self.side == 0.0 { Vec3::ZERO } else { self.turn() * Vec3::Y - Vec3::Y }
    }
}

/// Where the eyes go: a point of the room, or something that moves along: a hand, a thing on the body, ahead or down.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Look {
    Point([f32; 3]),
    At(String),
}

/// Everything is optional: what is left out is filled in.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub t: f32,
    /// How much of a burst the arrival at this key is, 0 to 1; only with a style.
    pub accent: Option<f32>,
    pub hips: Option<[f32; 3]>,
    /// Degrees; positive turns to the left.
    pub hips_yaw: Option<f32>,
    pub hips_lean: Option<f32>,
    pub chest_yaw: Option<f32>,
    pub chest_lean: Option<f32>,
    pub chest_side: Option<f32>,
    pub head: Option<[f32; 3]>,
    /// Shoulders up and forward, -1 to 1: up in fear or cold, down in relief, forward to hide.
    pub shoulders: Option<[f32; 2]>,
    /// A point the eyes look at.
    pub look: Option<Look>,
    /// The bone the thing they look at hangs on, and where from it.
    #[serde(skip)]
    pub look_on: Option<(usize, Vec3)>,
    #[serde(rename = "hand.l")]
    pub hand_l: Option<[f32; 3]>,
    #[serde(rename = "hand.r")]
    pub hand_r: Option<[f32; 3]>,
    /// A place on the own body the hand lies on: it wins over a point in the room.
    #[serde(rename = "touch.l")]
    pub touch_l: Option<String>,
    #[serde(rename = "touch.r")]
    pub touch_r: Option<String>,
    /// The hand got here along the skin, without leaving it: "~cheek".
    #[serde(skip)]
    pub slid: [bool; 2],
    /// A place on a thing the body carries, found on the model: see `places::find`.
    #[serde(skip)]
    pub spot_l: Option<crate::places::Found>,
    #[serde(skip)]
    pub spot_r: Option<crate::places::Found>,
    #[serde(rename = "elbow.l")]
    pub elbow_l: Option<[f32; 3]>,
    #[serde(rename = "elbow.r")]
    pub elbow_r: Option<[f32; 3]>,
    #[serde(rename = "knee.l")]
    pub knee_l: Option<[f32; 3]>,
    #[serde(rename = "knee.r")]
    pub knee_r: Option<[f32; 3]>,
    #[serde(rename = "foot.l")]
    pub foot_l: Option<Foot>,
    #[serde(rename = "foot.r")]
    pub foot_r: Option<Foot>,
    /// Directions of the fingers and of the palm.
    #[serde(rename = "fingers.l")]
    pub fingers_l: Option<[f32; 3]>,
    #[serde(rename = "fingers.r")]
    pub fingers_r: Option<[f32; 3]>,
    #[serde(rename = "palm.l")]
    pub palm_l: Option<[f32; 3]>,
    #[serde(rename = "palm.r")]
    pub palm_r: Option<[f32; 3]>,
    /// Where a held thing points, and the hand that holds it.
    pub blade: Option<[f32; 3]>,
    #[serde(skip)]
    pub left_blade: bool,
    #[serde(rename = "grip.l")]
    pub grip_l: Option<String>,
    #[serde(rename = "grip.r")]
    pub grip_r: Option<String>,
}

impl Key {
    pub fn trunk(&self) -> bool {
        self.chest_yaw.is_some() || self.chest_lean.is_some() || self.chest_side.is_some()
    }
    /// Which way the pelvis faces, in degrees: as told, or as the feet stand. Without either nobody knows.
    pub fn heading(&self) -> Option<f32> {
        let feet: Vec<f32> = [self.foot_l, self.foot_r].iter().flatten().map(|f| f.yaw).collect();
        self.hips_yaw.or((!feet.is_empty()).then(|| feet.iter().sum::<f32>() / feet.len() as f32))
    }
    /// Does it speak about more of the body than the pelvis, the hands and the feet?
    pub fn whole(&self) -> bool {
        crate::places::across(self)
            || self.trunk()
            || self.hips_lean.is_some()
            || self.head.is_some()
            || self.elbow_l.is_some()
            || self.elbow_r.is_some()
            || self.knee_l.is_some()
            || self.knee_r.is_some()
    }
}

/// A trunk may lean so far without being asked, in radians.
pub const UNASKED: f32 = 0.55;

enum Goal {
    Point(usize, Vec3, f32),
    Axis(usize, Vec3, Vec3, f32),
    /// A hand that lies on the own body, its place and its axes: only its own arm brings it there. Were the trunk to help, the
    /// place would run away from the hand with it.
    Lay(usize, Vec3, f32),
    Turn(usize, Vec3, Vec3, f32),
}

#[derive(Clone)]
pub struct Solved {
    pub root: Vec3,
    pub world: [Quat; N],
    /// Joints whose place and joints whose turn the key speaks about.
    pub points: Vec<&'static str>,
    pub turns: Vec<&'static str>,
    pub heading: bool,
}

fn id(role: &str) -> usize {
    BODY.iter().position(|b| b.0 == role).expect("known role")
}
pub fn roles() -> Vec<String> {
    BODY.iter().map(|b| b.0.to_owned()).collect()
}
/// The joint a bone hangs on; the pelvis hangs on itself.
pub fn parent(i: usize) -> usize {
    BODY[i].1
}
pub fn rest() -> Vec<[f32; 3]> {
    BODY.iter().map(|b| b.2).collect()
}

fn aim(yaw: f32, lean: f32) -> Vec3 {
    let (y, l) = (yaw.to_radians(), lean.to_radians());
    Vec3::new(y.sin() * l.cos(), -l.sin(), y.cos() * l.cos())
}

fn goals(k: &Key) -> Vec<Goal> {
    let mut g = Vec::new();
    let mut point = |r: &str, p: Option<[f32; 3]>, w: f32| {
        if let Some(p) = p {
            g.push(Goal::Point(id(r), p.into(), w));
        }
    };
    point("hips", k.hips, 6.0);
    point("head", k.head, 4.0);
    point("hand.l", k.hand_l.filter(|_| k.touch_l.is_none()), 6.0);
    point("hand.r", k.hand_r.filter(|_| k.touch_r.is_none()), 6.0);
    point("forearm.l", k.elbow_l, 2.0);
    point("forearm.r", k.elbow_r, 2.0);
    point("shin.l", k.knee_l, 2.0);
    point("shin.r", k.knee_r, 2.0);
    if k.hips_yaw.is_some() || k.hips_lean.is_some() {
        g.push(Goal::Axis(id("hips"), Vec3::Z, aim(k.hips_yaw.unwrap_or(0.0), k.hips_lean.unwrap_or(0.0)), 1.5));
    }
    if k.chest_yaw.is_some() || k.chest_lean.is_some() {
        g.push(Goal::Axis(
            id("chest"),
            Vec3::Z,
            aim(k.chest_yaw.or(k.hips_yaw).unwrap_or(0.0), k.chest_lean.unwrap_or(0.0)),
            1.2,
        ));
    }
    if let Some(s) = k.chest_side {
        let yaw = Quat::from_rotation_y(k.chest_yaw.or(k.hips_yaw).unwrap_or(0.0).to_radians());
        g.push(Goal::Axis(id("chest"), Vec3::X, yaw * Quat::from_rotation_z(-s.to_radians()) * Vec3::X, 0.8));
    }
    for (side, f) in [("l", k.foot_l), ("r", k.foot_r)] {
        let Some(f) = f else { continue };
        let (foot, toe) = (id(&format!("foot.{side}")), id(&format!("toe.{side}")));
        let turn = f.turn() * Quat::from_rotation_x(f.heel.to_radians());
        // The ball of the foot stays where it is when the heel comes up, and the heel when the toes do.
        let long = Vec3::Z * 0.14;
        let over = if f.heel < 0.0 && f.stands() { turn * long - f.turn() * long } else { Vec3::ZERO };
        let ball =
            Vec3::new(f.at[0], 0.03 + f.up, f.at[1]) + f.turn() * Vec3::new(0.0, 0.0, 0.07) + f.tip() * 0.03 + over;
        let ankle = Vec3::from(BODY[foot].2) - Vec3::from(BODY[toe].2);
        g.push(Goal::Point(toe, ball, 6.0));
        g.push(Goal::Point(foot, ball + turn * ankle, 6.0));
        g.push(Goal::Axis(foot, Vec3::X, turn * Vec3::X, 1.0));
        g.push(Goal::Axis(foot, Vec3::Z, turn * Vec3::Z, 1.0));
    }
    for (side, s, fingers, palm) in [("l", 1.0, k.fingers_l, k.palm_l), ("r", -1.0, k.fingers_r, k.palm_r)] {
        let h = id(&format!("hand.{side}"));
        if let Some(d) = fingers {
            g.push(Goal::Axis(h, Vec3::X * s, Vec3::from(d).normalize_or_zero(), 0.8));
        }
        if let (Some(d), true) = (k.blade, (side == "l") == k.left_blade) {
            g.push(Goal::Axis(h, Vec3::Z, Vec3::from(d).normalize_or_zero(), 0.6));
        }
        if let Some(d) = palm {
            g.push(Goal::Axis(h, Vec3::NEG_Y, Vec3::from(d).normalize_or_zero(), 0.6));
        }
    }
    g
}

fn forward(root: Vec3, local: &[Quat; N]) -> ([Quat; N], [Vec3; N]) {
    let (mut w, mut p) = ([Quat::IDENTITY; N], [root; N]);
    w[0] = local[0];
    for i in 1..N {
        let k = BODY[i].1;
        w[i] = w[k] * local[i];
        p[i] = p[k] + w[k] * (Vec3::from(BODY[i].2) - Vec3::from(BODY[k].2));
    }
    (w, p)
}

/// Damped least squares over all joints at once, so the whole body takes part in every reach. With `from`, a pose that was
/// already thought of, it changes only what the key wants different; without it the rest of the body stands at ease.
pub fn solve(k: &Key, from: Option<(Vec3, &[Quat])>) -> Solved {
    reach(k, from).0
}

/// The pose, where every joint is in it, and what was wanted of it.
fn reach(k: &Key, from: Option<(Vec3, &[Quat])>) -> (Solved, [Vec3; N], Vec<Goal>) {
    let mut goals = goals(k);
    let mut root = k.hips.map(Vec3::from).or(from.map(|s| s.0)).unwrap_or(Vec3::Y);
    let look = match &k.look {
        Some(Look::Point(p)) => Some(Vec3::from(*p)),
        _ => None,
    };
    let yaw = k.heading().or(k.chest_yaw).unwrap_or(0.0).to_radians();
    // What the feet tell is weaker than what the key says.
    if let (None, Some(h)) = (k.hips_yaw, k.heading()) {
        goals.push(Goal::Axis(id("hips"), Vec3::Z, aim(h, k.hips_lean.unwrap_or(0.0)), 0.7));
    }
    let mut local = [Quat::IDENTITY; N];
    local[0] = Quat::from_rotation_y(yaw);
    // Arms start down and slightly bent, knees bent forward: the solver keeps to the human side of each joint.
    for (side, s) in [("l", 1.0f32), ("r", -1.0)] {
        local[id(&format!("arm.{side}"))] = Quat::from_rotation_z(-1.1 * s);
        local[id(&format!("forearm.{side}"))] = Quat::from_rotation_y(-0.9 * s);
        local[id(&format!("thigh.{side}"))] = Quat::from_rotation_x(-0.5);
        local[id(&format!("shin.{side}"))] = Quat::from_rotation_x(0.9);
    }
    // The search starts with bent knees, but a leg at rest is nearly straight.
    let mut ease = local;
    for side in ["l", "r"] {
        ease[id(&format!("thigh.{side}"))] = Quat::from_rotation_x(-0.07);
        ease[id(&format!("shin.{side}"))] = Quat::from_rotation_x(0.14);
    }
    if let Some((_, w)) = from {
        for i in 0..N {
            local[i] = if i == 0 { w[0] } else { w[BODY[i].1].inverse() * w[i] };
        }
        ease = local;
        if k.hips.is_none() {
            goals.push(Goal::Point(id("hips"), root, 2.0));
        }
    }
    // What nobody asked about stays natural: weight over the feet, back upright.
    if k.hips.is_none() && from.is_none() {
        let feet: Vec<[f32; 2]> =
            [k.foot_l, k.foot_r].iter().flatten().filter(|f| f.up - f.on < 0.05).map(|f| f.at).collect();
        if !feet.is_empty() {
            let n = feet.len() as f32;
            let (x, z) = feet.iter().fold((0.0, 0.0), |s, p| (s.0 + p[0] / n, s.1 + p[1] / n));
            goals.push(Goal::Point(id("hips"), Vec3::new(x, 0.975, z), 0.8));
            root = Vec3::new(x, 0.975, z);
        }
    }
    // Nobody bends double or stands on their head unless told to.
    let mut upright = |r: &str, weight: f32| {
        let up = from.map_or(Vec3::Y, |(_, w)| {
            let v = w[id(r)] * Vec3::Y;
            Vec3::Y.slerp(v, (UNASKED / v.angle_between(Vec3::Y).max(1e-3)).min(1.0))
        });
        goals.push(Goal::Axis(id(r), Vec3::Y, up, weight));
    };
    if !k.trunk() {
        upright("chest", if from.is_some() { 1.0 } else { 0.25 });
    }
    if k.hips_lean.is_none() {
        upright("hips", if from.is_some() { 1.0 } else { 0.35 });
    }
    let fixed = goals.len();
    for step in 0..80 {
        let (w, p) = forward(root, &local);
        goals.truncate(fixed);
        goals_on_the_way(k, look, &w, &p, &mut goals);
        let mut a = vec![0.0f32; DOF * DOF];
        let mut b = vec![0.0f32; DOF];
        for g in &goals {
            pull(g, &w, &p, &mut a, &mut b);
        }
        for i in 0..N {
            // Pull towards the relaxed pose, stronger about the axes a joint does not like.
            let off = (local[i] * ease[i].inverse()).normalize();
            let v = if off.w < 0.0 { -off } else { off }.to_scaled_axis();
            let parent = if i == 0 { Quat::IDENTITY } else { w[BODY[i].1] };
            let s = Vec3::from(BODY[i].3) * if from.is_some() { 0.3 } else { 0.16 };
            let wr = Mat3::from_quat(parent);
            let k3 = wr * Mat3::from_diagonal(s * s) * wr.transpose();
            let r = k3 * (parent * -v);
            for x in 0..3 {
                b[i * 3 + x] += r[x];
                for y in 0..3 {
                    a[(i * 3 + x) * DOF + i * 3 + y] += k3.col(y)[x];
                }
                a[(i * 3 + x) * (DOF + 1)] += 0.02;
            }
        }
        for x in N * 3..DOF {
            a[x * (DOF + 1)] += 0.01;
        }
        let Some(d) = cholesky(&mut a, &b) else { break };
        let mut big = 0.0f32;
        for i in 0..N {
            let v = Vec3::from_slice(&d[i * 3..]).clamp_length_max(0.5);
            big = big.max(v.length());
            let parent = if i == 0 { Quat::IDENTITY } else { w[BODY[i].1] };
            local[i] = (Quat::from_scaled_axis(parent.inverse() * v) * local[i]).normalize();
            limit(i, &mut local[i]);
        }
        root += Vec3::from_slice(&d[N * 3..]).clamp_length_max(0.3);
        if step > 8 && big < 2e-3 {
            break;
        }
    }
    let (world, pos) = forward(root, &local);
    let (points, turns) = asked(k);
    (Solved { root, world, points, turns, heading: k.heading().is_some() }, pos, goals)
}

/// What depends on where the body is at the moment: the head turns to what it looks at, and a hand goes to a place on the body, wherever that is by now.
fn goals_on_the_way(k: &Key, look: Option<Vec3>, w: &[Quat; N], p: &[Vec3; N], goals: &mut Vec<Goal>) {
    if let Some(l) = look {
        let way = head_way(w[id("chest")] * Vec3::Z, l - p[id("head")] - Vec3::Y * 0.08);
        goals.push(Goal::Axis(id("head"), Vec3::Z, way, 1.0));
        // Eyes that look somewhere keep the horizon level: a head may only fall to a shoulder when somebody says so.
        goals.push(Goal::Axis(id("head"), Vec3::X, Vec3::Y.cross(way).normalize_or(Vec3::X), 0.4));
    }
    for s in ['l', 'r'] {
        let Some((joint, at, palm, fingers)) = crate::places::sketch(k, s) else { continue };
        let (j, h) = (id(&joint), id(&format!("hand.{s}")));
        goals.push(Goal::Lay(h, p[j] + w[j] * at, 6.0));
        // Only the hand turns to fit: nobody twists the head to suit a palm.
        goals.push(Goal::Turn(h, Vec3::NEG_Y, w[j] * palm, 0.7));
        // The elbow hangs as low as the place allows: held up it is work for the shoulder.
        if (if s == 'l' { k.elbow_l } else { k.elbow_r }).is_none() {
            // To the back of the neck a hand goes past the ear, with the elbow up in front; from behind the back nobody gets there.
            let over = if s == 'l' { &k.touch_l } else { &k.touch_r }.as_deref() == Some("nape");
            let out = if s == 'l' { 0.1 } else { -0.1 };
            goals.push(if over {
                Goal::Lay(h - 1, p[h - 2] + w[id("chest")] * Vec3::new(out, 0.1, 0.24), 2.0)
            } else {
                Goal::Lay(h - 1, p[h - 1] - Vec3::Y * 0.1, 1.2)
            });
        }
        goals.push(Goal::Turn(h, if s == 'l' { Vec3::X } else { Vec3::NEG_X }, w[j] * fingers, 0.2));
    }
}

/// Adds what one goal asks of every joint above it to the equations.
fn pull(g: &Goal, w: &[Quat; N], p: &[Vec3; N], a: &mut [f32], b: &mut [f32]) {
    let (j, err, arm, weight, moves) = match *g {
        Goal::Point(j, t, w) => (j, t - p[j], None, w, true),
        Goal::Lay(j, t, w) => (j, t - p[j], None, w, false),
        Goal::Axis(j, ax, t, wt) | Goal::Turn(j, ax, t, wt) => {
            let v = w[j] * ax;
            (j, t - v, Some(v), wt, false)
        }
    };
    let mut row = [Vec3::ZERO; N];
    let mut i = j;
    loop {
        // d(point) = angle x lever, angle taken in world space.
        row[i] += arm.unwrap_or(p[j] - p[i]);
        if i == 0
            || matches!(g, Goal::Turn(..)) && BODY[i].0.starts_with("arm.")
            || matches!(g, Goal::Lay(..)) && BODY[i].0.starts_with("clavicle.")
        {
            break;
        }
        i = BODY[i].1;
    }
    let ww = weight * weight;
    let skew =
        |v: Vec3| Mat3::from_cols(Vec3::new(0.0, -v.z, v.y), Vec3::new(v.z, 0.0, -v.x), Vec3::new(-v.y, v.x, 0.0));
    let js: Vec<(usize, Mat3)> = (0..N).filter(|i| row[*i] != Vec3::ZERO).map(|i| (i, skew(row[i]))).collect();
    let blocks: Vec<(usize, Mat3)> =
        js.into_iter().map(|(i, m)| (i * 3, m)).chain(moves.then_some((N * 3, Mat3::IDENTITY))).collect();
    for (c0, m0) in &blocks {
        let r = m0.transpose() * err * ww;
        for x in 0..3 {
            b[c0 + x] += r[x];
        }
        for (c1, m1) in &blocks {
            let q = m0.transpose() * *m1 * ww;
            for x in 0..3 {
                for y in 0..3 {
                    a[(c0 + x) * DOF + c1 + y] += q.col(y)[x];
                }
            }
        }
    }
}

/// The hands and feet a key speaks about, by place and by turn: the motion brain learned these, together with the pelvis,
/// and whole poses. Everything else a key may say reaches it only as part of a whole pose.
pub fn asked(k: &Key) -> (Vec<&'static str>, Vec<&'static str>) {
    let (mut points, mut turns) = (vec!["hips"], Vec::new());
    for (on, r) in [
        (k.hand_l.is_some() || k.touch_l.is_some(), "hand.l"),
        (k.hand_r.is_some() || k.touch_r.is_some(), "hand.r"),
        (k.foot_l.is_some(), "foot.l"),
        (k.foot_r.is_some(), "foot.r"),
    ] {
        if on {
            points.push(r);
        }
    }
    for (on, r) in [
        (k.foot_l.is_some(), "foot.l"),
        (k.foot_r.is_some(), "foot.r"),
        (
            k.touch_l.is_some()
                || k.hand_l.is_some()
                    && (k.fingers_l.is_some() || k.palm_l.is_some() || k.blade.is_some() && k.left_blade),
            "hand.l",
        ),
        (
            k.touch_r.is_some()
                || k.hand_r.is_some()
                    && (k.fingers_r.is_some() || k.palm_r.is_some() || k.blade.is_some() && !k.left_blade),
            "hand.r",
        ),
    ] {
        if on {
            turns.push(r);
        }
    }
    (points, turns)
}

/// Knees and elbows are hinges that bend one way only.
fn limit(i: usize, q: &mut Quat) {
    let name = BODY[i].0;
    let (axis, sign) = match name {
        "shin.l" | "shin.r" => (Vec3::X, 1.0),
        "forearm.l" => (Vec3::Y, -1.0),
        "forearm.r" => (Vec3::Y, 1.0),
        _ => return,
    };
    let (swing, twist) = split(*q, axis);
    let mut a = 2.0 * twist.xyz().dot(axis).atan2(twist.w);
    if a > std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    } else if a < -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    }
    let a = (a * sign).clamp(0.03, 2.6) * sign;
    *q = (swing * Quat::from_axis_angle(axis, a)).normalize();
}

pub fn split(q: Quat, axis: Vec3) -> (Quat, Quat) {
    let p = axis * q.xyz().dot(axis);
    let t = Quat::from_xyzw(p.x, p.y, p.z, q.w);
    let t = if t.length_squared() < 1e-9 { Quat::IDENTITY } else { t.normalize() };
    ((q * t.inverse()).normalize(), t)
}

fn cholesky(a: &mut [f32], b: &[f32]) -> Option<Vec<f32>> {
    let n = b.len();
    for j in 0..n {
        let mut d = a[j * n + j];
        for k in 0..j {
            d -= a[j * n + k] * a[j * n + k];
        }
        if d <= 0.0 {
            return None;
        }
        let d = d.sqrt();
        a[j * n + j] = d;
        for i in j + 1..n {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= a[i * n + k] * a[j * n + k];
            }
            a[i * n + j] = s / d;
        }
    }
    let mut y = b.to_vec();
    for i in 0..n {
        for k in 0..i {
            y[i] -= a[i * n + k] * y[k];
        }
        y[i] /= a[i * n + i];
    }
    for i in (0..n).rev() {
        for k in i + 1..n {
            y[i] -= a[k * n + i] * y[k];
        }
        y[i] /= a[i * n + i];
    }
    Some(y)
}

/// How far drawn eyes turn before the head has to come along, in radians.
pub const EYES: f32 = 0.31;

/// Where the head looks when the eyes are on something: they do a third of the way themselves, as far as they go. `ahead` is where the chest
/// faces. A head that did all of it would lie on the breastbone as soon as somebody looks at his own hands.
pub fn head_way(ahead: Vec3, to: Vec3) -> Vec3 {
    let (a, b) = (ahead.normalize_or(Vec3::Z), to.normalize_or(ahead));
    let far = a.angle_between(b);
    let eyes = (far * 0.35).min(EYES);
    if far < 1e-3 {
        return b;
    }
    (Quat::from_axis_angle(b.cross(a).normalize_or(Vec3::X), eyes) * b).normalize_or(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The joints that end more than two centimetres from where the key wants them.
    fn missed(k: &Key) -> Vec<&'static str> {
        let (_, pos, goals) = reach(k, None);
        goals
            .iter()
            .filter_map(|g| match g {
                Goal::Point(j, to, 1.0..) if to.distance(pos[*j]) > 0.02 => Some(BODY[*j].0),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn reaches_what_it_is_asked_for() {
        let foot = |x, z| Some(Foot { at: [x, z], yaw: 0.0, heel: 0.0, side: 0.0, up: 0.0, on: 0.0 });
        let k = Key {
            hips: Some([0.0, 0.85, 0.0]),
            foot_l: foot(0.1, 0.25),
            foot_r: foot(-0.1, -0.2),
            hand_r: Some([-0.05, 1.3, 0.5]),
            ..Key::default()
        };
        assert!(missed(&k).is_empty(), "{:?}", missed(&k));
    }

    #[test]
    fn knees_never_bend_backwards() {
        let k = Key {
            hips: Some([0.0, 0.6, 0.0]),
            foot_l: Some(Foot { at: [0.1, 0.0], yaw: 0.0, heel: 0.0, side: 0.0, up: 0.0, on: 0.0 }),
            foot_r: Some(Foot { at: [-0.1, 0.0], yaw: 0.0, heel: 0.0, side: 0.0, up: 0.0, on: 0.0 }),
            ..Key::default()
        };
        let (_, pos, _) = reach(&k, None);
        for side in ["l", "r"] {
            assert!(pos[id(&format!("shin.{side}"))].z > pos[id(&format!("foot.{side}"))].z);
        }
    }

    #[test]
    fn a_hand_on_the_body_does_not_bend_the_body() {
        for place in ["rest", "chest", "belly", "mouth", "cheek", "nape", "hip", "thigh"] {
            let k: Key = serde_json::from_str(&format!(
                r#"{{"t":0,"hips":[0,1.01,0],"touch.l":"{place}","touch.r":"{place}"}}"#
            ))
            .unwrap();
            let s = solve(&k, None);
            for part in ["chest", "head"] {
                let lean = (s.world[id(part)] * Vec3::Y).angle_between(Vec3::Y).to_degrees();
                assert!(lean < 12.0, "hands on {place}: the {part} leans {lean:.0} degrees");
            }
        }
    }

    #[test]
    fn with_no_wishes_it_stands_upright_over_its_feet() {
        let foot = |x| Some(Foot { at: [x, 0.02], yaw: 0.0, heel: 0.0, side: 0.0, up: 0.0, on: 0.0 });
        let (s, pos, _) = reach(&Key { foot_l: foot(0.1), foot_r: foot(-0.1), ..Key::default() }, None);
        assert!(s.root.y > 0.95, "sits at {}", s.root.y);
        assert!((s.root.z - 0.02).abs() < 0.05, "hips are {} m behind the feet", 0.02 - s.root.z);
        assert!((pos[id("head")].z - s.root.z).abs() < 0.12);
    }

    #[test]
    fn eyes_that_go_aside_do_not_let_the_head_fall() {
        for (yaw, at) in [(40.0, [-1.5, 1.4, 1.5]), (-30.0, [2.0, 1.2, 1.0]), (0.0, [1.5, 0.6, 1.0])] {
            let k: Key =
                serde_json::from_str(&format!(r#"{{"t":0,"hips":[0,1.0,0],"chest_yaw":{yaw},"look":{at:?}}}"#))
                    .unwrap();
            let side = solve(&k, None).world[id("head")] * Vec3::X;
            assert!(
                side.y.abs() < 0.12,
                "chest at {yaw}, eyes at {at:?}: the head leans {:.0} degrees",
                side.y.asin().to_degrees()
            );
        }
    }

    #[test]
    fn an_impossible_reach_is_reported() {
        let k = Key { hips: Some([0.0, 1.0, 0.0]), hand_l: Some([0.0, 1.4, 3.0]), ..Key::default() };
        assert!(missed(&k).contains(&"hand.l"));
    }
}

#[cfg(test)]
mod joint_ranges {
    use super::*;
    /// Turn of every joint against its parent, in degrees.
    fn turns(s: &Solved) -> Vec<(&'static str, f32)> {
        (1..N)
            .map(|i| {
                (BODY[i].0, (s.world[BODY[i].1].inverse() * s.world[i]).angle_between(Quat::IDENTITY).to_degrees())
            })
            .collect()
    }
    #[test]
    fn joints_stay_in_a_human_range() {
        let keys = r#"[{"t":0,"hips":[0,0.62,0.1],"chest_lean":40,"look":[0,1.2,4],"hand.l":[0.35,0.9,-0.35],"hand.r":[-0.35,0.9,-0.35],"foot.l":{"at":[0.12,0.15],"heel":15},"foot.r":{"at":[-0.12,0.05],"heel":15}},
            {"t":1,"hips":[0,1.5,0.9],"hips_yaw":20,"look":[0,1.2,4],"hand.r":[-0.35,2.2,0.7],"hand.l":[0.2,1.7,1.4],"knee.l":[0.12,1.55,1.35],"knee.r":[-0.15,1.1,0.75]}]"#;
        for k in serde_json::from_str::<Vec<Key>>(keys).unwrap() {
            for (name, a) in turns(&solve(&k, None)) {
                let most = match name.split('.').next().unwrap() {
                    "hand" => 85.0,
                    "foot" => 70.0,
                    "toe" => 60.0,
                    "clavicle" => 45.0,
                    "neck" | "head" | "spine" | "spine2" | "chest" => 60.0,
                    _ => 175.0,
                };
                assert!(a < most, "t={} {name} is turned by {a:.0} degrees", k.t);
            }
        }
    }
}

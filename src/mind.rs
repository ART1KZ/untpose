//! The motion brain itself: what a person does between a few poses.
//!
//! The network is ARDY of NVIDIA (code Apache-2.0, weights under the NVIDIA Open Model Agreement), rebuilt here to run on
//! any processor without anything else installed. A motion is a row of tokens, one for four frames: twenty numbers for the
//! way of the pelvis and 128 that stand for the body. Noise is cleaned in ten steps, first the pelvis, then the body, in
//! windows of two seconds; at the end another network turns the tokens into joints.
use crate::{
    motion::Motion,
    net::{Linear, Part, Store, Tower, panels, place},
    solve::{self, Solved},
};
use glam::{Mat3, Quat, Vec3};
use rayon::prelude::*;
use std::path::Path;

const FRAMES: usize = 4;
const WINDOW: usize = 15;
const JOINTS: usize = 30;
/// Numbers of one frame: pelvis (place, heading), places of the other joints, turns, speeds, feet on the ground.
const ROOT: usize = 5;
const PLACES: usize = 5;
const TURNS: usize = PLACES + (JOINTS - 1) * 3;
const SPEEDS: usize = TURNS + JOINTS * 6;
const FEET: usize = SPEEDS + JOINTS * 3;
const FRAME: usize = FEET + 4;
const BODY: usize = FRAME - ROOT;
const LATENT: usize = 128;
const WAY: usize = ROOT * FRAMES;
const TOKEN: usize = WAY + LATENT;
const WIDTH: usize = 1024;
pub const STEPS: usize = 10;
/// So many of the last steps are done without rounding: the first ones only find the idea, these make it exact.
const EXACT: usize = 3;

/// The skeleton the network was taught with: the role here, the parent, the place from the pelvis.
const SKELETON: [(&str, usize, [f32; 3]); JOINTS] = [
    ("hips", 0, [0.0, 0.0, 0.0]),
    ("spine", 0, [-0.0001, 0.05, -0.0005]),
    ("spine2", 1, [-0.0001, 0.1213, -0.0008]),
    ("chest", 2, [-0.0001, 0.1968, -0.009]),
    ("neck", 3, [-0.002, 0.4599, -0.0145]),
    ("", 4, [-0.002, 0.537, 0.0085]),
    ("head", 5, [-0.002, 0.5983, 0.028]),
    ("", 6, [-0.0019, 0.603, 0.059]),
    ("", 6, [0.0301, 0.6521, 0.1039]),
    ("", 6, [-0.0342, 0.6519, 0.1036]),
    ("clavicle.l", 3, [0.0161, 0.4292, 0.0421]),
    ("arm.l", 10, [0.1653, 0.4292, -0.0129]),
    ("forearm.l", 11, [0.4527, 0.4292, -0.0129]),
    ("hand.l", 12, [0.7236, 0.4292, -0.0129]),
    ("", 13, [0.8463, 0.397, 0.0354]),
    ("", 13, [0.9137, 0.426, -0.0132]),
    ("clavicle.r", 3, [-0.0139, 0.4286, 0.0431]),
    ("arm.r", 16, [-0.1643, 0.4286, -0.0123]),
    ("forearm.r", 17, [-0.4517, 0.4286, -0.0123]),
    ("hand.r", 18, [-0.723, 0.4286, -0.0123]),
    ("", 19, [-0.8457, 0.3965, 0.0357]),
    ("", 19, [-0.913, 0.4255, -0.0126]),
    ("thigh.l", 0, [0.1004, -0.0843, 0.026]),
    ("shin.l", 22, [0.1004, -0.5166, 0.0179]),
    ("foot.l", 23, [0.1004, -0.9381, -0.0169]),
    ("toe.l", 24, [0.1004, -0.9887, 0.1154]),
    ("thigh.r", 0, [-0.1005, -0.083, 0.0262]),
    ("shin.r", 26, [-0.1005, -0.5166, 0.0181]),
    ("foot.r", 27, [-0.1005, -0.9377, -0.0166]),
    ("toe.r", 28, [-0.1005, -0.9885, 0.1162]),
];
/// The joint that shows where the end of a chain points.
const ENDS: [(&str, usize); 4] = [("hand.l", 15), ("hand.r", 21), ("foot.l", 25), ("foot.r", 29)];
fn joint(role: &str) -> usize {
    SKELETON.iter().position(|j| j.0 == role).expect("known role")
}

/// One of the two halves that clean the noise.
struct Half {
    text: &'static [f32],
    time: [Linear; 2],
    heading: Linear,
    before: &'static [f32],
    tower: Tower,
    out: Linear,
}

impl Half {
    fn load(s: &Store, name: &str, out: usize) -> Result<Half, String> {
        let n = |x: &str| format!("denoiser.{name}.{x}");
        Ok(Half {
            text: s.row(&n("embed_text.bias"), WIDTH)?,
            time: [
                s.linear(&n("embed_timestep.time_embed.0"), WIDTH, WIDTH)?,
                s.linear(&n("embed_timestep.time_embed.2"), WIDTH, WIDTH)?,
            ],
            heading: s.linear(&n("linear_first_heading_angle"), 2, WIDTH)?,
            before: s.row(&n("learned_prefix_embedding.embedding.weight"), 3 * WIDTH)?,
            tower: Tower::load(s, &n("seqTransEncoder"), 8, 8, WIDTH, false)?,
            out: s.linear(&n("output_linear"), WIDTH, out)?,
        })
    }

    /// `x` holds the tokens of all sequences in a row, `at` their places relative to the first new one.
    fn run(&self, x: &[f32], ends: &[usize], at: &[i32], step: usize, heading: f32) -> Vec<f32> {
        // Before the motion stand three rows: no words, the step, the first heading.
        let mut time = self.time[0].apply(&place(step as f32, WIDTH));
        for v in &mut time {
            *v /= 1.0 + (-*v).exp();
        }
        let head = [self.text.to_vec(), self.time[1].apply(&time), self.heading.apply(&[heading.cos(), heading.sin()])]
            .concat();
        let head: Vec<f32> = head.iter().zip(self.before).map(|(a, b)| a + b).collect();
        let mut all = Vec::with_capacity(x.len() + ends.len() * head.len());
        let mut from = 0;
        for &to in ends {
            all.extend(&head);
            for k in from..to {
                all.extend(x[k * WIDTH..][..WIDTH].iter().zip(place(at[k] as f32, WIDTH)).map(|(a, b)| a + b));
            }
            from = to;
        }
        let far: Vec<usize> = ends.iter().enumerate().map(|(i, e)| e + (i + 1) * 3).collect();
        self.tower.run(&mut all, &far, step < EXACT);
        let mut kept = Vec::with_capacity(x.len());
        from = 0;
        for &to in &far {
            kept.extend(&all[(from + 3) * WIDTH..to * WIDTH]);
            from = to;
        }
        self.out.apply(&kept)
    }
}

/// Middle and spread of every number the network was taught with.
struct Scale {
    mean: Vec<f32>,
    wide: Vec<f32>,
}
impl Scale {
    fn load(s: &Store, name: &str, n: usize) -> Result<Scale, String> {
        Ok(Scale {
            mean: s.row(&format!("{name}.mean"), n)?.to_vec(),
            wide: s.row(&format!("{name}.std"), n)?.iter().map(|x| (x * x + 1e-5).sqrt()).collect(),
        })
    }
    fn part(&self, r: &[std::ops::Range<usize>]) -> Scale {
        let cut = |v: &[f32]| r.iter().flat_map(|r| v[r.clone()].iter().copied()).collect();
        Scale { mean: cut(&self.mean), wide: cut(&self.wide) }
    }
    fn small(&self, i: usize, x: f32) -> f32 {
        (x - self.mean[i]) / self.wide[i]
    }
    fn real(&self, i: usize, x: f32) -> f32 {
        x * self.wide[i] + self.mean[i]
    }
}

pub struct Mind {
    /// Which weights these are.
    pub sum: u64,
    first: Half,
    second: Half,
    old_way: Linear,
    new_way: Linear,
    old_body: Linear,
    new_body: Linear,
    later: Linear,
    near: [Linear; 2],
    tower: Tower,
    out: Linear,
    frame: Scale,
    local: Scale,
    token: Scale,
}

/// What the keys say, frame by frame: a number and whether anything is known.
struct Seen {
    what: Vec<f32>,
    known: Vec<bool>,
    frames: usize,
}

/// How strongly the keys pull; above 1 every step is thought twice, with and without them.
#[derive(Clone, Copy)]
pub struct Will {
    pub steps: usize,
    pub follow: f32,
}

impl Mind {
    pub fn load(path: &Path) -> Result<Mind, String> {
        let s = Store::open(path)?;
        let all = Scale::load(&s, "motion", FRAME + 4)?;
        let d = |x: &str, inn: usize| s.linear(&format!("denoiser.{x}"), inn, WIDTH);
        let t = |x: &str, inn: usize, out: usize| s.linear(&format!("pose_net.decoder.{x}"), inn, out);
        let said = (BODY + FRAME) * FRAMES;
        const NARROW: usize = 512;
        Ok(Mind {
            sum: s.sum,
            first: Half::load(&s, "root_model", WAY)?,
            second: Half::load(&s, "body_model", LATENT)?,
            old_way: d("global_root_hybrid_proj", TOKEN)?,
            new_way: d("global_root_hybrid_constraints_proj", TOKEN + said)?,
            old_body: d("local_root_hybrid_proj", 4 * FRAMES + LATENT)?,
            new_body: d("local_root_hybrid_constraints_proj", 4 * FRAMES + LATENT + said)?,
            later: d("future_constraints_proj", WAY + said)?,
            near: [t("input_proj", LATENT, NARROW)?, t("external_cond_blocks.0", NARROW + 4 * FRAMES, NARROW)?],
            tower: Tower::load(&s, "pose_net.decoder.seqTransEncoder", 8, 4, NARROW, true)?,
            out: t("output_proj", NARROW, (4 + BODY) * FRAMES)?,
            frame: all.part(&[0..5, 9..9 + BODY]),
            local: all.part(std::slice::from_ref(&(5..9))),
            token: Scale::load(&s, "post_quantization", LATENT)?,
        })
    }

    /// The numbers the keys fix. Hands and feet are told with their turn: that is how the network has learned to hear them.
    fn seen(&self, keys: &[Solved], at: &[usize], frames: usize, whole: bool) -> Seen {
        let mut s = Seen { what: vec![0.0; frames * FRAME], known: vec![false; frames * FRAME], frames };
        let roles = solve::roles();
        for (k, &f) in keys.iter().zip(at) {
            let mut turn = [Quat::IDENTITY; JOINTS];
            let mut pos = [Vec3::ZERO; JOINTS];
            for j in 0..JOINTS {
                let p = SKELETON[j].1;
                turn[j] = roles.iter().position(|r| r == SKELETON[j].0).map_or(turn[p], |i| k.world[i]);
                pos[j] = if j == 0 {
                    k.root
                } else {
                    pos[p] + turn[p] * (Vec3::from(SKELETON[j].2) - Vec3::from(SKELETON[p].2))
                };
            }
            let mut put = |i: usize, v: &[f32]| {
                for (n, v) in v.iter().enumerate() {
                    s.what[f * FRAME + i + n] = self.frame.small(i + n, *v);
                    s.known[f * FRAME + i + n] = true;
                }
            };
            put(0, &k.root.to_array());
            let hips = pos[joint("thigh.r")] - pos[joint("thigh.l")];
            let a = hips.z.atan2(-hips.x);
            put(3, &[a.cos(), a.sin()]);
            let mut point = |j: usize| {
                if j > 0 {
                    put(PLACES + (j - 1) * 3, &[pos[j].x - k.root.x, pos[j].y, pos[j].z - k.root.z]);
                }
            };
            if whole {
                (1..JOINTS).for_each(point);
                continue;
            }
            for r in &k.points {
                point(joint(r));
            }
            for (r, end) in ENDS {
                if k.points.contains(&r) {
                    point(end);
                }
            }
            for (r, _) in ENDS {
                if k.points.contains(&r) {
                    let (j, m) = (joint(r), Mat3::from_quat(turn[joint(r)]));
                    put(TURNS + j * 6, &[m.x_axis.to_array(), m.y_axis.to_array()].concat());
                }
            }
        }
        s
    }

    /// The way of the pelvis as the body feels it: turning, speed, height.
    fn felt(&self, way: &[f32]) -> Vec<f32> {
        let n = way.len() / ROOT;
        let v = |f: usize, i: usize| self.frame.real(i, way[f * ROOT + i]);
        let a: Vec<f32> = (0..n).map(|f| v(f, 4).atan2(v(f, 3))).collect();
        (0..n)
            .flat_map(|f| {
                let g = f.min(n.saturating_sub(2));
                let h = (g + 1).min(n - 1);
                let turn = a[h] - a[g];
                [turn.sin().atan2(turn.cos()) * 30.0, (v(h, 0) - v(g, 0)) * 30.0, (v(h, 2) - v(g, 2)) * 30.0, v(f, 1)]
                    .into_iter()
                    .enumerate()
                    .map(|(i, x)| self.local.small(i, x))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The clean motion the network sees behind the noise. `x[i]` holds the old tokens and then a window of noisy ones.
    fn clean(&self, x: &[Vec<f32>], past: usize, seen: &[&Seen], step: usize, heading: f32) -> Vec<Vec<f32>> {
        let all = past + WINDOW;
        let mut ends = Vec::new();
        let mut at = Vec::new();
        let (mut old, mut new, mut later) = (Vec::new(), Vec::new(), Vec::new());
        // What the keys say about one token, for the pelvis and for the body.
        let told = |s: &Seen, t: usize| -> (Vec<f32>, Vec<f32>, Vec<f32>) {
            let (a, b) = (t * FRAMES * FRAME, (t + 1) * FRAMES * FRAME);
            let get = |i: usize| if i < s.what.len() { (s.what[i], s.known[i]) } else { (0.0, false) };
            let body =
                (0..FRAMES).flat_map(|f| (ROOT..FRAME).map(move |i| a + f * FRAME + i)).map(|i| get(i).0).collect();
            let way = (0..FRAMES).flat_map(|f| (0..ROOT).map(move |i| a + f * FRAME + i)).map(|i| get(i).0).collect();
            (way, body, (a..b).map(|i| get(i).1 as u8 as f32).collect())
        };
        let mut kind = Vec::new();
        for (x, s) in x.iter().zip(seen) {
            for t in 0..past {
                old.extend(&x[t * TOKEN..(t + 1) * TOKEN]);
                at.push(t as i32 - past as i32);
                kind.push(0u8);
            }
            for t in past..all {
                let (way, body, known) = told(s, t);
                new.extend(&x[t * TOKEN + WAY..(t + 1) * TOKEN]);
                new.extend(
                    (0..WAY).map(|i| if known[i / ROOT * FRAME + i % ROOT] > 0.0 { way[i] } else { x[t * TOKEN + i] }),
                );
                new.extend(&body);
                new.extend(&known);
                at.push(t as i32 - past as i32);
                kind.push(1);
            }
            for t in all..s.frames.div_ceil(FRAMES) {
                let (way, body, known) = told(s, t);
                if known.iter().all(|v| *v == 0.0) {
                    continue;
                }
                later.extend(&way);
                later.extend(&body);
                later.extend(&known);
                at.push(t as i32 - past as i32);
                kind.push(2);
            }
            ends.push(at.len());
        }
        let run = |l: &Linear, x: &[f32]| if x.is_empty() { Vec::new() } else { l.apply(x) };
        let later = run(&self.later, &later);
        let weave = |parts: [&[f32]; 3]| -> Vec<f32> {
            let mut n = [0; 3];
            kind.iter()
                .flat_map(|k| {
                    let k = *k as usize;
                    n[k] += 1;
                    parts[k][(n[k] - 1) * WIDTH..n[k] * WIDTH].iter().copied()
                })
                .collect()
        };
        let way = self.first.run(
            &weave([&run(&self.old_way, &old), &self.new_way.apply(&new), &later]),
            &ends,
            &at,
            step,
            heading,
        );
        // The body is thought up for the way that has just been found.
        let (mut old, mut fresh) = (Vec::new(), Vec::new());
        let mut out: Vec<Vec<f32>> = Vec::new();
        let mut from = 0;
        for (i, (x, to)) in x.iter().zip(&ends).enumerate() {
            let mut o = x.clone();
            for t in past..all {
                o[t * TOKEN..][..WAY].copy_from_slice(&way[(from + t) * WAY..][..WAY]);
            }
            let line: Vec<f32> = (0..all).flat_map(|t| o[t * TOKEN..][..WAY].to_vec()).collect();
            let felt = self.felt(&line);
            for t in 0..all {
                let (a, b) = (&felt[t * 4 * FRAMES..][..4 * FRAMES], &x[t * TOKEN + WAY..(t + 1) * TOKEN]);
                let to = if t < past { &mut old } else { &mut fresh };
                to.extend(a);
                to.extend(b);
                if t >= past {
                    let n = (i * WINDOW + t - past) * (LATENT + WAY + (BODY + FRAME) * FRAMES) + LATENT + WAY;
                    fresh.extend(&new[n..n + (BODY + FRAME) * FRAMES]);
                }
            }
            out.push(o);
            from = *to;
        }
        let body = self.second.run(
            &weave([&run(&self.old_body, &old), &self.new_body.apply(&fresh), &later]),
            &ends,
            &at,
            step,
            heading,
        );
        from = 0;
        for (o, to) in out.iter_mut().zip(&ends) {
            for t in past..all {
                o[t * TOKEN + WAY..(t + 1) * TOKEN].copy_from_slice(&body[(from + t) * LATENT..][..LATENT]);
            }
            from = *to;
        }
        out
    }

    /// Several motions through the same keys. `noise` gives the noise of a window: take, window, how many numbers.
    pub fn invent(
        &self,
        keys: &[Solved],
        at: &[usize],
        frames: usize,
        whole: bool,
        takes: usize,
        will: Will,
        noise: &(dyn Fn(usize, usize, usize) -> Vec<f32> + Sync),
    ) -> Vec<Motion> {
        let said = self.seen(keys, at, frames, whole);
        let nothing = Seen { what: vec![0.0; said.what.len()], known: vec![false; said.what.len()], frames };
        // From hip to hip, as in every key: a body that bends double still faces where it stands.
        let across =
            keys[0].world[0] * (Vec3::from(SKELETON[joint("thigh.r")].2) - Vec3::from(SKELETON[joint("thigh.l")].2));
        let heading = across.z.atan2(-across.x);
        let mut x: Vec<Vec<f32>> = vec![Vec::new(); takes];
        let mut gone = vec![Vec3::ZERO; takes];
        let twice = will.follow > 1.0;
        let sure = calm(will.steps);
        for (w, past) in (0..frames.div_ceil(FRAMES * WINDOW)).map(|w| (w, w * WINDOW)) {
            for (i, x) in x.iter_mut().enumerate() {
                x.extend(noise(i, w, WINDOW * TOKEN));
            }
            // The keys are told from where the body has come to by now.
            let told: Vec<Seen> = gone.iter().map(|g| self.moved(&said, *g)).collect();
            for t in (0..will.steps).rev() {
                let (step, now, next) = sure[t];
                let mut both: Vec<Vec<f32>> = x.clone();
                let mut seen: Vec<&Seen> = told.iter().collect();
                if twice {
                    both.extend(x.iter().cloned());
                    seen.extend(std::iter::repeat_n(&nothing, takes));
                }
                let clean = self.clean(&both, past, &seen, step, heading);
                for (i, x) in x.iter_mut().enumerate() {
                    for k in past * TOKEN..x.len() {
                        let c = if twice {
                            let free = clean[i + takes][k];
                            free + will.follow * (clean[i][k] - free)
                        } else {
                            clean[i][k]
                        };
                        let rest = ((1.0 / now).sqrt() * x[k] - c) / (1.0 / now - 1.0).sqrt();
                        x[k] = c * next.sqrt() + (1.0 - next).sqrt() * rest;
                    }
                }
            }
            for (x, gone) in x.iter_mut().zip(&mut gone) {
                let last = (past + WINDOW) * FRAMES - 1;
                let v = &x[last / FRAMES * TOKEN + last % FRAMES * ROOT..];
                let by = Vec3::new(self.frame.real(0, v[0]), 0.0, self.frame.real(2, v[2]));
                self.shift(x, -by);
                *gone += by;
                for t in x.chunks_mut(TOKEN) {
                    for (i, v) in t[WAY..].iter_mut().enumerate() {
                        *v = self.token.small(i, self.round(i, *v));
                    }
                }
            }
        }
        x.iter_mut().zip(&gone).for_each(|(x, g)| self.shift(x, *g));
        x.par_iter().map(|x| self.joints(x, frames)).collect()
    }

    fn moved(&self, s: &Seen, by: Vec3) -> Seen {
        let mut out = Seen { what: s.what.clone(), known: s.known.clone(), frames: s.frames };
        for f in 0..s.frames {
            for (i, d) in [(0, by.x), (2, by.z)] {
                if s.known[f * FRAME + i] {
                    out.what[f * FRAME + i] -= d / self.frame.wide[i];
                }
            }
        }
        out
    }

    fn shift(&self, x: &mut [f32], by: Vec3) {
        for t in x.chunks_mut(TOKEN) {
            for f in t[..WAY].chunks_mut(ROOT) {
                f[0] += by.x / self.frame.wide[0];
                f[2] += by.z / self.frame.wide[2];
            }
        }
    }

    /// The body is told in steps, so what lies between two of them goes to the nearest.
    fn round(&self, i: usize, v: f32) -> f32 {
        (self.token.real(i, v).clamp(-1.0, 1.0) * 32.0).round_ties_even() / 32.0
    }

    /// Tokens to turns of joints.
    fn joints(&self, x: &[f32], frames: usize) -> Motion {
        let tokens = frames.div_ceil(FRAMES);
        let x = &x[..tokens * TOKEN];
        let way: Vec<f32> = x.chunks(TOKEN).flat_map(|t| t[..WAY].to_vec()).collect();
        let felt = self.felt(&way);
        let h = self.near[0].apply(
            &x.chunks(TOKEN)
                .flat_map(|t| t[WAY..].iter().enumerate().map(|(i, v)| self.round(i, *v)).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
        );
        let wide = self.near[0].out;
        let mut h = self.near[1]
            .apply(&h.chunks(wide).zip(felt.chunks(4 * FRAMES)).flat_map(|(a, b)| [a, b].concat()).collect::<Vec<_>>());
        for (t, row) in h.chunks_mut(wide).enumerate() {
            for (v, p) in row.iter_mut().zip(place(t as f32, wide)) {
                *v = v.max(0.0) + p;
            }
        }
        self.tower.run(&mut h, &[tokens], true);
        let y = self.out.apply(&h);
        let (each, roles) = (4 + BODY, solve::roles());
        let from: Vec<usize> = roles.iter().map(|r| joint(r)).collect();
        let mut mo = Motion {
            fps: 30.0,
            roles,
            rest: solve::rest(),
            hip_height: 1.0,
            reach: None,
            root: Vec::new(),
            rotations: Vec::new(),
            contacts: Vec::new(),
            over: Vec::new(),
            near: Vec::new(),
            down: Vec::new(),
            feelings: Vec::new(),
        };
        for f in 0..frames {
            let v =
                |i: usize| self.frame.real(i, if i < ROOT { way[f * ROOT + i] } else { y[f * each + 4 + i - ROOT] });
            mo.root.push([v(0), v(1), v(2)]);
            mo.rotations.push(
                from.iter()
                    .map(|j| {
                        let c = |k: usize| {
                            Vec3::new(v(TURNS + j * 6 + k), v(TURNS + j * 6 + k + 1), v(TURNS + j * 6 + k + 2))
                        };
                        let a = c(0).normalize_or(Vec3::X);
                        let z = a.cross(c(3)).normalize_or(Vec3::Z);
                        Quat::from_mat3(&Mat3::from_cols(a, z.cross(a), z)).normalize().to_array()
                    })
                    .collect(),
            );
            mo.contacts.push([v(FEET) > 0.5 || v(FEET + 1) > 0.5, v(FEET + 2) > 0.5 || v(FEET + 3) > 0.5]);
        }
        mo
    }
}

/// For every step: its number for the network, how much of the motion is there, and how much will be after it.
fn calm(steps: usize) -> Vec<(usize, f32, f32)> {
    let bar = |t: f64| ((t + 0.008) / 1.008 * std::f64::consts::FRAC_PI_2).cos().powi(2);
    let mut left = 1.0f64;
    let base: Vec<f64> = (0..STEPS)
        .map(|i| {
            left *= 1.0 - (1.0 - bar((i + 1) as f64 / STEPS as f64) / bar(i as f64 / STEPS as f64)).min(0.999);
            left
        })
        .collect();
    let stride = (STEPS - 1) as f64 / (steps.max(2) - 1) as f64;
    let at: Vec<usize> = (0..steps).map(|i| ((i as f64 * stride).round() as usize).min(STEPS - 1)).collect();
    (0..steps).map(|i| (at[i], base[at[i]] as f32, if i == 0 { 1.0 } else { base[at[i - 1]] as f32 })).collect()
}

/// Noise that is the same for the same seed on every computer.
pub fn noise(seed: u64, take: usize, window: usize, n: usize) -> Vec<f32> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ ((take as u64) << 32 | window as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let mut next = move || {
        s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (s ^ (s >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| {
            let (a, b) = (1.0 - next(), next());
            ((-2.0 * a.ln()).sqrt() * (b * std::f64::consts::TAU).cos()) as f32
        })
        .collect()
}

/// Takes the weights as NVIDIA gives them and writes them in the form this program reads at once: half the size, ordered for the processor.
pub fn pack(from: &Path, to: &Path) -> Result<(), String> {
    let mut parts = Vec::new();
    for name in ["denoiser", "tokenizer"] {
        let path = from.join(format!("{name}.safetensors"));
        let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
        let b = std::fs::read(&path).map_err(|e| bad(&e))?;
        let n = b
            .get(..8)
            .map(|x| u64::from_le_bytes(x.try_into().unwrap()) as usize)
            .ok_or_else(|| bad(&"it is empty"))?;
        let list: serde_json::Map<String, serde_json::Value> = b
            .get(8..n.saturating_add(8))
            .and_then(|x| serde_json::from_slice(x).ok())
            .ok_or_else(|| bad(&"the list of the weights is broken"))?;
        let mut names: Vec<&String> = list
            .keys()
            .filter(|k| {
                *k != "__metadata__"
                    && !k.ends_with("embed_text.weight")
                    && !k.contains("pose_net.encoder")
                    && !k.contains("target_cond")
            })
            .collect();
        names.sort();
        for k in names {
            let v = &list[k];
            let whole = |v: &serde_json::Value| {
                v.as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect::<Vec<_>>())
                    .unwrap_or_default()
            };
            let (shape, at) = (whole(&v["shape"]), whole(&v["data_offsets"]));
            let raw = (at.len() == 2 && v["dtype"] == "F32")
                .then(|| b.get(8 + n + at[0]..8 + n + at[1]))
                .flatten()
                .ok_or_else(|| bad(&format!("'{k}' is broken")))?;
            let x: Vec<f32> = raw.as_chunks().0.iter().map(|x| f32::from_le_bytes(*x)).collect();
            if x.len() != shape.iter().product::<usize>() || shape.is_empty() {
                return Err(bad(&format!("'{k}' has a wrong size")));
            }
            if shape.len() == 2 && !k.contains("embedding") {
                parts.push((k.clone(), shape[1], shape[0], Part::Half(panels(&x, shape[1], shape[0]))));
            } else {
                parts.push((k.clone(), x.len(), 1, Part::Full(x)));
            }
        }
    }
    for (name, folder) in [("motion", "motion"), ("post_quantization", "post_quantization")] {
        for what in ["mean", "std"] {
            let v = numbers(&from.join("stats").join(folder).join(format!("{what}.npy")))?;
            parts.push((format!("{name}.{what}"), v.len(), 1, Part::Full(v)));
        }
    }
    Store::write(to, parts).map_err(|e| format!("{}: {e}", to.display()))
}

/// A row of numbers as numpy keeps it.
fn numbers(path: &Path) -> Result<Vec<f32>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let b = std::fs::read(path).map_err(|e| bad(&e))?;
    if b.len() < 10 || &b[..6] != b"\x93NUMPY" {
        return Err(bad(&"not a numpy file"));
    }
    let n = 10 + u16::from_le_bytes([b[8], b[9]]) as usize;
    let head = b.get(10..n).map(String::from_utf8_lossy).ok_or_else(|| bad(&"it is cut short"))?;
    if head.contains("'<f8'") {
        Ok(b[n..].as_chunks().0.iter().map(|x| f64::from_le_bytes(*x) as f32).collect())
    } else if head.contains("'<f4'") {
        Ok(b[n..].as_chunks().0.iter().map(|x| f32::from_le_bytes(*x)).collect())
    } else {
        Err(bad(&"unknown numbers"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_noise_and_repeats() {
        let a = noise(7, 1, 0, 20000);
        let mean = a.iter().sum::<f32>() / a.len() as f32;
        let wide = a.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / a.len() as f32;
        assert!(mean.abs() < 0.03 && (wide - 1.0).abs() < 0.04 && a.iter().all(|x| x.is_finite()));
        assert_eq!(a[..50], noise(7, 1, 0, 50)[..]);
        assert_ne!(a[..50], noise(7, 2, 0, 50)[..]);
    }

    #[test]
    fn the_noise_goes_step_by_step() {
        for n in [1, 4, 10] {
            let s = calm(n);
            assert!(
                s.len() == n
                    && s[0].2 == 1.0
                    && s.windows(2).all(|w| w[1].0 > w[0].0 && w[1].1 < w[0].1 && w[1].2 == w[0].1)
            );
        }
        assert_eq!(calm(10)[9].0, 9);
    }

    /// Against the original, number by number: `UNTPOSE_TRUTH` is a folder made with it, `UNTPOSE_MIND` the packed weights.
    #[test]
    #[ignore = "needs the weights and a recorded run of the original"]
    fn thinks_like_the_original() {
        let (truth, mind) =
            (std::path::PathBuf::from(std::env::var("UNTPOSE_TRUTH").unwrap()), std::env::var("UNTPOSE_MIND").unwrap());
        let read =
            |n: &str| -> serde_json::Value { serde_json::from_slice(&std::fs::read(truth.join(n)).unwrap()).unwrap() };
        let (job, answer) = (read("job.json"), read("answer.json"));
        let of = |v: &serde_json::Value| -> Vec<f32> {
            v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect()
        };
        let keys: Vec<Solved> = job["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| {
                let mut s = solve::solve(&solve::Key::default(), None);
                s.root = Vec3::from_slice(&of(&k["root"]));
                for (q, v) in s.world.iter_mut().zip(k["rotations"].as_array().unwrap()) {
                    *q = Quat::from_slice(&of(v));
                }
                s.points = ["hips", "hand.l", "hand.r", "foot.l", "foot.r"]
                    .into_iter()
                    .filter(|p| k["points"].as_array().unwrap().iter().any(|x| x == p))
                    .collect();
                s
            })
            .collect();
        let at: Vec<usize> =
            job["keys"].as_array().unwrap().iter().map(|k| k["frame"].as_u64().unwrap() as usize).collect();
        let (frames, whole) = (job["frames"].as_u64().unwrap() as usize, job["keys"][0]["whole"] == true);
        let t = std::time::Instant::now();
        let m = Mind::load(Path::new(&mind)).unwrap();
        println!("loaded in {:?}", t.elapsed());
        let s = m.seen(&keys, &at, frames, whole);
        let far = |a: &[f32], b: &[f32]| {
            assert_eq!(a.len(), b.len());
            a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
        };
        println!("keys differ by {}", far(&s.what, &numbers(&truth.join("observed.npy")).unwrap()));
        assert!(s.known.iter().zip(numbers(&truth.join("mask.npy")).unwrap()).all(|(a, b)| *a == (b > 0.5)));
        let first = numbers(&truth.join("noise0.npy")).unwrap();
        let face = keys[0].world[0] * Vec3::Z;
        let clean = m.clean(std::slice::from_ref(&first), 0, &[&s], STEPS - 1, face.x.atan2(face.z));
        // The original thinks of three at once; with the keys is the second.
        let all = numbers(&truth.join("denoised.npy")).unwrap();
        let line = all.len() / 3;
        println!("first thought differs by {}", far(&clean[0], &all[line..line + WINDOW * TOKEN]));
        let give = |_: usize, w: usize, _: usize| numbers(&truth.join(format!("noise{w}.npy"))).unwrap();
        let t = std::time::Instant::now();
        let mo = &m.invent(&keys, &at, frames, whole, 1, Will { steps: STEPS, follow: 1.5 }, &give)[0];
        println!("thought in {:?}", t.elapsed());
        let (mut root, mut turn) = (0.0f32, 0.0f32);
        for f in 0..frames {
            root = root.max(Vec3::from(mo.root[f]).distance(Vec3::from_slice(&of(&answer["takes"][0]["root"][f]))));
            for (j, q) in mo.rotations[f].iter().enumerate() {
                turn = turn.max(
                    Quat::from_array(*q)
                        .angle_between(Quat::from_slice(&of(&answer["takes"][0]["rotations"][f][j])).normalize()),
                );
            }
        }
        println!("pelvis differs by {:.4} m, joints by {:.2} degrees", root, turn.to_degrees());
        let miss = |root: &dyn Fn(usize) -> Vec3| {
            at.iter().zip(&keys).map(|(f, k)| root(*f).distance(k.root)).fold(0.0, f32::max)
        };
        println!(
            "keys missed by {:.3} m, the original by {:.3}",
            miss(&|f| mo.root[f].into()),
            miss(&|f| Vec3::from_slice(&of(&answer["takes"][0]["root"][f])))
        );
        let t = std::time::Instant::now();
        m.invent(&keys, &at, frames, whole, 3, Will { steps: STEPS, follow: 1.0 }, &|i, w, n| noise(1, i, w, n));
        println!("three takes, plain: {:?}", t.elapsed());
        assert!(root < 0.02 && turn < 0.1);
    }

    #[test]
    #[ignore = "packs the weights named by UNTPOSE_RAW into UNTPOSE_MIND"]
    fn pack_weights() {
        pack(Path::new(&std::env::var("UNTPOSE_RAW").unwrap()), Path::new(&std::env::var("UNTPOSE_MIND").unwrap()))
            .unwrap();
    }
}

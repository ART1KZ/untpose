//! Pictures of a motion: where the camera stands, a frame, the worst places close up, one sheet that tells whether a motion is good.
use crate::{
    Res, check,
    model::{self, Model},
    render,
    rig::Rig,
};
use glam::Vec3;
use rayon::prelude::*;
use std::path::Path;

/// What the camera follows: the whole body, or one part of it close up. `height` is what it sees, in units of the model.
#[derive(Clone, Copy)]
pub struct Shot {
    pub yaw: f32,
    pub pitch: f32,
    pub at: Option<usize>,
    pub height: f32,
    pub middle: f32,
    pub aside: f32,
    pub w: usize,
    pub h: usize,
}

impl Shot {
    /// The whole body in every one of these poses, seen from this side, with whatever it raises, swings or holds.
    pub fn whole<'a>(
        m: &Model,
        r: &Rig,
        poses: impl Iterator<Item = &'a model::Pose>,
        yaw: f32,
        w: usize,
        h: usize,
    ) -> Shot {
        let poses: Vec<_> = poses.collect();
        let step = poses.len().div_ceil(40).max(1);
        let hips = r.roles["hips"];
        let (s, k) = (front(r) + yaw).to_radians().sin_cos();
        let start = [r.floor, r.floor, 0.0, 0.0f32];
        let grow = |a: [f32; 4], b: [f32; 4]| [a[0].min(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].max(b[3])];
        let [lo, hi, left, right] = poses
            .par_iter()
            .step_by(step)
            .map(|p| {
                let at = m.world(p);
                let c = at[hips].w_axis.truncate();
                let mut b = start;
                for (i, mesh) in m.meshes.iter().enumerate() {
                    for v in m.deform(mesh, i, p, &at).iter().step_by(1 + mesh.uv.len() / 2000) {
                        let x = (v.x - c.x) * k - (v.z - c.z) * s;
                        if (v.y - c.y).abs() < 4.0 * r.size && x.abs() < 4.0 * r.size {
                            b = grow(b, [v.y, v.y, x, x]);
                        }
                    }
                }
                b
            })
            .reduce(|| start, grow);
        let height = ((hi - lo) * 1.14).max((right - left) * h as f32 / w as f32 * 1.04).max(r.size * 0.5);
        Shot { yaw, pitch: 12.0, at: None, height, middle: (lo + hi) * 0.5, aside: (left + right) * 0.5, w, h }
    }
}

/// Which way the body faces, in degrees.
fn front(r: &Rig) -> f32 {
    r.forward.x.atan2(r.forward.z).to_degrees()
}

/// One pose as this camera sees it.
pub fn view(m: &Model, r: &Rig, p: &model::Pose, s: Shot) -> render::Canvas {
    let w = m.world(p);
    let c = w[r.roles["hips"]].w_axis;
    let (sin, cos) = (front(r) + s.yaw).to_radians().sin_cos();
    let center = match s.at {
        Some(b) => w[b].w_axis.truncate(),
        None => Vec3::new(c.x + cos * s.aside, s.middle, c.z - sin * s.aside),
    };
    render::draw(
        m,
        p,
        render::Camera {
            yaw: front(r) + s.yaw,
            pitch: s.pitch,
            center,
            height: s.height,
            floor: r.floor,
            tile: r.size * 0.15,
        },
        s.w,
        s.h,
    )
}

/// The worst places close up, each from two sides, with a ring around the spot and its number in the list.
pub fn worst(
    m: &Model,
    r: &Rig,
    c: &model::Clip,
    found: &[check::Problem],
    count: usize,
    span: f32,
    size: usize,
) -> Vec<render::Canvas> {
    found
        .par_iter()
        .take(count)
        .enumerate()
        .flat_map(|(i, x)| {
            let p = &c.frames[x.frame.min(c.frames.len() - 1)];
            let hip = m.world(p)[r.roles["hips"]].w_axis.truncate();
            let d = x.at - hip;
            let yaw = if Vec3::new(d.x, 0.0, d.z).length() < 0.04 * r.height {
                front(r)
            } else {
                d.x.atan2(d.z).to_degrees()
            };
            [-35.0f32, 35.0]
                .map(|a| {
                    let mut s = render::draw(
                        m,
                        p,
                        render::Camera {
                            yaw: yaw + a,
                            pitch: 8.0,
                            center: x.at,
                            height: r.height * span,
                            floor: r.floor,
                            tile: r.size * 0.15,
                        },
                        size,
                        size,
                    );
                    render::ring(&mut s, size as i32 / 2, size as i32 / 2, size as i32 / 12);
                    render::label(&mut s, &format!("{} {:.2}s", i + 1, x.frame as f32 / c.fps), true);
                    s
                })
                .into_par_iter()
        })
        .collect()
}

/// One picture that tells whether a motion is good: its frames, the keys from the front, the worst places.
pub fn overview(m: &Model, r: &Rig, c: &model::Clip, keys: &[f32], found: &[check::Problem], out: &Path) -> Res<()> {
    let last = c.frames.len() - 1;
    let marks: Vec<usize> = keys.iter().map(|t| (((t - keys[0]) * c.fps).round() as usize).min(last)).collect();
    // Frames at even steps, but a key is shown exactly.
    let n = c.frames.len().min(18);
    let mut frames: Vec<usize> = (0..n).map(|i| i * last / (n - 1).max(1)).collect();
    for k in &marks {
        if let Some(f) = (0..n).min_by_key(|i| frames[*i].abs_diff(*k))
            && !marks.contains(&frames[f])
        {
            frames[f] = *k;
        }
    }
    frames.sort();
    let (side, face) =
        (Shot::whole(m, r, c.frames.iter(), 50.0, 260, 300), Shot::whole(m, r, c.frames.iter(), 0.0, 260, 300));
    let one = |f: &usize, shot: Shot| {
        let mut s = view(m, r, &c.frames[*f], shot);
        render::label(&mut s, &format!("{:.2}s", *f as f32 / c.fps), marks.contains(f));
        s
    };
    let mut shots: Vec<_> = frames.par_iter().map(|f| one(f, side)).collect();
    shots.resize_with(shots.len().next_multiple_of(6), || render::blank(260, 300));
    let k = marks.len();
    let some: Vec<usize> = if k <= 6 { marks.clone() } else { (0..6).map(|i| marks[i * (k - 1) / 5]).collect() };
    shots.par_extend(some.par_iter().map(|f| one(f, face)));
    shots.resize_with(shots.len().next_multiple_of(6), || render::blank(260, 300));
    shots.extend(worst(m, r, c, found, 3, 0.24, 260).into_iter().map(|s| render::pad(s, 300)));
    render::save(&render::sheet(&shots, 6), out)
}

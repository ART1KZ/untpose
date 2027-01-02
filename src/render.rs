//! Fast preview on the processor: no window and no graphics card needed.
use crate::model::{Model, Pose};
use glam::{Vec2, Vec3};
use rayon::prelude::*;

#[derive(Clone, Copy)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub center: Vec3,
    pub height: f32,
    pub floor: f32,
    /// Width of a floor tile, a quarter of a metre on a grown person.
    pub tile: f32,
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
}

struct Tri {
    p: [Vec3; 3],
    uv: [Vec2; 3],
    light: [f32; 3],
    mesh: usize,
    /// Of something in the room: it does not hide the body behind it.
    room: bool,
    paint: Option<[f32; 3]>,
}

/// Every point of a picture is seen this many times across and down, so that edges are smooth.
const FINE: usize = 2;

/// Orthographic view. `yaw` 0 looks at the face of a model that faces +Z, 90 looks at its left side.
pub fn draw(model: &Model, pose: &Pose, cam: Camera, w: usize, h: usize) -> Canvas {
    let big = sharp(model, pose, cam, w * FINE, h * FINE);
    let mut rgb = vec![0u8; w * h * 3];
    rgb.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            for c in 0..3 {
                let sum: u32 = (0..FINE)
                    .flat_map(|j| (0..FINE).map(move |i| (i, j)))
                    .map(|(i, j)| u32::from(big.rgb[((y * FINE + j) * w * FINE + x * FINE + i) * 3 + c]))
                    .sum();
                row[x * 3 + c] = (sum / (FINE * FINE) as u32) as u8;
            }
        }
    });
    Canvas { w, h, rgb }
}

fn sharp(model: &Model, pose: &Pose, cam: Camera, w: usize, h: usize) -> Canvas {
    let world = model.world(pose);
    let (sy, cy) = cam.yaw.to_radians().sin_cos();
    let (sp, cp) = cam.pitch.to_radians().sin_cos();
    let right = Vec3::new(cy, 0.0, -sy);
    let back = Vec3::new(sy * cp, sp, cy * cp);
    let up = back.cross(right);
    let scale = h as f32 / cam.height;
    let to_screen = |p: Vec3| {
        let d = p - cam.center;
        Vec3::new(w as f32 * 0.5 + d.dot(right) * scale, h as f32 * 0.5 - d.dot(up) * scale, d.dot(back))
    };
    let sun = (back * 0.55 + up * 0.75 - right * 0.4).normalize();
    let tris: Vec<Tri> = model
        .meshes
        .par_iter()
        .enumerate()
        .flat_map_iter(|(i, mesh)| {
            let v = model.deform(mesh, i, pose, &world);
            let s: Vec<Vec3> = v.iter().map(|p| to_screen(*p)).collect();
            let room = model.room.iter().any(|b| b.node == mesh.node);
            // A surface is round although it is made of flat pieces: every corner takes the middle of the pieces around it, unless there is a real edge.
            let same = mesh.same();
            let mut round = vec![Vec3::ZERO; v.len()];
            for t in &mesh.tris {
                let [a, b, c] = t.map(|k| k as usize);
                let n = (v[b] - v[a]).cross(v[c] - v[a]);
                for k in [a, b, c] {
                    round[same[k] as usize] += n;
                }
            }
            mesh.tris
                .iter()
                .enumerate()
                .map(move |(n, t)| {
                    let [a, b, c] = t.map(|k| k as usize);
                    let flat = (v[b] - v[a]).cross(v[c] - v[a]).normalize_or_zero();
                    let to = if flat.dot(back) < 0.0 { -1.0 } else { 1.0 };
                    let light = [a, b, c].map(|k| {
                        let n = round[same[k] as usize].normalize_or(flat);
                        let lit = (if n.dot(flat) > 0.35 { n } else { flat } * to).dot(sun);
                        if mesh.flat { lit } else { 0.62 + 0.38 * lit.max(0.0) }
                    });
                    Tri {
                        p: [s[a], s[b], s[c]],
                        uv: [mesh.uv[a], mesh.uv[b], mesh.uv[c]],
                        light,
                        mesh: i,
                        room,
                        paint: mesh.paint.get(n).copied(),
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect();

    const BAND: usize = 24;
    let tile = cam.tile;
    // The ground is a plane, not a line: a foot further away stands higher in the picture, and only its shadow tells that it stands.
    let slope = back.y.max(0.02);
    let near: Vec<(f32, f32, f32)> = shadows(model, &world, pose, cam.floor, tile);
    let mut rgb = vec![0u8; w * h * 3];
    rgb.par_chunks_mut(w * 3 * BAND).enumerate().for_each(|(b, out)| {
        let y0 = b * BAND;
        let rows = out.len() / (w * 3);
        for y in 0..rows {
            let v = (h as f32 * 0.5 - (y0 + y) as f32 - 0.5) / scale;
            for (x, px) in out[y * w * 3..(y + 1) * w * 3].as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let u = (x as f32 + 0.5 - w as f32 * 0.5) / scale;
                // Where the line of sight through this point meets the ground.
                let from = cam.center + right * u + up * v;
                let hit = from - back * ((from.y - cam.floor) / slope);
                let deep = (hit - cam.center).dot(back);
                let c: [f32; 3] = if deep < -tile * 14.0 {
                    [232.0, 233.0, 236.0]
                } else {
                    let even = ((hit.x / tile).floor() as i64 + (hit.z / tile).floor() as i64) & 1 == 0;
                    let c = if even { [211.0, 211.0, 215.0] } else { [194.0, 195.0, 201.0] };
                    let dark = near
                        .iter()
                        .map(|(sx, sz, high)| {
                            let d = ((hit.x - sx).powi(2) + (hit.z - sz).powi(2)).sqrt() / (tile * 0.55);
                            (1.0 - d * d).max(0.0) * (1.0 - high / tile).clamp(0.0, 1.0)
                        })
                        .fold(0.0, f32::max);
                    c.map(|c| c * (1.0 - 0.45 * dark))
                };
                px.copy_from_slice(&c.map(|c| c as u8));
            }
        }
        let mut z = vec![f32::NEG_INFINITY; w * rows];
        // Which points show the body: what stands before it is only a veil over them.
        let mut own = vec![false; w * rows];
        for t in &tris {
            fill(model, t, out, &mut z, &mut own, w, y0, rows);
        }
    });
    Canvas { w, h, rgb }
}

/// A colour in linear light as it stands in a picture.
fn shown(c: [f32; 3]) -> [u8; 3] {
    c.map(|c| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8)
}

/// Where something comes near to the ground, and how high over it: every spot throws a soft shadow that fades with the height.
fn shadows(model: &Model, world: &[glam::Mat4], pose: &Pose, floor: f32, tile: f32) -> Vec<(f32, f32, f32)> {
    let mut cells: std::collections::HashMap<(i32, i32), (f32, f32, f32)> = Default::default();
    for (i, mesh) in model.meshes.iter().enumerate() {
        for p in model.deform(mesh, i, pose, world) {
            let high = p.y - floor;
            if high > tile {
                continue;
            }
            let e = cells
                .entry(((p.x / tile * 4.0).floor() as i32, (p.z / tile * 4.0).floor() as i32))
                .or_insert((p.x, p.z, high));
            if high < e.2 {
                *e = (p.x, p.z, high);
            }
        }
    }
    let mut v: Vec<_> = cells.into_values().collect();
    v.sort_by(|a, b| a.2.total_cmp(&b.2));
    v.truncate(60);
    v
}

fn fill(model: &Model, t: &Tri, out: &mut [u8], z: &mut [f32], own: &mut [bool], w: usize, y0: usize, rows: usize) {
    let [a, b, c] = t.p;
    let ymin = a.y.min(b.y).min(c.y).floor().max(y0 as f32);
    let ymax = a.y.max(b.y).max(c.y).ceil().min((y0 + rows) as f32 - 1.0);
    if ymin > ymax {
        return;
    }
    let xmin = a.x.min(b.x).min(c.x).floor().max(0.0);
    let xmax = a.x.max(b.x).max(c.x).ceil().min(w as f32 - 1.0);
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if xmin > xmax || area.abs() < 1e-6 {
        return;
    }
    let mesh = &model.meshes[t.mesh];
    let tex = mesh.texture.and_then(|i| model.textures.get(i));
    for y in ymin as usize..=ymax as usize {
        for x in xmin as usize..=xmax as usize {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let u = ((b.x - px) * (c.y - py) - (b.y - py) * (c.x - px)) / area;
            let v = ((c.x - px) * (a.y - py) - (c.y - py) * (a.x - px)) / area;
            let q = 1.0 - u - v;
            if u < 0.0 || v < 0.0 || q < 0.0 {
                continue;
            }
            let depth = a.z * u + b.z * v + c.z * q;
            let k = (y - y0) * w + x;
            if depth <= z[k] {
                continue;
            }
            let base = match tex {
                Some(tx) => {
                    let st = t.uv[0] * u + t.uv[1] * v + t.uv[2] * q;
                    let i = (st.x.rem_euclid(1.0) * tx.w as f32) as usize;
                    let j = (st.y.rem_euclid(1.0) * tx.h as f32) as usize;
                    let [r, g, b, a] = tx.px[j.min(tx.h - 1) * tx.w + i.min(tx.w - 1)];
                    if (a as f32) < mesh.cut * 255.0 {
                        continue;
                    }
                    // The colour of the material lies over its picture; paint covers both and leaves the holes.
                    let mut k = 0;
                    t.paint.map_or_else(
                        || {
                            [r, g, b].map(|x| {
                                let by = mesh.color[k].clamp(0.0, 1.0);
                                k += 1;
                                if by > 0.999 { x } else { (f32::from(x) * by.powf(1.0 / 2.2)) as u8 }
                            })
                        },
                        shown,
                    )
                }
                None if mesh.cut > 1.0 => continue,
                None => shown(t.paint.unwrap_or(mesh.color)),
            };
            let light = t.light[0] * u + t.light[1] * v + t.light[2] * q;
            // Two tones with a narrow edge between them.
            let light = if mesh.flat {
                let e = ((light - 0.02) / 0.1).clamp(0.0, 1.0);
                0.8 + 0.2 * e * e * (3.0 - 2.0 * e)
            } else {
                light
            };
            if t.room && own[k] {
                // Once is enough, however many sides lie one behind the other.
                own[k] = false;
                z[k] = f32::MAX;
                for (o, c) in out[k * 3..k * 3 + 3].iter_mut().zip(base) {
                    *o = (f32::from(*o) * 0.7 + f32::from(c) * light * 0.3) as u8;
                }
                continue;
            }
            z[k] = depth;
            own[k] = !t.room;
            for (o, c) in out[k * 3..k * 3 + 3].iter_mut().zip(base) {
                *o = (c as f32 * light) as u8;
            }
        }
    }
}

/// A thin red ring around a spot worth looking at.
pub fn ring(c: &mut Canvas, x: i32, y: i32, r: i32) {
    for a in 0..720 {
        let (s, k) = (a as f32 * 0.5).to_radians().sin_cos();
        for q in [r as f32, r as f32 + 1.0] {
            let (px, py) = (x + (k * q) as i32, y + (s * q) as i32);
            if (0..c.w as i32).contains(&px) && (0..c.h as i32).contains(&py) {
                let i = (py as usize * c.w + px as usize) * 3;
                c.rgb[i..i + 3].copy_from_slice(&[230, 30, 40]);
            }
        }
    }
}

pub fn blank(w: usize, h: usize) -> Canvas {
    Canvas { w, h, rgb: vec![255; w * h * 3] }
}

/// Digits and a few signs, three by five points each, one row in three bits.
const GLYPHS: [(char, [u8; 5]); 13] = [
    ('0', [7, 5, 5, 5, 7]),
    ('1', [2, 6, 2, 2, 7]),
    ('2', [7, 1, 7, 4, 7]),
    ('3', [7, 1, 3, 1, 7]),
    ('4', [5, 5, 7, 1, 1]),
    ('5', [7, 4, 7, 1, 7]),
    ('6', [7, 4, 7, 5, 7]),
    ('7', [7, 1, 2, 2, 2]),
    ('8', [7, 5, 7, 5, 7]),
    ('9', [7, 5, 7, 1, 7]),
    ('.', [0, 0, 0, 0, 2]),
    ('s', [0, 3, 6, 3, 6]),
    ('-', [0, 0, 7, 0, 0]),
];

/// A short word in the upper left corner; a strong one is red.
pub fn label(c: &mut Canvas, text: &str, strong: bool) {
    let k = (c.h / 110).max(1);
    let ink = if strong { [215, 25, 35] } else { [70, 70, 78] };
    for (i, ch) in text.chars().enumerate() {
        let Some((_, rows)) = GLYPHS.iter().find(|g| g.0 == ch) else { continue };
        for (y, row) in rows.iter().enumerate() {
            for x in 0..3 {
                if row >> (2 - x) & 1 == 1 {
                    for dy in 0..k {
                        for dx in 0..k {
                            let (px, py) = ((2 + i * 4 + x) * k + dx, (2 + y) * k + dy);
                            if px < c.w && py < c.h {
                                let o = (py * c.w + px) * 3;
                                c.rgb[o..o + 3].copy_from_slice(&ink);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The same picture on a taller sheet.
pub fn pad(mut c: Canvas, h: usize) -> Canvas {
    c.rgb.resize(c.w * h * 3, 255);
    c.h = h;
    c
}

/// Puts equal pictures side by side, `cols` in a row.
pub fn sheet(shots: &[Canvas], cols: usize) -> Canvas {
    let (w, h) = (shots[0].w, shots[0].h);
    let rows = shots.len().div_ceil(cols);
    let mut rgb = vec![255u8; w * cols * h * rows * 3];
    for (i, s) in shots.iter().enumerate() {
        let (cx, cy) = (i % cols * w, i / cols * h);
        for y in 0..h {
            let to = ((cy + y) * w * cols + cx) * 3;
            rgb[to..to + w * 3].copy_from_slice(&s.rgb[y * w * 3..(y + 1) * w * 3]);
        }
    }
    Canvas { w: w * cols, h: h * rows, rgb }
}

pub fn save(c: &Canvas, path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut out = std::io::Cursor::new(Vec::new());
    let png = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
    image::write_buffer_with_format(
        &mut out,
        &c.rgb,
        c.w as u32,
        c.h as u32,
        image::ColorType::Rgb8,
        if png { image::ImageFormat::Png } else { image::ImageFormat::Jpeg },
    )?;
    crate::files::put(path, &out.into_inner())
}

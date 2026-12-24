mod export;
mod fill;
mod model;
mod motion;
mod render;
mod rig;
mod solve;
use glam::Vec3;
use rayon::prelude::*;
use std::{path::Path, time::Instant};

const HELP: &str = "livebone <command>
  look  <model.glb> [out.png]                       four views of the rest pose
  rig   <model.glb>                                 what every bone is for
  pose  <model.glb> <keys.json> <out.glb>           whole poses from a few hints, one frame per key
  move  <model.glb> <keys.json> <out.glb> [--brain 127.0.0.1:8791] [--seed 1] [--steps 12] [--follow 4]
                                                    a full motion through the keys
  apply <model.glb> <motion.json> <out.glb>         put a motion on this model
  sheet <model.glb> <out.jpg> [clip] [yaw] [count]  frames of a clip side by side
  film  <model.glb> <out.gif> [clip] [yaw]          the clip as a moving picture";
type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() {
    if let Err(e) = run() { eprintln!("error: {e}"); std::process::exit(1); }
}

fn view(m: &model::Model, r: &rig::Rig, p: &model::Pose, yaw: f32, w: usize, h: usize) -> render::Canvas {
    let front = r.forward.x.atan2(r.forward.z).to_degrees();
    let c = m.world(p)[r.roles["hips"]].w_axis;
    render::draw(m, p, render::Camera { yaw: front + yaw, pitch: 5.0, center: Vec3::new(c.x, r.height * 0.48, c.z), height: r.height * 1.25 }, w, h)
}

fn pick<'a>(m: &'a model::Model, name: Option<&String>) -> Res<&'a model::Clip> {
    let c = match name { None => m.clips.first(), Some(n) => m.clips.iter().find(|c| &c.name == n).or_else(|| n.parse::<usize>().ok().and_then(|i| m.clips.get(i))) };
    c.ok_or_else(|| format!("no such clip; this file has: {}", m.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")).into())
}

fn run() -> Res<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [cmd, file, rest @ ..] = a.as_slice() else { println!("{HELP}"); return Ok(()) };
    let t = Instant::now();
    let m = model::Model::load(Path::new(file))?;
    let r = rig::Rig::detect(&m)?;
    let yaw = |i: usize| rest.get(i).and_then(|y| y.parse().ok()).unwrap_or(60.0f32);
    match cmd.as_str() {
        "look" => {
            let shots: Vec<_> = [0.0, 45.0, 90.0, 180.0].iter().map(|&y| view(&m, &r, &m.rest(), y, 480, 560)).collect();
            let out = rest.first().map(String::as_str).unwrap_or("look.png");
            render::save(&render::sheet(&shots, 4), Path::new(out))?;
            println!("{out}: front, 45, left side, back; {} clips; {} ms", m.clips.len(), t.elapsed().as_millis());
        }
        "rig" => {
            println!("{}: height {:.2} m, pelvis at {:.2} m, faces {:?}, {} legs", r.kind, r.height, r.hip_height, r.forward.to_array().map(|x| x.round()), r.legs.len());
            for (role, i) in &r.roles { println!("  {role:<12} {}", m.nodes[*i].name); }
            println!("  followers    {}", r.loose.iter().map(|i| m.nodes[*i].name.as_str()).collect::<Vec<_>>().join(" "));
        }
        "apply" => {
            let [mo, out, ..] = rest else { return Err("apply needs <motion.json> <out.glb>".into()) };
            let motion: motion::Motion = serde_json::from_slice(&std::fs::read(mo)?)?;
            let name = Path::new(mo).file_stem().and_then(|s| s.to_str()).unwrap_or("motion").to_owned();
            let clip = motion::apply(&m, &r, &motion, &name);
            let missing: Vec<_> = motion.roles.iter().filter(|x| r.get(x).is_none()).cloned().collect();
            export::save(Path::new(file), Path::new(out), &m, std::slice::from_ref(&clip))?;
            println!("{out}: '{}' {} frames at {} fps, {} ms{}", clip.name, clip.frames.len(), clip.fps, t.elapsed().as_millis(),
                if missing.is_empty() { String::new() } else { format!("; this rig has no {}", missing.join(", ")) });
        }
        "pose" => {
            let [keys, out, ..] = rest else { return Err("pose needs <keys.json> <out.glb>".into()) };
            let keys: Vec<solve::Key> = serde_json::from_slice(&std::fs::read(keys)?)?;
            let t1 = Instant::now();
            let solved = fill::solve_keys(&keys);
            let spent = t1.elapsed();
            for (k, s) in keys.iter().zip(&solved) {
                if !s.misses.is_empty() { println!("  t={}: cannot reach {}", k.t, s.misses.iter().map(|(r, e)| format!("{r} by {:.0} cm", e * 100.0)).collect::<Vec<_>>().join(", ")); }
            }
            let mo = motion::Motion { fps: 1.0, roles: solve::roles(), rest: solve::rest(), hip_height: 1.0,
                root: solved.iter().map(|s| s.root.to_array()).collect(), rotations: solved.iter().map(|s| s.world.iter().map(|q| q.to_array()).collect()).collect(), contacts: Vec::new() };
            let clip = motion::apply(&m, &r, &mo, "keys");
            export::save(Path::new(file), Path::new(out), &m, &[clip])?;
            println!("{out}: {} poses solved in {} ms", keys.len(), spent.as_millis());
        }
        "move" => {
            let [keys, out, ..] = rest else { return Err("move needs <keys.json> <out.glb>".into()) };
            let opt = |n: &str| rest.iter().position(|a| a == n).and_then(|i| rest.get(i + 1));
            let keys: Vec<solve::Key> = serde_json::from_slice(&std::fs::read(keys)?)?;
            let poses = fill::solve_keys(&keys);
            for (k, s) in keys.iter().zip(&poses) {
                if !s.misses.is_empty() { println!("  t={}: cannot reach {}", k.t, s.misses.iter().map(|(r, e)| format!("{r} by {:.0} cm", e * 100.0)).collect::<Vec<_>>().join(", ")); }
            }
            let o = fill::Options { seed: opt("--seed").and_then(|x| x.parse().ok()).unwrap_or(1), steps: opt("--steps").and_then(|x| x.parse().ok()).unwrap_or(12),
                follow: opt("--follow").and_then(|x| x.parse().ok()).unwrap_or(4.0), brain: opt("--brain").cloned() };
            let (mo, note) = fill::fill(&keys, &poses, &o)?;
            let clip = motion::apply(&m, &r, &mo, "move");
            export::save(Path::new(file), Path::new(out), &m, std::slice::from_ref(&clip))?;
            println!("{out}: {:.2} s, {} frames; {note}; {} ms in all", clip.frames.len() as f32 / clip.fps, clip.frames.len(), t.elapsed().as_millis());
        }
        "sheet" => {
            let out = rest.first().ok_or("sheet needs <out.jpg>")?;
            let c = pick(&m, rest.get(1))?;
            let n = rest.get(3).and_then(|x| x.parse().ok()).unwrap_or(16usize).clamp(1, c.frames.len());
            let shots: Vec<_> = (0..n).into_par_iter().map(|i| view(&m, &r, &c.frames[i * (c.frames.len() - 1) / n.max(2).saturating_sub(1).max(1)], yaw(2), 250, 300)).collect();
            render::save(&render::sheet(&shots, 8), Path::new(out))?;
            println!("{out}: {n} of {} frames, {} ms", c.frames.len(), t.elapsed().as_millis());
        }
        "film" => {
            let out = rest.first().ok_or("film needs <out.gif>")?;
            let c = pick(&m, rest.get(1))?;
            let step = (c.fps / 30.0).round().max(1.0) as usize;
            let shots: Vec<_> = c.frames.par_iter().step_by(step).map(|p| view(&m, &r, p, yaw(2), 400, 480)).collect();
            let mut enc = image::codecs::gif::GifEncoder::new_with_speed(std::fs::File::create(out)?, 20);
            enc.set_repeat(image::codecs::gif::Repeat::Infinite)?;
            let delay = image::Delay::from_numer_denom_ms((1000.0 * step as f32 / c.fps) as u32, 1);
            for s in shots {
                let img = image::RgbImage::from_raw(s.w as u32, s.h as u32, s.rgb).ok_or("frame size")?;
                enc.encode_frame(image::Frame::from_parts(image::DynamicImage::ImageRgb8(img).to_rgba8(), 0, 0, delay))?;
            }
            println!("{out}: {} ms", t.elapsed().as_millis());
        }
        _ => return Err(format!("unknown command '{cmd}'\n{HELP}").into()),
    }
    Ok(())
}

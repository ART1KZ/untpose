mod model;
mod render;
use std::{path::Path, time::Instant};

fn main() {
    if let Err(e) = run() { eprintln!("error: {e}"); std::process::exit(1); }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [cmd, file, rest @ ..] = a.as_slice() else { return Err("usage: livebone look <model.glb> [out.png]".into()) };
    if cmd != "look" { return Err(format!("unknown command '{cmd}', known: look").into()); }
    let t = Instant::now();
    let m = model::Model::load(Path::new(file))?;
    let loaded = t.elapsed();
    let pose = m.rest();
    let t = Instant::now();
    let shots: Vec<_> = [0.0, 60.0, 90.0, 180.0].iter().map(|&yaw| {
        render::draw(&m, &pose, render::Camera { yaw, pitch: 5.0, center: glam::Vec3::new(0.0, 0.85, 0.0), height: 1.9 }, 480, 560)
    }).collect();
    let drawn = t.elapsed();
    let out = rest.first().map(String::as_str).unwrap_or("look.png");
    render::save(&render::sheet(&shots, 4), Path::new(out))?;
    println!("{} bones, {} meshes, {} clips; loaded in {} ms, 4 views in {} ms -> {out}",
        m.is_bone.iter().filter(|b| **b).count(), m.meshes.len(), m.clips.len(), loaded.as_millis(), drawn.as_millis());
    Ok(())
}

//! A clip somebody already has: what is wrong with it, and the same clip clean.
use super::{Job, pick, report};
use crate::{
    Res, arms, camera, check, cloth, export, feet, field, limb, make, model, motion, near, render, rig, soft, solve,
    style, touch, whole,
};
use rayon::prelude::*;
use std::path::Path;

/// Everything a viewer may see is named, clip by clip.
pub fn check(Job { a, m, r, .. }: Job) -> Res<()> {
    let chosen: Vec<&model::Clip> = match a.text("clip") {
        Some(n) => vec![pick(&m, Some(n))?],
        None => {
            pick(&m, None)?;
            m.clips.iter().collect()
        }
    };
    let body = touch::Body::of(&m, &r);
    for (at, c) in chosen.iter().enumerate() {
        let mut h = check::run(&m, &r, c, &body);
        // A finished clip has no keys; taken as a recording it can have some.
        for p in &mut h {
            p.hint = p.hint.replace("in the nearest key", "in a key there, with this clip as the recording");
        }
        if a.on("json") {
            say!("{}", serde_json::json!({"clip": c.name, "problems": h}));
        } else {
            say!("{} ({} frames): {} problems", c.name, c.frames.len(), h.len());
            report(&h, c.fps);
        }
        if let Some(out) = a.text("show") {
            let shots = camera::worst(&m, &r, c, &h, a.num("count", 8.0) as usize, a.num("span", 0.24), 330);
            if shots.is_empty() {
                if !a.on("json") {
                    say!("  nothing to show, so no picture was written");
                }
                continue;
            }
            // Every clip has a picture of its own.
            let out = Path::new(out);
            let to = if chosen.len() == 1 {
                out.to_owned()
            } else {
                out.with_file_name(format!(
                    "{}-{at}-{}.{}",
                    out.file_stem().unwrap_or_default().to_string_lossy(),
                    c.name.chars().take(40).map(|x| if x.is_alphanumeric() { x } else { '_' }).collect::<String>(),
                    out.extension().unwrap_or("png".as_ref()).to_string_lossy()
                ))
            };
            render::save(&render::sheet(&shots, 4.min(shots.len())), &to)?;
            if !a.on("json") {
                say!("{}: numbered as above, each from two sides", to.display());
            }
        }
    }
    Ok(())
}

/// Feet, joints, hair and what goes into the body are cleaned, and the clip stays the motion it was.
pub fn fix(Job { a, t, off, trace, m, r, .. }: Job) -> Res<()> {
    let model = Path::new(a.file(0));
    let out = a.file(1);
    let c = pick(&m, a.text("clip"))?;
    let body = touch::Body::of(&m, &r);
    let before = check::run(&m, &r, c, &body);
    let weight = |p: &[check::Problem]| p.iter().map(|p| p.weight()).sum::<f32>();
    let (shaking, was, before) = (before.iter().any(|p| p.what == "shakes"), weight(&before), before.len());
    let mut clip = c.clone();
    clip.origin.by = "fix".into();
    let looped = limb::is_loop(c);
    trace.step("load, check", &m, &r, Some(&clip));
    // A clip that runs in place is cleaned on the ground that moves under it, then put back. The ground is told by the feet as they were:
    // a run turns its ankles as fast as a glitch does, and softened feet stand for a frame or two less.
    let mut way = feet::treadmill(&m, &r, c);
    arms::unsnap(&r, &mut clip);
    if shaking {
        motion::settle(&m, &r, &mut clip);
    }
    // Rhythm before contacts: feet and flight are cleaned for the time that will be seen.
    if a.text("snap").is_some() {
        let whole = [0, clip.frames.len() - 1];
        if let Some((_, n)) =
            style::act(&m, &r, &mut clip, &mut [], &whole, &[None, Some(1.0)], &style::Style::even(a.num("snap", 0.0)))
        {
            say!("  {n}");
            way = feet::treadmill(&m, &r, &clip);
        } else {
            say!("  a clip of {} frames is too short for a rhythm", clip.frames.len());
        }
    }
    if let Some(shape) = a.text("hands") {
        let k = solve::Key { grip_l: Some(shape.clone()), grip_r: Some(shape.clone()), ..Default::default() };
        make::hands(&m, &r, &mut clip, &[k.clone(), solve::Key { t: 1e6, ..k }], false)?;
    }
    let fields = field::Fields::of(&m, &r, &body);
    trace.step("fields", &m, &r, None);
    if let Some(w) = &way {
        feet::walk_along(&m, &r, &mut clip, w, 1.0);
    }
    for n in if looped {
        whole::solve_loop(&m, &r, &mut clip, &body, &fields)
    } else {
        whole::solve_long(&m, &r, &mut clip, &body, &fields)
    } {
        say!("  {n}");
    }
    trace.step("whole", &m, &r, Some(&clip));
    if let Some(w) = &way {
        let far = w.iter().map(|v| v.length()).fold(0.0, f32::max) / r.metre;
        if a.on("travel") {
            say!("  this clip ran in place; now it travels {far:.2} m");
        } else {
            feet::walk_along(&m, &r, &mut clip, w, -1.0);
            say!(
                "  this clip runs in place, the ground under it moves {far:.2} m; --travel makes the body move instead"
            );
        }
    }
    if looped {
        limb::close_loop(&mut clip);
    }
    soft::settle(&m, &r, &mut clip, looped, if off.soft { 0.0 } else { 1.0 });
    cloth::dress(&m, &r, &mut clip, looped, &body, &fields, off);
    if looped {
        limb::close_loop(&mut clip);
    }
    trace.step("cloth", &m, &r, Some(&clip));
    let mut found = check::run(&m, &r, &clip, &body);
    // Cleaning is only worth it when it is cleaner.
    if weight(&found) > was && a.text("hands").is_none() && a.text("snap").is_none() {
        say!(
            "  cleaning made this clip worse ({:.1} against {was:.1}, less is better), so it is left as it was",
            weight(&found)
        );
        clip.frames.clone_from(&c.frames);
        found = check::run(&m, &r, &clip, &body);
    }
    // Clean is not the same as better: where it is another motion now is said too.
    else if a.text("snap").is_none() {
        let far = moved(&m, &r, c, &clip);
        say!(
            "  it changed {}; look at both there",
            if far.is_empty() { "nothing by more than 3 cm".to_owned() } else { far.join(", ") }
        );
        found.extend(near::astray(&m, &r, &clip, c, &|_, _| true).into_iter().filter(|p| p.what.starts_with("jerks")).map(|mut p| { p.what = "jerks where it did not before"; p.hint = "take the clip as the recording of a new motion and say where this hand should be: untpose guide, A CLIP YOU ALREADY HAVE".into(); p }));
    }
    export::save(model, Path::new(out), &m, std::slice::from_ref(&clip))?;
    say!(
        "{out}: {before} problems before, {} after, {} ms{}",
        found.len(),
        t.elapsed().as_millis(),
        if looped { "; kept as a loop" } else { "" }
    );
    report(&found, clip.fps);
    Ok(())
}

/// Where a cleaned clip is another motion than before, the largest difference first.
fn moved(m: &model::Model, r: &rig::Rig, was: &model::Clip, now: &model::Clip) -> Vec<String> {
    let world = |c: &model::Clip| -> Vec<limb::World> { c.frames.par_iter().map(|p| limb::World::of(m, p)).collect() };
    let (a, b) = (world(was), world(now));
    let mut all: Vec<(f32, usize, &str)> = [
        ("hips", "the pelvis"),
        ("head", "the head"),
        ("forearm.l", "the left elbow"),
        ("forearm.r", "the right elbow"),
        ("hand.l", "the left hand"),
        ("hand.r", "the right hand"),
        ("shin.l", "the left knee"),
        ("shin.r", "the right knee"),
        ("foot.l", "the left foot"),
        ("foot.r", "the right foot"),
    ]
    .iter()
    .filter_map(|(role, name)| {
        let bone = r.get(role)?;
        let (f, d) = a
            .iter()
            .zip(&b)
            .map(|(x, y)| x.at(bone).distance(y.at(bone)) * 100.0 / r.metre)
            .enumerate()
            .max_by(|x, y| x.1.total_cmp(&y.1))?;
        (d > 3.0).then_some((d, f, *name))
    })
    .collect();
    all.sort_by(|x, y| y.0.total_cmp(&x.0));
    all.iter().take(4).map(|(d, f, name)| format!("{name} by {d:.0} cm at {:.2} s", *f as f32 / now.fps)).collect()
}

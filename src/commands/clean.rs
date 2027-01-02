//! A clip somebody already has: what is wrong with it, and the same clip clean.
use super::{Call, Job, cut, pick, report};
use crate::{
    Res, arms, camera, check, cloth, export, feet, field, like, limb, make, model, motion, near, render, rig, room,
    script, soft, solve, style, touch, whole,
};
use rayon::prelude::*;
use std::path::Path;

/// Everything a viewer may see is named, clip by clip.
pub fn check(Job { a, mut m, mut r, begin, end, .. }: Job) -> Res<()> {
    let one = pick(&m, a.text("clip"))?;
    let chosen: Vec<usize> =
        (0..m.clips.len()).filter(|i| a.text("clip").is_none() || std::ptr::eq(&m.clips[*i], one)).collect();
    let main = m.clips.iter().position(|c| std::ptr::eq(c, one)).unwrap_or(0);
    let person = a.text("like").map(|p| script::recording(p)).transpose()?;
    let own = m.nodes.len();
    let mut body = touch::Body::of(&m, &r);
    for (at, i) in chosen.iter().enumerate() {
        // A bench of one clip is not there in the next one: who sits on it would fall, and who walks would go through it.
        let around = m.clips[*i].origin.room.clone();
        if !(m.room.is_empty() && around.is_empty()) {
            room::clear(&mut m, own);
            // The feet remember what they stood on.
            r = rig::Rig::detect(&m)?;
            room::recall(&mut m, around);
            body = touch::Body::of(&m, &r);
        }
        let mut c = m.clips[*i].clone();
        cut(&mut c, begin, end);
        let c = &c;
        // Only the clip somebody asks about was made of that recording; a file may have others.
        let asked = person.as_ref().filter(|_| *i == main);
        let like = asked.map(|w| like::compare(&m, &r, c, w)).transpose()?.flatten();
        let drags = like.as_ref().map(|x| x.dragged(c.fps, c.frames.len())).unwrap_or_default();
        let mut h = check::run_beside(&m, &r, c, &body, &drags);
        // A finished clip has no keys; taken as a recording it can have some.
        for p in &mut h {
            p.hint = p.hint.replace("in the nearest key", "in a key there, with this clip as the recording");
        }
        if a.on("json") {
            let mut told = serde_json::json!({"clip": c.name, "problems": h});
            if let Some(x) = &like {
                told["like"] = serde_json::to_value(x)?;
            }
            for (told, p) in told["problems"].as_array_mut().into_iter().flatten().zip(&h) {
                told["frame"] = (c.begin + p.frame).into();
                told["weight"] = p.weight().into();
            }
            say!("{told}");
        } else {
            say!("{} ({} frames): {} problems", c.name, c.frames.len(), h.len());
            report(&h, c);
            if let Some(x) = &like {
                x.tell();
            } else if asked.is_some() {
                say!(
                    "  the clip and the recording have less than a tenth of a second in common, too little to compare them"
                );
            }
        }
        if let Some(out) = a.text("show") {
            if a.on("paint") {
                body.paint(&mut m);
            }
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
    // A frame that is simply wrong is made anew before anything is weighed: that is right however the rest of the cleaning ends.
    let mut clip = c.clone();
    clip.origin.by = "fix".into();
    clip.starts_anew();
    let wrong = arms::mend(&m, &r, &mut clip);
    if !wrong.is_empty() {
        let at: Vec<String> = wrong.iter().take(6).map(|f| format!("{:.2} s", *f as f32 / c.fps)).collect();
        say!("  a joint was elsewhere for one frame at {}; it is made anew from the frames beside it", at.join(", "));
    }
    let c = &clip.clone();
    let looped = limb::is_loop(c);
    trace.step("load, check", &m, &r, Some(&clip));
    // A clip that runs in place is cleaned on the ground that moves under it, then put back. The ground is told by the feet as they were:
    // a run turns its ankles as fast as a glitch does, and softened feet stand for a frame or two less.
    let mut way = feet::treadmill(&m, &r, c);
    // The clip as it came, with nothing but what was asked for. A cleaning that loses goes back to this one: back to the file, it would take the request along.
    let mut plain = c.clone();
    let asks = ["snap", "hands"].iter().any(|x| a.text(x).is_some()) || (a.on("travel") && way.is_some());
    if asks {
        wanted(&a, &m, &r, &mut plain)?;
        if let Some(w) = way.as_ref().filter(|_| a.on("travel")) {
            feet::walk_along(&m, &r, &mut plain, w, 1.0);
        }
    }
    let now = (asks || !wrong.is_empty()).then(|| check::run(&m, &r, &plain, &body));
    let now = now.as_ref().unwrap_or(&before);
    let (shaking, was, sound) = (now.iter().any(|p| p.what == "shakes"), weight(now), now.is_empty());
    // Where nothing is wrong there is nothing to clean: whoever was recorded did keep the balance, however it looks from here.
    if !sound {
        arms::unsnap(&r, &mut clip);
    }
    if shaking {
        motion::settle(&m, &r, &mut clip);
    }
    // Rhythm before contacts: feet and flight are cleaned for the time that will be seen.
    match wanted(&a, &m, &r, &mut clip)? {
        Some(n) => {
            say!("  {n}");
            way = feet::treadmill(&m, &r, &clip);
        }
        None if a.text("snap").is_some() => say!("  a clip of {} frames is too short for a rhythm", clip.frames.len()),
        None => (),
    }
    let fields = field::Fields::of(&m, &r, &body);
    trace.step("fields", &m, &r, None);
    if let Some(w) = &way {
        feet::walk_along(&m, &r, &mut clip, w, 1.0);
    }
    for n in if sound {
        vec![]
    } else if looped {
        whole::solve_loop(&m, &r, &mut clip, &body, &fields)
    } else {
        whole::solve_long(&m, &r, &mut clip, &body, &fields)
    } {
        say!("  {n}");
    }
    trace.step("whole", &m, &r, Some(&clip));
    if let Some(w) = &way {
        let far = w.iter().map(|v| v.length()).fold(0.0, f32::max) / r.metre;
        // A loop is closed in place: where it travels, its end would be pulled back to its beginning.
        if looped || !a.on("travel") {
            feet::walk_along(&m, &r, &mut clip, w, -1.0);
        }
        if a.on("travel") {
            say!("  this clip ran in place; now it travels {far:.2} m");
        } else {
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
        if let Some(w) = way.as_ref().filter(|_| a.on("travel")) {
            feet::walk_along(&m, &r, &mut clip, w, 1.0);
        }
    }
    trace.step("cloth", &m, &r, Some(&clip));
    let mut found = check::run(&m, &r, &clip, &body);
    // Cleaning is only worth it when it is cleaner.
    if weight(&found) > was {
        say!(
            "  cleaning made this clip worse ({:.1} against {was:.1}, less is better), so {}",
            weight(&found),
            match (asks, wrong.is_empty()) {
                (true, _) => "nothing is changed but what you asked for",
                (_, false) => "nothing else is changed",
                _ => "it is left as it was",
            }
        );
        clip.frames.clone_from(&plain.frames);
        clip.origin.clone_from(&plain.origin);
        found = check::run(&m, &r, &clip, &body);
    }
    // Clean is not the same as better: where it is another motion now is said too.
    else if sound {
        let rest = if asks { "only what you asked for is changed" } else { "the body moves as it did" };
        say!("  nothing {}is wrong with this clip, so {rest}", if wrong.is_empty() { "" } else { "else " });
    } else if a.text("snap").is_none() {
        let far = moved(&m, &r, &plain, &clip);
        say!(
            "  it changed {}; look at both there",
            if far.is_empty() { "nothing by more than 3 cm".to_owned() } else { far.join(", ") }
        );
        found.extend(near::astray(&m, &r, &clip, &plain, &|_, _| true).into_iter().filter(|p| p.what.starts_with("jerks")).map(|mut p| { p.what = "jerks where it did not before"; p.hint = "take the clip as the recording of a new motion and say where this hand should be: untpose guide, A CLIP YOU ALREADY HAVE".into(); p }));
    }
    export::save(model, Path::new(out), &m, std::slice::from_ref(&clip))?;
    say!(
        "{out}: {} problems before, {} after, {} ms{}",
        before.len(),
        found.len(),
        t.elapsed().as_millis(),
        if !looped {
            ""
        } else if a.on("travel") && way.is_some() {
            "; every round goes on from where the last one ended"
        } else {
            "; kept as a loop"
        }
    );
    report(&found, &clip);
    Ok(())
}

/// What was asked for beside the cleaning goes into the clip: a rhythm and the shape of the hands. Says what the rhythm did.
fn wanted(a: &Call, m: &model::Model, r: &rig::Rig, clip: &mut model::Clip) -> Res<Option<String>> {
    let mut told = None;
    if a.text("snap").is_some() {
        let whole = [0, clip.frames.len() - 1];
        let even = style::Style::even(a.num("snap", 0.0));
        told = style::act(m, r, clip, &mut [], &whole, &[None, Some(1.0)], &even).map(|x| x.1);
    }
    if let Some(shape) = a.text("hands") {
        let k = solve::Key { grip_l: Some(shape.clone()), grip_r: Some(shape.clone()), ..Default::default() };
        make::hands(m, r, clip, &[k.clone(), solve::Key { t: 1e6, ..k }], false)?;
    }
    Ok(told)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gait, model::Model, rig::Rig};

    /// The first clip of a file before and after `fix` with these options.
    fn fixed(from: &Path, what: &str, options: &[&str]) -> (Rig, [Model; 2]) {
        let to = std::env::temp_dir().join(format!("untpose-fix-{what}-{}.glb", std::process::id()));
        let mut line = vec!["fix".to_owned(), from.display().to_string(), to.display().to_string()];
        line.extend(options.iter().map(|x| (*x).to_owned()));
        crate::commands::run(crate::cli::read(&line).unwrap(), std::time::Instant::now()).unwrap();
        let both = [from, &to].map(|f| Model::open(f, false).unwrap());
        let _ = std::fs::remove_file(to);
        (Rig::detect(&both[0]).unwrap(), both)
    }

    /// A push off a wall is one key, one moment: after a cut and after another rhythm `check` has to know where it went, or it takes the jump for a fall.
    #[test]
    fn a_push_off_a_wall_goes_where_the_clip_goes() {
        let file = |x: &str| std::env::temp_dir().join(format!("untpose-push-{}-{x}", std::process::id()));
        let (body, keys, clip) = (file("body.glb"), file("keys.json"), file("clip.glb"));
        crate::demo::write("person", &body).unwrap();
        std::fs::write(&keys, r#"{"keys":[{"t":0,"hips":[0,0.98,0],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":1.5,"hips":[0,0.98,0],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":1.9,"hips":[0,0.75,0],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":2.0,"hips":[0,1.02,0],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":2.17,"hips":[0,1.6,0],"foot.l":{"at":[0.4,0.1],"up":0.9,"side":90}},{"t":2.37,"hips":[-0.3,0.9,0],"foot.l":{"at":[-0.2,0]},"foot.r":{"at":[-0.4,0]}},{"t":2.9,"hips":[-0.3,0.98,0],"foot.l":{"at":[-0.2,0]},"foot.r":{"at":[-0.4,0]}}]}"#).unwrap();
        let line = ["move", body.to_str().unwrap(), keys.to_str().unwrap(), clip.to_str().unwrap()].map(str::to_owned);
        crate::commands::run(crate::cli::read(&line).unwrap(), std::time::Instant::now()).unwrap();
        for options in [&["--from", "1"], &["--from", "1.2"], &["--from", "1.5"], &["--snap", "0.8"]] {
            let (r, [_, now]) = fixed(&clip, &format!("push{}{}", &options[0][2..], options[1]), options);
            let told = check::run(&now, &r, &now.clips[0], &touch::Body::of(&now, &r));
            assert!(!told.iter().any(|p| p.what == "falls"), "{options:?}: {:?}", now.clips[0].origin.carried);
        }
        // The push is behind the cut and stays there, or the last frame would say that a wall carries the body.
        let (_, [_, now]) = fixed(&clip, "push-behind", &["--to", "2", "--snap", "0.8"]);
        assert!(now.clips[0].origin.carried.iter().all(|x| x[0] > 2.1), "{:?}", now.clips[0].origin.carried);
        for x in [body, keys, clip] {
            let _ = std::fs::remove_file(x);
        }
    }

    /// The end of a loop was pulled back to its beginning, and the way with it; the report said that it travels.
    #[test]
    fn a_loop_that_was_asked_to_travel_does() {
        let man = Path::new("assets/man.vrm");
        let m = Model::open(man, false).unwrap();
        let r = Rig::detect(&m).unwrap();
        let walk = gait::Walk { gait: "walk".into(), speed: 1.0, time: 2.0, seed: 1 };
        let mut c = gait::walk(&m, &r, &walk).unwrap();
        // How far the pelvis has gone by every frame.
        let way = |m: &Model, c: &model::Clip| -> Vec<glam::Vec3> {
            let at = |p: &model::Pose| limb::World::of(m, p).at(r.roles["hips"]).with_y(0.0);
            c.frames.iter().map(|p| at(p) - at(&c.frames[0])).collect()
        };
        let went = way(&m, &c);
        feet::walk_along(&m, &r, &mut c, &went, -1.0);
        limb::close_loop(&mut c);
        let from = std::env::temp_dir().join(format!("untpose-fix-in-place-{}.glb", std::process::id()));
        export::save(man, &from, &m, &[c]).unwrap();
        let (_, [was, now]) = fixed(&from, "travel", &["--travel"]);
        let _ = std::fs::remove_file(from);
        let far = went[went.len() - 1].length();
        let gone: Vec<f32> = way(&now, &now.clips[0]).iter().map(|v| v.length() / far).collect();
        assert!(way(&was, &was.clips[0]).iter().all(|v| v.length() < far * 0.1), "the clip travels by itself");
        // Not all of it: `in place` the last steps were eased into the first ones.
        assert!((0.6..1.2).contains(&gone[gone.len() - 1]), "it goes {:.2} of the way", gone[gone.len() - 1]);
        // And that easing takes the body back a little, by 1 to 5 hundredths a frame on one computer and by 6 on another.
        assert!(gone.windows(2).all(|w| w[1] > w[0] - 0.1), "it is thrown back: {gone:.2?}");
    }

    /// A rhythm was asked for, and the feet slid afterwards: a cleaning that lost was kept, or the rhythm would have gone with it.
    #[test]
    fn what_was_asked_for_stays_when_cleaning_loses() {
        let (r, [was, now]) = fixed(Path::new("recordings/swaying.glb"), "snap", &["--snap", "0.5"]);
        let weight = |m: &Model| -> f32 {
            let body = touch::Body::of(m, &r);
            check::run(m, &r, &m.clips[0], &body).iter().map(check::Problem::weight).sum()
        };
        assert!(weight(&now) <= weight(&was) + 1.0, "{} before, {} after", weight(&was), weight(&now));
        let far = moved(&was, &r, &was.clips[0], &now.clips[0]);
        assert!(!far.is_empty(), "the rhythm is the same");
    }

    /// One wrong frame is mended whatever becomes of the rest: a cleaning that lost took the mended frame along, and one that won bent the whole body.
    #[test]
    fn a_wrong_frame_is_mended_and_nothing_else() {
        for (name, bone) in [("shrugging", "forearm.l"), ("collapsing", "head"), ("greeting-man", "spine.1")] {
            let from = format!("recordings/{name}.glb");
            let mut m = Model::open(Path::new(&from), false).unwrap();
            let r = Rig::detect(&m).unwrap();
            let (b, mut c) = (r.roles[bone], m.clips.remove(0));
            // Where the joint is quiet, a wrong frame is a wrong frame.
            let turn = |f: usize| c.frames[f].local[b].r.angle_between(c.frames[f + 1].local[b].r);
            let at = (3..c.frames.len() - 4)
                .min_by(|x, y| {
                    (turn(x - 2) + turn(x - 1) + turn(*x)).total_cmp(&(turn(y - 2) + turn(y - 1) + turn(*y)))
                })
                .unwrap();
            let good = c.clone();
            c.frames[at].local[b].r *= glam::Quat::from_rotation_x(1.0);
            let file = std::env::temp_dir().join(format!("untpose-fix-wrong-{name}-{}.glb", std::process::id()));
            export::save(Path::new(&from), &file, &m, &[c]).unwrap();
            let (_, [_, now]) = fixed(&file, name, &[]);
            let _ = std::fs::remove_file(&file);
            let off = now.clips[0].frames[at].local[b].r.angle_between(good.frames[at].local[b].r).to_degrees();
            assert!(off < 3.0, "{name}: the {bone} is still {off:.0} degrees off");
            let far = moved(&m, &r, &good, &now.clips[0]);
            assert!(name == "collapsing" || far.is_empty(), "{name}: {}", far.join(", "));
        }
    }

    /// A recording with nothing wrong in it came back with the whole body eight centimetres further forward.
    #[test]
    fn a_clean_clip_comes_back_as_it_was() {
        for (what, from, options) in [
            ("shrug", "recordings/shrugging.glb", &[][..]),
            ("loop", "recordings/greeting-man.glb", &[]),
            ("fists", "recordings/refusing.glb", &["--hands", "fist"]),
        ] {
            let (r, [was, now]) = fixed(Path::new(from), what, options);
            let body = touch::Body::of(&was, &r);
            assert!(check::run(&was, &r, &was.clips[0], &body).is_empty(), "{from} is not a clean clip");
            let far = moved(&was, &r, &was.clips[0], &now.clips[0]);
            assert!(far.is_empty(), "{from}: {}", far.join(", "));
        }
    }
}

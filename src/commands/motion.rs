//! Commands that make a motion or put one on a body.
use super::{Job, part, pick, report};
use crate::{
    Res,
    camera::{self, Shot, view},
    carry, check,
    cli::Call,
    cloth, export, face, field, files, fill, gait, make, memory,
    model::{self, Model},
    motion, people, places, prop, render,
    rig::Rig,
    script, soft, solve, style, touch, vrma, whole,
};
use rayon::prelude::*;
use std::{path::Path, time::Instant};

/// A few keys, or a recorded person, become a whole motion.
pub fn motion(Job { a, t, trace, mut m, r, .. }: Job) -> Res<()> {
    let model = Path::new(a.file(0));
    let out = a.file(2);
    let mut script = script::Script::read(a.file(1))?;
    if let Some(w) = a.maybe("off") {
        script.off.add(w.split(','))?;
    }
    let held = match &script.thing {
        Some(p) => Some(prop::attach(&mut m, &r, p)?),
        None => None,
    };
    let recorded = script.record(a.file(1))?;
    // A recording is the work of somebody, and only this script knows that it is read. A model that carries its own may get its new clip.
    if let Some(w) = script.recording.as_ref().filter(|w| !w.file.starts_with(people::INSIDE)) {
        let own = |p: &Path| p.canonicalize().ok();
        if own(Path::new(&w.file)) != own(model) {
            files::target(Path::new(out), files::MODELS, &[model, Path::new(&w.file)])?;
        }
    }
    let felt = match &recorded {
        Some(fill::Brain::Given(mo)) if !mo.feelings.is_empty() => Some(mo.clone()),
        _ => None,
    };
    // The keys have a face of their own, or the recording brings one, with its blinks.
    let own = script.mood.as_ref().is_some_and(|f| !f.moods.is_empty() || !f.say.is_empty());
    script.off.blink |= !own && felt.as_ref().is_some_and(|mo| vrma::blinks(mo));
    script.furnish(&mut m, &r)?;
    let wish = wish(&a, &m, &r, &script, recorded)?;
    trace.step("load", &m, &r, None);
    let body = touch::Body::of(&m, &r);
    let fields = field::Fields::of(&m, &r, &body);
    trace.step("measure", &m, &r, None);
    places::find(&m, &r, &mut script.keys)?;
    let mut made = make::make(&m, &r, &script, held, &wish, &body, &fields, &trace)?;
    // With --natural the keys get the time a body needs for them.
    for _ in 0..if a.on("natural") { 3 } else { 0 } {
        let Some((from, to, by)) = made.found.iter().find_map(|p| p.time) else { break };
        let zero = script.keys[0].t;
        script.stretch(from + zero, to + zero, by.min(1.6));
        if script.keys[script.keys.len() - 1].t - zero > 10.0 {
            say!("  more time would make it longer than the 10 s the motion brain can think of; it stays as it is");
            break;
        }
        say!(
            "  more time from {:.2} to {:.2} s; keys now at {}",
            from + zero,
            to + zero,
            script.keys.iter().map(|k| format!("{:.2}", k.t)).collect::<Vec<_>>().join(", ")
        );
        made = make::make(&m, &r, &script, held, &wish, &body, &fields, &trace)?;
    }
    if let Some(mo) = felt {
        made.notes.extend(vrma::wear(&m, &mut made.clip, &mo, own));
    }
    for n in &made.notes {
        say!("  {n}");
    }
    made.clip.name = a
        .text("name")
        .cloned()
        .unwrap_or_else(|| Path::new(out).file_stem().map_or("move".into(), |s| s.to_string_lossy().into_owned()));
    export::save(model, Path::new(out), &m, std::slice::from_ref(&made.clip))?;
    tell(&a, &made, t);
    if let Some(p) = a.text("show") {
        camera::overview(&m, &r, &made.clip, &made.keys, &made.found, Path::new(p))?;
        say!(
            "{p}: frames of the motion, red time = a key; then the keys from the front; then the worst places from two sides, numbered as above"
        );
    }
    Ok(())
}

/// What the options say about how the motion is made.
fn wish(a: &Call, m: &Model, r: &Rig, script: &script::Script, recorded: Option<fill::Brain>) -> Res<make::Wish> {
    let who = if let Some(b) = recorded {
        b
    } else {
        match a.text("brain").map(String::as_str) {
            Some("none") => fill::Brain::Nobody,
            Some(b) => fill::Brain::At(b.to_owned()),
            None => fill::Brain::Here,
        }
    };
    if a.text("style").is_some() && a.text("snap").is_some() {
        return Err("--snap is a part of a style: say one of them".into());
    }
    let style = match a.text("style") {
        Some(w) => style::Style::read(w)?,
        None if a.text("snap").is_some() => style::Style::even(a.num("snap", 0.0)),
        None => script.style.unwrap_or_default(),
    };
    let why = match a.text("why") {
        None => None,
        Some(w) => {
            let (n, t) = w.split_once('@').ok_or("--why needs a part and a second, like hand.l@0.8")?;
            Some((part(m, r, n)?, t.parse::<f32>().map_err(|_| format!("--why: '{t}' is no second"))?))
        }
    };
    Ok(make::Wish {
        style,
        why,
        take: a.text("take").map(|_| a.num("take", 1.0) as usize),
        fill: fill::Options {
            seed: a.num("seed", 1.0) as u64,
            takes: a.num("takes", if a.on("draft") { 1.0 } else { 3.0 }) as usize,
            steps: a.num("steps", if a.on("draft") { 4.0 } else { 10.0 }) as u32,
            follow: a.num("follow", 1.0),
            brain: who,
            round: script.round,
        },
    })
}

/// What came out: the clip, its takes, the flaws that are left.
fn tell(a: &Call, made: &make::Made, t: Instant) {
    say!(
        "{}: {:.2} s, {} frames; {}; {} chains of hair and cloth; {} ms in all",
        a.file(2),
        made.clip.frames.len() as f32 / made.clip.fps,
        made.clip.frames.len(),
        made.source,
        made.chains,
        t.elapsed().as_millis()
    );
    if made.takes.len() > 1 {
        say!(
            "  take {} of {} kept; flaws in each, less is better: {}{}",
            made.take,
            made.takes.len(),
            made.takes.iter().map(|s| format!("{s:.1}")).collect::<Vec<_>>().join(", "),
            if made.notes.iter().any(|n| n.contains("by itself, perhaps")) {
                "; a hand that went up by itself counts 12"
            } else {
                ""
            }
        );
    }
    report(&made.found, &made.clip);
    if !made.found.is_empty() {
        say!(
            "  {} left that a viewer may see. Change what they name and run again{}; hair by a centimetre or two is hardly seen",
            if made.found.len() == 1 { "1 flaw is".to_owned() } else { format!("{} flaws are", made.found.len()) },
            if made.takes.len() > 1 {
                format!(", or try --seed {}", a.num("seed", 1.0) as u64 + 1)
            } else {
                String::new()
            }
        );
    }
}

/// Every key becomes one pose, without anything in between.
pub fn pose(Job { a, t, off, mut m, r, .. }: Job) -> Res<()> {
    let model = Path::new(a.file(0));
    let out = a.file(2);
    let mut script = script::Script::read(a.file(1))?;
    if script.recording.is_some() {
        return Err("`pose` draws the keys one by one and takes no recording: use `move`".into());
    }
    let held = match &script.thing {
        Some(p) => Some(prop::attach(&mut m, &r, p)?),
        None => None,
    };
    script.furnish(&mut m, &r)?;
    let script::Script { mut keys, thing, .. } = script;
    places::find(&m, &r, &mut keys)?;
    let solved = fill::solve_keys(&keys);
    let mo = motion::Motion {
        fps: 1.0,
        roles: solve::roles(),
        rest: solve::rest(),
        hip_height: 1.0,
        reach: None,
        root: solved.iter().map(|s| s.root.to_array()).collect(),
        rotations: solved.iter().map(|s| s.world.iter().map(|q| q.to_array()).collect()).collect(),
        contacts: Vec::new(),
        over: Vec::new(),
        near: Vec::new(),
        down: Vec::new(),
        feelings: Vec::new(),
    };
    let start = (!m.room.is_empty()).then(|| keys[0].hips.map_or([0.0; 2], |h| [h[0], h[2]]));
    let mut clip = motion::apply_from(&m, &r, &mo, "keys", start)?;
    for (p, k) in clip.frames.iter_mut().zip(&keys) {
        for b in &m.room {
            p.local[b.node] = b.local_at(k.t - keys[0].t);
        }
    }
    clip.origin = model::Origin {
        by: "pose".into(),
        both_hands: thing.as_ref().is_some_and(|p| p.second.is_some()),
        room: m.room.clone(),
        carried: Vec::new(),
    };
    let mut timed = keys.clone();
    for (i, k) in timed.iter_mut().enumerate() {
        k.t = i as f32;
        fill::ground(k);
    }
    make::hands(&m, &r, &mut clip, &timed, false)?;
    if let (Some(p), Some(node)) = (&thing, held) {
        prop::second_hand(&m, &r, &mut clip, p, node)?;
    }
    let body = touch::Body::of(&m, &r);
    let fields = field::Fields::of(&m, &r, &body);
    let marks: Vec<usize> = (0..timed.len()).collect();
    let mut plan = whole::plan(
        &m,
        &r,
        &timed,
        &marks,
        start.map_or(solved[0].root, |s| glam::Vec3::new(s[0], 0.0, s[1])),
        held,
        true,
    );
    plan.lays = whole::lays(&m, &r, &body, &timed, &marks);
    if let (Some(p), Some(node)) = (&thing, held) {
        plan.second = whole::Second::of(&m, &r, p, node);
    }
    plan.within_reach(&m, &r, &clip, &body, &fields);
    let mut notes = whole::solve(&m, &r, &mut clip, &body, &fields, &plan);
    notes.extend(whole::unasked(
        &m,
        &r,
        &timed,
        &marks,
        &clip,
        thing.as_ref().filter(|p| p.second.is_some()).map(|p| if p.hand == 'r' { 'l' } else { 'r' }),
    ));
    for n in notes {
        say!("  {n}");
    }
    // Hair and cloth settle in every pose for itself.
    clip.frames.par_iter_mut().for_each(|p| {
        let mut still = model::Clip::new("", 30.0, vec![p.clone(); 12]);
        cloth::dress(&m, &r, &mut still, false, &body, &fields, off);
        if let Some(q) = still.frames.pop() {
            *p = q;
        }
    });
    export::save(model, Path::new(out), &m, std::slice::from_ref(&clip))?;
    say!("{out}: {} poses, {} ms", keys.len(), t.elapsed().as_millis());
    // A pose has no speed, but a hand in the chest is wrong in a pose too.
    let all: Vec<_> = clip.frames.par_iter().map(|p| check::run(&m, &r, &clip.with(vec![p.clone()]), &body)).collect();
    for (i, found) in all.into_iter().enumerate() {
        if !found.is_empty() {
            say!("pose {i}");
            report(&found, &clip.with(Vec::new()));
        }
    }
    if let Some(p) = a.text("show") {
        let mut shots: Vec<_> = Vec::new();
        for part in clip.frames.chunks(6).take(8).enumerate() {
            for yaw in [0.0, 60.0] {
                let whole = Shot::whole(&m, &r, clip.frames.iter(), yaw, 300, 360);
                shots.extend(part.1.iter().enumerate().map(|(i, p)| {
                    let mut s = view(&m, &r, p, whole);
                    render::label(&mut s, &format!("{}", part.0 * 6 + i), true);
                    s
                }));
                shots.resize_with(shots.len().next_multiple_of(clip.frames.len().min(6)), || render::blank(300, 360));
            }
        }
        render::save(&render::sheet(&shots, clip.frames.len().min(6)), Path::new(p))?;
        say!("{p}: every pose from the front and from 60 degrees");
    }
    Ok(())
}

/// Steps by rules, for bodies with any number of legs.
pub fn walk(Job { a, t, off, m, r, .. }: Job) -> Res<()> {
    let model = Path::new(a.file(0));
    let out = a.file(1);
    let o = gait::Walk {
        gait: a.text("gait").cloned().unwrap_or_else(|| "walk".into()),
        speed: a.num("speed", 1.0),
        time: a.num("time", 3.0),
        seed: a.num("seed", 1.0) as u64,
    };
    let mut clip = gait::walk(&m, &r, &o)?;
    clip.origin.by = "walk".into();
    let body = touch::Body::of(&m, &r);
    let fields = field::Fields::of(&m, &r, &body);
    for n in whole::solve_long(&m, &r, &mut clip, &body, &fields) {
        say!("  {n}");
    }
    soft::settle(&m, &r, &mut clip, false, if off.soft { 0.0 } else { 1.0 });
    let chains = cloth::dress(&m, &r, &mut clip, false, &body, &fields, off);
    export::save(model, Path::new(out), &m, std::slice::from_ref(&clip))?;
    say!(
        "{out}: {} on {} legs, {} chains of hair and cloth, {} ms",
        o.gait,
        r.legs.len(),
        chains,
        t.elapsed().as_millis()
    );
    report(&check::run(&m, &r, &clip, &body), &clip);
    Ok(())
}

/// Feelings and speech on the face of a clip, or of a body that stands.
pub fn face(Job { a, t, m, r, .. }: Job) -> Res<()> {
    let model = Path::new(a.file(0));
    let out = a.file(2);
    let f: face::Face = files::json(Path::new(a.file(1)))?;
    let mut clip = if m.clips.is_empty() {
        let n = memory::frames(a.num("time", 4.0), 30.0, m.nodes.len())?;
        model::Clip::new("face", 30.0, vec![m.rest(); n])
    } else {
        pick(&m, a.text("clip"))?.clone()
    };
    clip.starts_anew();
    let was = clip.clone();
    for n in face::act(&m, &r, &mut clip, &f, &[], &[])? {
        say!("  {n}");
    }
    if clip
        .frames
        .iter()
        .zip(&was.frames)
        .all(|(a, b)| a.shapes == b.shapes && a.local.iter().zip(&b.local).all(|(x, y)| x.r == y.r))
    {
        return Err(
            "nothing in this face can move: it has neither shapes nor eyes on bones, so no file was written".into()
        );
    }
    export::save(model, Path::new(out), &m, &[clip])?;
    say!("{out}: {} ms", t.elapsed().as_millis());
    Ok(())
}

/// A motion from a file goes onto the body.
pub fn apply(Job { a, t, m, r, .. }: Job) -> Res<()> {
    let model = Path::new(a.file(0));
    let (mo, out) = (a.file(1), a.file(2));
    let motion: motion::Motion = files::json(Path::new(mo))?;
    if !motion.sane() {
        return Err(format!("{mo}: numbers no motion can have, or not the same number of joints in every frame").into());
    }
    memory::frames((motion.root.len() - 1) as f32 / motion.fps, motion.fps, m.nodes.len())?;
    let name = Path::new(mo).file_stem().and_then(|s| s.to_str()).unwrap_or("motion").to_owned();
    let clip = motion::apply(&m, &r, &motion, &name)?;
    let missing: Vec<_> = motion.roles.iter().filter(|x| r.get(x).is_none()).cloned().collect();
    export::save(model, Path::new(out), &m, std::slice::from_ref(&clip))?;
    say!(
        "{out}: '{}' {} frames at {} fps, {} ms{}",
        clip.name,
        clip.frames.len(),
        clip.fps,
        t.elapsed().as_millis(),
        if missing.is_empty() { String::new() } else { format!("; this rig has no {}", missing.join(", ")) }
    );
    Ok(())
}

/// A thing from another file hangs on the body or lies in a hand.
pub fn carry(Job { a, m, r, .. }: Job) -> Res<()> {
    let model = Path::new(a.file(0));
    let three = |n: &str| -> Res<Option<glam::Vec3>> {
        let Some(t) = a.text(n) else { return Ok(None) };
        let v: Vec<f32> = t.split(',').filter_map(|x| x.trim().parse().ok()).filter(|x: &f32| x.is_finite()).collect();
        if v.len() == 3 {
            Ok(Some(glam::Vec3::from_slice(&v)))
        } else {
            Err(format!("--{n} needs three numbers like 0,1.1,0.2, not '{t}'").into())
        }
    };
    let thing = Path::new(a.file(1));
    let name = a.text("name").cloned().unwrap_or_else(|| {
        thing.file_stem().map_or("Thing".into(), |s| s.to_string_lossy().replace([':', '/', ' '], "_"))
    });
    let on = part(&m, &r, a.text("on").map_or("hips", String::as_str))?;
    let done = carry::carry(
        model,
        thing,
        Path::new(a.file(2)),
        &m,
        &r,
        &carry::Wish {
            on,
            at: three("at")?,
            along: three("along")?,
            face: three("face")?,
            flip: a.on("flip"),
            long: a.text("long").map(|_| a.num("long", 1.0)),
            name: name.clone(),
        },
    )?;
    say!(
        "{}: {name}, {:.2} m long, hangs on {}{}",
        a.file(2),
        done.long,
        m.nodes[on].name,
        if done.moved > 0.004 {
            format!("; it was moved {:.0} cm away so that it does not go into the body", done.moved * 100.0)
        } else if let Some(d) = done.apart {
            if a.text("at").is_none() {
                ", in the palm: grip.l or grip.r in the keys closes the fingers around it".into()
            } else if d > 0.04 {
                format!(
                    ", where you said, and that is {:.0} cm away from the palm: nobody holds it there. Leave --at out and it lies in the palm",
                    d * 100.0
                )
            } else {
                ", where you said, in the palm".into()
            }
        } else if a.text("at").is_some() {
            ", exactly where you said: nothing of the body is in the way there while it stands still".into()
        } else {
            ", in front of it; --at says where else".into()
        }
    );
    if done.deep > 0.0 {
        say!("  it is still {:.0} cm inside: say another --at", done.deep * 100.0);
    }
    say!(
        "  in the keys, for either hand: \"touch.l\": \"{name}:0.7:under\" closes around it, \"touch.r\": \"{name}:0.3:front\" lies on it; look at it with `untpose look {}`",
        a.file(2)
    );
    Ok(())
}

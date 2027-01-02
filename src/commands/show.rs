//! What a file looks like and what is in it: pictures, films, names.
use super::{Job, part, pick};
use crate::{
    Res,
    camera::{Shot, view},
    cli::Call,
    face, files,
    model::{self, Model},
    places, render,
    rig::Rig,
    touch,
};
use rayon::prelude::*;
use std::path::Path;

/// The body from four sides, as it stands without a clip.
pub fn look(Job { a, t, m, r, .. }: Job) -> Res<()> {
    let rest = m.rest();
    let shots: Vec<_> = [0.0, 45.0, 90.0, 180.0]
        .iter()
        .map(|&yaw| view(&m, &r, &rest, Shot::whole(&m, &r, std::iter::once(&rest), yaw, 480, 560)))
        .collect();
    let out = a.files.get(1).map_or("look.png", String::as_str);
    render::save(&render::sheet(&shots, 4), Path::new(out))?;
    say!("{out}: front, 45, left side, back; {} clips; {} ms", m.clips.len(), t.elapsed().as_millis());
    Ok(())
}

/// What the program found in the file: bones by their roles, things, a face, clips.
pub fn rig(Job { m, r, .. }: Job) -> Res<()> {
    say!(
        "{}: height {:.2} m, pelvis at {:.2} m, faces {:?}, {} legs{}",
        r.kind,
        r.height / r.metre,
        r.hip_height / r.metre,
        r.forward.to_array().map(|x| x.round()),
        r.legs.len(),
        if r.metre == 1.0 { String::new() } else { format!(", {:.0} units in a metre", r.metre) }
    );
    for (role, i) in &r.roles {
        say!("  {role:<12} {}", m.nodes[*i].name);
    }
    for side in ['l', 'r'] {
        let more: Vec<&str> = r.palms.iter().filter(|x| x.0 == side).map(|x| m.nodes[x.1].name.as_str()).collect();
        if !more.is_empty() {
            say!("  with hand.{side}  {}", more.join(" "));
        }
    }
    if r.legs.len() > 2 {
        for l in &r.legs {
            say!(
                "  leg {}        {}",
                l.side,
                l.bones.iter().map(|b| m.nodes[*b].name.as_str()).collect::<Vec<_>>().join(" > ")
            );
        }
    }
    for t in &r.things {
        say!(
            "  holds        {} in hand.{}: steer it with \"prop\": {{\"bone\": \"{}\", \"hand\": \"{}\"}} and \"blade\" in the keys",
            m.nodes[t.bone].name,
            t.side,
            m.nodes[t.bone].name,
            t.side
        );
    }
    for t in places::things(&m, &r) {
        say!(
            "  carries      {} ({:.2} m long, {} to {}): a hand goes on it with \"touch.l\": \"{}:0.5:front\", back, over or under",
            t.name,
            t.long / r.metre,
            t.from,
            t.to,
            t.name
        );
    }
    say!("  face         {}", face::shows(&m));
    say!("  followers    {}", r.loose.iter().map(|i| m.nodes[*i].name.as_str()).collect::<Vec<_>>().join(" "));
    for c in &m.clips {
        say!("  clip         {} ({:.2} s, {} frames)", c.name, (c.frames.len() - 1) as f32 / c.fps, c.frames.len());
    }
    Ok(())
}

/// Frames of a clip on one sheet.
pub fn sheet(Job { a, t, mut m, r, .. }: Job) -> Res<()> {
    let out = a.file(1);
    if a.on("paint") {
        touch::Body::of(&m, &r).paint(&mut m);
    }
    let c = pick(&m, a.text("clip"))?;
    let n = (a.num("count", 18.0) as usize).clamp(1, c.frames.len());
    let s = aimed(&a, &m, &r, c, 260, 300)?;
    let shots: Vec<_> = (0..n)
        .into_par_iter()
        .map(|i| {
            let f = i * (c.frames.len() - 1) / (n - 1).max(1);
            let mut v = view(&m, &r, &c.frames[f], s);
            render::label(&mut v, &format!("{:.2}s", c.second(f)), false);
            v
        })
        .collect();
    render::save(&render::sheet(&shots, 6.min(n)), Path::new(out))?;
    say!("{out}: {n} of {} frames of '{}', {} ms", c.frames.len(), c.name, t.elapsed().as_millis());
    Ok(())
}

/// A clip as a film that any viewer plays.
pub fn film(Job { a, t, mut m, r, .. }: Job) -> Res<()> {
    let out = a.file(1);
    if a.on("paint") {
        touch::Body::of(&m, &r).paint(&mut m);
    }
    let c = pick(&m, a.text("clip"))?;
    let step = (c.fps / 30.0).round().max(1.0) as usize;
    let picked: Vec<&model::Pose> = c.frames.iter().step_by(step).collect();
    if picked.len() > 1800 {
        return Err("a film may have 1800 frames: cut it with --from and --to".into());
    }
    let s = aimed(&a, &m, &r, c, 400, 480)?;
    let mut film = Vec::new();
    let mut enc = gif::Encoder::new(&mut film, s.w as u16, s.h as u16, &[])?;
    enc.set_repeat(gif::Repeat::Infinite)?;
    // This format counts in hundredths of a second: frames of 30 and 40 ms take turns, so that the whole runs at its real speed.
    let tick = |i: usize| (100.0 * (i * step) as f64 / c.fps as f64).round() as u32;
    for (n, part) in picked.chunks(64).enumerate() {
        // Choosing 256 colours takes longer than drawing, and no frame needs another one for it.
        let made: Vec<gif::Frame> = part
            .par_iter()
            .enumerate()
            .map(|(i, p)| {
                let v = view(&m, &r, p, s);
                let mut px: Vec<u8> = v.rgb.as_chunks().0.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect();
                let mut f = gif::Frame::from_rgba_speed(v.w as u16, v.h as u16, &mut px, 20);
                f.delay = (tick(n * 64 + i + 1) - tick(n * 64 + i)) as u16;
                f.dispose = gif::DisposalMethod::Background;
                f.make_lzw_pre_encoded();
                f
            })
            .collect();
        for f in &made {
            enc.write_lzw_pre_encoded_frame(f)?;
        }
    }
    drop(enc);
    files::put(Path::new(out), &film)?;
    say!("{out}: {} ms", t.elapsed().as_millis());
    Ok(())
}

/// One camera for the whole clip: what is raised or swung stays in the picture.
fn aimed(a: &Call, m: &Model, r: &Rig, c: &model::Clip, w: usize, h: usize) -> Res<Shot> {
    let at = a.text("at").map(|n| part(m, r, n)).transpose()?;
    let high = a.text("size").map_or(h, |_| a.num("size", 0.0) as usize);
    let s = Shot::whole(m, r, c.frames.iter(), a.num("yaw", 60.0), w * high / h, high);
    let height = match (a.text("span"), at) {
        (Some(_), _) => r.size * a.num("span", 1.0),
        (None, Some(_)) => r.size * 0.3,
        (None, None) => s.height,
    };
    Ok(Shot { pitch: a.num("pitch", 12.0), at, height, ..s })
}

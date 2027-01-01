//! What every command does with a model it has opened. The words of the line are in `cli`, the commands without a model in `main`.
mod clean;
mod motion;
mod show;

use crate::{
    Res, check,
    cli::Call,
    model::{self, Model},
    rig::{self, Rig},
    room, script,
};
use std::{path::Path, time::Instant};

/// A command with everything it needs: the words of the line, the open model and the bones found in it.
struct Job {
    a: Call,
    t: Instant,
    off: script::Off,
    trace: Trace,
    m: Model,
    r: Rig,
    /// Where `--from` and `--to` cut the clips, in seconds.
    begin: f32,
    end: f32,
}

pub fn run(a: Call, t: Instant) -> Res<()> {
    let cmd = a.cmd.name;
    let mut off = script::Off::default();
    if let Some(w) = a.maybe("off") {
        off.add(w.split(','))?;
    }
    let trace = Trace { on: a.maybe("trace").is_some(), at: std::sync::Mutex::new(t) };
    let model = Path::new(a.file(0));
    let mut m = Model::open(model, matches!(cmd, "look" | "sheet" | "film") || a.maybe("show").is_some())
        .map_err(|e| format!("{}: {e}", a.file(0)))?;
    m.join(&rig::unjoined(&m));
    let r = match Rig::detect(&m) {
        Ok(r) => r,
        Err(_) if cmd == "look" => Rig::none(&m),
        Err(e) => return Err(e.into()),
    };
    // --from and --to cut every clip before anything else happens to it, in seconds.
    let begin = a.maybe("from").and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
    let end = a.maybe("to").and_then(|x| x.parse::<f32>().ok()).unwrap_or(f32::MAX);
    if end < begin {
        return Err("--to must not come before --from".into());
    }
    // A clip that was made between things is seen and judged between them. They move by the time of the whole clip, so they come before the cut.
    if matches!(cmd, "sheet" | "film" | "fix" | "face") {
        let room = pick(&m, a.maybe("clip")).map(|c| c.origin.room.clone()).unwrap_or_default();
        room::recall(&mut m, room);
    }
    // `check` goes from clip to clip, each with things of its own, and cuts every one when they stand around it.
    if cmd != "check" {
        m.clips.iter_mut().for_each(|c| cut(c, begin, end));
    }
    if r.mirrored && matches!(cmd, "look" | "rig" | "move" | "pose") {
        say!(
            "  this file calls the left side right; here left is the left of the body, and it faces where its toes point"
        );
    }
    let job = Job { a, t, off, trace, m, r, begin, end };
    match cmd {
        "look" => show::look(job),
        "rig" => show::rig(job),
        "sheet" => show::sheet(job),
        "film" => show::film(job),
        "move" => motion::motion(job),
        "pose" => motion::pose(job),
        "walk" => motion::walk(job),
        "face" => motion::face(job),
        "apply" => motion::apply(job),
        "carry" => motion::carry(job),
        "check" => clean::check(job),
        "fix" => clean::fix(job),
        _ => unreachable!("every command of the table is handled"),
    }
}

/// Leaves the piece of a clip between two seconds, one frame at least.
fn cut(c: &mut model::Clip, begin: f32, end: f32) {
    let a = ((begin * c.fps) as usize).min(c.frames.len() - 1);
    let b = ((end * c.fps).min(1e6) as usize + 1).clamp(a + 1, c.frames.len());
    c.frames = c.frames[a..b].to_vec();
    c.begin = a;
}

fn pick<'a>(m: &'a Model, name: Option<&String>) -> Res<&'a model::Clip> {
    if m.clips.is_empty() {
        return Err("this file has no clips: make one with `move`, or give a file with an animation".into());
    }
    // Files often carry empty side clips: without a name take the one that moves the most bones.
    let moves = |c: &model::Clip| {
        (0..m.nodes.len())
            .filter(|i| {
                m.is_bone[*i] && c.frames.iter().any(|p| p.local[*i].r.angle_between(m.nodes[*i].rest.r) > 0.01)
            })
            .count()
    };
    // What this program made last is what somebody wants to see.
    let ours = |c: &&model::Clip| matches!(c.origin.by.as_str(), "move" | "pose" | "fix");
    let c = match name {
        None => m.clips.iter().rev().find(ours).or_else(|| m.clips.iter().rev().max_by_key(|c| moves(c))),
        Some(n) => {
            m.clips.iter().find(|c| &c.name == n).or_else(|| n.parse::<usize>().ok().and_then(|i| m.clips.get(i)))
        }
    };
    c.ok_or_else(|| {
        format!(
            "no such clip; this file has: {}",
            m.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
        )
        .into()
    })
}

/// With --trace every step says how long it took and what is the sharpest turn after it.
pub struct Trace {
    pub on: bool,
    pub at: std::sync::Mutex<Instant>,
}
impl Trace {
    pub fn step(&self, what: &str, m: &Model, r: &Rig, c: Option<&model::Clip>) {
        if !self.on {
            return;
        }
        let mut at = self.at.lock().unwrap_or_else(|e| e.into_inner());
        let ms = at.elapsed().as_millis();
        let sharp = c
            .and_then(|c| check::sharpest(m, r, c))
            .map_or(String::new(), |(role, f, d)| format!("sharpest {role} {d:.0} deg at frame {f}"));
        say!("  trace: {what:<14} {ms:>5} ms   {sharp}");
        *at = Instant::now();
    }
}

fn report(p: &[check::Problem], c: &model::Clip) {
    if p.is_empty() {
        say!("  check: clean");
    }
    for (i, x) in p.iter().enumerate() {
        say!(
            "  {}. {:.2} s, frame {}: {} {}{} {:.1} {}{}  ({})",
            i + 1,
            c.second(x.frame),
            c.begin + x.frame,
            x.part,
            x.what,
            x.into.as_ref().map_or(String::new(), |b| format!(" {b}")),
            x.amount,
            x.unit,
            if x.frames > 1 { format!(", {} frames", x.frames) } else { String::new() },
            x.hint
        );
    }
}

/// A part of the body by the word a person would use for it.
fn part(m: &Model, r: &Rig, n: &str) -> Res<usize> {
    let (word, side) = n.split_once('.').unwrap_or((n, ""));
    let role = match word {
        "knee" => "shin",
        "elbow" => "forearm",
        "wrist" | "palm" => "hand",
        "ankle" | "heel" => "foot",
        "hip" => "thigh",
        "shoulder" => "arm",
        "pelvis" | "waist" => "hips",
        "belly" => "spine",
        "face" => "head",
        w => w,
    };
    let role = if side.is_empty() { role.to_owned() } else { format!("{role}.{side}") };
    r.get(n).or_else(|| r.get(&role)).or_else(|| m.find(n)).ok_or_else(|| {
        format!("no part '{n}'; this body has: {}", r.roles.keys().map(String::as_str).collect::<Vec<_>>().join(" "))
            .into()
    })
}

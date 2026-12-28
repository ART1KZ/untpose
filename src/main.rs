/// Prints a line; a reader that went away is not an error.
macro_rules! say { ($($x:tt)*) => {{ use std::io::Write; let _ = writeln!(std::io::stdout(), $($x)*); }} }

mod air;
mod arms;
mod aside;
mod balance;
mod band;
mod brain;
mod carry;
mod check;
mod cli;
mod cloth;
mod demo;
mod elbow;
mod export;
mod face;
mod feet;
mod field;
mod files;
mod fill;
mod fingers;
mod follow;
mod gait;
mod guide;
mod hand;
mod joint;
mod life;
mod limb;
mod make;
mod mcp;
mod memory;
mod mind;
mod model;
mod motion;
mod near;
mod net;
mod people;
mod places;
mod prop;
mod record;
mod render;
mod rest;
mod rig;
mod room;
mod shape;
mod soft;
mod solve;
mod sound;
mod style;
mod touch;
mod whole;
use glam::Vec3;
use rayon::prelude::*;
use std::{path::Path, time::Instant};

#[global_allocator]
static HEAP: memory::Capped = memory::Capped;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() {
    memory::read_limit();
    mcp::mind_the_parent();
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// What the camera follows: the whole body, or one part of it close up. `height` is what it sees, in units of the model.
#[derive(Clone, Copy)]
struct Shot {
    yaw: f32,
    pitch: f32,
    at: Option<usize>,
    height: f32,
    middle: f32,
    aside: f32,
    w: usize,
    h: usize,
}

impl Shot {
    /// The whole body in every one of these poses, seen from this side, with whatever it raises, swings or holds.
    fn whole<'a>(
        m: &model::Model,
        r: &rig::Rig,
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

fn front(r: &rig::Rig) -> f32 {
    r.forward.x.atan2(r.forward.z).to_degrees()
}

fn view(m: &model::Model, r: &rig::Rig, p: &model::Pose, s: Shot) -> render::Canvas {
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
fn worst(
    m: &model::Model,
    r: &rig::Rig,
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
fn overview(
    m: &model::Model,
    r: &rig::Rig,
    c: &model::Clip,
    keys: &[f32],
    found: &[check::Problem],
    out: &Path,
) -> Res<()> {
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

fn pick<'a>(m: &'a model::Model, name: Option<&String>) -> Res<&'a model::Clip> {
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
struct Trace {
    on: bool,
    at: std::sync::Mutex<Instant>,
}
impl Trace {
    fn step(&self, what: &str, m: &model::Model, r: &rig::Rig, c: Option<&model::Clip>) {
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

fn report(p: &[check::Problem], fps: f32) {
    if p.is_empty() {
        say!("  check: clean");
    }
    for (i, x) in p.iter().enumerate() {
        say!(
            "  {}. {:.2} s, frame {}: {} {}{} {:.1} {}{}  ({})",
            i + 1,
            x.frame as f32 / fps,
            x.frame,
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

/// A part of the body by the word a person would use for it.
fn part(m: &model::Model, r: &rig::Rig, n: &str) -> Res<usize> {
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

fn run() -> Res<()> {
    let line = std::env::args_os()
        .skip(1)
        .map(|a| {
            a.into_string()
                .map_err(|a| format!("'{}' is written in an unknown alphabet: rename the file", a.to_string_lossy()))
        })
        .collect::<Result<Vec<String>, String>>()?;
    let a = match cli::read(&line) {
        Ok(a) => a,
        Err(Ok(text)) => {
            say!("{text}");
            return Ok(());
        }
        Err(Err(why)) => return Err(why.into()),
    };
    let cmd = a.cmd.name;
    let t = Instant::now();
    let file = |i: usize| a.files.get(i).map(String::as_str).unwrap_or_default();
    // Where the answer goes is looked at before the work begins.
    let writes = |f: &str| f.trim_start_matches('[').starts_with("out.");
    let inputs: Vec<&Path> =
        a.cmd.files.iter().zip(&a.files).filter(|x| !writes(x.0)).map(|x| Path::new(x.1.as_str())).collect();
    let kinds = |f: &str| -> &[&str] {
        if f.contains(".glb") {
            &["glb", "vrm"]
        } else if f.contains(".gif") {
            &["gif"]
        } else {
            &["jpg", "jpeg", "png"]
        }
    };
    for (f, to) in a.cmd.files.iter().zip(&a.files).filter(|x| writes(x.0)) {
        files::target(Path::new(to), kinds(f), if inputs.is_empty() || cmd == "demo" { &[] } else { &inputs })?;
    }
    if let Some(to) = a.maybe("show") {
        files::target(Path::new(to), kinds(".jpg"), &inputs)?;
    }
    match cmd {
        "guide" => {
            say!("{}", guide::GUIDE);
            return Ok(());
        }
        "example" => {
            say!("{}", guide::example(file(0))?.trim_end());
            return Ok(());
        }
        "brain" => {
            say!(
                "{}",
                match file(0) {
                    "" => brain::tell()?,
                    "get" => brain::get(a.maybe("accept-license").is_some(), a.maybe("from").map(Path::new))?,
                    x => return Err(format!("brain knows only 'get', not '{x}'").into()),
                }
            );
            return Ok(());
        }
        "licences" => {
            say!(
                "{}",
                [
                    include_str!("../LICENSE"),
                    include_str!("../recordings/NOTICE.md"),
                    include_str!("../recordings/LICENSE-rocketbox.md"),
                    include_str!("../assets/NOTICE.md")
                ]
                .map(str::trim)
                .join("\n\n----\n\n")
            );
            return Ok(());
        }
        "mcp" => return mcp::serve(file(0)),
        "demo" => {
            demo::write(file(0), Path::new(file(1)))?;
            say!("{}: {} ms", file(1), t.elapsed().as_millis());
            return Ok(());
        }
        _ => {}
    }
    let mut off = make::Off::default();
    if let Some(w) = a.maybe("off") {
        off.add(w.split(','))?;
    }
    let trace = Trace { on: a.maybe("trace").is_some(), at: std::sync::Mutex::new(t) };
    let model = Path::new(file(0));
    let mut m = model::Model::open(model, matches!(cmd, "look" | "sheet" | "film") || a.maybe("show").is_some())
        .map_err(|e| format!("{}: {e}", file(0)))?;
    m.join(&rig::unjoined(&m));
    let r = match rig::Rig::detect(&m) {
        Ok(r) => r,
        Err(_) if cmd == "look" => rig::Rig::none(&m),
        Err(e) => return Err(e.into()),
    };
    // --from and --to cut every clip before anything else happens to it, in seconds.
    let begin = a.maybe("from").and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
    let end = a.maybe("to").and_then(|x| x.parse::<f32>().ok()).unwrap_or(f32::MAX);
    if end < begin {
        return Err("--to must not come before --from".into());
    }
    // A clip that was made between things is seen and judged between them. They move by the time of the whole clip, so they come before the cut.
    if matches!(cmd, "check" | "sheet" | "film" | "fix" | "face") {
        let room = pick(&m, a.maybe("clip")).map(|c| c.origin.room.clone()).unwrap_or_default();
        room::recall(&mut m, room);
    }
    for c in &mut m.clips {
        let a = ((begin * c.fps) as usize).min(c.frames.len() - 1);
        let b = ((end * c.fps).min(1e6) as usize + 1).clamp(a + 1, c.frames.len());
        c.frames = c.frames[a..b].to_vec();
    }
    // One camera for the whole clip: what is raised or swung stays in the picture.
    let camera = |c: &model::Clip, w: usize, h: usize| -> Res<Shot> {
        let at = a.text("at").map(|n| part(&m, &r, n)).transpose()?;
        let high = a.text("size").map_or(h, |_| a.num("size", 0.0) as usize);
        let s = Shot::whole(&m, &r, c.frames.iter(), a.num("yaw", 60.0), w * high / h, high);
        let height = match (a.text("span"), at) {
            (Some(_), _) => r.size * a.num("span", 1.0),
            (None, Some(_)) => r.size * 0.3,
            (None, None) => s.height,
        };
        Ok(Shot { pitch: a.num("pitch", 12.0), at, height, ..s })
    };
    if r.mirrored && matches!(cmd, "look" | "rig" | "move" | "pose") {
        say!(
            "  this file calls the left side right; here left is the left of the body, and it faces where its toes point"
        );
    }
    match cmd {
        "look" => {
            let rest = m.rest();
            let shots: Vec<_> = [0.0, 45.0, 90.0, 180.0]
                .iter()
                .map(|&yaw| view(&m, &r, &rest, Shot::whole(&m, &r, std::iter::once(&rest), yaw, 480, 560)))
                .collect();
            let out = a.files.get(1).map_or("look.png", String::as_str);
            render::save(&render::sheet(&shots, 4), Path::new(out))?;
            say!("{out}: front, 45, left side, back; {} clips; {} ms", m.clips.len(), t.elapsed().as_millis());
        }
        "rig" => {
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
                say!(
                    "  clip         {} ({:.2} s, {} frames)",
                    c.name,
                    (c.frames.len() - 1) as f32 / c.fps,
                    c.frames.len()
                );
            }
        }
        "carry" => {
            let three = |n: &str| -> Res<Option<glam::Vec3>> {
                let Some(t) = a.text(n) else { return Ok(None) };
                let v: Vec<f32> =
                    t.split(',').filter_map(|x| x.trim().parse().ok()).filter(|x: &f32| x.is_finite()).collect();
                if v.len() == 3 {
                    Ok(Some(glam::Vec3::from_slice(&v)))
                } else {
                    Err(format!("--{n} needs three numbers like 0,1.1,0.2, not '{t}'").into())
                }
            };
            let thing = Path::new(file(1));
            let name = a.text("name").cloned().unwrap_or_else(|| {
                thing.file_stem().map_or("Thing".into(), |s| s.to_string_lossy().replace([':', '/', ' '], "_"))
            });
            let on = part(&m, &r, a.text("on").map_or("hips", String::as_str))?;
            let done = carry::carry(
                model,
                thing,
                Path::new(file(2)),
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
                file(2),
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
                file(2)
            );
        }
        "apply" => {
            let (mo, out) = (file(1), file(2));
            let motion: motion::Motion = files::json(Path::new(mo))?;
            if !motion.sane() {
                return Err(format!(
                    "{mo}: numbers no motion can have, or not the same number of joints in every frame"
                )
                .into());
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
        }
        "pose" => {
            let out = file(2);
            let mut script = make::Script::read(file(1))?;
            if script.recording.is_some() {
                return Err("`pose` draws the keys one by one and takes no recording: use `move`".into());
            }
            let held = match &script.thing {
                Some(p) => Some(prop::attach(&mut m, &r, p)?),
                None => None,
            };
            script.furnish(&mut m, &r)?;
            let make::Script { mut keys, thing, .. } = script;
            places::find(&m, &r, &mut keys)?;
            let solved = fill::solve_keys(&keys);
            let mo = motion::Motion {
                fps: 1.0,
                roles: solve::roles(),
                rest: solve::rest(),
                hip_height: 1.0,
                root: solved.iter().map(|s| s.root.to_array()).collect(),
                rotations: solved.iter().map(|s| s.world.iter().map(|q| q.to_array()).collect()).collect(),
                contacts: Vec::new(),
                near: Vec::new(),
                down: Vec::new(),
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
            let all: Vec<_> =
                clip.frames.par_iter().map(|p| check::run(&m, &r, &clip.with(vec![p.clone()]), &body)).collect();
            for (i, found) in all.into_iter().enumerate() {
                if !found.is_empty() {
                    say!("pose {i}");
                    report(&found, 1.0);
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
                        shots.resize_with(shots.len().next_multiple_of(clip.frames.len().min(6)), || {
                            render::blank(300, 360)
                        });
                    }
                }
                render::save(&render::sheet(&shots, clip.frames.len().min(6)), Path::new(p))?;
                say!("{p}: every pose from the front and from 60 degrees");
            }
        }
        "move" => {
            let out = file(2);
            let mut script = make::Script::read(file(1))?;
            if let Some(w) = a.maybe("off") {
                script.off.add(w.split(','))?;
            }
            let held = match &script.thing {
                Some(p) => Some(prop::attach(&mut m, &r, p)?),
                None => None,
            };
            let recorded = script.record(file(1))?;
            // A recording is the work of somebody, and only this script knows that it is read. A model that carries its own may get its new clip.
            if let Some(w) = script.recording.as_ref().filter(|w| !w.file.starts_with(people::INSIDE)) {
                let own = |p: &Path| p.canonicalize().ok();
                if own(Path::new(&w.file)) != own(model) {
                    files::target(Path::new(out), kinds(".glb"), &[model, Path::new(&w.file)])?;
                }
            }
            script.furnish(&mut m, &r)?;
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
                    Some((part(&m, &r, n)?, t.parse::<f32>().map_err(|_| format!("--why: '{t}' is no second"))?))
                }
            };
            let wish = make::Wish {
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
            };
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
                    say!(
                        "  more time would make it longer than the 10 s the motion brain can think of; it stays as it is"
                    );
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
            for n in &made.notes {
                say!("  {n}");
            }
            made.clip.name = a.text("name").cloned().unwrap_or_else(|| {
                Path::new(out).file_stem().map_or("move".into(), |s| s.to_string_lossy().into_owned())
            });
            export::save(model, Path::new(out), &m, std::slice::from_ref(&made.clip))?;
            say!(
                "{out}: {:.2} s, {} frames; {}; {} chains of hair and cloth; {} ms in all",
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
            report(&made.found, made.clip.fps);
            if !made.found.is_empty() {
                say!(
                    "  {} left that a viewer may see. Change what they name and run again{}; hair by a centimetre or two is hardly seen",
                    if made.found.len() == 1 {
                        "1 flaw is".to_owned()
                    } else {
                        format!("{} flaws are", made.found.len())
                    },
                    if made.takes.len() > 1 {
                        format!(", or try --seed {}", a.num("seed", 1.0) as u64 + 1)
                    } else {
                        String::new()
                    }
                );
            }
            if let Some(p) = a.text("show") {
                overview(&m, &r, &made.clip, &made.keys, &made.found, Path::new(p))?;
                say!(
                    "{p}: frames of the motion, red time = a key; then the keys from the front; then the worst places from two sides, numbered as above"
                );
            }
        }
        "walk" => {
            let out = file(1);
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
            report(&check::run(&m, &r, &clip, &body), clip.fps);
        }
        "face" => {
            let out = file(2);
            let f: face::Face = files::json(Path::new(file(1)))?;
            let mut clip = if m.clips.is_empty() {
                let n = memory::frames(a.num("time", 4.0), 30.0, m.nodes.len())?;
                model::Clip::new("face", 30.0, vec![m.rest(); n])
            } else {
                pick(&m, a.text("clip"))?.clone()
            };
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
                    "nothing in this face can move: it has neither shapes nor eyes on bones, so no file was written"
                        .into(),
                );
            }
            export::save(model, Path::new(out), &m, &[clip])?;
            say!("{out}: {} ms", t.elapsed().as_millis());
        }
        "fix" => {
            let out = file(1);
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
                if let Some((_, n)) = style::act(
                    &m,
                    &r,
                    &mut clip,
                    &mut [],
                    &whole,
                    &[None, Some(1.0)],
                    &style::Style::even(a.num("snap", 0.0)),
                ) {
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
        }
        "check" => {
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
                    let shots = worst(&m, &r, c, &h, a.num("count", 8.0) as usize, a.num("span", 0.24), 330);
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
                            c.name
                                .chars()
                                .take(40)
                                .map(|x| if x.is_alphanumeric() { x } else { '_' })
                                .collect::<String>(),
                            out.extension().unwrap_or("png".as_ref()).to_string_lossy()
                        ))
                    };
                    render::save(&render::sheet(&shots, 4.min(shots.len())), &to)?;
                    if !a.on("json") {
                        say!("{}: numbered as above, each from two sides", to.display());
                    }
                }
            }
        }
        "sheet" => {
            let out = file(1);
            let c = pick(&m, a.text("clip"))?;
            let n = (a.num("count", 18.0) as usize).clamp(1, c.frames.len());
            let s = camera(c, 260, 300)?;
            let shots: Vec<_> = (0..n)
                .into_par_iter()
                .map(|i| {
                    let f = i * (c.frames.len() - 1) / (n - 1).max(1);
                    let mut v = view(&m, &r, &c.frames[f], s);
                    render::label(&mut v, &format!("{:.2}s", begin + f as f32 / c.fps), false);
                    v
                })
                .collect();
            render::save(&render::sheet(&shots, 6.min(n)), Path::new(out))?;
            say!("{out}: {n} of {} frames of '{}', {} ms", c.frames.len(), c.name, t.elapsed().as_millis());
        }
        "film" => {
            let out = file(1);
            let c = pick(&m, a.text("clip"))?;
            let step = (c.fps / 30.0).round().max(1.0) as usize;
            let picked: Vec<&model::Pose> = c.frames.iter().step_by(step).collect();
            if picked.len() > 1800 {
                return Err("a film may have 1800 frames: cut it with --from and --to".into());
            }
            let s = camera(c, 400, 480)?;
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
                        let mut px: Vec<u8> =
                            v.rgb.as_chunks().0.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect();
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
        }
        _ => unreachable!("every command of the table is handled"),
    }
    Ok(())
}

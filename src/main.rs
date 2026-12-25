/// Prints a line; a reader that went away is not an error.
macro_rules! say { ($($x:tt)*) => {{ use std::io::Write; let _ = writeln!(std::io::stdout(), $($x)*); }} }

mod air;
mod arms;
mod balance;
mod band;
mod check;
mod cloth;
mod demo;
mod export;
mod face;
mod feet;
mod field;
mod fill;
mod gait;
mod hand;
mod limb;
mod mcp;
mod memory;
mod model;
mod motion;
mod prop;
mod render;
mod rhythm;
mod rig;
mod solve;
mod touch;
mod whole;
use glam::Vec3;
use rayon::prelude::*;
use std::{path::Path, time::Instant};

const HELP: &str = "livebone <command>
  look  <model.glb> [out.png]                       four views of the rest pose
  rig   <model.glb>                                 what every bone is for
  pose  <model.glb> <keys.json> <out.glb>           whole poses from a few hints, one frame per key
  move  <model.glb> <keys.json> <out.glb> [--brain 127.0.0.1:8791] [--seed 1] [--takes 1] [--steps 12] [--follow 4] [--snap 0..1]
                                                    a full motion through the keys
  face  <model.glb> <face.json> <out.glb> [--time 4] moods, gaze, blinking and lips, over a clip or over the rest pose
  walk  <model.glb> <out.glb> [--gait walk|trot|gallop] [--speed 1] [--time 3] [--seed 1]   any number of legs
  mcp   <folder>                                    serve these commands to an agent over stdio, inside one folder
  demo  <dog|spider> <out.glb>                      a simple rigged creature to try things on
  apply <model.glb> <motion.json> <out.glb>         put a motion on this model
  fix   <model.glb> <out.glb> [--hands fist] [--snap 0..1]  clean an existing clip: feet, elbows, snaps, hair and cloth
  check <model.glb> [--json]                        sliding, falling over, jumps, anything passing through anything; --show <out.png> takes the worst places close up
  sheet <model.glb> <out.jpg> [--count 16]          frames of a clip side by side
  film  <model.glb> <out.gif>                       the clip as a moving picture
        both take --clip <name>  --yaw 60  --pitch 5  --at <bone or role>  --span <share of the height>
        check, sheet and film also take --from and --to in seconds";
#[global_allocator]
static HEAP: memory::Capped = memory::Capped;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn main() {
    memory::read_limit();
    if let Err(e) = run() { eprintln!("error: {e}"); std::process::exit(1); }
}

/// Keys and the thing to hold, from a list of keys or from {"prop": ..., "keys": [...]}.
fn script(path: &str) -> Res<(Vec<solve::Key>, Option<prop::Prop>, Option<face::Face>)> {
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
    // Parsed piece by piece so that a typo is named instead of "did not match any variant".
    let (keys, prop, face) = if raw.is_array() { (raw, None, None) } else { (raw["keys"].clone(), raw.get("prop").cloned(), raw.get("face").cloned()) };
    let mut keys: Vec<solve::Key> = serde_json::from_value(keys)?;
    if keys.is_empty() { return Err("there are no keys".into()); }
    let prop: Option<prop::Prop> = prop.map(serde_json::from_value).transpose()?;
    if let Some(p) = &prop {
        for k in &mut keys {
            k.left_blade = p.hand == 'l';
            let g = format!("grip:{}", p.radius);
            if p.hand == 'r' || p.second.is_some() { k.grip_r = Some(g.clone()); }
            if p.hand == 'l' || p.second.is_some() { k.grip_l = Some(g); }
        }
    }
    Ok((keys, prop, face.map(serde_json::from_value).transpose()?))
}

/// What the camera follows: the whole body, or one part of it close up.
#[derive(Clone, Copy)]
struct Shot { yaw: f32, pitch: f32, at: Option<usize>, span: f32, w: usize, h: usize }

fn view(m: &model::Model, r: &rig::Rig, p: &model::Pose, s: Shot) -> render::Canvas {
    let front = r.forward.x.atan2(r.forward.z).to_degrees();
    let w = m.world(p);
    let c = w[r.roles["hips"]].w_axis;
    let center = match s.at { Some(b) => w[b].w_axis.truncate(), None => { let rest = m.world(&m.rest())[r.roles["hips"]].w_axis; Vec3::new(c.x, rest.y, c.z) + r.center } };
    render::draw(m, p, render::Camera { yaw: front + s.yaw, pitch: s.pitch, center, height: r.size * s.span, floor: r.floor }, s.w, s.h)
}

fn pick<'a>(m: &'a model::Model, name: Option<&String>) -> Res<&'a model::Clip> {
    // Files often carry empty side clips: without a name take the one that moves the most bones.
    let moves = |c: &model::Clip| (0..m.nodes.len()).filter(|i| m.is_bone[*i] && c.frames.iter().any(|p| p.local[*i].r.angle_between(m.nodes[*i].rest.r) > 0.01)).count();
    let c = match name { None => m.clips.iter().rev().max_by_key(|c| moves(c)), Some(n) => m.clips.iter().find(|c| &c.name == n).or_else(|| n.parse::<usize>().ok().and_then(|i| m.clips.get(i))) };
    c.ok_or_else(|| format!("no such clip; this file has: {}", m.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")).into())
}

/// With --trace every step says how long it took and what is the sharpest turn after it.
struct Trace { on: bool, at: std::cell::Cell<Instant> }
impl Trace {
    fn step(&self, what: &str, m: &model::Model, r: &rig::Rig, c: Option<&model::Clip>) {
        if !self.on { return; }
        let ms = self.at.get().elapsed().as_millis();
        let sharp = c.and_then(|c| check::sharpest(m, r, c)).map_or(String::new(), |(role, f, d)| format!("sharpest {role} {d:.0} deg at frame {f}"));
        say!("  trace: {what:<14} {ms:>5} ms   {sharp}");
        self.at.set(Instant::now());
    }
}

fn report(p: &[check::Problem]) {
    if p.is_empty() { say!("  check: clean"); }
    for x in p { say!("  check: frame {:>3}  {} {}{} {:.1} {}{}  ({})", x.frame, x.part, x.what, x.into.as_ref().map_or(String::new(), |b| format!(" {b}")), x.amount, x.unit, if x.frames > 1 { format!(", {} frames", x.frames) } else { String::new() }, x.hint); }
}

/// Hand shapes named in the keys, blended in between. Unnamed hands stay relaxed.
fn hands(m: &model::Model, r: &rig::Rig, c: &mut model::Clip, keys: &[solve::Key]) -> Res<()> {
    for s in ['l', 'r'] {
        let Some(h) = hand::Hand::of(m, r, s) else { continue };
        let mut last = "relaxed".to_owned();
        let mut shapes = Vec::new();
        for k in keys {
            if let Some(g) = if s == 'l' { &k.grip_l } else { &k.grip_r } { last = g.clone(); }
            let mut p = m.rest();
            match last.strip_prefix("grip:") {
                Some(cm) => h.grip(m, &mut p, cm.parse::<f32>().ok().filter(|r| (0.1..=15.0).contains(r)).ok_or_else(|| format!("grip radius '{cm}' must be a number of cm from 0.1 to 15"))? / 100.0),
                None => h.shape(m, &mut p, &last)?,
            }
            shapes.push(p);
        }
        let bones: Vec<usize> = r.roles.iter().filter(|(n, _)| n.ends_with(&format!(".{s}")) && ["thumb", "index", "middle", "ring", "little"].iter().any(|f| n.starts_with(f))).map(|x| *x.1).collect();
        for (f, p) in c.frames.iter_mut().enumerate() {
            let t = f as f32 / c.fps + keys[0].t;
            let i = keys.partition_point(|k| k.t <= t + 1e-4).clamp(1, keys.len().max(2) - 1) - 1;
            let j = (i + 1).min(keys.len() - 1);
            let u = if i == j { 0.0 } else { ((t - keys[i].t) / (keys[j].t - keys[i].t)).clamp(0.0, 1.0) };
            let u = u * u * (3.0 - 2.0 * u);
            for &b in &bones { p.local[b].r = shapes[i].local[b].r.slerp(shapes[j].local[b].r, u); }
        }
    }
    Ok(())
}

fn run() -> Res<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [cmd, file, rest @ ..] = a.as_slice() else { say!("{HELP}"); return Ok(()) };
    if cmd == "mcp" { return mcp::serve(file); }
    if cmd == "demo" { demo::write(file, Path::new(rest.first().ok_or("demo needs <out.glb>")?))?; return Ok(()); }
    let t = Instant::now();
    let trace = Trace { on: a.iter().any(|x| x == "--trace"), at: std::cell::Cell::new(t) };
    let mut m = model::Model::load(Path::new(file))?;
    let r = match rig::Rig::detect(&m) { Ok(r) => r, Err(_) if cmd == "look" => rig::Rig::none(&m), Err(e) => return Err(e.into()) };
    let opt = |n: &str| rest.iter().position(|a| a == n).and_then(|i| rest.get(i + 1));
    let num = |n: &str, d: f32| opt(n).and_then(|x| x.parse().ok()).unwrap_or(d);
    let at = match opt("--at") { Some(n) => Some(r.get(n).or_else(|| m.find(n)).ok_or_else(|| format!("no bone or role '{n}'"))?), None => None };
    // --from and --to cut every clip before anything else happens to it, in seconds.
    let (from, to) = (num("--from", 0.0), num("--to", f32::MAX));
    for c in &mut m.clips {
        let a = ((from * c.fps) as usize).min(c.frames.len() - 1);
        let b = ((to * c.fps).min(1e6) as usize + 1).clamp(a + 1, c.frames.len());
        c.frames = c.frames[a..b].to_vec();
    }
    let shot = |w: usize, h: usize| Shot { yaw: num("--yaw", 60.0), pitch: num("--pitch", 5.0), at, span: num("--span", if at.is_some() { 0.3 } else { 1.25 }), w, h };
    if let Some(x) = rest.first().filter(|x| x.starts_with("--") && *x != "--json" && !matches!(cmd.as_str(), "look" | "check" | "rig")) { return Err(format!("expected a file name before {x}").into()); }
    match cmd.as_str() {
        "look" => {
            let shots: Vec<_> = [0.0, 45.0, 90.0, 180.0].iter().map(|&y| view(&m, &r, &m.rest(), Shot { yaw: y, ..shot(480, 560) })).collect();
            let out = rest.first().map(String::as_str).filter(|x| !x.starts_with("--")).unwrap_or("look.png");
            render::save(&render::sheet(&shots, 4), Path::new(out))?;
            say!("{out}: front, 45, left side, back; {} clips; {} ms", m.clips.len(), t.elapsed().as_millis());
        }
        "rig" => {
            say!("{}: height {:.2} m, pelvis at {:.2} m, faces {:?}, {} legs", r.kind, r.height, r.hip_height, r.forward.to_array().map(|x| x.round()), r.legs.len());
            for (role, i) in &r.roles { say!("  {role:<12} {}", m.nodes[*i].name); }
            say!("  followers    {}", r.loose.iter().map(|i| m.nodes[*i].name.as_str()).collect::<Vec<_>>().join(" "));
        }
        "apply" => {
            let [mo, out, ..] = rest else { return Err("apply needs <motion.json> <out.glb>".into()) };
            let motion: motion::Motion = serde_json::from_slice(&std::fs::read(mo)?)?;
            let name = Path::new(mo).file_stem().and_then(|s| s.to_str()).unwrap_or("motion").to_owned();
            let clip = motion::apply(&m, &r, &motion, &name)?;
            let missing: Vec<_> = motion.roles.iter().filter(|x| r.get(x).is_none()).cloned().collect();
            export::save(Path::new(file), Path::new(out), &m, std::slice::from_ref(&clip))?;
            say!("{out}: '{}' {} frames at {} fps, {} ms{}", clip.name, clip.frames.len(), clip.fps, t.elapsed().as_millis(),
                if missing.is_empty() { String::new() } else { format!("; this rig has no {}", missing.join(", ")) });
        }
        "pose" => {
            let [keys, out, ..] = rest else { return Err("pose needs <keys.json> <out.glb>".into()) };
            let (keys, thing, mood) = script(keys)?;
            let _ = &mood;
            let held = match &thing { Some(p) => Some(prop::attach(&mut m, &r, p)?), None => None };
            let t1 = Instant::now();
            let solved = fill::solve_keys(&keys);
            let spent = t1.elapsed();
            for (k, s) in keys.iter().zip(&solved) {
                if !s.misses.is_empty() { say!("  t={}: cannot reach {}", k.t, s.misses.iter().map(|(r, e)| format!("{r} by {:.0} cm", e * 100.0)).collect::<Vec<_>>().join(", ")); }
            }
            let mo = motion::Motion { fps: 1.0, roles: solve::roles(), rest: solve::rest(), hip_height: 1.0,
                root: solved.iter().map(|s| s.root.to_array()).collect(), rotations: solved.iter().map(|s| s.world.iter().map(|q| q.to_array()).collect()).collect(), contacts: Vec::new() };
            let mut clip = motion::apply(&m, &r, &mo, "keys")?;
            let mut timed = keys.clone();
            for (i, k) in timed.iter_mut().enumerate() { k.t = i as f32; }
            hands(&m, &r, &mut clip, &timed)?;
            if let (Some(p), Some(node)) = (&thing, held) { prop::second_hand(&m, &r, &mut clip, p, node)?; }
            export::save(Path::new(file), Path::new(out), &m, &[clip])?;
            say!("{out}: {} poses solved in {} ms", keys.len(), spent.as_millis());
        }
        "move" => {
            let [keys, out, ..] = rest else { return Err("move needs <keys.json> <out.glb>".into()) };
            let (keys, thing, mood) = script(keys)?;
            let held = match &thing { Some(p) => Some(prop::attach(&mut m, &r, p)?), None => None };
            let poses = fill::solve_keys(&keys);
            for (k, s) in keys.iter().zip(&poses) {
                if !s.misses.is_empty() { say!("  t={}: cannot reach {}", k.t, s.misses.iter().map(|(r, e)| format!("{r} by {:.0} cm", e * 100.0)).collect::<Vec<_>>().join(", ")); }
            }
            let o = fill::Options { seed: num("--seed", 1.0) as u64, takes: (num("--takes", 3.0) as usize).clamp(1, 12), steps: num("--steps", 12.0) as u32, follow: num("--follow", 1.0), brain: opt("--brain").cloned() };
            trace.step("load, keys", &m, &r, None);
            let body = touch::Body::of(&m, &r);
            trace.step("body", &m, &r, None);
            let fields = field::Fields::of(&m, &r, &body);
            trace.step("fields", &m, &r, None);
            let (takes, note) = fill::fill(&keys, &poses, &o)?;
            trace.step("brain", &m, &r, None);
            // Several takes of one idea: the one with the fewest and smallest problems wins.
            let mut best: Option<(f32, usize, model::Clip, usize, Vec<check::Problem>, Vec<String>)> = None;
            let many = takes.len() > 1;
            for (i, mo) in takes.into_iter().enumerate() {
                let mut clip = motion::apply(&m, &r, &mo, "move")?;
                trace.step("apply", &m, &r, Some(&clip));
                arms::unsnap(&m, &r, &mut clip);
                hands(&m, &r, &mut clip, &keys)?;
                let mut told = fill::told(&keys, clip.frames.len());
                let marks: Vec<usize> = keys.iter().map(|k| (((k.t - keys[0].t) * fill::FPS).round() as usize).min(clip.frames.len() - 1)).collect();
                feet::steps(&m, &r, &clip, &marks, &mut told);
                if let (Some(p), Some(node)) = (&thing, held) { prop::second_hand(&m, &r, &mut clip, p, node)?; }
                let mut plan = whole::plan(&m, &r, &keys, &marks, Vec3::from(mo.root[0]), held);
                plan.stand(feet::stands(&m, &r, &clip, &mo.contacts, &told), r.floor, r.height / 1.65);
                if let (Some(p), Some(node)) = (&thing, held) { plan.second = whole::Second::of(&m, &r, p, node); }
                trace.step("plan", &m, &r, Some(&clip));
                let mut notes = whole::solve(&m, &r, &mut clip, &body, &fields, &plan);
                trace.step("whole", &m, &r, Some(&clip));
                let snap = num("--snap", 0.0);
                if snap > 0.0 {
                    let at = rhythm::snap(&m, &r, &mut clip, snap);
                    notes.push(format!("keys now at {}", marks.iter().map(|k| format!("{:.2}", at[*k] / clip.fps + keys[0].t)).collect::<Vec<_>>().join(", ")));
                }
                notes.extend({ let mut f = mood.clone().unwrap_or_default(); f.shift(-keys[0].t); face::act(&m, &r, &mut clip, &f)? });
                let chains = cloth::follow(&m, &r, &mut clip, false, &body, &fields);
                trace.step("face, cloth", &m, &r, Some(&clip));
                let found = check::run(&m, &r, &clip, &body);
                trace.step("check", &m, &r, None);
                let score: f32 = found.iter().map(|p| p.weight()).sum();
                if many { say!("  take {}: {score:.1}", i + 1); }
                if best.as_ref().is_none_or(|b| score < b.0) { best = Some((score, i + 1, clip, chains, found, notes)); }
            }
            let (_, take, clip, chains, found, notes) = best.ok_or("no take was made")?;
            if many { say!("  kept take {take}"); }
            for n in notes { say!("  {n}"); }
            export::save(Path::new(file), Path::new(out), &m, std::slice::from_ref(&clip))?;
            say!("{out}: {:.2} s, {} frames; {note}; {chains} chains of hair and cloth; {} ms in all", clip.frames.len() as f32 / clip.fps, clip.frames.len(), t.elapsed().as_millis());
            report(&found);
        }
        "walk" => {
            let out = rest.first().ok_or("walk needs <out.glb>")?;
            let o = gait::Walk { gait: opt("--gait").cloned().unwrap_or_else(|| "walk".into()), speed: num("--speed", 1.0), time: num("--time", 3.0), seed: num("--seed", 1.0) as u64 };
            let mut clip = gait::walk(&m, &r, &o)?;
            feet::plant(&m, &r, &mut clip, &[], &[], &[], false);
            let body = touch::Body::of(&m, &r);
            let fields = field::Fields::of(&m, &r, &body);
            let chains = cloth::follow(&m, &r, &mut clip, false, &body, &fields);
            export::save(Path::new(file), Path::new(out), &m, std::slice::from_ref(&clip))?;
            say!("{out}: {} on {} legs, {} followers, {} ms", o.gait, r.legs.len(), chains, t.elapsed().as_millis());
        }
        "face" => {
            let [spec, out, ..] = rest else { return Err("face needs <face.json> <out.glb>".into()) };
            let f: face::Face = serde_json::from_slice(&std::fs::read(spec)?)?;
            let mut clip = if m.clips.is_empty() {
                let n = memory::frames(num("--time", 4.0), 30.0, m.nodes.len())?;
                model::Clip { name: "face".into(), fps: 30.0, frames: vec![m.rest(); n] }
            } else { let c = pick(&m, opt("--clip"))?; model::Clip { name: c.name.clone(), fps: c.fps, frames: c.frames.clone() } };
            for n in face::act(&m, &r, &mut clip, &f)? { say!("  {n}"); }
            export::save(Path::new(file), Path::new(out), &m, &[clip])?;
            say!("{out}: {} ms", t.elapsed().as_millis());
        }
        "fix" => {
            let out = rest.first().ok_or("fix needs <out.glb>")?;
            let c = pick(&m, opt("--clip"))?;
            let body = touch::Body::of(&m, &r);
            let before = check::run(&m, &r, c, &body).len();
            let mut clip = model::Clip { name: c.name.clone(), fps: c.fps, frames: c.frames.clone() };
            let looped = limb::is_loop(c);
            trace.step("load, check", &m, &r, Some(&clip));
            arms::unsnap(&m, &r, &mut clip);
            if let Some(shape) = opt("--hands") {
                let k = solve::Key { grip_l: Some(shape.clone()), grip_r: Some(shape.clone()), ..Default::default() };
                hands(&m, &r, &mut clip, &[k.clone(), solve::Key { t: 1e6, ..k }])?;
            }
            let fields = field::Fields::of(&m, &r, &body);
            trace.step("fields", &m, &r, None);
            let notes = if looped { whole::solve_loop(&m, &r, &mut clip, &body, &fields) } else {
                let mut plan = whole::Plan::default();
                plan.stand(feet::stands(&m, &r, &clip, &[], &[]), r.floor, r.height / 1.65);
                whole::solve(&m, &r, &mut clip, &body, &fields, &plan)
            };
            for n in notes { say!("  {n}"); }
            trace.step("whole", &m, &r, Some(&clip));
            if !looped { rhythm::snap(&m, &r, &mut clip, num("--snap", 0.0)); }
            if looped { limb::close_loop(&mut clip); }
            cloth::follow(&m, &r, &mut clip, looped, &body, &fields);
            if looped { limb::close_loop(&mut clip); }
            export::save(Path::new(file), Path::new(out), &m, std::slice::from_ref(&clip))?;
            trace.step("cloth, save", &m, &r, Some(&clip));
            let found = check::run(&m, &r, &clip, &body);
            say!("{out}: {before} problems before, {} after, {} ms{}", found.len(), t.elapsed().as_millis(), if looped { "; kept as a loop" } else { "" });
            report(&found);
        }
        "check" => {
            let body = touch::Body::of(&m, &r);
            for c in m.clips.iter().filter(|c| opt("--clip").is_none_or(|n| *n == c.name)) {
                let h = check::run(&m, &r, c, &body);
                if rest.iter().any(|x| x == "--json") { say!("{}", serde_json::json!({"clip": c.name, "problems": h})); }
                else { say!("{} ({} frames): {} problems", c.name, c.frames.len(), h.len()); report(&h); }
                if let Some(out) = opt("--show") {
                    // The worst places close up, each from two sides, with a mark on the spot.
                    let front = r.forward.x.atan2(r.forward.z).to_degrees();
                    let shots: Vec<_> = h.iter().take(num("--count", 8.0) as usize).flat_map(|x| {
                        let p = &c.frames[x.frame];
                        let hip = m.world(p)[r.roles["hips"]].w_axis.truncate();
                        let d = x.at - hip;
                        let yaw = d.x.atan2(d.z).to_degrees();
                        let yaw = if Vec3::new(d.x, 0.0, d.z).length() < 0.04 * r.height { front } else { yaw };
                        [-35.0f32, 35.0].map(|a| {
                            let mut s = render::draw(&m, p, render::Camera { yaw: yaw + a, pitch: 8.0, center: x.at, height: r.height * num("--span", 0.24), floor: r.floor }, 330, 330);
                            render::ring(&mut s, 165, 165, 26);
                            s
                        })
                    }).collect();
                    if !shots.is_empty() { render::save(&render::sheet(&shots, 6.min(shots.len())), Path::new(out))?; }
                }
            }
        }
        "sheet" => {
            let out = rest.first().ok_or("sheet needs <out.jpg>")?;
            let c = pick(&m, opt("--clip"))?;
            let n = (num("--count", 16.0) as usize).clamp(1, c.frames.len().min(240));
            let shots: Vec<_> = (0..n).into_par_iter().map(|i| view(&m, &r, &c.frames[i * (c.frames.len() - 1) / n.max(2).saturating_sub(1).max(1)], shot(250, 300))).collect();
            render::save(&render::sheet(&shots, 8), Path::new(out))?;
            say!("{out}: {n} of {} frames, {} ms", c.frames.len(), t.elapsed().as_millis());
        }
        "film" => {
            let out = rest.first().ok_or("film needs <out.gif>")?;
            let c = pick(&m, opt("--clip"))?;
            let step = (c.fps / 30.0).round().max(1.0) as usize;
            let picked: Vec<&model::Pose> = c.frames.iter().step_by(step).collect();
            if picked.len() > 1800 { return Err("a film may have 1800 frames: cut it with --from and --to".into()); }
            let mut enc = image::codecs::gif::GifEncoder::new_with_speed(std::fs::File::create(out)?, 20);
            enc.set_repeat(image::codecs::gif::Repeat::Infinite)?;
            let delay = image::Delay::from_numer_denom_ms((1000.0 * step as f32 / c.fps) as u32, 1);
            for part in picked.chunks(64) {
                let shots: Vec<_> = part.par_iter().map(|p| view(&m, &r, p, shot(400, 480))).collect();
                for s in shots {
                    let img = image::RgbImage::from_raw(s.w as u32, s.h as u32, s.rgb).ok_or("frame size")?;
                    enc.encode_frame(image::Frame::from_parts(image::DynamicImage::ImageRgb8(img).to_rgba8(), 0, 0, delay))?;
                }
            }
            say!("{out}: {} ms", t.elapsed().as_millis());
        }
        _ => return Err(format!("unknown command '{cmd}'\n{HELP}").into()),
    }
    Ok(())
}

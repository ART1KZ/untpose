//! A small MCP server over stdio. Its tools are the commands of the shell, taken from the same table, so that nothing a command can do is
//! missing here: every call runs the command and answers with its text and a picture.
use crate::cli::{self, Command, Kind};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{BufRead, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

/// Where the picture of an answer comes from.
enum Seen {
    Nothing,
    /// The command draws it itself.
    Show,
    /// It is what the command makes.
    Made,
    /// Another command draws what was made.
    By(&'static [&'static str]),
}
use Seen::*;

const TOOLS: [(&str, Seen); 13] = [
    ("guide", Nothing),
    ("example", Nothing),
    ("look", Made),
    ("carry", By(&["look"])),
    ("move", Show),
    ("pose", Show),
    ("fix", By(&["sheet"])),
    ("check", Show),
    ("sheet", Made),
    ("film", By(&["sheet", "--count", "12"])),
    ("face", By(&["sheet", "--at", "head", "--yaw", "15", "--count", "12"])),
    ("walk", By(&["sheet", "--yaw", "80"])),
    ("demo", By(&["look"])),
];
/// Options for the hands of a person at a shell, and what this server fills in itself.
const HIDDEN: [&str; 4] = ["show", "trace", "brain", "json"];
/// Options that name a file: it lies in the served folder like all others.
const FILES: [&str; 1] = ["like"];

/// The name a file has in a call: "model.glb" is `model`. Pictures are answered and not saved.
fn slot(f: &str) -> Option<String> {
    let f = f.trim_matches(['[', ']']);
    if f.ends_with(".jpg") || f.ends_with(".png") {
        return None;
    }
    Some(if f.contains('|') { "kind".into() } else { f.split('.').next().unwrap_or(f).to_owned() })
}

/// What a script holds beside the keys.
fn field(name: &str) -> Value {
    match name {
        "keys" => {
            json!({"type": "array", "items": {"type": "object"}, "description": "key poses, see the tool `guide`; every field but t is optional and what is left out is invented"})
        }
        "prop" => {
            json!({"type": "object", "description": "a thing in the hand: kind blade|stick, length, radius, handle, second (cm), hand l|r; or bone and hand for one the model holds"})
        }
        "face" => {
            json!({"type": "object", "description": "moods [{t, mood, strength}], gaze [{t, to: [left, up] degrees}], say [{t, text}], anime 0..1"})
        }
        "breath" => {
            json!({"type": "array", "items": {"type": "object"}, "description": "[{t, breath: calm|deep|fast|pant|gasp|hold|out|sigh|sob|laugh, strength}]"})
        }
        "soft" => {
            json!({"type": "number", "description": "how much chest and belly swing after the body, 0..1; 1 by default"})
        }
        "loop" => {
            json!({"type": ["boolean", "number"], "description": "the clip ends as it begins: seconds of one round, or true when the last key only tells the time"})
        }
        "off" => {
            json!({"type": "array", "items": {"enum": ["breath", "blink", "hair", "cloth", "soft", "wrists"]}, "description": "what is left alone although it comes by itself"})
        }
        "room" => {
            json!({"type": "array", "items": {"type": "object"}, "description": "boxes around the body: [{name, size: [wide, high, deep], at: [x, z], up, yaw, path: [{t, at, up, yaw}], keep}]; feet stand on them, a pelvis over one sits on it, hands touch it by its name"})
        }
        "about" => json!({"type": "string", "description": "a note for people"}),
        "recording" => {
            json!({"type": "object", "description": "a recorded person moves the body: file (BVH, GLB or VRM in the folder), clip, from, to, mirror, head"})
        }
        _ => {
            json!({"type": ["string", "object"], "description": "anime, heavy, gentle or your own numbers, see the guide"})
        }
    }
}

fn tool(c: &Command) -> Value {
    let mut props = serde_json::Map::new();
    let mut need: Vec<String> = Vec::new();
    for f in c.files {
        let Some(name) = slot(f) else { continue };
        if !f.starts_with('[') {
            need.push(name.clone());
        }
        if f.ends_with("keys.json") {
            for x in crate::script::FIELDS {
                props.insert(x.into(), field(x));
            }
            continue;
        }
        let about = match name.as_str() {
            "face" => {
                props.insert(name, field("face"));
                continue;
            }
            "name" => {
                props.insert(name, json!({"enum": crate::guide::EXAMPLES.iter().map(|e| e.0).chain(crate::people::PIECES.iter().map(|p| p.name)).collect::<Vec<_>>()}));
                continue;
            }
            "kind" => {
                props.insert(name, json!({"enum": f.split('|').collect::<Vec<_>>()}));
                continue;
            }
            "out" => format!("{} to write, in the folder", f.rsplit('.').next().unwrap_or("").to_uppercase()),
            "thing" => "GLB of the thing".into(),
            _ => "GLB or VRM in the folder".to_owned(),
        };
        props.insert(name, json!({"type": "string", "description": about}));
    }
    for o in c
        .opts
        .iter()
        .flat_map(|o| o.iter())
        .filter(|o| !HIDDEN.contains(&o.name) && !props.contains_key(o.name))
        .collect::<Vec<_>>()
    {
        props.insert(
            o.name.into(),
            match o.kind {
                Kind::Flag => json!({"type": "boolean", "description": o.about}),
                Kind::Number(..) => json!({"type": "number", "description": o.about}),
                Kind::Text(t) => json!({"type": "string", "description": format!("{t}: {}", o.about)}),
            },
        );
    }
    // A recording can do without keys.
    need.retain(|n| n != "keys");
    json!({"name": c.name, "description": c.about, "inputSchema": {"type": "object", "properties": props, "required": need, "additionalProperties": false}})
}

fn command(name: &str) -> Option<&'static Command> {
    cli::COMMANDS.iter().find(|c| c.name == name)
}

fn tools() -> Value {
    TOOLS.iter().filter_map(|t| command(t.0)).map(tool).collect()
}

/// Paths stay inside the folder the server was given.
fn inside(root: &Path, p: &str) -> Result<PathBuf, String> {
    let q = Path::new(p);
    if q.is_absolute()
        || q.components().any(|c| matches!(c, Component::ParentDir | Component::Prefix(_) | Component::RootDir))
    {
        return Err(format!("'{p}' must be a path inside the served folder"));
    }
    let full = root.join(q);
    // A link must not lead outside either.
    let near = full.ancestors().find(|a| a.symlink_metadata().is_ok()).ok_or("no such folder")?;
    let real = near.canonicalize().map_err(|e| e.to_string())?;
    if real.starts_with(root) { Ok(full) } else { Err(format!("'{p}' leads outside the served folder")) }
}

/// The same for a recording, which may also be one of the people inside the program.
fn recorded(root: &Path, p: &str) -> Result<PathBuf, String> {
    if p.starts_with(crate::people::INSIDE) { Ok(p.into()) } else { inside(root, p) }
}

/// The one command that runs at the moment, so that somebody who does not want it any more can end it.
#[derive(Default)]
struct Job {
    child: Mutex<Option<std::process::Child>>,
    id: Mutex<Option<Value>>,
    ended: AtomicBool,
}

/// Longer than this no command of this program works on anything sensible.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(900);

impl Job {
    /// `root` is the served folder: the script lies elsewhere for a moment, but what it names is looked for there.
    fn run(&self, me: &Path, root: &Path, args: &[String]) -> Result<String, String> {
        use std::process::{Command, Stdio};
        if self.ended.load(Relaxed) {
            return Err("cancelled".into());
        }
        let mut c = Command::new(me)
            .args(args)
            .env(ORPHAN, std::process::id().to_string())
            .env(crate::script::FOLDER, root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        // Both are read at once: a full pipe would stop the command.
        fn read(from: Option<impl std::io::Read + Send + 'static>) -> std::thread::JoinHandle<String> {
            std::thread::spawn(move || {
                let mut b = Vec::new();
                if let Some(mut f) = from {
                    let _ = f.read_to_end(&mut b);
                }
                String::from_utf8_lossy(&b).trim().to_owned()
            })
        }
        let (out, err) = (read(c.stdout.take()), read(c.stderr.take()));
        *lock(&self.child) = Some(c);
        let start = std::time::Instant::now();
        let status = loop {
            let mut child = lock(&self.child);
            let Some(c) = child.as_mut() else { return Err("cancelled".into()) };
            if self.ended.load(Relaxed) || start.elapsed() > PATIENCE {
                let _ = c.kill();
            }
            if let Some(s) = c.try_wait().map_err(|e| e.to_string())? {
                *child = None;
                break s;
            }
            drop(child);
            std::thread::sleep(std::time::Duration::from_millis(15));
        };
        let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
        if self.ended.load(Relaxed) {
            return Err("cancelled".into());
        }
        if status.success() {
            Ok(out)
        } else {
            Err(format!(
                "{}{}",
                if out.is_empty() { String::new() } else { format!("{out}\n") },
                if err.is_empty() { format!("the command ended with {status}") } else { err }
            ))
        }
    }
    fn end(&self) {
        self.ended.store(true, Relaxed);
        if let Some(c) = lock(&self.child).as_mut() {
            let _ = c.kill();
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The name under which a command is told whose child it is.
pub const ORPHAN: &str = "UNTPOSE_PARENT";

/// A command whose server was killed ends too, instead of working on for nobody. One that somebody has started from a shell goes on when that ends. On
/// Windows `tie_children` sees to it.
pub fn mind_the_parent() {
    #[cfg(unix)]
    if let Some(server) = std::env::var(ORPHAN).ok().and_then(|id| id.parse::<u32>().ok()) {
        std::thread::spawn(move || {
            while std::os::unix::process::parent_id() == server {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            std::process::exit(1);
        });
    }
}

/// On Windows everything a program starts can be tied to it: when the last handle of the job goes, so do they.
#[cfg(windows)]
fn tie_children() {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Limits {
        process_time: i64,
        job_time: i64,
        flags: u32,
        min: usize,
        max: usize,
        active: u32,
        affinity: usize,
        priority: u32,
        class: u32,
        io: [u64; 6],
        process_memory: usize,
        job_memory: usize,
        peak_process: usize,
        peak_job: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(a: *const c_void, name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(job: *mut c_void, class: i32, info: *const c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }
    const KILL_ON_CLOSE: u32 = 0x2000;
    // An update goes on without us: whoever asks for it may leave.
    const BREAKAWAY_OK: u32 = 0x800;
    let l = Limits { flags: KILL_ON_CLOSE | BREAKAWAY_OK, ..Default::default() };
    // SAFETY: plain calls of the system with a structure of its own layout; the handle is meant to live as long as the process.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if !job.is_null() && SetInformationJobObject(job, 9, (&raw const l).cast(), size_of::<Limits>() as u32) != 0 {
            AssignProcessToJobObject(job, GetCurrentProcess());
        }
    }
}
#[cfg(not(windows))]
fn tie_children() {}

/// This program. Asked once, before the first call: on Linux one that was replaced meanwhile is told the way to a file that is gone.
pub fn me() -> &'static Path {
    static ME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ME.get_or_init(|| std::env::current_exe().unwrap_or_else(|_| "untpose".into()))
}

fn call(root: &Path, job: &Job, name: &str, a: &Value) -> Result<Vec<Value>, String> {
    let (c, seen) = TOOLS
        .iter()
        .find(|t| t.0 == name)
        .and_then(|t| Some((command(t.0)?, &t.1)))
        .ok_or_else(|| format!("unknown tool '{name}'"))?;
    let empty = serde_json::Map::new();
    let given = a.as_object().unwrap_or(&empty);
    // What nobody knows is told and not dropped: an agent would wait for its effect.
    let form = tool(c);
    let known: Vec<&str> =
        form["inputSchema"]["properties"].as_object().into_iter().flatten().map(|x| x.0.as_str()).collect();
    if let Some(x) = given.keys().find(|x| !known.contains(&x.as_str())) {
        return Err(format!(
            "{name} knows no '{x}'{}; it has: {}",
            cli::near(x, known.iter().copied()).map_or(String::new(), |n| format!(", did you mean '{n}'?")),
            known.join(", ")
        ));
    }
    let run = |args: Vec<String>| job.run(me(), root, &args);
    let here = Temp::new()?;
    let (picture, spec) = (here.0.join("picture.jpg"), here.0.join("spec.json"));
    let text = |p: &Path| p.to_string_lossy().into_owned();
    let (mut args, mut out) = (vec![name.to_owned()], None);
    let mut told: Vec<String> = Vec::new();
    for f in c.files {
        let Some(slot) = slot(f) else {
            args.push(text(&picture));
            continue;
        };
        if f.ends_with(".json") {
            let mut body = json!({});
            if slot == "keys" {
                for x in crate::script::FIELDS {
                    if let Some(v) = given.get(x).filter(|v| !v.is_null()) {
                        body[x] = v.clone();
                        told.push(x.into());
                    }
                }
                // Who was recorded lies in the served folder or inside of the program.
                if let Some(file) = body["recording"]["file"].as_str().filter(|f| !f.starts_with(crate::people::INSIDE))
                {
                    inside(root, file)?;
                }
            } else {
                body = given.get(&slot).cloned().ok_or_else(|| format!("'{slot}' is missing"))?;
            }
            told.push(slot);
            std::fs::write(&spec, body.to_string()).map_err(|e| e.to_string())?;
            args.push(text(&spec));
            continue;
        }
        let v = given.get(&slot).and_then(Value::as_str);
        let Some(v) = v else {
            if f.starts_with('[') {
                continue;
            }
            return Err(format!(
                "'{slot}' is missing: {}",
                form["inputSchema"]["properties"][&slot]["description"].as_str().unwrap_or("a word from its list")
            ));
        };
        if slot == "kind" || slot == "name" {
            args.push(v.to_owned());
        } else {
            let p = inside(root, v)?;
            if slot == "out" {
                out = Some(p.clone());
            }
            args.push(text(&p));
        }
        told.push(slot);
    }
    // What a film was asked for is asked of the picture beside it as well. Only its height is that of one frame, and the picture has twelve.
    let mut beside = Vec::new();
    for (k, v) in given.iter().filter(|x| !told.contains(x.0) && !x.1.is_null()) {
        let v = match v {
            Value::Bool(false) => continue,
            Value::Bool(true) => None,
            Value::String(s) => Some(s.clone()),
            Value::Array(l) => Some(
                l.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned)).collect::<Vec<_>>().join(","),
            ),
            v => Some(v.to_string()),
        };
        let mut word = vec![format!("--{k}")];
        word.extend(match v {
            Some(p) if FILES.contains(&k.as_str()) => Some(text(&recorded(root, &p)?)),
            v => v,
        });
        if name == "film" && k != "size" {
            beside.extend(word.iter().cloned());
        }
        args.extend(word);
    }
    if matches!(seen, Show) {
        args.extend(["--show".into(), text(&picture)]);
    }
    let mut said = run(args)?;
    if name == "look" {
        said = format!(
            "{}\n{said}",
            run(vec!["rig".into(), text(&inside(root, given["model"].as_str().unwrap_or_default())?)])?
        );
    }
    if let By(view) = seen {
        // A film is looked at through the clip it shows.
        let of = if name == "film" {
            inside(root, given["model"].as_str().unwrap_or_default())?
        } else {
            out.ok_or("nothing was made")?
        };
        let mut args = vec![view[0].to_owned(), text(&of), text(&picture)];
        args.extend(view[1..].iter().map(|x| (*x).to_owned()));
        args.extend(beside);
        run(args)?;
    }
    let drawn = pictures(&here.0);
    if drawn.len() > MOST_PICTURES {
        said += &format!(
            "\nonly the first {MOST_PICTURES} of {} pictures are shown: name one clip to see its own",
            drawn.len()
        );
    }
    if let Some(line) = crate::update::news() {
        said += &format!("\n{line}");
    }
    let mut answer = vec![json!({"type": "text", "text": said})];
    for d in drawn.iter().take(MOST_PICTURES).filter_map(|p| std::fs::read(p).ok()) {
        answer.push(json!({"type": "image", "data": base64(&d), "mimeType": "image/jpeg"}));
    }
    Ok(answer)
}

/// Every picture is read by an agent before it answers.
const MOST_PICTURES: usize = 6;

/// What a command has drawn: `check` makes a picture for every clip of a file and puts the number of the clip into its name.
fn pictures(folder: &Path) -> Vec<PathBuf> {
    let number = |p: &Path| {
        p.file_stem()?
            .to_str()?
            .strip_prefix("picture")
            .map(|x| x.trim_start_matches('-').split('-').next().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0))
    };
    let mut all: Vec<(usize, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jpg"))
        .filter_map(|p| Some((number(&p)?, p)))
        .collect();
    all.sort();
    all.into_iter().map(|x| x.1).collect()
}

/// A folder for one call that goes away with it, whatever happens.
struct Temp(PathBuf);
impl Temp {
    /// The folder for temporary things may belong to everybody: one that is there already is somebody else's.
    fn new() -> Result<Temp, String> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        #[cfg_attr(not(unix), expect(unused_mut, reason = "only unix has the mode of a folder to set"))]
        let mut make = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        for _ in 0..1000 {
            let p =
                std::env::temp_dir().join(format!("untpose-call-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
            match make.create(&p) {
                Ok(()) => return Ok(Temp(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(format!("no folder for temporary files: {e}")),
            }
        }
        Err("no folder for temporary files: all names are taken".into())
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

fn answer(root: &Path, job: &Job, q: &Value) -> Option<Value> {
    let id = q.get("id").filter(|i| !i.is_null())?; // Notifications need no answer.
    let fail = |code: i32, m: String| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}});
    let result = match q["method"].as_str() {
        None => return Some(fail(-32600, "not a request".into())),
        Some("initialize") => {
            let asked = q["params"]["protocolVersion"].as_str().unwrap_or("");
            json!({"protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]), "capabilities": {"tools": {}}, "serverInfo": {"name": "untpose", "version": env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools": tools()}),
        Some("tools/call") => {
            match call(root, job, q["params"]["name"].as_str().unwrap_or(""), &q["params"]["arguments"]) {
                Ok(c) => json!({"content": c}),
                Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
            }
        }
        Some(m) => return Some(fail(-32601, format!("no method '{m}'"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub fn serve(root: &str) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::sync::Arc::new(Path::new(root).canonicalize()?);
    let say = |v: &Value| {
        let mut o = std::io::stdout().lock();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    };
    let mut input = std::io::stdin().lock();
    let mut line = Vec::new();
    me();
    tie_children();
    // Long jobs run one after another beside the reader, so a ping is answered at once and a job can be called off.
    let line_up: Arc<(Mutex<(VecDeque<Value>, bool)>, Condvar)> = Arc::default();
    let running: Arc<Mutex<Arc<Job>>> = Arc::default();
    let worker = {
        let (folder, line_up, running) = (root.clone(), line_up.clone(), running.clone());
        std::thread::spawn(move || {
            loop {
                // A call is in the line or it runs: whoever wants to end it finds it in one of the two.
                let (q, job) = {
                    let mut l = lock(&line_up.0);
                    let q = loop {
                        if let Some(q) = l.0.pop_front() {
                            break q;
                        }
                        if l.1 {
                            return;
                        }
                        l = line_up.1.wait(l).unwrap_or_else(std::sync::PoisonError::into_inner);
                    };
                    let job = Arc::new(Job { id: Mutex::new(Some(q["id"].clone())), ..Default::default() });
                    *lock(&running) = job.clone();
                    (q, job)
                };
                let a = answer(&folder, &job, &q);
                // Who has called it off does not want to hear of it.
                if let Some(a) = a.filter(|_| !job.ended.load(Relaxed)) {
                    say(&a);
                }
                *lock(&job.id) = None;
            }
        })
    };
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        match serde_json::from_slice::<Value>(&line) {
            Err(e) => say(
                &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("not JSON: {e}")}}),
            ),
            Ok(q) if !q.is_object() => say(
                &json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "send one request per line"}}),
            ),
            Ok(q) if q["method"] == "tools/call" => {
                lock(&line_up.0).0.push_back(q);
                line_up.1.notify_one();
            }
            Ok(q) if q["method"] == "notifications/cancelled" => {
                let id = &q["params"]["requestId"];
                lock(&line_up.0).0.retain(|x| x["id"] != *id);
                let job = lock(&running).clone();
                if lock(&job.id).as_ref() == Some(id) {
                    job.end();
                }
            }
            Ok(q) => {
                if let Some(a) = answer(&root, &Job::default(), &q) {
                    say(&a);
                }
            }
        }
    }
    // Nobody listens any more: what waits is forgotten, what runs is ended.
    {
        let mut l = lock(&line_up.0);
        l.0.clear();
        l.1 = true;
    }
    line_up.1.notify_all();
    lock(&running).end();
    let _ = worker.join();
    Ok(())
}

fn base64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            o.push(if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64_matches_the_standard() {
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(a.as_bytes()), b);
        }
    }
    /// The guide tells of them, so a call has to understand them.
    #[test]
    fn every_command_and_every_field_can_be_called() {
        let all = tools();
        let has = |t: &str, p: &str| {
            all.as_array()
                .unwrap()
                .iter()
                .find(|x| x["name"] == t)
                .is_some_and(|x| !x["inputSchema"]["properties"][p].is_null())
        };
        for f in crate::script::FIELDS {
            assert!(has("move", f), "move has no {f}");
        }
        for (t, p) in [
            ("carry", "thing"),
            ("carry", "along"),
            ("face", "face"),
            ("film", "out"),
            ("move", "takes"),
            ("pose", "keys"),
            ("sheet", "at"),
            ("demo", "kind"),
            ("example", "name"),
            ("walk", "gait"),
        ] {
            assert!(has(t, p), "{t} has no {p}");
        }
        for c in
            cli::COMMANDS.iter().filter(|c| !["rig", "apply", "brain", "licences", "mcp", "update"].contains(&c.name))
        {
            assert!(TOOLS.iter().any(|t| t.0 == c.name), "{} is no tool", c.name);
        }
        assert!(
            tools().to_string().len() < 14_000,
            "{} letters are read by every agent before it begins",
            tools().to_string().len()
        );
    }

    /// A file with two clips came back without any picture: they lay there under names nobody had looked for.
    #[test]
    fn every_clip_that_was_drawn_is_shown() {
        let t = Temp::new().unwrap();
        for f in ["picture-10-run.jpg", "picture-2-walk.jpg", "picture-0-7-steps.jpg", "spec.json"] {
            std::fs::write(t.0.join(f), "x").unwrap();
        }
        let names: Vec<String> =
            pictures(&t.0).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["picture-0-7-steps.jpg", "picture-2-walk.jpg", "picture-10-run.jpg"]);
        let one = Temp::new().unwrap();
        std::fs::write(one.0.join("picture.jpg"), "x").unwrap();
        assert_eq!(pictures(&one.0).len(), 1);
    }

    #[test]
    fn a_word_nobody_knows_is_told() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        let e =
            call(&root, &Job::default(), "move", &json!({"model": "a.glb", "out": "b.glb", "keys": [], "breth": []}))
                .unwrap_err();
        assert!(e.contains("breth") && e.contains("'breath'"), "{e}");
        assert!(
            call(
                &root,
                &Job::default(),
                "move",
                &json!({"model": "a.glb", "out": "b.glb", "recording": {"file": "../secret.bvh"}})
            )
            .unwrap_err()
            .contains("inside")
        );
        let named = tools()[TOOLS.iter().position(|t| t.0 == "example").unwrap()]["inputSchema"]["properties"]["name"]
            ["enum"]
            .to_string();
        assert!(named.contains("\"punch\"") && named.contains("\"laughing\""), "{named}");
    }

    #[test]
    fn paths_cannot_leave_the_folder() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        assert!(inside(&root, "a/b.glb").is_ok());
        for p in ["../x.glb", "a/../../x", "/etc/x"] {
            assert!(inside(&root, p).is_err() && recorded(&root, p).is_err(), "{p}");
        }
        #[cfg(windows)]
        assert!(inside(&root, "C:/x.glb").is_err());
    }
}

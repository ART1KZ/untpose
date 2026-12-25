//! A small MCP server over stdio. Its tools are the commands of the shell, taken from the same table, so that nothing a command can do is
//! missing here: every call runs the command and answers with its text and a picture.
use crate::cli::{self, Command, Kind};
use serde_json::{Value, json};
use std::{io::{BufRead, Write}, path::{Component, Path, PathBuf}};

/// Where the picture of an answer comes from.
enum Seen { Nothing, /** The command draws it itself. */ Show, /** It is what the command makes. */ Made, /** Another command draws what was made. */ By(&'static [&'static str]) }
use Seen::*;

const TOOLS: [(&str, Seen); 13] = [
    ("guide", Nothing), ("example", Nothing), ("look", Made), ("carry", By(&["look"])), ("move", Show), ("pose", Show), ("fix", By(&["sheet"])), ("check", Show),
    ("sheet", Made), ("film", By(&["sheet", "--count", "12"])), ("face", By(&["sheet", "--at", "head", "--yaw", "15", "--count", "12"])), ("walk", By(&["sheet", "--yaw", "80"])), ("demo", By(&["look"])),
];
/// Options for the hands of a person at a shell, and what this server fills in itself.
const HIDDEN: [&str; 4] = ["show", "trace", "brain", "json"];

/// The name a file has in a call: "model.glb" is `model`. Pictures are answered and not saved.
fn slot(f: &str) -> Option<String> {
    let f = f.trim_matches(['[', ']']);
    if f.ends_with(".jpg") || f.ends_with(".png") { return None; }
    Some(if f.contains('|') { "kind".into() } else { f.split('.').next().unwrap_or(f).to_owned() })
}

/// What a script holds beside the keys.
fn field(name: &str) -> Value {
    match name {
        "keys" => json!({"type": "array", "items": {"type": "object"}, "description": "key poses, see the tool `guide`; every field but t is optional and what is left out is invented"}),
        "prop" => json!({"type": "object", "description": "a thing in the hand: kind blade|stick, length, radius, handle, second (cm), hand l|r; or bone and hand for one the model holds"}),
        "face" => json!({"type": "object", "description": "moods [{t, mood, strength}], gaze [{t, to: [left, up] degrees}], say [{t, text}], anime 0..1"}),
        "breath" => json!({"type": "array", "items": {"type": "object"}, "description": "[{t, breath: calm|deep|fast|pant|gasp|hold|out|sigh|sob|laugh, strength}]"}),
        "soft" => json!({"type": "number", "description": "how much chest and belly swing after the body, 0..1; 1 by default"}),
        "off" => json!({"type": "array", "items": {"enum": ["breath", "blink", "hair", "cloth", "soft", "wrists"]}, "description": "what is left alone although it comes by itself"}),
        "room" => json!({"type": "array", "items": {"type": "object"}, "description": "boxes around the body: [{name, size: [wide, high, deep], at: [x, z], up, yaw}]; feet stand on them, a pelvis over one sits on it, hands touch it by its name"}),
        "about" => json!({"type": "string", "description": "a note for people"}),
        "recording" => json!({"type": "object", "description": "a recorded person moves the body: file (BVH, GLB or VRM in the folder), clip, from, to, mirror, head"}),
        _ => json!({"type": ["string", "object"], "description": "anime, heavy, gentle or your own numbers, see the guide"}),
    }
}

fn tool(c: &Command) -> Value {
    let mut props = serde_json::Map::new();
    let mut need: Vec<String> = Vec::new();
    for f in c.files {
        let Some(name) = slot(f) else { continue };
        if !f.starts_with('[') { need.push(name.clone()); }
        if f.ends_with("keys.json") { for x in crate::make::FIELDS { props.insert(x.into(), field(x)); } continue; }
        let about = match name.as_str() { "face" => { props.insert(name, field("face")); continue } "name" => { props.insert(name, json!({"enum": crate::guide::EXAMPLES.map(|e| e.0)})); continue } "kind" => { props.insert(name, json!({"enum": f.split('|').collect::<Vec<_>>()})); continue } "out" => format!("{} to write, in the folder", f.rsplit('.').next().unwrap_or("").to_uppercase()), "thing" => "GLB of the thing".into(), _ => "GLB or VRM in the folder".to_owned() };
        props.insert(name, json!({"type": "string", "description": about}));
    }
    for o in c.opts.iter().flat_map(|o| o.iter()).filter(|o| !HIDDEN.contains(&o.name) && !props.contains_key(o.name)).collect::<Vec<_>>() {
        props.insert(o.name.into(), match o.kind { Kind::Flag => json!({"type": "boolean", "description": o.about}), Kind::Number(..) => json!({"type": "number", "description": o.about}), Kind::Text(t) => json!({"type": "string", "description": format!("{t}: {}", o.about)}) });
    }
    // A recording can do without keys.
    need.retain(|n| n != "keys");
    json!({"name": c.name, "description": c.about, "inputSchema": {"type": "object", "properties": props, "required": need, "additionalProperties": false}})
}

fn command(name: &str) -> Option<&'static Command> { cli::COMMANDS.iter().find(|c| c.name == name) }

fn tools() -> Value { TOOLS.iter().filter_map(|t| command(t.0)).map(tool).collect() }

/// Paths stay inside the folder the server was given.
fn inside(root: &Path, p: &str) -> Result<PathBuf, String> {
    let q = Path::new(p);
    if q.is_absolute() || q.components().any(|c| matches!(c, Component::ParentDir | Component::Prefix(_) | Component::RootDir)) { return Err(format!("'{p}' must be a path inside the served folder")); }
    let full = root.join(q);
    // A link must not lead outside either.
    let near = full.ancestors().find(|a| a.symlink_metadata().is_ok()).ok_or("no such folder")?;
    let real = near.canonicalize().map_err(|e| e.to_string())?;
    if real.starts_with(root) { Ok(full) } else { Err(format!("'{p}' leads outside the served folder")) }
}

fn call(root: &Path, name: &str, a: &Value) -> Result<Vec<Value>, String> {
    let (c, seen) = TOOLS.iter().find(|t| t.0 == name).and_then(|t| Some((command(t.0)?, &t.1))).ok_or_else(|| format!("unknown tool '{name}'"))?;
    let empty = serde_json::Map::new();
    let given = a.as_object().unwrap_or(&empty);
    // What nobody knows is told and not dropped: an agent would wait for its effect.
    let form = tool(c);
    let known: Vec<&str> = form["inputSchema"]["properties"].as_object().into_iter().flatten().map(|x| x.0.as_str()).collect();
    if let Some(x) = given.keys().find(|x| !known.contains(&x.as_str())) { return Err(format!("{name} knows no '{x}'{}; it has: {}", cli::near(x, known.iter().copied()).map_or(String::new(), |n| format!(", did you mean '{n}'?")), known.join(", "))); }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let run = |args: Vec<String>| -> Result<String, String> {
        let o = std::process::Command::new(&me).args(&args).output().map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&o.stdout).trim().to_owned();
        if o.status.success() { Ok(text) } else { Err(format!("{}{}", if text.is_empty() { String::new() } else { format!("{text}\n") }, String::from_utf8_lossy(&o.stderr).trim())) }
    };
    let here = Temp::new();
    let (picture, spec) = (here.0.join("picture.jpg"), here.0.join("spec.json"));
    let text = |p: &Path| p.to_string_lossy().into_owned();
    let (mut args, mut out) = (vec![name.to_owned()], None);
    let mut told: Vec<String> = Vec::new();
    for f in c.files {
        let Some(slot) = slot(f) else { args.push(text(&picture)); continue };
        if f.ends_with(".json") {
            let mut body = json!({});
            if slot == "keys" {
                for x in crate::make::FIELDS { if let Some(v) = given.get(x).filter(|v| !v.is_null()) { body[x] = v.clone(); told.push(x.into()); } }
                // The script lies elsewhere for a moment, so the recording is told by its whole path.
                if let Some(file) = body["recording"]["file"].as_str().map(str::to_owned) { body["recording"]["file"] = json!(text(&inside(root, &file)?)); }
            } else { body = given.get(&slot).cloned().ok_or_else(|| format!("'{slot}' is missing"))?; }
            told.push(slot);
            std::fs::write(&spec, body.to_string()).map_err(|e| e.to_string())?;
            args.push(text(&spec));
            continue;
        }
        let v = given.get(&slot).and_then(Value::as_str);
        let Some(v) = v else { if f.starts_with('[') { continue; } return Err(format!("'{slot}' is missing: {}", form["inputSchema"]["properties"][&slot]["description"].as_str().unwrap_or("a word from its list"))) };
        if slot == "kind" || slot == "name" { args.push(v.to_owned()); } else { let p = inside(root, v)?; if slot == "out" { out = Some(p.clone()); } args.push(text(&p)); }
        told.push(slot);
    }
    for (k, v) in given.iter().filter(|x| !told.contains(x.0) && !x.1.is_null()) {
        let v = match v { Value::Bool(false) => continue, Value::Bool(true) => None, Value::String(s) => Some(s.clone()), Value::Array(l) => Some(l.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned)).collect::<Vec<_>>().join(",")), v => Some(v.to_string()) };
        args.push(format!("--{k}"));
        args.extend(v);
    }
    if matches!(seen, Show) { args.extend(["--show".into(), text(&picture)]); }
    let mut said = run(args)?;
    if name == "look" { said = format!("{}\n{said}", run(vec!["rig".into(), text(&inside(root, given["model"].as_str().unwrap_or_default())?)])?); }
    if let By(view) = seen {
        // A film is looked at through the clip it shows.
        let of = if name == "film" { inside(root, given["model"].as_str().unwrap_or_default())? } else { out.ok_or("nothing was made")? };
        let mut args = vec![view[0].to_owned(), text(&of), text(&picture)];
        args.extend(view[1..].iter().map(|x| (*x).to_owned()));
        run(args)?;
    }
    let mut answer = vec![json!({"type": "text", "text": said})];
    if let Ok(d) = std::fs::read(&picture) { answer.push(json!({"type": "image", "data": base64(&d), "mimeType": "image/jpeg"})); }
    Ok(answer)
}

/// A folder for one call that goes away with it, whatever happens.
struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("livebone-call-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let _ = std::fs::create_dir_all(&p);
        Temp(p)
    }
}
impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

fn answer(root: &Path, q: &Value) -> Option<Value> {
    let id = q.get("id").filter(|i| !i.is_null())?; // Notifications need no answer.
    let fail = |code: i32, m: String| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}});
    let result = match q["method"].as_str() {
        None => return Some(fail(-32600, "not a request".into())),
        Some("initialize") => {
            let asked = q["params"]["protocolVersion"].as_str().unwrap_or("");
            json!({"protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]), "capabilities": {"tools": {}}, "serverInfo": {"name": "livebone", "version": env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools": tools()}),
        Some("tools/call") => match call(root, q["params"]["name"].as_str().unwrap_or(""), &q["params"]["arguments"]) {
            Ok(c) => json!({"content": c}),
            Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
        },
        Some(m) => return Some(fail(-32601, format!("no method '{m}'"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub fn serve(root: &str) -> Result<(), Box<dyn std::error::Error>> {
    let root = std::sync::Arc::new(Path::new(root).canonicalize()?);
    let say = |v: &Value| { let mut o = std::io::stdout().lock(); let _ = writeln!(o, "{v}"); let _ = o.flush(); };
    let mut input = std::io::stdin().lock();
    let mut line = Vec::new();
    let (send, work) = std::sync::mpsc::channel::<Value>();
    // Long jobs run one after another beside the reader, so a ping is answered at once.
    let folder = root.clone();
    let worker = std::thread::spawn(move || for q in work { if let Some(a) = answer(&folder, &q) { say(&a); } });
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 { break; }
        if line.iter().all(u8::is_ascii_whitespace) { continue; }
        match serde_json::from_slice::<Value>(&line) {
            Err(e) => say(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("not JSON: {e}")}})),
            Ok(q) if !q.is_object() => say(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "send one request per line"}})),
            Ok(q) if q["method"] == "tools/call" => { let _ = send.send(q); }
            Ok(q) => if let Some(a) = answer(&root, &q) { say(&a); }
        }
    }
    drop(send);
    let _ = worker.join();
    Ok(())
}

fn base64(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 { o.push(if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' }); }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn base64_matches_the_standard() { for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] { assert_eq!(base64(a.as_bytes()), b); } }
    /// The guide tells of them, so a call has to understand them.
    #[test]
    fn every_command_and_every_field_can_be_called() {
        let all = tools();
        let has = |t: &str, p: &str| all.as_array().unwrap().iter().find(|x| x["name"] == t).is_some_and(|x| !x["inputSchema"]["properties"][p].is_null());
        for f in crate::make::FIELDS { assert!(has("move", f), "move has no {f}"); }
        for (t, p) in [("carry", "thing"), ("carry", "along"), ("face", "face"), ("film", "out"), ("move", "takes"), ("pose", "keys"), ("sheet", "at"), ("demo", "kind"), ("example", "name"), ("walk", "gait")] { assert!(has(t, p), "{t} has no {p}"); }
        for c in cli::COMMANDS.iter().filter(|c| !["rig", "apply", "brain", "mcp"].contains(&c.name)) { assert!(TOOLS.iter().any(|t| t.0 == c.name), "{} is no tool", c.name); }
        assert!(tools().to_string().len() < 14_000, "{} letters are read by every agent before it begins", tools().to_string().len());
    }

    #[test]
    fn a_word_nobody_knows_is_told() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        let e = call(&root, "move", &json!({"model": "a.glb", "out": "b.glb", "keys": [], "breth": []})).unwrap_err();
        assert!(e.contains("breth") && e.contains("'breath'"), "{e}");
        assert!(call(&root, "move", &json!({"model": "a.glb", "out": "b.glb", "recording": {"file": "../secret.bvh"}})).unwrap_err().contains("inside"));
    }

    #[test]
    fn paths_cannot_leave_the_folder() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        assert!(inside(&root, "a/b.glb").is_ok());
        for p in ["../x.glb", "a/../../x", "/etc/x"] { assert!(inside(&root, p).is_err(), "{p}"); }
        #[cfg(windows)]
        assert!(inside(&root, "C:/x.glb").is_err());
    }
}

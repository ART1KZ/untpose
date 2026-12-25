//! A small MCP server over stdio: every tool runs the same command as the shell and answers with text and a picture.
use serde_json::{Value, json};
use std::{io::{BufRead, Write}, path::{Component, Path, PathBuf}, process::Command};

const KEY_HELP: &str = "Key poses, see the tool `guide`. Every field but t is optional and what is left out is invented.";

fn tools() -> Value {
    let file = |d: &str| json!({"type": "string", "description": d});
    let tool = |name: &str, about: &str, props: Value, need: &[&str]| json!({"name": name, "description": about, "inputSchema": {"type": "object", "properties": props, "required": need}});
    json!([
        tool("guide", "Read this first: how to write keys, what makes a motion good, all options.", json!({}), &[]),
        tool("example", "Keys of a motion that works, to start from.", json!({"name": {"enum": crate::guide::EXAMPLES.map(|e| e.0)}}), &["name"]),
        tool("look", "Kind of rig, roles of its bones and four views of a model.", json!({"model": file("GLB or VRM, relative to the folder")}), &["model"]),
        tool("move", "Invent a whole body motion through a few key poses, with hands, weapon, face, hair and cloth. Returns a check report and frames.", json!({
            "model": file("model"), "out": file("GLB to write"), "keys": {"type": "array", "items": {"type": "object"}, "description": KEY_HELP},
            "prop": {"type": "object", "description": "kind blade|stick, length, radius, handle, second (all cm; second = distance of the other hand down the handle), hand l|r"},
            "face": {"type": "object", "description": "moods [{t, mood, strength}], gaze [{t, to:[left,up] degrees}], say [{t, text}], anime 0..1"},
            "seed": {"type": "integer", "description": "another number gives another variant"}, "takes": {"type": "integer", "description": "variants to make, the cleanest is kept; 3 by default, about 8 s together"}, "take": {"type": "integer", "description": "this variant and not the cleanest: to compare styles on the same motion"}, "style": {"type": ["string", "object"], "description": "anime, heavy, gentle or your own numbers, see the guide"}, "natural": {"type": "boolean", "description": "give every stretch the time a body needs for it"}}), &["model", "out", "keys"]),
        tool("walk", "Walking for a rig with any number of legs.", json!({"model": file("model"), "out": file("GLB to write"), "gait": {"enum": ["walk", "trot", "gallop"]}, "speed": {"type": "number"}, "time": {"type": "number"}, "seed": {"type": "integer"}}), &["model", "out"]),
        tool("fix", "Clean an existing clip, such as a recording: feet, elbows, snaps, hair and cloth. Loops stay loops.", json!({"model": file("GLB with clips"), "out": file("GLB to write"), "clip": {"type": "string"}, "hands": {"type": "string", "description": "hand shape for the whole clip, such as fist"}, "snap": {"type": "number", "description": "rhythm 0..1, see move"}}), &["model", "out"]),
        tool("check", "Everything the eye misses: sliding feet, jumping joints, lost balance, any part passing through any other. Returns the list and the worst places close up, each from two sides.", json!({"model": file("GLB with clips"), "clip": {"type": "string"}, "count": {"type": "integer"}}), &["model"]),
        tool("sheet", "Frames of a clip side by side. Use at with a role such as hand.r or head to look closely.", json!({"model": file("GLB with clips"), "clip": {"type": "string"}, "yaw": {"type": "number"}, "pitch": {"type": "number"}, "at": {"type": "string"}, "span": {"type": "number"}, "count": {"type": "integer"}, "from": {"type": "number"}, "to": {"type": "number"}}), &["model"]),
    ])
}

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
    let path = |k: &str| inside(root, a[k].as_str().ok_or_else(|| format!("'{k}' is missing"))?);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let run = |args: Vec<String>| -> Result<String, String> {
        let o = Command::new(&me).args(&args).output().map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&o.stdout).trim().to_owned();
        if o.status.success() { Ok(text) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_owned()) }
    };
    let s = |p: &Path| p.to_string_lossy().into_owned();
    let flags = |names: &[&str]| -> Vec<String> {
        names.iter().filter_map(|n| { let v = &a[*n]; let t = v.as_str().map(str::to_owned).or_else(|| (!v.is_null()).then(|| v.to_string()))?; Some([format!("--{n}"), t]) }).flatten().collect()
    };
    let tmp = std::env::temp_dir().join(format!("livebone-{}.jpg", std::process::id()));
    let shown = |text: String| -> Result<Vec<Value>, String> {
        let data = std::fs::read(&tmp).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&tmp);
        Ok(vec![json!({"type": "text", "text": text}), json!({"type": "image", "data": base64(&data), "mimeType": "image/jpeg"})])
    };
    let picture = |args: Vec<String>, text: String| { run(args)?; shown(text) };
    match name {
        "guide" => Ok(vec![json!({"type": "text", "text": crate::guide::GUIDE})]),
        "example" => Ok(vec![json!({"type": "text", "text": crate::guide::example(a["name"].as_str().unwrap_or(""))?})]),
        "look" => { let m = path("model")?; let t = run(vec!["rig".into(), s(&m)])?; picture(vec!["look".into(), s(&m), s(&tmp)], t) }
        "move" => {
            let (m, out) = (path("model")?, path("out")?);
            let spec = std::env::temp_dir().join(format!("livebone-{}.json", std::process::id()));
            let mut body = json!({"keys": a["keys"]});
            for k in ["prop", "face"] { if a[k].is_object() { body[k] = a[k].clone(); } }
            // A name or numbers, but no file: this server only reads inside its folder.
            if !a["style"].is_null() { body["style"] = a["style"].clone(); }
            std::fs::write(&spec, body.to_string()).map_err(|e| e.to_string())?;
            let mut args = vec!["move".into(), s(&m), s(&spec), s(&out)];
            args.extend(flags(&["seed", "takes", "take"]));
            if a["natural"] == true { args.push("--natural".into()); }
            args.extend(["--show".into(), s(&tmp)]);
            let t = run(args);
            let _ = std::fs::remove_file(&spec);
            shown(t?)
        }
        "walk" => {
            let (m, out) = (path("model")?, path("out")?);
            let mut args = vec!["walk".into(), s(&m), s(&out)];
            args.extend(flags(&["gait", "speed", "time", "seed"]));
            let t = run(args)?;
            picture(vec!["sheet".into(), s(&out), s(&tmp), "--yaw".into(), "80".into()], t)
        }
        "fix" => {
            let (m, out) = (path("model")?, path("out")?);
            let mut args = vec!["fix".into(), s(&m), s(&out)];
            args.extend(flags(&["clip", "hands", "snap"]));
            let t = run(args)?;
            let mut view = vec!["sheet".into(), s(&out), s(&tmp)];
            view.extend(flags(&["clip"]));
            picture(view, t)
        }
        "check" => { let _ = std::fs::remove_file(&tmp); let mut args = vec!["check".into(), s(&path("model")?), "--show".into(), s(&tmp)]; args.extend(flags(&["clip", "count"])); let t = run(args)?; if tmp.exists() { shown(t) } else { Ok(vec![json!({"type": "text", "text": t})]) } }
        "sheet" => {
            let m = path("model")?;
            let mut args = vec!["sheet".into(), s(&m), s(&tmp)];
            args.extend(flags(&["clip", "yaw", "pitch", "at", "span", "count", "from", "to"]));
            picture(args, "frames in reading order".into())
        }
        _ => Err(format!("unknown tool '{name}'")),
    }
}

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
    #[test]
    fn paths_cannot_leave_the_folder() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        assert!(inside(&root, "a/b.glb").is_ok());
        for p in ["../x.glb", "a/../../x", "/etc/x"] { assert!(inside(&root, p).is_err(), "{p}"); }
        #[cfg(windows)]
        assert!(inside(&root, "C:/x.glb").is_err());
    }
}

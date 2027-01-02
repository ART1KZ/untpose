//! What an agent gets from `untpose mcp`: the answers, as they come over the line.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn folder(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("untpose-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&f).unwrap();
    f
}

fn untpose(folder: &Path, line: &str) -> String {
    let done = Command::new(env!("CARGO_BIN_EXE_untpose")).args(line.split(' ')).current_dir(folder).output().unwrap();
    assert!(done.status.success(), "{line}: {}", String::from_utf8_lossy(&done.stderr));
    String::from_utf8(done.stdout).unwrap()
}

/// A body with the clips `step` and `punch`, one after the other in one file.
fn two_clips(folder: &Path, model: &str) {
    untpose(folder, &format!("demo person {model}"));
    for name in ["step", "punch"] {
        std::fs::write(folder.join("keys.json"), untpose(folder, &format!("example {name}"))).unwrap();
        untpose(folder, &format!("move {model} keys.json {model} --brain none --off hair,cloth,soft --name {name}"));
    }
}

/// Asks the server one thing after the other and gives back what it answered, in that order.
fn ask(folder: &Path, calls: &[(&str, Value)]) -> Vec<Value> {
    let mut server = Command::new(env!("CARGO_BIN_EXE_untpose"))
        .arg("mcp")
        .arg(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = server.stdin.take().unwrap();
    for (id, (name, given)) in calls.iter().enumerate() {
        let params = json!({"name": name, "arguments": given});
        writeln!(line, "{}", json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params})).unwrap();
    }
    // Who hangs up does not want to hear the rest.
    let said = BufReader::new(server.stdout.take().unwrap()).lines().take(calls.len());
    let mut all: Vec<Value> = said.map(|l| serde_json::from_str(&l.unwrap()).unwrap()).collect();
    drop(line);
    server.wait().unwrap();
    all.sort_by_key(|x| x["id"].as_u64());
    assert_eq!(all.len(), calls.len(), "{all:?}");
    all.into_iter().map(|x| x["result"].clone()).collect()
}

fn text(answer: &Value) -> &str {
    answer["content"][0]["text"].as_str().unwrap()
}

/// The film was painted and showed the clip it was asked for. The picture beside it, all an agent sees of it, had neither: no colours, and another clip.
#[test]
fn the_picture_beside_a_film_shows_what_the_film_shows() {
    let f = folder("film");
    two_clips(&f, "both.glb");
    let asked = json!({"model": "both.glb", "clip": "step", "paint": true, "yaw": 60, "to": 0.5});
    let with = |key: &str, x: Value| {
        let mut all = asked.clone();
        all[key] = x;
        all
    };
    // A large film is no reason for a picture of twelve large frames: agents are not shown any that wide.
    let mut film = with("out", json!("film.gif"));
    film["size"] = json!(900);
    let said = ask(&f, &[("film", film), ("sheet", with("count", json!(12)))]);
    std::fs::remove_dir_all(&f).unwrap();
    let [film, sheet] = [0, 1].map(|i| &said[i]["content"][1]["data"]);
    assert!(film.is_string() && film == sheet, "{}", text(&said[0]));
}

/// Keys name the recording beside them, for an agent as well as in a shell, and a link leads nobody out of the served folder.
#[test]
fn keys_find_their_recording_beside_them_and_nowhere_outside() {
    let f = folder("beside");
    let (served, outside) = (f.join("served"), f.join("outside"));
    for x in [&served.join("sub"), &outside] {
        std::fs::create_dir_all(x).unwrap();
    }
    two_clips(&served, "both.glb");
    std::fs::copy(served.join("both.glb"), served.join("sub/person.glb")).unwrap();
    std::fs::copy(served.join("both.glb"), outside.join("person.glb")).unwrap();
    let keys = |file: &str| json!({"recording": {"file": file, "clip": "punch"}, "keys": []});
    std::fs::write(served.join("sub/keys.json"), keys("person.glb").to_string()).unwrap();
    std::fs::write(served.join("sub/astray.json"), keys("link/person.glb").to_string()).unwrap();
    std::fs::write(outside.join("x.json"), keys("person.glb").to_string()).unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, served.join("sub/link"));
    // Not everybody may make one there.
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&outside, served.join("sub/link"));
    let check = |like: &str| ("check", json!({"model": "both.glb", "clip": "punch", "like": like}));
    let said = ask(&served, &[check("sub/keys.json"), check("people:/../../outside/x.json"), check("sub/astray.json")]);
    std::fs::remove_dir_all(&f).unwrap();
    assert!(said[0]["isError"].is_null() && text(&said[0]).contains("punch"), "{}", text(&said[0]));
    assert!(text(&said[1]).contains("nobody was recorded"), "{}", text(&said[1]));
    if linked.is_ok() {
        assert!(text(&said[2]).contains("outside the served folder"), "{}", text(&said[2]));
    }
}

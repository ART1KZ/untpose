//! The word about a newer version, as somebody meets it who reads the output of a command: it may never make a command wait, and it is said once.
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

/// A folder with a copy of the program: what lies in cargo's folder asks for nothing.
fn place(name: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("untpose-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let me = dir.join(format!("untpose{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_untpose"), &me).unwrap();
    (dir, me)
}
/// With a network that takes every call and never answers.
fn command(me: &Path, home: &Path, silent: &TcpListener) -> Command {
    let proxy = format!("http://{}", silent.local_addr().unwrap());
    let mut c = Command::new(me);
    c.env("UNTPOSE_HOME", home).env("https_proxy", &proxy).env("HTTPS_PROXY", &proxy);
    c.env_remove("CI").env_remove("UNTPOSE_NO_UPDATE_CHECK");
    c
}
fn run(me: &Path, home: &Path, silent: &TcpListener, env: &[(&str, &str)]) -> (Output, Duration) {
    let start = Instant::now();
    let out = command(me, home, silent).arg("licences").envs(env.iter().copied()).output().unwrap();
    assert!(out.status.success());
    (out, start.elapsed())
}

/// One after the other: a program that is still being written cannot be started on Linux while another test starts one.
#[test]
fn news_and_updates() {
    nobody_waits_for_the_news_and_they_are_told_once();
    an_update_outlives_the_server_that_asked_for_it();
}

fn an_update_outlives_the_server_that_asked_for_it() {
    let (dir, me) = place("server");
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(dir.join("newest.txt"), "location: /v99.0.0").unwrap();
    std::fs::write(dir.join("update.json"), r#"{"tell":true,"auto":true}"#).unwrap();
    let mut server = command(&me, &dir, &silent)
        .arg("mcp")
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut to = server.stdin.take().unwrap();
    writeln!(to, r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"guide","arguments":{{}}}}}}"#)
        .unwrap();
    let mut answer = String::new();
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut answer).unwrap();
    assert!(answer.contains("99.0.0 is out and installs itself now"), "{}", answer.get(..300).unwrap_or(&answer));
    drop(to);
    server.wait().unwrap();
    // Now the network breaks off, and whoever still works on the update writes down why it came to nothing.
    drop(silent);
    let (start, failed) = (Instant::now(), dir.join("update-failed.txt"));
    while !failed.exists() {
        assert!(start.elapsed() < Duration::from_secs(60), "the update ended with the server");
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn nobody_waits_for_the_news_and_they_are_told_once() {
    let (dir, me) = place("news");
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let said = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
    let (seen, told) = (dir.join("newest.txt"), dir.join("newest-told.txt"));

    // The question of the day is asked, and whoever reads the answer of the command has it long before the network gives up.
    let (out, took) = run(&me, &dir, &silent, &[]);
    assert!(seen.exists() && said(&out).is_empty(), "{}", said(&out));
    assert!(took < Duration::from_secs(8), "the reader waited {took:?}");

    // A command of the server says nothing and leaves the word to the server.
    std::fs::write(&seen, "location: /v99.0.0").unwrap();
    let (out, _) = run(&me, &dir, &silent, &[("UNTPOSE_PARENT", &std::process::id().to_string())]);
    assert!(said(&out).is_empty() && !told.exists());

    let (out, _) = run(&me, &dir, &silent, &[]);
    assert!(said(&out).contains("99.0.0") && said(&out).contains("untpose update"), "{}", said(&out));
    assert!(said(&run(&me, &dir, &silent, &[]).0).is_empty(), "told twice");

    // What wanted to install itself and could not says why, instead of promising it every day.
    std::fs::remove_file(&told).unwrap();
    std::fs::write(dir.join("update.json"), r#"{"tell":true,"auto":true}"#).unwrap();
    std::fs::write(dir.join("update-failed.txt"), "no place on the disk").unwrap();
    let (out, took) = run(&me, &dir, &silent, &[]);
    assert!(said(&out).contains("no place on the disk"), "{}", said(&out));
    assert!(took < Duration::from_secs(8), "the reader waited {took:?}");
    drop(silent);
    // The question may still hold the folder for a moment.
    let _ = std::fs::remove_dir_all(&dir);
}

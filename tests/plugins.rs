//! Every assistant reads a file of its own. They must all speak of the same version, or somebody installs an old plugin and nobody sees why.
use std::path::Path;

const FILES: [&str; 5] = [
    "plugin.json",
    ".claude-plugin/plugin.json",
    ".codex-plugin/plugin.json",
    ".antigravity-plugin/plugin.json",
    ".cursor-plugin/plugin.json",
];

fn read(file: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file))
        .unwrap_or_else(|e| panic!("{file}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{file}: {e}"))
}

#[test]
fn all_plugins_have_the_version_of_the_program() {
    for file in FILES {
        let plugin = read(file);
        assert_eq!(plugin["name"], "untpose", "{file}");
        assert_eq!(plugin["version"], env!("CARGO_PKG_VERSION"), "{file}: raise the version here too");
    }
}

#[test]
fn the_skill_is_where_every_assistant_looks() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/untpose/SKILL.md")).unwrap();
    assert!(
        text.starts_with("---\nname: untpose\ndescription: ")
            || text.starts_with("---\r\nname: untpose\r\ndescription: ")
    );
    assert!(text.len() < 24_000, "Antigravity cuts longer skills");
}

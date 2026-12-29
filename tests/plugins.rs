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

/// The directory of Claude takes the icon once, when the plugin is handed in for the first time: a wrong one stays.
#[test]
fn the_icon_is_one_the_directory_of_claude_takes() {
    let file = ".claude-plugin/icon.png";
    let bytes =
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    let icon =
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap_or_else(|e| panic!("{file}: {e}"));
    assert_eq!(icon.width(), icon.height(), "{file} is not square");
    assert!((512..=2048).contains(&icon.width()), "{file} is {} points wide, not 512 to 2048", icon.width());
    assert!(bytes.len() < 2_000_000, "{file} has 2 MB or more");
}

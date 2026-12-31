//! What comes in from outside and what goes out again passes through here: texts of any editor, files that are only written when they
//! are whole, and nothing that is written over something it does not belong to.
use std::path::{Path, PathBuf};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// What a model may be called, and a picture.
pub const MODELS: &[&str] = &["glb", "vrm", "vrma"];
pub const PICTURES: &[&str] = &["jpg", "jpeg", "png"];

pub fn read(path: &Path) -> Res<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()).into())
}

/// Shells and editors on Windows save text with a mark in front, or two bytes to a letter.
pub fn text(raw: Vec<u8>) -> Result<Vec<u8>, String> {
    let wide = |b: &[u8], pair: fn([u8; 2]) -> u16| {
        String::from_utf16(&b.as_chunks().0.iter().map(|x| pair(*x)).collect::<Vec<_>>())
            .map(String::into_bytes)
            .map_err(|_| "this is no text".to_owned())
    };
    match raw.as_slice() {
        [0xef, 0xbb, 0xbf, rest @ ..] => Ok(rest.to_vec()),
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        // Without a mark the first letter of such a text still has an empty half.
        [a, 0, b, 0, ..] if *a != 0 && *b != 0 => wide(&raw, u16::from_le_bytes),
        _ => Ok(raw),
    }
}

/// A text file that holds one value, with the name of the file in every error.
pub fn json<T: serde::de::DeserializeOwned>(path: &Path) -> Res<T> {
    let raw = text(read(path)?).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&raw).map_err(|e| format!("{}: {e}", path.display()).into())
}

/// Beside the target first, then in its place: whoever reads it sees the old one or the new one and never half of it.
pub fn put(path: &Path, data: &[u8]) -> Res<()> {
    let half = beside(path);
    let done = std::fs::write(&half, data).and_then(|()| std::fs::rename(&half, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&half);
    }
    done.map_err(|e| format!("{}: {e}", path.display()).into())
}

/// The number of this run, for the names of half-written files. In a browser the program is alone and has none.
pub fn run() -> u32 {
    if cfg!(target_family = "wasm") { 0 } else { std::process::id() }
}

/// Where a run leaves notes for the next one. A browser page knows no folder for that: it gives the program one of its own.
pub fn notes() -> PathBuf {
    if cfg!(target_family = "wasm") { PathBuf::from("/tmp") } else { std::env::temp_dir() }
}

fn beside(path: &Path) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".{}-{}.part", run(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    path.with_file_name(name)
}

/// Can this be written, and may it? Asked before the work begins, for nobody wants to hear a no after a minute.
/// `kinds` are the endings that fit; `inputs` are the files the same command reads, the model first.
pub fn target(path: &Path, kinds: &[&str], inputs: &[&Path]) -> Result<(), String> {
    let end = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !kinds.contains(&end.as_str()) {
        return Err(format!("{}: this writes a file that ends in .{}", path.display(), kinds.join(" or .")));
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.ends_with(|c: char| c.is_ascii_digit());
    if name.contains(':') || device {
        return Err(format!("{}: this is no name for a file", path.display()));
    }
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if !folder.is_dir() {
        return Err(format!("{}: there is no folder {}", path.display(), folder.display()));
    }
    let real = |p: &Path| p.canonicalize().ok();
    if let Some(me) = real(path) {
        if me.is_dir() {
            return Err(format!("{}: this is a folder", path.display()));
        }
        // A model may get its new clip; keys, recordings and things would be lost.
        let model = |i: usize| i == 0 && matches!(end.as_str(), "glb" | "vrm");
        if let Some((_, p)) = inputs.iter().enumerate().find(|(i, p)| !model(*i) && real(p).is_some_and(|p| p == me)) {
            return Err(format!("{} is read by this command, so it cannot be written too", p.display()));
        }
        if me.metadata().is_ok_and(|m| m.permissions().readonly()) {
            return Err(format!("{}: this file is read-only", path.display()));
        }
    }
    let try_it = beside(path);
    let open = std::fs::File::create(&try_it);
    let _ = std::fs::remove_file(&try_it);
    open.map(|_| ()).map_err(|e| format!("{}: {e}", path.display()))
}

/// `%20` and its like, as addresses inside a file are written.
pub fn address(uri: &str) -> Result<String, String> {
    let mut out = Vec::with_capacity(uri.len());
    let b = uri.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            out.push(hex.ok_or_else(|| format!("'{uri}' is no address"))?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| format!("'{uri}' is no address"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_of_every_editor_is_read() {
        let s = r#"{"keys":[{"t":0}],"about":"привет"}"#;
        let le: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let be: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for raw in [
            s.as_bytes().to_vec(),
            [&[0xef, 0xbb, 0xbf], s.as_bytes()].concat(),
            [&[0xff, 0xfe], &le[..]].concat(),
            [&[0xfe, 0xff], &be[..]].concat(),
            le.clone(),
        ] {
            assert_eq!(String::from_utf8(text(raw).unwrap()).unwrap(), s);
        }
    }

    #[test]
    fn nothing_is_written_over_what_is_read() {
        let d = std::env::temp_dir().join(format!("untpose-files-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (model, keys) = (d.join("m.glb"), d.join("k.json"));
        std::fs::write(&model, b"x").unwrap();
        std::fs::write(&keys, b"x").unwrap();
        let on = |p: &str, kinds: &[&str]| target(&d.join(p), kinds, &[&model, &keys]);
        assert!(on("m.glb", &["glb", "vrm"]).is_ok() && on("new.glb", &["glb", "vrm"]).is_ok());
        assert!(on("m.glb", &["gif"]).unwrap_err().contains(".gif"));
        assert!(on("k.json", &["glb"]).is_err() && on("no/x.glb", &["glb"]).unwrap_err().contains("folder"));
        for bad in ["NUL.glb", "a.glb:b.glb", "com1.glb"] {
            assert!(on(bad, &["glb"]).is_err(), "{bad}");
        }
        // Nothing of the trying is left.
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        put(&model, b"whole").unwrap();
        assert_eq!(std::fs::read(&model).unwrap(), b"whole");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn addresses_are_understood() {
        assert_eq!(address("%D0%BC%D0%BE%D0%B9%20bin.bin").unwrap(), "мой bin.bin");
        assert_eq!(address("100%25.bin").unwrap(), "100%.bin");
        assert!(address("a%2").is_err() && address("%ff%fe").is_err());
    }
}

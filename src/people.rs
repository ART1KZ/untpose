//! Recorded people inside the program: short pieces of real acting, named by what somebody sees who does not know the name.
//! Where they come from and on what terms: `recordings/NOTICE.md`.

pub struct Piece {
    pub name: &'static str,
    /// Keys that play it, with a face and a breath that go with it.
    pub keys: &'static str,
    pub glb: &'static [u8],
}

macro_rules! pieces { ($($name:literal),* $(,)?) => { &[$(Piece { name: $name, keys: include_str!(concat!("../recordings/", $name, ".json")), glb: include_bytes!(concat!("../recordings/", $name, ".glb")) }),*] } }

pub const PIECES: &[Piece] = pieces![
    "laughing",
    "cheering",
    "greeting",
    "relieved",
    "stretching",
    "thinking",
    "explaining",
    "presenting",
    "shrugging",
    "refusing",
    "embarrassed",
    "surprised",
    "worried",
    "cowering",
    "hurt",
    "crying",
    "grieving",
    "angry",
    // The same feeling played by a woman where the one above is a man, and the other way round.
    "laughing-woman",
    "cheering-woman",
    "stretching-woman",
    "angry-woman",
    "greeting-man",
    "thinking-man",
    "presenting-man",
    "embarrassed-man",
    "falling",
    "collapsing",
    "landing",
    "lying-down",
    "sitting-on-the-floor",
    "getting-up",
    "crawling",
    "limping",
    "walking",
    "hurrying",
    "trudging",
    "swaying",
    "staggering"
];

/// What stands before the name of a piece where the keys name a file.
pub const INSIDE: &str = "people:";

pub fn find(name: &str) -> Option<&'static Piece> {
    PIECES.iter().find(|p| p.name == name)
}
pub fn names() -> String {
    PIECES.iter().map(|p| p.name).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything that is given out can be played: the keys are read, the body in it is understood, and it moves.
    #[test]
    fn every_piece_plays() {
        for p in PIECES {
            let s = crate::script::Script::parse(p.keys.as_bytes()).unwrap_or_else(|e| panic!("{}: {e}", p.name));
            if let Some(f) = &s.mood {
                assert!(f.moods.iter().all(|x| crate::face::known(&x.mood)), "{}: no such mood", p.name);
            }
            let mut told = crate::script::Script::parse(p.keys.as_bytes()).unwrap();
            told.record("").unwrap_or_else(|e| panic!("{}: {e}", p.name));
            let w = s.recording.unwrap_or_else(|| panic!("{} plays nobody", p.name));
            assert_eq!(w.file, format!("{INSIDE}{}", p.name));
            let mo = crate::record::read(&w, 30.0).unwrap_or_else(|e| panic!("{}: {e}", p.name));
            for role in ["head", "chest", "forearm.l", "forearm.r", "hand.l", "hand.r", "shin.l", "shin.r"] {
                assert!(mo.roles.iter().any(|x| x == role), "{} has no {role}", p.name);
            }
            let turned = ["forearm.l", "forearm.r"]
                .map(|x| {
                    let k = mo.roles.iter().position(|r| r == x).unwrap();
                    mo.rotations
                        .iter()
                        .map(|f| glam::Quat::from_array(f[k]).angle_between(glam::Quat::from_array(mo.rotations[0][k])))
                        .fold(0.0, f32::max)
                })
                .into_iter()
                .fold(0.0, f32::max);
            assert!(
                (2.0..8.0).contains(&(mo.root.len() as f32 / 30.0)) && turned > 0.3,
                "{}: {} frames, the arms turn by {turned:.2}",
                p.name,
                mo.root.len()
            );
        }
    }
}

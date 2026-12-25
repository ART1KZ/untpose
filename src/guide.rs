//! Everything an agent has to know before its first motion, and motions to start from.

pub const GUIDE: &str = r#"HOW TO MAKE A MOTION
  livebone demo person hero.glb              no character at hand? here is one
  livebone look hero.glb look.png            see the model and what its bones are for
  livebone example punch > my.json           start from a motion that works: punch, cut, jump, laugh
  livebone move hero.glb my.json out.glb --show out.jpg
                                             three takes, the best one saved, frames and the worst places in out.jpg
  Read the report, look at the picture, change the keys, run again. A run with keys seen before takes seconds.

KEYS   {"keys": [...], "prop": {...}, "face": {...}}
  Space: metres of a person whose pelvis stands at 1.0. +x to the left of the body, +y up, +z forward.
  The same numbers fit every model. Only t is needed; WHAT YOU LEAVE OUT IS INVENTED, and that is what makes it alive.
  Say what matters (where the fist lands, where a foot steps) and nothing else.
  t                      seconds; keys at least 0.04 apart, at most 10 s in all
  hips [x,y,z]           standing 0.95-1.0, fighting stance 0.85-0.9, lunge 0.7-0.75, squat 0.5
  hips_yaw hips_lean chest_yaw chest_lean chest_side      degrees; + turns or leans to the left / forward
  hand.l hand.r          the wrist. Straight arm: about 0.55 from the shoulder; shoulders are at y 1.4, x +-0.17
  look [x,y,z]           the point the eyes are on; the head follows
  foot.l foot.r          {"at":[x,z], "yaw":deg, "heel":deg raised, "up":height}. The same spot in two keys keeps the foot planted,
                         two spots make a step between them. Leave both out while the body is in the air
  fingers.l/r palm.l/r   directions, for a hand that must show something
  elbow.l/r knee.l/r head     only when the side matters
  grip.l grip.r          fist, flat, relaxed, spread, claw, point, grip:<radius in cm>; stays until changed
  blade                  direction of the held thing
PROP   {"kind":"blade"|"stick", "length":70, "radius":1.6, "handle":26, "hand":"r", "second":13}   centimetres; second = other hand down the handle
FACE   {"moods":[{"t":0,"mood":"smile|laugh|smirk|serious|angry|tired|sad|surprised","strength":1}],
        "gaze":[{"t":1,"to":[left,up] degrees}], "say":[{"t":0.5,"text":"..."}], "anime":0..1}

WHAT MAKES IT GOOD
  Time. Ready 0.0, wind-up 0.3-0.4, contact 0.15-0.2 after the push, hold 0.15-0.25, recovery 0.5-0.8 s.
  Hips move about half a metre in 0.35 s, not faster: legs cannot push harder. --natural gives every stretch the time it needs.
  A jump that rises h metres needs 0.9*sqrt(h) s in the air: 0.3 m is 0.5 s.
  Weight. Before a strike the hips go back and down, at contact the front foot carries them.
  Feeling. Show it with the whole body and let the face be seen: look at something, do not hide the head.
  Few keys. Four to seven. When it looks like a puppet, delete keys before adding any.

OPTIONS OF move
  --show out.jpg  frames and the worst places     --takes 3   variants to choose from      --seed 2   other variants
  --natural       time for the weight             --snap 0.5  anime rhythm: fast parts faster, poses longer
  --brain none|host:port   plain curves, or a motion brain on another computer; by default the one of this computer is woken by itself

LOOK CLOSER
  livebone check out.glb --show bad.png                 every flaw a viewer would see, close up from two sides
  livebone sheet out.glb s.jpg --at hand.r --span 0.15 --from 0.5 --to 0.9
  livebone film out.glb out.gif --yaw 60
A CLIP YOU ALREADY HAVE
  livebone fix clip.glb clean.glb                       feet, hair, cloth, nothing through anything; loops stay loops"#;

pub const EXAMPLES: [(&str, &str); 8] = [
    ("punch", include_str!("../examples/punch.json")),
    ("kick", include_str!("../examples/kick.json")),
    ("cut", include_str!("../examples/cut.json")),
    ("jump", include_str!("../examples/jump.json")),
    ("wave", include_str!("../examples/wave.json")),
    ("laugh", include_str!("../examples/laugh.json")),
    ("bow", include_str!("../examples/bow.json")),
    ("walk", include_str!("../examples/walk.json")),
];

pub fn example(name: &str) -> Result<&'static str, String> {
    EXAMPLES.iter().find(|e| e.0 == name).map(|e| e.1).ok_or_else(|| format!("no example '{name}', there are: {}", EXAMPLES.map(|e| e.0).join(", ")))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_example_can_be_read() {
        for (name, text) in super::EXAMPLES {
            let s = crate::make::Script::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(s.keys.len() >= 3 && s.keys.windows(2).all(|k| k[1].t > k[0].t), "{name}");
        }
    }
}

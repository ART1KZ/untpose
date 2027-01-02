//! Everything an agent has to know before its first motion, and motions to start from.

pub const GUIDE: &str = r#"HOW TO MAKE A MOTION
  untpose demo man hero.vrm                 no character at hand? here is one with a face; person, dancer (in a skirt), dog and spider are plain figures
  untpose look hero.glb look.png            see the model
  untpose example punch > my.json           start from a motion that works: punch, kick, cut, jump, wave, laugh, startle, tired, bow, lift, sit, step, hug, wait
  untpose example laughing > my.json        a feeling: take a person who was recorded, no pose anybody thinks up is half as alive. There are:
                                             laughing cheering greeting relieved stretching thinking explaining presenting shrugging refusing
                                             embarrassed surprised worried cowering hurt crying grieving angry
                                             Women and men move differently: laughing-woman cheering-woman stretching-woman
                                             angry-woman, greeting-man thinking-man presenting-man embarrassed-man
                                             On the floor: falling (backwards) collapsing (on the knees, then down) landing (after a jump) lying-down sitting-on-the-floor getting-up crawling
                                             On the way: walking hurrying trudging (sad, tired) swaying (with the hips) staggering (drunk) limping
  untpose move hero.glb my.json out.glb --show out.jpg
                                             three takes with the motion brain, one without it; the best one saved, one picture that shows it all
  Read the report, look at the picture, change the keys, run again. Keys seen before need no new thinking.
  First whether the keys are right: --draft takes a few seconds, one take instead of three (without the brain every run is that quick). What stands in "room" is drawn half transparent, so that hands behind it are seen. untpose rig hero.glb tells which moods this face can show.
  Unsure about a pose? untpose pose hero.glb my.json p.glb --show p.jpg draws every key by itself, key number n at second n.

KEYS   {"keys": [...], "prop": {...}, "face": {...}, "breath": [...], "style": "anime"}
  Space: metres of an average person whose pelvis stands at 1.0. +x to the left of the body, +y up, +z forward.
  The same numbers fit every model, whatever its size: where an arm is shorter, the hand goes that way as far as it can.
  Only t is needed. WHAT HAPPENS TO WHAT YOU LEAVE OUT depends on the motion brain, which is fetched once: `untpose brain` tells whether it is
  here and what its agreement says; only the person can agree.
    With the brain it is invented, and that is what makes it alive. Say what matters (where the fist lands, where a foot steps, how the trunk leans), nothing else.
    Without it nobody invents anything: an arm, the trunk or the head goes on from the last key that speaks of it to the next one that does, and behind the
    last one it goes to rest; a foot stays where it stood. Every step, turn and shift of weight is yours to say: 8-25 keys. Where a recorded person fits, begin there.
  t                      seconds; keys at least 0.04 apart, at most 10 s in all
  hips [x,y,z]           standing straight 1.0-1.02, at ease 0.98, fighting stance 0.85-0.9, lunge 0.7-0.75, squat 0.5
  hips_yaw hips_lean chest_yaw chest_lean chest_side      degrees; + turns or leans to the left / forward
                         without hips_yaw the pelvis faces the way the feet point
  hand.l hand.r          the wrist; the open hand goes on for another 0.18, so a raised hand ends that much higher. Shoulders are at y 1.4, x +-0.17, a straight arm is 0.55: hanging down it ends at y 0.88.
                         The same spot in two keys in a row holds the hand there, and fingers and palm if both keys say them
  touch.l touch.r        a place on the own body the hand lies on: chest belly side hip thigh knee mouth chin cheek forehead ear nape throat,
                         and shoulder arm forearm hand of the other arm. The palm stays there however the body moves; a hand.l in
                         the same key means nothing then. People touch
                         themselves all the time; a hand that stops in the air in front of the belly looks like a puppet.
                         "~cheek" slides there from the place of the key before without leaving the skin: forehead, then "~ear", wipes sweat.
                         "rest" lets the arm hang from the shoulder, as low as it is long. The trunk does not help a hand: lean yourself when it has far to go.
                         Or a thing the body carries, a guitar or a bag: "Name:0.7:under". `untpose rig` tells the names. The number is
                         how far along its longest way, from the thick end; from the right or the bottom if both ends are alike.
                         On "front" the hand lies flat, "back", "over" and "under" close around it: say its radius, "grip:2.2" in cm.
                         "Name:0.7:front:0.5" is half way to its upper edge, -0.5 to the lower one.
                         Another number in the next key slides the hand along. Leave the elbows out, they find their own place
  shoulders [up,fwd]     -1 to 1: [0.8,0] up in fear or cold, [-0.6,0] down when tired or relieved, [0,0.6] forward to hide
  look [x,y,z]           the point the eyes are on; the neck and the head follow, not the chest. Or something that moves with her:
                         "ahead", "down" (the chin on the chest: from the front only hair is seen), "hand.l", "Guitar:0.8". With a recording take these: a point of the room is soon beside her
  foot.l foot.r          {"at":[x,z], "yaw":deg, "heel":deg, "up":height}. "at" is the middle of the sole. heel + lifts the heel,
                         - lifts the toes: a step comes down with -20 and lies flat 0.2 s later; up lifts the whole foot. The same spot
                         in two keys keeps the foot planted, two spots make a step. Let one foot stand while the other steps. In the
                         air leave both out
                         On a wall beside the body: "side" 90 for one at the left of the foot, -90 at the right, and "up" says how high on it:
                         "foot.l": {"at":[0.4,0.1], "up":0.6, "side":90} with "hips":[0,1.1,0]. Such a foot carries the body as one on the ground
                         does, so leave the other one out while it swings. An ankle rolls 56 degrees at most: the leg has to reach over to the
                         wall, so keep the hips 0.4 away from it or a little more
  fingers.l/r palm.l/r   directions [x,y,z], for a hand that must show something, and for a fast arm that swings over the head: said in every key of the swing, or the forearm
                         turns over on the way. Two wrists 0.07 apart with palms towards each other are palm on palm
  elbow.l/r knee.l/r     a point on the side where it bends; only when the side matters.    head: the point of the head joint
  grip.l grip.r          fist, flat, soft, relaxed, spread, claw, point, grip:<radius in cm>; stays until changed. A hand that touches is soft
                         by itself: its fingers close until they lie on the skin, around a neck for example. Single fingers after
                         it bend more or less, -1 to 1: "claw index+0.6 ring-0.3" plucks a string, "relaxed thumb+0.8" types
  blade                  direction of the held thing
ROOM   "room": [{"name":"Bench", "size":[1.2,0.45,0.4], "at":[0,-0.25], "yaw":0, "up":0}]   what stands around the body, as boxes: wide, high, deep; "at" is
       the middle on the floor (left, forward), "up" how high its underside is. In metres like the keys. Nothing goes through them.
       It may move: "path": [{"t":1.2}, {"t":2.0, "at":[0,0.3], "up":0.85, "yaw":0}] stands until 1.2 s and is lifted then; hands that touch it on
       "Box:0.5:left" and "Box:0.5:right" take it along: once lifted it goes where they go, and the body leans and crouches as far as they need. Tell the
       touch 0.15 s before it is lifted, or nobody has hold of it yet. A door is a box whose yaw changes. "keep": true writes it into the file as well.
       Sit: hips over the bench, at about the height of a pelvis on it: it lands on the seat by itself. Nobody can sit on nothing.
       Step on it: "foot.l": {"at":[..],"up":0.2} with the height of the top. Touch: "touch.r": "Wall:0.5:front" is the side the body is on,
       "over" its top, "back" the far side; grip.r "grip:3" closes around an edge or a rail. look can be "Bench" too.
RECORDING "recording": {"file":"guitar.bvh", "from":2.0, "to":6.0, "clip":"name", "mirror":false}   a person who was recorded moves the body: BVH, GLB,
       VRM or VRMA (it brings its face along, unless the keys have one) in the folder of the keys, or "people:laughing" from inside the program. "head":false leaves the head to the keys (a violinist holds the violin with the chin). The keys then say only what is different, above all what the hands touch; even no keys at all are fine.
       A difference comes and goes within a third of a second around its key and stays between two keys in a row that both speak of that part: a person who shall
       sit through a scene that was recorded standing needs "hips" and both feet in every key from there on.
       It is as long as it is: no key lies behind its end, and one clip has one recording. A touch holds between two keys next to each other that both say it, so
       say it again in every key in between. The fingers of the recording stay on a hand no key says anything about.
PROP   {"kind":"blade"|"stick", "length":70, "radius":1.6, "handle":26, "hand":"r", "second":13}   centimetres; second = other hand down the handle
       {"bone":"Staff", "hand":"l"} is something the model holds already; `untpose rig` names it. "blade" in a key says where it points.
BREATH "breath": [{"t":0,"breath":"calm|deep|fast|pant|gasp|hold|out|sigh|sob|laugh","strength":1}]   without it she breathes quietly, and out with every accent.
       A strong breath also opens the lips: "deep" and then "sigh" is a visible "phew"
FACE   {"moods":[{"t":0,"mood":"calm|smile|laugh|smirk|serious|angry|tired|sad|surprised","strength":1}],
        or a mixture: flinch scared brave shy relief pain effort shout disgust yawn
        "gaze":[{"t":1,"to":[left,up] degrees}], "say":[{"t":0.5,"text":"..."}], "anime":0..1}
        "time" in a line of "say" is how many seconds it takes, guessed from the text without it; "seed" lets somebody blink at other moments;
        the lips read Latin and Russian letters and kana: a line in another script, kanji too, is written as it is spoken, "nihao";
        "still": true keeps the lids where the mood has them

LOOP   "loop": 4.0     one round takes four seconds and ends as it began, with fingers, breath, hair and cloth: waiting, walking, breathing. The first
       key is the last one too, say it once; no key at the end. "loop": true if your last key is the first one again already
ABOUT  "about": "..."  a line for people who read the file; it does nothing
OFF    "off": ["breath", "blink", "hair", "cloth", "soft", "wrists"]   all of these come by themselves; what is named here is left alone, for example
       when the game moves the hair by its own physics. The same for a finished clip: fix ... --off hair,cloth
SOFT   "soft": 0..1    chest, belly and seat swing a little after the body and settle, where the model has bones for them; 1 by default, 0 keeps them still

STYLE  "anime" | "heavy" | "gentle" | your own numbers, here or in a file for --style:
       {"burst": {"snap":0.7, "windup":0.5, "overshoot":0.5, "hold":0.2}, "rest": {"drag":0.4}}
       A style is a contrast: burst is for the moments that matter, rest for everything else. "accent": 0..1 in a key says how much
       of a burst its arrival is; without any accent the fastest arrival gets one, but not with "gentle". Accents, the first and
       the last key keep their time, the keys between them go along with the rhythm.
       snap       0..1  fast parts faster, slow parts slower          windup     0..1  the body goes the other way first
       overshoot  0..1  a little too far and back                     hold       0..0.5 seconds the pose lives on after the key
       drag       0..1  head and arms come later than the trunk
       One to three accents in a motion; when everything bursts, nothing does. Good poses first: a style cannot save a weak one.

WHAT MAKES IT GOOD
  Time. Ready 0.0, wind-up 0.3-0.4, contact 0.15-0.2 after the push, hold 0.15-0.25, recovery 0.5-0.8 s.
  Hips move about half a metre in 0.35 s, not faster: legs cannot push harder. --natural gives every stretch the time it needs.
  A jump that rises h metres needs 0.9*sqrt(h) s in the air: 0.3 m is 0.5 s.
  Weight. Before a strike the hips go back and down, at contact the front foot carries them.
  Feeling. Show it with the whole body and let the face be seen: look at something, do not hide the head. First the cause, then the feeling.
  From inside it goes eyes, brows, breath, head, shoulders, hands, weight, 2-4 frames apart; a shock goes lids, neck, trunk, arms, legs.
  It leaves more slowly than it came, the brows last. A held pose still breathes.
  With the motion brain: few keys. Four to seven. When it looks like a puppet, delete keys before adding any.
  Without it: a key for every pose a comic would draw, and one more where the body is on the way: the pelvis goes first, the chest follows, the hand comes last.
  Nothing stands still: over a long pose shift the weight and turn the head a little.

THE PICTURE   frames in reading order, a red time is a key; the keys from the front; the worst places from two sides, numbered as in the report
THE REPORT    "flaws in each take, less is better", then every flaw with its second, its size and what to change. A few centimetres of hair, cloth or strings are hardly seen; what goes through a face or a hand is.
              A clean report does not mean a good motion: look at it, best as a film.
IN A GAME     the clip is called as its file, --name says otherwise. The body really goes where the keys send it: in most engines that is root motion, on the pelvis
NEXT          --seed 2 another idea   --takes 6 more to choose from   --take 2 the same one again, with another face or style   --style anime sharp and then calm   untpose move --help   all options

LOOK CLOSER
  untpose check out.glb --show bad.png                 every flaw a viewer would see, close up from two sides
  untpose check out.glb --like keys.json               how much of the recorded person is left: lean, limbs, speed, feet; or name the recording itself
  untpose sheet out.glb face.jpg --at head --yaw 0     the face from the front; --yaw 90 is the left side, without --yaw it is half way between
  untpose move ... --why hand.l@0.8                    a hand or a foot is not where you asked: what turns it and what pushes it away, round by round
  untpose sheet out.glb s.jpg --at hand.r --span 0.15 --from 0.5 --to 0.9
  untpose sheet out.glb burst.jpg --from 0.5 --to 1.0 --count 15      almost every frame of a burst: what happens between two pictures
  untpose film out.glb out.gif --yaw 60
EVERY VRM CHARACTER
  untpose move hero.vrm keys.json wave.vrma            the motion alone, for any other VRM character too: body, fingers, feelings. No hair, no cloth, no things in it
A CLIP YOU ALREADY HAVE
  untpose fix clip.glb clean.glb                       feet, hair, cloth, nothing through anything; loops stay loops. A body with nothing wrong is left alone. It tells what it changed most: look at both there, clean is not always better
  Is one arm wrong and the rest good? Take the clip as the recording and say only that arm: {"recording":{"file":"clip.glb"},"keys":[{"t":0,"touch.l":"rest"},{"t":2,"touch.l":"rest"}]}"#;

pub const EXAMPLES: [(&str, &str); 14] = [
    ("punch", include_str!("../examples/punch.json")),
    ("kick", include_str!("../examples/kick.json")),
    ("cut", include_str!("../examples/cut.json")),
    ("jump", include_str!("../examples/jump.json")),
    ("wave", include_str!("../examples/wave.json")),
    ("laugh", include_str!("../examples/laugh.json")),
    ("startle", include_str!("../examples/startle.json")),
    ("tired", include_str!("../examples/tired.json")),
    ("bow", include_str!("../examples/bow.json")),
    ("lift", include_str!("../examples/lift.json")),
    ("sit", include_str!("../examples/sit.json")),
    ("step", include_str!("../examples/step.json")),
    ("hug", include_str!("../examples/hug.json")),
    ("wait", include_str!("../examples/wait.json")),
];

pub fn example(name: &str) -> Result<&'static str, String> {
    if name.is_empty() {
        return Err(format!(
            "which one? Keys: {}. Recorded people: {}",
            EXAMPLES.map(|e| e.0).join(", "),
            crate::people::names()
        ));
    }
    EXAMPLES.iter().find(|e| e.0 == name).map(|e| e.1).or_else(|| crate::people::find(name).map(|p| p.keys)).ok_or_else(
        || {
            format!(
                "no example '{name}', there are: {}; and recorded people: {}",
                EXAMPLES.map(|e| e.0).join(", "),
                crate::people::names()
            )
        },
    )
}

#[cfg(test)]
mod tests {
    /// The words a part of the keys may say: whoever is asked about one that is not there tells all of them.
    fn words<T: serde::de::DeserializeOwned>() -> Vec<String> {
        let why = serde_json::from_str::<T>(r#"{"?":0}"#).err().map_or(String::new(), |e| e.to_string());
        why.split('`').skip(3).step_by(2).map(str::to_owned).collect()
    }

    /// A field nobody can read about is not there.
    #[test]
    fn every_field_is_in_the_guide() {
        let all = [
            ("a script", crate::script::FIELDS.map(str::to_owned).to_vec()),
            ("a key", words::<crate::solve::Key>()),
            ("a foot", words::<crate::solve::Foot>()),
            ("the face", words::<crate::face::Face>()),
            ("a mood", words::<crate::face::Mood>()),
            ("a gaze", words::<crate::face::Gaze>()),
            ("a line", words::<crate::face::Line>()),
            ("a breath", words::<crate::life::Breath>()),
            ("the prop", words::<crate::prop::Prop>()),
            ("a recording", words::<crate::record::Recording>()),
            ("the room", words::<crate::room::Wish>()),
            ("a step of a thing", words::<crate::room::Step>()),
            ("a style", words::<crate::style::Style>()),
            ("a feel", words::<crate::style::Feel>()),
        ];
        let told: std::collections::HashSet<&str> = super::GUIDE
            .split(|c: char| !(c.is_alphanumeric() || "_.".contains(c)))
            .map(|w| w.trim_matches('.'))
            .collect();
        // "elbow.l/r" tells of two.
        let both = |w: &str| w.strip_suffix(".r").is_some_and(|x| super::GUIDE.contains(&format!("{x}.l/r")));
        for (of, words) in all {
            assert!(!words.is_empty(), "{of} takes any word");
            for w in words {
                assert!(told.contains(&w.as_str()) || both(&w), "the guide says nothing about \"{w}\" of {of}");
            }
        }
    }

    #[test]
    fn every_example_can_be_read() {
        for (name, text) in super::EXAMPLES {
            let s = crate::script::Script::parse(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(s.keys.len() >= 3 && s.keys.windows(2).all(|k| k[1].t > k[0].t), "{name}");
        }
    }
}

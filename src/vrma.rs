//! Motions in the VRM animation format, files that end in .vrma: they belong to nobody and play on every VRM character.
//! <https://github.com/vrm-c/vrm-specification/tree/master/specification/VRMC_vrm_animation-1.0>
use crate::{
    Res, export,
    limb::World,
    model::{Clip, Model},
    motion::Motion,
    rig::Rig,
};
use glam::{Quat, Vec3};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub fn is(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vrma"))
}

/// What the format calls a part of the body.
fn bone(role: &str) -> Option<String> {
    let (part, side) = role.split_once('.').map_or((role, None), |(a, s)| (a, Some(s)));
    let Some(side) = side else {
        return ["hips", "neck", "head", "jaw"].contains(&part).then(|| part.to_owned());
    };
    let finger = |name: &str| {
        let joints =
            if name == "Thumb" { ["Metacarpal", "Proximal", "Distal"] } else { ["Proximal", "Intermediate", "Distal"] };
        let nth = part.chars().last()?.to_digit(10)? as usize;
        Some(format!("{name}{}", joints.get(nth.checked_sub(1)?)?))
    };
    let name = match part {
        "clavicle" => "Shoulder".to_owned(),
        "arm" => "UpperArm".to_owned(),
        "forearm" => "LowerArm".to_owned(),
        "hand" => "Hand".to_owned(),
        "thigh" => "UpperLeg".to_owned(),
        "shin" => "LowerLeg".to_owned(),
        "foot" => "Foot".to_owned(),
        "toe" => "Toes".to_owned(),
        _ => ["Thumb", "Index", "Middle", "Ring", "Little"]
            .into_iter()
            .find(|x| part.starts_with(&x.to_lowercase()))
            .and_then(finger)?,
    };
    Some(format!("{}{name}", if side == "l" { "left" } else { "right" }))
}

/// Bones of the body by the names of the format. A back may have any number of joints, and there are names for three of them.
fn named(m: &Model, r: &Rig) -> Vec<(String, usize)> {
    // The format knows no joint of a finger without the ones before it. A file may have left the first one without a number.
    let whole = |role: &str| {
        let (part, side) = role.split_once('.').unwrap_or((role, ""));
        let finger = part.trim_end_matches(|c: char| c.is_ascii_digit());
        let nth = part[finger.len()..].parse().unwrap_or(1);
        side.is_empty() || (1..nth).all(|k: usize| r.roles.contains_key(&format!("{finger}{k}.{side}")))
    };
    let mut all: Vec<(String, usize)> =
        r.roles.iter().filter(|x| whole(x.0)).filter_map(|(role, b)| Some((bone(role)?, *b))).collect();
    let mut back: Vec<usize> = r
        .roles
        .iter()
        .filter(|x| ["spine", "chest", "upperchest"].contains(&x.0.split('.').next().unwrap_or("")))
        .map(|x| *x.1)
        .collect();
    back.sort_by_key(|b| m.up(*b).count());
    back.dedup();
    let picked = match back[..] {
        [] => Vec::new(),
        [one] => vec![one],
        [low, high] => vec![low, high],
        [low, .., high] => vec![low, back[back.len() / 2], high],
    };
    all.extend(["spine", "chest", "upperChest"].iter().zip(picked).map(|(n, b)| ((*n).to_owned(), b)));
    all
}

/// What the format calls a feeling or a sound of the mouth; the older VRM had other words for them.
fn feeling(look: &str) -> Option<&'static str> {
    Some(match look.to_lowercase().as_str() {
        "happy" | "joy" => "happy",
        "relaxed" | "fun" => "relaxed",
        "sad" | "sorrow" => "sad",
        "angry" => "angry",
        "surprised" => "surprised",
        "aa" | "a" => "aa",
        "ih" | "i" => "ih",
        "ou" | "u" => "ou",
        "ee" | "e" => "ee",
        "oh" | "o" => "oh",
        "blink" => "blink",
        "blinkleft" | "blink_l" => "blinkLeft",
        "blinkright" | "blink_r" => "blinkRight",
        _ => return None,
    })
}

/// A feeling and the shapes behind it: mesh, shape, how much of it.
struct Look {
    name: &'static str,
    /// One of the shapes is enough: a face from VRoid is moved in its three parts, brows, eyes and mouth.
    any: bool,
    binds: Vec<(usize, usize, f32)>,
}

/// What this face can show. The ones made of more shapes come first: they say more about what is meant.
fn face(m: &Model) -> Vec<Look> {
    let mut parts: BTreeMap<&str, Vec<(usize, usize, f32)>> = BTreeMap::new();
    for (k, mesh) in m.meshes.iter().enumerate() {
        for (i, shape) in mesh.shapes.iter().enumerate() {
            let word = ["Fcl_BRW_", "Fcl_EYE_", "Fcl_MTH_"].iter().find_map(|x| Some(shape.name.split_once(x)?.1));
            if let Some(name) = word.filter(|w| w.len() > 1).and_then(feeling) {
                parts.entry(name).or_default().push((k, i, 1.0));
            }
        }
    }
    let mut all = Vec::new();
    for (look, binds) in &m.looks {
        let Some(name) = feeling(look) else { continue };
        let binds = binds.iter().copied().filter(|b| b.2 > 0.0);
        match parts.get_mut(name) {
            // Some clips move the parts and some the one shape for the whole face.
            Some(there) => there.extend(binds),
            None => all.push(Look { name, any: false, binds: binds.collect() }),
        }
    }
    all.retain(|x| !x.binds.is_empty());
    if all.is_empty() && parts.is_empty() {
        // No VRM: the names of the shapes are all there is.
        all.extend(crate::face::in_words(m).into_iter().map(|(name, binds)| Look { name, any: true, binds }));
    }
    all.extend(parts.into_iter().map(|(name, binds)| Look { name, any: true, binds }));
    all.sort_by_key(|x| std::cmp::Reverse(x.binds.len()));
    all
}

/// How much of every feeling is in each frame.
fn feelings(m: &Model, c: &Clip) -> Vec<(String, Vec<f32>)> {
    // A file of this kind that is written again has no face, only the words for it.
    if m.meshes.is_empty() {
        let told = m.feelings.iter().filter(|x| x.0 != GAZE);
        return told.map(|(n, k)| (n.clone(), c.frames.iter().map(|p| p.local[*k].t.x).collect())).collect();
    }
    let looks = face(m);
    let mut out: Vec<(String, Vec<f32>)> =
        looks.iter().map(|x| (x.name.to_owned(), vec![0.0; c.frames.len()])).collect();
    for (f, p) in c.frames.iter().enumerate() {
        // What one feeling explains is not told again by the next.
        let mut left = p.shapes.clone();
        // Nor is it a feeling what this character looks like all the time.
        for (l, mesh) in left.iter_mut().zip(&m.meshes) {
            l.iter_mut().zip(&mesh.worn).for_each(|(l, was)| *l = (*l - was).max(0.0));
        }
        for (x, out) in looks.iter().zip(&mut out) {
            let shares = x.binds.iter().map(|(k, i, by)| left[*k][*i] / by);
            let w = if x.any { shares.fold(0.0, f32::max) } else { shares.fold(f32::MAX, f32::min) };
            if w < 0.004 {
                continue;
            }
            out.1[f] = w.min(1.0);
            for (k, i, by) in &x.binds {
                left[*k][*i] = (left[*k][*i] - w * by).max(0.0);
            }
        }
    }
    out.retain(|x| x.1.iter().any(|w| *w > 0.0));
    out
}

/// Turns the bones of a body as it was built into a T-pose: the format counts every turn from there. Up to 12 degrees off counts as one.
fn into_t(r: &Rig, rest: &World, turn: Quat) -> BTreeMap<usize, Quat> {
    let mut out = BTreeMap::new();
    let down = Vec3::NEG_Y;
    for (side, x) in [("l", Vec3::X), ("r", Vec3::NEG_X)] {
        for (limb, to) in [(["arm", "forearm", "hand", "middle1"], x), (["thigh", "shin", "foot", ""], down)] {
            let limb = limb.map(|part| r.get(&format!("{part}.{side}")));
            // What a bone further up was turned by takes the ones below it along.
            let mut by = Quat::IDENTITY;
            for ends in limb.windows(2) {
                let [Some(from), end] = ends else { continue };
                if let Some(end) = end {
                    let way = (by * turn * (rest.at(*end) - rest.at(*from))).normalize_or(to);
                    if way.angle_between(to) > 12f32.to_radians() {
                        by = Quat::from_rotation_arc(way, to) * by;
                    }
                } else if to == down {
                    // A foot stands flat however the leg above it was built.
                    by = Quat::IDENTITY;
                }
                out.insert(*from, by);
            }
            if to != down {
                let fingers = r.roles.iter().filter(|(role, _)| {
                    let part = role.strip_suffix(side).and_then(|x| x.strip_suffix('.'));
                    part.is_some_and(|x| x.ends_with(|c: char| c.is_ascii_digit()))
                });
                out.extend(fingers.map(|x| (*x.1, by)));
            }
        }
    }
    out
}

pub fn save(dst: &Path, m: &Model, clip: &Clip) -> Res<()> {
    let r = Rig::detect(m)?;
    if r.legs.len() != 2 || r.get("arm.l").is_none() || r.get("arm.r").is_none() {
        return Err("a .vrma is for bodies with two arms and two legs: let the new file end in .glb".into());
    }
    let bones = named(m, &r);
    let up: Vec<Option<usize>> =
        bones.iter().map(|x| m.up(x.1).skip(1).find_map(|p| bones.iter().position(|y| y.1 == p))).collect();
    let hips = bones.iter().position(|x| x.0 == "hips").ok_or("this body has no hips, and a .vrma needs them")?;
    let rest = World::of(m, &m.rest());
    let turn = r.facing().inverse();
    let t_pose = into_t(&r, &rest, turn);
    let straight = |b: usize| t_pose.get(&b).copied().unwrap_or(Quat::IDENTITY);
    let place = |w: &World, b: usize| turn * (w.at(b) - Vec3::Y * r.floor) / r.metre;

    let worlds: Vec<World> = clip.frames.iter().map(|p| World::of(m, p)).collect();
    // How far every bone has turned from its T-pose, seen from the room: that is the same for everybody.
    let turns: Vec<Vec<Quat>> = worlds
        .iter()
        .map(|w| {
            let of = |b: usize| {
                (turn * w.rot(b) * rest.rot(b).inverse() * turn.inverse() * straight(b).inverse()).normalize()
            };
            bones.iter().map(|x| of(x.1)).collect()
        })
        .collect();

    let mut doc = json!({
        "asset": {"version": "2.0", "generator": "untpose, https://github.com/ART1KZ/untpose"},
        "extensionsUsed": ["VRMC_vrm_animation"],
        "scene": 0,
        "buffers": [{}],
    });
    let mut bin = Vec::new();
    let times: Vec<f32> = (0..worlds.len()).map(|f| f as f32 / clip.fps).collect();
    let time = export::push(&mut doc, &mut bin, &times, "SCALAR", Some((0.0, *times.last().unwrap_or(&0.0))));
    let once = export::push(&mut doc, &mut bin, &[0.0], "SCALAR", Some((0.0, 0.0)));
    let (mut channels, mut samplers) = (Vec::new(), Vec::new());
    let mut track = |doc: &mut Value, node: usize, path: &str, data: &[f32], still: bool| {
        let kind = if path == "rotation" { "VEC4" } else { "VEC3" };
        let output = export::push(doc, &mut bin, data, kind, None);
        channels.push(json!({"sampler": samplers.len(), "target": {"node": node, "path": path}}));
        samplers.push(json!({"input": if still { once } else { time }, "output": output, "interpolation": "LINEAR"}));
    };
    let mut nodes = Vec::new();
    for (i, (name, b)) in bones.iter().enumerate() {
        let at = match up[i] {
            Some(p) => straight(bones[p].1) * (place(&rest, *b) - place(&rest, bones[p].1)),
            None => place(&rest, *b),
        };
        let children: Vec<usize> = (0..bones.len()).filter(|k| up[*k] == Some(i)).collect();
        nodes.push(json!({"name": name, "translation": at.to_array()}));
        if !children.is_empty() {
            nodes[i]["children"] = json!(children);
        }
        let mut last = Quat::IDENTITY;
        let own: Vec<Quat> = turns
            .iter()
            .map(|t| {
                let q = up[i].map_or(t[i], |p| t[p].inverse() * t[i]).normalize();
                // The short way round from the frame before.
                last = if q.dot(last) < 0.0 { -q } else { q };
                last
            })
            .collect();
        // A finger that keeps its bend for the whole clip needs to say so only once.
        let still = own.iter().all(|q| q.abs_diff_eq(own[0], 5e-4));
        let data: Vec<f32> = own.iter().take(if still { 1 } else { own.len() }).flat_map(|q| q.to_array()).collect();
        track(&mut doc, i, "rotation", &data, still);
    }
    let way: Vec<f32> = worlds.iter().flat_map(|w| place(w, bones[hips].1).to_array()).collect();
    track(&mut doc, hips, "translation", &way, false);
    let (mut preset, mut custom) = (serde_json::Map::new(), serde_json::Map::new());
    let mut words = Vec::new();
    for (name, much) in feelings(m, clip) {
        let list = if feeling(&name) == Some(name.as_str()) { &mut preset } else { &mut custom };
        list.insert(name.clone(), json!({"node": nodes.len()}));
        track(
            &mut doc,
            nodes.len(),
            "translation",
            &much.iter().flat_map(|w| [*w, 0.0, 0.0]).collect::<Vec<_>>(),
            false,
        );
        nodes.push(json!({"name": name}));
        words.push(name);
    }
    let human: serde_json::Map<String, Value> =
        bones.iter().enumerate().map(|(i, x)| (x.0.clone(), json!({"node": i}))).collect();
    let mut own = json!({"specVersion": "1.0", "humanoid": {"humanBones": human}});
    if !words.is_empty() {
        own["expressions"] = json!({"preset": preset, "custom": custom});
    }
    let tops: Vec<usize> = (0..nodes.len()).filter(|i| up.get(*i).copied().flatten().is_none()).collect();
    doc["scenes"] = json!([{"nodes": tops}]);
    doc["nodes"] = json!(nodes);
    doc["extensions"] = json!({"VRMC_vrm_animation": own});
    doc["animations"] = json!([{"name": clip.name, "channels": channels, "samplers": samplers}]);
    crate::model::write(dst, doc, bin)?;
    say!(
        "  {}: the motion alone, for any VRM character; the face {}{}",
        dst.display(),
        if words.is_empty() { "does nothing in it".to_owned() } else { format!("has {}", words.join(", ")) },
        if m.feelings.iter().any(|x| x.0 == GAZE) { "; the gaze of the old file is not in it" } else { "" }
    );
    Ok(())
}

/// The word a recording keeps its gaze under.
const GAZE: &str = "lookAt";

/// A file of this kind says itself which node is which bone, whatever it is called. Gives the nodes of its feelings, and of its gaze.
pub fn told(json: &mut Value) -> Vec<(String, usize)> {
    let own = json["extensions"]["VRMC_vrm_animation"].take();
    let node = |x: &Value| x["node"].as_u64().map(|n| n as usize);
    let human = own["humanoid"]["humanBones"].as_object();
    for (name, x) in human.into_iter().flatten() {
        // The newer VRM counts a thumb from the palm, and nobody else does.
        let deep =
            human.is_some_and(|h| h.contains_key("leftThumbMetacarpal") || h.contains_key("rightThumbMetacarpal"));
        let name = if deep {
            name.replace("ThumbProximal", "ThumbIntermediate").replace("ThumbMetacarpal", "ThumbProximal")
        } else {
            name.clone()
        };
        if let Some(n) = node(x).and_then(|n| json["nodes"].get_mut(n)) {
            n["name"] = json!(name);
        }
    }
    let count = json["nodes"].as_array().map_or(0, Vec::len);
    let kinds = ["preset", "custom"].map(|k| own["expressions"][k].as_object());
    let mut out: Vec<(String, usize)> =
        kinds.into_iter().flatten().flatten().filter_map(|(name, x)| Some((name.clone(), node(x)?))).collect();
    out.extend(node(&own["lookAt"]).map(|n| (GAZE.to_owned(), n)));
    out.retain(|x| x.1 < count);
    out
}

/// Whether the recording says itself when it blinks.
pub fn blinks(mo: &Motion) -> bool {
    mo.feelings.iter().any(|x| x.0.starts_with("blink") && x.1.iter().any(|w| *w > 0.3))
}

/// Puts the feelings of a recording on the face, unless the keys have some of their own. Says what could not be taken.
pub fn wear(m: &Model, c: &mut Clip, mo: &Motion, own: bool) -> Vec<String> {
    let mut notes = Vec::new();
    let mut felt: Vec<_> = mo.feelings.iter().filter(|x| x.0 != GAZE && x.1.iter().any(|w| *w > 0.02)).collect();
    if own && !felt.is_empty() {
        notes.push("the recording has a face too, but the one of the keys is taken".to_owned());
    }
    // Blinks first, the rest looks at them.
    felt.sort_by_key(|x| !x.0.starts_with("blink"));
    let lids = crate::face::lids(m);
    let mut missing = Vec::new();
    for (name, much) in felt.iter().filter(|_| !own) {
        let binds: Vec<_> =
            m.looks.iter().filter(|l| feeling(&l.0) == Some(name.as_str())).flat_map(|l| l.1.iter().copied()).collect();
        if binds.is_empty() {
            missing.push(name.as_str());
        }
        // Eyes that laughter has closed already do not blink: both together push the lids down into the cheeks. The rest leaves them open.
        let shut = if name.as_str() == "happy" { 1.0 } else { 0.35 };
        let shuts = !name.starts_with("blink") && !matches!(name.as_str(), "aa" | "ih" | "ou" | "ee" | "oh");
        let last = c.frames.len().max(2) - 1;
        for (f, p) in c.frames.iter_mut().enumerate() {
            // A style may have given the clip another length.
            let w = much[(f as f32 / last as f32 * (much.len() - 1) as f32).round() as usize].clamp(0.0, 1.0);
            for (k, i, _) in lids.iter().filter(|_| shuts && !binds.is_empty()) {
                p.shapes[*k][*i] *= 1.0 - w * shut;
            }
            for (k, i, by) in &binds {
                p.shapes[*k][*i] = p.shapes[*k][*i].max(w * by);
            }
        }
    }
    if !missing.is_empty() {
        notes.push(format!("the recording shows {} and this face has nothing to do it with", missing.join(", ")));
    }
    if mo.feelings.iter().any(|x| x.0 == GAZE) {
        notes.push("the gaze of the recording is not taken: say `look` in the keys".to_owned());
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record;

    #[test]
    fn no_joint_of_a_finger_without_the_ones_before_it() {
        let (mut m, _) = crate::demo::body("person");
        let first = m.find("LeftIndexProximal").unwrap();
        m.nodes[first].name = "LeftIndex".into();
        let all = named(&m, &Rig::detect(&m).unwrap());
        let count = |x: &str| all.iter().filter(|b| b.0.starts_with(x)).count();
        assert_eq!([count("leftIndex"), count("leftMiddle"), count("rightIndex")], [0, 3, 3]);
    }

    /// The motion comes back out of the file as it went in, the smile too, and a body whose arms hang when it is built says the same as one in a T-pose.
    #[test]
    fn a_motion_goes_through_the_file() {
        let man = Path::new("assets/man.vrm");
        let m = Model::open(man, false).unwrap();
        let r = Rig::detect(&m).unwrap();
        let mut c =
            crate::gait::walk(&m, &r, &crate::gait::Walk { gait: "walk".into(), speed: 1.0, time: 1.5, seed: 1 })
                .unwrap();
        let joy = m.looks.iter().find(|x| feeling(&x.0) == Some("happy")).expect("man can smile").1.clone();
        let last = c.frames.len() - 1;
        for (f, p) in c.frames.iter_mut().enumerate() {
            for (k, i, by) in &joy {
                p.shapes[*k][*i] = by * f as f32 / last as f32;
            }
        }
        // What lies in the file, and what a recording makes of it: that one is calmed on the way.
        let read = |m: &Model, c: &Clip, name: &str| {
            let file = std::env::temp_dir().join(format!("untpose-{name}-{}.vrma", std::process::id()));
            export::save(man, &file, m, std::slice::from_ref(c)).unwrap();
            let wish = serde_json::from_value(json!({"file": file.to_string_lossy()})).unwrap();
            let (mo, raw) = (record::read(&wish, c.fps).unwrap(), Model::open(&file, false).unwrap());
            let _ = std::fs::remove_file(&file);
            (record::of(&raw, &Rig::detect(&raw).unwrap(), &raw.clips[0], 0.0, last as f32 / c.fps, c.fps), mo)
        };
        let (back, recorded) = read(&m, &c, "man");
        let here = record::of(&m, &r, &c, 0.0, last as f32 / c.fps, c.fps);
        assert_eq!(back.rotations.len(), here.rotations.len());
        let find =
            |mo: &Motion, role: &str| mo.roles.iter().position(|x| x == role).unwrap_or_else(|| panic!("no {role}"));
        for role in [
            "hips",
            "chest",
            "head",
            "arm.l",
            "forearm.r",
            "hand.l",
            "thigh.r",
            "shin.l",
            "foot.r",
            "thumb1.l",
            "thumb2.l",
            "index2.r",
        ] {
            let (a, b) = (find(&here, role), find(&back, role));
            for f in (0..last).step_by(5) {
                let [x, y] = [here.rotations[f][a], back.rotations[f][b]].map(Quat::from_array);
                assert!(x.angle_between(y) < 0.03, "{role} at {f}: {:.1} degrees off", x.angle_between(y).to_degrees());
            }
        }
        let smile = &recorded.feelings.iter().find(|x| x.0 == "happy").expect("the smile is gone").1;
        assert!(smile[0] < 0.01 && (smile[last] - 1.0).abs() < 0.01, "{smile:?}");
        // On the face again, but not over a face that the keys ask for.
        let (mut bare, mut own) = (c.clone(), c.clone());
        for p in bare.frames.iter_mut().chain(&mut own.frames) {
            p.shapes.iter_mut().flatten().for_each(|w| *w = 0.0);
        }
        assert!(wear(&m, &mut bare, &recorded, false).is_empty() && wear(&m, &mut own, &recorded, true).len() == 1);
        let (k, i, by) = joy[0];
        assert!((bare.frames[last].shapes[k][i] - by).abs() < 0.01 && own.frames[last].shapes[k][i] == 0.0);

        // Laughing eyes are shut already: a blink on top of them pushes the lids down into the cheeks.
        let lids = crate::face::lids(&m);
        let mut blinking = bare.clone();
        for p in &mut blinking.frames {
            lids.iter().for_each(|(k, i, _)| p.shapes[*k][*i] = 1.0);
        }
        wear(&m, &mut blinking, &recorded, false);
        let shut = |f: usize| lids.iter().map(|(k, i, _)| blinking.frames[f].shapes[*k][*i]).fold(0.0, f32::max);
        assert!(shut(0) > 0.95 && shut(last) < 0.05, "{} and {}", shut(0), shut(last));
        // A quiet smile leaves the eyes open, and they go on blinking.
        let mut calm = recorded.clone();
        calm.feelings = vec![("relaxed".to_owned(), vec![1.0; calm.root.len()])];
        let mut quiet = bare.clone();
        for p in &mut quiet.frames {
            p.shapes.iter_mut().flatten().for_each(|w| *w = 0.0);
            lids.iter().for_each(|(k, i, _)| p.shapes[*k][*i] = 1.0);
        }
        wear(&m, &mut quiet, &calm, false);
        assert!(lids.iter().any(|(k, i, _)| quiet.frames[last].shapes[*k][*i] > 0.6), "nobody blinks");
        // Written once more, as `fix` does, the file still smiles, and nobody in it floats over the floor.
        let file = |n: &str| std::env::temp_dir().join(format!("untpose-again-{n}-{}.vrma", std::process::id()));
        export::save(man, &file("a"), &m, std::slice::from_ref(&c)).unwrap();
        let a = Model::open(&file("a"), false).unwrap();
        export::save(&file("a"), &file("b"), &a, &a.clips).unwrap();
        let b = Model::open(&file("b"), false).unwrap();
        ["a", "b"].iter().for_each(|n| std::fs::remove_file(file(n)).unwrap());
        let smiles =
            |m: &Model| m.feelings.iter().find(|x| x.0 == "happy").map(|x| m.clips[0].frames[last].local[x.1].t.x);
        assert!(smiles(&b).is_some_and(|w| (w - 1.0).abs() < 0.01), "{:?}", smiles(&b));
        let rig = Rig::detect(&b).unwrap();
        let found = crate::check::run(&b, &rig, &b.clips[0], &crate::touch::Body::of(&b, &rig));
        assert!(found.iter().all(|p| p.what != "floats"), "somebody floats");

        // Arms that hang 45 degrees down in the body as it was built.
        let mut hanging = Model::open(man, false).unwrap();
        for (role, by) in [("arm.l", -0.8f32), ("arm.r", 0.8)] {
            let (b, w) = (r.roles[role], World::of(&hanging, &hanging.rest()));
            let up = w.rot(hanging.nodes[b].parent.unwrap());
            let q = Quat::from_axis_angle(r.facing() * Vec3::Z, by);
            hanging.nodes[b].rest.r = (up.inverse() * q * w.rot(b)).normalize();
        }
        let same = read(&hanging, &c, "hanging").0;
        for role in ["arm.l", "forearm.l", "hand.r", "index1.r"] {
            let (a, b) = (find(&back, role), find(&same, role));
            let [x, y] = [back.rotations[10][a], same.rotations[10][b]].map(Quat::from_array);
            assert!(x.angle_between(y) < 0.05, "{role}: {:.0} degrees off", x.angle_between(y).to_degrees());
        }
    }
}

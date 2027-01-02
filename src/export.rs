//! Writes clips back into the original GLB without touching anything else in it.
use crate::model::{Clip, Model};
use serde_json::{Value, json};
use std::path::Path;

pub fn save(src: &Path, dst: &Path, m: &Model, clips: &[Clip]) -> Result<(), Box<dyn std::error::Error>> {
    if let ([clip], true) = (clips, crate::vrma::is(dst)) {
        return crate::vrma::save(dst, m, clip);
    }
    let (mut doc, mut bin) = crate::model::gathered(src)?;
    let written: Vec<String> = clips.iter().map(|c| format!("untpose:{}", c.name)).collect();
    // A clip goes back to where it was read from. A new one takes the place of the clip that has its name, all others stay.
    let places: Vec<Option<usize>> = clips
        .iter()
        .map(|c| {
            let named = |a: &Value| a["name"].as_str().unwrap_or("clip") == c.name;
            c.place.or_else(|| doc["animations"].as_array()?.iter().position(named))
        })
        .collect();
    drop_old(&mut doc, &mut bin, &written, &places);
    let known = doc["nodes"].as_array().map_or(0, Vec::len);
    // A thing that was put away keeps its place in the list, without a name that means something and without a shape.
    for i in 0..known.min(m.nodes.len()) {
        if m.nodes[i].name.starts_with(crate::prop::AWAY) && doc["nodes"][i]["name"] != m.nodes[i].name.as_str() {
            doc["nodes"][i]["name"] = json!(m.nodes[i].name);
            if let Some(n) = doc["nodes"][i].as_object_mut() {
                n.remove("mesh");
            }
        }
    }
    // What stands in the room is no part of the character: only the clip remembers it.
    let all = m.nodes.len() - m.room.iter().filter(|b| !b.keep).count();
    for i in known..all {
        add_node(&mut doc, &mut bin, m, i);
    }
    // Up to 0.1.8 a thing that was kept stood in no scene: such a file is mended on the way.
    for b in m.room.iter().filter(|b| b.keep && b.node < known) {
        stand(&mut doc, b.node);
    }
    let rest = m.as_in_file(&m.rest());
    let mut anims = Vec::new();
    for (clip, place) in clips.iter().zip(places) {
        let clip = &clip.with(clip.frames.iter().map(|p| m.as_in_file(p)).collect());
        let n = clip.frames.len();
        let times: Vec<f32> = (0..n).map(|f| f as f32 / clip.fps).collect();
        let first = doc["bufferViews"].as_array().map_or(0, Vec::len);
        let time = push(&mut doc, &mut bin, &times, "SCALAR", Some((0.0, *times.last().unwrap_or(&0.0))));
        let (mut ch, mut sa) = (Vec::new(), Vec::new());
        let mut track = |doc: &mut Value, bin: &mut Vec<u8>, node: usize, path: &str, data: Vec<f32>, kind: &str| {
            plain(&mut doc["nodes"][node], rest.local[node]);
            let out = push(doc, bin, &data, kind, None);
            ch.push(json!({"sampler": sa.len(), "target": {"node": node, "path": path}}));
            sa.push(json!({"input": time, "output": out, "interpolation": "LINEAR"}));
        };
        for i in 0..all {
            let r0 = rest.local[i];
            if clip.frames.iter().any(|p| p.local[i].r.dot(r0.r).abs() < 0.999_999) {
                let mut prev = r0.r;
                let d = clip
                    .frames
                    .iter()
                    .flat_map(|p| {
                        let q = if p.local[i].r.dot(prev) < 0.0 { -p.local[i].r } else { p.local[i].r };
                        prev = q;
                        q.to_array()
                    })
                    .collect();
                track(&mut doc, &mut bin, i, "rotation", d, "VEC4");
            }
            if clip.frames.iter().any(|p| p.local[i].s.distance(r0.s) > 1e-4) {
                track(
                    &mut doc,
                    &mut bin,
                    i,
                    "scale",
                    clip.frames.iter().flat_map(|p| p.local[i].s.to_array()).collect(),
                    "VEC3",
                );
            }
            if clip.frames.iter().any(|p| p.local[i].t.distance(r0.t) > 1e-5) {
                track(
                    &mut doc,
                    &mut bin,
                    i,
                    "translation",
                    clip.frames.iter().flat_map(|p| p.local[i].t.to_array()).collect(),
                    "VEC3",
                );
            }
        }
        for (k, mesh) in m.meshes.iter().enumerate() {
            let first = m.meshes[..k].iter().all(|x| x.node != mesh.node);
            if first
                && clip.frames.iter().any(|p| p.shapes[k].iter().zip(&mesh.worn).any(|(w, was)| (w - was).abs() > 1e-5))
            {
                track(
                    &mut doc,
                    &mut bin,
                    mesh.node,
                    "weights",
                    clip.frames.iter().flat_map(|p| p.shapes[k].clone()).collect(),
                    "SCALAR",
                );
            }
        }
        for v in doc["bufferViews"].as_array_mut().expect("array").iter_mut().skip(first) {
            v["name"] = json!(format!("untpose:{}", clip.name));
        }
        let mut extras = json!({"untpose": clip.origin.by, "bothHands": clip.origin.both_hands});
        if !clip.origin.room.is_empty() {
            extras["room"] = json!(clip.origin.room);
        }
        if !clip.origin.carried.is_empty() {
            extras["carried"] = json!(clip.origin.carried);
        }
        if !ch.is_empty() {
            anims.push((place, json!({"name": clip.name, "channels": ch, "samplers": sa, "extras": extras})));
        }
    }
    if !doc["animations"].is_array() {
        doc["animations"] = json!([]);
    }
    let list = doc["animations"].as_array_mut().expect("array");
    for (place, new) in anims {
        match place.and_then(|i| list.get_mut(i)) {
            Some(old) => *old = new,
            None => list.push(new),
        }
    }
    if list.is_empty() {
        doc.as_object_mut().expect("object").remove("animations");
    }
    crate::model::write(dst, doc, bin)
}

/// Animated nodes may not carry a matrix, so it is written as move, turn and scale.
fn plain(node: &mut Value, r: crate::model::Trs) {
    let Some(o) = node.as_object_mut() else { return };
    if o.remove("matrix").is_some() {
        o.insert("translation".into(), json!(r.t.to_array()));
        o.insert("rotation".into(), json!(r.r.to_array()));
        o.insert("scale".into(), json!(r.s.to_array()));
    }
}

/// Cuts off data this program wrote for the same clips earlier, as long as nothing else follows it.
fn drop_old(doc: &mut Value, bin: &mut Vec<u8>, names: &[String], places: &[Option<usize>]) {
    let Some(views) = doc["bufferViews"].as_array() else { return };
    let mine = |v: &Value| v["name"].as_str().is_some_and(|n| names.iter().any(|x| x == n));
    // Another clip may have the same name, and its data is still needed.
    let others = doc["animations"].as_array().into_iter().flatten().enumerate();
    let needed = others
        .filter(|(i, _)| !places.contains(&Some(*i)))
        .flat_map(|(_, a)| a["samplers"].as_array().into_iter().flatten())
        .flat_map(|s| [&s["input"], &s["output"]])
        .filter_map(|x| doc["accessors"][x.as_u64()? as usize]["bufferView"].as_u64())
        .max();
    let keep = views.len() - views.iter().rev().take_while(|v| mine(v)).count();
    let keep = keep.max(needed.map_or(0, |v| v as usize + 1));
    if keep == views.len() {
        return;
    }
    let end = views[keep]["byteOffset"].as_u64().unwrap_or(0) as usize;
    let acc = doc["accessors"]
        .as_array()
        .map_or(0, |a| a.iter().take_while(|x| x["bufferView"].as_u64().is_none_or(|v| (v as usize) < keep)).count());
    if let Some(v) = doc["bufferViews"].as_array_mut() {
        v.truncate(keep);
    }
    if let Some(a) = doc["accessors"].as_array_mut() {
        a.truncate(acc);
    }
    bin.truncate(end);
}

pub fn push(doc: &mut Value, bin: &mut Vec<u8>, data: &[f32], kind: &str, range: Option<(f32, f32)>) -> usize {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let at = bin.len();
    for v in data {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    for key in ["bufferViews", "accessors"] {
        if !doc[key].is_array() {
            doc[key] = json!([]);
        }
    }
    let views = doc["bufferViews"].as_array_mut().expect("array");
    views.push(json!({"buffer": 0, "byteOffset": at, "byteLength": data.len() * 4}));
    let view = views.len() - 1;
    let wide = match kind {
        "VEC3" => 3,
        "VEC4" => 4,
        _ => 1,
    };
    let mut a = json!({"bufferView": view, "componentType": 5126, "count": data.len() / wide, "type": kind});
    if let Some((lo, hi)) = range {
        a["min"] = json!([lo]);
        a["max"] = json!([hi]);
    }
    let acc = doc["accessors"].as_array_mut().expect("array");
    acc.push(a);
    acc.len() - 1
}

/// A node the program added itself, such as a held thing, with its meshes.
fn add_node(doc: &mut Value, bin: &mut Vec<u8>, m: &Model, i: usize) {
    for key in ["meshes", "materials"] {
        if !doc[key].is_array() {
            doc[key] = json!([]);
        }
    }
    let mut prims = Vec::new();
    for mesh in m.meshes.iter().filter(|x| x.node == i) {
        let lo = mesh.pos.iter().copied().reduce(|a, b| a.min(b)).unwrap_or_default();
        let hi = mesh.pos.iter().copied().reduce(|a, b| a.max(b)).unwrap_or_default();
        let p = push(doc, bin, &mesh.pos.iter().flat_map(|p| p.to_array()).collect::<Vec<_>>(), "VEC3", None);
        doc["accessors"][p]["min"] = json!(lo.to_array());
        doc["accessors"][p]["max"] = json!(hi.to_array());
        let at = bin.len();
        for t in mesh.tris.iter().flatten() {
            bin.extend_from_slice(&t.to_le_bytes());
        }
        let views = doc["bufferViews"].as_array_mut().expect("array");
        views.push(json!({"buffer": 0, "byteOffset": at, "byteLength": mesh.tris.len() * 12}));
        let view = views.len() - 1;
        let acc = doc["accessors"].as_array_mut().expect("array");
        acc.push(json!({"bufferView": view, "componentType": 5125, "count": mesh.tris.len() * 3, "type": "SCALAR"}));
        let idx = acc.len() - 1;
        let mats = doc["materials"].as_array_mut().expect("array");
        let [r, g, b] = mesh.color;
        mats.push(json!({"name": mesh.name, "pbrMetallicRoughness": {"baseColorFactor": [r, g, b, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.6}}));
        prims.push(json!({"attributes": {"POSITION": p}, "indices": idx, "material": mats.len() - 1}));
    }
    let r = m.nodes[i].rest;
    let mut node = json!({"name": m.nodes[i].name, "translation": r.t.to_array(), "rotation": r.r.to_array(), "scale": r.s.to_array()});
    if !prims.is_empty() {
        let meshes = doc["meshes"].as_array_mut().expect("array");
        meshes.push(json!({"name": m.nodes[i].name, "primitives": prims}));
        node["mesh"] = json!(meshes.len() - 1);
    }
    let nodes = doc["nodes"].as_array_mut().expect("array");
    nodes.push(node);
    let me = nodes.len() - 1;
    if let Some(p) = m.nodes[i].parent {
        if !nodes[p]["children"].is_array() {
            nodes[p]["children"] = json!([]);
        }
        nodes[p]["children"].as_array_mut().expect("array").push(json!(me));
    } else {
        stand(doc, me);
    }
}

/// What hangs on nothing has to stand in the scene itself: other programs show only what they reach from there.
fn stand(doc: &mut Value, node: usize) {
    let scene = doc["scene"].as_u64().unwrap_or(0) as usize;
    if let Some(roots) = doc.get_mut("scenes").and_then(|s| s.get_mut(scene)).and_then(Value::as_object_mut) {
        let list = roots.entry("nodes").or_insert_with(|| json!([]));
        if let Some(list) = list.as_array_mut()
            && !list.contains(&json!(node))
        {
            list.push(json!(node));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::{Block, furnish};

    /// Many programs call every clip the same, "mixamo.com" for one: the second of them was written over the first, and that one was lost.
    #[test]
    fn clips_of_one_name_keep_their_places() {
        let man = Path::new("assets/man.vrm");
        let mut m = Model::open(man, false).unwrap();
        let hips = m.find("J_Bip_C_Hips").unwrap();
        // Every clip stands at a height of its own.
        let clip = |m: &Model, name: &str, up: f32| {
            let mut p = m.rest();
            p.local[hips].t.y += up;
            Clip::new(name, 30.0, vec![p; 4])
        };
        let to = std::env::temp_dir().join(format!("untpose-export-names-{}.glb", std::process::id()));
        m.clips = vec![clip(&m, "a", 1.0), clip(&m, "b", 2.0), clip(&m, "c", 3.0)];
        save(man, &to, &m, &m.clips).unwrap();
        for name in [json!("mixamo.com"), Value::Null] {
            let (mut doc, bin) = crate::model::gathered(&to).unwrap();
            doc["animations"].as_array_mut().unwrap().iter_mut().for_each(|a| a["name"] = name.clone());
            crate::model::write(&to, doc, bin).unwrap();
            // Written one after the other, so that each of them finds the data of the one before at the end of the file.
            for (i, up) in [(1, 20.0), (2, 30.0), (0, 10.0)] {
                let m = Model::open(&to, false).unwrap();
                let mut c = m.clips[i].clone();
                c.frames.iter_mut().for_each(|p| p.local[hips].t.y = m.nodes[hips].rest.t.y + up);
                save(&to, &to, &m, &[c]).unwrap();
            }
            let m = Model::open(&to, false).unwrap();
            let high: Vec<f32> =
                m.clips.iter().map(|c| (c.frames[3].local[hips].t.y - m.nodes[hips].rest.t.y).round()).collect();
            assert_eq!(high, [10.0, 20.0, 30.0], "{name}");
        }
        // A new clip has no place yet: it goes by its name, and one nobody has comes last.
        let m = Model::open(&to, false).unwrap();
        save(&to, &to, &m, &[clip(&m, "new", 5.0)]).unwrap();
        save(&to, &to, &m, &[clip(&m, "new", 6.0)]).unwrap();
        let m = Model::open(&to, false).unwrap();
        let _ = std::fs::remove_file(&to);
        let high: Vec<f32> =
            m.clips.iter().map(|c| (c.frames[3].local[hips].t.y - m.nodes[hips].rest.t.y).round()).collect();
        assert_eq!(high, [10.0, 20.0, 30.0, 6.0]);
    }

    /// A box with `"keep": true` was in the file, but in no scene: Blender and every engine showed hands that carry nothing.
    #[test]
    fn a_thing_that_stays_in_the_file_stands_in_its_scene() {
        let man = Path::new("assets/man.vrm");
        let mut m = Model::open(man, false).unwrap();
        m.clips = vec![Clip::new("lift", 30.0, vec![m.rest(); 2])];
        let thing = |name: &str, keep: bool| Block {
            name: name.into(),
            half: glam::Vec3::splat(0.15),
            middle: glam::Vec3::new(0.0, 0.15, 0.4),
            turn: glam::Quat::IDENTITY,
            node: 0,
            keep,
            path: Vec::new(),
            held: Vec::new(),
        };
        furnish(&mut m, vec![thing("Table", false), thing("Box", true)]);
        let to = std::env::temp_dir().join(format!("untpose-export-kept-{}.glb", std::process::id()));
        let clips = std::mem::take(&mut m.clips);
        let room = m.room.clone();
        save(man, &to, &m, &clips).unwrap();
        // A file of an older version, where the box stands in no scene, is mended when it is written again.
        let (mut old, bin) = crate::model::gathered(&to).unwrap();
        old["scenes"][0]["nodes"].as_array_mut().unwrap().pop();
        crate::model::write(&to, old, bin).unwrap();
        let mut again = Model::open(&to, false).unwrap();
        crate::room::recall(&mut again, room);
        save(&to, &to, &again, &again.clips).unwrap();
        let (doc, _) = crate::model::gathered(&to).unwrap();
        let _ = std::fs::remove_file(&to);
        let nodes = doc["nodes"].as_array().unwrap();
        let of = |v: &Value| -> Vec<usize> {
            v.as_array().into_iter().flatten().filter_map(|x| Some(x.as_u64()? as usize)).collect()
        };
        let mut seen = of(&doc["scenes"][0]["nodes"]);
        let mut at = 0;
        while at < seen.len() {
            seen.extend(of(&nodes[seen[at]]["children"]));
            at += 1;
        }
        let named = |n: &str| nodes.iter().position(|x| x["name"] == n);
        assert!(named("Table").is_none(), "what only stood in the room is in the file");
        assert_eq!(seen.iter().filter(|i| Some(**i) == named("Box")).count(), 1, "the box is not in the scene once");
        assert_eq!(seen.len(), nodes.len(), "some nodes hang on nothing, or on two things");
    }
}

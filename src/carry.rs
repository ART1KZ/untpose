//! Puts a thing from another file on a body: a guitar on the belly, a bag on the back, a shield on an arm.
use crate::field::{Fields, bit};
use crate::limb::World;
use crate::model::{self, Model, Trs};
use crate::places;
use crate::rig::Rig;
use crate::touch::Body;
use glam::{Mat3, Mat4, Quat, Vec3};
use serde_json::{Value, json};
use std::path::Path;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Everything here is told in the numbers of the keys: metres of a person who faces +Z and has the left at +X.
pub struct Wish {
    /// The bone that carries it.
    pub on: usize,
    /// The middle of the thing. Its depth is only a wish: it moves out of the body by itself.
    pub at: Option<Vec3>,
    /// Where its long way points, from the thick end to the thin one, and where its broad side looks.
    pub along: Option<Vec3>,
    pub face: Option<Vec3>,
    /// Turned over, if it shows its back.
    pub flip: bool,
    /// How long it becomes, in metres; as in its file without it. For a giant or a figurine the metre grows and shrinks with it.
    pub long: Option<f32>,
    pub name: String,
}

/// Where the thing ended up, in words for the one who asked.
pub struct Done {
    pub long: f32,
    pub moved: f32,
    pub deep: f32,
    /// From the palm of the hand it hangs on.
    pub apart: Option<f32>,
}

pub fn carry(body_file: &Path, thing_file: &Path, out: &Path, m: &Model, r: &Rig, w: &Wish) -> Res<Done> {
    let t = Model::load(thing_file).map_err(|e| format!("{}: {e}", thing_file.display()))?;
    if t.meshes.iter().any(|x| !x.skin.is_empty()) {
        return Err("this thing has bones of its own; save it without them first".into());
    }
    if m.find(&w.name).is_some() {
        return Err(format!("this body already has something called '{}': say another --name", w.name).into());
    }
    let rest = t.rest();
    let world = t.world(&rest);
    let tris: Vec<[Vec3; 3]> = t
        .meshes
        .iter()
        .flat_map(|x| {
            x.tris.iter().map(|v| v.map(|i| world[x.node].transform_point3(x.pos[i as usize]))).collect::<Vec<_>>()
        })
        .collect();
    if tris.is_empty() {
        return Err("this thing has no shape".into());
    }
    let points: Vec<Vec3> = tris.iter().flatten().copied().collect();
    let (_, axis, long, _) = places::ends(&tris);
    if !(long.is_finite() && long > 0.0) {
        return Err("this thing has no size".into());
    }

    // How it lies: without a word as in its file, where things look at +Z just as people do.
    let turn = Quat::from_rotation_y(r.forward.x.atan2(r.forward.z));
    // In a hand it lies across the palm, its top at the thumb and its front away from the palm, as a phone or a cup does.
    let palm = ['l', 'r']
        .into_iter()
        .find(|s| r.get(&format!("hand.{s}")) == Some(w.on))
        .and_then(|s| crate::hand::Hand::of(m, r, s));
    let basis = |a: Vec3, b: Vec3| Quat::from_mat3(&Mat3::from_cols(a, b, a.cross(b)));
    let lies = if let (Some(h), None, None) = (&palm, w.along, w.face) {
        let up = if axis.y < -0.1 { -axis } else { axis } * if w.flip { -1.0 } else { 1.0 };
        basis(h.side, h.palm) * basis(up, broad_side(&points, axis)).inverse()
    } else if w.along.is_none() && w.face.is_none() {
        turn
    } else {
        let broad = broad_side(&points, axis) * if w.flip { -1.0 } else { 1.0 };
        let along = turn * w.along.unwrap_or(axis).normalize_or(axis);
        let wish = turn * w.face.unwrap_or(if along.dot(r.forward).abs() > 0.8 { Vec3::Y } else { Vec3::Z });
        let face = (wish - along * wish.dot(along))
            .try_normalize()
            .ok_or("--along and --face point the same way: nothing can lie like that")?;
        basis(along, face) * basis(axis, broad).inverse()
    };
    let metre = if (1.2..=2.6).contains(&(r.height / r.metre)) { r.metre } else { r.height / 1.65 };
    let size = w.long.map_or(1.0, |l| l / long) * metre;
    let shape: Vec<Vec3> = points.iter().map(|p| lies * *p * size).collect();
    let (lo, hi) = shape.iter().fold((Vec3::MAX, Vec3::MIN), |b, p| (b.0.min(*p), b.1.max(*p)));
    let still = World::of(m, &m.rest());
    let hips = r.roles["hips"];
    let place = |p: Vec3| {
        turn * (Vec3::new(p.x, 0.0, p.z) * r.hip_height)
            + Vec3::new(still.at(hips).x, r.floor + p.y * r.hip_height, still.at(hips).z)
    };
    let hand = r.roles.iter().any(|(k, b)| *b == w.on && k.starts_with("hand"));
    // Without a word a hand has it in the palm, and the fingers can close around it.
    let own = match &palm {
        Some(h) => {
            let half = (hi - lo) * 0.5;
            let deep = shape.iter().map(|p| (*p - (lo + hi) * 0.5).dot(h.palm).abs()).fold(0.0, f32::max);
            still.at(w.on) + h.handle(deep.min(half.max_element()))
        }
        None if hand => still.at(w.on),
        None => still.at(w.on) + r.forward * 0.15 * r.hip_height,
    };
    let mut at = w.at.map_or(own, place) - (lo + hi) * 0.5;

    // Out of the body, the way it already stands off: to the front, to the back or to a side. A hand closes around what it holds.
    let (mut moved, mut deep) = (0.0, 0.0);
    if !hand {
        let body = Body::of(m, r);
        let fields = Fields::of(m, r, &body);
        let placed = fields.place(&still);
        // Arms and hands hold it, they do not carry it out of the way.
        let arms = body
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| ["arm", "hand"].iter().any(|x| p.name.contains(x)) && !p.bones.contains(&w.on))
            .fold(0u128, |s, (i, _)| s | bit(i));
        let from = at + (lo + hi) * 0.5 - still.at(w.on);
        let ways = [r.forward, -r.forward, Vec3::Y.cross(r.forward), -Vec3::Y.cross(r.forward)];
        let out = ways.into_iter().max_by(|a, b| a.dot(from).total_cmp(&b.dot(from))).unwrap_or(r.forward);
        let some: Vec<Vec3> = thin_out(&shape, 0.012 * r.hip_height);
        let gap = 0.006 * r.hip_height;
        let inside = |s: f32| {
            some.iter()
                .filter_map(|p| placed.worst(*p + at + out * s, arms, |_| -gap))
                .map(|d| d.depth)
                .fold(0.0, f32::max)
        };
        let step = 0.005 * r.hip_height;
        while moved < 0.6 * r.hip_height && inside(moved) > 0.0 {
            moved += step;
        }
        deep = inside(moved);
        at += out * moved;
    }
    let local = still.m[w.on].inverse() * Mat4::from_scale_rotation_translation(Vec3::splat(size), lies, at);
    join(body_file, thing_file, out, w, Trs::of(local))?;
    // How far it is from where a hand would hold it: what floats behind the fingertips is held by nobody.
    let apart = palm.map(|h| {
        let grip = still.at(w.on) + h.handle(0.0);
        shape.iter().map(|p| (*p + at).distance(grip)).fold(f32::MAX, f32::min) / metre
    });
    Ok(Done { long: long * size / metre, moved: moved / metre, deep: deep / metre, apart })
}

/// Across its long way a guitar, a bag or a shield is thinnest from front to back.
fn broad_side(points: &[Vec3], axis: Vec3) -> Vec3 {
    let (a, b) = axis.any_orthonormal_pair();
    let wide = |v: Vec3| {
        let (lo, hi) = points.iter().map(|p| p.dot(v)).fold((f32::MAX, f32::MIN), |x, y| (x.0.min(y), x.1.max(y)));
        hi - lo
    };
    let v = (0..60)
        .map(|i| {
            let t = i as f32 * std::f32::consts::PI / 60.0;
            a * t.cos() + b * t.sin()
        })
        .min_by(|x, y| wide(*x).total_cmp(&wide(*y)))
        .unwrap_or(a);
    // Files show the front of a thing at +Z.
    let front = if v.z.abs() > 0.3 {
        v.z
    } else if v.y.abs() > 0.3 {
        v.y
    } else {
        v.x
    };
    if front < 0.0 { -v } else { v }
}

/// One point in every small cube.
fn thin_out(points: &[Vec3], cell: f32) -> Vec<Vec3> {
    let mut seen = std::collections::HashSet::new();
    points
        .iter()
        .copied()
        .filter(|p| {
            let k = (*p / cell).floor().as_ivec3();
            seen.insert((k.x, k.y, k.z))
        })
        .collect()
}

/// Writes the body with the thing inside, everything of both files kept as it is.
fn join(body: &Path, thing: &Path, out: &Path, w: &Wish, lies: Trs) -> Res<()> {
    let (mut doc, mut bin) = model::gathered(body)?;
    let (mut add, more) = model::gathered(thing)?;
    while !bin.len().is_multiple_of(8) {
        bin.push(0);
    }
    let start = bin.len();
    bin.extend_from_slice(&more);
    let count = |doc: &Value, k: &str| doc[k].as_array().map_or(0, Vec::len);
    let base = |k: &str| count(&doc, k);
    let (views, accessors, images, samplers, textures, materials, meshes, nodes) = (
        base("bufferViews"),
        base("accessors"),
        base("images"),
        base("samplers"),
        base("textures"),
        base("materials"),
        base("meshes"),
        base("nodes"),
    );
    let shift = |v: &mut Value, by: usize| {
        if let Some(n) = v.as_u64() {
            *v = json!(n as usize + by);
        }
    };
    let each = |doc: &mut Value, k: &str, f: &mut dyn FnMut(&mut Value)| {
        for x in doc[k].as_array_mut().into_iter().flatten() {
            f(x);
        }
    };
    each(&mut add, "bufferViews", &mut |v| {
        v["byteOffset"] = json!(v["byteOffset"].as_u64().unwrap_or(0) as usize + start)
    });
    each(&mut add, "accessors", &mut |a| {
        if a["bufferView"].is_u64() {
            shift(&mut a["bufferView"], views);
        }
        for k in ["indices", "values"] {
            if a["sparse"][k]["bufferView"].is_u64() {
                shift(&mut a["sparse"][k]["bufferView"], views);
            }
        }
    });
    each(&mut add, "images", &mut |i| {
        if i["bufferView"].is_u64() {
            shift(&mut i["bufferView"], views);
        }
    });
    each(&mut add, "textures", &mut |t| {
        for (k, by) in [("source", images), ("sampler", samplers)] {
            if t[k].is_u64() {
                shift(&mut t[k], by);
            }
        }
        for e in t["extensions"].as_object_mut().into_iter().flat_map(|e| e.values_mut()) {
            if e["source"].is_u64() {
                shift(&mut e["source"], images);
            }
        }
    });
    each(&mut add, "materials", &mut |x| pictures(x, textures));
    each(&mut add, "meshes", &mut |x| {
        for p in x["primitives"].as_array_mut().into_iter().flatten() {
            for a in p["attributes"].as_object_mut().into_iter().flat_map(|a| a.values_mut()) {
                shift(a, accessors);
            }
            for a in p["targets"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .filter_map(|t| t.as_object_mut())
                .flat_map(|t| t.values_mut())
            {
                shift(a, accessors);
            }
            for (k, by) in [("indices", accessors), ("material", materials)] {
                if p[k].is_u64() {
                    shift(&mut p[k], by);
                }
            }
            if let Some(o) = p.as_object_mut() {
                o.remove("extensions");
            }
        }
    });
    let mut child = vec![false; count(&add, "nodes")];
    for n in add["nodes"].as_array().into_iter().flatten() {
        for c in n["children"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
            if let Some(x) = child.get_mut(c as usize) {
                *x = true;
            }
        }
    }
    each(&mut add, "nodes", &mut |n| {
        // Its parts keep their names behind the name of the thing: a second 'Body' would confuse everybody.
        let name = n["name"].as_str().unwrap_or("part").to_owned();
        n["name"] = json!(format!("{}/{name}", w.name));
        if n["mesh"].is_u64() {
            shift(&mut n["mesh"], meshes);
        }
        for c in n["children"].as_array_mut().into_iter().flatten() {
            shift(c, nodes);
        }
        if let Some(o) = n.as_object_mut() {
            for k in ["camera", "skin", "extensions"] {
                o.remove(k);
            }
        }
    });
    for k in ["bufferViews", "accessors", "images", "samplers", "textures", "materials", "meshes", "nodes"] {
        let Some(list) = add[k].as_array_mut() else { continue };
        if !doc[k].is_array() {
            doc[k] = json!([]);
        }
        doc[k].as_array_mut().expect("array").append(list);
    }
    for k in ["extensionsUsed", "extensionsRequired"] {
        for x in add[k].as_array().into_iter().flatten() {
            if !doc[k].is_array() {
                doc[k] = json!([]);
            }
            let list = doc[k].as_array_mut().expect("array");
            if !list.contains(x) {
                list.push(x.clone());
            }
        }
    }
    let tops: Vec<usize> = child.iter().enumerate().filter(|x| !x.1).map(|x| x.0 + nodes).collect();
    let list = doc["nodes"].as_array_mut().ok_or("the body has no nodes")?;
    list.push(json!({"name": w.name, "children": tops, "translation": lies.t.to_array(), "rotation": lies.r.to_array(), "scale": lies.s.to_array()}));
    let me = list.len() - 1;
    if !list[w.on]["children"].is_array() {
        list[w.on]["children"] = json!([]);
    }
    list[w.on]["children"].as_array_mut().expect("array").push(json!(me));
    model::write(out, doc, bin)
}

/// A material names its pictures in many places, and extensions bring new ones.
fn pictures(v: &mut Value, by: usize) {
    match v {
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                if k.ends_with("Texture")
                    && let Some(n) = x["index"].as_u64()
                {
                    x["index"] = json!(n as usize + by);
                }
                pictures(x, by);
            }
        }
        Value::Array(a) => {
            for x in a {
                pictures(x, by);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A paddle of two nodes: a blade 0.3 wide and 0.06 thick and a handle above it, one metre together.
    fn paddle(path: &Path) {
        let mut bin = Vec::new();
        let (mut views, mut accessors, mut meshes) = (Vec::new(), Vec::new(), Vec::new());
        for (w, h, d) in [(0.15f32, 0.2f32, 0.03f32), (0.02, 0.3, 0.02)] {
            let at = bin.len();
            for i in 0..8 {
                for (k, s) in [w, h, d].iter().enumerate() {
                    bin.extend_from_slice(&(if i >> k & 1 == 1 { *s } else { -*s }).to_le_bytes());
                }
            }
            let index = bin.len();
            for i in [
                0u32, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5,
                3, 7, 5,
            ] {
                bin.extend_from_slice(&i.to_le_bytes());
            }
            let n = views.len();
            views.push(json!({"buffer": 0, "byteOffset": at, "byteLength": 96}));
            views.push(json!({"buffer": 0, "byteOffset": index, "byteLength": 144}));
            accessors.push(json!({"bufferView": n, "componentType": 5126, "count": 8, "type": "VEC3", "min": [-w, -h, -d], "max": [w, h, d]}));
            accessors.push(json!({"bufferView": n + 1, "componentType": 5125, "count": 36, "type": "SCALAR"}));
            meshes.push(json!({"primitives": [{"attributes": {"POSITION": n}, "indices": n + 1}]}));
        }
        let nodes = json!([{"name": "Paddle", "children": [1, 2]}, {"name": "Hips", "mesh": 0}, {"name": "Handle", "mesh": 1, "translation": [0.0, 0.5, 0.0]}]);
        model::write(path, json!({"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": nodes, "meshes": meshes, "accessors": accessors, "bufferViews": views, "buffers": [{}]}), bin).unwrap();
    }

    #[test]
    fn a_thing_from_another_file_hangs_on_the_body_and_changes_nothing_about_it() {
        let file = |n: &str| std::env::temp_dir().join(format!("untpose-carry-{}-{n}.glb", std::process::id()));
        crate::demo::write("person", &file("person")).unwrap();
        paddle(&file("paddle"));
        let m = Model::load(&file("person")).unwrap();
        let r = Rig::detect(&m).unwrap();
        let w = |z: f32| Wish {
            on: r.roles["hips"],
            at: Some(Vec3::new(0.0, 1.1, z)),
            along: Some(Vec3::new(1.0, 0.5, 0.0)),
            face: Some(Vec3::Z),
            flip: false,
            long: Some(0.8),
            name: "Oar".into(),
        };
        for (side, z) in [("front", 0.05), ("back", -0.05)] {
            let done = carry(&file("person"), &file("paddle"), &file(side), &m, &r, &w(z)).unwrap();
            assert!(
                (done.long - 0.8).abs() < 0.01 && done.moved > 0.02 && done.deep == 0.0,
                "{side}: {} m long, moved {}, {} deep",
                done.long,
                done.moved,
                done.deep
            );
            let n = Model::load(&file(side)).unwrap();
            let q = Rig::detect(&n).unwrap();
            assert!(
                (q.height - r.height).abs() < 1e-4
                    && q.legs.len() == 2
                    && q.forward.dot(r.forward) > 0.99
                    && q.roles == r.roles,
                "{side}: the body is another one now"
            );
            let all = places::things(&n, &q);
            assert!(
                all.len() == 1
                    && all[0].name == "Oar"
                    && (all[0].long - 0.8 * q.metre).abs() < 0.02
                    && all[0].from == "right",
                "{side}: {:?}",
                all.iter().map(|t| (&t.name, t.long, t.from)).collect::<Vec<_>>()
            );
            // It is a part of its own, and nothing of it is inside the trunk.
            let body = Body::of(&n, &q);
            assert_eq!(body.parts.iter().filter(|p| p.carried).count(), 1);
        }
        // What is there already is not hidden behind a second one of the same name.
        let m = Model::load(&file("front")).unwrap();
        assert!(
            carry(&file("front"), &file("paddle"), &file("twice"), &m, &Rig::detect(&m).unwrap(), &w(0.05)).is_err()
        );
    }
}

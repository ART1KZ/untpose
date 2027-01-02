//! Simple rigged creatures made from scratch, for trying things out without anyone's model.
use crate::Res;
use glam::{Mat4, Vec3};
use serde_json::json;
use std::path::Path;

struct Bone {
    name: &'static str,
    parent: usize,
    at: Vec3,
    end: Vec3,
    r: [f32; 2],
    color: usize,
}
const fn b(name: &'static str, parent: usize, at: [f32; 3], end: [f32; 3], r: [f32; 2], color: usize) -> Bone {
    Bone { name, parent, at: Vec3::from_array(at), end: Vec3::from_array(end), r, color }
}

const DOG: [Bone; 25] = [
    b("hips", 0, [0.0, 0.52, -0.26], [0.0, 0.53, -0.1], [0.1, 0.095], 0),
    b("spine", 0, [0.0, 0.53, -0.1], [0.0, 0.53, 0.08], [0.095, 0.11], 0),
    b("chest", 1, [0.0, 0.53, 0.08], [0.0, 0.55, 0.26], [0.125, 0.105], 0),
    b("neck", 2, [0.0, 0.58, 0.26], [0.0, 0.72, 0.38], [0.08, 0.062], 0),
    b("head", 3, [0.0, 0.73, 0.39], [0.0, 0.7, 0.56], [0.078, 0.036], 0),
    b("tail1", 0, [0.0, 0.56, -0.34], [0.0, 0.58, -0.46], [0.032, 0.03], 0),
    b("tail2", 5, [0.0, 0.58, -0.46], [0.0, 0.57, -0.58], [0.03, 0.028], 0),
    b("tail3", 6, [0.0, 0.57, -0.58], [0.0, 0.53, -0.69], [0.028, 0.014], 1),
    b("ear1.l", 4, [0.05, 0.79, 0.37], [0.075, 0.75, 0.35], [0.024, 0.024], 2),
    b("ear2.l", 8, [0.075, 0.75, 0.35], [0.085, 0.68, 0.35], [0.024, 0.01], 2),
    b("ear1.r", 4, [-0.05, 0.79, 0.37], [-0.075, 0.75, 0.35], [0.024, 0.024], 2),
    b("ear2.r", 10, [-0.075, 0.75, 0.35], [-0.085, 0.68, 0.35], [0.024, 0.01], 2),
    b("front1.l", 2, [0.075, 0.5, 0.2], [0.08, 0.3, 0.16], [0.052, 0.034], 0),
    b("front2.l", 12, [0.08, 0.3, 0.16], [0.08, 0.1, 0.19], [0.032, 0.024], 0),
    b("front3.l", 13, [0.08, 0.1, 0.19], [0.08, 0.03, 0.22], [0.025, 0.03], 1),
    b("front1.r", 2, [-0.075, 0.5, 0.2], [-0.08, 0.3, 0.16], [0.052, 0.034], 0),
    b("front2.r", 15, [-0.08, 0.3, 0.16], [-0.08, 0.1, 0.19], [0.032, 0.024], 0),
    b("front3.r", 16, [-0.08, 0.1, 0.19], [-0.08, 0.03, 0.22], [0.025, 0.03], 1),
    b("back1.l", 0, [0.07, 0.5, -0.27], [0.08, 0.31, -0.2], [0.068, 0.04], 0),
    b("back2.l", 18, [0.08, 0.31, -0.2], [0.08, 0.14, -0.34], [0.036, 0.024], 0),
    b("back3.l", 19, [0.08, 0.14, -0.34], [0.08, 0.03, -0.29], [0.024, 0.03], 1),
    b("back1.r", 0, [-0.07, 0.5, -0.27], [-0.08, 0.31, -0.2], [0.068, 0.04], 0),
    b("back2.r", 21, [-0.08, 0.31, -0.2], [-0.08, 0.14, -0.34], [0.036, 0.024], 0),
    b("back3.r", 22, [-0.08, 0.14, -0.34], [-0.08, 0.03, -0.29], [0.024, 0.03], 1),
    b("jaw", 4, [0.0, 0.69, 0.42], [0.0, 0.665, 0.54], [0.035, 0.022], 1),
];
/// The first one is skin, the others are fur, cloth or hair.
const COLORS: [[f32; 3]; 3] = [[0.42, 0.2, 0.07], [0.75, 0.62, 0.45], [0.16, 0.07, 0.03]];

/// Somebody with a face, fingers, hair and a wide jacket. Where he comes from: `assets/NOTICE.md`.
const MAN: &[u8] = include_bytes!("../assets/man.vrm");

pub fn write(kind: &str, out: &Path) -> Res<()> {
    crate::files::put(out, &made(kind)?)
}

/// Every body there is, as the command line and the agents read it.
pub const KINDS: &str = "man|person|dancer|dog|spider";

/// The same body in memory, opened, for tests: a file on the disk would be shared with other copies of this project that are tested at the same time.
#[cfg(test)]
pub fn body(kind: &str) -> (crate::model::Model, crate::rig::Rig) {
    let m = crate::model::Model::inside(&made(kind).unwrap()).unwrap();
    let r = crate::rig::Rig::detect(&m).unwrap();
    (m, r)
}

fn made(kind: &str) -> Res<Vec<u8>> {
    if kind == "man" {
        return Ok(MAN.to_vec());
    }
    let bones: Vec<Bone> = match kind {
        "dog" => DOG.into_iter().collect(),
        "spider" => spider(),
        "person" => person(14),
        "dancer" => person(SKIRT),
        _ => return Err(format!("unknown demo '{kind}', known: {}", KINDS.replace('|', ", ")).into()),
    };
    let sewn = kind == "dancer";
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut acc) = (Vec::new(), Vec::new());
    let mut put = |bytes: Vec<u8>, count: usize, comp: u32, kind: &str, lo: Option<(Vec3, Vec3)>| {
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
        bin.extend(bytes);
        let mut a = json!({"bufferView": views.len() - 1, "componentType": comp, "count": count, "type": kind});
        if let Some((l, h)) = lo {
            a["min"] = json!(l.to_array());
            a["max"] = json!(h.to_array());
        }
        acc.push(a);
        acc.len() - 1
    };
    let floats = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let mut prims = Vec::new();
    for c in 0..3 {
        let (mut pos, mut skin, mut tri): (Vec<Vec3>, Vec<([u8; 4], [f32; 4])>, Vec<u32>) = Default::default();
        for (i, q) in bones.iter().enumerate().filter(|x| x.1.color == c && !(sewn && x.1.name.starts_with("Skirt"))) {
            capsule(q, i, bones[i].parent, &mut pos, &mut skin, &mut tri);
        }
        if sewn && c == 1 {
            skirt(&bones, &mut pos, &mut skin, &mut tri);
        }
        if pos.is_empty() {
            continue;
        }
        let lo = pos.iter().copied().reduce(|a, b| a.min(b)).unwrap_or_default();
        let hi = pos.iter().copied().reduce(|a, b| a.max(b)).unwrap_or_default();
        let n = pos.len();
        let p =
            put(floats(&pos.iter().flat_map(|p| p.to_array()).collect::<Vec<_>>()), n, 5126, "VEC3", Some((lo, hi)));
        let j = put(skin.iter().flat_map(|s| s.0).collect(), n, 5121, "VEC4", None);
        let w = put(floats(&skin.iter().flat_map(|s| s.1).collect::<Vec<_>>()), n, 5126, "VEC4", None);
        let t = put(tri.iter().flat_map(|x| x.to_le_bytes()).collect(), tri.len(), 5125, "SCALAR", None);
        prims.push(json!({"attributes": {"POSITION": p, "JOINTS_0": j, "WEIGHTS_0": w}, "indices": t, "material": c}));
    }
    let binds: Vec<f32> = bones.iter().flat_map(|q| Mat4::from_translation(-q.at).to_cols_array()).collect();
    let ib = put(floats(&binds), bones.len(), 5126, "MAT4", None);
    let nodes: Vec<_> = bones
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let t = if i == 0 { q.at } else { q.at - bones[q.parent].at };
            let kids: Vec<usize> = (1..bones.len()).filter(|k| bones[*k].parent == i).collect();
            let mut n = json!({"name": q.name, "translation": t.to_array()});
            if !kids.is_empty() {
                n["children"] = json!(kids);
            }
            n
        })
        .chain([json!({"name": "body", "mesh": 0, "skin": 0})])
        .collect();
    let doc = json!({"asset": {"version": "2.0", "generator": "untpose"}, "scene": 0, "scenes": [{"nodes": [0, bones.len()]}], "nodes": nodes,
        "meshes": [{"primitives": prims}], "skins": [{"joints": (0..bones.len()).collect::<Vec<_>>(), "inverseBindMatrices": ib}],
        "materials": (if kind == "person" || sewn { [[0.8, 0.56, 0.42], [0.62, 0.12, 0.12], [0.05, 0.06, 0.09]] } else { COLORS }).map(|c| json!({"pbrMetallicRoughness": {"baseColorFactor": [c[0], c[1], c[2], 1.0], "metallicFactor": 0.0}})),
        "bufferViews": views, "accessors": acc, "buffers": [{"byteLength": bin.len()}]});
    let glb = gltf::binary::Glb {
        header: gltf::binary::Header { magic: *b"glTF", version: 2, length: 0 },
        json: serde_json::to_vec(&doc)?.into(),
        bin: Some(bin.into()),
    };
    Ok(glb.to_vec()?)
}

/// How many strips of bones carry the skirt that is one piece of cloth: as many as the ones of game characters have.
const SKIRT: usize = 10;

/// A plain grown-up in a T-pose, with fingers, a ponytail and a skirt of strips: everything that can go wrong is there.
fn person(strips: usize) -> Vec<Bone> {
    let mut v = vec![
        b("Hips", 0, [0.0, 0.96, 0.0], [0.0, 1.05, 0.0], [0.13, 0.12], 2),
        b("Spine", 0, [0.0, 1.07, 0.0], [0.0, 1.17, -0.01], [0.115, 0.12], 1),
        b("Chest", 1, [0.0, 1.2, -0.01], [0.0, 1.34, -0.01], [0.13, 0.12], 1),
        b("Neck", 2, [0.0, 1.45, -0.01], [0.0, 1.52, 0.0], [0.05, 0.048], 0),
        b("Head", 3, [0.0, 1.54, 0.0], [0.0, 1.66, 0.02], [0.085, 0.1], 0),
    ];
    let mut add = |name: String, parent: usize, at: Vec3, end: Vec3, r: [f32; 2], color: usize| -> usize {
        v.push(Bone { name: Box::leak(name.into_boxed_str()), parent, at, end, r, color });
        v.len() - 1
    };
    for (s, side) in [(1.0f32, "Left"), (-1.0, "Right")] {
        let p = |x: f32, y: f32, z: f32| Vec3::new(x * s, y, z);
        let c = add(format!("{side}Shoulder"), 2, p(0.03, 1.4, 0.0), p(0.13, 1.41, -0.01), [0.05, 0.055], 1);
        let a = add(format!("{side}UpperArm"), c, p(0.17, 1.41, -0.01), p(0.42, 1.41, -0.01), [0.052, 0.038], 1);
        let f = add(format!("{side}LowerArm"), a, p(0.45, 1.41, -0.01), p(0.68, 1.41, -0.01), [0.037, 0.026], 0);
        let h = add(format!("{side}Hand"), f, p(0.71, 1.41, -0.01), p(0.78, 1.41, -0.005), [0.03, 0.034], 0);
        for (k, (finger, z, long)) in
            [("Index", 0.028, 0.9), ("Middle", 0.008, 1.0), ("Ring", -0.012, 0.93), ("Little", -0.031, 0.75)]
                .into_iter()
                .enumerate()
        {
            let (mut up, mut x) = (h, 0.8 - 0.004 * k as f32);
            for (part, l) in [("Proximal", 0.042f32), ("Intermediate", 0.026), ("Distal", 0.02)] {
                up = add(
                    format!("{side}{finger}{part}"),
                    up,
                    p(x, 1.41, z),
                    p(x + l * long * 0.8, 1.41, z),
                    [0.0095, 0.0085],
                    0,
                );
                x += l * long;
            }
        }
        let (mut up, mut at) = (h, p(0.735, 1.4, 0.03));
        for (part, l) in [("Proximal", 0.042f32), ("Intermediate", 0.032), ("Distal", 0.026)] {
            let d = p(0.62, -0.1, 0.78).normalize() * l;
            up = add(format!("{side}Thumb{part}"), up, at, at + d * 0.8, [0.012, 0.01], 0);
            at += d;
        }
        let t = add(format!("{side}UpperLeg"), 0, p(0.09, 0.92, 0.0), p(0.095, 0.55, 0.0), [0.082, 0.055], 2);
        let k = add(format!("{side}LowerLeg"), t, p(0.095, 0.5, 0.0), p(0.095, 0.14, -0.02), [0.052, 0.036], 0);
        let foot = add(format!("{side}Foot"), k, p(0.095, 0.09, -0.025), p(0.095, 0.045, 0.08), [0.045, 0.04], 2);
        add(format!("{side}Toes"), foot, p(0.095, 0.035, 0.11), p(0.095, 0.032, 0.16), [0.036, 0.032], 2);
    }
    let mut up = 4;
    for k in 0..4 {
        let y = 1.72 - 0.085 * k as f32;
        up = add(
            format!("Hair{k}"),
            up,
            Vec3::new(0.0, y, -0.1 - 0.012 * k as f32),
            Vec3::new(0.0, y - 0.07, -0.11 - 0.012 * k as f32),
            [0.03, 0.026 - 0.005 * k as f32],
            2,
        );
    }
    for k in 0..strips {
        let (x, z) = (k as f32 / strips as f32 * std::f32::consts::TAU).sin_cos();
        let at = |r: f32, y: f32| Vec3::new(x * r, y, z * r);
        let a = add(format!("Skirt{k}_0"), 0, at(0.15, 0.98), at(0.185, 0.84), [0.03, 0.034], 1);
        add(format!("Skirt{k}_1"), a, at(0.195, 0.81), at(0.23, 0.68), [0.034, 0.03], 1);
    }
    v
}

/// A short pleated skirt in one piece, as people draw it: between two strips the cloth belongs to both of them.
fn skirt(bones: &[Bone], pos: &mut Vec<Vec3>, skin: &mut Vec<([u8; 4], [f32; 4])>, tri: &mut Vec<u32>) {
    /// Pleats, and corners in each.
    const AROUND: (usize, usize) = (30, 4);
    const DOWN: usize = 14;
    let first = bones.iter().position(|b| b.name == "Skirt0_0").unwrap_or(0);
    let (n, base) = (AROUND.0 * AROUND.1, pos.len() as u32);
    for row in 0..=DOWN {
        let u = row as f32 / DOWN as f32;
        // The waist is a belt and belongs to the pelvis; the lower bones take over where they begin.
        let (y, own) = (1.0 - 0.36 * u, (u * 5.0).min(1.0));
        let low = ((0.86 - y) / 0.08).clamp(0.0, 1.0);
        for k in 0..n {
            let a = k as f32 / n as f32;
            let pleat = [0.0, 0.5, 1.0, 0.2][k % AROUND.1] * 0.018 * u;
            let (x, z) = (a * std::f32::consts::TAU).sin_cos();
            let wide = 0.145 + 0.1 * u + pleat;
            pos.push(Vec3::new(x * wide, y, z * wide * 0.94));
            let at = a * SKIRT as f32;
            let (left, share) = (at.floor() as usize % SKIRT, at.fract());
            let (l, r) = (first + 2 * left, first + 2 * ((left + 1) % SKIRT));
            // Four bones at most carry a corner: the belt gives way to the lower ones.
            let (bone, w) = if own < 1.0 {
                ([0, l, r, r], [1.0 - own, own * (1.0 - share), own * share, 0.0])
            } else {
                (
                    [l, r, l + 1, r + 1],
                    [(1.0 - share) * (1.0 - low), share * (1.0 - low), (1.0 - share) * low, share * low],
                )
            };
            skin.push((bone.map(|b| b as u8), w));
        }
    }
    for row in 0..DOWN {
        for k in 0..n {
            let (a, b) = (base + (row * n + k) as u32, base + (row * n + (k + 1) % n) as u32);
            let (c, d) = (a + n as u32, b + n as u32);
            tri.extend([a, c, b, b, c, d]);
            // And its inside, for cloth is seen from below.
            tri.extend([a, b, c, b, d, c]);
        }
    }
}

fn spider() -> Vec<Bone> {
    let mut v = vec![
        b("hips", 0, [0.0, 0.3, 0.0], [0.0, 0.3, 0.14], [0.11, 0.09], 2),
        b("abdomen", 0, [0.0, 0.32, -0.1], [0.0, 0.36, -0.36], [0.1, 0.13], 2),
        b("head", 0, [0.0, 0.3, 0.16], [0.0, 0.3, 0.24], [0.075, 0.06], 0),
    ];
    for s in [1.0f32, -1.0] {
        for k in 0..4 {
            let a = (-0.95 + 0.63 * k as f32) * s + std::f32::consts::FRAC_PI_2 * s;
            let d = Vec3::new(a.sin(), 0.0, a.cos());
            let base = Vec3::new(0.0, 0.3, 0.05) + d * 0.09;
            let (knee, shin, tip) =
                (base + d * 0.2 + Vec3::Y * 0.24, base + d * 0.46 + Vec3::Y * 0.02, base + d * 0.56 - Vec3::Y * 0.285);
            let n = v.len();
            for (i, (p, q, r)) in
                [(base, knee, [0.026, 0.022]), (knee, shin, [0.022, 0.016]), (shin, tip, [0.016, 0.008])]
                    .into_iter()
                    .enumerate()
            {
                v.push(Bone {
                    name: "leg",
                    parent: if i == 0 { 0 } else { n + i - 1 },
                    at: p,
                    end: q,
                    r,
                    color: if i == 1 { 0 } else { 2 },
                });
            }
        }
    }
    v
}

fn capsule(
    q: &Bone,
    me: usize,
    parent: usize,
    pos: &mut Vec<Vec3>,
    skin: &mut Vec<([u8; 4], [f32; 4])>,
    tri: &mut Vec<u32>,
) {
    const K: usize = 12;
    let base = pos.len() as u32;
    let d = (q.end - q.at).normalize_or(Vec3::Y);
    let x = d.any_orthonormal_vector();
    let y = d.cross(x);
    let mut rings: Vec<(Vec3, f32, f32)> = Vec::new();
    for i in 0..=4 {
        let a = -std::f32::consts::FRAC_PI_2 * (1.0 - i as f32 / 4.0);
        rings.push((q.at + d * q.r[0] * a.sin(), q.r[0] * a.cos(), 0.0));
    }
    rings.push((q.at.lerp(q.end, 0.5), (q.r[0] + q.r[1]) * 0.5, 1.0));
    for i in 0..=4 {
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / 4.0;
        rings.push((q.end + d * q.r[1] * a.sin(), q.r[1] * a.cos(), 1.0));
    }
    let n = rings.len();
    for (c, r, own) in rings {
        for k in 0..K {
            let a = k as f32 / K as f32 * std::f32::consts::TAU;
            pos.push(c + (x * a.cos() + y * a.sin()) * r.max(1e-4));
            let w = if me == 0 { 1.0 } else { 0.5 + 0.5 * own };
            skin.push(([me as u8, parent as u8, 0, 0], [w, 1.0 - w, 0.0, 0.0]));
        }
    }
    for i in 0..n - 1 {
        for k in 0..K {
            let (a, b) = (base + (i * K + k) as u32, base + (i * K + (k + 1) % K) as u32);
            tri.extend([a, b, a + K as u32, b, b + K as u32, a + K as u32]);
        }
    }
}

/// Hangs a thing on the belly: rings of height and width, thick end first, tilted by degrees to the left.
#[cfg(test)]
pub fn hang(m: &mut crate::model::Model, r: &crate::rig::Rig, rings: &[(f32, f32)], tilt: f32, at: glam::Vec3) {
    let hips = r.roles["hips"];
    let node = m.nodes.len();
    let w = crate::limb::World::of(m, &m.rest());
    let rest = crate::model::Trs {
        t: w.m[hips].inverse().transform_point3(w.at(hips) + at),
        r: w.rot(hips).inverse() * glam::Quat::from_rotation_z(-tilt.to_radians()),
        s: glam::Vec3::ONE,
    };
    m.nodes.push(crate::model::Node { name: "Thing".into(), parent: Some(hips), rest });
    m.order.push(node);
    m.is_bone.push(false);
    m.meshes.push(crate::prop::tube(rings, 0.2, [0.4, 0.1, 0.1], node, "Thing", &|_| 0.0));
}

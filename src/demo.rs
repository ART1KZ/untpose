//! Simple rigged creatures made from scratch, for trying things out without anyone's model.
use glam::{Mat4, Vec3};
use serde_json::json;
use std::path::Path;

struct Bone { name: &'static str, parent: usize, at: Vec3, end: Vec3, r: [f32; 2], color: usize }
const fn b(name: &'static str, parent: usize, at: [f32; 3], end: [f32; 3], r: [f32; 2], color: usize) -> Bone {
    Bone { name, parent, at: Vec3::from_array(at), end: Vec3::from_array(end), r, color }
}

const DOG: [Bone; 25] = [
    b("hips", 0, [0.0, 0.52, -0.26], [0.0, 0.53, -0.1], [0.1, 0.095], 0), b("spine", 0, [0.0, 0.53, -0.1], [0.0, 0.53, 0.08], [0.095, 0.11], 0), b("chest", 1, [0.0, 0.53, 0.08], [0.0, 0.55, 0.26], [0.125, 0.105], 0),
    b("neck", 2, [0.0, 0.58, 0.26], [0.0, 0.72, 0.38], [0.08, 0.062], 0), b("head", 3, [0.0, 0.73, 0.39], [0.0, 0.7, 0.56], [0.078, 0.036], 0),
    b("tail1", 0, [0.0, 0.56, -0.34], [0.0, 0.58, -0.46], [0.032, 0.03], 0), b("tail2", 5, [0.0, 0.58, -0.46], [0.0, 0.57, -0.58], [0.03, 0.028], 0), b("tail3", 6, [0.0, 0.57, -0.58], [0.0, 0.53, -0.69], [0.028, 0.014], 1),
    b("ear1.l", 4, [0.05, 0.79, 0.37], [0.075, 0.75, 0.35], [0.024, 0.024], 2), b("ear2.l", 8, [0.075, 0.75, 0.35], [0.085, 0.68, 0.35], [0.024, 0.01], 2),
    b("ear1.r", 4, [-0.05, 0.79, 0.37], [-0.075, 0.75, 0.35], [0.024, 0.024], 2), b("ear2.r", 10, [-0.075, 0.75, 0.35], [-0.085, 0.68, 0.35], [0.024, 0.01], 2),
    b("front1.l", 2, [0.075, 0.5, 0.2], [0.08, 0.3, 0.16], [0.052, 0.034], 0), b("front2.l", 12, [0.08, 0.3, 0.16], [0.08, 0.1, 0.19], [0.032, 0.024], 0), b("front3.l", 13, [0.08, 0.1, 0.19], [0.08, 0.03, 0.22], [0.025, 0.03], 1),
    b("front1.r", 2, [-0.075, 0.5, 0.2], [-0.08, 0.3, 0.16], [0.052, 0.034], 0), b("front2.r", 15, [-0.08, 0.3, 0.16], [-0.08, 0.1, 0.19], [0.032, 0.024], 0), b("front3.r", 16, [-0.08, 0.1, 0.19], [-0.08, 0.03, 0.22], [0.025, 0.03], 1),
    b("back1.l", 0, [0.07, 0.5, -0.27], [0.08, 0.31, -0.2], [0.068, 0.04], 0), b("back2.l", 18, [0.08, 0.31, -0.2], [0.08, 0.14, -0.34], [0.036, 0.024], 0), b("back3.l", 19, [0.08, 0.14, -0.34], [0.08, 0.03, -0.29], [0.024, 0.03], 1),
    b("back1.r", 0, [-0.07, 0.5, -0.27], [-0.08, 0.31, -0.2], [0.068, 0.04], 0), b("back2.r", 21, [-0.08, 0.31, -0.2], [-0.08, 0.14, -0.34], [0.036, 0.024], 0), b("back3.r", 22, [-0.08, 0.14, -0.34], [-0.08, 0.03, -0.29], [0.024, 0.03], 1),
    b("jaw", 4, [0.0, 0.69, 0.42], [0.0, 0.665, 0.54], [0.035, 0.022], 1),
];
const COLORS: [[f32; 3]; 3] = [[0.42, 0.2, 0.07], [0.75, 0.62, 0.45], [0.16, 0.07, 0.03]];

pub fn write(kind: &str, out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let bones: Vec<Bone> = match kind {
        "dog" => DOG.into_iter().collect(),
        "spider" => spider(),
        _ => return Err(format!("unknown demo '{kind}', known: dog, spider").into()),
    };
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut acc) = (Vec::new(), Vec::new());
    let mut put = |bytes: Vec<u8>, count: usize, comp: u32, kind: &str, lo: Option<(Vec3, Vec3)>| {
        while !bin.len().is_multiple_of(4) { bin.push(0); }
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len()}));
        bin.extend(bytes);
        let mut a = json!({"bufferView": views.len() - 1, "componentType": comp, "count": count, "type": kind});
        if let Some((l, h)) = lo { a["min"] = json!(l.to_array()); a["max"] = json!(h.to_array()); }
        acc.push(a);
        acc.len() - 1
    };
    let floats = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let mut prims = Vec::new();
    for c in 0..3 {
        let (mut pos, mut skin, mut tri): (Vec<Vec3>, Vec<([u8; 4], [f32; 4])>, Vec<u32>) = Default::default();
        for (i, q) in bones.iter().enumerate().filter(|x| x.1.color == c) { capsule(q, i, bones[i].parent, &mut pos, &mut skin, &mut tri); }
        if pos.is_empty() { continue; }
        let lo = pos.iter().copied().reduce(|a, b| a.min(b)).unwrap_or_default();
        let hi = pos.iter().copied().reduce(|a, b| a.max(b)).unwrap_or_default();
        let n = pos.len();
        let p = put(floats(&pos.iter().flat_map(|p| p.to_array()).collect::<Vec<_>>()), n, 5126, "VEC3", Some((lo, hi)));
        let j = put(skin.iter().flat_map(|s| s.0).collect(), n, 5121, "VEC4", None);
        let w = put(floats(&skin.iter().flat_map(|s| s.1).collect::<Vec<_>>()), n, 5126, "VEC4", None);
        let t = put(tri.iter().flat_map(|x| x.to_le_bytes()).collect(), tri.len(), 5125, "SCALAR", None);
        prims.push(json!({"attributes": {"POSITION": p, "JOINTS_0": j, "WEIGHTS_0": w}, "indices": t, "material": c}));
    }
    let binds: Vec<f32> = bones.iter().flat_map(|q| Mat4::from_translation(-q.at).to_cols_array()).collect();
    let ib = put(floats(&binds), bones.len(), 5126, "MAT4", None);
    let nodes: Vec<_> = bones.iter().enumerate().map(|(i, q)| {
        let t = if i == 0 { q.at } else { q.at - bones[q.parent].at };
        let kids: Vec<usize> = (1..bones.len()).filter(|k| bones[*k].parent == i).collect();
        let mut n = json!({"name": q.name, "translation": t.to_array()});
        if !kids.is_empty() { n["children"] = json!(kids); }
        n
    }).chain([json!({"name": "body", "mesh": 0, "skin": 0})]).collect();
    let doc = json!({"asset": {"version": "2.0", "generator": "livebone"}, "scene": 0, "scenes": [{"nodes": [0, bones.len()]}], "nodes": nodes,
        "meshes": [{"primitives": prims}], "skins": [{"joints": (0..bones.len()).collect::<Vec<_>>(), "inverseBindMatrices": ib}],
        "materials": COLORS.map(|c| json!({"pbrMetallicRoughness": {"baseColorFactor": [c[0], c[1], c[2], 1.0], "metallicFactor": 0.0}})),
        "bufferViews": views, "accessors": acc, "buffers": [{"byteLength": bin.len()}]});
    let glb = gltf::binary::Glb { header: gltf::binary::Header { magic: *b"glTF", version: 2, length: 0 }, json: serde_json::to_vec(&doc)?.into(), bin: Some(bin.into()) };
    std::fs::write(out, glb.to_vec()?)?;
    Ok(())
}

fn spider() -> Vec<Bone> {
    let mut v = vec![b("hips", 0, [0.0, 0.3, 0.0], [0.0, 0.3, 0.14], [0.11, 0.09], 2), b("abdomen", 0, [0.0, 0.32, -0.1], [0.0, 0.36, -0.36], [0.1, 0.13], 2), b("head", 0, [0.0, 0.3, 0.16], [0.0, 0.3, 0.24], [0.075, 0.06], 0)];
    for s in [1.0f32, -1.0] {
        for k in 0..4 {
            let a = (-0.95 + 0.63 * k as f32) * s + std::f32::consts::FRAC_PI_2 * s;
            let d = Vec3::new(a.sin(), 0.0, a.cos());
            let base = Vec3::new(0.0, 0.3, 0.05) + d * 0.09;
            let (knee, shin, tip) = (base + d * 0.2 + Vec3::Y * 0.24, base + d * 0.46 + Vec3::Y * 0.02, base + d * 0.56 - Vec3::Y * 0.285);
            let n = v.len();
            for (i, (p, q, r)) in [(base, knee, [0.026, 0.022]), (knee, shin, [0.022, 0.016]), (shin, tip, [0.016, 0.008])].into_iter().enumerate() {
                v.push(Bone { name: "leg", parent: if i == 0 { 0 } else { n + i - 1 }, at: p, end: q, r, color: if i == 1 { 0 } else { 2 } });
            }
        }
    }
    v
}

fn capsule(q: &Bone, me: usize, parent: usize, pos: &mut Vec<Vec3>, skin: &mut Vec<([u8; 4], [f32; 4])>, tri: &mut Vec<u32>) {
    const K: usize = 12;
    let base = pos.len() as u32;
    let d = (q.end - q.at).normalize_or(Vec3::Y);
    let x = d.any_orthonormal_vector();
    let y = d.cross(x);
    let mut rings: Vec<(Vec3, f32, f32)> = Vec::new();
    for i in 0..=4 { let a = -std::f32::consts::FRAC_PI_2 * (1.0 - i as f32 / 4.0); rings.push((q.at + d * q.r[0] * a.sin(), q.r[0] * a.cos(), 0.0)); }
    rings.push((q.at.lerp(q.end, 0.5), (q.r[0] + q.r[1]) * 0.5, 1.0));
    for i in 0..=4 { let a = std::f32::consts::FRAC_PI_2 * i as f32 / 4.0; rings.push((q.end + d * q.r[1] * a.sin(), q.r[1] * a.cos(), 1.0)); }
    let n = rings.len();
    for (c, r, own) in rings {
        for k in 0..K {
            let a = k as f32 / K as f32 * std::f32::consts::TAU;
            pos.push(c + (x * a.cos() + y * a.sin()) * r.max(1e-4));
            let w = if me == 0 { 1.0 } else { 0.5 + 0.5 * own };
            skin.push(([me as u8, parent as u8, 0, 0], [w, 1.0 - w, 0.0, 0.0]));
        }
    }
    for i in 0..n - 1 { for k in 0..K {
        let (a, b) = (base + (i * K + k) as u32, base + (i * K + (k + 1) % K) as u32);
        tri.extend([a, b, a + K as u32, b, b + K as u32, a + K as u32]);
    } }
}

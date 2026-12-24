//! Writes clips back into the original GLB without touching anything else in it.
use crate::model::{Clip, Model};
use serde_json::{Value, json};
use std::path::Path;

pub fn save(src: &Path, dst: &Path, m: &Model, clips: &[Clip]) -> Result<(), Box<dyn std::error::Error>> {
    let raw = std::fs::read(src)?;
    let glb = gltf::binary::Glb::from_slice(&raw)?;
    let mut doc: Value = serde_json::from_slice(&glb.json)?;
    let mut bin = glb.bin.map(|b| b.into_owned()).unwrap_or_default();
    let rest = m.rest();
    let mut anims = Vec::new();
    for clip in clips {
        let n = clip.frames.len();
        let times: Vec<f32> = (0..n).map(|f| f as f32 / clip.fps).collect();
        let time = push(&mut doc, &mut bin, &times, "SCALAR", Some((0.0, *times.last().unwrap_or(&0.0))));
        let (mut ch, mut sa) = (Vec::new(), Vec::new());
        let mut track = |doc: &mut Value, bin: &mut Vec<u8>, node: usize, path: &str, data: Vec<f32>, kind: &str| {
            let out = push(doc, bin, &data, kind, None);
            ch.push(json!({"sampler": sa.len(), "target": {"node": node, "path": path}}));
            sa.push(json!({"input": time, "output": out, "interpolation": "LINEAR"}));
        };
        for i in 0..m.nodes.len() {
            let r0 = rest.local[i];
            if clip.frames.iter().any(|p| p.local[i].r.dot(r0.r).abs() < 0.999_999) {
                let mut prev = r0.r;
                let d = clip.frames.iter().flat_map(|p| { let q = if p.local[i].r.dot(prev) < 0.0 { -p.local[i].r } else { p.local[i].r }; prev = q; q.to_array() }).collect();
                track(&mut doc, &mut bin, i, "rotation", d, "VEC4");
            }
            if clip.frames.iter().any(|p| p.local[i].t.distance(r0.t) > 1e-5) {
                track(&mut doc, &mut bin, i, "translation", clip.frames.iter().flat_map(|p| p.local[i].t.to_array()).collect(), "VEC3");
            }
        }
        for (k, mesh) in m.meshes.iter().enumerate() {
            let first = m.meshes[..k].iter().all(|x| x.node != mesh.node);
            if first && clip.frames.iter().any(|p| p.shapes[k].iter().any(|w| w.abs() > 1e-5)) {
                track(&mut doc, &mut bin, mesh.node, "weights", clip.frames.iter().flat_map(|p| p.shapes[k].clone()).collect(), "SCALAR");
            }
        }
        anims.push(json!({"name": clip.name, "channels": ch, "samplers": sa}));
    }
    doc["animations"] = Value::Array(anims);
    doc["buffers"][0]["byteLength"] = json!(bin.len());
    let text = serde_json::to_vec(&doc)?;
    let out = gltf::binary::Glb {
        header: gltf::binary::Header { magic: *b"glTF", version: 2, length: 0 },
        json: text.into(), bin: Some(bin.into()),
    };
    std::fs::write(dst, out.to_vec()?)?;
    Ok(())
}

fn push(doc: &mut Value, bin: &mut Vec<u8>, data: &[f32], kind: &str, range: Option<(f32, f32)>) -> usize {
    while !bin.len().is_multiple_of(4) { bin.push(0); }
    let at = bin.len();
    for v in data { bin.extend_from_slice(&v.to_le_bytes()); }
    for key in ["bufferViews", "accessors"] { if !doc[key].is_array() { doc[key] = json!([]); } }
    let views = doc["bufferViews"].as_array_mut().expect("array");
    views.push(json!({"buffer": 0, "byteOffset": at, "byteLength": data.len() * 4}));
    let view = views.len() - 1;
    let wide = match kind { "VEC3" => 3, "VEC4" => 4, _ => 1 };
    let mut a = json!({"bufferView": view, "componentType": 5126, "count": data.len() / wide, "type": kind});
    if let Some((lo, hi)) = range { a["min"] = json!([lo]); a["max"] = json!([hi]); }
    let acc = doc["accessors"].as_array_mut().expect("array");
    acc.push(a);
    acc.len() - 1
}

//! Is a file whole? The reader of glTF is built on the promise that somebody has looked: a number that points nowhere would end the
//! program. Real files break many small rules of the format, so only what the reader and this program rely on is asked for.
use serde_json::Value;

type Res<T> = Result<T, String>;

struct Look<'a> {
    doc: &'a Value,
    buffers: &'a [Vec<u8>],
}

fn list<'a>(v: &'a Value, what: &str) -> Res<&'a [Value]> {
    match v {
        Value::Null => Ok(&[]),
        Value::Array(a) => Ok(a),
        _ => Err(format!("{what} is no list")),
    }
}
/// A number that is not there counts as `or`.
fn number(v: &Value, or: usize, what: &str) -> Res<usize> {
    if v.is_null() {
        return Ok(or);
    }
    v.as_u64().filter(|x| *x < 1 << 40).map(|x| x as usize).ok_or_else(|| format!("{what} is {v}, which is no count"))
}

impl Look<'_> {
    /// Points `v` to something that is in the list?
    fn at(&self, v: &Value, to: &str, what: &str) -> Res<Option<usize>> {
        if v.is_null() {
            return Ok(None);
        }
        let n = self.doc[to].as_array().map_or(0, Vec::len);
        let i = number(v, 0, what)?;
        if i < n { Ok(Some(i)) } else { Err(format!("{what} points to number {i} of {to}, and there are {n}")) }
    }
    fn must(&self, v: &Value, to: &str, what: &str) -> Res<usize> {
        self.at(v, to, what)?.ok_or_else(|| format!("{what} is missing"))
    }
    /// What an accessor holds: its kind, the kind of its numbers and how many there are.
    fn holds(&self, i: usize) -> (&str, u64, usize) {
        let a = &self.doc["accessors"][i];
        (
            a["type"].as_str().unwrap_or(""),
            a["componentType"].as_u64().unwrap_or(0),
            a["count"].as_u64().unwrap_or(0) as usize,
        )
    }
    fn wants(&self, v: &Value, what: &str, kind: &str, of: &[u64], count: Option<usize>) -> Res<usize> {
        let i = self.must(v, "accessors", what)?;
        let (k, c, n) = self.holds(i);
        if k != kind || !of.contains(&c) {
            return Err(format!("{what} holds {k} of kind {c}, which cannot be read as that"));
        }
        if count.is_some_and(|m| m != n) {
            return Err(format!("{what} has {n} entries where {} are needed", count.unwrap_or(0)));
        }
        Ok(n)
    }
    /// Data of `n` pieces, `size` bytes each, from a view.
    fn fits(&self, view: usize, offset: usize, size: usize, n: usize, what: &str) -> Res<()> {
        let v = &self.doc["bufferViews"][view];
        let step = number(&v["byteStride"], size, "byteStride")?;
        if step < size {
            return Err(format!("{what} has steps of {step} bytes for pieces of {size}"));
        }
        let have = number(&v["byteLength"], 0, "byteLength")?;
        let need = if n == 0 { 0 } else { offset + step * (n - 1) + size };
        if need > have {
            Err(format!("{what} needs {need} bytes and has {have}: the file is cut or broken"))
        } else {
            Ok(())
        }
    }
}

fn wide(kind: u64) -> Option<usize> {
    match kind {
        5120 | 5121 => Some(1),
        5122 | 5123 => Some(2),
        5125 | 5126 => Some(4),
        _ => None,
    }
}
fn many(kind: &str) -> Option<usize> {
    match kind {
        "SCALAR" => Some(1),
        "VEC2" => Some(2),
        "VEC3" => Some(3),
        "VEC4" | "MAT2" => Some(4),
        "MAT3" => Some(9),
        "MAT4" => Some(16),
        _ => None,
    }
}

/// `Err` tells in words what is wrong and where.
pub fn check(doc: &Value, buffers: &[Vec<u8>]) -> Res<()> {
    if !doc.is_object() {
        return Err("this is no glTF: its JSON is no object".into());
    }
    let l = Look { doc, buffers };
    // Real characters have some hundred nodes, whole scenes some thousand.
    if list(&doc["nodes"], "nodes")?.len() > 20_000 {
        return Err("more than 20000 nodes: this is no character".into());
    }
    for name in [
        "scenes",
        "nodes",
        "meshes",
        "materials",
        "textures",
        "images",
        "samplers",
        "accessors",
        "bufferViews",
        "buffers",
        "skins",
        "animations",
        "cameras",
    ] {
        for (i, x) in list(&doc[name], name)?.iter().enumerate() {
            if !x.is_object() {
                return Err(format!("number {i} of {name} is no object"));
            }
            if !(x["extensions"].is_null() || x["extensions"].is_object()) {
                return Err(format!("the extensions of number {i} of {name} are no object"));
            }
        }
    }
    l.at(&doc["scene"], "scenes", "the scene")?;
    l.buffers()?;
    l.accessors()?;
    l.meshes()?;
    l.skins()?;
    l.nodes()?;
    l.pictures()?;
    l.materials()?;
    l.animations()
}

impl Look<'_> {
    /// The data is all there.
    fn buffers(&self) -> Res<()> {
        let (l, doc) = (self, self.doc);
        for (i, b) in list(&doc["buffers"], "buffers")?.iter().enumerate() {
            let (need, have) = (number(&b["byteLength"], 0, "byteLength")?, l.buffers.get(i).map_or(0, Vec::len));
            if need > have {
                return Err(format!("the data is cut: buffer {i} should have {need} bytes and has {have}"));
            }
        }
        for (i, v) in list(&doc["bufferViews"], "bufferViews")?.iter().enumerate() {
            let b = l.must(&v["buffer"], "buffers", &format!("bufferView {i}"))?;
            let end = number(&v["byteOffset"], 0, "byteOffset")? + number(&v["byteLength"], 0, "byteLength")?;
            if end > l.buffers[b].len() {
                return Err(format!("bufferView {i} reaches to byte {end} of a buffer with {}", l.buffers[b].len()));
            }
            if !v["target"].is_null() && !matches!(v["target"].as_u64(), Some(34962 | 34963)) {
                return Err(format!("bufferView {i} has the target {}", v["target"]));
            }
            number(&v["byteStride"], 4, "byteStride")?;
        }
        Ok(())
    }

    /// Every list of numbers lies inside the data.
    fn accessors(&self) -> Res<()> {
        let (l, doc) = (self, self.doc);
        for (i, a) in list(&doc["accessors"], "accessors")?.iter().enumerate() {
            let what = format!("accessor {i}");
            let size = a["componentType"]
                .as_u64()
                .and_then(wide)
                .zip(a["type"].as_str().and_then(many))
                .map(|(x, y)| x * y)
                .ok_or_else(|| format!("{what} is of an unknown kind"))?;
            let n = number(&a["count"], 0, "count")?;
            if n == 0 {
                return Err(format!("{what} is empty"));
            }
            if let Some(v) = l.at(&a["bufferView"], "bufferViews", &what)? {
                l.fits(v, number(&a["byteOffset"], 0, "byteOffset")?, size, n, &what)?;
            }
            let s = &a["sparse"];
            if s.is_null() {
                continue;
            }
            let k = number(&s["count"], 0, "count")?;
            let kind = s["indices"]["componentType"]
                .as_u64()
                .filter(|k| matches!(k, 5121 | 5123 | 5125))
                .and_then(wide)
                .ok_or_else(|| format!("{what} has indices of an unknown kind"))?;
            for (part, size) in [("indices", kind), ("values", size)] {
                l.fits(
                    l.must(&s[part]["bufferView"], "bufferViews", &what)?,
                    number(&s[part]["byteOffset"], 0, "byteOffset")?,
                    size,
                    k,
                    &what,
                )?;
            }
        }
        Ok(())
    }

    fn meshes(&self) -> Res<()> {
        let (l, doc) = (self, self.doc);
        for (i, m) in list(&doc["meshes"], "meshes")?.iter().enumerate() {
            let all = list(&m["primitives"], "primitives")?;
            for (k, p) in all.iter().enumerate() {
                let what = format!("piece {k} of mesh {i}");
                let a = &p["attributes"];
                if !a.is_object() {
                    return Err(format!("{what} has no attributes"));
                }
                l.at(&p["material"], "materials", &what)?;
                if !p["mode"].is_null() && p["mode"].as_u64().is_none_or(|m| m > 6) {
                    return Err(format!("{what} is drawn in the unknown mode {}", p["mode"]));
                }
                if !p["indices"].is_null() {
                    l.wants(&p["indices"], &format!("the triangles of {what}"), "SCALAR", &[5121, 5123, 5125], None)?;
                }
                for x in a.as_object().into_iter().flatten() {
                    l.must(x.1, "accessors", &format!("{} of {what}", x.0))?;
                }
                if a["POSITION"].is_null() {
                    continue;
                }
                let n = Some(l.wants(&a["POSITION"], &format!("the points of {what}"), "VEC3", &[5126], None)?);
                for (name, kind, of) in [
                    ("NORMAL", "VEC3", &[5126][..]),
                    ("TANGENT", "VEC4", &[5126]),
                    ("TEXCOORD_0", "VEC2", &[5126, 5121, 5123]),
                    ("JOINTS_0", "VEC4", &[5121, 5123]),
                    ("WEIGHTS_0", "VEC4", &[5126, 5121, 5123]),
                ] {
                    if !a[name].is_null() {
                        l.wants(&a[name], &format!("{name} of {what}"), kind, of, n)?;
                    }
                }
                for t in list(&p["targets"], "targets")? {
                    for x in t.as_object().ok_or_else(|| format!("a shape of {what} is no object"))? {
                        if ["POSITION", "NORMAL", "TANGENT"].contains(&x.0.as_str()) {
                            l.wants(x.1, &format!("a shape of {what}"), "VEC3", &[5126], n)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn skins(&self) -> Res<()> {
        let (l, doc) = (self, self.doc);
        for (i, s) in list(&doc["skins"], "skins")?.iter().enumerate() {
            let joints = list(&s["joints"], "joints")?;
            if joints.is_empty() {
                return Err(format!("skin {i} has no joints"));
            }
            for j in joints {
                l.must(j, "nodes", &format!("a joint of skin {i}"))?;
            }
            l.at(&s["skeleton"], "nodes", &format!("skin {i}"))?;
            if !s["inverseBindMatrices"].is_null()
                && l.wants(&s["inverseBindMatrices"], &format!("the rest pose of skin {i}"), "MAT4", &[5126], None)?
                    < joints.len()
            {
                return Err(format!("the rest pose of skin {i} is shorter than its list of joints"));
            }
        }
        Ok(())
    }

    /// Nodes and the scenes made of them.
    fn nodes(&self) -> Res<()> {
        let (l, doc) = (self, self.doc);
        for (i, n) in list(&doc["nodes"], "nodes")?.iter().enumerate() {
            for (key, to) in [("mesh", "meshes"), ("skin", "skins"), ("camera", "cameras")] {
                l.at(&n[key], to, &format!("node {i}"))?;
            }
            for c in list(&n["children"], "children")? {
                l.must(c, "nodes", &format!("a child of node {i}"))?;
            }
        }
        for (i, s) in list(&doc["scenes"], "scenes")?.iter().enumerate() {
            for n in list(&s["nodes"], "nodes")? {
                l.must(n, "nodes", &format!("scene {i}"))?;
            }
        }
        Ok(())
    }

    fn pictures(&self) -> Res<()> {
        let (l, doc) = (self, self.doc);
        for (i, t) in list(&doc["textures"], "textures")?.iter().enumerate() {
            l.at(&t["source"], "images", &format!("texture {i}"))?;
            l.at(&t["sampler"], "samplers", &format!("texture {i}"))?;
        }
        for (i, s) in list(&doc["samplers"], "samplers")?.iter().enumerate() {
            for (key, known) in [
                ("magFilter", &[9728, 9729][..]),
                ("minFilter", &[9728, 9729, 9984, 9985, 9986, 9987]),
                ("wrapS", &[33071, 33648, 10497]),
                ("wrapT", &[33071, 33648, 10497]),
            ] {
                if !s[key].is_null() && s[key].as_u64().is_none_or(|x| !known.contains(&x)) {
                    return Err(format!("sampler {i} has the {key} {}", s[key]));
                }
            }
        }
        for (i, p) in list(&doc["images"], "images")?.iter().enumerate() {
            if p["uri"].is_null() && l.at(&p["bufferView"], "bufferViews", &format!("image {i}"))?.is_none() {
                return Err(format!("image {i} has no data"));
            }
            if !p["uri"].is_null() && !p["uri"].is_string() || p["uri"].is_null() && !p["mimeType"].is_string() {
                return Err(format!("image {i} does not say what it is"));
            }
        }
        Ok(())
    }

    fn materials(&self) -> Res<()> {
        let (l, doc) = (self, self.doc);
        for (i, m) in list(&doc["materials"], "materials")?.iter().enumerate() {
            let what = format!("material {i}");
            if !m["alphaMode"].is_null() && !matches!(m["alphaMode"].as_str(), Some("OPAQUE" | "MASK" | "BLEND")) {
                return Err(format!("{what} has the alphaMode {}", m["alphaMode"]));
            }
            let p = &m["pbrMetallicRoughness"];
            if !(p.is_null() || p.is_object()) {
                return Err(format!("{what} has colours that are no object"));
            }
            for t in [
                &p["baseColorTexture"],
                &p["metallicRoughnessTexture"],
                &m["normalTexture"],
                &m["occlusionTexture"],
                &m["emissiveTexture"],
            ] {
                if !t.is_null() {
                    l.must(&t["index"], "textures", &format!("a texture of {what}"))?;
                }
            }
        }
        Ok(())
    }

    fn animations(&self) -> Res<()> {
        let (l, doc) = (self, self.doc);
        for (i, a) in list(&doc["animations"], "animations")?.iter().enumerate() {
            let samplers = list(&a["samplers"], "samplers")?;
            let mut long = Vec::new();
            for s in samplers {
                let n = l.wants(&s["input"], &format!("the times of animation {i}"), "SCALAR", &[5126], None)?;
                let out = l.must(&s["output"], "accessors", &format!("animation {i}"))?;
                if !s["interpolation"].is_null()
                    && !matches!(s["interpolation"].as_str(), Some("LINEAR" | "STEP" | "CUBICSPLINE"))
                {
                    return Err(format!(
                        "animation {i} goes between its frames in the unknown way {}",
                        s["interpolation"]
                    ));
                }
                long.push((n, out));
            }
            for c in list(&a["channels"], "channels")? {
                let k = number(&c["sampler"], usize::MAX, "sampler")?;
                let Some((_, out)) = long.get(k) else { return Err(format!("a channel of animation {i} has no data")) };
                l.at(&c["target"]["node"], "nodes", &format!("animation {i}"))?;
                let want = match c["target"]["path"].as_str() {
                    Some("translation" | "scale") => "VEC3",
                    Some("rotation") => "VEC4",
                    Some("weights") => "SCALAR",
                    _ => return Err(format!("animation {i} moves the unknown thing {}", c["target"]["path"])),
                };
                let (kind, of, _) = l.holds(*out);
                if kind != want || want == "VEC3" && of != 5126 || of == 5125 {
                    return Err(format!("animation {i} moves {} with {kind}", c["target"]["path"]));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::model;

    /// Whatever is broken in a file, the program answers in words. The same numbers every time, so that a failure can be found again.
    #[test]
    fn no_broken_file_ends_the_program() {
        let dir = std::env::temp_dir();
        let (good, bad) = (
            dir.join(format!("untpose-sound-{}.glb", std::process::id())),
            dir.join(format!("untpose-unsound-{}.glb", std::process::id())),
        );
        crate::demo::write("person", &good).unwrap();
        let clip = {
            let m = model::Model::load(&good).unwrap();
            crate::model::Clip::new(
                "still",
                30.0,
                (0..12)
                    .map(|f| {
                        let mut p = m.rest();
                        p.local[2].r *= glam::Quat::from_rotation_x(f as f32 * 0.02);
                        p
                    })
                    .collect(),
            )
        };
        let m = model::Model::load(&good).unwrap();
        crate::export::save(&good, &good, &m, &[clip]).unwrap();
        let (doc, buffers) = model::open(&good).unwrap();
        // Every place in the file that holds a value.
        fn places(v: &serde_json::Value, at: String, out: &mut Vec<String>) {
            match v {
                serde_json::Value::Object(o) => {
                    for (k, x) in o {
                        places(x, format!("{at}/{k}"), out);
                    }
                }
                serde_json::Value::Array(a) => {
                    if !a.is_empty() {
                        out.push(at.clone());
                    }
                    for (i, x) in a.iter().enumerate().filter(|(i, _)| *i < 3 || a.len() - i < 3) {
                        places(x, format!("{at}/{i}"), out);
                    }
                }
                _ => out.push(at),
            }
        }
        let mut all = Vec::new();
        places(&doc, String::new(), &mut all);
        let mut dice = 7u64;
        let mut roll = |n: usize| {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (dice >> 33) as usize % n
        };
        let hurt = [
            serde_json::json!(null),
            serde_json::json!(-1),
            serde_json::json!(99999),
            serde_json::json!(1e15),
            serde_json::json!("x"),
            serde_json::json!([]),
            serde_json::json!({}),
            serde_json::json!(5122),
            serde_json::json!(0),
            serde_json::json!(1),
            serde_json::json!(4),
        ];
        std::panic::set_hook(Box::new(|_| {}));
        let mut fell = Vec::new();
        for _ in 0..400 {
            let mut d = doc.clone();
            let mut what = Vec::new();
            for _ in 0..1 + roll(2) {
                let (p, h) = (&all[roll(all.len())], &hurt[roll(hurt.len())]);
                if let Some(x) = d.pointer_mut(p) {
                    *x = h.clone();
                    what.push(format!("{p} = {h}"));
                }
            }
            let glb = gltf::binary::Glb {
                header: gltf::binary::Header { magic: *b"glTF", version: 2, length: 0 },
                json: serde_json::to_vec(&d).unwrap().into(),
                bin: Some(buffers[0].clone().into()),
            };
            std::fs::write(&bad, glb.to_vec().unwrap()).unwrap();
            if std::panic::catch_unwind(|| {
                if let Ok(m) = model::Model::load(&bad) {
                    let _ = crate::rig::Rig::detect(&m);
                }
            })
            .is_err()
            {
                fell.push(what.join(", "));
            }
        }
        for h in &hurt {
            let glb = gltf::binary::Glb {
                header: gltf::binary::Header { magic: *b"glTF", version: 2, length: 0 },
                json: serde_json::to_vec(h).unwrap().into(),
                bin: None,
            };
            std::fs::write(&bad, glb.to_vec().unwrap()).unwrap();
            if std::panic::catch_unwind(|| model::Model::load(&bad).is_ok()).is_err() {
                fell.push(format!("nothing but {h}"));
            }
        }
        let _ = std::panic::take_hook();
        assert!(fell.is_empty(), "{} of 400: {}", fell.len(), fell[..fell.len().min(8)].join("; "));
        // A file that was cut on its way.
        let raw = std::fs::read(&good).unwrap();
        std::fs::write(&bad, &raw[..raw.len() * 9 / 10]).unwrap();
        assert!(model::Model::load(&bad).is_err());
    }
}

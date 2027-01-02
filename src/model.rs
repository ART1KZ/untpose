//! A rigged model loaded from GLB: bones, skinned meshes, face shapes and clips.
use glam::{Mat4, Quat, Vec2, Vec3};
use rayon::prelude::*;
use std::{
    path::{Component, Path},
    sync::Arc,
};

#[derive(Clone, Copy, Debug)]
pub struct Trs {
    pub t: Vec3,
    pub r: Quat,
    pub s: Vec3,
}
impl Trs {
    pub fn of(m: Mat4) -> Trs {
        let (s, r, t) = m.to_scale_rotation_translation();
        Trs { t, r: r.normalize(), s }
    }
    pub fn mat(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.s, self.r, self.t)
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    pub rest: Trs,
}

pub struct Texture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

pub struct Shape {
    pub name: String,
    pub delta: Vec<Vec3>,
}

pub struct Mesh {
    pub name: String,
    pub node: usize,
    pub pos: Vec<Vec3>,
    pub uv: Vec<Vec2>,
    /// Node index and weight, four per vertex. Empty for a mesh that is not skinned.
    pub skin: Vec<[(u32, f32); 4]>,
    /// Inverse bind matrix of every node, as this mesh's own skin has it.
    pub bind: Arc<Vec<Mat4>>,
    pub tris: Vec<[u32; 3]>,
    pub color: [f32; 3],
    /// Pixels with less alpha than this are holes; zero for a solid material.
    pub cut: f32,
    pub texture: Option<usize>,
    pub shapes: Vec<Shape>,
    /// How much of every shape the body wears when nobody moves it: a character that was built with a belly keeps it.
    pub worn: Vec<f32>,
    /// For every vertex the first one at the same place: a seam of the texture splits a surface that is one to the eye.
    pub same: std::sync::OnceLock<Vec<u32>>,
    /// Drawn in flat colours, as anime is: light makes two tones of it and no more.
    pub flat: bool,
    /// A colour for every triangle instead of all that, when the picture shows which part is which.
    pub paint: Vec<[f32; 3]>,
}

/// The bone that moves a point of the skin most.
pub fn main_bone(s: &[(u32, f32); 4]) -> usize {
    s.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0 as usize)
}

impl Mesh {
    /// The same for a point by its number; a mesh without skin moves with its own node.
    pub fn bone_at(&self, v: usize) -> usize {
        self.skin.get(v).map_or(self.node, main_bone)
    }
    pub fn same(&self) -> &[u32] {
        self.same.get_or_init(|| {
            let mut seen: std::collections::HashMap<[i32; 3], u32> = Default::default();
            let grain = 1e-5 * self.pos.iter().fold(0.0f32, |m, p| m.max(p.length())).max(1e-6);
            self.pos
                .iter()
                .enumerate()
                .map(|(i, p)| *seen.entry((*p / grain).to_array().map(|x| x.round() as i32)).or_insert(i as u32))
                .collect()
        })
    }
}

#[derive(Clone)]
pub struct Clip {
    pub name: String,
    pub fps: f32,
    pub frames: Vec<Pose>,
    pub origin: Origin,
    /// Which animation of the file it was read from. Names do not tell: many files call all their clips the same, or nothing at all.
    pub place: Option<usize>,
    /// How many frames of it were cut off in front. Whoever looks for a moment looks for it in the whole clip.
    pub begin: usize,
}

impl Clip {
    pub fn new(name: &str, fps: f32, frames: Vec<Pose>) -> Clip {
        Clip { name: name.to_owned(), fps, frames, origin: Origin::default(), place: None, begin: 0 }
    }
    /// The same clip with other frames.
    pub fn with(&self, frames: Vec<Pose>) -> Clip {
        Clip {
            name: self.name.clone(),
            fps: self.fps,
            frames,
            origin: self.origin.clone(),
            place: self.place,
            begin: self.begin,
        }
    }
    /// The second of the whole clip that one of these frames lies at.
    pub fn second(&self, frame: usize) -> f32 {
        (self.begin + frame) as f32 / self.fps
    }
    /// What is written is a clip of its own and begins at zero.
    pub fn starts_anew(&mut self) {
        let by = self.second(0);
        self.begin = 0;
        self.retime(|t| t - by);
    }
    /// Everything that is told of the clip in seconds goes to other moments, `new` says to which.
    pub fn retime(&mut self, new: impl Fn(f32) -> f32) {
        for b in &mut self.origin.room {
            b.path.iter_mut().for_each(|x| x.0 = new(x.0));
            b.held.iter_mut().for_each(|x| (x.0, x.1) = (new(x.0), new(x.1)));
        }
        self.origin.carried.iter_mut().for_each(|x| *x = x.map(&new));
    }
    /// Whether something else than the ground carries the body in this frame. One key on a wall is one moment, and a moment lies somewhere in its frame.
    pub fn carried(&self, frame: usize) -> bool {
        let (t, near) = (self.second(frame), 0.5 / self.fps);
        self.origin.carried.iter().any(|x| t > x[0] - near && t < x[1] + near)
    }
}

/// Which command made a clip and whether both hands hold the thing in it. Kept in the file, so that advice fits the clip.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Origin {
    pub by: String,
    pub both_hands: bool,
    /// Where it was made.
    pub room: Vec<crate::room::Block>,
    /// From when to when something else than the ground carries the body, a wall under a foot, in seconds. Between such moments it flies, and not over them.
    pub carried: Vec<[f32; 2]>,
}

/// Local transforms of every node plus the weights of the face shapes, by mesh.
#[derive(Clone)]
pub struct Pose {
    pub local: Vec<Trs>,
    pub shapes: Vec<Vec<f32>>,
}

pub struct Model {
    pub nodes: Vec<Node>,
    /// Parents always come before their children in this order.
    pub order: Vec<usize>,
    pub is_bone: Vec<bool>,
    pub meshes: Vec<Mesh>,
    /// Bones that hang somewhere else in the file than they do here, and where that is.
    pub apart: Vec<(usize, Option<usize>)>,
    pub textures: Vec<Texture>,
    pub clips: Vec<Clip>,
    /// Faces the author of an avatar has put together: a name in small letters, and which shape of which mesh by how much.
    pub looks: Vec<(String, Vec<(usize, usize, f32)>)>,
    /// What stands around the body. Nothing of it belongs to the file.
    pub room: Vec<crate::room::Block>,
    /// Helper bones that go with others.
    pub follows: Vec<crate::follow::Follow>,
    /// The eyes a VRM file names.
    pub eyes: Option<Eyes>,
    /// The feelings that a VRM animation tells, and the nodes that tell them.
    pub feelings: Vec<(String, usize)>,
}

/// Which bones the eyes are, the left one first, and how far they may turn before only white is left of them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Eyes {
    pub bones: [usize; 2],
    /// In degrees: to the nose, away from it, down, up. None if the file does not say it.
    pub most: Option<[f32; 4]>,
}

/// Does this material want to be seen in the colours it was painted in?
fn flat(json: &serde_json::Value, i: usize) -> bool {
    let e = &json["materials"][i]["extensions"];
    !e["KHR_materials_unlit"].is_null()
        || !e["VRMC_materials_mtoon"].is_null()
        || json["extensions"]["VRM"]["materialProperties"][i]["shader"]
            .as_str()
            .is_some_and(|s| s.contains("MToon") || s.contains("Unlit"))
}

/// The faces a VRM file names, the older kind and the newer one.
fn looks(
    json: &serde_json::Value,
    pieces: &[(usize, usize)],
    count: &[usize],
) -> Vec<(String, Vec<(usize, usize, f32)>)> {
    let bind = |b: &serde_json::Value,
                of: &dyn Fn(&(usize, usize)) -> usize,
                key: &str,
                full: f64|
     -> Vec<(usize, usize, f32)> {
        let (Some(place), Some(shape)) = (b[key].as_u64(), b["index"].as_u64()) else { return Vec::new() };
        let by = (b["weight"].as_f64().unwrap_or(full) / full).clamp(0.0, 1.0) as f32;
        pieces
            .iter()
            .enumerate()
            .filter(|(i, p)| of(p) == place as usize && (shape as usize) < count[*i])
            .map(|(i, _)| (i, shape as usize, by))
            .collect()
    };
    let mut out = Vec::new();
    for g in json["extensions"]["VRM"]["blendShapeMaster"]["blendShapeGroups"].as_array().into_iter().flatten() {
        let name = g["presetName"]
            .as_str()
            .filter(|n| !n.is_empty() && *n != "unknown")
            .or(g["name"].as_str())
            .unwrap_or_default();
        out.push((
            name.to_lowercase(),
            g["binds"].as_array().into_iter().flatten().flat_map(|b| bind(b, &|p| p.0, "mesh", 100.0)).collect(),
        ));
    }
    let faces = &json["extensions"]["VRMC_vrm"]["expressions"];
    for kind in ["preset", "custom"] {
        for (name, e) in faces[kind].as_object().into_iter().flatten() {
            out.push((
                name.to_lowercase(),
                e["morphTargetBinds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|b| bind(b, &|p| p.1, "node", 1.0))
                    .collect(),
            ));
        }
    }
    out.retain(|x: &(String, Vec<_>)| !x.1.is_empty());
    out
}

/// The eyes of a VRM file, the older kind and the newer one.
fn eyes(json: &serde_json::Value) -> Option<Eyes> {
    let (old, new) = (&json["extensions"]["VRM"], &json["extensions"]["VRMC_vrm"]);
    let count = json["nodes"].as_array().map_or(0, Vec::len);
    let bone = |name: &str| {
        let old = old["humanoid"]["humanBones"].as_array().into_iter().flatten().find(|b| b["bone"] == name);
        let node = old.unwrap_or(&new["humanoid"]["humanBones"][name])["node"].as_u64()? as usize;
        (node < count).then_some(node)
    };
    let bones = [bone("leftEye")?, bone("rightEye")?];
    // Where the eyes move by shapes the same numbers are the strength of a shape.
    let by_bones = old["firstPerson"]["lookAtTypeName"] == "Bone" || new["lookAt"]["type"] == "bone";
    let most = |way: &str| {
        let old = old["firstPerson"][format!("lookAt{way}")]["yRange"].as_f64();
        old.or(new["lookAt"][format!("rangeMap{way}")]["outputScale"].as_f64()).map(|x| x.abs() as f32)
    };
    let most =
        || Some([most("HorizontalInner")?, most("HorizontalOuter")?, most("VerticalDown")?, most("VerticalUp")?]);
    Some(Eyes { bones, most: most().filter(|_| by_bones) })
}

/// The JSON of a file and its buffers, whether they sit inside the GLB or beside it.
pub fn open(path: &Path) -> Res<(serde_json::Value, Vec<Vec<u8>>)> {
    opened(std::fs::read(path)?, path)
}

/// `path` is where files lie that it names.
fn opened(raw: Vec<u8>, path: &Path) -> Res<(serde_json::Value, Vec<Vec<u8>>)> {
    let glb = raw.starts_with(b"glTF");
    let raw = if glb { raw } else { crate::files::text(raw)? };
    let (json, inner) = if glb {
        let g = gltf::binary::Glb::from_slice(&raw)?;
        (serde_json::from_slice::<serde_json::Value>(&g.json)?, g.bin.map(|b| b.into_owned()))
    } else {
        (serde_json::from_slice(&raw).map_err(|_| "this is neither GLB nor glTF")?, None)
    };
    let used: Vec<&str> = json["extensionsRequired"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
        .unwrap_or_default();
    if let Some(x) = used.iter().find(|x| x.contains("draco") || x.contains("meshopt") || x.contains("quantization")) {
        // `dequantize` undoes all three. `copy` leaves the quantization in the file that meshopt brings along.
        return Err(format!(
            "the file is compressed with {x}; save it without compression first: npx @gltf-transform/cli dequantize model.glb plain.glb"
        )
        .into());
    }
    if json["accessors"].as_array().into_iter().flatten().any(|a| a["count"].as_u64().unwrap_or(0) > 20_000_000) {
        return Err("the file claims more data than any model needs".into());
    }
    let mut buffers = Vec::new();
    for b in json["buffers"].as_array().into_iter().flatten() {
        buffers.push(match b["uri"].as_str() {
            None => inner.clone().ok_or("the file has no data inside")?,
            Some(u) => fetch(path, u)?,
        });
    }
    crate::sound::check(&json, &buffers)?;
    Ok((json, buffers))
}

/// The JSON of a file and all its data in one piece, wherever it was before. Pictures beside the file come inside too.
pub fn gathered(path: &Path) -> Res<(serde_json::Value, Vec<u8>)> {
    use serde_json::json;
    let (mut doc, parts) = open(path)?;
    let mut bin: Vec<u8> = Vec::new();
    let mut start = Vec::new();
    for p in &parts {
        while !bin.len().is_multiple_of(8) {
            bin.push(0);
        }
        start.push(bin.len());
        bin.extend_from_slice(p);
    }
    for v in doc["bufferViews"].as_array_mut().into_iter().flatten() {
        let k = v["buffer"].as_u64().unwrap_or(0) as usize;
        v["byteOffset"] = json!(v["byteOffset"].as_u64().unwrap_or(0) as usize + start.get(k).copied().unwrap_or(0));
        v["buffer"] = json!(0);
    }
    let mut fresh = Vec::new();
    let first = doc["bufferViews"].as_array().map_or(0, Vec::len);
    for i in doc["images"].as_array_mut().into_iter().flatten() {
        let Some(u) = i["uri"].as_str().map(str::to_owned) else { continue };
        let data = fetch(path, &u)?;
        while !bin.len().is_multiple_of(8) {
            bin.push(0);
        }
        fresh.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len()}));
        let kind = if data.starts_with(b"\x89PNG") {
            "image/png"
        } else if data.starts_with(b"RIFF") {
            "image/webp"
        } else {
            "image/jpeg"
        };
        bin.extend_from_slice(&data);
        if let Some(o) = i.as_object_mut() {
            o.remove("uri");
            o.insert("bufferView".into(), json!(first + fresh.len() - 1));
            o.insert("mimeType".into(), json!(kind));
        }
    }
    if !fresh.is_empty() {
        if !doc["bufferViews"].is_array() {
            doc["bufferViews"] = json!([]);
        }
        doc["bufferViews"].as_array_mut().expect("array").append(&mut fresh);
    }
    doc["buffers"] = json!([{"byteLength": bin.len()}]);
    Ok((doc, bin))
}

/// Asking a list for something that is not there leaves an empty word in its place, and other programs stumble over it.
fn no_blanks(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(o) => {
            o.retain(|k, v| k == "extras" || !v.is_null());
            for (k, v) in o.iter_mut() {
                if k != "extras" {
                    no_blanks(v);
                }
            }
        }
        serde_json::Value::Array(a) => {
            for v in a {
                no_blanks(v);
            }
        }
        _ => {}
    }
}

pub fn write(dst: &Path, mut doc: serde_json::Value, bin: Vec<u8>) -> Res<()> {
    no_blanks(&mut doc);
    doc["buffers"][0]["byteLength"] = serde_json::json!(bin.len());
    let text = serde_json::to_vec(&doc)?;
    let out = gltf::binary::Glb {
        header: gltf::binary::Header { magic: *b"glTF", version: 2, length: 0 },
        json: text.into(),
        bin: Some(bin.into()),
    };
    crate::files::put(dst, &out.to_vec()?)
}

/// Data beside the file or written into it. Nothing outside the folder of the file is ever read.
fn fetch(path: &Path, uri: &str) -> Res<Vec<u8>> {
    if let Some(d) = uri.strip_prefix("data:") {
        return unbase64(d.split_once("base64,").ok_or("unknown data address")?.1);
    }
    let u = crate::files::address(uri)?;
    let p = Path::new(&u);
    if u.contains(':') || p.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err(format!("'{uri}' points outside the folder of the file").into());
    }
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let full = dir.join(p).canonicalize().map_err(|_| format!("'{uri}' is missing"))?;
    if !full.starts_with(dir.canonicalize()?) {
        return Err(format!("'{uri}' points outside the folder of the file").into());
    }
    Ok(std::fs::read(full)?)
}

fn unbase64(s: &str) -> Res<Vec<u8>> {
    let (mut out, mut acc, mut bits) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("broken data inside the file".into()),
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

fn picture(path: &Path, doc: &gltf::Document, i: usize, buffers: &[Vec<u8>]) -> Res<Texture> {
    let img = doc.images().nth(i).ok_or("no image")?;
    let data = match img.source() {
        gltf::image::Source::View { view, .. } => buffers
            .get(view.buffer().index())
            .and_then(|b| b.get(view.offset()..view.offset() + view.length()))
            .ok_or("image outside its buffer")?
            .to_vec(),
        gltf::image::Source::Uri { uri, .. } => fetch(path, uri)?,
    };
    let p = image::load_from_memory(&data)?.to_rgba8();
    Ok(Texture { w: p.width() as usize, h: p.height() as usize, px: p.pixels().map(|x| x.0).collect() })
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// Clothes often carry triangles whose picture is empty there. Nobody sees them, so they neither touch the ground nor anything else.
fn drop_unseen(m: &mut Mesh, textures: &[Texture]) {
    if m.cut > 1.0 {
        m.tris.clear();
        return;
    }
    let Some(t) = m.texture.and_then(|i| textures.get(i)).filter(|t| m.cut > 0.0 && t.w * t.h > 1) else { return };
    let seen = |uv: Vec2| {
        let (x, y) = ((uv.x.rem_euclid(1.0) * t.w as f32) as usize, (uv.y.rem_euclid(1.0) * t.h as f32) as usize);
        t.px[y.min(t.h - 1) * t.w + x.min(t.w - 1)][3] as f32 >= m.cut * 255.0
    };
    let uv = &m.uv;
    m.tris.retain(|k| {
        let Some([a, b, c]) = (k.iter().all(|i| (*i as usize) < uv.len())).then(|| k.map(|i| uv[i as usize])) else {
            return true;
        };
        // Seven spots over the triangle: a thin strand of lace still counts.
        [(1.0, 0.0), (0.0, 1.0), (0.0, 0.0), (0.33, 0.33), (0.6, 0.2), (0.2, 0.6), (0.2, 0.2)]
            .iter()
            .any(|(u, v)| seen(a * *u + b * *v + c * (1.0 - u - v)))
    });
}

/// Many files let every piece of a body point into one long list of vertices. Each piece keeps only its own.
fn own_vertices(mut m: Mesh) -> Mesh {
    let n = m.pos.len();
    m.tris.retain(|t| t.iter().all(|i| (*i as usize) < n));
    let mut new = vec![u32::MAX; n];
    let mut used: Vec<usize> = Vec::new();
    for t in &mut m.tris {
        for i in t {
            let k = *i as usize;
            if new[k] == u32::MAX {
                new[k] = used.len() as u32;
                used.push(k);
            }
            *i = new[k];
        }
    }
    if used.len() == n {
        return Mesh { tris: m.tris.iter().map(|t| t.map(|i| used[i as usize] as u32)).collect(), ..m };
    }
    fn pick<T: Clone>(v: &[T], used: &[usize]) -> Vec<T> {
        if v.is_empty() { Vec::new() } else { used.iter().map(|i| v[*i].clone()).collect() }
    }
    m.pos = pick(&m.pos, &used);
    m.uv = pick(&m.uv, &used);
    m.skin = pick(&m.skin, &used);
    for s in &mut m.shapes {
        s.delta = pick(&s.delta, &used);
    }
    m
}

impl Model {
    pub fn load(path: &Path) -> Res<Self> {
        Self::open(path, true)
    }
    /// Without `pictures` it can do everything but be drawn.
    pub fn open(path: &Path, pictures: bool) -> Res<Self> {
        Self::of(open(path)?, path, pictures)
    }
    /// A file that is part of the program.
    pub fn inside(raw: &[u8]) -> Res<Self> {
        let path = Path::new("");
        Self::of(opened(raw.to_vec(), path)?, path, false)
    }

    fn of((mut json, buffers): (serde_json::Value, Vec<Vec<u8>>), path: &Path, pictures: bool) -> Res<Self> {
        mend(&mut json);
        let feelings = crate::vrma::told(&mut json);
        let doc =
            gltf::Document::from_json_without_validation(gltf::json::Root::from_slice(&serde_json::to_vec(&json)?)?);
        let mut nodes: Vec<Node> = doc
            .nodes()
            .map(|n| {
                let (t, r, s) = n.transform().decomposed();
                Node {
                    name: n.name().map(str::to_owned).unwrap_or_else(|| format!("node{}", n.index())),
                    parent: None,
                    rest: Trs { t: t.into(), r: Quat::from_array(r).normalize(), s: s.into() },
                }
            })
            .collect();
        for n in doc.nodes() {
            for c in n.children() {
                nodes[c.index()].parent = Some(n.index());
            }
        }
        let order = topological(&nodes)?;
        let mut is_bone = vec![false; nodes.len()];
        let still = Arc::new(vec![Mat4::IDENTITY; nodes.len()]);
        let binds: Vec<Arc<Vec<Mat4>>> = doc
            .skins()
            .map(|skin| {
                let mut all = vec![Mat4::IDENTITY; nodes.len()];
                let own: Vec<Mat4> = skin
                    .reader(|b| buffers.get(b.index()).map(Vec::as_slice))
                    .read_inverse_bind_matrices()
                    .map(|m| m.map(|m| Mat4::from_cols_array_2d(&m)).collect())
                    .unwrap_or_default();
                for (i, j) in skin.joints().enumerate() {
                    is_bone[j.index()] = true;
                    if let Some(m) = own.get(i) {
                        all[j.index()] = *m;
                    }
                }
                Arc::new(all)
            })
            .collect();
        // A file with nothing but a clip has no skin that would tell which nodes are bones: then all of them are.
        if doc.skins().len() == 0 && doc.meshes().len() == 0 {
            is_bone.fill(true);
        }
        let textures = pictures_of(path, &doc, &buffers, pictures);
        let mut meshes = Vec::new();
        // Which mesh and which node of the file every piece comes from.
        let mut pieces: Vec<(usize, usize)> = Vec::new();
        for n in doc.nodes() {
            let Some(mesh) = n.mesh() else { continue };
            let joints: Option<Vec<u32>> = n.skin().map(|s| s.joints().map(|j| j.index() as u32).collect());
            for prim in mesh.primitives() {
                let Some(mut one) = piece(&json, &buffers, &n, &mesh, &prim, joints.as_deref()) else { continue };
                one.bind = n.skin().map_or_else(|| still.clone(), |s| binds[s.index()].clone());
                drop_unseen(&mut one, &textures);
                pieces.push((mesh.index(), n.index()));
                meshes.push(own_vertices(one));
            }
        }
        let count: Vec<usize> = meshes.iter().map(|m| m.shapes.len()).collect();
        let looks = looks(&json, &pieces, &count);
        let mut m = Model {
            nodes,
            order,
            is_bone,
            meshes,
            apart: Vec::new(),
            textures,
            clips: Vec::new(),
            looks,
            room: Vec::new(),
            follows: crate::follow::read(&json),
            eyes: eyes(&json),
            feelings,
        };
        for a in doc.animations() {
            let c = read_clip(&m, &a, &buffers)?;
            m.clips.push(c);
        }
        Ok(m)
    }

    /// Hangs bones on others, as (bone, new parent), without moving anything, in the rest pose or in any clip.
    pub fn join(&mut self, pairs: &[(usize, usize)]) {
        if pairs.is_empty() {
            return;
        }
        let turn = |w: &[Mat4], p: &mut Pose| {
            for (c, up) in pairs {
                p.local[*c] = Trs::of(w[*up].inverse() * w[*c]);
            }
        };
        let mut rest = self.rest();
        let w = self.world(&rest);
        turn(&w, &mut rest);
        let mut clips = std::mem::take(&mut self.clips);
        for c in &mut clips {
            for p in &mut c.frames {
                let w = self.world(p);
                turn(&w, p);
            }
        }
        self.clips = clips;
        for (n, l) in self.nodes.iter_mut().zip(rest.local) {
            n.rest = l;
        }
        for (c, up) in pairs {
            self.apart.push((*c, self.nodes[*c].parent));
            self.nodes[*c].parent = Some(*up);
        }
        // A file may join its bones in a ring: nobody goes around it for ever.
        let deep = |i: usize| self.up(i).skip(1).take(self.nodes.len() + 1).count();
        let depth: Vec<usize> = (0..self.nodes.len()).map(deep).collect();
        self.order.sort_by_key(|i| depth[*i]);
    }

    /// The same pose, told the way the file is built.
    pub fn as_in_file(&self, p: &Pose) -> Pose {
        let mut out = p.clone();
        if self.apart.is_empty() {
            return out;
        }
        let w = self.world(p);
        for (i, up) in &self.apart {
            out.local[*i] = Trs::of(up.map_or(Mat4::IDENTITY, |u| w[u]).inverse() * w[*i]);
        }
        out
    }

    /// The nodes below one, and itself.
    pub fn below(&self, top: usize) -> Vec<usize> {
        let own = self.under(top);
        self.order.iter().copied().filter(|i| own[*i]).collect()
    }
    /// A node and everything it hangs on, up to the root.
    pub fn up(&self, i: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(Some(i), |k| self.nodes[*k].parent)
    }
    /// Whether a node hangs on another one, on itself too.
    pub fn hangs_on(&self, i: usize, top: usize) -> bool {
        self.up(i).any(|k| k == top)
    }
    /// `hangs_on` for every node. Parents come first in the order, so one look at each is enough.
    pub fn under(&self, top: usize) -> Vec<bool> {
        let mut own = vec![false; self.nodes.len()];
        for &i in &self.order {
            own[i] = i == top || self.nodes[i].parent.is_some_and(|p| own[p]);
        }
        own
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.name == name)
    }

    pub fn rest(&self) -> Pose {
        Pose {
            local: self.nodes.iter().map(|n| n.rest).collect(),
            shapes: self.meshes.iter().map(|m| m.worn.clone()).collect(),
        }
    }

    pub fn world(&self, pose: &Pose) -> Vec<Mat4> {
        let mut w = vec![Mat4::IDENTITY; self.nodes.len()];
        for &i in &self.order {
            let l = pose.local[i].mat();
            w[i] = match self.nodes[i].parent {
                Some(p) => w[p] * l,
                None => l,
            };
        }
        w
    }

    /// World positions of the vertices of one mesh in this pose.
    pub fn deform(&self, mesh: &Mesh, index: usize, pose: &Pose, world: &[Mat4]) -> Vec<Vec3> {
        let mut pos = mesh.pos.clone();
        for (s, &w) in mesh.shapes.iter().zip(&pose.shapes[index]) {
            if w.abs() > 1e-4 {
                for (p, d) in pos.iter_mut().zip(&s.delta) {
                    *p += *d * w;
                }
            }
        }
        if mesh.skin.is_empty() {
            for p in &mut pos {
                *p = world[mesh.node].transform_point3(*p);
            }
            return pos;
        }
        let mats: Vec<Mat4> = world.iter().zip(mesh.bind.iter()).map(|(w, b)| *w * *b).collect();
        for (p, sk) in pos.iter_mut().zip(&mesh.skin) {
            let mut q = Vec3::ZERO;
            for &(j, w) in sk {
                if w > 0.0 {
                    q += mats[j as usize].transform_point3(*p) * w;
                }
            }
            *p = q;
        }
        pos
    }
}

/// What the reader stumbles over although it says nothing about the body.
fn mend(json: &mut serde_json::Value) {
    // Textures that exist only in a newer format have no plain source; the reader insists on one.
    let images = json["images"].as_array().map_or(0, Vec::len);
    for t in json["textures"].as_array_mut().into_iter().flatten().filter(|t| t["source"].is_null()) {
        let other =
            t["extensions"].as_object().and_then(|e| e.values().find_map(|x| x["source"].as_u64())).unwrap_or(0);
        t["source"] = serde_json::json!(other);
    }
    if images == 0 {
        for m in json["materials"].as_array_mut().into_iter().flatten() {
            if let Some(p) = m["pbrMetallicRoughness"].as_object_mut() {
                p.remove("baseColorTexture");
            }
        }
        if let Some(o) = json.as_object_mut() {
            o.remove("textures");
        }
    }
    // Asking for a list that is not there leaves an empty word in its place.
    if let Some(o) = json.as_object_mut() {
        o.retain(|_, v| !v.is_null());
    }
}

/// The pictures somebody looks at. A missing or unknown one must not stop anyone from animating.
fn pictures_of(path: &Path, doc: &gltf::Document, buffers: &[Vec<u8>], all: bool) -> Vec<Texture> {
    // Only a picture with holes says something about the shape of a body; the others matter to those who draw.
    let seen = |m: gltf::Material| Some(m.pbr_metallic_roughness().base_color_texture()?.texture().source().index());
    let holes: Vec<usize> =
        doc.materials().filter(|m| m.alpha_mode() != gltf::material::AlphaMode::Opaque).filter_map(seen).collect();
    let drawn: Vec<usize> = if all { doc.materials().filter_map(seen).collect() } else { Vec::new() };
    let grey = || Texture { w: 1, h: 1, px: vec![[170, 170, 170, 255]] };
    (0..doc.images().len())
        .into_par_iter()
        .map(|i| {
            if drawn.contains(&i) || holes.contains(&i) {
                picture(path, doc, i, buffers).unwrap_or_else(|_| grey())
            } else {
                grey()
            }
        })
        .collect()
}

/// One piece of a mesh, as it is drawn with one material. Its bind matrices are those of the skin and come later.
fn piece(
    json: &serde_json::Value,
    buffers: &[Vec<u8>],
    n: &gltf::Node,
    mesh: &gltf::Mesh,
    prim: &gltf::Primitive,
    joints: Option<&[u32]>,
) -> Option<Mesh> {
    let rd = prim.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
    let pos: Vec<Vec3> = rd.read_positions()?.map(Vec3::from).collect();
    let tris = match rd.read_indices() {
        Some(i) => triples(i.into_u32()),
        None => triples(0..pos.len() as u32),
    };
    let skin = match (joints, rd.read_joints(0), rd.read_weights(0)) {
        (Some(js), Some(j), Some(w)) => j
            .into_u16()
            .zip(w.into_f32())
            .map(|(j, w)| {
                let sum: f32 = w.iter().sum::<f32>().max(1e-6);
                std::array::from_fn(|k| (js.get(j[k] as usize).copied().unwrap_or(0), w[k] / sum))
            })
            .collect(),
        _ => Vec::new(),
    };
    // Some files name the shapes at the mesh, others at each of its pieces.
    let called = |e: &gltf::json::Extras| -> Option<Vec<String>> {
        serde_json::from_value(
            serde_json::from_str::<serde_json::Value>(e.as_ref()?.get()).ok()?.get("targetNames")?.clone(),
        )
        .ok()
    };
    let names = called(prim.extras())
        .or_else(|| called(mesh.extras()))
        .or_else(|| mesh.primitives().find_map(|p| called(p.extras())))
        .unwrap_or_default();
    let shapes: Vec<Shape> = rd
        .read_morph_targets()
        .enumerate()
        .map(|(i, (d, _, _))| Shape {
            name: names.get(i).cloned().unwrap_or_else(|| format!("shape{i}")),
            delta: d.map(|d| d.map(Vec3::from).collect()).unwrap_or_else(|| vec![Vec3::ZERO; pos.len()]),
        })
        .collect();
    let pbr = prim.material().pbr_metallic_roughness();
    let c = pbr.base_color_factor();
    let cut = match prim.material().alpha_mode() {
        gltf::material::AlphaMode::Opaque => 0.0,
        gltf::material::AlphaMode::Mask => prim.material().alpha_cutoff().unwrap_or(0.5), // Real gaps in blended pictures are empty; a constant third is some other data kept in the same channel.
        gltf::material::AlphaMode::Blend => 0.08,
    };
    // A drawn outline is a dark shell turned inside out: only its far side is meant to be seen, which a picture this simple cannot show.
    let inside = || {
        tris.iter()
            .map(|t: &[u32; 3]| {
                let [a, b, c] = t.map(|i| pos.get(i as usize).copied().unwrap_or_default());
                a.dot(b.cross(c))
            })
            .sum::<f32>()
            < 0.0
    };
    let outline = !prim.material().double_sided()
        && pbr.base_color_texture().is_none()
        && c[..3].iter().all(|x| *x < 0.05)
        && inside();
    let mut worn = n.weights().or(mesh.weights()).map(<[f32]>::to_vec).unwrap_or_default();
    worn.resize(shapes.len(), 0.0);
    Some(Mesh {
        name: n.name().or(mesh.name()).unwrap_or("mesh").to_owned(),
        node: n.index(),
        uv: rd
            .read_tex_coords(0)
            .map(|t| t.into_f32().map(Vec2::from).collect())
            .unwrap_or_else(|| vec![Vec2::ZERO; pos.len()]),
        bind: Default::default(),
        pos,
        skin,
        tris,
        color: [c[0], c[1], c[2]],
        cut: if outline || cut > 0.0 && c[3] < 0.05 { 2.0 } else { cut },
        texture: pbr.base_color_texture().map(|t| t.texture().source().index()),
        shapes,
        worn,
        same: Default::default(),
        flat: prim.material().index().is_some_and(|i| flat(json, i)),
        paint: Vec::new(),
    })
}

fn topological(nodes: &[Node]) -> Res<Vec<usize>> {
    let mut kids = vec![Vec::new(); nodes.len()];
    let mut order = Vec::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        match n.parent {
            Some(p) => kids[p].push(i),
            None => order.push(i),
        }
    }
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        order.extend(&kids[i]);
        k += 1;
    }
    if order.len() == nodes.len() { Ok(order) } else { Err("the bone tree has a loop".into()) }
}

fn triples(it: impl Iterator<Item = u32>) -> Vec<[u32; 3]> {
    let v: Vec<u32> = it.collect();
    v.as_chunks().0.to_vec()
}

/// How many values stand for one key: a spline has the slope before it, the value and the slope behind it.
fn per_key(way: gltf::animation::Interpolation) -> usize {
    if way == gltf::animation::Interpolation::CubicSpline { 3 } else { 1 }
}

/// Between two keys of a spline, `u` of the way through a gap of so many seconds; the sum is the one glTF asks for.
fn spline<T>(at: impl Fn(usize) -> T, k: usize, k1: usize, u: f32, gap: f32) -> T
where
    T: std::ops::Add<Output = T> + std::ops::Mul<f32, Output = T>,
{
    // On a key only its value counts: the last one may have anything for a slope, it leads nowhere.
    if u == 0.0 {
        return at(3 * k + 1);
    }
    let (u2, u3) = (u * u, u * u * u);
    at(3 * k + 1) * (2.0 * u3 - 3.0 * u2 + 1.0)
        + at(3 * k + 2) * (gap * (u3 - 2.0 * u2 + u))
        + at(3 * k1 + 1) * (3.0 * u2 - 2.0 * u3)
        + at(3 * k1) * (gap * (u3 - u2))
}

/// How many frames in a second a clip is kept in whose keys are so far apart. Keys that are further apart than a picture of a film fall on every second or
/// third frame: between 24 frames in a second the keys of a recording with 15 were smeared, and nobody saw any more that it trembles.
fn rate(gap: f32) -> f32 {
    let keys = 1.0 / gap;
    let keys = keys * (24.0 / keys - 0.01).ceil().max(1.0);
    [24.0, 25.0, 30.0, 40.0, 50.0, 60.0, 120.0]
        .into_iter()
        .min_by(|a: &f32, b: &f32| (a - keys).abs().total_cmp(&(b - keys).abs()))
        .unwrap_or(30.0)
}

fn read_clip(m: &Model, a: &gltf::Animation, buffers: &[Vec<u8>]) -> Res<Clip> {
    use gltf::animation::{Interpolation, util::ReadOutputs};
    struct Track {
        times: Vec<f32>,
        node: usize,
        out: Out,
        way: Interpolation,
    }
    enum Out {
        T(Vec<Vec3>),
        R(Vec<Quat>),
        S(Vec<Vec3>),
        W(Vec<f32>),
    }
    let mut tracks = Vec::new();
    for ch in a.channels() {
        let rd = ch.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
        let (Some(i), Some(o)) = (rd.read_inputs(), rd.read_outputs()) else { continue };
        let way = ch.sampler().interpolation();
        let out = match o {
            ReadOutputs::Translations(v) => Out::T(v.map(Vec3::from).collect()),
            ReadOutputs::Rotations(v) => Out::R(v.into_f32().map(Quat::from_array).collect()),
            ReadOutputs::Scales(v) => Out::S(v.map(Vec3::from).collect()),
            ReadOutputs::MorphTargetWeights(v) => Out::W(v.into_f32().collect()),
        };
        let times: Vec<f32> = i.collect();
        let have = match &out {
            Out::T(v) | Out::S(v) => v.len(),
            Out::R(v) => v.len(),
            Out::W(v) => {
                if v.is_empty() {
                    0
                } else {
                    times.len() * per_key(way)
                }
            }
        };
        if times.is_empty() || have < times.len() * per_key(way) {
            continue;
        }
        tracks.push(Track { times, node: ch.target().node().index(), out, way });
    }
    let end = tracks.iter().filter_map(|t| t.times.last().copied()).fold(0.0f32, f32::max);
    let gap = tracks
        .iter()
        .flat_map(|t| t.times.windows(2).map(|w| w[1] - w[0]))
        .filter(|d| *d > 1e-4)
        .fold(1.0f32, f32::min);
    let fps = rate(gap);
    let n = crate::memory::frames(end, fps, m.nodes.len())
        .map_err(|e| format!("clip '{}': {e}", a.name().unwrap_or("clip")))?;
    let frames: Vec<Pose> = (0..n)
        .map(|f| {
            let t = f as f32 / fps;
            let mut pose = m.rest();
            for tr in &tracks {
                let k = tr.times.partition_point(|x| *x <= t).clamp(1, tr.times.len().max(1)) - 1;
                let k1 = (k + 1).min(tr.times.len() - 1);
                let gap = tr.times[k1] - tr.times[k];
                let u = if tr.way == Interpolation::Step || k1 == k {
                    0.0
                } else {
                    ((t - tr.times[k]) / gap).clamp(0.0, 1.0)
                };
                let cubic = tr.way == Interpolation::CubicSpline;
                let l = &mut pose.local[tr.node];
                match &tr.out {
                    Out::T(v) if cubic => l.t = spline(|i| v[i], k, k1, u, gap),
                    Out::R(v) if cubic => {
                        let q = spline(|i| v[i], k, k1, u, gap);
                        l.r = if q.length() > 1e-6 { q.normalize() } else { v[3 * k + 1] };
                    }
                    Out::S(v) if cubic => l.s = spline(|i| v[i], k, k1, u, gap),
                    Out::T(v) => l.t = v[k].lerp(v[k1], u),
                    Out::R(v) => l.r = v[k].slerp(v[k1], u),
                    Out::S(v) => l.s = v[k].lerp(v[k1], u),
                    Out::W(v) => {
                        for (i, mesh) in m.meshes.iter().enumerate().filter(|(_, x)| x.node == tr.node) {
                            let c = mesh.shapes.len();
                            if v.len() == c * tr.times.len() * per_key(tr.way) {
                                for s in 0..c {
                                    pose.shapes[i][s] = if cubic {
                                        spline(|i| v[i * c + s], k, k1, u, gap)
                                    } else {
                                        v[k * c + s] * (1.0 - u) + v[k1 * c + s] * u
                                    };
                                }
                            }
                        }
                    }
                }
            }
            pose
        })
        .collect();
    let name = a.name().unwrap_or("clip");
    if frames.iter().any(|p: &Pose| p.local.iter().any(|t| !(t.t.is_finite() && t.r.is_finite() && t.s.is_finite()))) {
        return Err(format!("the clip '{name}' has values that are not numbers").into());
    }
    let mut c = Clip::new(name, fps, frames);
    c.place = Some(a.index());
    if let Some(v) = a.extras().as_ref().and_then(|e| serde_json::from_str::<serde_json::Value>(e.get()).ok()) {
        c.origin = Origin {
            by: v["untpose"].as_str().unwrap_or("").to_owned(),
            both_hands: v["bothHands"] == true,
            carried: serde_json::from_value(v["carried"].clone()).unwrap_or_default(),
            room: serde_json::from_value(v["room"].clone()).unwrap_or_default(),
        };
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mesh(cut: f32) -> Mesh {
        Mesh {
            name: String::new(),
            node: 0,
            pos: vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z],
            uv: vec![Vec2::ZERO, Vec2::splat(0.1), Vec2::new(0.1, 0.0), Vec2::ZERO],
            skin: Vec::new(),
            bind: Arc::new(Vec::new()),
            tris: vec![[0, 1, 2]],
            color: [1.0; 3],
            cut,
            texture: Some(0),
            shapes: Vec::new(),
            worn: Vec::new(),
            same: Default::default(),
            flat: false,
            paint: Vec::new(),
        }
    }
    #[test]
    fn keys_fall_on_frames() {
        for (keys, fps) in [
            (2.0, 24.0),
            (10.0, 30.0),
            (12.0, 24.0),
            (15.0, 30.0),
            (20.0, 40.0),
            (23.98, 24.0),
            (25.0, 25.0),
            (30.0, 30.0),
            (40.0, 40.0),
            (50.0, 50.0),
            (60.0, 60.0),
        ] {
            assert_eq!(super::rate(1.0 / keys), fps, "{keys} keys in a second");
        }
    }

    #[test]
    fn only_empty_pixels_are_holes() {
        for (alpha, stays) in [(0u8, false), (84, true), (255, true)] {
            let mut m = mesh(0.08);
            drop_unseen(&mut m, &[Texture { w: 2, h: 2, px: vec![[9, 9, 9, alpha]; 4] }]);
            assert_eq!(m.tris.len() == 1, stays, "alpha {alpha}");
        }
    }
    #[test]
    fn a_compressed_file_names_the_command_that_helps() {
        for x in ["KHR_draco_mesh_compression", "EXT_meshopt_compression", "KHR_mesh_quantization"] {
            let file = serde_json::json!({"asset": {"version": "2.0"}, "extensionsRequired": [x]}).to_string();
            let said = opened(file.into_bytes(), Path::new("model.gltf")).expect_err(x).to_string();
            assert!(said.contains(x) && said.contains("npx @gltf-transform/cli dequantize"), "{said}");
        }
    }
    #[test]
    fn a_vrm_tells_its_eyes_and_how_far_they_turn() {
        let nodes = vec![serde_json::json!({}); 9];
        let bones = serde_json::json!([{"bone": "head", "node": 5}, {"bone": "leftEye", "node": 7}, {"bone": "rightEye", "node": 6}]);
        let way = |by: f32| serde_json::json!({"xRange": 90, "yRange": by});
        let mut old = serde_json::json!({"nodes": nodes, "extensions": {"VRM": {"humanoid": {"humanBones": bones}, "firstPerson": {
            "lookAtTypeName": "Bone", "lookAtHorizontalInner": way(8.0), "lookAtHorizontalOuter": way(12.0),
            "lookAtVerticalDown": way(10.0), "lookAtVerticalUp": way(9.0)}}}});
        assert_eq!(eyes(&old), Some(Eyes { bones: [7, 6], most: Some([8.0, 12.0, 10.0, 9.0]) }));
        old["extensions"]["VRM"]["firstPerson"]["lookAtTypeName"] = "BlendShape".into();
        assert_eq!(eyes(&old), Some(Eyes { bones: [7, 6], most: None }));

        let way = serde_json::json!({"inputMaxValue": 90, "outputScale": 10});
        let mut new = serde_json::json!({"nodes": nodes, "extensions": {"VRMC_vrm": {
            "humanoid": {"humanBones": {"leftEye": {"node": 3}, "rightEye": {"node": 4}}},
            "lookAt": {"type": "bone", "rangeMapHorizontalInner": way, "rangeMapHorizontalOuter": way,
                "rangeMapVerticalDown": way, "rangeMapVerticalUp": way}}}});
        assert_eq!(eyes(&new), Some(Eyes { bones: [3, 4], most: Some([10.0; 4]) }));
        // A bone that is not in the file, and a file that is no VRM.
        new["extensions"]["VRMC_vrm"]["humanoid"]["humanBones"]["leftEye"]["node"] = 9.into();
        assert_eq!(eyes(&new), None);
        assert_eq!(eyes(&serde_json::json!({"nodes": nodes})), None);
    }
    #[test]
    fn a_piece_keeps_only_its_own_vertices() {
        let mut m = mesh(0.0);
        m.tris = vec![[3, 1, 2]];
        let m = own_vertices(m);
        assert_eq!((m.pos.len(), m.uv.len()), (3, 3));
        assert_eq!(m.tris[0].map(|i| m.pos[i as usize]), [Vec3::Z, Vec3::X, Vec3::Y]);
    }
    /// Only the values were read, not the slopes beside them: straight lines from key to key. The feet of a walk with few keys slid, and a
    /// smile had three times as many numbers as expected and was gone.
    #[test]
    fn a_clip_of_splines_is_read_as_splines() {
        let man = Path::new("assets/man.vrm");
        let (mut doc, mut bin) = gathered(man).unwrap();
        let m = Model::open(man, false).unwrap();
        let face = m.meshes.iter().position(|x| !x.shapes.is_empty()).unwrap();
        let (hips, mouths) = (1, m.meshes[face].shapes.len());
        assert_ne!(hips, m.meshes[face].node);
        // One way for everything, with its slope: what lies between the keys is known. Half way it turns round, so that this key is reached with
        // another slope than it is left with, and nobody can mix up the two.
        let way = |t: f32, i: usize, left: bool| {
            let back = t > 0.5 || (t == 0.5 && left);
            let x = 2.0 * (if back { 1.0 - t } else { t }) + 0.4 * i as f32;
            (0.5 + 0.4 * x.sin(), 0.8 * x.cos() * if back { -1.0 } else { 1.0 })
        };
        let turn = |t: f32, left: bool| {
            let (a, d) = way(t, 0, left);
            let (s, c) = a.sin_cos();
            ([0.0, s, 0.0, c], [0.0, c * d, 0.0, -s * d])
        };
        let times = [0.0f32, 0.25, 0.5, 0.75, 1.0];
        let mut add = |values: &[f32], kind: &str, wide: usize| {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            let at = bin.len();
            bin.extend(values.iter().flat_map(|x| x.to_le_bytes()));
            let views = doc["bufferViews"].as_array_mut().unwrap();
            views.push(serde_json::json!({"buffer": 0, "byteOffset": at, "byteLength": values.len() * 4}));
            let view = views.len() - 1;
            let all = doc["accessors"].as_array_mut().unwrap();
            all.push(serde_json::json!({"bufferView": view, "componentType": 5126, "count": values.len() / wide, "type": kind,
                "min": [0.0], "max": [1.0]}));
            all.len() - 1
        };
        // Every key: the slope it is reached with, the value, the slope it is left with. Where the last one leads nobody asks.
        let place = |t: f32, left: bool| (0..3).map(|i| way(t, i, left)).collect::<Vec<_>>();
        let faces = |t: f32, left: bool| (0..mouths).map(|i| way(t, i, left)).collect::<Vec<_>>();
        let turns = |t: f32, left: bool| turn(t, left).0.into_iter().zip(turn(t, left).1).collect::<Vec<_>>();
        let keys = |of: &dyn Fn(f32, bool) -> Vec<(f32, f32)>| -> Vec<f32> {
            let key = |t: &f32| {
                let (come, go) = (of(*t, false), of(*t, true));
                let out = |x: &(f32, f32)| if *t == 1.0 { f32::NAN } else { x.1 };
                [
                    come.iter().map(|x| x.1).collect::<Vec<_>>(),
                    come.iter().map(|x| x.0).collect(),
                    go.iter().map(out).collect(),
                ]
                .concat()
            };
            times.iter().flat_map(key).collect()
        };
        let time = add(&times, "SCALAR", 1);
        let tracks = [
            (hips, "translation", add(&keys(&place), "VEC3", 3)),
            (hips, "rotation", add(&keys(&turns), "VEC4", 4)),
            (hips, "scale", add(&keys(&place), "VEC3", 3)),
            (m.meshes[face].node, "weights", add(&keys(&faces), "SCALAR", 1)),
        ];
        let channel = |(i, (node, path, _)): (usize, &(usize, &str, usize))| serde_json::json!({"sampler": i, "target": {"node": node, "path": path}});
        let sampler = |(_, _, out): &(usize, &str, usize)| serde_json::json!({"input": time, "output": out, "interpolation": "CUBICSPLINE"});
        doc["animations"] = serde_json::json!([{"name": "smooth", "channels": tracks.iter().enumerate().map(channel).collect::<Vec<_>>(),
            "samplers": tracks.iter().map(sampler).collect::<Vec<_>>()}]);
        let to = std::env::temp_dir().join(format!("untpose-model-splines-{}.glb", std::process::id()));
        write(&to, doc, bin).unwrap();
        let read = Model::open(&to, false).unwrap();
        let _ = std::fs::remove_file(&to);
        let clip = &read.clips[0];
        assert!(clip.frames.len() > 20, "{} frames", clip.frames.len());
        for (f, p) in clip.frames.iter().enumerate() {
            let t = (f as f32 / clip.fps).min(1.0);
            let at = Vec3::new(way(t, 0, true).0, way(t, 1, true).0, way(t, 2, true).0);
            let l = p.local[hips];
            assert!(l.t.distance(at) < 1e-3 && l.s.distance(at) < 1e-3, "{t} s: {} and {} instead of {at}", l.t, l.s);
            assert!(l.r.angle_between(Quat::from_array(turn(t, true).0)) < 2e-3, "{t} s: turned otherwise");
            assert!(l.r.is_normalized(), "{t} s: the turn is no turn");
            let mouth =
                p.shapes[face].iter().enumerate().map(|(i, x)| (x - way(t, i, true).0).abs()).fold(0.0, f32::max);
            assert!(mouth < 1e-3, "{t} s: the face is off by {mouth}");
        }
    }
}

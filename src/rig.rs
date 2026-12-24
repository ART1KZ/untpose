//! Finds out what every bone is for: pelvis, spine, head, arms, legs, fingers, and which way the body faces.
use crate::model::Model;
use glam::Vec3;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Limb { pub side: char, pub bones: Vec<usize> }

#[derive(Clone, Debug, serde::Serialize)]
pub struct Rig {
    pub kind: &'static str,
    pub roles: BTreeMap<String, usize>,
    /// Chains that start in the body and stand on the ground.
    pub legs: Vec<Limb>,
    #[serde(skip)] pub forward: Vec3,
    /// Height of the pelvis over the soles in the rest pose, in metres of the model.
    pub hip_height: f32,
    pub height: f32,
    /// Centre of the body relative to the pelvis and the size a camera needs to see all of it.
    #[serde(skip)] pub center: Vec3,
    pub size: f32,
    /// Bones no role was found for: hair, cloth, straps and other followers.
    pub loose: Vec<usize>,
}

impl Rig {
    pub fn get(&self, role: &str) -> Option<usize> { self.roles.get(role).copied() }

    pub fn detect(m: &Model) -> Result<Rig, String> {
        let world = m.world(&m.rest());
        let at = |i: usize| world[i].w_axis.truncate();
        let mut roles: BTreeMap<String, usize> = BTreeMap::new();
        for &i in &m.order {
            if let Some(r) = by_name(&m.nodes[i].name) { roles.entry(r).or_insert(i); }
        }
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        let (mut min, mut max) = (Vec3::MAX, Vec3::MIN);
        let mut low: Vec<f32> = (0..m.nodes.len()).map(|i| at(i).y).collect();
        for (k, mesh) in m.meshes.iter().enumerate() {
            let v = m.deform(mesh, k, &m.rest(), &world);
            for p in &v { lo = lo.min(p.y); hi = hi.max(p.y); min = min.min(*p); max = max.max(*p); }
            for (p, s) in v.iter().zip(&mesh.skin) {
                if let Some(x) = s.iter().max_by(|a, b| a.1.total_cmp(&b.1)) { let i = x.0 as usize; low[i] = low[i].min(p.y); }
            }
        }
        if lo > hi { for i in 0..m.nodes.len() { lo = lo.min(at(i).y); hi = hi.max(at(i).y); } }
        let height = (hi - lo).max(1e-3);

        let mut kids = vec![Vec::new(); m.nodes.len()];
        for (i, n) in m.nodes.iter().enumerate() { if let Some(p) = n.parent { kids[p].push(i); } }
        // A leg is a chain whose tip is near the ground and whose root is well above it.
        let mut legs = Vec::new();
        for (s, side) in [("l", '+'), ("r", '-')] {
            let v: Vec<usize> = ["thigh", "shin", "foot"].iter().filter_map(|x| roles.get(&format!("{x}.{s}")).copied()).collect();
            if v.len() == 3 { legs.push(Limb { side, bones: v }); }
        }
        for i in 0..m.nodes.len() {
            if !legs.is_empty() && roles.contains_key("thigh.l") { break; } // Named legs need no guessing.
            if !m.is_bone[i] || !kids[i].is_empty() || low[i] - lo > height * 0.05 { continue; }
            let mut chain = vec![i];
            while let Some(p) = m.nodes[chain[chain.len() - 1]].parent {
                if !m.is_bone[p] || m.nodes[p].parent.is_none_or(|q| !m.is_bone[q]) { break; }
                let branches = kids[p].iter().filter(|c| m.is_bone[**c]).count();
                if branches > 1 && at(p).y - lo > height * 0.25 { break; }
                chain.push(p);
            }
            chain.reverse();
            let top = at(chain[0]);
            if chain.len() >= 3 && top.y - lo > height * 0.25 && !legs.iter().any(|l: &Limb| l.bones[0] == chain[0]) {
                legs.push(Limb { side: if top.x > 1e-3 { '+' } else if top.x < -1e-3 { '-' } else { '0' }, bones: chain });
            }
        }
        let kind = match (roles.contains_key("hand.l") || roles.contains_key("forearm.l"), legs.len()) {
            (true, 0..=2) => "biped", (_, 4) => "quadruped", (_, 2) => "biped", (_, 0) => "legless", _ => "other",
        };
        let hips = roles.get("hips").copied().or_else(|| legs.first().and_then(|l| m.nodes[l.bones[0]].parent))
            .ok_or("no pelvis found: name it 'hips' or pass a role map")?;
        roles.insert("hips".into(), hips);
        let forward = facing(m, &roles, &at);
        let used: std::collections::BTreeSet<usize> = roles.values().copied().chain(legs.iter().flat_map(|l| l.bones.iter().copied())).collect();
        let loose = (0..m.nodes.len()).filter(|i| m.is_bone[*i] && !used.contains(i)).collect();
        let center = if kind == "biped" || lo > hi { Vec3::new(0.0, lo + height * 0.48 - at(hips).y, 0.0) } else { (min + max) * 0.5 - at(hips) };
        let size = if kind == "biped" { height } else { (max - min).max_element().max(height) };
        Ok(Rig { center, size, kind, hip_height: at(hips).y - lo, height, roles, legs, forward, loose })
    }
}

fn facing(m: &Model, roles: &BTreeMap<String, usize>, at: &dyn Fn(usize) -> Vec3) -> Vec3 {
    let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize_or_zero();
    // Left to right across the body gives the axis, the toes only choose nothing: up x left is forward.
    for (l, r) in [("thigh.l", "thigh.r"), ("arm.l", "arm.r"), ("clavicle.l", "clavicle.r")] {
        if let (Some(&l), Some(&r)) = (roles.get(l), roles.get(r)) {
            let left = flat(at(l) - at(r));
            if left != Vec3::ZERO { return left.cross(Vec3::Y).normalize(); }
        }
    }
    if let (Some(&f), Some(&t)) = (roles.get("foot.l"), roles.get("toe.l")) { let v = flat(at(t) - at(f)); if v != Vec3::ZERO { return v; } }
    if let (Some(&h), Some(&t)) = (roles.get("hips"), roles.get("head")) { let v = flat(at(t) - at(h)); if v != Vec3::ZERO { return v; } }
    let _ = m;
    Vec3::Z
}

/// Understands the usual naming schemes: Unity, Mixamo, Unreal, Blender, VRM, Biped.
pub fn by_name(name: &str) -> Option<String> {
    let base = name.rsplit([':', '|']).next().unwrap_or(name);
    let mut spaced = String::new();
    let mut prev = ' ';
    for c in base.chars() {
        if c.is_uppercase() && prev.is_lowercase() || c.is_ascii_digit() && prev.is_alphabetic() { spaced.push(' '); }
        spaced.push(if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' });
        prev = c;
    }
    let words: Vec<&str> = spaced.split_whitespace().filter(|w| !matches!(*w, "j" | "bip" | "bip01" | "bone" | "mixamorig" | "def" | "c" | "jnt" | "joint")).collect();
    let mut side = None;
    let mut rest = String::new();
    let mut num = None;
    for w in &words {
        match *w {
            "left" | "l" => side = Some('l'),
            "right" | "r" => side = Some('r'),
            w if w.chars().all(|c| c.is_ascii_digit()) => num = w.parse::<u32>().ok(),
            w => rest.push_str(w),
        }
    }
    let with = |r: &str| side.map(|s| format!("{r}.{s}"));
    if rest.contains("twist") || rest.contains("roll") || rest.ends_with("end") || rest.contains("ik") { return None; }
    for (keys, finger) in [(&["thumb"][..], "thumb"), (&["index"], "index"), (&["middle"], "middle"), (&["ring"], "ring"), (&["little", "pinky"], "little")] {
        if keys.iter().any(|k| rest.contains(k)) {
            let part = if rest.contains("proximal") { 1 } else if rest.contains("intermediate") { 2 } else if rest.contains("distal") { 3 } else { num? };
            return side.map(|s| format!("{finger}{part}.{s}"));
        }
    }
    match rest.as_str() {
        "hips" | "hip" | "pelvis" | "root pelvis" => Some("hips".into()),
        "spine" | "stomach" | "abdomen" => Some(match num { None | Some(0) | Some(1) => "spine", Some(2) => "chest", _ => "upperchest" }.into()),
        "chest" => Some("chest".into()),
        "upperchest" => Some("upperchest".into()),
        "neck" => Some(if num.unwrap_or(1) > 1 { return None } else { "neck".into() }),
        "head" => Some("head".into()),
        "jaw" => Some("jaw".into()),
        "eye" => with("eye"),
        "shoulder" | "clavicle" | "collar" => with("clavicle"),
        "upperarm" | "arm" => with("arm"),
        "lowerarm" | "forearm" => with("forearm"),
        "hand" | "wrist" => with("hand"),
        "upperleg" | "upleg" | "thigh" => with("thigh"),
        "lowerleg" | "leg" | "calf" | "shin" => with("shin"),
        "foot" | "ankle" => with("foot"),
        "toes" | "toe" | "toebase" | "ball" => with("toe"),
        _ => None,
    }
}

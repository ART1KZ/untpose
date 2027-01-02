//! Every part of a body in a colour of its own. A dark leg under a dark skirt looks like a fold, and a hole in white cloth over white skin like nothing.
use super::*;

/// What a part is painted with, in linear light. Legs stand out of everything, left and right apart.
fn colour(p: &Part) -> [f32; 3] {
    let left = p.name.contains("left");
    match p.kind {
        Kind::Cloth => [0.05, 0.16, 0.8],
        Kind::Hair => [0.12, 0.05, 0.02],
        Kind::Prop => [0.5, 0.4, 0.05],
        Kind::Solid if p.carried => [0.5, 0.4, 0.05],
        Kind::Solid if ["thigh", "shin", "foot"].iter().any(|x| p.name.ends_with(x)) => {
            if left {
                [1.0, 0.3, 0.0]
            } else {
                [0.85, 0.01, 0.03]
            }
        }
        Kind::Solid if ["arm", "hand"].iter().any(|x| p.name.ends_with(x)) => {
            if left {
                [0.1, 0.6, 0.1]
            } else {
                [0.0, 0.35, 0.3]
            }
        }
        Kind::Solid => [0.55, 0.55, 0.55],
    }
}

impl Body {
    /// Puts the model into these colours.
    pub fn paint(&self, m: &mut Model) {
        for (k, mesh) in m.meshes.iter_mut().enumerate() {
            let mut of: std::collections::HashMap<[u32; 3], [f32; 3]> = Default::default();
            // A triangle between two parts belongs to both; what hangs there is asked last, so that its edge is cloth.
            let mut parts: Vec<&Part> = self.parts.iter().collect();
            parts.sort_by_key(|p| p.kind == Kind::Cloth);
            for p in parts {
                of.extend(p.tris.iter().filter(|t| t.0 as usize == k).map(|t| (t.1, colour(p))));
            }
            mesh.paint = mesh.tris.iter().map(|t| of.get(t).copied().unwrap_or([0.55; 3])).collect();
        }
    }
}

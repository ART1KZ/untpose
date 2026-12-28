//! A closed surface: whether a point is inside it, how deep, what goes through it and what can be seen of it.
use super::*;

/// Whether enough of the sky in front of a spot on the skin is free for a camera to see it.
pub fn seen_from_outside(from: Vec3, out: Vec3, all: &[Balls], unit: f32) -> bool {
    let far = 0.35 * unit;
    let (u, v) = out.any_orthonormal_pair();
    let ways = (0..24).map(|i| {
        let h = 0.12 + 0.88 * (i as f32 + 0.5) / 24.0;
        let a = i as f32 * 2.399_963;
        let r = (1.0 - h * h).sqrt();
        out * h + (u * a.cos() + v * a.sin()) * r
    });
    let free = ways.filter(|w| !all.iter().any(|b| b.stops(from, *w, far))).count();
    free * 6 >= 24
}

/// On which side of each other two lines pass, how far apart, and whether they really cross each other's length.
pub fn side(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> (f32, f32, bool) {
    let (u, v, w) = (a.1 - a.0, b.1 - b.0, a.0 - b.0);
    let n = u.cross(v);
    let l = n.length_squared();
    if l < 1e-10 {
        return (0.0, f32::MAX, false);
    }
    let s = w.cross(v).dot(n) / -l;
    let t = w.cross(u).dot(n) / -l;
    let gap = w.dot(n) / l.sqrt();
    (gap, gap.abs(), (0.02..=0.98).contains(&s) && (0.02..=0.98).contains(&t))
}

pub fn pierce(a: Vec3, b: Vec3, [p, q, r]: [Vec3; 3]) -> Option<Vec3> {
    let d = b - a;
    let (e, f) = (q - p, r - p);
    let h = d.cross(f);
    let k = e.dot(h);
    if k.abs() < 1e-12 {
        return None;
    }
    let s = (a - p) / k;
    let u = s.dot(h);
    let x = s.cross(e);
    let v = d.dot(x);
    let t = f.dot(x);
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&t)).then(|| a + d * t)
}

/// The plane of a triangle: its normal, how long that is, and what counts as beside the plane.
pub struct Flat {
    pub n: Vec3,
    pub long: f32,
    pub slack: f32,
}

impl Flat {
    pub fn of(t: &[Vec3; 3], slack: f32) -> Flat {
        let (a, b) = (t[1] - t[0], t[2] - t[0]);
        let n = a.cross(b);
        let long = n.length();
        // A sliver has no plane worth the name.
        Flat {
            n,
            long,
            slack: if long > 1e-3 * (a.length_squared() + b.length_squared()) { slack * long } else { f32::INFINITY },
        }
    }

    /// Whether all of the other triangle is on one side.
    pub fn apart(&self, t: &[Vec3; 3], o: &[Vec3; 3]) -> bool {
        let [a, b, c] = o.map(|v| self.n.dot(v - t[0]));
        a.min(b).min(c) > self.slack || a.max(b).max(c) < -self.slack
    }
}

/// One place where skin goes through cloth: where, the way out of the skin, and the two triangles.
pub struct Cut {
    pub at: Vec3,
    pub out: Vec3,
    pub cloth: usize,
    pub skin: usize,
}

/// Triangles, and balls around every eight and every sixty-four of them.
pub struct Balls {
    pub tris: Vec<[Vec3; 3]>,
    pub small: Vec<(Vec3, f32)>,
    pub big: Vec<(Vec3, f32)>,
}

impl Balls {
    /// Whether a look from `from` along `way` meets a triangle within `far`.
    pub fn stops(&self, from: Vec3, way: Vec3, far: f32) -> bool {
        let meets = |b: &(Vec3, f32)| {
            let d = b.0 - from;
            (d - way * d.dot(way).clamp(0.0, far)).length_squared() <= b.1 * b.1
        };
        let to = from + way * far;
        self.big.iter().enumerate().filter(|x| meets(x.1)).any(|(i, _)| {
            self.small
                .iter()
                .enumerate()
                .skip(i * 8)
                .take(8)
                .filter(|x| meets(x.1))
                .any(|(j, _)| self.tris.iter().skip(j * 8).take(8).any(|t| pierce(from, to, *t).is_some()))
        })
    }
}

/// A closed or nearly closed surface that can say whether a point is inside it.
pub struct Solid {
    pub tris: Vec<[Vec3; 3]>,
    pub min: Vec3,
    pub max: Vec3,
    pub tree: Vec<Vec<Group>>,
    pub leaves: Vec<Leaf>,
}

/// Eight triangles, coordinate by coordinate: x, y and z of the first corners, of the second, of the third.
pub type Leaf = [[f32; LEAF]; 9];

/// Middle, radius, area seen as one arrow, and the triangles.
pub type Group = (Vec3, f32, Vec3, std::ops::Range<usize>);
pub const LEAF: usize = 8;
pub const FAN: usize = 4;

/// Puts neighbours in space next to each other. Once in the rest pose is enough: a part keeps its shape.
pub fn sort(tris: &mut [(u32, [u32; 3])], s: &[Vec<Vec3>]) {
    let mid = |t: &(u32, [u32; 3])| t.1.iter().map(|i| s[t.0 as usize][*i as usize]).sum::<Vec3>() / 3.0;
    let (min, max) = tris.iter().fold((Vec3::MAX, Vec3::MIN), |x, t| {
        let v = mid(t);
        (x.0.min(v), x.1.max(v))
    });
    let size = (max - min).max_element().max(1e-6);
    tris.sort_by_cached_key(|t| {
        let c = (mid(t) - min) / size * 31.99;
        let (x, y, z) = (c.x as u32, c.y as u32, c.z as u32);
        (0..5).fold(0, |k, b| k | (x >> b & 1) << (3 * b) | (y >> b & 1) << (3 * b + 1) | (z >> b & 1) << (3 * b + 2))
    });
}

impl Solid {
    pub fn of(p: &Part, s: &[Vec<Vec3>]) -> Solid {
        Solid::from(p.tris.iter().map(|(m, t)| t.map(|i| s[*m as usize][i as usize])).collect())
    }

    pub fn from(tris: Vec<[Vec3; 3]>) -> Solid {
        let (min, max) = tris.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |x, v| (x.0.min(*v), x.1.max(*v)));
        // Neighbours in space sit together (see `sort`), so a far bunch of them can answer as one: a tree of bunches.
        let sum = |r: std::ops::Range<usize>| {
            let (mut area, mut c, mut sum) = (Vec3::ZERO, Vec3::ZERO, 0.0);
            for t in &tris[r.clone()] {
                let n = (t[1] - t[0]).cross(t[2] - t[0]) * 0.5;
                let l = n.length();
                area += n;
                c += (t[0] + t[1] + t[2]) / 3.0 * l;
                sum += l;
            }
            let c = if sum > 0.0 { c / sum } else { tris[r.start][0] };
            let rad = tris[r.clone()].iter().flatten().map(|v| v.distance_squared(c)).fold(0.0, f32::max).sqrt();
            (c, rad, area, r)
        };
        let mut tree = Vec::new();
        let mut size = LEAF;
        while !tris.is_empty() {
            let level: Vec<Group> = (0..tris.len()).step_by(size).map(|a| sum(a..(a + size).min(tris.len()))).collect();
            let done = level.len() <= FAN;
            tree.push(level);
            if done {
                break;
            }
            size *= FAN;
        }
        // Where fewer are left, a triangle without size fills the place.
        let leaves = tris
            .chunks(LEAF)
            .map(|t| std::array::from_fn(|k| std::array::from_fn(|i| t.get(i).map_or(t[0][0], |t| t[k / 3])[k % 3])))
            .collect();
        Solid { tris, min, max, tree, leaves }
    }

    /// The bunches one level below bunch `i` of level `l`.
    pub fn below(&self, l: usize, i: usize) -> std::ops::Range<usize> {
        i * FAN..(i * FAN + FAN).min(self.tree[l - 1].len())
    }

    /// The surface together with the bone every triangle moves with.
    pub fn owned(m: &Model, p: &Part, s: &[Vec<Vec3>]) -> (Solid, Vec<usize>) {
        let solid = Solid::of(p, s);
        let owner = p
            .tris
            .iter()
            .map(|(k, t)| {
                let mesh = &m.meshes[*k as usize];
                let b = t.map(|i| mesh.bone_at(i as usize));
                b.iter()
                    .copied()
                    .find(|x| p.bones.contains(x) && b.iter().filter(|y| *y == x).count() > 1)
                    .or_else(|| b.iter().copied().find(|x| p.bones.contains(x)))
                    .unwrap_or(b[0])
            })
            .collect();
        (solid, owner)
    }

    pub fn triangles(&self) -> &[[Vec3; 3]] {
        &self.tris
    }

    /// Which triangles are the outside of everything: skin under a shirt is not.
    pub fn outer(&self, step: f32) -> Vec<bool> {
        self.tris
            .par_iter()
            .map(|t| {
                let c = (t[0] + t[1] + t[2]) / 3.0;
                let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero() * step;
                self.holds(c + n) != self.holds(c - n)
            })
            .collect()
    }

    /// Only some of the triangles, in the same order.
    pub fn some(&self, keep: impl Fn(usize) -> bool) -> Solid {
        Solid::from(self.tris.iter().enumerate().filter(|(i, _)| keep(*i)).map(|x| *x.1).collect())
    }

    /// Whether anything of this surface is nearer than `d`.
    pub fn nearer(&self, p: Vec3, d: f32) -> bool {
        self.search(p, d, true).0 < d
    }

    /// Distance to the surface and the nearest point on it.
    pub fn nearest(&self, p: Vec3) -> (f32, Vec3) {
        self.search(p, f32::MAX, false)
    }

    pub fn search(&self, p: Vec3, most: f32, any: bool) -> (f32, Vec3) {
        let mut best = (most, p);
        let Some(top) = self.tree.len().checked_sub(1) else { return best };
        // The most promising bunch is opened first, so most of the others never are.
        let mut todo = [(0.0f32, 0u8, 0u32); 64];
        let mut n = 0;
        let bound = |l: usize, i: usize| {
            let g = &self.tree[l][i];
            g.0.distance(p) - g.1
        };
        let push = |todo: &mut [(f32, u8, u32); 64], n: &mut usize, l: usize, r: std::ops::Range<usize>| {
            let from = *n;
            for i in r {
                let d = bound(l, i);
                if *n < 64 {
                    todo[*n] = (d, l as u8, i as u32);
                    *n += 1;
                }
            }
            todo[from..*n].sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        };
        push(&mut todo, &mut n, top, 0..self.tree[top].len());
        while n > 0 {
            n -= 1;
            let (d, l, i) = todo[n];
            if d > best.0 {
                continue;
            }
            if l > 0 {
                push(&mut todo, &mut n, l as usize - 1, self.below(l as usize, i as usize));
                continue;
            }
            for t in &self.tris[self.tree[0][i as usize].3.clone()] {
                let q = closest(p, *t);
                let d = q.distance(p);
                if d < best.0 {
                    best = (d, q);
                }
            }
            if any && best.0 < most {
                break;
            }
        }
        best
    }

    pub fn near(&self, p: Vec3) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }

    /// How many times the surface wraps around the point. Holes at wrists and necks only blur the answer.
    pub fn holds(&self, p: Vec3) -> bool {
        self.near(p) && self.wraps(p) > 0.5
    }

    /// One deep inside of a closed surface, zero outside.
    pub fn wraps(&self, p: Vec3) -> f32 {
        let mut sum = 0.0f32;
        let Some(top) = self.tree.len().checked_sub(1) else { return 0.0 };
        let mut todo = [(0u8, 0u32); 64];
        let mut n = 0;
        for i in 0..self.tree[top].len() {
            todo[n] = (top as u8, i as u32);
            n += 1;
        }
        while n > 0 {
            n -= 1;
            let (l, i) = (todo[n].0 as usize, todo[n].1 as usize);
            let (c, rad, area, _) = &self.tree[l][i];
            let d = *c - p;
            let l2 = d.length_squared();
            if l2 > rad * rad * 4.0 {
                sum += area.dot(d) / (l2 * l2.sqrt());
                continue;
            }
            if l > 0 {
                for k in self.below(l, i) {
                    if n < 64 {
                        todo[n] = (l as u8 - 1, k as u32);
                        n += 1;
                    }
                }
                continue;
            }
            sum += 2.0 * seen(&self.leaves[i], p);
        }
        sum.abs() / (2.0 * std::f32::consts::TAU)
    }

    pub fn depth(&self, p: Vec3) -> f32 {
        self.nearest(p).0
    }
}

/// Half of the sky that eight triangles cover together, seen from `p`: the same few steps for all of them, side by side.
pub fn seen(t: &Leaf, p: Vec3) -> f32 {
    let mut out = [0.0f32; LEAF];
    for i in 0..LEAF {
        let (ax, ay, az) = (t[0][i] - p.x, t[1][i] - p.y, t[2][i] - p.z);
        let (bx, by, bz) = (t[3][i] - p.x, t[4][i] - p.y, t[5][i] - p.z);
        let (cx, cy, cz) = (t[6][i] - p.x, t[7][i] - p.y, t[8][i] - p.z);
        let (a, b, c) = (
            (ax * ax + ay * ay + az * az).sqrt(),
            (bx * bx + by * by + bz * bz).sqrt(),
            (cx * cx + cy * cy + cz * cz).sqrt(),
        );
        let up = ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx);
        let on = a * b * c
            + (ax * bx + ay * by + az * bz) * c
            + (bx * cx + by * cy + bz * cz) * a
            + (cx * ax + cy * ay + cz * az) * b;
        out[i] = angle(up, on);
    }
    out.iter().sum()
}

/// `atan2` to six digits without a branch (Abramowitz and Stegun, 4.4.49).
#[inline(always)]
pub fn angle(y: f32, x: f32) -> f32 {
    let (u, v) = (x.abs(), y.abs());
    let (low, high) = (if u < v { u } else { v }, if u < v { v } else { u });
    let a = low / (high + f32::MIN_POSITIVE);
    let s = a * a;
    let r = a
        * (1.0
            + s * (-0.333_331_45
                + s * (0.199_935_5
                    + s * (-0.142_089
                        + s * (0.106_562_64
                            + s * (-0.075_289_64
                                + s * (0.042_909_613 + s * (-0.016_165_737 + s * 0.002_866_225_7))))))));
    let r = if u < v { std::f32::consts::FRAC_PI_2 - r } else { r };
    let r = if x < 0.0 { std::f32::consts::PI - r } else { r };
    if y < 0.0 { -r } else { r }
}

pub fn closest(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let k = 1.0 / (va + vb + vc);
    a + ab * (vb * k) + ac * (vc * k)
}

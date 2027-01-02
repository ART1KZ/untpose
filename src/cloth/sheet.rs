//! A skirt as the sheet it is. The bones of a file are far too few to go around a thigh, six strips for a whole dress, so the cloth is worked
//! out as a fine net that lies where the drawn cloth lies: it hangs from the waist, does not stretch downwards, opens and closes around the
//! body like pleats, lies on skin, floor and furniture with friction. Afterwards the bones are laid into that net so that the skin they carry
//! comes as close to it as such bones can, and what of it is then still in the body goes out. (Position based dynamics in small steps:
//! Müller 2007, Macklin 2019; bones fitted to a surface: Le and Deng 2012.)
use super::*;
use glam::Mat3;

/// How far apart the knots of the net are drawn.
const MESH: f32 = 0.03;
/// So often in a step all threads are asked again.
const ROUNDS: usize = 2;
/// How much of its speed cloth keeps from step to step, and how much of the way of the pelvis it goes along by itself.
const KEEP: f32 = 0.98;
const ALONG: f32 = 0.9;
/// How firmly it goes back to the drawn shape, seen from the waist and seen from the knot above.
const DRAWN: f32 = 0.012;
const STIFF: f32 = 0.03;
/// How far it opens and closes around the body.
const OPEN: f32 = 1.3;
const SHUT: f32 = 0.4;
/// How far it may disappear in a belly that is pressed against a thigh.
const SINK: f32 = 0.03;
/// How well cloth holds on skin and on the floor.
const GRIP: f32 = 0.3;
/// How fast a knot flies at most, in metres a second, and how much of a pull towards the drawn shape must not become speed.
const FAST: f32 = 12.0;
const CALM: f32 = 0.95;
/// So many steps a knot remembers from which side it came to a bone it no longer touches.
const LONG: usize = 24;
/// So far out of the body it goes in one step at most. A foot that kicks is faster than cloth falls.
const OUT: f32 = 0.1;
/// How far the beginning of a strip may leave its place at the waist.
const WAIST: f32 = 0.08;
/// How much more a spot counts that has to go out, when the bones are laid, and how far the net goes out for it at most.
const HEAVY: f32 = 8.0;
const LIFT: f32 = 0.16;
/// How often the bones are laid, looked at and laid again.
const TURNS: usize = 10;
/// Frames in which the body goes from its drawn pose into the first one, and frames in which the cloth then comes to rest. Who puts a skirt on
/// somebody who sits already has it in the seat.
pub(super) const DRESSING: usize = 24;
pub(super) const RESTING: usize = 10;

/// A place in the net: its four knots, how much of each, and where it is seen from each of them.
struct Place([(usize, f32, Vec3); 4]);
struct Thread {
    a: usize,
    b: usize,
    long: f32,
    most: f32,
    least: f32,
    firm: f32,
}
struct Piece<'a> {
    s: &'a Spot,
    at: Place,
    /// How much of it the strips carry.
    loose: f32,
}
/// A bone of a strip: the skin it carries, its beginning and its middle in the net, and how it is turned at rest.
struct Bone {
    strip: usize,
    id: usize,
    level: usize,
    skin: Vec<(usize, f32, Vec3)>,
    begin: Place,
    middle: Place,
    rest: Quat,
    tip: Vec3,
}

/// From which side a knot came to a bone, seen from that bone, and how many steps ago it last lay there.
#[derive(Clone)]
struct Side {
    bone: usize,
    out: Vec3,
    ago: usize,
}

/// The net at rest, row after row down from the waist, every row once around the body.
struct Net {
    wide: usize,
    high: usize,
    x: Vec<Vec3>,
    face: Vec<Mat3>,
    mid: Vec3,
    /// Where every column begins and ends.
    span: Vec<(f32, f32)>,
}

pub(super) struct Sheet<'a> {
    w: &'a Wear<'a>,
    g: &'a [usize],
    net: Net,
    free: Vec<Spot>,
    threads: Vec<Thread>,
    down: Vec<f32>,
    pieces: Vec<Piece<'a>>,
    bones: Vec<Bone>,
    /// Every spot a strip carries, and how much of it.
    whole: Vec<Vec<(usize, f32)>>,
    legs: u128,
    outside: u128,
    /// The bones of the legs, and the lines from joint to joint that go through them, in the space of the bone.
    shanks: Vec<usize>,
    lines: Vec<(usize, Vec3, Vec3)>,
    /// The cloth between the knots, two triangles to a cell; over a gap in the drawn cloth there is none.
    cells: Vec<[usize; 3]>,
}

/// Where the knots are in every frame; how the bones lay there last and how far the net was moved out of the body for that; and how much
/// further than it was drawn every spot has to stay away from the skin: the fields are stiff pieces of a leg, real skin folds.
#[derive(Default)]
pub(super) struct Path {
    pub(super) at: Vec<Vec<Vec3>>,
    lies: Vec<Laid>,
    more: Vec<Vec<f32>>,
}

#[derive(Clone, Default)]
struct Laid {
    bones: Vec<(Vec3, Quat)>,
    lift: Vec<Vec3>,
}

impl Net {
    fn of(w: &Wear, g: &[usize], spots: &[&Spot]) -> Net {
        const ALL: f32 = std::f32::consts::TAU;
        let tops: Vec<Vec3> = g.iter().map(|i| w.ch[*i].rest[0]).collect();
        let mid = tops.iter().sum::<Vec3>() / tops.len() as f32;
        let polar = |x: Vec3| {
            let d = x - mid;
            (d.x.atan2(d.z).rem_euclid(ALL), d.x.hypot(d.z), x.y)
        };
        let all: Vec<(f32, f32, f32)> = spots.iter().map(|s| polar(s.x)).collect();
        let apart = |a: f32, b: f32| {
            let d = (a - b).rem_euclid(ALL);
            d.min(ALL - d)
        };
        let low = all.iter().map(|x| x.2).fold(f32::MAX, f32::min);
        let hem = {
            let l: Vec<f32> = all.iter().filter(|x| x.2 < low + (mid.y - low) * 0.3).map(|x| x.1).collect();
            l.iter().sum::<f32>() / l.len().max(1) as f32
        };
        let step = MESH * w.unit;
        let wide = ((ALL * hem / step) as usize).clamp(24, 44);
        let mut span: Vec<(f32, f32)> = (0..wide)
            .map(|c| {
                let t = c as f32 * ALL / wide as f32;
                // The waist runs from strip to strip, the hem is what is lowest here.
                let (sum, by) = tops
                    .iter()
                    .map(|x| {
                        let k = (-(apart(polar(*x).0, t) / 0.35).powi(2)).exp() + 1e-6;
                        (k * x.y, k)
                    })
                    .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
                (
                    sum / by,
                    all.iter()
                        .filter(|x| apart(x.0, t) < 0.75 * ALL / wide as f32)
                        .map(|x| x.2)
                        .fold(f32::MAX, f32::min),
                )
            })
            .collect();
        let some = span.iter().filter(|x| x.1 < f32::MAX).map(|x| x.1).sum::<f32>()
            / span.iter().filter(|x| x.1 < f32::MAX).count().max(1) as f32;
        for s in &mut span {
            if s.1 == f32::MAX {
                s.1 = some;
            }
            s.1 = s.1.min(s.0 - 2.0 * step);
        }
        let long = span.iter().map(|x| x.0 - x.1).fold(0.0, f32::max);
        let high = ((long / step) as usize + 1).clamp(5, 16);
        let x = (0..wide * high)
            .map(|n| {
                let (c, r) = (n % wide, n / wide);
                let (t, y) =
                    (c as f32 * ALL / wide as f32, span[c].0 + (span[c].1 - span[c].0) * r as f32 / (high - 1) as f32);
                // The drawn cloth around this place: folds and linings on both sides of the net.
                let far = |x: &(f32, f32, f32)| (apart(x.0, t) * x.1).hypot(x.2 - y) / (0.6 * step);
                let near = all.iter().map(far).fold(f32::MAX, f32::min);
                let (sum, by) = all.iter().fold((0.0, 0.0), |a, x| {
                    let d = far(x);
                    let k = (near * near - d * d).exp();
                    (a.0 + k * x.1, a.1 + k)
                });
                mid.with_y(y) + Vec3::new(t.sin(), 0.0, t.cos()) * (sum / by)
            })
            .collect();
        let mut net = Net { wide, high, x, face: Vec::new(), mid, span };
        net.face = net.faces(&net.x, Mat3::IDENTITY);
        net
    }

    fn knot(&self, c: usize, r: usize) -> usize {
        r * self.wide + c % self.wide
    }

    /// How the net lies at every knot: the way down, the way around and the way out. At the waist it is held as it was drawn.
    fn faces(&self, x: &[Vec3], held: Mat3) -> Vec<Mat3> {
        (0..x.len())
            .map(|n| {
                let (c, r) = (n % self.wide, n / self.wide);
                if r == 0 && !self.face.is_empty() {
                    return held * self.face[n];
                }
                let down = (x[self.knot(c, (r + 1).min(self.high - 1))] - x[self.knot(c, r.saturating_sub(1))])
                    .normalize_or(Vec3::NEG_Y);
                let out = down
                    .cross(x[self.knot(c + 1, r)] - x[self.knot(c + self.wide - 1, r)])
                    .normalize_or(down.any_orthonormal_vector());
                Mat3::from_cols(down, out.cross(down), out)
            })
            .collect()
    }

    /// What every knot has is shared with those around it. The waist has nothing.
    fn even(&self, v: &[Vec3]) -> Vec<Vec3> {
        (0..v.len())
            .map(|n| {
                let (c, r) = (n % self.wide, n / self.wide);
                if r == 0 {
                    return v[n] * 0.5;
                }
                let (up, down) = (v[n - self.wide], v[if r + 1 < self.high { n + self.wide } else { n }]);
                v[n] * 0.4 + (up + down + v[self.knot(c + 1, r)] + v[self.knot(c + self.wide - 1, r)]) * 0.15
            })
            .collect()
    }

    /// Where in the net a point of the drawn cloth is.
    fn place(&self, x: Vec3) -> Place {
        let d = x - self.mid;
        let u = d.x.atan2(d.z).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * self.wide as f32;
        let (c, s) = (u as usize % self.wide, u.fract());
        let (a, b) = (self.span[c], self.span[(c + 1) % self.wide]);
        let (top, hem) = (a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s);
        let v = ((top - x.y) / (top - hem) * (self.high - 1) as f32).clamp(0.0, (self.high - 1) as f32 - 1e-3);
        let (r, t) = (v as usize, v.fract());
        let four = [
            (self.knot(c, r), (1.0 - s) * (1.0 - t)),
            (self.knot(c + 1, r), s * (1.0 - t)),
            (self.knot(c, r + 1), (1.0 - s) * t),
            (self.knot(c + 1, r + 1), s * t),
        ];
        let on: Vec3 = four.iter().map(|(k, w)| self.x[*k] * *w).sum();
        Place(four.map(|(k, w)| (k, w, self.face[k].transpose() * (x - on))))
    }
}

impl Place {
    fn at(&self, x: &[Vec3], face: &[Mat3]) -> Vec3 {
        self.0.iter().map(|(k, w, off)| (x[*k] + face[*k] * *off) * *w).sum()
    }
    /// How the net is turned there against its rest.
    fn turned(&self, rest: &[Mat3], face: &[Mat3]) -> Mat3 {
        self.0.iter().map(|(k, w, _)| face[*k] * rest[*k].transpose() * *w).fold(Mat3::ZERO, |a, b| a + b)
    }
}

/// Whether the way from one point to another goes through a triangle (Möller and Trumbore 1997).
fn crosses(from: Vec3, to: Vec3, [a, b, c]: [Vec3; 3]) -> bool {
    let (way, u, v) = (to - from, b - a, c - a);
    let h = way.cross(v);
    let flat = u.dot(h);
    if flat.abs() < 1e-12 {
        return false;
    }
    let s = from - a;
    let q = s.cross(u);
    let (x, y, far) = (s.dot(h) / flat, way.dot(q) / flat, v.dot(q) / flat);
    x >= 0.0 && y >= 0.0 && x + y <= 1.0 && (0.0..=1.0).contains(&far)
}

/// The turn that comes closest to a matrix, from a turn that is close already (Müller 2016).
fn nearest(a: &Mat3, mut q: Quat) -> Quat {
    for _ in 0..12 {
        let r = Mat3::from_quat(q);
        let by = (r.x_axis.cross(a.x_axis) + r.y_axis.cross(a.y_axis) + r.z_axis.cross(a.z_axis))
            / ((r.x_axis.dot(a.x_axis) + r.y_axis.dot(a.y_axis) + r.z_axis.dot(a.z_axis)).abs() + 1e-12);
        if by.length_squared() < 1e-10 {
            break;
        }
        q = (Quat::from_scaled_axis(by.clamp_length_max(1.0)) * q).normalize();
    }
    q
}

/// The frame before or after this one; in a loop the last one comes before the first.
fn beside(f: usize, by: isize, n: usize, looped: bool) -> usize {
    if looped {
        (f as isize + by).rem_euclid(n as isize) as usize
    } else {
        (f as isize + by).clamp(0, n as isize - 1) as usize
    }
}

/// What does not change while the bones are laid: where the net has every spot of the drawn cloth and which way is out there, what other bones
/// give to it, where the bones should begin and how they should be turned.
struct Still {
    aim: Vec<Vec3>,
    out: Vec<Vec3>,
    held: Vec<Vec3>,
    begin: Vec<Vec3>,
    turned: Vec<Mat3>,
}

impl<'a> Sheet<'a> {
    pub(super) fn of(w: &'a Wear<'a>, g: &'a [usize]) -> Sheet<'a> {
        let mine: Vec<&Spot> = w.spots.iter().filter(|s| s.chain.iter().any(|x| g.contains(&x.0))).collect();
        let net = Net::of(w, g, &mine);
        let placed = w.fields.place(&w.rest_w);
        let free = net
            .x
            .iter()
            .map(|x| Spot {
                x: *x,
                chain: Vec::new(),
                other: Vec::new(),
                rest: drawn(&placed, *x, w.fields.shells, w.unit),
                beside: placed.beside(*x, AIR * w.unit),
            })
            .collect();
        // A coat is open in front: over a gap in the drawn cloth nothing holds its sides together. Cloth that the file ties to a thigh is no gap: taken for
        // one, it let the legs out through both sides of the skirt.
        let bare = |a: usize, b: usize| {
            let x = (net.x[a] + net.x[b]) * 0.5;
            !mine.iter().any(|s| {
                s.x.distance_squared(x) < (1.3 * MESH * w.unit).powi(2).max(net.x[a].distance_squared(net.x[b]))
            })
        };
        let mut threads = Vec::new();
        for r in 0..net.high {
            for c in 0..net.wide {
                let a = net.knot(c, r);
                let mut tie = |c: usize, r: usize, most: f32, least: f32, firm: f32, over: bool| {
                    if r < net.high {
                        let b = net.knot(c, r);
                        let long = net.x[a].distance(net.x[b]);
                        if r + a / net.wide > 0 && !(over && bare(a, b)) {
                            threads.push(Thread { a, b, long, most: long * most, least: long * least, firm });
                        }
                    }
                };
                tie(c, r + 1, 1.0, 0.97, 1.0, false);
                tie(c + 1, r, OPEN, SHUT, 0.04, true);
                tie(c + 1, r + 1, OPEN, SHUT, 0.02, true);
                tie(c + net.wide - 1, r + 1, OPEN, SHUT, 0.02, true);
                tie(c, r + 2, 1.0, 0.98, 0.02, false);
                tie(c, r + 4, 1.0, 0.94, 0.02, false);
                tie(c + 2, r, OPEN, SHUT, 0.04, true);
            }
        }
        // The rows are asked from the waist down, so that what holds the cloth reaches the hem at once.
        let down = (0..net.x.len())
            .map(|n| (1..=n / net.wide).map(|r| net.x[net.knot(n, r)].distance(net.x[net.knot(n, r - 1)])).sum())
            .collect();
        let pieces: Vec<Piece> = mine
            .iter()
            .map(|s| Piece {
                s,
                at: net.place(s.x),
                loose: s.chain.iter().filter(|x| g.contains(&x.0)).map(|x| x.2).sum(),
            })
            .collect();
        let bones = g
            .iter()
            .enumerate()
            .flat_map(|(strip, i)| {
                let (h, net, pieces) = (&w.ch[*i], &net, &pieces);
                h.bones.iter().enumerate().map(move |(k, id)| Bone {
                    strip,
                    id: *id,
                    level: k,
                    rest: w.rest_w.rot(*id),
                    tip: w.tip(h, k),
                    skin: pieces
                        .iter()
                        .enumerate()
                        .filter_map(|(n, p)| {
                            p.s.chain.iter().find(|x| x.0 == *i && x.1 == k && x.2 > 0.01).map(|x| (n, x.2, x.3))
                        })
                        .collect(),
                    begin: net.place(h.rest[k]),
                    middle: net.place(h.rest[k].lerp(h.rest[k + 1], 0.5)),
                })
            })
            .collect();
        let whole = g
            .iter()
            .map(|i| {
                pieces
                    .iter()
                    .enumerate()
                    .map(|(n, p)| (n, p.s.chain.iter().filter(|x| x.0 == *i).map(|x| x.2).sum::<f32>()))
                    .filter(|x| x.1 > 0.01)
                    .collect()
            })
            .collect();
        let first = &w.ch[g[0]];
        let shanks = w.fields.carriers(first.legs);
        // They begin in the middle of the waist: cloth that slid around the joint of the hip had the whole leg outside.
        let lines = shanks
            .iter()
            .filter_map(|end| {
                let up = |b: &usize| w.m.nodes[*b].parent;
                let above = std::iter::successors(up(end), up).find(|b| shanks.contains(b));
                let (from, a) = above.map_or((first.hold, net.mid), |b| (b, w.rest_w.at(b)));
                Some((from, placed.inside(from, a)?, placed.inside(from, w.rest_w.at(*end))?))
            })
            .collect();
        let cells = (0..(net.high - 1) * net.wide)
            .map(|n| [n, net.knot(n + 1, n / net.wide), n + net.wide, net.knot(n + 1, n / net.wide + 1)])
            .filter(|[a, _, _, d]| !bare(*a, *d))
            .flat_map(|[a, b, c, d]| [[a, c, b], [b, c, d]])
            .collect();
        Sheet {
            w,
            g,
            net,
            free,
            threads,
            down,
            pieces,
            bones,
            whole,
            legs: first.legs,
            outside: first.outside,
            shanks,
            lines,
            cells,
        }
    }

    /// What still shows through is asked to go further, right there and a little before and after.
    pub(super) fn ask(&self, path: &mut Path, pokes: &[Vec<Poke>]) {
        let unit = self.w.unit;
        path.more.resize(pokes.len(), vec![0.0; self.pieces.len()]);
        let mut wish = vec![vec![0.0f32; self.pieces.len()]; pokes.len()];
        for (f, l) in pokes.iter().enumerate() {
            for (mesh, t, far) in l {
                let mid = t.iter().map(|i| self.w.shape[*mesh as usize][*i as usize]).sum::<Vec3>() / 3.0;
                let by = (far + 0.003 * unit).min(0.01 * unit);
                for (n, p) in self.pieces.iter().enumerate() {
                    if p.s.x.distance_squared(mid) < (0.03 * unit).powi(2) {
                        for g in f.saturating_sub(3)..(f + 4).min(pokes.len()) {
                            let x = &mut wish[g][n];
                            *x = x.max(by * (1.0 - f.abs_diff(g) as f32 * 0.25));
                        }
                    }
                }
            }
        }
        for (m, w) in path.more.iter_mut().zip(&wish) {
            for (m, w) in m.iter_mut().zip(w) {
                *m = (*m + w).min(0.014 * unit);
            }
        }
    }

    /// How the pelvis is turned against its rest, and where it takes a point of the drawn pose.
    fn held(&self, mo: &Moment) -> (Mat3, impl Fn(Vec3) -> Vec3 + use<>) {
        let i = self.g[0];
        let hold = self.w.ch[i].hold;
        let (p, q) = mo.hold[i];
        let (turn, from) = (Mat3::from_quat(q * self.w.rest_w.rot(hold).inverse()), self.w.rest_w.at(hold));
        (turn, move |x| p + turn * (x - from))
    }

    /// How the drawn shape is turned that the cloth goes back to.
    fn hanging(&self, mo: &Moment) -> Mat3 {
        Mat3::from_quat(mo.root[self.g[0]].1 * self.w.rest_w.rot(self.w.ch[self.g[0]].parent).inverse())
    }

    /// What of the body is within reach: arms and what is carried, trunk, legs.
    fn near<'b>(&self, x: &[Vec3], mo: &'b Moment) -> [Near<'b>; 3] {
        let mid = x.iter().sum::<Vec3>() / x.len() as f32;
        let far = x.iter().map(|x| x.distance(mid)).fold(0.0, f32::max) + 0.05 * self.w.unit;
        [self.outside & !self.legs, !self.legs & !self.outside, self.legs]
            .map(|parts| mo.placed().near(mid, far, self.w.fields.shells | !parts))
    }

    /// The way a spot of the cloth has to go out of the body, and the part of the body that pushes it there. Legs and trunk belong on the inner side of
    /// the cloth, arms on the outer one: the shortest way out would lead cloth that is deep in a thigh over to its wrong side.
    fn push(
        &self,
        x: Vec3,
        s: &Spot,
        more: f32,
        out: Vec3,
        near: &[Near; 3],
    ) -> Option<(Vec3, crate::field::Deep, bool)> {
        let unit = self.w.unit;
        let ask = |k: usize, x: Vec3| {
            near[k].touches(x, AIR * unit + more, |part| s.free(part, unit) - more).map(|d| {
                let out = if k == 0 { -out } else { out };
                let wrong = d.out.dot(out);
                let way = if wrong < -0.3 && d.whole > 0.015 * unit {
                    (d.out - out * wrong * 2.0).normalize_or(out)
                } else {
                    d.out
                };
                (way * d.depth, d)
            })
        };
        let (trunk, leg) = (ask(1, x), ask(2, x));
        match (trunk, leg) {
            // Between a thigh and a belly that are pressed together there is no place for cloth. It lies on the thigh; what of it is in the belly
            // then nobody sees, as long as it is not much.
            (Some(t), Some(l)) => {
                let pinched = t.0.dot(l.0) < 0.0;
                let more = if pinched {
                    t.0 * (1.0 - SINK * unit / t.1.depth).max(0.0)
                } else {
                    t.0 - l.0 * (t.0.dot(l.0) / l.0.length_squared().max(1e-12)).min(1.0)
                };
                Some((l.0 + more, l.1, pinched))
            }
            (Some(x), None) | (None, Some(x)) => Some((x.0, x.1, false)),
            (None, None) => ask(0, x).map(|x| (x.0, x.1, false)),
        }
    }

    /// One step of the simulation from the moment `was` to the moment `mo`.
    fn step(&self, x: &mut [Vec3], old: &mut [Vec3], side: &mut [Vec<Side>], was: &Moment, mo: &Moment, dt: f32) {
        let (w, net) = (self.w, &self.net);
        let steady = dt * 240.0;
        let ((_, to), (_, from), hang) = (self.held(mo), self.held(was), self.hanging(mo));
        let along = (to(net.mid) - from(net.mid)) * ALONG;
        let (keep, drop) = (KEEP.powf(steady), Vec3::NEG_Y * 9.8 * w.metre * dt * dt);
        let seen = x.to_vec();
        for n in 0..x.len() {
            if n < net.wide {
                x[n] = to(net.x[n]);
                old[n] = x[n];
                continue;
            }
            let go = ((x[n] - old[n]) * keep).clamp_length_max(FAST * w.metre * dt);
            old[n] = x[n] + along;
            x[n] = old[n] + go + drop;
            // What pulls a knot without pulling back at another one must not speed it up, or the sheet drives itself.
            let (top, above) = (n % net.wide, n - net.wide);
            let by = (x[top] + hang * (net.x[n] - net.x[top]) - x[n]) * (1.0 - (1.0 - DRAWN).powf(steady))
                + (x[above] + hang * (net.x[n] - net.x[above]) - x[n]) * (1.0 - (1.0 - STIFF).powf(steady));
            x[n] += by;
            old[n] += by * CALM;
        }
        for _ in 0..ROUNDS {
            self.tighten(x);
        }
        let near = self.near(x, mo);
        let face = net.faces(x, hang);
        for n in net.wide..x.len() {
            // Which way the cloth looks tells on which side of a limb it belongs, as long as that does not speak against the side it came from:
            // squeezed into a fold it looks anywhere.
            let looks = if side[n].iter().all(|s| face[n].z_axis.dot(mo.placed().turned(s.bone) * s.out) > 0.0) {
                face[n].z_axis
            } else {
                Vec3::ZERO
            };
            let hit = self.push(x[n], &self.free[n], 0.0, looks, &near);
            side[n].retain_mut(|s| {
                s.ago += 1;
                s.ago < LONG
            });
            if let Some((out, d, pinched)) = hit {
                let skin = mo.placed().carried(was.placed(), d.bone, seen[n]);
                // It leaves a limb by the side on which it came to it, however deep the limb has gone into it since.
                let turned = mo.placed().turned(d.bone);
                let kin = |b: usize| {
                    b == d.bone
                        || self.legs & bit(d.part) != 0
                            && self.shanks.contains(&b)
                            && (w.m.nodes[b].parent == Some(d.bone) || w.m.nodes[d.bone].parent == Some(b))
                };
                let known = side[n].iter().position(|s| kin(s.bone)).map(|k| side[n].swap_remove(k));
                let came = match known {
                    Some(s) => mo.placed().turned(s.bone) * s.out,
                    None => {
                        let v = skin - x[n];
                        if v.length() > 0.004 * w.unit { v.normalize() } else { Vec3::ZERO }
                    }
                };
                let wrong = out.dot(came).min(0.0);
                let out = (out - came * wrong * 2.0).clamp_length_max(OUT * w.unit);
                side[n].push(Side { bone: d.bone, out: turned.inverse() * out.normalize_or(came), ago: 0 });
                let (deep, way) = (out.length(), out.normalize_or_zero());
                x[n] += out;
                // Skin that goes somewhere takes the cloth on it along, and it pushes, it does not throw.
                let slip = x[n] - skin;
                let slip = slip - way * slip.dot(way);
                x[n] -= slip.clamp_length_max(if pinched { f32::MAX } else { GRIP * deep });
                let fast = (x[n] - old[n] - (skin - seen[n])).dot(way);
                if fast > 0.0 {
                    old[n] += way * fast;
                }
            }
            // It lies on a bench if it came from above; under its edge there is only the floor.
            let floor = Some(w.ground.at(seen[n])).filter(|y| y - seen[n].y < 0.02 * w.unit).unwrap_or(w.ground.floor)
                + AIR * 0.5 * w.unit;
            if x[n].y < floor {
                let deep = floor - x[n].y;
                x[n].y = floor;
                old[n].y = old[n].y.max(floor);
                let slip = (x[n] - seen[n]).with_y(0.0).clamp_length_max(GRIP * deep);
                x[n] -= slip;
            }
        }
        self.bar(x, old, &seen, was, mo);
    }

    /// No leg comes through the cloth. A knot that lies on a knee knows which way is out, and when the knee bends by half a right angle in a frame that way
    /// is the wrong one a moment later: the hem went around the knee and hung under the thigh until the end of the clip. Whatever the line through a leg
    /// goes through now, it did not go through a step ago, so there the cloth goes along with the leg.
    fn bar(&self, x: &mut [Vec3], old: &mut [Vec3], seen: &[Vec3], was: &Moment, mo: &Moment) {
        let (mo, was) = (mo.placed(), was.placed());
        let lines: Vec<(usize, Vec3, Vec3)> = self
            .lines
            .iter()
            .filter_map(|(bone, a, b)| Some((*bone, mo.outside(*bone, *a)?, mo.outside(*bone, *b)?)))
            .collect();
        // What is held here may bring the cloth next to it into the leg.
        for _ in 0..4 {
            let mut done = true;
            for cell in &self.cells {
                let Some((bone, ..)) = lines.iter().find(|(_, a, b)| crosses(*a, *b, cell.map(|n| x[n]))) else {
                    continue;
                };
                for n in cell.iter().copied().filter(|n| *n >= self.net.wide) {
                    let to = mo.carried(was, *bone, seen[n]);
                    done &= x[n] == to;
                    x[n] = to;
                    old[n] = seen[n];
                }
            }
            if done {
                break;
            }
        }
    }

    /// The threads pull their knots together. Nothing is further from the waist than the cloth is long.
    fn tighten(&self, x: &mut [Vec3]) {
        let wide = self.net.wide;
        for t in &self.threads {
            let v = x[t.b] - x[t.a];
            let is = v.length().max(1e-9);
            let to = is.clamp(t.least, t.most);
            let by = v / is * ((is - to) + (to - t.long) * t.firm);
            let a = if t.a < wide { 0.0 } else { 0.5 };
            x[t.a] += by * a;
            x[t.b] -= by * (1.0 - a);
        }
        for n in wide..x.len() {
            let top = x[n % wide];
            x[n] = top + (x[n] - top).clamp_length_max(self.down[n]);
        }
    }

    /// Lets the sheet fall through all moments, and tells where its knots are at the end of every frame from `warm` on.
    pub(super) fn fall(&self, moments: &[&Moment], warm: usize, dt: f32) -> Vec<Vec<Vec3>> {
        let ((_, to), hang) = (self.held(moments[0]), self.hanging(moments[0]));
        let mut x: Vec<Vec3> = self
            .net
            .x
            .iter()
            .enumerate()
            .map(|(n, x)| {
                let top = self.net.x[n % self.net.wide];
                to(top) + hang * (*x - top)
            })
            .collect();
        let mut old = x.clone();
        let mut side = vec![Vec::new(); x.len()];
        let mut out = Vec::new();
        for (n, mo) in moments.iter().enumerate() {
            self.step(&mut x, &mut old, &mut side, moments[n.saturating_sub(1)], mo, dt);
            if n % SUB == SUB - 1 && n / SUB >= warm {
                out.push(x.clone());
            }
        }
        out
    }

    /// Lays the bones into the net, for the whole clip at once: what is still in the body goes out a little before and after too, so
    /// nothing jumps.
    pub(super) fn settle(&self, path: &mut Path, ends: &[&Moment], looped: bool) -> Vec<Turned> {
        let n = ends.len();
        let near = |f: usize, by: isize| beside(f, by, n, looped);
        let soft =
            |f: usize, of: &(dyn Fn(usize) -> Vec3 + Sync)| of(f) * 0.5 + (of(near(f, -1)) + of(near(f, 1))) * 0.25;
        // The net trembles a little where skin and floor push it to and fro. Seen from the pelvis that is made calm.
        let mut now = path.at.clone();
        for _ in 0..2 {
            let own: Vec<Vec<Vec3>> = now
                .par_iter()
                .zip(ends)
                .map(|(x, mo)| {
                    let (q, to) = self.held(mo);
                    let (p, back) = (to(self.net.mid), q.transpose());
                    x.iter().map(|x| back * (*x - p)).collect()
                })
                .collect();
            now.par_iter_mut().zip(ends).enumerate().for_each(|(f, (x, mo))| {
                let (q, to) = self.held(mo);
                let p = to(self.net.mid);
                for (k, x) in x.iter_mut().enumerate() {
                    *x = p + q * soft(f, &|f| own[f][k]);
                }
            });
        }
        let still: Vec<Still> = now
            .par_iter()
            .zip(ends)
            .map(|(x, mo)| {
                let face = self.net.faces(x, self.held(mo).0);
                let mut out: Vec<Vec3> = face.iter().map(|f| f.z_axis).collect();
                for _ in 0..3 {
                    out = self.net.even(&out);
                }
                Still {
                    aim: self.pieces.iter().map(|p| p.at.at(x, &face)).collect(),
                    out: self
                        .pieces
                        .iter()
                        .map(|p| p.at.0.iter().map(|(k, w, _)| out[*k] * *w).sum::<Vec3>().normalize_or_zero())
                        .collect(),
                    held: self
                        .pieces
                        .iter()
                        .map(|p| p.s.other.iter().map(|(o, w, at)| mo.others[*o].transform_point3(*at) * *w).sum())
                        .collect(),
                    begin: self.bones.iter().map(|b| b.begin.at(x, &face)).collect(),
                    turned: self.bones.iter().map(|b| b.middle.turned(&self.net.face, &face)).collect(),
                }
            })
            .collect();
        if path.lies.len() != n {
            path.lies = still
                .iter()
                .map(|s| Laid {
                    bones: self
                        .bones
                        .iter()
                        .enumerate()
                        .map(|(k, b)| (s.begin[k], nearest(&s.turned[k], Quat::IDENTITY) * b.rest))
                        .collect(),
                    lift: vec![Vec3::ZERO; self.net.x.len()],
                })
                .collect();
        }
        for turn in 0..TURNS {
            let last = turn + 1 == TURNS;
            path.lies.par_iter_mut().enumerate().for_each(|(f, l)| {
                let (s, mo) = (&still[f], ends[f]);
                let skin = self.lay(l, &s.aim, &s.held, &s.begin, &s.turned, mo);
                if last {
                    return;
                }
                let near = self.near(&skin, mo);
                let unit = self.w.unit;
                let mut go = vec![(Vec3::ZERO, 0.0f32); l.lift.len()];
                for (i, x) in skin.iter().enumerate() {
                    if self.pieces[i].loose < 0.15 {
                        continue;
                    }
                    let up = s.out[i];
                    let more = path.more.get(f).map_or(0.0, |m| m[i]);
                    let mut out = self.push(*x, self.pieces[i].s, more, up, &near).map_or(Vec3::ZERO, |(go, d, _)| {
                        // Bones carry the cloth over a thigh in a straight line, so it comes out over it and not beside it.
                        if self.outside & bit(d.part) != 0 {
                            return go;
                        }
                        up * (d.depth / d.out.dot(up).max(0.5))
                    });
                    // What fell through a thigh is not in it any more, but still under it, where the net is over it.
                    let under = (s.aim[i] - *x).dot(up);
                    if under > 0.015 * unit
                        && (out != Vec3::ZERO
                            || [0.33, 0.67]
                                .iter()
                                .any(|t| near[2].touches(x.lerp(s.aim[i], *t), 0.0, |_| 0.0).is_some()))
                    {
                        out = up * out.dot(up).max(under);
                    }
                    out.y = out
                        .y
                        .max((self.w.ground.at(x.with_y(x.y.max(s.aim[i].y))) + 0.002 * unit).min(s.aim[i].y) - x.y);
                    let far = out.length();
                    if far < 1e-5 {
                        continue;
                    }
                    for (k, w, _) in &self.pieces[i].at.0 {
                        let c = w * far;
                        go[*k].0 += out * c;
                        go[*k].1 += c;
                    }
                }
                for (l, (go, c)) in l.lift.iter_mut().zip(&go) {
                    if *c > 0.0 {
                        *l = (*l + *go / *c).clamp_length_max(LIFT * unit);
                    }
                }
                // The net goes out as cloth does, not in points.
                l.lift = self.net.even(&l.lift);
            });
            if n < 3 || last {
                continue;
            }
            let was: Vec<Vec<Vec3>> = path.lies.iter().map(|l| l.lift.clone()).collect();
            path.lies.par_iter_mut().enumerate().for_each(|(f, l)| {
                for (i, x) in l.lift.iter_mut().enumerate() {
                    *x = soft(f, &|f| was[f][i]);
                }
            });
        }
        self.calm(path, ends, looped);
        path.lies.iter().zip(ends).map(|(l, mo)| self.pose(&l.bones, mo)).collect()
    }

    /// The bones themselves are made calm last: what the net wants from frame to frame is smooth, how few bones follow it best is not always.
    fn calm(&self, path: &mut Path, ends: &[&Moment], looped: bool) {
        let n = ends.len();
        let near = |f: usize, by: isize| beside(f, by, n, looped);
        let own = |f: usize| -> Vec<(Vec3, Quat)> {
            let (q, to) = self.held(ends[f]);
            let (p, back) = (to(self.net.mid), Quat::from_mat3(&q).inverse());
            path.lies[f].bones.iter().map(|b| (back * (b.0 - p), back * b.1)).collect()
        };
        let mut own: Vec<Vec<(Vec3, Quat)>> = (0..n).map(own).collect();
        if n > 2 {
            own = (0..n)
                .map(|f| {
                    (0..self.bones.len())
                        .map(|k| {
                            let (a, b, c) = (own[near(f, -1)][k], own[f][k], own[near(f, 1)][k]);
                            let same = |q: Quat| if q.dot(b.1) < 0.0 { -q } else { q };
                            (b.0 * 0.5 + (a.0 + c.0) * 0.25, (b.1 * 0.5 + (same(a.1) + same(c.1)) * 0.25).normalize())
                        })
                        .collect()
                })
                .collect();
        }
        for (f, own) in own.iter().enumerate() {
            let (q, to) = self.held(ends[f]);
            let (p, turn) = (to(self.net.mid), Quat::from_mat3(&q));
            let bones = &mut path.lies[f].bones;
            for (k, b) in self.bones.iter().enumerate() {
                let at = if b.level == 0 {
                    p + turn * own[k].0
                } else {
                    bones[k - 1].0 + bones[k - 1].1 * self.bones[k - 1].tip
                };
                bones[k] = (at, turn * own[k].1);
            }
        }
    }

    /// Turns the bones of one frame so that the skin they carry comes closest to where the net has it, one bone after the other from the waist down;
    /// tells where that skin is then.
    fn lay(
        &self,
        l: &mut Laid,
        aim: &[Vec3],
        held: &[Vec3],
        begin: &[Vec3],
        turned: &[Mat3],
        mo: &Moment,
    ) -> Vec<Vec3> {
        let unit = self.w.unit;
        let (_, to) = self.held(mo);
        let sum = |bones: &[(Vec3, Quat)]| {
            let mut x = held.to_vec();
            for (b, (p, q)) in self.bones.iter().zip(bones) {
                let r = Mat3::from_quat(*q);
                for (i, w, at) in &b.skin {
                    x[*i] += (*p + r * *at) * *w;
                }
            }
            x
        };
        let to_net = |p: &Place| -> Vec3 { p.0.iter().map(|(k, w, _)| l.lift[*k] * *w).sum() };
        let aim: Vec<Vec3> = self.pieces.iter().zip(aim).map(|(p, x)| *x + to_net(&p.at)).collect();
        let begin: Vec<Vec3> = self.bones.iter().zip(begin).map(|(b, x)| *x + to_net(&b.begin)).collect();
        let mut x = sum(&l.bones);
        // What has to go out counts more than what only hangs.
        let firm: Vec<f32> = self
            .pieces
            .iter()
            .map(|p| 1.0 + HEAVY * (to_net(&p.at).length() / (0.02 * unit)).min(1.0) / p.loose.max(0.2).powi(2))
            .collect();
        for _ in 0..4 {
            for (k, b) in self.bones.iter().enumerate() {
                if b.level == 0 {
                    // First the strip as a whole goes where it is wanted, as far as the waist lets it.
                    let (miss, sum) = self.whole[b.strip].iter().fold((Vec3::ZERO, 0.1), |a, (i, w)| {
                        (a.0 + (aim[*i] - x[*i]) * (w * firm[*i]), a.1 + w * w * firm[*i])
                    });
                    let (place, was) = (to(self.w.ch[self.g[b.strip]].rest[0]), l.bones[k].0);
                    let by = place + (was + miss / sum - place).clamp_length_max(WAIST * unit) - was;
                    for (i, w) in &self.whole[b.strip] {
                        x[*i] += by * *w;
                    }
                    for (n, b2) in self.bones.iter().enumerate() {
                        if b2.strip == b.strip {
                            l.bones[n].0 += by;
                        }
                    }
                }
                let (p0, q0) = l.bones[k];
                let r0 = Mat3::from_quat(q0);
                let p = if b.level == 0 {
                    p0
                } else {
                    let up = &self.bones[k - 1];
                    l.bones[k - 1].0 + l.bones[k - 1].1 * up.tip
                };
                let (mut a, mut all, mut sum) = (Mat3::ZERO, 0.0, 0.0);
                let outer = |v: Vec3, at: Vec3| Mat3::from_cols(v * at.x, v * at.y, v * at.z);
                // What this bone has to give to every spot, when the others stay.
                for (i, w, at) in &b.skin {
                    let c = w * w * firm[*i];
                    let rest = (aim[*i] - x[*i]) / *w + p0 + r0 * *at;
                    a += outer((rest - p) * c, *at);
                    all += c * at.length_squared();
                    sum += c;
                }
                // The next bone wants to begin where the net has its beginning.
                if self.bones.get(k + 1).is_some_and(|n| n.strip == b.strip) {
                    let c = (0.5 * sum).max(1.0);
                    a += outer((begin[k + 1] - p) * c, b.tip);
                    all += c * b.tip.length_squared();
                }
                a += turned[k] * Mat3::from_quat(b.rest) * (0.2 * all + 1e-6);
                let q = nearest(&a, q0);
                let r = Mat3::from_quat(q);
                for (i, w, at) in &b.skin {
                    x[*i] += (p - p0 + (r - r0) * *at) * *w;
                }
                l.bones[k] = (p, q);
            }
        }
        // The bones below have to begin where the ones above end.
        for (k, b) in self.bones.iter().enumerate() {
            if b.level > 0 {
                l.bones[k].0 = l.bones[k - 1].0 + l.bones[k - 1].1 * self.bones[k - 1].tip;
            }
        }
        sum(&l.bones)
    }

    fn pose(&self, bones: &[(Vec3, Quat)], mo: &Moment) -> Turned {
        self.bones
            .iter()
            .zip(bones)
            .enumerate()
            .map(|(n, (b, (p, q)))| {
                let i = self.g[b.strip];
                let up = if b.level == 0 { mo.real[i] } else { bones[n - 1].1 };
                // A strip begins where the file ties it, give or take what the net asks for.
                let tied = mo.root[i].0 + mo.root[i].1 * self.w.local[b.id].0;
                (b.id, (up.inverse() * *q).normalize(), (b.level == 0).then(|| up.inverse() * (*p - tied)))
            })
            .collect()
    }
}

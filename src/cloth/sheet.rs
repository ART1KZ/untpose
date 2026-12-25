//! A skirt as the sheet it is. Its bones are the threads that run down, the rings from strip to strip the threads that run around: a strip
//! that is taken along by a leg pulls at its neighbours. The strips keep their length, the rings give way like pleats; the sheet bends
//! back to its drawn shape, lies on the body with friction and is sewn on at the waist. What is kept out of the body is the real
//! skin of the cloth, not its bones. (Position based dynamics in small steps: Müller 2007, Macklin 2019.)
use super::*;
use glam::Mat3;

/// So often in a step all threads are asked again.
const ROUNDS: usize = 2;
/// How much of its speed cloth keeps from step to step, and how much of the way of the pelvis it goes along by itself.
const KEEP: f32 = 0.98;
const ALONG: f32 = 0.9;
/// How firmly it goes back to the drawn shape, seen from the pelvis and seen from the bone above.
const DRAWN: f32 = 0.025;
const STIFF: f32 = 0.01;
/// How far the rings and the slanting threads give way. The few strips of a file stand for a cloth with pleats: around the body those open
/// wide and close, down the strip nothing stretches at all.
const OPEN: f32 = 2.0;
const SHUT: f32 = 0.15;
/// How far the waist gives way to a thigh that is pressed against the belly.
const WAIST: f32 = 0.05;
/// How far it may disappear in a belly that is pressed against a thigh.
const SINK: f32 = 0.03;
/// How well cloth holds on skin.
const GRIP: f32 = 0.45;
/// How soon the waist goes back.
const BACK: f32 = 0.93;
/// How fast a knot flies at most, in metres a second, and how much of a push that no other knot feels must not become speed.
const FAST: f32 = 4.0;
const CALM: f32 = 0.95;
/// How slowly a knot forgets that a leg was under it.
const LONG: f32 = 0.97;
/// How far a bone turns around itself with the cloth on both sides of it.
const TWIST: f32 = 1.0;
/// So far out of the body it goes in one step at most: what is stuck comes out softly.
const OUT: f32 = 0.04;
/// Frames in which the body goes from its drawn pose into the first one, and frames in which the cloth then comes to rest. Who puts a skirt on
/// somebody who sits already has it in the seat.
pub(super) const DRESSING: usize = 24;
pub(super) const RESTING: usize = 10;

struct Bone { strip: usize, id: usize, level: usize, from: usize, to: usize, tip: Vec3, long: f32, across: Vec3, /** The way out of the skirt. */ out: Vec3, /** The knots before and after it around the body, at both of its ends. */ sides: Option<[usize; 4]> }
struct Thread { a: usize, b: usize, long: f32, most: f32, least: f32 }
struct Piece<'a> { s: &'a Spot, on: Vec<(usize, f32, Vec3)>, /** Which knots move it, and how much. */ by: Vec<(usize, f32)>, soft: f32, /** Where it is, and which way out of the ring of strips that is, both at rest. */ x: Vec3, out: Vec3 }

pub(super) struct Sheet<'a> { w: &'a Wear<'a>, g: &'a [usize], bones: Vec<Bone>, top: Vec<usize>, knots: usize, light: Vec<f32>, threads: Vec<Thread>, pieces: Vec<Piece<'a>>, legs: u128, outside: u128 }

/// Where the knots are in every frame and whether they lie on a leg there, and how much further than it was drawn every piece has to stay
/// away from the skin: the fields are stiff pieces of a leg, real skin folds.
#[derive(Default)]
pub(super) struct Path { pub(super) at: Vec<(Vec<Vec3>, Vec<(f32, Vec3)>)>, more: Vec<Vec<f32>> }

#[derive(Clone, Copy, PartialEq)]
enum Of { Arms, Trunk, Legs }

/// How the sheet lies at one moment.
struct Lie { x: Vec<Vec3>, old: Vec<Vec3>, seen: Vec<Vec3>, /** The skin every knot was pushed out by in this step: how far, which way, and where that skin went. */ on: Vec<(f32, Vec3, Vec3)>,
    /// How far every knot was pushed in this step; whether a leg has been under it lately, and which way that pushes.
    gone: Vec<Vec3>, lies: Vec<(f32, Vec3)> }

impl<'a> Sheet<'a> {
    pub(super) fn of(w: &'a Wear<'a>, g: &'a [usize]) -> Sheet<'a> {
        let least = 0.002 * w.unit;
        let (mut at, mut top, mut knot): (Vec<Vec3>, Vec<usize>, Vec<Vec<usize>>) = Default::default();
        for i in g {
            let rest = &w.ch[*i].rest;
            top.push(at.len());
            let mut mine = Vec::new();
            // Two joints on one spot are one knot.
            for (k, x) in rest.iter().enumerate() { if k == 0 || x.distance(rest[k - 1]) >= least { at.push(*x); } mine.push(at.len() - 1); }
            knot.push(mine);
        }
        let mut light = vec![1.0; at.len()];
        for t in &top { light[*t] = 0.25; }
        let mid = top.iter().map(|t| at[*t]).sum::<Vec3>() / top.len() as f32;
        let slot = |c: usize| g.iter().position(|x| *x == c);
        let next: Vec<Option<usize>> = g.iter().map(|i| w.ch[*i].next.and_then(slot)).collect();
        let (mut bones, mut threads) = (Vec::new(), Vec::new());
        for (a, i) in g.iter().enumerate() {
            let h = &w.ch[*i];
            let before = next.iter().position(|x| *x == Some(a));
            for (k, id) in h.bones.iter().enumerate() {
                let (from, to) = (knot[a][k], knot[a][k + 1]);
                let back = w.rest_w.rot(*id).inverse();
                let sides = match (before, next[a]) { (Some(b), Some(n)) if b != n && k + 1 < knot[b].len() && k + 1 < knot[n].len() => Some([knot[b][k], knot[b][k + 1], knot[n][k], knot[n][k + 1]]), _ => None };
                let across = sides.map_or(Vec3::X, |s| at[s[2]] + at[s[3]] - at[s[0]] - at[s[1]]);
                let way = across.cross(at[to] - at[from]);
                let out = if way.dot((at[from] - mid).with_y(0.0)) < 0.0 { -way } else { way }.normalize_or_zero();
                bones.push(Bone { out: back * out, strip: a, id: *id, level: k, from, to, tip: back * (at[to] - at[from]), long: at[to].distance(at[from]), across: back * across, sides });
            }
            let Some(n) = next[a] else { continue };
            let mut tie = |x: usize, y: usize| { let long = at[x].distance(at[y]); if x != y && long > least { threads.push(Thread { a: x, b: y, long, most: long * OPEN, least: long * SHUT }); } };
            for k in 1..knot[a].len().min(knot[n].len()) {
                if knot[a][k] == knot[a][k - 1] { continue; }
                tie(knot[a][k], knot[n][k]);
                tie(knot[a][k], knot[n][k - 1]);
                tie(knot[a][k - 1], knot[n][k]);
            }
        }
        let first = &w.ch[g[0]];
        let pieces = w.spots.iter().filter(|s| s.chain.iter().any(|x| g.contains(&x.0))).filter_map(|s| {
            let mut on = Vec::new();
            let mut by: Vec<(usize, f32)> = Vec::new();
            for (c, k, share, at) in &s.chain {
                let Some(n) = bones.iter().position(|b| Some(b.strip) == slot(*c) && b.level == *k) else { continue };
                on.push((n, *share, *at));
                let b = &bones[n];
                let u = if b.long > least { (at.dot(b.tip) / (b.long * b.long)).clamp(0.0, 1.0) } else { 0.0 };
                for (k, x) in [(b.from, share * (1.0 - u)), (b.to, share * u)] { if x > 0.01 { match by.iter_mut().find(|y| y.0 == k) { Some(y) => y.1 += x, None => by.push((k, x)) } } }
            }
            let soft: f32 = by.iter().map(|(k, x)| light[*k] * x * x).sum();
            let out = on.iter().map(|(b, share, _)| w.rest_w.rot(bones[*b].id) * bones[*b].out * *share).sum::<Vec3>();
            // What is sewn to the waist stays with it.
            (soft > 0.1).then_some(Piece { s, on, by, soft, x: s.x, out })
        }).collect();
        Sheet { w, g, bones, top, knots: at.len(), light, threads, pieces, legs: first.legs, outside: first.outside }
    }

    /// What still shows through is asked to go further, right there and a little before and after.
    pub(super) fn ask(&self, path: &mut Path, pokes: &[Vec<Poke>]) {
        let unit = self.w.unit;
        path.more.resize(pokes.len(), vec![0.0; self.pieces.len()]);
        let mut wish = vec![vec![0.0f32; self.pieces.len()]; pokes.len()];
        for (f, l) in pokes.iter().enumerate() { for (mesh, t, far) in l {
            let mid = t.iter().map(|i| self.w.shape[*mesh as usize][*i as usize]).sum::<Vec3>() / 3.0;
            let by = (far + 0.003 * unit).min(0.01 * unit);
            for (n, p) in self.pieces.iter().enumerate() { if p.x.distance_squared(mid) < (0.03 * unit).powi(2) {
                for g in f.saturating_sub(3)..(f + 4).min(pokes.len()) { let x = &mut wish[g][n]; *x = x.max(by * (1.0 - f.abs_diff(g) as f32 * 0.25)); }
            } }
        } }
        for (m, w) in path.more.iter_mut().zip(&wish) { for (m, w) in m.iter_mut().zip(w) { *m = (*m + w).min(0.014 * unit); } }
    }

    /// The whole clip is known: what jumps to and fro from frame to frame is made calm, and then laid on the body again, in turns.
    pub(super) fn settle(&self, path: &Path, ends: &[&Moment], looped: bool) -> Vec<Turned> {
        let (n, unit) = (ends.len(), self.w.unit);
        let stand: Vec<(Vec3, Quat)> = ends.iter().map(|mo| { let s = self.sewn(mo); (s.iter().sum::<Vec3>() / s.len() as f32, mo.root[self.g[0]].1) }).collect();
        let mut now: Vec<Vec<Vec3>> = path.at.iter().map(|x| x.0.clone()).collect();
        let near = |f: usize, by: isize| if looped { (f as isize + by).rem_euclid(n as isize) as usize } else { (f as isize + by).clamp(0, n as isize - 1) as usize };
        let calm = |now: &mut Vec<Vec<Vec3>>, least: f32| {
            let own: Vec<Vec<Vec3>> = now.iter().zip(&stand).map(|(x, (p, q))| x.iter().map(|x| q.inverse() * (*x - *p)).collect()).collect();
            for (f, x) in now.iter_mut().enumerate() { for (k, x) in x.iter_mut().enumerate() {
                let by = (own[near(f, -1)][k] + own[near(f, 1)][k]) * 0.5 - own[f][k];
                *x = stand[f].0 + stand[f].1 * (own[f][k] + by * 0.5 * ((by.length() / unit - least) / 0.012).clamp(0.0, 1.0));
            } }
        };
        const TURNS: usize = 4;
        for turn in 0..TURNS {
            if n > 2 { calm(&mut now, 0.0); }
            now.par_iter_mut().enumerate().for_each(|(f, x)| self.lay(x, &path.at[f].1, path.more.get(f).map(|x| &x[..]), ends[f]));
            if n > 2 && turn + 1 == TURNS { calm(&mut now, 0.006); }
        }
        now.par_iter_mut().zip(ends).map(|(x, mo)| { self.exact(x); self.pose(x, mo) }).collect()
    }

    /// Takes one frame out of the body without any motion.
    fn lay(&self, x: &mut Vec<Vec3>, lies: &[(f32, Vec3)], more: Option<&[f32]>, mo: &Moment) {
        let mut l = Lie { x: std::mem::take(x), old: Vec::new(), seen: Vec::new(), on: vec![Default::default(); self.knots], gone: vec![Vec3::ZERO; self.knots], lies: lies.to_vec() };
        let (hanging, sewn, near) = (self.hanging(mo), self.sewn(mo), self.near(&l.x, mo));
        for _ in 0..4 { self.tighten(&mut l.x); self.out(&mut l, &hanging, &sewn, None, mo, &near, more); }
        *x = l.x;
    }

    /// How the bones would be turned if the sheet hung as it is drawn.
    fn hanging(&self, mo: &Moment) -> Vec<Quat> {
        let mut out: Vec<Quat> = Vec::with_capacity(self.bones.len());
        for b in &self.bones {
            let above = if b.level == 0 { mo.root[self.g[b.strip]].1 } else { out[out.len() - 1] };
            out.push(above * self.w.local[b.id].1);
        }
        out
    }

    /// Where every strip is sewn on.
    fn sewn(&self, mo: &Moment) -> Vec<Vec3> { self.g.iter().map(|i| { let (p, q) = mo.root[*i]; p + q * self.w.local[self.w.ch[*i].bones[0]].0 }).collect() }

    /// How the bones are turned when the knots are where they are: along their thread, and flat between their neighbours.
    fn turned(&self, x: &[Vec3], hanging: &[Quat]) -> Vec<Quat> {
        self.bones.iter().zip(hanging).map(|(b, q)| {
            if b.from == b.to { return *q; }
            let way = (x[b.to] - x[b.from]).normalize_or(Vec3::NEG_Y);
            let swung = Quat::from_rotation_arc((*q * b.tip).normalize_or(way), way) * *q;
            let Some(s) = b.sides else { return swung };
            let flat = |v: Vec3| (v - way * v.dot(way)).normalize_or_zero();
            let (is, to) = (flat(swung * b.across), flat(x[s[2]] + x[s[3]] - x[s[0]] - x[s[1]]));
            Quat::from_axis_angle(way, is.cross(to).dot(way).atan2(is.dot(to)).clamp(-TWIST, TWIST)) * swung
        }).collect()
    }

    fn spots(&self, x: &[Vec3], turned: &[Quat], mo: &Moment) -> Vec<Vec3> {
        let bones: Vec<(Vec3, Mat3)> = self.bones.iter().zip(turned).map(|(b, q)| (x[b.from], Mat3::from_quat(*q))).collect();
        self.pieces.iter().map(|p| p.on.iter().map(|(b, w, at)| (bones[*b].0 + bones[*b].1 * *at) * *w).sum::<Vec3>() + p.s.other.iter().map(|(o, w, at)| mo.others[*o].transform_point3(*at) * *w).sum::<Vec3>()).collect()
    }

    fn begin(&self, mo: &Moment) -> Lie {
        let (hanging, sewn) = (self.hanging(mo), self.sewn(mo));
        let mut x = vec![Vec3::ZERO; self.knots];
        for (a, t) in self.top.iter().enumerate() { x[*t] = sewn[a]; }
        for (b, q) in self.bones.iter().zip(&hanging) { if b.from != b.to { x[b.to] = x[b.from] + *q * b.tip; } }
        let seen = self.spots(&x, &self.turned(&x, &hanging), mo);
        Lie { on: vec![Default::default(); x.len()], gone: vec![Vec3::ZERO; x.len()], lies: vec![(0.0, Vec3::ZERO); x.len()], old: x.clone(), x, seen }
    }

    /// Bones do not stretch, from the waist to the hem.
    fn exact(&self, x: &mut [Vec3]) { for b in &self.bones { if b.from != b.to { x[b.to] = x[b.from] + (x[b.to] - x[b.from]).normalize_or(Vec3::NEG_Y) * b.long; } } }

    /// One step of the simulation from the moment `was` to the moment `mo`.
    fn step(&self, l: &mut Lie, was: &Moment, mo: &Moment, dt: f32, first: bool) {
        let w = self.w;
        let steady = dt * 240.0;
        let (hanging, sewn, before) = (self.hanging(mo), self.sewn(mo), self.sewn(was));
        let along = sewn.iter().zip(&before).map(|(a, b)| *a - *b).sum::<Vec3>() / sewn.len() as f32 * ALONG;
        let (keep, drop) = (KEEP.powf(steady), Vec3::NEG_Y * 9.8 * w.metre * dt * dt);
        let from = l.x.clone();
        for k in 0..self.knots { let go = ((l.x[k] - l.old[k]) * keep).clamp_length_max(FAST * w.metre * dt); l.old[k] = l.x[k] + along; l.x[k] = l.old[k] + go + drop; }
        // The waist goes back to where it is sewn on.
        for (a, t) in self.top.iter().enumerate() { l.x[*t] = sewn[a] + (from[*t] - before[a]) * BACK.powf(steady); }
        for (b, q) in self.bones.iter().zip(&hanging) { if b.from == b.to { continue; }
            let aim = l.x[b.from] + *q * b.tip;
            l.x[b.to] = l.x[b.to].lerp(aim, 1.0 - (1.0 - DRAWN).powf(steady));
        }
        let near = self.near(&l.x, mo);
        l.on.fill(Default::default());
        l.gone.fill(Vec3::ZERO);
        for x in &mut l.lies { x.0 *= LONG.powf(steady); }
        for _ in 0..ROUNDS {
            // The bend between two bones: the lower one wants to go on as it is drawn below the upper one.
            let turned = self.turned(&l.x, &hanging);
            for (n, b) in self.bones.iter().enumerate() { if b.level > 0 && b.from != b.to {
                let aim = l.x[b.from] + turned[n - 1] * w.local[b.id].1 * b.tip;
                let by = (aim - l.x[b.to]) * STIFF;
                // What moves a knot without pushing back at another one must not speed it up, or the sheet drives itself.
                l.x[b.to] += by;
                l.old[b.to] += by * CALM;
            } }
            self.tighten(&mut l.x);
            self.out(l, &hanging, &sewn, (!first).then_some(was), mo, &near, None);
        }
        let free = l.x.clone();
        self.exact(&mut l.x);
        for n in 0..self.knots { l.old[n] += (l.x[n] - free[n]) * CALM; }
        // Skin pushes, it does not throw.
        for n in 0..self.knots { let (far, out, skin) = l.on[n]; if far > 0.0 { let fast = (l.x[n] - l.old[n] - skin).dot(out); if fast > 0.0 { l.old[n] += out * fast; } } }
        l.seen = self.spots(&l.x, &self.turned(&l.x, &hanging), mo);
    }

    /// What of the body is within reach.
    fn near<'b>(&self, x: &[Vec3], mo: &'b Moment) -> [Near<'b>; 3] {
        let mid = x.iter().sum::<Vec3>() / self.knots as f32;
        let far = x.iter().map(|x| x.distance(mid)).fold(0.0, f32::max) + 0.05 * self.w.unit;
        [self.outside & !self.legs, !self.legs & !self.outside, self.legs].map(|parts| mo.placed().near(mid, far, self.w.fields.shells | !parts))
    }

    /// The threads pull their knots together, the ones that run around and the ones that run down.
    fn tighten(&self, x: &mut [Vec3]) {
        for t in &self.threads {
            let v = x[t.b] - x[t.a];
            let is = v.length().max(1e-9);
            let to = is.clamp(t.least, t.most);
            let (a, b) = (self.light[t.a], self.light[t.b]);
            let by = v / is * ((is - to) * 0.8 + (is - t.long) * 0.03) / (a + b);
            x[t.a] += by * a;
            x[t.b] -= by * b;
        }
        for b in &self.bones { if b.from == b.to { continue; }
            let v = x[b.to] - x[b.from];
            let is = v.length().max(1e-9);
            let (p, q) = (self.light[b.from], self.light[b.to]);
            let by = v / is * (is - b.long) / (p + q);
            x[b.from] += by * p;
            x[b.to] -= by * q;
        }
    }

    fn out(&self, l: &mut Lie, hanging: &[Quat], sewn: &[Vec3], was: Option<&Moment>, mo: &Moment, near: &[Near; 3], more: Option<&[f32]>) {
        // Legs have the last word.
        for (near, of) in near.iter().zip([Of::Arms, Of::Trunk, Of::Legs]) { self.push(l, hanging, was, mo, near, of, more); }
        for (a, t) in self.top.iter().enumerate() { l.x[*t] = sewn[a] + (l.x[*t] - sewn[a]).clamp_length_max(WAIST * self.w.unit); }
    }

    /// Every spot of the cloth that is in the body, or closer to it than it was drawn, goes out and takes its knots along.
    /// Legs and trunk belong on the inner side of the cloth, arms on the outer one: the shortest way out would lead half of
    /// the cloth over a thigh and the other half under it.
    fn push(&self, l: &mut Lie, hanging: &[Quat], was: Option<&Moment>, mo: &Moment, near: &Near, of: Of, more: Option<&[f32]>) {
        if near.is_empty() { return; }
        let unit = self.w.unit;
        let start = l.x.clone();
        let turned = self.turned(&l.x, hanging);
        let spots = self.spots(&l.x, &turned, mo);
        let upright = mo.root[self.g[0]].1 * self.w.rest_w.rot(self.w.ch[self.g[0]].parent).inverse();
        // Every bone that is touched, and how it is turned against its rest.
        let mut met: Vec<(usize, Quat)> = Vec::new();
        for (i, (p, x)) in self.pieces.iter().zip(&spots).enumerate() {
            let x = *x + p.by.iter().map(|(k, w)| (l.x[*k] - start[*k]) * *w).sum::<Vec3>();
            let more = more.map_or(0.0, |m| m[i]);
            let Some(d) = near.touches(x, AIR * unit + more, |part| p.s.free(part, unit) - more) else { continue };
            let wish = if of == Of::Arms { upright * -p.out } else {
                let q = match met.iter().find(|m| m.0 == d.bone) { Some(m) => m.1, None => { let q = mo.placed().turned(d.bone); met.push((d.bone, q)); q } };
                q * (p.x - self.w.rest_w.at(d.bone)).with_y(0.0).normalize_or_zero()
            };
            let wrong = d.out.dot(wish).min(0.0);
            let out = if wrong < 0.0 { (d.out - wish * wrong * 2.0).normalize_or(wish) } else { d.out };
            // Between a thigh and a belly that are pressed together there is no place for cloth. It lies on the thigh; what of it is in
            // the belly then nobody sees, as long as it is not much.
            let yields = if of == Of::Trunk { p.by.iter().map(|(n, _)| l.lies[*n]).filter(|x| x.1.dot(out) < 0.0).map(|x| x.0).fold(0.0, f32::max) } else { 0.0 };
            let deep = (d.depth - (SINK * unit).min(d.depth) * yields).min(OUT * unit);
            if deep <= 0.0 { continue; }
            let mut go = out * deep;
            if let Some(was) = was {
                let skin = x - mo.placed().carried(was.placed(), d.bone, x);
                for (n, w) in &p.by { let far = w * deep; if far > l.on[*n].0 { l.on[*n] = (far, out, skin); } }
                // Skin that goes somewhere takes the cloth on it along.
                let slip = x - mo.placed().carried(was.placed(), d.bone, l.seen[i]);
                let slip = slip - out * slip.dot(out);
                go -= slip.clamp_length_max(GRIP * deep);
            }
            for (n, w) in &p.by {
                let all = (l.gone[*n] + go * (self.light[*n] * w / p.soft).min(1.0)).clamp_length_max(OUT * unit);
                l.x[*n] += all - l.gone[*n];
                l.gone[*n] = all;
                if of == Of::Legs && *w > 0.1 { l.lies[*n] = (1.0, out); }
            }
        }
    }

    /// Lets the sheet fall through all moments, and tells where its knots are at the end of every frame from `warm` on.
    pub(super) fn fall(&self, moments: &[&Moment], warm: usize, dt: f32) -> Vec<(Vec<Vec3>, Vec<(f32, Vec3)>)> {
        let mut l = self.begin(moments[0]);
        let mut out = Vec::new();
        for (n, mo) in moments.iter().enumerate() {
            self.step(&mut l, moments[n.saturating_sub(1)], mo, dt, n == 0);
            if n % SUB == SUB - 1 && n / SUB >= warm { out.push((l.x.clone(), l.lies.clone())); }
        }
        out
    }

    fn pose(&self, x: &[Vec3], mo: &Moment) -> Turned {
        let (turned, sewn) = (self.turned(x, &self.hanging(mo)), self.sewn(mo));
        self.bones.iter().enumerate().map(|(n, b)| {
            let up = if b.level == 0 { mo.real[self.g[b.strip]] } else { turned[n - 1] };
            // A strip is tied where the file ties it, give or take what a leg pushed it away.
            (b.id, (up.inverse() * turned[n]).normalize(), (b.level == 0).then(|| up.inverse() * (x[b.from] - sewn[b.strip])))
        }).collect()
    }
}

//! From keys to a finished motion on one model: the brain invents, one calculation fits it to the body, hair and cloth follow, the check chooses.
use crate::{
    Res, arms, balance, check, cloth,
    commands::Trace,
    face, feet,
    field::Fields,
    fill,
    hand::Hand,
    life,
    model::{Clip, Model, Origin, Pose},
    motion, places, prop,
    rig::Rig,
    script::Script,
    solve::Key,
    style::{self, Style},
    touch::Body,
    whole,
};
use glam::{Quat, Vec3};
use rayon::prelude::*;

pub struct Made {
    pub clip: Clip,
    pub chains: usize,
    pub found: Vec<check::Problem>,
    pub notes: Vec<String>,
    pub score: f32,
    pub take: usize,
    pub takes: Vec<f32>,
    pub source: String,
    /// Where the keys are in the clip, in its seconds.
    pub keys: Vec<f32>,
}

/// What a gesture nobody asked for costs when the takes are compared: as much as a clear mistake.
const ODD: f32 = 12.0;

pub struct Wish {
    pub fill: fill::Options,
    pub style: Style,
    /// This take and no other, counted from 1.
    pub take: Option<usize>,
    /// A bone and a second to tell about, round by round.
    pub why: Option<(usize, f32)>,
}

pub fn make(
    m: &Model,
    r: &Rig,
    s: &Script,
    held: Option<usize>,
    w: &Wish,
    body: &Body,
    fields: &Fields,
    trace: &Trace,
) -> Res<Made> {
    let mut kept = s.keys.clone();
    let alone = fill::alone(&w.fill.brain);
    if alone {
        fill::keep_feet(&mut kept);
    }
    let keys = &kept;
    let poses = fill::solve_keys(keys);
    let (takes, source) = fill::fill(keys, &poses, &w.fill)?;
    trace.step("brain", m, r, None);
    let set = Set { m, r, s, held, w, body, fields, trace, keys, alone };
    // Several takes of one idea: the one with the fewest and smallest problems wins. They do not know of each other, so all are made at once.
    let one = |(take, mo): (usize, &motion::Motion)| set.take(take, mo);
    // Measured one after another, so that the times mean something.
    let made: Vec<Made> = if trace.on {
        takes.iter().enumerate().map(one).collect::<Result<_, _>>()?
    } else {
        takes.par_iter().enumerate().map(one).collect::<Result<_, _>>()?
    };
    let scores: Vec<f32> = made.iter().map(|x| x.score).collect();
    let (i, mut best) = match w.take {
        Some(n) => made
            .into_iter()
            .enumerate()
            .nth(n.saturating_sub(1))
            .ok_or_else(|| format!("there is no take {n} of {}", scores.len()))?,
        None => {
            made.into_iter().enumerate().min_by(|a, b| a.1.score.total_cmp(&b.1.score)).ok_or("no take was made")?
        }
    };
    (best.take, best.takes, best.source) = (i + 1, scores, source);
    Ok(best)
}

/// Everything a take needs that is the same for all of them.
struct Set<'a> {
    m: &'a Model,
    r: &'a Rig,
    s: &'a Script,
    held: Option<usize>,
    w: &'a Wish,
    body: &'a Body,
    fields: &'a Fields,
    trace: &'a Trace,
    keys: &'a [Key],
    /// Nobody thinks up what lies between the keys.
    alone: bool,
}

/// The keys and all that is told by them, in the time that will be seen.
struct Paced {
    keys: Vec<Key>,
    marks: Vec<usize>,
    mood: Option<face::Face>,
    breath: Vec<life::Breath>,
    /// What a style did to the rhythm.
    said: Option<String>,
}

impl Set<'_> {
    fn take(&self, take: usize, mo: &motion::Motion) -> Result<Made, String> {
        let Set { m, r, s, held, w, body, fields, trace, .. } = *self;
        // What stands in the room was put there by the keys, so the body is too.
        let start = (!m.room.is_empty()).then(|| s.start());
        let mut clip = motion::apply_from(m, r, mo, "move", start)?;
        // A recorded person is the measure of what comes out in the end.
        let person = (!mo.near.is_empty()).then(|| {
            crate::near::keep(m, r, &mut clip, &mo.near, body, fields);
            clip.clone()
        });
        for b in &m.room {
            for (f, p) in clip.frames.iter_mut().enumerate() {
                p.local[b.node] = b.local_at(f as f32 / clip.fps);
            }
        }
        let mut contacts = mo.contacts.clone();
        let at = self.pace(&mut clip, &mut contacts);
        let (keys, marks) = (&at.keys, &at.marks);
        clip.origin = Origin {
            by: "move".into(),
            both_hands: s.thing.as_ref().is_some_and(|p| p.second.is_some()),
            room: m.room.clone(),
            carried: Vec::new(),
        };
        arms::mend(m, r, &mut clip);
        arms::unsnap(r, &mut clip);
        // Fingers that were recorded stay, as long as no key says anything about that hand.
        let recorded = mo.roles.iter().any(|x| x.starts_with("index"));
        hands(m, r, &mut clip, keys, recorded).map_err(|e| e.to_string())?;
        let mut told = fill::told(keys, clip.frames.len());
        feet::steps(m, r, &clip, marks, &mut told);
        if let (Some(p), Some(node)) = (&s.thing, held) {
            prop::second_hand(m, r, &mut clip, p, node).map_err(|e| e.to_string())?;
        }
        // Breath and shoulders come before the hands are laid down: what lies on the chest rises with it.
        let shoulders = life::shoulders(keys, marks, clip.frames.len(), clip.fps);
        let chest = life::act(m, r, &mut clip, &at.breath, &shoulders);
        let lips = life::lips(&at.breath, clip.frames.len(), clip.fps);
        let mut plan = self.plan(mo, &mut clip, &at, start, &chest);
        plan.stand(feet::stands(m, r, &clip, &contacts, &told), &crate::room::Ground::of(m, r), r.unit());
        trace.step("plan", m, r, Some(&clip));
        let mut notes = if s.round {
            whole::solve_round(m, r, &mut clip, body, fields, &plan)
        } else {
            whole::solve(m, r, &mut clip, body, fields, &plan)
        };
        if !s.off.wrists {
            self.wrists(&mut clip, &at, &plan);
        }
        crate::fingers::give_way(m, r, &mut clip, body, fields, &plan.lays);
        trace.step("whole", m, r, Some(&clip));
        notes.extend(self.walks(keys));
        notes.extend(lacks(r, keys));
        notes.extend(whole::unturned(m, r, &clip, &plan));
        if w.style.plain() && keys.iter().any(|k| k.accent.is_some()) {
            notes.push("an accent does nothing without a style: say \"style\": \"anime\" or your own".into());
        }
        // The second hand on a handle goes where the thing is.
        let busy = s.thing.as_ref().filter(|p| p.second.is_some()).map(|p| if p.hand == 'r' { 'l' } else { 'r' });
        let odd = if s.recording.is_some() { Vec::new() } else { whole::unasked(m, r, keys, marks, &clip, busy) };
        let strange = odd.len() as f32 * ODD;
        notes.extend(odd);
        notes.extend(at.said.clone());
        notes.extend(self.face(take, &mut clip, &at, &plan, &lips)?);
        if s.round {
            crate::limb::close_loop(&mut clip);
        }
        crate::soft::settle(m, r, &mut clip, s.round, if s.off.soft { 0.0 } else { s.soft });
        let chains = cloth::dress(m, r, &mut clip, s.round, body, fields, s.off);
        if s.round {
            crate::limb::close_loop(&mut clip);
        }
        if clip.frames.iter().any(|p| p.local.iter().any(|x| !(x.t.is_finite() && x.r.is_finite()))) {
            return Err("these keys lead to no motion at all: something in them contradicts itself".into());
        }
        trace.step("face, cloth", m, r, Some(&clip));
        let found = self.judge(&clip, person.as_ref(), &at, &plan);
        trace.step("check", m, r, None);
        let score = strange + found.iter().map(|p| p.weight()).sum::<f32>();
        let keys = at.seconds(clip.fps);
        Ok(Made { clip, chains, found, notes, score, take: 0, takes: Vec::new(), source: String::new(), keys })
    }

    /// Style comes first: feet, flight and cloth are worked out for the rhythm that will be seen.
    fn pace(&self, clip: &mut Clip, contacts: &mut [[bool; 2]]) -> Paced {
        let Set { m, r, s, w, keys, .. } = *self;
        let mut marks: Vec<usize> = keys
            .iter()
            .map(|k| (((k.t - keys[0].t) * fill::FPS).round() as usize).min(clip.frames.len() - 1))
            .collect();
        let styled =
            style::act(m, r, clip, contacts, &marks, &keys.iter().map(|k| k.accent).collect::<Vec<_>>(), &w.style);
        // The keys between the accents have moved, and everything that is told by them goes along.
        let (mut moved, mut mood, mut breath) = (
            keys.to_vec(),
            s.mood.clone(),
            if s.off.breath { life::none() } else { s.breath.clone().unwrap_or_else(|| life::with_accents(keys)) },
        );
        if let Some((now, _)) = &styled {
            let start = keys[0].t;
            for (k, f) in moved.iter_mut().zip(now) {
                k.t = start + *f as f32 / fill::FPS;
            }
            let warp = |t: f32| {
                let i = keys.partition_point(|k| k.t <= t).clamp(1, keys.len() - 1);
                let (a, b) = (keys[i - 1].t, keys[i].t);
                if t < a || t > b { t } else { moved[i - 1].t + (t - a) / (b - a) * (moved[i].t - moved[i - 1].t) }
            };
            if let Some(f) = &mut mood {
                f.warp(&warp);
            }
            for b in &mut breath {
                b.t = warp(b.t);
            }
            marks.clone_from(now);
        }
        for b in &mut breath {
            b.t -= moved[0].t;
        }
        Paced { keys: moved, marks, mood, breath, said: styled.map(|x| x.1) }
    }

    /// The wishes of the keys for this body, and what a recorded person or nobody at all adds to them.
    fn plan(
        &self,
        mo: &motion::Motion,
        clip: &mut Clip,
        p: &Paced,
        start: Option<[f32; 2]>,
        chest: &[Quat],
    ) -> whole::Plan {
        let Set { m, r, s, held, w, body, fields, alone, .. } = *self;
        let (keys, marks, recorded) = (&p.keys, &p.marks, !mo.near.is_empty());
        let mut plan = whole::plan(
            m,
            r,
            keys,
            marks,
            start.map_or(Vec3::from(mo.root[0]), |s| Vec3::new(s[0], 0.0, s[1])),
            held,
            false,
        );
        if recorded {
            plan.set_down(m, r, clip, marks);
        }
        if let (Some(x), Some(node)) = (&s.thing, held) {
            plan.second = whole::Second::of(m, r, x, node);
        }
        for a in plan.axes.iter_mut().filter(|a| Some(a.bone) == r.get("chest")) {
            if let Some(q) = chest.get(a.frame) {
                a.to = *q * a.to;
            }
        }
        plan.lays = whole::lays(m, r, body, keys, marks);
        if recorded && p.said.is_none() {
            plan.sides = crate::near::sides(m, r, &mo.near);
            plan.rests = crate::rest::plan(m, r, clip, &mo.down);
            plan.rests_give_way(m, (0.3 * fill::FPS) as usize);
            plan.heels_up(m, r, clip);
            plan.over.clone_from(&mo.over);
            let rest = crate::limb::World::of(m, &m.rest());
            let k = motion::size(r, mo, &|b| rest.at(b)) / r.hip_height;
            let (near, pelvis) = ((0.3 * fill::FPS) as usize, mo.root.iter().map(|x| x[1] * k).collect::<Vec<f32>>());
            plan.over_lets_jump(r, &pelvis, (0.5 * fill::FPS) as usize, marks);
            plan.over_gives_way(near, marks);
        }
        clip.origin.carried = plan.walls.iter().map(|x| [x.from, x.to].map(|f| f as f32 / fill::FPS)).collect();
        for b in &mut clip.origin.room {
            let Some(node) = m.room.iter().find(|x| x.name == b.name).map(|x| x.node) else { continue };
            b.held = plan
                .lays
                .iter()
                .filter(|l| l.2.thing == Some(node))
                .map(|l| {
                    (
                        l.0 as f32 / fill::FPS,
                        l.1 as f32 / fill::FPS,
                        if Some(l.2.hand) == r.get("hand.l") { 'l' } else { 'r' },
                    )
                })
                .collect();
        }
        // An arm that hangs is a pendulum: it stays behind when the shoulder goes, and comes to rest after it.
        for side in ["l", "r"] {
            let (Some(hand), Some(arm)) = (r.get(&format!("hand.{side}")), r.get(&format!("arm.{side}"))) else {
                continue;
            };
            if !plan.lays.iter().any(|l| l.2.hand == hand && l.2.hangs.is_some()) {
                continue;
            }
            let path: Vec<Vec3> = clip.frames.iter().map(|p| crate::limb::World::of(m, p).at(arm)).collect();
            let unit = r.unit();
            let off = crate::soft::swing(&path, clip.fps, 0.95 / unit.max(0.1).sqrt() * r.metre.sqrt(), 0.3, s.round);
            plan.sway
                .push((hand, off.into_iter().map(|v| (v.with_y(0.0) * 0.6).clamp_length_max(0.06 * unit)).collect()));
        }
        plan.why = w.why.map(|(bone, t)| (bone, ((t * clip.fps).round() as usize).min(clip.frames.len() - 1)));
        if recorded {
            plan.goes_on(m, clip, marks, r);
        }
        if alone {
            plan.step(keys, marks, clip.fps, r.hip_height, &balance::flies(m, r, clip));
        }
        plan.within_reach(m, r, clip, body, fields);
        plan
    }

    /// Nobody makes steps that no key speaks of.
    fn walks(&self, keys: &[Key]) -> Option<String> {
        if !self.alone {
            return None;
        }
        for w in keys.windows(2) {
            let (Some(a), Some(b)) = (w[0].hips, w[1].hips) else { continue };
            let far = (a[0] - b[0]).hypot(a[2] - b[2]);
            if far > 0.35 && w[1].foot_l.is_none() && w[1].foot_r.is_none() && a[1].max(b[1]) < 1.05 {
                return Some(format!(
                    "from {:.2} to {:.2} s the body goes {far:.1} m and no key says where the feet step; without the motion brain nobody makes the \
                     steps: say \"foot.l\" and \"foot.r\" in keys on the way, or take a recorded person (untpose example walking)",
                    w[0].t, w[1].t
                ));
            }
        }
        None
    }

    /// Wrists that hold nothing and lie on nothing follow the arm.
    fn wrists(&self, clip: &mut Clip, at: &Paced, plan: &whole::Plan) {
        let Set { m, r, s, .. } = *self;
        let (keys, marks) = (&at.keys, &at.marks);
        let holds = |side: char, _f: usize| s.thing.as_ref().is_some_and(|p| p.second.is_some() || p.hand == side);
        let hangs = |side: char, f: usize| {
            keys.iter().zip(marks).any(|(k, at)| {
                at.abs_diff(f) < 3 && if side == 'l' { &k.touch_l } else { &k.touch_r }.as_deref() == Some(places::REST)
            })
        };
        life::supple(m, r, clip, keys, marks, &|side, f| {
            holds(side, f)
                || !hangs(side, f)
                    && plan
                        .lays
                        .iter()
                        .any(|l| f + 2 >= l.0 && f <= l.1 + 2 && Some(l.2.hand) == r.get(&format!("hand.{side}")))
        });
    }

    fn face(
        &self,
        take: usize,
        clip: &mut Clip,
        p: &Paced,
        plan: &whole::Plan,
        lips: &[[f32; 2]],
    ) -> Result<Vec<String>, String> {
        let Set { m, r, s, w, .. } = *self;
        let keys = &p.keys;
        let mut f = p.mood.clone().unwrap_or_default();
        f.still |= s.off.blink;
        // Everybody blinks at other moments, and nobody in the middle of a blow.
        f.seed = f
            .seed
            .wrapping_add(w.fill.seed.wrapping_mul(7919))
            .wrapping_add(take as u64 * 104_729)
            .wrapping_add((r.height / r.metre * 1000.0) as u64 * 31 + m.nodes.len() as u64);
        f.quiet = keys.iter().filter(|k| k.accent.is_some_and(|a| a >= 0.3)).map(|k| (k.t - 0.3, k.t + 0.35)).collect();
        f.shift(-keys[0].t);
        let seen = whole::sight(m, clip, plan);
        face::act(m, r, clip, &f, lips, &seen)
    }

    /// The flaws that are left, each with the key it belongs to instead of leaving it to the reader to count.
    fn judge(&self, clip: &Clip, person: Option<&Clip>, at: &Paced, plan: &whole::Plan) -> Vec<check::Problem> {
        let Set { m, r, s, body, alone, .. } = *self;
        let (keys, when) = (&at.keys, at.seconds(clip.fps));
        let mut found = check::run(m, r, clip, body);
        if let Some(p) = person.filter(|_| at.said.is_none()) {
            found.extend(crate::near::astray(m, r, clip, p, &|side, f| {
                if side == 2 {
                    keys.iter().all(|k| k.look.is_none() && k.head.is_none())
                } else {
                    !plan
                        .lays
                        .iter()
                        .any(|l| f + 10 >= l.0 && f <= l.1 + 10 && Some(l.2.hand) == r.get(["hand.l", "hand.r"][side]))
                        && !plan.points.iter().any(|x| x.frame.abs_diff(f) < 10 && x.name.contains([".l", ".r"][side]))
                }
            }));
        }
        for p in &mut found {
            let t = p.frame as f32 / clip.fps;
            // One idea, one take: another number to start from gives the same again.
            if alone || person.is_some() {
                p.hint = p.hint.replace(", or take another --seed", "").replace(" or take another --seed", "");
            }
            // A style moves the keys; the one meant is found by the time that was written.
            if let Some((i, near)) = when.iter().enumerate().min_by(|a, b| (a.1 - t).abs().total_cmp(&(b.1 - t).abs()))
            {
                p.hint = p.hint.replace(
                    "the nearest key",
                    &if (near - t).abs() < 0.6 {
                        format!("the key at {:.2} s", s.keys.get(i).map_or(near + keys[0].t, |k| k.t))
                    } else {
                        format!("a key of its own at {:.2} s", t + keys[0].t)
                    },
                );
            }
        }
        found
    }
}

impl Paced {
    /// Where the keys are in the clip, in its seconds.
    fn seconds(&self, fps: f32) -> Vec<f32> {
        self.marks.iter().map(|k| *k as f32 / fps).collect()
    }
}

/// Hand shapes named in the keys, blended in between. Unnamed hands stay relaxed, or as they were recorded.
pub fn hands(m: &Model, r: &Rig, c: &mut Clip, keys: &[Key], recorded: bool) -> Res<()> {
    for s in ['l', 'r'] {
        if recorded && keys.iter().all(|k| if s == 'l' { &k.grip_l } else { &k.grip_r }.is_none()) {
            continue;
        }
        let Some(h) = Hand::of(m, r, s) else { continue };
        let mut last = if r.things.iter().any(|t| t.side == s) { "as drawn" } else { "relaxed" }.to_owned();
        let mut shapes: Vec<Pose> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut thumb = None;
        for k in keys {
            if let Some(g) = if s == 'l' { &k.grip_l } else { &k.grip_r } {
                last = g.clone();
            }
            // The same hand around the same thing is worked out once.
            let known = names.iter().position(|n| *n == last);
            names.push(last.clone());
            if let Some(i) = known {
                shapes.push(shapes[i].clone());
                continue;
            }
            let mut p = m.rest();
            if last != "as drawn" {
                h.take_after(m, &mut p, &last, r.metre, &mut thumb)?;
            }
            shapes.push(p);
        }
        let bones: Vec<usize> = r
            .roles
            .iter()
            .filter(|(n, _)| {
                n.ends_with(&format!(".{s}"))
                    && ["thumb", "index", "middle", "ring", "little"].iter().any(|f| n.starts_with(f))
            })
            .map(|x| *x.1)
            .collect();
        for (f, p) in c.frames.iter_mut().enumerate() {
            let t = f as f32 / c.fps + keys[0].t;
            let i = keys.partition_point(|k| k.t <= t + 1e-4).clamp(1, keys.len().max(2) - 1) - 1;
            let j = (i + 1).min(keys.len() - 1);
            let u = if i == j { 0.0 } else { ((t - keys[i].t) / (keys[j].t - keys[i].t)).clamp(0.0, 1.0) };
            let u = crate::limb::smooth(u);
            for &b in &bones {
                p.local[b].r = shapes[i].local[b].r.slerp(shapes[j].local[b].r, u);
            }
        }
    }
    Ok(())
}

/// Keys may speak of a hand that this body has not got: nothing in them can move it, and whoever wrote them has to hear that.
fn lacks(r: &Rig, keys: &[Key]) -> Option<String> {
    let said = |f: &dyn Fn(&Key) -> bool| keys.iter().any(f);
    let any = |all: &[bool]| all.contains(&true);
    let left = |k: &Key| {
        any(&[k.hand_l.is_some(), k.touch_l.is_some(), k.elbow_l.is_some()])
            || any(&[k.fingers_l.is_some(), k.palm_l.is_some(), k.grip_l.is_some()])
    };
    let right = |k: &Key| {
        any(&[k.hand_r.is_some(), k.touch_r.is_some(), k.elbow_r.is_some(), k.blade.is_some()])
            || any(&[k.fingers_r.is_some(), k.palm_r.is_some(), k.grip_r.is_some()])
    };
    let wanted = [
        ("head", said(&|k| k.head.is_some() || k.look.is_some())),
        ("chest", said(&|k| k.chest_yaw.is_some() || k.chest_lean.is_some() || k.chest_side.is_some())),
        ("hand.l", said(&left)),
        ("hand.r", said(&right)),
        ("foot.l", said(&|k| k.foot_l.is_some() || k.knee_l.is_some())),
        ("foot.r", said(&|k| k.foot_r.is_some() || k.knee_r.is_some())),
    ];
    let gone: Vec<&str> = wanted.iter().filter(|x| x.1 && r.get(x.0).is_none()).map(|x| x.0).collect();
    (!gone.is_empty()).then(|| {
        format!(
            "this body has no {}: what the keys say about that is not to be seen; `untpose rig` tells what it has{}",
            gone.join(", no "),
            if r.legs.len() > 2 { ", and `untpose walk` moves its legs" } else { "" }
        )
    })
}

#[cfg(test)]
mod tests {
    /// A dog was given the keys of a person, and nobody said that it has no hands (#17).
    #[test]
    fn keys_for_a_hand_that_is_not_there_are_told() {
        let keys: Vec<super::Key> =
            serde_json::from_str(r#"[{"t":0,"hand.r":[-0.3,1.0,0.3],"foot.l":{"at":[0.1,0]}},{"t":1,"look":[0,1,2]}]"#)
                .unwrap();
        let note = super::lacks(&crate::demo::body("dog").1, &keys).expect("nobody says it");
        assert!(note.contains("no hand.r, no foot.l:") && note.contains("untpose walk"), "{note}");
        assert!(super::lacks(&crate::demo::body("person").1, &keys).is_none());
    }

    use super::*;
    use crate::limb::World;

    /// The whole way from keys to a motion, on the plain body and without a net.
    fn played(text: &str) -> (Model, Rig, Made) {
        played_by("person", text)
    }
    fn played_by(who: &str, text: &str) -> (Model, Rig, Made) {
        let (mut m, r) = crate::demo::body(who);
        let mut s = Script::parse(text.as_bytes()).unwrap();
        let brain = s.record("keys.json").unwrap().unwrap_or(fill::Brain::Nobody);
        s.furnish(&mut m, &r).unwrap();
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        places::find(&m, &r, &mut s.keys).unwrap();
        let wish = Wish {
            style: Style::default(),
            why: None,
            take: None,
            fill: fill::Options { seed: 1, takes: 1, steps: 1, follow: 1.0, brain, round: false },
        };
        let made = make(
            &m,
            &r,
            &s,
            None,
            &wish,
            &body,
            &fields,
            &Trace { on: false, at: std::sync::Mutex::new(std::time::Instant::now()) },
        )
        .unwrap();
        (m, r, made)
    }

    /// A loop is calculated with a piece of itself in front, and the notes about hands that touch something counted that piece as well.
    #[test]
    fn a_note_about_a_touch_names_the_moment_of_the_key() {
        for round in ["\"loop\":3.0,", ""] {
            let feet = r#""foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}"#;
            let knee = format!(r#""hips":[0,1,0],"touch.r":"knee","chest_lean":-20,{feet}"#);
            let (_, _, made) = played(&format!(
                r#"{{{round}"keys":[{{"t":0,{feet}}},{{"t":1,{knee}}},{{"t":1.4,{knee}}},{{"t":2.2,{feet}}}]}}"#
            ));
            let told = made.notes.iter().find(|n| n.contains("too short for the place it should touch"));
            assert!(told.is_some_and(|n| n.contains("at 1.00 s")), "{round} {:#?}", made.notes);
        }
    }

    /// A foot that slides or turns on its ball stands nowhere, and was left to hang in the air where the person had it on the ground.
    #[test]
    fn a_foot_that_slides_on_the_ground_is_on_it() {
        let file = r#"{"file":"people:limping"}"#;
        let (m, r, made) = played_by("man", &format!(r#"{{"recording":{file}}}"#));
        let mo = crate::record::read(&serde_json::from_str(file).unwrap(), fill::FPS).unwrap();
        let mut seen = 0;
        for (f, p) in made.clip.frames.iter().enumerate().take(mo.over.len()) {
            let w = World::of(&m, p);
            for sole in feet::soles(&m, &r).iter().filter(|s| mo.over[f][s.side] < 0.02 && !mo.contacts[f][s.side]) {
                let high = sole.lowest(&w) / r.hip_height;
                assert!(high < 0.06, "frame {f}: the foot hangs {high:.3} of the height of the pelvis over the ground");
                seen += 1;
            }
        }
        assert!(seen > 20, "{seen}");
    }

    /// Who starts back stands on the balls of the feet, and who throws a cross on that of the rear one. The heel came down, for only the ball was held.
    #[test]
    fn a_heel_that_was_up_in_the_recording_is_up() {
        let file = r#"{"file":"people:surprised"}"#;
        let (m, r, made) = played_by("man", &format!(r#"{{"recording":{file}}}"#));
        let mo = crate::record::read(&serde_json::from_str(file).unwrap(), fill::FPS).unwrap();
        let raw = crate::motion::apply(&m, &r, &mo, "raw").unwrap();
        for sole in feet::soles(&m, &r) {
            let up = |p: &Pose| {
                let w = World::of(&m, p);
                (sole.heel_at(&w).y - sole.ball_at(&w).y) / r.unit()
            };
            let (mut person, mut body, mut n) = (0.0, 0.0, 0.0);
            for f in (0..raw.frames.len()).filter(|f| mo.contacts[*f][sole.side]) {
                person += up(&raw.frames[f]) - up(&m.rest());
                body += up(&made.clip.frames[f]) - up(&m.rest());
                n += 1.0;
            }
            assert!(person / n > 0.04, "{}", person / n);
            assert!(body > 0.7 * person, "side {}: {:.3} instead of {:.3}", sole.side, body / n, person / n);
        }
    }

    /// Without a net a foot still walks: it leaves the ground, goes over it and is set down, while the other one stands.
    #[test]
    fn a_foot_is_set_down_and_not_dragged() {
        let (m, r, made) = played(
            r#"{"keys":[{"t":0,"hips":[0,0.98,0],"foot.l":{"at":[0.1,0.02]},"foot.r":{"at":[-0.1,0.02]}},{"t":0.8,"hips":[0,0.96,0.25],"foot.l":{"at":[0.1,0.02]},"foot.r":{"at":[-0.1,0.5]}},{"t":1.4,"hips":[0,0.96,0.28],"foot.l":{"at":[0.1,0.02]},"foot.r":{"at":[-0.1,0.5]}}]}"#,
        );
        let foot = |f: usize, s: &str| World::of(&m, &made.clip.frames[f]).at(r.roles[s]) / r.hip_height;
        let high = (4..22).map(|f| foot(f, "foot.r").y - foot(0, "foot.r").y).fold(0.0, f32::max);
        assert!((0.05..0.3).contains(&high), "the foot goes {high:.2} up");
        assert!(
            (foot(24, "foot.r").z - foot(0, "foot.r").z - 0.48).abs() < 0.05
                && (foot(24, "foot.r").y - foot(0, "foot.r").y).abs() < 0.03,
            "{:?}",
            foot(24, "foot.r")
        );
        for f in 0..42 {
            assert!(
                (foot(f, "foot.l") - foot(0, "foot.l")).with_y(0.0).length() < 0.03,
                "the other foot slips in frame {f}"
            );
        }
    }

    /// The lowest the pelvis gets, as a part of its height.
    fn lowest(r: &Rig, m: &Model, made: &Made) -> f32 {
        made.clip.frames.iter().map(|p| World::of(m, p).at(r.roles["hips"]).y / r.hip_height).fold(f32::MAX, f32::min)
    }

    /// A foot that reached across the other leg and comes back lands under its own hip, and the legs do not stay wound around each other. They did: below
    /// the knees the nearest way out was taken, that held them crossed, and the pelvis sank by a foot and a half.
    #[test]
    fn legs_that_crossed_come_back_apart() {
        for who in ["person", "man"] {
            let (m, r, made) = played_by(
                who,
                r#"[{"t":0,"hips":[0,0.95,0],"foot.l":{"at":[0.1,-0.1]},"foot.r":{"at":[-0.1,0.2]}},{"t":0.35,"hips":[0,1.1,0.9],"foot.l":{"at":[0.45,1.1],"up":0.55,"side":90}},{"t":0.55,"hips":[0,1.2,1.4],"foot.l":{"at":[0.45,1.1],"up":0.55,"side":90}},{"t":0.75,"hips":[0,1.22,2.0],"foot.r":{"at":[0.45,2.2],"up":0.7,"side":90}},{"t":0.95,"hips":[0,1.18,2.5],"foot.r":{"at":[0.45,2.2],"up":0.7,"side":90}},{"t":1.35,"hips":[-0.2,0.9,3.4],"foot.l":{"at":[-0.1,3.5]},"foot.r":{"at":[-0.3,3.3]}},{"t":1.7,"hips":[-0.2,0.97,3.4],"foot.l":{"at":[-0.1,3.5]},"foot.r":{"at":[-0.3,3.3]}}]"#,
            );
            // No key asks for less than 0.9, so no frame may sink much below that, on the way down either.
            let low = lowest(&r, &m, &made);
            assert!(low > 0.8, "{who}: the pelvis sinks to {low:.2} of its height");
            let w = World::of(&m, made.clip.frames.last().unwrap());
            let left = r.facing() * Vec3::X;
            for x in ["shin", "foot"] {
                let far = (w.at(r.roles[format!("{x}.l").as_str()]) - w.at(r.roles[format!("{x}.r").as_str()]))
                    .dot(left)
                    / r.metre;
                assert!(far > 0.05, "{who}: {x}.l ends {far:.2} m left of the other one");
            }
        }
    }

    /// Along a beam both feet are on one line, on a catwalk each comes down beyond it. No side is told by where they stand, and each still goes past the
    /// other on the side of its own hip. The nearest way out wound them around each other, a side told by how far they are across changed in the middle of
    /// a step, and the pelvis sank by a quarter of its height or the whole body fell.
    #[test]
    fn a_step_along_one_line_does_not_tangle() {
        for (who, high, step, beyond) in [
            ("person", 0.93, 0.3, 0.0),
            ("man", 0.93, 0.3, 0.0),
            ("man", 0.98, 0.4, 0.0),
            ("person", 0.98, 0.6, 0.0),
            ("man", 0.93, 0.4, -0.01),
            ("person", 0.98, 0.6, -0.01),
            ("man", 0.96, 0.3, 0.025),
            ("man", 0.96, 0.45, 0.025),
            ("person", 0.96, 0.45, 0.035),
            ("man", 0.96, 0.45, 0.05),
            ("man", 0.96, 0.3, 0.065),
            ("man", 0.96, 0.45, 0.08),
        ] {
            let keys: Vec<String> = (0..4).map(|i| {
                let (z, front) = (i as f32 * step, i % 2 == 0);
                let foot = |ahead: bool| z + if ahead { 0.5 } else { -0.5 } * step;
                format!(r#"{{"t":{},"hips":[0,{high},{z}],"foot.l":{{"at":[-{beyond},{}]}},"foot.r":{{"at":[{beyond},{}]}}}}"#, i as f32 * 0.55, foot(!front), foot(front)).replace("--", "")
            }).collect();
            let (m, r, made) = played_by(who, &format!("[{}]", keys.join(",")));
            let low = lowest(&r, &m, &made);
            assert!(
                low > high - 0.07,
                "{who}, step {step} at {high}, {beyond} beyond the line: the pelvis sinks to {low:.2} of its height"
            );
        }
    }

    /// Somebody stands with crossed ankles: a foot from just behind the other one is put down across it, a hand's breadth ahead, and stays there. It went
    /// past the other foot, so it was told to stay on its own side until it stood, and as it could not the leg turned the foot out by 40 to 90 degrees. Put
    /// further across, the thighs lie over each other too: told to stay apart they threw the body to the ground.
    #[test]
    fn a_foot_put_down_across_the_other_one_stays_as_it_was() {
        for (who, behind, beyond, ahead) in [
            ("man", 0.05, 0.08, 0.15),
            ("man", 0.1, 0.12, 0.12),
            ("person", 0.1, 0.05, 0.15),
            ("person", -0.05, 0.1, 0.15),
            ("person", 0.0, 0.15, 0.18),
            ("man", 0.08, 0.15, 0.18),
            // Not from beside the other foot but at the end of a step, and hardly past it: whoever went around it there crossed the legs once more while standing.
            ("man", 0.3, 0.12, 0.04),
            ("person", 0.3, 0.12, 0.05),
        ] {
            let (right, before) =
                (r#""foot.r":{"at":[-0.1,0]}"#, format!(r#""foot.l":{{"at":[0.1,-{behind}]}}"#).replace("--", ""));
            let across =
                format!(r#""hips":[-0.08,0.96,{}],"foot.l":{{"at":[-{},{ahead}]}}"#, ahead / 2.0, 0.1 + beyond);
            let keys = format!(
                r#"[{{"t":0,"hips":[0,0.98,0],{before},{right}}},{{"t":0.4,"hips":[-0.05,0.97,0],{before},{right}}},{{"t":0.8,{across},{right}}},{{"t":1.8,{across},{right}}},{{"t":2.4,"hips":[0,0.98,0],{before},{right}}}]"#
            );
            let (m, r, made) = played_by(who, &keys);
            let low = lowest(&r, &m, &made);
            assert!(
                low > 0.88,
                "{who}, from {behind} behind to {ahead} ahead, {beyond} beyond the other foot: the pelvis sinks to {low:.2} of its height"
            );
            let way = |f: usize, s: &str| World::of(&m, &made.clip.frames[f]).rot(r.roles[s]);
            for s in ["foot.l", "foot.r"] {
                let turned = |f: usize| {
                    let v = way(f, s) * way(0, s).inverse() * r.forward;
                    v.with_y(0.0).angle_between(r.forward).to_degrees()
                };
                let most = [0.9, 1.2, 1.7]
                    .map(|t: f32| turned((t * made.clip.fps).round() as usize))
                    .into_iter()
                    .fold(0.0, f32::max);
                assert!(
                    most < 28.0,
                    "{who}, from {behind} behind to {ahead} ahead, {beyond} beyond the other foot: {s} turns by {most:.0} degrees"
                );
                let at = |t: f32| World::of(&m, &made.clip.frames[(t * made.clip.fps).round() as usize]).at(r.roles[s]);
                let far =
                    [1.0, 1.2, 1.4, 1.7].map(|t| at(t).distance(at(0.9)) / r.metre).into_iter().fold(0.0, f32::max);
                assert!(
                    far < 0.04,
                    "{who}, from {behind} behind to {ahead} ahead, {beyond} beyond the other foot: {s} goes {far:.2} m while it stands"
                );
            }
        }
    }

    /// What carries the body besides the ground is known to whoever opens the file, in the seconds of the clip that is in it.
    #[test]
    fn a_wall_goes_into_the_file_and_stays_at_its_time() {
        let (_, _, made) = played_by(
            "person",
            r#"{"keys":[{"t":0,"hips":[0,1.0,0],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":0.5,"hips":[0,1.05,0],"foot.l":{"at":[0.4,0.1],"up":0.5,"side":90}},{"t":0.8,"hips":[0,1.05,0],"foot.l":{"at":[0.4,0.1],"up":0.5,"side":90}},{"t":1.2,"hips":[0,1.0,0.3],"foot.l":{"at":[0.1,0.3]},"foot.r":{"at":[-0.1,0.3]}}]}"#,
        );
        let (m, _) = crate::demo::body("person");
        let file = |x: &str| std::env::temp_dir().join(format!("untpose-wall-{x}-{}.glb", std::process::id()));
        let (body, out) = (file("body"), file("out"));
        crate::demo::write("person", &body).unwrap();
        crate::export::save(&body, &out, &m, std::slice::from_ref(&made.clip)).unwrap();
        let mut back = Model::open(&out, false).unwrap().clips.remove(0);
        let _ = (std::fs::remove_file(body), std::fs::remove_file(out));
        let carried = back.origin.carried.clone();
        assert!(carried.iter().any(|x| x[0] <= 0.55 && x[1] >= 0.75), "{carried:?}");
        assert_eq!(carried, made.clip.origin.carried);
        // Three tenths are cut away, and the rest becomes a clip of its own.
        back.begin = (0.3 * back.fps) as usize;
        back.starts_anew();
        assert!(back.origin.carried.iter().zip(&carried).all(|(now, was)| (was[0] - now[0] - 0.3).abs() < 0.02));
    }

    /// Two ways to tell a jump that went wrong at once: by the pelvis alone in a recording, where the feet were held as low as the recorded person had them,
    /// and over the seam of a loop, where only half of it is in the clip.
    #[test]
    fn a_jump_is_known_however_it_is_told() {
        for top in [1.25, 1.45] {
            let (.., made) = played_by(
                "person",
                &format!(
                    r#"{{"recording":{{"file":"people:greeting","to":3}},"keys":[{{"t":1.0,"hips":[0,0.85,0]}},{{"t":1.3,"hips":[0,{top},0]}},{{"t":1.6,"hips":[0,0.85,0]}}]}}"#
                ),
            );
            let missed: Vec<&String> = made.notes.iter().filter(|n| n.contains("hips at")).collect();
            assert!(missed.is_empty(), "{missed:?}");
        }
        let (.., made) = played_by(
            "person",
            r#"{"loop":true,"keys":[{"t":0,"hips":[0,1.4,0]},{"t":0.15,"hips":[0,0.85,0],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":0.65,"hips":[0,0.8,0],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":1.05,"hips":[0,0.95,0],"foot.l":{"at":[0.1,0]},"foot.r":{"at":[-0.1,0]}},{"t":1.2,"hips":[0,1.4,0]}]}"#,
        );
        assert!(made.notes.iter().any(|n| n.contains("as fast as on Earth")), "{:?}", made.notes);
    }

    /// On hands and knees the shins stick up behind the body, and the feet, crossed there, change places. They stay as the recorded person has them. They
    /// were taken for a step, and each part of a leg had a side of its own: a thigh that was not across the other foot sent it out while the shins were
    /// held crossed, and one leg went around the other and under the body.
    #[test]
    fn feet_crossed_in_the_air_stay_crossed() {
        // From 5.2 to 5.6 s the left foot of the person is 9 to 14 cm to the right of the other one: how far to the left it comes at the most.
        let left = |who: &str, from: f32, to: f32| {
            let (m, r, made) =
                played_by(who, &format!(r#"{{"recording":{{"file":"people:collapsing","from":{from},"to":{to}}}}}"#));
            let [hips, feet] = ["thigh", "foot"].map(|x| ["l", "r"].map(|s| r.roles[format!("{x}.{s}").as_str()]));
            let apart = |p: &Pose| {
                let w = World::of(&m, p);
                let left = w.at(hips[0]) - w.at(hips[1]);
                (w.at(feet[0]) - w.at(feet[1])).dot(Vec3::new(left.x, 0.0, left.z).normalize()) / r.metre
            };
            let [a, z] = [5.2, 5.6].map(|t: f32| ((t - from) * made.clip.fps).round() as usize);
            made.clip.frames[a..=z].iter().map(apart).fold(f32::MIN, f32::max)
        };
        let far = left("person", 4.6, 7.0);
        assert!(far < 0.03, "the left foot of the person comes out {far:.2} m to the left of the right one");
        // In wide trousers one start in five or six goes wrong, 8 of 48, and which one depends on how a computer rounds: of three starts two did on Linux.
        let far: Vec<f32> = (0..8).into_par_iter().map(|k| left("man", 3.7 + 0.13 * k as f32, 6.4)).collect();
        assert!(far.iter().filter(|x| **x < 0.03).count() > 4, "the left foot of the man comes out by {far:.2?} m");
    }

    /// The same person on hands and knees: the shins are crossed behind the body, the thighs stand side by side. When they were let go together with the
    /// shins the legs of a body in wide trousers slid out from under it, and it lay flat. The fall is quick and is not smoothed any more: 0.74 at the least now.
    #[test]
    fn thighs_with_room_between_them_keep_it() {
        let (m, r, made) = played_by("man", crate::guide::example("collapsing").unwrap());
        for f in [4.3, 4.5, 4.7].map(|t: f32| (t * made.clip.fps).round() as usize) {
            for s in ["l", "r"] {
                let w = World::of(&m, &made.clip.frames[f]);
                let down = (w.at(r.roles[&format!("thigh.{s}")]) - w.at(r.roles[&format!("shin.{s}")])).normalize().y;
                assert!(down > 0.65, "thigh.{s} in frame {f}: {down:.2} of it goes down to the knee");
            }
        }
    }

    /// Somebody lies down, and half way there the toes of one foot are over the other one while the shins stay side by side. When that crossed the whole leg
    /// the shins tangled, and as a standing foot has one place the body stood on crossed feet from the first frame on.
    #[test]
    fn toes_over_the_other_foot_do_not_cross_the_legs() {
        let (m, r, made) = played_by("man", crate::guide::example("lying-down").unwrap());
        for f in [0, 8, 16] {
            let w = World::of(&m, &made.clip.frames[f]);
            let left = (w.at(r.roles["thigh.l"]) - w.at(r.roles["thigh.r"])).with_y(0.0).normalize();
            let apart = (w.at(r.roles["foot.l"]) - w.at(r.roles["foot.r"])).dot(left) / r.hip_height;
            assert!(apart > 0.08, "the feet are {apart:.2} apart in frame {f}");
        }
    }

    /// The knee lifts the skirt against an arm that lies on the belly. The arm made room for it and went into the belly.
    #[test]
    fn an_arm_makes_no_room_for_a_skirt_in_the_body() {
        let high = r#""touch.r":"belly","foot.r":{"at":[-0.1,0.35],"up":0.75}"#;
        let keys = format!(
            r#"{{"keys":[{{"t":0,"touch.r":"belly","foot.r":{{"at":[-0.1,0]}}}},{{"t":0.5,{high}}},{{"t":1,{high}}}]}}"#
        );
        let (_, _, made) = played_by("dancer", &keys);
        let deep: Vec<String> = made
            .found
            .iter()
            .filter(|p| p.part.contains("arm") && p.into.as_ref().is_some_and(|x| x.contains("the body")))
            .map(|p| format!("{} {} {:.1} {}, {} frames", p.part, p.what, p.amount, p.unit, p.frames))
            .collect();
        assert!(deep.is_empty(), "{deep:?}");
    }

    /// The recorded hand hangs behind the thigh, the key lays it on the front. It was held behind and drawn to the front at once, and the arm of `person`
    /// turned over: the elbow came out 30 degrees past straight and the hand 144 degrees around the forearm (#14). Pushed to the front right through the
    /// thigh, the arms of `man` turned over instead: across both bones from 2.4 s on, straight out of the place from 2.6 s on.
    #[test]
    fn a_hand_laid_on_the_thigh_does_not_turn_the_arm_over() {
        for (who, from, to) in [("person", 0.9, 2.3), ("man", 2.4, 3.9), ("man", 2.6, 3.9)] {
            let (m, r, made) = played_by(
                who,
                &format!(
                    r#"{{"recording":{{"file":"people:limping","from":{from},"to":{to}}},"keys":[{{"t":0,"touch.r":"thigh"}},{{"t":{:.1},"touch.r":"thigh"}}]}}"#,
                    to - from
                ),
            );
            let [arm, fore, hand] = ["arm.r", "forearm.r", "hand.r"].map(|x| r.roles[x]);
            let rest = World::of(&m, &m.rest());
            let along = (rest.at(hand) - rest.at(fore)).normalize();
            for (f, p) in made.clip.frames.iter().enumerate() {
                let w = World::of(&m, p);
                let (upper, lower) = ((w.at(fore) - w.at(arm)).normalize(), (w.at(hand) - w.at(fore)).normalize());
                let out = (w.rot(arm) * r.hinge[&arm]).reject_from_normalized(upper).normalize();
                let past = upper.angle_between(lower).to_degrees()
                    * lower.reject_from_normalized(upper).normalize_or_zero().dot(out);
                assert!(past < 20.0, "{who} from {from} s: the elbow is {past:.0} degrees past straight in frame {f}");
                let turned = |b: usize| w.rot(b) * rest.rot(b).inverse();
                let q = turned(fore).inverse() * turned(hand);
                let twist = 2.0 * (q.xyz().dot(along) / q.w).atan().to_degrees();
                assert!(
                    twist.abs() < 100.0,
                    "{who} from {from} s: the hand is turned by {twist:.0} degrees around the forearm in frame {f}"
                );
            }
        }
    }

    /// Who is set down on a bench over a recording that stands bends the knees on the way and stays there from key to key.
    #[test]
    fn who_is_told_to_sit_does_not_stand_up_between_the_keys() {
        let feet = r#""foot.l":{"at":[0.12,0.1]},"foot.r":{"at":[-0.12,0.1]}"#;
        let (m, r, made) = played(&format!(
            r#"{{"recording":{{"file":"people:thinking","from":0,"to":3}},"room":[{{"name":"Bench","size":[1.4,0.45,0.42],"at":[0,-0.42]}}],"keys":[{{"t":0.3,"hips":[0,0.98,0],{feet}}},{{"t":1.3,"hips":[0,0.57,-0.34],{feet}}},{{"t":2.9,"hips":[0.03,0.57,-0.32],{feet}}}]}}"#
        ));
        let at = |f: usize, s: &str| World::of(&m, &made.clip.frames[f]).at(r.roles[s]) / r.hip_height;
        for f in 39..88 {
            assert!(at(f, "hips").y < 0.68, "the pelvis is at {:.2} in frame {f}", at(f, "hips").y);
        }
        // Half way down the knee is well in front of the line from the hip to the ankle.
        let (hip, knee, ankle) = (at(24, "thigh.l"), at(24, "shin.l"), at(24, "foot.l"));
        let bent = (knee - hip).angle_between(ankle - knee).to_degrees();
        assert!(bent > 35.0, "the knee is bent by {bent:.0} degrees only");
    }

    /// A box stays where it stands until hands are on it, and then it goes where they go: never up by itself, and never through the belly.
    #[test]
    fn what_is_lifted_goes_with_the_hands() {
        let (mut m, r) = crate::demo::body("person");
        let foot = r#""foot.l":{"at":[0.17,0.05],"yaw":14},"foot.r":{"at":[-0.17,0.05],"yaw":-14}"#;
        let hold = r#""touch.l":"Box:0.5:left","touch.r":"Box:0.5:right""#;
        let text = format!(
            r#"{{"room":[{{"name":"Box","size":[0.36,0.26,0.28],"at":[0,0.34],"path":[{{"t":1.35}},{{"t":1.95,"at":[0,0.42],"up":0.5}},{{"t":2.5,"at":[0,0.32],"up":0.88}}]}}],
            "keys":[{{"t":0,"hips":[0,0.99,-0.05],{foot},"touch.l":"rest","touch.r":"rest"}},{{"t":1.2,"hips":[0,0.42,-0.16],"hips_lean":30,"chest_lean":48,{foot},{hold}}},
            {{"t":1.45,"hips":[0,0.42,-0.16],"hips_lean":30,"chest_lean":48,{foot},{hold}}},{{"t":2.55,"hips":[0,0.98,-0.06],"chest_lean":-2,{foot},{hold}}},{{"t":3.2,"hips":[0,0.985,-0.06],{foot},{hold}}}]}}"#
        );
        let mut s = Script::parse(text.as_bytes()).unwrap();
        s.furnish(&mut m, &r).unwrap();
        let body = Body::of(&m, &r);
        let fields = Fields::of(&m, &r, &body);
        places::find(&m, &r, &mut s.keys).unwrap();
        let wish = Wish {
            style: Style::default(),
            why: None,
            take: None,
            fill: fill::Options { seed: 1, takes: 1, steps: 1, follow: 1.0, brain: fill::Brain::Nobody, round: false },
        };
        let made = make(
            &m,
            &r,
            &s,
            None,
            &wish,
            &body,
            &fields,
            &Trace { on: false, at: std::sync::Mutex::new(std::time::Instant::now()) },
        )
        .unwrap();
        let node = m.room[0].node;
        let at = |f: usize| made.clip.frames[f].local[node].t;
        assert!(at(38).distance(at(0)) < 0.005, "it moves before anybody lifts it");
        assert!(at(90).y > at(0).y + 0.5 * r.hip_height, "it stays on the ground");
        for f in [50, 60, 75, 90] {
            let w = World::of(&m, &made.clip.frames[f]);
            let block = m.room[0].now(&w).into_owned();
            for s in ["hand.l", "hand.r"] {
                let hand = r.get(s).unwrap();
                let near = body
                    .parts
                    .iter()
                    .filter(|p| p.bones.contains(&hand))
                    .flat_map(|p| &p.verts)
                    .map(|v| {
                        let mesh = &m.meshes[v.0 as usize];
                        let b = mesh.skin[v.1 as usize][0].0 as usize;
                        block.gap((w.m[b] * mesh.bind[b]).transform_point3(mesh.pos[v.1 as usize]))
                    })
                    .fold(f32::MAX, f32::min);
                assert!(near < 0.03, "{s} is {:.0} cm away from it in frame {f}", near * 100.0);
            }
        }
        for p in &made.found {
            assert!(p.into.as_deref() != Some("Box") || p.amount < 6.0, "{} {} Box {:.1}", p.part, p.what, p.amount);
        }
    }
}

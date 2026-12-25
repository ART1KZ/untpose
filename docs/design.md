# How it is built, and why so

For people and agents who want to change it. Every rule below was paid for with a mistake.

## The way of a motion

`make.rs` holds the whole way: keys → `fill.rs` asks the brain → `motion.rs` puts the answer on the model → `whole.rs` fits it → `face.rs`, `cloth.rs` → `check.rs` judges → the best take wins.

**The brain hears only what a key says.** Pinning a whole invented pose made it snap by 150 degrees to reach joints nobody had asked for. `solve::asked` decides what is told. The first and the last key also ask for an upright trunk, otherwise a motion begins bent.

**No guidance above 1.** Stronger guidance did not bring the motion closer to the keys, it only added glitches, and it costs three times as much.

## One calculation

`whole.rs` changes the whole clip at once. Unknown are the move of the pelvis and a small turn of every joint in every frame. Every wish is a row of a least squares system: a point that should be somewhere, a direction, a contact, the ground, the centre of mass on a parabola, a joint past its range. Two terms hold it together: stay near the source, and if you have to leave it, leave and come back smoothly (the second difference of the correction). A frame touches only two neighbours on each side, so the system is narrow and `band.rs` solves it in milliseconds. Sixteen rounds, because the world is not linear.

Seven separate repairs used to run one after another here. Each undid part of the one before. Do not add a repair after `whole::solve`; add a wish to it.

- **Contacts** come from `field.rs`: for each bone a small grid of distances to the skin it carries, measured once in the rest pose and kept on disk. A question costs nanoseconds.
- **Which side.** The nearest way out of an arm turns around in the middle of a crossing. For two limbs the direction is across both bones, taken anew every round, and only the sign is chosen for the whole crossing. A direction remembered in the room dragged a hand over the head.
- **Between frames** the body is looked at three times, so nothing slips through.
- **A wish that is just fulfilled** must not let everything spring back: contacts are held a few millimetres before they are reached, and later rounds also stay near the round before.
- **Feet.** A foot flies only when the body falls; otherwise one foot is on the ground. Lifting both by five centimetres is the easiest way to cheat a test for sliding, and it happened.

## Hair and cloth

`cloth.rs` moves chains of bones and feels the body at real points of the surface, corners and the middle of large triangles alike. A point close to its hinge has no lever and may not ask for a large turn. Strips around the waist are one skirt whatever bone the file ties them to; legs open it like an umbrella and never push strips against each other, arms press it from outside. A raised thigh comes out of the hip right where the strips are tied, and no turning frees the cloth there: the beginning of a strip is pushed off along the strip's own normal, then the opening is looked for again. Between two of its spots cloth is flat and skin is not, so it keeps 7 mm of air. Arms are moved last (`aside.rs`): legs lead, the skirt follows them, and an arm that hangs where the cloth has to be goes aside by up to 11 degrees; what the legs asked of the cloth is remembered, so laying it again is cheap.

`check` does not trust points alone: it cuts the skin of the legs with every triangle of the cloth and reports a slit somebody can see from outside (`shows through`).

Who gives way matters as much as how far. An arm in a leg moves the arm: once both moved alike, the leg was pushed into the other one, and a walk fell apart. Two legs that begin side by side stay in that order down to the knees; there is nothing to choose.

## The check

`check.rs` and `touch.rs` do not use the grids: they measure the real triangles, so the judge does not share the mistakes of the worker. A contact counts when a viewer could see it. Limits come from recordings of real fighters: what they do is not a flaw.

Test it from time to time with planted mistakes: a broken wrist, a floating body, one bad frame. It missed four of six the first time.

## Models of other people

They share one list of vertices between seventy pieces, tie a skirt to the thighs, hide trousers under transparent pixels and keep other data in the alpha channel. Try a change on several of them before you believe it.

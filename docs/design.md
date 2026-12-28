# How it is built, and why so

For people and agents who want to change it. Every rule below was paid for with a mistake.

## The way of a motion

`script.rs` reads what an agent wrote, and `make.rs` holds the whole way: keys → `fill.rs` asks the brain → `motion.rs` puts the answer on the model → `whole/` fits it → `face.rs`, `cloth.rs` → `check.rs` judges → the best take wins.

**The brain hears only what a key says.** Pinning a whole invented pose made it snap by 150 degrees to reach joints nobody had asked for. `solve::asked` decides what is told. Of a trunk nobody speaks about the sketch of the pose says that it is upright, otherwise a motion begins bent.

**No guidance above 1.** Stronger guidance did not bring the motion closer to the keys, it only added glitches, and it takes twice the time.

## One calculation

`whole/` changes the whole clip at once. Unknown are the move of the pelvis and a small turn of every joint in every frame. Every wish is a row of a least squares system: a point that should be somewhere, a direction, a contact, the ground, the centre of mass on a parabola, a joint past its range. Two terms hold it together: stay near the source, and if you have to leave it, leave and come back smoothly (the second difference of the correction). A frame touches only two neighbours on each side, so the system is narrow and `band.rs` solves it in milliseconds. It goes round after round, `ROUNDS` at most, because the world is not linear.

Its files are its steps: `plan.rs` says what the motion has to do; `setup.rs` finds out what stays the same and `rounds.rs` what changes from round to round, by which side things pass each other (`sides.rs`) among it; `wishes.rs` writes the rows, one function for every wish; `step.rs` solves them and decides how far to go; `report.rs` says what could not be fulfilled. A new wish is a function in `wishes.rs`.

Seven separate repairs used to run one after another here. Each undid part of the one before. Do not add a repair after `whole::solve`; add a wish to it.

Four things still come after it. The list is there to become shorter, not longer:

- `life::supple` lets loose wrists and fingers trail behind the arm. It is an addition, not a repair, and leaves a hand alone that lies on something or holds it.
- `fingers::give_way` opens fingers that ended in the body: the solve knows the hand, not every joint of every finger.
- `limb::close_loop` makes the last frame of a loop the first one to the last bit. The solve brings both ends nearly together.
- `aside::make_room` takes an arm out of a skirt, see below. The cloth is laid only when the legs are done, so nobody knows earlier where it will hang.

- **Contacts** come from `field.rs`: for each bone a small grid of distances to the skin it carries, measured once in the rest pose and kept on disk. A question costs nanoseconds.
- **Which side.** The nearest way out of an arm turns around in the middle of a crossing. For two limbs the direction is across both bones, taken anew every round, and only the sign is chosen for the whole crossing. A direction remembered in the room dragged a hand over the head.
- **Between frames** the body is looked at three times, so nothing slips through.
- **A wish that is just fulfilled** must not let everything spring back: contacts are held a few millimetres before they are reached, and later rounds also stay near the round before.
- **Feet.** A foot flies only when the body falls; otherwise one foot is on the ground. Lifting both by five centimetres is the easiest way to cheat a test for sliding, and it happened.

## Hair and cloth

`cloth.rs` moves strands of hair as chains of bones and feels the body at real points of the surface, corners and the middle of large triangles alike. A point close to its hinge has no lever and may not ask for a large turn.

A skirt was such a set of chains too, and no amount of care saved it: six strips cannot go around a thigh. Now it is a net of its own (`cloth/sheet.rs`), a knot every three centimetres, that hangs from the waist, does not stretch downwards, opens and closes like pleats and lies on skin, floor and furniture with friction. A knot remembers from which side it came to a leg, or in a squat the cloth ends up on the wrong side of the thigh. The bones are laid into the net afterwards, as close as such bones can come. Two people who did not know which was which took the net 33 times out of 38; it loses where a dress has very few strips and the squat is deep.

Arms are moved last (`aside.rs`): legs lead, the skirt follows them, and an arm that hangs where the cloth has to be goes aside by up to 11 degrees.

`check` does not trust points alone: it cuts the skin of the legs with every triangle of the cloth and reports a slit somebody can see from outside (`shows through`).

Who gives way matters as much as how far. An arm in a leg moves the arm: once both moved alike, the leg was pushed into the other one, and a walk fell apart. Two legs that begin side by side go past each other each on the side of its own hip. It does so until the motion before the solve has it across the other leg, from the moment they are over each other until they are side by side again (`feet::crossings`). That is asked three times, for the thighs, for the shins with them, and for the feet with all of it. With one answer for the whole leg somebody who lay down and took only the toes of one foot over the other got the shins tangled, and stood so from the first frame, for a standing foot has one place; with one for every pair of parts a thigh sent the other foot out while the shins were held crossed, and somebody on hands and knees got a leg under the body; and by the limit alone a leg that hovered around it changed sides to and fro. The thighs let go only where they have no room between them. On hands and knees they have it, eleven centimetres and more, while the shins behind the body are crossed, and let go they fell flat; with crossed ankles they have less than four, and held apart they threw the body to the ground. Across is not the same as past: a foot that overtakes the other one goes around it on its own side even when it comes down beyond the middle, as on a catwalk (`feet::overtakes`). But it goes around only while it is beside the other foot, for the first two thirds of its way ahead (`feet::PAST`), and after that it lies where the motion puts it: held to its own side until it stood, a foot that was put down across the other one, by somebody who stands with crossed ankles, was turned out by 60 degrees. A part of the way and not a distance, for on a catwalk a foot is past after twenty centimetres and with crossed ankles after ten. It overtakes a foot that somebody stands on; behind a body on hands and knees crossed feet change places in the air, and that is no step. Three rules before this one failed: the nearest way out winds legs around each other and pulls the pelvis down with them; the gap between the shins in the motion says nothing on a step along one line, where it points along the way and millimetres decide the side; and a side told by how far the legs are across alone changes in the middle of a step, and the body falls. Where a leg does cross over, one way for all of the crossing sounds better and is not: on 64 motions, hard ones with the keys shifted by a few centimetres, it made fewer jumps and more flaws. Try such a rule on many shifted copies; on single motions chance decides which one looks best. And no spot of the plan may contradict the rule: two feet of a recorded person in slim shoes stand so close that the boots of another body lie in each other, and legs held to such spots while they are told to go apart drag the pelvis away. `feet::make_room` moves the spots first.

## The check

`check.rs` and `touch/` do not use the grids: they measure the real triangles, so the judge does not share the mistakes of the worker. A contact counts when a viewer could see it. Limits come from recordings of real fighters: what they do is not a flaw.

Test it from time to time with planted mistakes: a broken wrist, a floating body, one bad frame. It missed four of six the first time.

## Models of other people

They share one list of vertices between seventy pieces, tie a skirt to the thighs, hide trousers under transparent pixels and keep other data in the alpha channel. Try a change on several of them before you believe it.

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
- **Which side.** The nearest way out of an arm turns around in the middle of a crossing. For two limbs the direction is across both bones, taken anew every round, and only the sign is chosen for the whole crossing. A direction remembered in the room dragged a hand over the head. A key that lays the hand on the other side of a leg than the one chosen here lets go of that choice: a recorded hand behind the thigh was held there and drawn to the front at once, and the arm turned over (#14). To push it to its side instead, across both bones or straight out of the place, mended that on one body and turned over the arms of others.
- **Between frames** the body is looked at three times, so nothing slips through.
- **A wish that is just fulfilled** must not let everything spring back: contacts are held a few millimetres before they are reached, and later rounds also stay near the round before.
- **Feet.** A foot flies only when the body falls; otherwise one foot is on the ground. Lifting both by five centimetres is the easiest way to cheat a test for sliding, and it happened.
- **How tall a recorded person is** is read off the length of the legs (`motion::reach`), not the height of the pelvis at rest. Of the 39 recordings inside many rest with legs apart or bent knees; measured by the pelvis their standing feet hung over the ground by up to 8 % of its height on every body before anything held them, by the legs by 3 % at most where the room is level. What slides or turns on its ball is held by nobody even so: `low_feet` lets it be hardly higher than the person had it. As low as the person had it is too much: feet swing two centimetres over the ground, shoes and floors differ by as much, and every walk began to slide and came down flat instead of on its heels. A heel stays as high over the ball as the person had it (`heels_up`); up to 1.5 cm are what quiet people show too, for rest poses and shoes are not exact.
- **The ground of a recording** follows the standing feet from one stand to the next (`rest::slope`), but only under a body that walks: gone at least as far as its pelvis is high, in four steps or more. Lying and getting up keep one height; there a slope made the exam worse, 195 to 201. One height for the whole clip stood here before: in `walking` the room slopes by four centimetres, the first steps counted as feet in the air, and a foot in the air is not held. The heights of both feet taken together did not do either: one of them rests two centimetres higher in every step, a matter of shoes and markers, and the pelvis bobbed by five. So that difference is told apart first. Looser limits for a standing foot would have hidden the cause and held feet that swing low.
- **A foot on its toes** turns around a place at 78 % of the sole. Where the toes begin behind it they go along into the air: `person` hangs 2 cm over the ground on tiptoe, RiggedFigure 4. A foot that turns on the joint of the toes mends that and spoils `kneel` and `tango`, 194 to 199 flaws; the joint as the ball of every foot gave 195 and a fall.
- **Legs without soles**, those of a dog or a spider, are held by nobody. A correction spreads over a third of a second, so whatever pushes such a leg in the air drags its paw over the ground before and after (#4). Three ways to hold them made it worse on the whole. Eight seeds of `walk`, `trot` and `gallop`, dog and spider, 76 flaws: the lowest skin held at the middle of its stand, 83 (dog 14 to 0 in walk and trot, but 8 new slides in the gallop and 17 of the spider); the same skin where the clip has it, 78; the point the gait itself sets down, 196. The exam asks for the same walks with `--time 4`, where the program had 107 flaws on a Mac with an Apple chip and 110 on Linux x86_64. The 76 come from another count: compare the three attempts with it and not with the exam. What helped was to look for what pushes, and it was two things. The limit of a knee was sought from the rest pose and counted from a straight limb: the hind leg of a dog stands bent by sixty degrees and was pushed open at every step. And `gait.rs` curled a foot up a second time in the middle of its way, which put the thigh of the dog into its belly and the legs of the spider into each other. A foot unrolls from where the ground left it, as in the recorded `walking`. Together that took the same walks from 107 flaws to 27 on another computer, and walk and trot of the dog from 28 to 0; either of them alone leaves the walk sliding.
- **How far a knee closes** is found in steps of five degrees, and the last step that is still free counts. With the first one that is shut, as it stood here, the bend of people at rest, 3 to 5 degrees, was hidden in the rounding, and once it was counted the knees of `man` closed five degrees too far. Within a degree the exam tells nothing about such a limit: `sitting-on-the-floor` on `man` has 2 flaws, 13 with all of them half a degree wider and 12 with them a degree narrower, for an arm goes past a leg by the other side.

## Hair and cloth

`cloth.rs` moves strands of hair as chains of bones and feels the body at real points of the surface, corners and the middle of large triangles alike. A point close to its hinge has no lever and may not ask for a large turn.

A skirt was such a set of chains too, and no amount of care saved it: six strips cannot go around a thigh. Now it is a net of its own (`cloth/sheet.rs`), a knot every three centimetres, that hangs from the waist, does not stretch downwards, opens and closes like pleats and lies on skin, floor and furniture with friction. A knot remembers from which side it came to a leg, or in a squat the cloth ends up on the wrong side of the thigh. The bones are laid into the net afterwards, as close as such bones can come. Two people who did not know which was which took the net 33 times out of 38; it loses where a dress has very few strips and the squat is deep.

Arms are moved last (`aside.rs`): legs lead, the skirt follows them, and an arm that hangs where the cloth has to be goes aside by up to 11 degrees.

`check` does not trust points alone: it cuts the skin of the legs with every triangle of the cloth and reports a slit somebody can see from outside (`shows through`).

A foot on a wall is a foot that stands (`Plan::walls`): `"side"` tips the sole, two keys with the same spot keep it there, and as long as it is there the body does not fly, is not pulled to the ground and need not have its weight over the other foot. All of that asked for the ground before, so whoever ran along a wall was dragged down from it. The leg has to reach over to the wall, for an ankle rolls only so far; that limit is a wish only in motions with a wall, since it moved others by a hair for nothing.

Who gives way matters as much as how far. An arm in a leg moves the arm: once both moved alike, the leg was pushed into the other one, and a walk fell apart.

**Two legs** that begin side by side go past each other each on the side of its own hip, until the motion before the solve has them across each other: from the moment they are over each other until they are side by side again (`feet::crossings`). That is asked for the thighs, for the shins with them, and for the feet with all of it. Thighs let go only where they have no room between them.

**A foot that overtakes** one somebody stands on, and is across it on the way, can swing around it until it is past (`feet::overtakes`) or lie over it (`Fork`). Both hold: the calculation is a descent, it goes down into the one it is told and never comes to the other. So `whole::solve` tries both and keeps, at every such step, the one that costs less by the very sum it makes small. A motion without such a step is solved once; one with them two or three times.

**The spots of standing feet** may not contradict that. Two feet of a recorded person in slim shoes stand so close that the boots of another body lie in each other, and legs held to such spots while they are told to go apart drag the pelvis away. `feet::make_room` moves the spots first.

What failed before, each on motions the others were good at:

- The nearest way out winds legs around each other and pulls the pelvis down with them.
- The gap between the shins in the motion says nothing on a step along one line, where millimetres decide the side; and a side told by how far the legs are across changes in the middle of a step, and the body falls.
- One answer for the whole leg: somebody who lay down and took only the toes of one foot over the other got the shins tangled, and stood so from the first frame, for a standing foot has one place. One for every pair of parts: a thigh sent the other foot out while the shins were held crossed, and somebody on hands and knees got a leg under the body.
- Thighs that always keep apart threw somebody with crossed ankles to the ground, for there they have less than four centimetres between them. Let go together with the shins, they fell flat on hands and knees, where they have eleven.
- A limit without a memory: a leg that hovered around it changed sides to and fro.
- A foot that always goes around the one it overtakes is right on a catwalk and wrong for a step that ends with crossed ankles. How much of the way it goes around, how far beyond the other foot it comes down: every such limit was right for the probes it came from and wrong for the next ones. Do not look for a better one, let both be solved.
- Where a leg does cross over, one way for all of the crossing sounds better and is not: on 64 motions it made fewer jumps and more flaws.

Try a change here on many copies with the keys shifted by a few centimetres, and on the recordings that go to the floor, and look at them from the first frame on; on single motions chance decides which one looks best, and a sum of flaws was halved while a body lay flat on its belly.

## The check

`check.rs` and `touch/` do not use the grids: they measure the real triangles, so the judge does not share the mistakes of the worker. A contact counts when a viewer could see it. Limits come from recordings of real fighters: what they do is not a flaw.

Test it from time to time with planted mistakes: a broken wrist, a floating body, one bad frame. It missed four of six the first time. And break the program on purpose, one rule at a time, and see whether a test or the exam notices. Of thirteen such faults two went by: nobody asked how small a slide is still told, and nobody how fast a recorded fist arrives. The second was no fault of ours on purpose: it had been in the program for a week. Numbers are not enough either. The sums of a new skirt were a third better, and somebody who did not know which row was which preferred the old one in five pairs of eleven: sitting, it stood like a lampshade.

**What is left of the person** is another question than what is broken, and for long nobody asked it: a strike that had lost half of its lean passed without a flaw. `like.rs` sets a clip beside its recording (`check --like`), and the exam adds both up. It measures the directions between joints, not the turns of bones, so that a turn lost where a recording is read is missed as well. Two things are told otherwise. The lean of a trunk counts from how each body stands at rest, for hips and shoulders of two skeletons are drawn in other places. And a head is where it faces: from the shoulders to its joint are a dozen centimetres, and somebody lying with a shrug was 70 degrees off by that line, 4 by the face. With the recording at hand the check knows more, too: who limps pulls a leg over the floor, and a body that does the same is right. Only what slides further than that is told. Measure the person as the body is measured, by the point of the foot that stays: the ankle of everybody who walks goes forward while the foot is down, and by that line a whole body carried away sideways was forgiven.

## Models of other people

They share one list of vertices between seventy pieces, tie a skirt to the thighs, hide trousers under transparent pixels and keep other data in the alpha channel. Try a change on several of them before you believe it.

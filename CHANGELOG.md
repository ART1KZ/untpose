# Changelog

## 0.3.0

- A pleated skirt is a skirt, also where the file ties its pleats to the thighs, as many games do. They were taken for legs: they pushed the rest of the cloth away, both legs went out through its sides, and `check` called every fold a hole. The same goes for a long skirt whose hem goes along with the shins. That one, and a skirt that hardly hangs on its bones at all, made the program stop. In a high kick a leg can still be seen through a skirt, most of all a long one.
- An arm that makes room for a skirt does not go into the chest for it.
- A recorded strike keeps its speed. Anything quick was taken for a trembling recording and smoothed: boxing lost a quarter of the speed of its fists. A tremble is pushed to and fro from one frame to the next, a strike is not; now only the joints and the moments that tremble are smoothed. The strikes, kicks and jumps of the exam are a seventh closer to the people who made them. A strong tremble in a recording with 15 pictures in a second is taken out as well.
- `check --like keys.json` tells how much of the recorded person is left in a clip: the lean of the trunk, every limb, the speed of the swings, when the feet stand. A strike that lost half of its lean is not broken, it is dull, and nothing said so. How far the person dragged a foot along the ground is not called a slide then.
- `--paint` for `sheet`, `film` and `check --show` gives every part a colour of its own, legs red and orange, cloth blue: what comes through what is seen at once.
- `demo dancer`, a figure in a pleated skirt that is one piece of cloth.
- An agent that films a clip over MCP sees that clip, from the side and in the colours it asked for. The picture beside the film was always of the default clip.
- Recordings with 20 or 40 pictures in a second are read at 40, so that no picture falls between two frames.
- The exam asks both how much is broken, by weight, and how far a motion is from its person. It has fourteen quick motions more, strikes, kicks, a sword, turns in the air, and a third of it is closed: told as sums only, so that nobody fits the program to them.

## 0.2.3

- A recorded person stands on the ground on every body. Many people rest with their legs apart or their knees bent before they begin, and were taken for shorter than they are: the pelvis went too high, and the feet of `crying`, `grieving`, `hurrying`, `staggering` and others hung about five centimetres over the floor wherever nothing held them. People are as tall as their legs are long now.
- A heel that is up in a recording is up on your character. In a cross the rear foot turns on its ball, and somebody who starts back stands on tiptoe; only the ball of a standing foot was held, and the heel came down flat.
- A foot that slides or turns on its ball no longer hangs in the air. It stands nowhere, so nothing held it down; in `limping` the hurt leg was kicked up behind, now it is dragged along.
- Recordings with the names of Poser bring their upper arms along. `lShldr` is an upper arm there; it was left out without a word and the arms were spread. A bone with a name nobody knows, right between two known ones of a limb, is the one that belongs there.
- `check` tells when a jump is over too soon for its height: "the body falls 4.8 times as fast as on Earth". Recorded people come to about 1, games that are quick on purpose to 2.4; it speaks from 2.5 on.
- A foot on a wall carries the body, and the file says when: `check` takes such a jump for no fall, also after `fix --from` and `fix --snap`. Clips made before this version do not say it, and a push off a wall in them may be called a fall.
- A line in Japanese moves the mouth: kana is spoken, with a mouth shape for each of the five vowels. By [@denis-sj](https://github.com/denis-sj) (#8, #35).
- `fix --clip 1` puts a clip back where it came from. When two clips of a file had the same name, as Mixamo's all have, the wrong one was overwritten and lost. By [@denis-sj](https://github.com/denis-sj) (#42).
- `check` looks at every clip among its own things, and after `--from` it names the moment of the whole clip, as `sheet` does. By [@denis-sj](https://github.com/denis-sj) (#43, #44).
- The paws of a dog stay where they stand in `walk` and `trot`, and a hand of several palm bones, as some robots have it, is one hand. By [@denis-sj](https://github.com/denis-sj) (#36, #45).
- A hand that a key lays on a leg is not held behind it by the recording any more. By [@denis-sj](https://github.com/denis-sj) (#14, #46).
- On the page an FBX keeps its pictures and its colours, one of several meshes is whole, and a movement keeps its size after "Download VRMA". By [@denis-sj](https://github.com/denis-sj) (#38, #39, #40, #41).
- The exam knows a dog and a spider that walk. By [@denis-sj](https://github.com/denis-sj) (#37).

## 0.2.2

- A step lands on its heel: `"heel": -25` under a foot that stands lifts the toes and the heel stays down. The guide promised that, but only a foot in the air did it. Found by [@denis-sj](https://github.com/denis-sj), who also found the way to mend it (#22).
- A body without arms, or with a gun for one, still has legs, as long as nothing else reaches the ground. A robot of the Khronos samples glided over the floor like a statue, now it walks. Found by [@denis-sj](https://github.com/denis-sj) (#18).
- A foot has its toes when the sole and the toes are equally low. CesiumMan had them on one foot only and stood on tiptoe with half of himself. Found by [@denis-sj](https://github.com/denis-sj) (#19).

## 0.2.1

- A character that was saved with a shape at some strength, a big belly or raised brows, is seen that way. untpose looked at the slim body under it and put the hands inside the belly, and a clip with a face took the brows back to nothing. Found and measured by [@denis-sj](https://github.com/denis-sj) (#24).
- A face with nothing but `mouthOpen` or `jawOpen` speaks: the mouth opens wide for an a, a little for an i. By an idea and with the numbers of [@denis-sj](https://github.com/denis-sj) (#12).
- `move` says it when the keys speak of a hand, a foot or a head that this body has not got, and does not send you round in a circle over the legs of a dog. Found by [@denis-sj](https://github.com/denis-sj) (#17).
- A recording that begins with one frame of its rest pose, arms out, as some BVH files do, begins with the motion now, and a line says so. Found by [@denis-sj](https://github.com/denis-sj) (#11).
- A wrong word or a value of the wrong shape in the keys is named with its key, and the error says what belongs there: "key 2: hand.l cannot be 0.5, it is three numbers [x,y,z]: to the left, up, forward". By an idea of [@denis-sj](https://github.com/denis-sj) (#13).

## 0.2.0

- **A page that needs no installing: [art1kz.github.io/untpose](https://art1kz.github.io/untpose/).** Drop a character, press a word, and it moves. The same program runs inside the page, so nothing is uploaded.
- **`.vrma`, the animation format of VRM.** Let the name of the new file end in it, and `move`, `walk`, `fix` and the others write the movement alone, for every VRM character: the body, the fingers and the feelings of the face. It can be made on any body, one from Mixamo or Unreal too. The page gives it as well, and [43 ready ones](https://art1kz.github.io/untpose/untpose-vrma.zip) are in one zip, nine of them for characters that stand and wait.
- A `.vrma` as a recording brings its face along, not only the body. Before, the smile was lost without a word (#20). Asked for by [@denis-sj](https://github.com/denis-sj).
- `check` tells when one frame of a clip is simply wrong, a joint that is elsewhere for a thirtieth of a second and back, and when a knee bends forward like the leg of a bird. `fix` makes such a frame anew from the ones beside it and leaves the rest alone. A jab is as quick as that and is no mistake: in 319 clips by other people this is said once, about a shin that twitches in a sword attack. Found and measured by [@denis-sj](https://github.com/denis-sj) (#14, #15).
- `check` sees a slow slide. Somebody who glided a metre over the floor in ten seconds was called clean, and a foot without much weight on it slid 100 cm and was told as 30 (#16). And it names the moment when the foot slides, not the end of the stand after it, so the right key gets changed (#10). Both found and measured by [@denis-sj](https://github.com/denis-sj).
- `fix` leaves a body alone when there is nothing wrong with it, and only gives new swing to loose hair and cloth. It used to put every recording into a balance of its own: people who stood quite well came back leaning 8 to 13 cm further forward. With `--hands`, `--snap` and `--travel` you get your clip with just that in it. Found and measured by [@denis-sj](https://github.com/denis-sj) (#25).

## 0.1.9

- A thing with `"keep": true`, such as a box that is picked up, can be seen in Blender and in every engine. It was in the file, but in no scene, so other programs showed hands that carry nothing. A file made before is mended by `fix`.
- Clips with splines (CUBICSPLINE) are read as splines. Only the values were taken before, with straight lines between them: `check` named feet that slide 75 cm in a walk where nothing slides, `fix` started from the wrong motion, and a face lost its track without a word. Found, measured and tried out by [@denis-sj](https://github.com/denis-sj) (#23).
- `say` tells when a line has letters that the lips cannot read, such as Japanese, instead of keeping the mouth shut in silence. Letters with marks count as the plain ones: é is said like e. By [@denis-sj](https://github.com/denis-sj) (#8, #27).
- New pictures in the README.

## 0.1.8

- The eyes of a VRM character follow the gaze. VRoid calls an eye "FaceEye", and untpose did not know that name; now it reads from the file which bones the eyes are and how far they may turn, for VRM 0.x and 1.0. On older VRoid characters the eyes were taken for a strand of hair and swung with it, up to 29 degrees; that is over too, so their other motions come out slightly different. By [@denis-sj](https://github.com/denis-sj) (#21, #28).
- A compressed file: the error names the command that unpacks it. By [@denis-sj](https://github.com/denis-sj) (#5, #26).
- `fix` does what it was asked for even when cleaning makes a clip worse. You then get your own clip back with only the fists, the rhythm or the travel in it. Before, `--hands` and `--snap` kept the worse clip, with feet that slide, and `--travel` was lost although the report said that the clip travels (#25).
- `fix --travel` works for clips that loop, which are nearly all that need it. The end of a loop is drawn back to its beginning, and the whole way went with it (#9). Both found and measured by [@denis-sj](https://github.com/denis-sj).

## 0.1.7

- A recorded walk no longer slides on the feet that carry it, or by far less. Rooms are not level for the cameras in them: in `walking` each foot comes down by about four centimetres from its first step to its last, so the first steps were taken for feet in the air, nobody held them, and the right one slid by 12 to 29 cm, depending on the body. The ground now follows the standing feet. Found and measured by [@denis-sj](https://github.com/denis-sj) (#7).
- `check` no longer sends a clip made by `walk` to `fix`, which could not help and sent it on.

## 0.1.6

- `untpose update` gets the newest version and puts it in the place of this one. The file is compared with the sum of the release first; if anything goes wrong, the old one stays.
- When there is a newer version, a line under the answer of a command says so, once a day at most. To see it, untpose asks GitHub once a day, in the background: no command waits for it. `untpose update --tell off` ends that.
- `untpose update --auto on`: new versions install themselves. Off until you say so. One that could not says why the next day.
- Installed by npm? Then npm has to bring the new one; `untpose update` says how.
- A picture for the plugin, by [@denis-sj](https://github.com/denis-sj).

## 0.1.5

- `"side"` for a foot: the sole lies on a wall beside the body, 90 on one at the left, -90 on one at the right, and `"up"` says how high on it. It stays there while two keys say the same spot, and carries the body meanwhile: nothing pulls the other foot, or this one, down to the ground. For a run along a wall and a push off it.
- `check` sees an ankle that is rolled over sideways. Before, only a foot that pointed too far up, down or round was named.
- Legs that pass each other no longer tangle. Where they touched below the knees the nearest way out was taken, so on a step along one line, a catwalk, a step across or a landing after a wall they wound around each other, and the pelvis sank by up to half of its height although the keys asked for nothing of the kind. Now each leg goes past the other on the side of its own hip. Where it can also lie over the other one, as with crossed ankles, both are calculated and the better one stays; such a motion takes up to three times as long, in `move` and in `fix`.
- Two feet that stand at the same time have room beside each other. A recorded person in slim shoes puts them closer than boots allow; the legs of such a body crossed when it sat down on the floor. Spots that lie in each other, in a recording or in keys, now go apart by as much as is missing.
- A pelvis that sinks between two keys, below both of them and below the motion, is told in the notes of `move` with the moment; nothing was said about it before.
- In a loop the notes about a place that a hand, a foot or the pelvis cannot reach named a moment half a second too late.
- Over MCP, `check` of a file with several clips came back without a picture.
- The guide names every field of the keys. `"loop": true`, `"about"`, `"seed"`, `"still"` and `"time"` worked and were not in it; a test now holds the two together.
- `pose --trace` is gone: it never told anything.
- For whoever reads or changes the code: no function is longer than 150 lines, what was written ten times is written once, and `cargo fmt` and `cargo clippy` are checked on every change. An exam makes 144 motions and says in one command whether a change made them better than those of the last release.
- Motions whose legs neither touch nor stand close together come out as before, to the last bit.

## 0.1.4

- What 0.1.3 fixed, now with downloads: 0.1.3 never came out, no machine turned up to build it for Macs with Apple chips.

## 0.1.3

- A walk or a run in place: a foot that swings low, or lags behind while it lifts off, is no longer taken for the one that stands. The ground came out up to half as long as it is, and a run that is in the air most of the time had none; `check` and `fix` then complained about slides and pushes that were not there.
- Somebody who walks over the ground is no longer taken for one who walks in place because the feet roll and slip a little.

## 0.1.2

- plugins for Antigravity and Cursor, and the shared Agent Plugins format for the assistants that read it

## 0.1.1

- `untpose brain get` links to the agreement of NVIDIA and asks for your yes, no long flag to remember; an agent is told what to show its person
- the page, the skill and the setup guide speak to people who never animated

## 0.1.0

The first public version.

- `move`: a whole motion through a few keys, over a recorded person, or thought up by a motion net on the processor
- thirty-nine recorded pieces inside: feelings, falls and getting up again, ways to walk
- without the net too a body walks, sits and reaches: what a key leaves out goes on from key to key, feet step, elbows and knees turn as joints do
- things in the room to sit on, step on, lean on and lift; things on the body to hold
- skirts as one sheet of cloth that lies on thighs, seats and the floor
- `fix` and `check` for clips that exist, `pose`, `face`, `walk`, `carry`, pictures and films of everything
- an MCP server that keeps to one folder

The format of the keys may still change before 1.0.

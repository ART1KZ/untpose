# livebone

Character animation for AI agents. An agent writes four to seven keys in plain numbers; livebone invents a living motion through them, fits it to the body it was given, moves hands, weapon, face, hair and cloth, and answers with pictures and a list of everything a viewer would find wrong. One Rust program, no window, no graphics card.

> Early version. The commands work, the format of the scripts may still change.

```
livebone guide                                  how to write a motion, one page
livebone example punch > my.json                a motion that works, to start from
livebone move hero.glb my.json out.glb --show out.jpg
```

`out.jpg` holds the frames with their seconds, the keys from the front and the worst places close up from two sides. The report names every flaw with its time, its size and what to change.

## What it does

| Command | Result |
|---|---|
| `move` | a full motion through a few keys: three takes, the best one kept |
| `move` with a `recording` | a recorded person (BVH, GLB, VRM) moves the body; the keys only say what is different, above all what the hands hold |
| `carry` | puts a thing from another file on a body, a guitar, a bag or a shield; hands can then hold on to it by its name |
| `pose` | single poses from a few hints, with real contacts and settled cloth; `--show` draws them in two seconds |
| `fix` | cleans a clip you already have, such as a recording: feet, hair, cloth, nothing through anything. Loops stay loops, clips that run in place stay in place (`--travel` lets them go) |
| `check` | what a viewer would notice: sliding and floating feet, broken joints, glitches, lost balance, a body that speeds up harder than legs can push, and any part passing through any other, measured on the real skin |
| `walk` | walk, trot or gallop for a rig with any number of legs; people look better with `move` |
| `face` | moods, gaze, blinking and lips that follow a text |
| `sheet`, `film`, `look` | frames side by side, a GIF, four views; `--at hand.r --span 0.15` looks closely |
| `rig`, `apply` | what every bone is for; a motion file put on another model |
| `mcp <folder>` | the same tools for an agent over MCP, limited to one folder |

Works with GLB and VRM. Bones are recognised by common names (Unity, Mixamo, Blender, VRM, 3ds Max and others) and where names fail by the shape of the skeleton; animals named like people, sides named the wrong way round, robes without bones of their own and skeletons whose bones lie about unconnected are understood. A staff, a sword or a lamp the model already holds is found and can be steered. The same keys fit every body: they are told in metres of an average person whose pelvis stands at 1.0, and where an arm is shorter the hand goes that way as far as it can. Files in centimetres work too. The result is a GLB with everything the source had; a clip of the same name is replaced, the others stay. FBX and compressed files (Draco, meshopt) have to be converted first.

## How it works

1. **The brain invents.** A motion model trained on recordings of people hears only what it was trained to hear: the pelvis, hands and feet, or a whole pose. It draws a first draft from them. What a key says about the trunk, an elbow or the head is then put into the pose the brain itself has drawn at that moment, and the brain makes the motion again through its own corrected poses. Nothing between the keys comes from a formula, which is why the result does not look like a puppet.
2. **One calculation fits.** Keys, standing feet, the ground, flight, balance, joint ranges, a second hand on a handle and all contacts between body parts are solved together over the whole clip, so that no correction undoes another. Contacts are measured in small distance grids, one per bone, built from the skin itself.
3. **Hair and cloth follow** as chains that feel the same skin. A skirt opens around the legs, and a hand on it presses it in.
4. **The check chooses** the cleanest take and tells what is left.

A two-second motion takes about 5 seconds, three takes included (10-core laptop).

## Style

A motion can burst where it matters and be calm elsewhere, as drawn animation does. `--style anime`, `heavy` or `gentle`, or numbers of your own in the keys or in a file that fits every motion and every body:

```
"style": {"burst": {"snap": 0.7, "windup": 0.5, "overshoot": 0.5, "hold": 0.2}, "rest": {"drag": 0.4}}
```

`"accent": 0..1` in a key says how much of a burst its arrival is. Accents keep their moment, the keys between them go along; flight keeps the time of gravity. The rhythm is settled before contacts, so feet, cloth and the face follow it.

## The motion brain

`move` works without it, but then the time between keys is filled with plain curves. The living part is [ARDY](https://github.com/nv-tlabs/ardy), a motion model by NVIDIA taught with 630 hours of recorded people. This program runs it by itself, on any processor: no Python, no graphics card, nothing to start.

```
livebone brain                             # is it there, and what the agreement is
livebone brain get --accept-license        # downloads 730 MB once, keeps 330 in ~/.livebone
```

Three takes of a two-second motion are thought up in 1 to 3 seconds. Processors with AVX-512 BF16 are the fastest, AVX2 follows, everything else works too. The code of ARDY is Apache-2.0; `src/mind.rs` was written after it and checked against it number by number. The weights belong to NVIDIA (Open Model Agreement) and are not part of this repository. `--brain none` does without, `--brain host:port` asks another motion model: `brain/server.py` shows how, with Kimodo.

## Build

```
cargo build --release
livebone demo dog dog.glb && livebone walk dog.glb out.glb --gait gallop && livebone film out.glb out.gif --yaw 80
```

## Limits

- The brain knows people, not animals, and at most 10 seconds at a time. Animals walk by rules.
- It does not understand words yet: feelings come from the keys and the face.
- No simulation of hits, falls or ropes. A push that legs cannot give is reported; `--natural` gives it more time.
- Speech is read from letters, not from sound.
- Numbers cannot tell whether a motion is good. Look at it.
- Answers of the brain and measured bodies are kept in the temporary folder (`livebone-brain`, `livebone-fields`); they can be deleted at any time.

## License

MIT. Models and motions you load keep their own licenses.

`src/elbow.bin` is a net of 3108 numbers that knows where people have their elbow when the hand is somewhere. It was taught by us with recordings of [RoboMoCap](https://huggingface.co/datasets/BitRobot/robomocap) by Deshmukh, Li, Tung, Bhardwaj, Adeniji, Liu, Cho and Duan ([arXiv:2611.10994](https://arxiv.org/abs/2611.10994)), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). On three people it had never seen its elbow is 11 degrees off on average, half of the time less than 7.

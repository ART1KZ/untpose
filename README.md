# livebone

Character animation for AI agents. An agent gives a few key poses in plain numbers; livebone invents a living motion through them, keeps feet, hands, weapon, hair and cloth in order, and shows the result as pictures and numbers. One small Rust program, no window, no graphics card.

> Early prototype. The commands work, the format of the scripts may still change.

## What it does

| Command | Result |
|---|---|
| `move` | full motion through key poses: body, hands, a held weapon, face, hair and cloth, plus a check report |
| `pose` | the key poses alone, solved for the whole body from a few hints |
| `walk` | walk, trot or gallop for a rig with any number of legs; people look better with `move` |
| `face` | moods, gaze, blinking and lips that follow a text |
| `fix` | cleans a clip you already have, such as a recording: feet, elbows, snaps, hair and cloth |
| `check` | sliding feet, jumping joints, arms through the body, skin through cloth |
| `sheet`, `film`, `look` | frames side by side, a GIF, or four views; `--at hand.r` looks closely |
| `rig` | what the program thinks every bone is for |
| `apply` | a motion file put on another model |
| `mcp <folder>` | the same tools for an agent over MCP, limited to one folder |

Works with GLB and VRM. Bones are recognised by common names (Unity, Mixamo, Blender, VRM and others) and, for legs, by shape. The result is a GLB with everything the source had; a clip of the same name is replaced, the others stay. FBX and compressed files (Draco, meshopt) have to be converted first.

## Try it

```
cargo build --release
livebone demo dog dog.glb
livebone walk dog.glb out.glb --gait gallop
livebone film out.glb out.gif --yaw 80
```

A cut with a sword held in both hands:

```json
{
  "prop": {"kind": "blade", "length": 70, "radius": 1.6, "second": 13},
  "face": {"moods": [{"t": 0, "mood": "serious"}, {"t": 0.6, "mood": "angry"}], "anime": 0.7},
  "keys": [
    {"t": 0,    "hips": [0, 0.93, 0],     "hips_yaw": -15, "look": [0, 1.35, 3], "hand.r": [-0.04, 1.02, 0.38], "blade": [0, 0.75, 0.65], "foot.r": {"at": [-0.1, 0.2]}, "foot.l": {"at": [0.12, -0.25], "yaw": 35, "heel": 10}},
    {"t": 0.5,  "hips": [0, 0.95, -0.04], "chest_lean": -10, "look": [0, 1.35, 3], "hand.r": [-0.05, 1.72, -0.02], "blade": [0, 0.5, -0.85], "foot.r": {"at": [-0.1, 0.2], "heel": 15}, "foot.l": {"at": [0.12, -0.25], "yaw": 30}},
    {"t": 0.77, "hips": [0, 0.72, 0.42],  "chest_lean": 25, "look": [0, 0.9, 3], "hand.r": [-0.04, 0.86, 0.98], "blade": [0, -0.15, 1], "foot.r": {"at": [-0.1, 0.8]}, "foot.l": {"at": [0.12, -0.1], "yaw": 25, "heel": 38}},
    {"t": 1.05, "hips": [0, 0.7, 0.44],   "chest_lean": 28, "look": [0, 0.9, 3], "hand.r": [-0.04, 0.76, 0.97], "blade": [0, -0.3, 1], "foot.r": {"at": [-0.1, 0.8]}, "foot.l": {"at": [0.12, -0.1], "yaw": 25, "heel": 40}},
    {"t": 2.1,  "hips": [0, 0.93, 0.6],   "hips_yaw": -15, "look": [0, 1.35, 4], "hand.r": [-0.04, 1.02, 0.98], "blade": [0, 0.75, 0.65], "foot.r": {"at": [-0.1, 0.8]}, "foot.l": {"at": [0.12, 0.35], "yaw": 35, "heel": 10}}
  ]
}
```

```
livebone move hero.glb cut.json out.glb --brain 127.0.0.1:8791
```

Space: metres of a person whose pelvis stands at 1.0; +X to the left of the body, +Y up, +Z forward. Everything except `t` is optional. `--seed 2` gives another take of the same idea, `--takes 4` makes four and keeps the cleanest one. `--snap 0.5` gives the rhythm of anime: fast parts get faster, poses hold longer.

## The motion brain

`move` works without it, but then the time between keys is filled with plain curves. The living part comes from [Kimodo](https://github.com/nv-tlabs/kimodo) by NVIDIA, a motion model trained on recordings of people. It runs on the processor and needs neither a graphics card nor its text encoder.

```
python brain/server.py --kimodo <clone of kimodo> --weights <folder with Kimodo-SOMA-RP-v1.2>
```

Its code is Apache-2.0 and its weights have the NVIDIA Open Model License. Neither is part of this repository: read the terms before you use them.

## Limits

- The brain knows people, not animals, and at most 10 seconds at a time. Animals walk by rules.
- Jumps follow a real arc and small losses of balance are corrected; large ones are only reported. There is no simulation of hits.
- `check` measures the body as capsules, so it can miss a finger and be too strict about thick clothes.
- Speech is read from letters, not from sound.
- Numbers cannot tell whether a motion is good. Look at it.

## License

MIT. Models and motions you load keep their own licenses.

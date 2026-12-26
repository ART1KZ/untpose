# untpose

**Your coding agent animates any rigged character.** It writes a few poses in plain numbers, or picks a person who was recorded; untpose makes the whole motion on *your* GLB or VRM, with hands, face, hair and cloth, and says what a viewer would find wrong with it.

One program, 8 MB to download. No Blender, no Python, no graphics card, no account.

![One character laughs, falls, lifts a box and walks](docs/media/hero.gif)

```
untpose demo man hero.vrm                       # a character to try it on
untpose example laughing > laugh.json           # a person who was recorded
untpose move hero.vrm laugh.json out.glb --show out.jpg
```

`out.jpg` holds the frames with their seconds, the worst places close up from two sides, and the report names every flaw with its time, its size and what to change.

## Install

Windows

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/ART1KZ/untpose/releases/latest/download/untpose-installer.ps1 | iex"
```

macOS and Linux

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ART1KZ/untpose/releases/latest/download/untpose-installer.sh | sh
```

With Node: `npm i -g https://github.com/ART1KZ/untpose/releases/latest/download/untpose-npm-package.tar.gz`. With Rust: `cargo install --git https://github.com/ART1KZ/untpose`. Or take the program itself from the [releases](https://github.com/ART1KZ/untpose/releases); it needs nothing beside it.

## Give this to your agent

```
Install untpose as https://github.com/ART1KZ/untpose/blob/master/docs/agent-setup.md says, run `untpose guide` and read it to the end.
Then animate my character <file.glb>: <what happens, how the person feels>.
Look at the picture of every try before you call it done.
```

Claude Code: `/plugin install untpose --marketplace ART1KZ/untpose`. Over MCP: `untpose mcp <folder>`. Step by step: [docs/agent-setup.md](docs/agent-setup.md).

## What comes out

| Asked for | Made with |
|---|---|
| ![](docs/media/crying.gif) "He breaks down in tears" | `example crying`, nothing changed |
| ![](docs/media/punch.gif) "A straight right to the jaw, anime timing" | six keys and `"style": "anime"` |
| ![](docs/media/box.gif) "He picks up a box" | six keys and a box in `"room"` |

Nothing here needed the motion net below, a fresh install makes the same.

Thirty-nine recorded pieces are inside the program. Feelings: laughing, cheering, greeting, relieved, stretching, thinking, explaining, presenting, shrugging, refusing, embarrassed, surprised, worried, cowering, hurt, crying, grieving, angry, eight of them played by a woman and by a man. On the floor: falling, collapsing, landing, lying down, sitting on the floor, getting up, crawling. On the way: walking, hurrying, trudging, swaying, staggering, limping. Each is called what people saw in it who did not know its name. Your own recordings (BVH, GLB, VRM) work the same way.

## Why not something else

| | untpose | an agent driving Blender | [Cascadeur](https://cascadeur.com) |
|---|---|---|---|
| Made for | agents | people | people |
| Install | one program, 8 MB to download | Blender and an add-on | a desktop program and an account |
| Motion between keys | recorded people or a motion net, on any processor | curves | physics and its own nets |
| Finds hands in the chest, sliding feet, lost balance | tells you, with seconds and centimetres | you look | you look |
| Hand polishing, a timeline, a window | no | yes | yes, and very good |

A good animator with Cascadeur makes better motion than this. An agent cannot hold a mouse, and this is for agents.

A small trial of ours against another program for agents, [BoneDry](https://github.com/wrong-nebula/bonedry) 0.2.0: the same three wishes that neither program had been tuned for (shoved in the chest, throwing a stone, waiting for a bus in the cold), one agent each, the manuals of the programs and nothing else, no motion net. Two judges saw both on the same grey mannequin without knowing whose was whose. They took untpose six times out of six and found it 7.0 alive out of 10 against 5.5. That is one agent, three scenes and judges that are models themselves: a hint, not a proof. Cascadeur was not in it.

## Commands

| Command | Result |
|---|---|
| `guide`, `example <name>` | how to write a motion, on one page; motions and people to start from |
| `move` | a whole motion through a few keys or over a recording |
| `pose` | single poses with real contacts, drawn in seconds |
| `fix`, `check` | cleans a clip you already have; what a viewer would notice in it |
| `face` | moods, gaze, blinking, lips that follow a text |
| `carry` | puts a guitar, a bag or a shield on a body, for hands to hold on to |
| `walk` | walk, trot or gallop for a rig with any number of legs |
| `sheet`, `film`, `look`, `rig` | frames side by side, a GIF, four views, what every bone is for |
| `mcp <folder>` | the same tools over MCP, limited to one folder |

Works with GLB and VRM from Unity, Mixamo, Blender, VRoid, 3ds Max and others. Bones are recognised by their names, and where names fail by the shape of the skeleton. How it is done: [docs/how-it-works.md](docs/how-it-works.md).

## The motion net

Recorded people need nothing more. For a motion that nobody recorded, untpose can think it up between your keys with [ARDY](https://github.com/nv-tlabs/ardy), a net by NVIDIA taught with 630 hours of recorded people. untpose runs it by itself on the processor. Its weights belong to NVIDIA and have [their own agreement](https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-agreement/): read it and accept it yourself, an agent should not do that for you.

```
untpose brain                             # is it there, and what the agreement is
untpose brain get --accept-license        # downloads 730 MB once, keeps 330 in ~/.untpose
```

Without it `move` draws smooth curves from key to key: that works, but every step and shift of weight has to be in the keys, and it is less alive than either a net or a person. `--brain host:port` asks a net of your own instead, see [brain/server.py](brain/server.py).

## Limits

- Numbers do not tell whether a motion is good. Look at it.
- A skirt is simulated as one sheet and lies on thighs, seats and the floor, but where it has only a few chains of bones, as many dresses do, a thigh still comes through in a deep squat. Long hair is chains of bones.
- The net knows people, not animals, and at most 10 seconds at a time.
- No simulation of hits, falls or ropes.
- FBX has to be saved as GLB first.
- Early version: the format of the keys may still change.

## Licence

MIT. The recorded people are not covered by it, each keeps its own terms: [recordings/NOTICE.md](recordings/NOTICE.md). Models and motions you load keep theirs. `src/elbow.bin`, a small net that knows where people have their elbow, was taught by us with [RoboMoCap](https://huggingface.co/datasets/BitRobot/robomocap) by Deshmukh, Li, Tung, Bhardwaj, Adeniji, Liu, Cho and Duan ([arXiv:2611.10994](https://arxiv.org/abs/2611.10994)), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); the limits of the back and the neck were measured on the same recordings.

<p align="center"><img src="docs/media/banner.webp" alt="untpose: tell your AI assistant what your 3D character should do" width="100%"></p>

<p align="center">
  <a href="https://github.com/ART1KZ/untpose/releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/ART1KZ/untpose?color=ec543e"></a>
  <a href="https://github.com/ART1KZ/untpose/actions/workflows/ci.yml"><img alt="Tests" src="https://img.shields.io/github/actions/workflow/status/ART1KZ/untpose/ci.yml?branch=master&label=tests"></a>
  <a href="LICENSE"><img alt="MIT licence" src="https://img.shields.io/badge/licence-MIT-2ea44f"></a>
  <img alt="Windows, macOS, Linux" src="https://img.shields.io/badge/runs%20on-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-555">
</p>

A 3D character that you made or downloaded usually just stands there with its arms out. untpose lets an AI assistant that can run programs on your computer (Claude Code, Codex, Cursor and others) make it move. You say in plain words what happens. The assistant uses untpose to build the movement, looks at the result, fixes what looks wrong and gives you the finished file.

**You do not need to know how to animate.** Free, under 9 MB, no account, no graphics card.

**[Try it in your browser](https://art1kz.github.io/untpose/)**: drop your own character on the page, pick one of 43 movements, take the file with you. Nothing to install, nothing is uploaded.

<p align="center"><a href="https://art1kz.github.io/untpose/"><img src="docs/media/page.webp" alt="The page: a character is dropped on it, a word is pressed, the character waves" width="100%"></a></p>

https://github.com/user-attachments/assets/a3de4cfb-e75d-4b94-aceb-edbeedc5448e

<table>
  <tr>
    <td align="center" width="33%"><img src="docs/media/kick.webp" width="250" alt="A character kicks high"><br>"He kicks high"</td>
    <td align="center" width="33%"><img src="docs/media/cheering.webp" width="250" alt="A character cheers"><br>"His team just won"</td>
    <td align="center" width="33%"><img src="docs/media/crying.webp" width="250" alt="A character cries"><br>"He breaks down in tears"</td>
  </tr>
  <tr>
    <td align="center" width="33%"><img src="docs/media/friend.webp" width="250" alt="A character waves to somebody"><br>"He sees a friend"</td>
    <td align="center" width="33%"><img src="docs/media/box.webp" width="250" alt="A character picks up a box"><br>"He picks up a box"</td>
    <td align="center" width="33%"><img src="docs/media/scared.webp" width="250" alt="A character is startled"><br>"Something scared him"</td>
  </tr>
</table>

The movements are just as untpose made them; the coloured studio, its light and the tape on the box are from Blender. Four of the six are recordings of people and work right after installing. The kick and the box used the [motion brain](#make-it-better-add-the-motion-brain), a free add-on.

## Try it

**1. Tell your assistant.** Copy this as it is. It installs untpose by itself, and a character for the first try is inside.

```
Read https://github.com/ART1KZ/untpose/blob/master/docs/agent-setup.md and set up untpose.
Then make the demo man kick, high, like he means it, and show me the GIF.
```

It will ask once whether you want the motion brain. "No" is fine, everything works without it; with it the kick comes out livelier.

**2. Now your own character.** Say who, and what happens:

```
Animate my character <file.glb> with untpose: she waits for a bus in the cold and is tired of it.
Look at the picture of every try before you call it done, and show me the result as a GIF too.
```

You get a GIF to look at and a normal GLB or VRM file, or a `.vrma` that plays on every VRM character ([43 of them](https://art1kz.github.io/untpose/vrma/) are ready to take). Unity, Unreal, Godot, Blender and three.js can work with GLB, some of them with a free add-on.

<details><summary>Rather install it yourself?</summary>
<br>

One small program, under 9 MB to download. No Blender, no Python, no account, no graphics card.

Windows, in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/ART1KZ/untpose/releases/latest/download/untpose-installer.ps1 | iex"
```

macOS and Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ART1KZ/untpose/releases/latest/download/untpose-installer.sh | sh
```
</details>

## What is inside

<p align="center"><img src="docs/media/people.webp" alt="31 of the recorded movements, each as a small figure with its name: laughing, cheering, thinking, crying, falling, crawling, walking and others" width="100%"></p>

These are recordings of real people, ready to be put on your character. Anything else you say in your own words: a throw, a climb over a fence, your own scene.

## Make it better: add the motion brain

<p align="center"><img src="docs/media/brain.webp" alt="The same jump twice: without the motion brain he steps over stiffly, with it he swings his arms and jumps" width="100%"></p>

The same six poses were asked for on both sides. On the right a neural net by NVIDIA, which learned from 630 hours of real people moving, filled in what nobody had said: the arms, the push, the time in the air.

**We recommend it** for everything that is not among the recordings. It is one download: 770 MB, of which 330 MB stay. It runs on your own processor, no graphics card needed. Type this in a terminal:

```
untpose brain get
```

It gives you the link to NVIDIA's agreement and asks. Read it, type `yes`, and the rest happens by itself. There is nothing to switch on, from then on untpose uses it.

Your assistant can install it for you, but it cannot agree for you. Say: "Set up the motion brain, show me the agreement first."

## Why it looks alive

- **It checks itself.** Hands inside the chest, feet that slide, a body that would fall over: untpose finds these places and says what to change.
- **The assistant can see.** Every try comes with a picture, so it judges with its eyes and not only by numbers.
- **It repairs what you have.** Got a movement from somewhere else and the hands go through the body? Ask the assistant to clean it with untpose.

## Good to know

- Your character needs a skeleton inside (bones). Characters from Mixamo or VRoid have one, a scan or a statue usually does not. If the file is FBX, save it as GLB first, Blender does that for free.
- A compressed GLB (Draco, meshopt, quantized) has to be unpacked first. With Node on your computer one command does it: `npx @gltf-transform/cli dequantize model.glb plain.glb`. It throws away what VRM adds to a file, so for a `.vrm`, use the original unpacked file if you have it.
- It is an early version. Look at the result, the program cannot know whether a movement is *good*.
- untpose itself uploads nothing of yours. Your assistant does see the pictures and the files it opens.

---

**For those who want the details**

<details><summary>Plugins for Claude Code, Antigravity, Cursor and others, other ways to install</summary>
<br>

With Node: `npm i -g https://github.com/ART1KZ/untpose/releases/latest/download/untpose-npm-package.tar.gz`. With Rust: `cargo install --git https://github.com/ART1KZ/untpose`. Or take the program itself from the [releases](https://github.com/ART1KZ/untpose/releases).

The skill teaches your assistant to use untpose well. How to add it:

| Your assistant | How |
|---|---|
| Claude Code | `/plugin install untpose --marketplace ART1KZ/untpose` |
| Antigravity | `agy plugin install https://github.com/ART1KZ/untpose` |
| Codex, Cursor, VS Code with Copilot, Kiro, OpenCode and most others | `npx skills add ART1KZ/untpose -g` (needs Node 22.20 or newer; if it asks which assistant, pick yours) |
| Anything else that speaks MCP | the command `untpose`, the arguments `mcp` and one folder |

Step by step: [docs/agent-setup.md](docs/agent-setup.md).
</details>

<details><summary>Make a motion by hand, all commands</summary>
<br>

```
untpose demo man hero.vrm                       # a character to try it on
untpose example laughing > laugh.json           # a person who was recorded
untpose move hero.vrm laugh.json out.glb --show out.jpg
```

`out.jpg` holds the frames with their seconds and the worst places close up from two sides. The report names every flaw with its time, its size and what to change.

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
</details>

<details><summary>The recorded people</summary>
<br>

Thirty-nine recorded pieces are inside the program. Feelings: laughing, cheering, greeting, relieved, stretching, thinking, explaining, presenting, shrugging, refusing, embarrassed, surprised, worried, cowering, hurt, crying, grieving, angry, eight of them played by a woman and by a man. On the floor: falling, collapsing, landing, lying down, sitting on the floor, getting up, crawling. On the way: walking, hurrying, trudging, swaying, staggering, limping. The names come from people who watched the clips without being told what they show. Your own recordings (BVH, GLB, VRM) work the same way.
</details>

<details><summary>How it compares with Blender, Cascadeur and BoneDry</summary>
<br>

| | untpose | an agent driving Blender | [Cascadeur](https://cascadeur.com) |
|---|---|---|---|
| Made for | agents | people | people |
| Install | one program, under 9 MB to download | Blender and an add-on | a desktop program and an account |
| Motion between keys | recorded people or a motion brain, on any processor | curves | physics and its own nets |
| Finds hands in the chest, sliding feet, lost balance | tells you, with seconds and centimetres | you look | you look |
| Hand polishing, a timeline, a window | no | yes | yes, and very good |

A good animator with Cascadeur makes better motion than this. An agent cannot hold a mouse, and this is for agents.

A small trial of ours against another program for agents, [BoneDry](https://github.com/wrong-nebula/bonedry) 0.2.0: the same three wishes that neither program had been tuned for (shoved in the chest, throwing a stone, waiting for a bus in the cold), one agent each, the manuals of the programs and nothing else, no motion brain. Two judges saw both on the same grey mannequin without knowing whose was whose. They took untpose six times out of six and found it 7.0 alive out of 10 against 5.5. That is one agent, three scenes and judges that are models themselves: a hint, not a proof. Cascadeur was not in it.
</details>

<details><summary>More about the motion brain</summary>
<br>

Recorded people need nothing more. For a motion that nobody recorded, untpose can think it up between your keys with [ARDY](https://github.com/nv-tlabs/ardy), NVIDIA's model trained on 630 hours of recorded people. untpose runs it by itself on the processor. Its weights belong to NVIDIA and have [their own agreement](https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-agreement/): read it and accept it yourself, an agent should not do that for you.

```
untpose brain                             # is it there, and what the agreement is
untpose brain get                         # asks for your yes, downloads 770 MB once, keeps 330 in ~/.untpose
```

Without it `move` draws smooth curves from key to key: that works, but every step and shift of weight has to be in the keys, and it is less alive than either the brain or a person. `--brain host:port` asks a net of your own instead, see [brain/server.py](brain/server.py).
</details>

<details><summary>Newer versions</summary>
<br>

`untpose update` gets the newest version and puts it in the place of yours. When there is one, untpose says so in a line under its answer, once a day at most. Your assistant sees that line too and can offer it to you. An assistant that is running has to be started again afterwards.

| You want | Type |
|---|---|
| new versions that install themselves | `untpose update --auto on` |
| no update checks at all | `untpose update --tell off` |
| only to look, now | `untpose update --check` |

To know, untpose asks GitHub once a day which release is the latest, and tells nothing about you or your work. Yours is 0.1.5 or older? It has no such command yet: install once more, the same way as the first time.
</details>

<details><summary>Limits</summary>
<br>

- Numbers do not tell whether a motion is good. Look at it.
- A skirt is simulated as one sheet and lies on thighs, seats and the floor, but where it has only a few chains of bones, as many dresses do, a thigh still comes through in a deep squat. Long hair is chains of bones.
- The brain knows people, not animals, and at most 10 seconds at a time.
- No simulation of hits, falls or ropes.
- FBX has to be saved as GLB first.
- A `.vrma` holds the body, the fingers and the feelings of the face. The gaze is not in it yet, neither written nor read.
- Early version: the format of the keys may still change.
</details>

## Help

Something broke, or a movement looks silly? [Tell us](https://github.com/ART1KZ/untpose/issues/new/choose), a picture is enough. Want to change the code? [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

MIT. The recorded people are not covered by it, each keeps its own terms: [recordings/NOTICE.md](recordings/NOTICE.md). Models and motions you load keep theirs. `src/elbow.bin`, a small net that knows where people have their elbow, was taught by us with [RoboMoCap](https://huggingface.co/datasets/BitRobot/robomocap) by Deshmukh, Li, Tung, Bhardwaj, Adeniji, Liu, Cho and Duan ([arXiv:2611.10994](https://arxiv.org/abs/2611.10994)), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); the limits of the back and the neck were measured on the same recordings.

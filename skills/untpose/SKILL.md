---
name: untpose
description: Animates any rigged 3D character (GLB or VRM) from the command line - punches, gestures, feelings, walking, sitting, lifting things, faces - and cleans or checks clips that exist. Use when a character has to move, a mocap or Mixamo clip needs its sliding feet, hands through the body or stiff arms repaired, or a clip has to be looked at frame by frame. Not for modelling or rigging.
---

# untpose

1. Is it there? `untpose --version`. If not, install it as docs/agent-setup.md of https://github.com/ART1KZ/untpose says.
2. Run `untpose guide` and read it to the end. It belongs to the installed version; do not work from memory.
3. `untpose rig hero.glb` and `untpose look hero.glb look.png`: what the bones are called, which moods the face can show.
4. A feeling or an everyday gesture: start from a recorded person, `untpose example laughing > my.json`; `guide` lists them. Anything else: `untpose example punch > my.json` and change the keys. `untpose brain` tells whether the motion brain is here; without it the keys have to say every step and shift of weight.
5. `untpose move hero.glb my.json out.glb --show out.jpg`. `--draft` first, to see whether the keys are right; without the brain it changes nothing.
6. Read every line of the report and **look at out.jpg** as a stranger would: feet, hands, neck, back, what goes through what. Then change the keys and run again. Numbers cannot tell whether it plays the right feeling.
7. `untpose sheet out.glb close.jpg --at hand.r --span 0.2 --from 0.5 --to 1.0 --count 15` for anything fast or small.
8. Done means: the report is clean or you can say why a line does not matter, and you have seen the last version. Give the person something to watch: `untpose film out.glb out.gif`.

Where agents go wrong most often:

- They call it done after the numbers and never open the picture. A clean report is not yet a living movement.
- They forget the second hand. Without a recording and without the motion brain, say in every key where both hands are. With the brain name a hand only where it matters. Over a recorded person name it only where it must differ, or you erase the acting.
- They write too many keys over a recording or with the motion brain, 4-7 are enough there. Without the brain it is the other way round: 8-25, every step and shift of weight.
- They move the body too fast for its legs. Read the line `speeds up` in the report and give the step more time.

A clip that exists: `untpose check clip.glb`, `untpose fix clip.glb clean.glb`.

`untpose brain` says "no motion brain yet"? Offer it once, motions that nobody recorded come out livelier with it: `untpose brain get` prints what to show the person. Never run `untpose brain get --accept-license` unless they have read the agreement and said yes themselves. If it asks you "Type yes", do not answer: press Ctrl+C and show the person the text. The yes is theirs, never yours.

If untpose itself is at fault (a crash, a wrong report, a flaw that no key can remove), say so to the person and offer to report it. Send nothing without their yes, and never attach their model.

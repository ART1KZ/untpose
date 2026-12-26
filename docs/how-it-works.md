# How it works

1. **The brain invents.** (It is fetched once, by `untpose brain get`, and has an agreement of its own; a recorded person needs no brain.) A motion model trained on recordings of people hears only what it was trained to hear: the pelvis, hands and feet, or a whole pose. It draws a first draft from them. What a key says about the trunk, an elbow or the head is then put into the pose the brain itself has drawn at that moment, and the brain makes the motion again through its own corrected poses. So nothing between the keys comes from a formula, which is why the result does not look like a puppet. Without the brain the poses are joined by curves that do not stop at every key; what a key is silent about goes on from the key before to the one after.
2. **One calculation fits.** Keys, standing feet, the ground, flight, balance, joint ranges, a second hand on a handle and all contacts between body parts are solved together over the whole clip, so that no correction undoes another. Contacts are measured in small distance grids, one per bone, built from the skin itself. Of a recorded person it also takes what the hands touch, on which side of the body the arms are, and what lies on the floor: angles alone would leave a hand in the air before the face, or a crawling figure over the ground.
3. **Hair and cloth follow** and feel the same skin. Hair is chains. A skirt is a dense sheet of its own, with the body, the floor and the seat under it, and its bones are laid along that sheet afterwards; a hand on it presses it in.
4. **The check chooses** the cleanest take and tells what is left.


## Style

A motion can burst where it matters and be calm elsewhere, as drawn animation does. `--style anime`, `heavy` or `gentle`, or numbers of your own in the keys or in a file that fits every motion and every body:

```
"style": {"burst": {"snap": 0.7, "windup": 0.5, "overshoot": 0.5, "hold": 0.2}, "rest": {"drag": 0.4}}
```

`"accent": 0..1` in a key says how much of a burst its arrival is. Accents keep their moment, the keys between them go along; flight keeps the time of gravity. The rhythm is settled before contacts, so feet, cloth and the face follow it.

## People who were recorded

A recording is a motion like any other, only nobody had to think it up. It comes from another body, so it goes the same way: onto the bones of this one, then through the one calculation, so that hands touch the face they are meant to touch and arms hang beside a jacket and not in it. The keys say what is different.

## Things in the room

Boxes with names: a bench, a step, a wall, a parcel. Feet and seats stand on them, nothing goes through them, hands hold on to a side of them by its name. What is lifted goes where the hands go, and the body leans and crouches as far as they need.

More about why it is built like this: [design.md](design.md).

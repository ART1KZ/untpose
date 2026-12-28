# For agents that change this program

- Build and test: `cargo build --profile fast`, `cargo test --profile fast`. Some tests are ignored: they need the weights of the motion net or take long; each says why.
- Read `docs/design.md` first. It says why things are as they are; every rule there was paid for with a mistake. Above all: no repair after `whole::solve`, add a wish to it. The four things that still come after it are listed there; do not add a fifth.
- The way of a motion is `src/make.rs`: keys, `fill.rs` (the net, a recording, or curves), `motion.rs` (onto this model), `whole.rs` (one calculation for everything), `face.rs`, `soft.rs`, `cloth.rs`, `check.rs`.
- A change of motion is not done when the tests pass. Make `punch`, `walking`, `laughing` and `crying` on `demo man` and on a character of another make, look at them large, and compare with the pictures from before.
- Numbers about people (how far a back bends, how an arm hangs) come from recordings, never from a guess. Say in the comment which.
- Comments say why. No dead code, no switch for the old way.
- `src/guide.rs` is the manual. A new field of the keys is not there until it is in the guide.
- Never commit weights of NVIDIA, characters or recordings without a licence that allows it: see `recordings/NOTICE.md`, `assets/NOTICE.md`.

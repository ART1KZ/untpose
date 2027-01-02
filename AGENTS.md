# For agents that change this program

- While you try things out: `cargo build --profile try` and `cargo test --profile try --bin untpose -- <words>`, 4 seconds after a changed line where `fast` takes 45; the program runs a third slower. For comparing, and once before a commit: `cargo build --profile fast`, `cargo test --profile fast`. Some tests are ignored: they need the weights of the motion net or take long; each says why.
- Before every commit: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`. CI asks for both. An exception is `#[expect(…, reason = "…")]`, with a reason somebody else can check.
- The first line of every file says what it is for: `head -1 src/*.rs src/*/*.rs` is the map. A new file begins the same way.
- Read `docs/design.md` first. It says why things are as they are; every rule there was paid for with a mistake. Above all: no repair after `whole::solve`, add a wish to it. The four things that still come after it are listed there; do not add a fifth.
- The way of a motion is `src/make.rs`: keys, `fill.rs` (the net, a recording, or curves), `motion.rs` (onto this model), `whole/` (one calculation for everything), `face.rs`, `soft.rs`, `cloth.rs`, `check.rs`.
- A change of motion is not done when the tests pass. Make `punch`, `walking`, `laughing` and `crying` on `demo man` and on a character of another make, look at them large, and compare with the pictures from before.
- Then the exam: `cargo test --profile fast --test exam -- --ignored --nocapture`, some minutes. It makes over a hundred motions and sets their flaws beside those of the last release. The sum decides, not one motion: a calculation finds a slightly other pose after every change, and whoever repairs the one that got worse makes another worse and never comes to an end. Hold a change back for a crash, a broken file or a worse sum; anything else goes into an issue. `EXAM_ONLY=<word>` asks for a part of it while you work, all of it comes before a release, and `EXAM=write` keeps the new numbers then.
- Numbers about people (how far a back bends, how an arm hangs) come from recordings, never from a guess. Say in the comment which.
- A function does one thing and fits on two screens, 150 lines at most as clippy counts them. What it asks of the body is asked in one place: `Model::hangs_on`, `Model::up`, `Mesh::bone_at`, `Rig::get`. Look for such a function before you write a loop, and never copy one.
- Taking code apart must not move anything: make the same motions with the program from before and compare the files byte by byte. A change of motion is a commit of its own.
- Comments say why. No dead code, no switch for the old way.
- `src/guide.rs` is the manual. A new field of the keys is not there until it is in the guide.
- Never commit weights of NVIDIA, characters or recordings without a licence that allows it: see `recordings/NOTICE.md`, `assets/NOTICE.md`.

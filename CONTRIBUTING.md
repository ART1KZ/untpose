# Helping

The promise is "any rigged character", and only your characters can test it.

- **It breaks on my character.** Open an issue with the output of `untpose rig model.glb` and `untpose check clip.glb`, a picture, and where the model can be had. Do not upload models that are not yours.
- **The motion looks wrong.** The keys, the command, the picture, and what a person would do instead. Numbers are welcome, eyes are enough.
- **A new example or a recorded person.** Keys that look right in the pictures on `untpose demo man` and on one more character. Go through what `check` says and mend what the eye sees too; it is stricter than the eye, and our own punch and kick keep a line or two in it without the motion brain. Recordings need a licence that lets everybody pass them on.
- **Code.** Read [AGENTS.md](AGENTS.md) and [docs/design.md](docs/design.md). One thing per pull request, with a test that fails without it and a picture before and after if anything moves differently.

## A pull request, step by step

For people and for their agents. An agent asks its person before it opens anything in public.

1. Open an issue first if the change is large or alters how motions look. A small repair needs none.
2. Fork, then a branch of its own: `git switch -c fix-elbow-behind-back`.
3. Make the flaw happen on `untpose demo man`, so that others can see it too. Write the test that fails.
4. Repair the cause, then `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test --profile fast`. The compiler comes by itself in the version of `rust-toolchain.toml`.
5. Does anything move differently? Put a picture from before and one from after into the pull request.
6. Look through your diff: no characters or recordings that are not yours to give, no weights of NVIDIA, no paths of your computer.
7. Open the pull request against `master` and fill in the form. One thing per request.

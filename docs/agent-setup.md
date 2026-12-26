# Setup, for an agent

Do the steps in order. After each one compare what you see with what is written; stop and tell the person if it differs. Change no settings file without asking.

1. **Install.**
   - Windows: `powershell -ExecutionPolicy Bypass -c "irm https://github.com/ART1KZ/untpose/releases/latest/download/untpose-installer.ps1 | iex"`
   - macOS, Linux: `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ART1KZ/untpose/releases/latest/download/untpose-installer.sh | sh`
   - with Rust: `cargo install --git https://github.com/ART1KZ/untpose`

   Open a new shell. `untpose --version` prints `untpose 0.1.1` or later.
2. **Read.** `untpose guide`, to the end. It is the only manual that fits the installed version.
3. **A character.** The person's own GLB or VRM, or `untpose demo man hero.vrm`. `untpose rig hero.vrm` begins with `biped:` and names the moods the face can show.
4. **A first motion.** `untpose example laughing > my.json`, then `untpose move hero.vrm my.json out.glb --show out.jpg`. It takes some seconds and ends with a line about the check.
5. **Look at `out.jpg`.** If you cannot open pictures, say so: without eyes this work cannot be finished.
6. **Optional: the skill.** Claude Code: `/plugin install untpose --marketplace ART1KZ/untpose`. Antigravity: `agy plugin install https://github.com/ART1KZ/untpose`. Others: `npx skills add ART1KZ/untpose -g -y`, or copy `skills/untpose` to where your skills are.
7. **Optional: MCP.** Command `untpose`, arguments `mcp` and one folder. The server reads and writes nothing outside of that folder.
8. **Recommended: the motion brain.** An AI by NVIDIA that makes motions nobody recorded much livelier. Run `untpose brain get`: it stops and prints what to show the person, with the link to the agreement. Show them that text and wait. If it asks you "Type yes", do not answer: press Ctrl+C and show the person the text. The yes is theirs, never yours. Only when they themselves have said yes: `untpose brain get --accept-license`, it takes some minutes and goes on where it stopped. They may also type `untpose brain get` in their own terminal and answer there. If they say no, go on without it and do not ask again.

End of setup file.

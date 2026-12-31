# The page: untpose in a browser

https://art1kz.github.io/untpose/ is the same program as the one you install, built for WASI and run inside the page. Nothing is uploaded: the visitor's own computer does the work.

| File | What it does |
|---|---|
| `system.js` | files in memory, a clock and threads: what the program asks of an operating system |
| `worker.js`, `untpose.js` | run it on several cores: `await untpose(['move', 'hero.glb', 'keys.json', 'out.glb'], { … })` |
| `stage.js` | shows the character, three.js and three-vrm |
| `page.js`, `movements.js` | the words on the page and what stands behind them |
| `part.js` | the sample's movements, made while building, as small additions to its file |
| `vrma.js`, `pack.mjs` | the movement as a .vrma for every VRM character, and all of them in one zip |
| `vrma/` | [the wall](https://art1kz.github.io/untpose/vrma/): every movement as a .vrma of its own, and one character that does all of them at once |
| `waiting/` | nine recorded people who stand and wait, which the program does not have inside |
| `fbx.js` | turns an FBX into the GLB the program reads |
| `sw.js` | adds the two headers without which a browser gives a page one core |

Build and look at it:

```
rustup target add wasm32-wasip1 wasm32-wasip1-threads
cargo build --profile fast
cargo build --profile fast --target wasm32-wasip1
cargo build --profile fast --target wasm32-wasip1-threads
cd web
npm ci
node build.mjs fast
npx serve out
```

`node --test` runs the browser's program without a browser. On every push to `master` that touches it, `.github/workflows/pages.yml` puts the page online.

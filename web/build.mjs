// Puts the page together in web/out: `node build.mjs`. The program for the browser has to be built before, see README.md beside this file.
import { build } from 'esbuild';
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
import path from 'node:path';
import zlib from 'node:zlib';
import { MOVEMENTS } from './movements.js';
import { pack } from './pack.mjs';
import { part, whole } from './part.js';

const here = import.meta.dirname, root = path.dirname(here), out = path.join(here, 'out');
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(path.join(out, 'movements'), { recursive: true });

await build({
  entryPoints: ['page.js', 'worker.js'].map(f => path.join(here, f)),
  outdir: out, bundle: true, splitting: true, format: 'esm', target: 'es2022', minify: true, legalComments: 'linked',
});
for (const f of ['index.html', 'style.css', 'icon.svg', 'sw.js']) fs.copyFileSync(path.join(here, f), path.join(out, f));
fs.cpSync(path.join(here, 'fonts'), path.join(out, 'fonts'), { recursive: true });
for (const [from, to] of [['assets/man.vrm', 'man.vrm'], ['docs/media/box.webp', 'box.webp'], ['docs/media/kick.webp', 'kick.webp'], ['docs/media/social.png', 'social.png']]) {
  fs.copyFileSync(path.join(root, from), path.join(out, to));
}
// The sample moves at once: what it can do is made here and not on every visit.
const program = process.env.UNTPOSE ?? path.join(root, 'target', process.argv[2] ?? 'release', process.platform === 'win32' ? 'untpose.exe' : 'untpose');
const made = process.env.UNTPOSE_MADE ?? path.join(here, 'made'), man = path.join(root, 'assets/man.vrm');
fs.mkdirSync(made, { recursive: true });
const glbs = [];
for (const { word, file } of MOVEMENTS) {
  const from = ['recordings', 'examples', 'web/waiting'].map(d => path.join(root, d, `${file}.json`)).find(f => fs.existsSync(f));
  if (!from) throw new Error(`no movement is called ${file}`);
  fs.copyFileSync(from, path.join(out, 'movements', `${file}.json`));
  // A recording that the program does not have inside lies beside its words.
  const { recording } = JSON.parse(fs.readFileSync(from, 'utf8'));
  if (recording && !recording.file.startsWith('people:')) fs.copyFileSync(path.join(path.dirname(from), recording.file), path.join(out, 'movements', recording.file));
  const glb = path.join(made, `${file}.glb`);
  if (!fs.existsSync(glb)) execFileSync(program, ['move', man, from, glb, '--brain', 'none'], { stdio: ['ignore', 'ignore', 'inherit'] });
  const character = fs.readFileSync(man), result = fs.readFileSync(glb), piece = part(character, result);
  glbs.push({ word, file, glb: new Uint8Array(result) });
  if (Buffer.compare(whole(character, piece), result)) throw new Error(`${file}: the piece does not give the file again`);
  fs.writeFileSync(path.join(out, 'movements', `${file}.part.gz`), zlib.gzipSync(piece, { level: 9 }));
}

// `node build.mjs fast` takes the build of the program that is quicker to make.
const profile = process.argv[2] ?? 'release';
// The same movements for every other VRM character.
const text = f => fs.readFileSync(path.join(root, f), 'utf8');
fs.writeFileSync(path.join(out, 'untpose-vrma.zip'), await pack(glbs, {
  'README.txt': `${MOVEMENTS.length} movements as .vrma files, for any VRM character: three-vrm, UniVRM, AIRI and everything else that plays VRM Animation.
Bodies, fingers and faces move. They are made for a grown body in its T-pose and count 30 frames a second.

${MOVEMENTS.map(m => `${m.file}.vrma`.padEnd(30) + m.word).join('\n')}

The six at the end and "stand still", "be a zombie" and "fold arms" are for somebody who waits: play them there and back again and they never end.

Whose movements they are and what you may do with them: NOTICE.md and NOTICE-waiting.md. Games, films and programs are fine, also for money.
Fitted to your own character, with its hair and clothes, or a movement that is not here: https://art1kz.github.io/untpose/
`,
  'NOTICE.md': text('recordings/NOTICE.md'), 'NOTICE-waiting.md': text('web/waiting/NOTICE.md'), 'LICENSE-rocketbox.md': text('recordings/LICENSE-rocketbox.md'),
}));

for (const [target, name] of [['wasm32-wasip1', 'untpose'], ['wasm32-wasip1-threads', 'untpose-threads']]) {
  const program = fs.readFileSync(path.join(root, 'target', target, profile, 'untpose.wasm')), to = path.join(out, `${name}.wasm.gz`);
  fs.writeFileSync(to, zlib.gzipSync(program, { level: 9 }));
  console.log(name, (fs.statSync(to).size / 1e6).toFixed(1), 'MB');
}

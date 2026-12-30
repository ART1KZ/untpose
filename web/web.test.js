// The browser's program without a browser: `node --test`, after `cargo build --profile fast --target wasm32-wasip1`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import { MOVEMENTS } from './movements.js';
import { halves, part, whole } from './part.js';
import { system, Files, Left } from './system.js';

const root = new URL('../', import.meta.url), read = f => new Uint8Array(fs.readFileSync(new URL(f, root)));
const profile = process.env.PROFILE ?? 'fast';

async function run(args, files) {
  const disk = new Files(files), lines = [];
  let program, code = 0;
  const s = system({ memory: () => program.exports.memory, args: ['untpose', ...args], env: { UNTPOSE_NO_UPDATE_CHECK: '1' }, disk, say: l => lines.push(l) });
  program = (await WebAssembly.instantiate(read(`target/wasm32-wasip1/${profile}/untpose.wasm`), s)).instance;
  try { program.exports._start(); } catch (e) {
    if (!(e instanceof Left)) throw new Error(`${e.message}\n${lines.join('\n')}`);
    code = e.code;
  }
  s.rest();
  return { code, lines, disk };
}

test('every word has a movement behind it', () => {
  for (const { file } of MOVEMENTS) assert.ok(['recordings', 'examples'].some(d => fs.existsSync(new URL(`${d}/${file}.json`, root))), file);
  assert.equal(new Set(MOVEMENTS.map(m => m.word)).size, MOVEMENTS.length);
});

test('it finds the bones, and says what is wrong with a file that has none', async () => {
  const good = await run(['rig', 'hero.vrm'], { 'hero.vrm': read('assets/man.vrm') });
  assert.equal(good.code, 0);
  assert.match(good.lines[0], /^biped.*faces \[0\.0, 0\.0, -1\.0\]/);
  const bad = await run(['rig', 'hero.glb'], { 'hero.glb': new Uint8Array(100) });
  assert.notEqual(bad.code, 0);
  assert.match(bad.lines.join('\n'), /^error: hero\.glb: /m);
});

test('it makes a movement, and the movement is a small addition to the character', async () => {
  const man = read('assets/man.vrm');
  const { code, lines, disk } = await run(['move', 'hero.vrm', 'punch.json', 'out.glb', '--brain', 'none'], { 'hero.vrm': man, 'punch.json': read('examples/punch.json') });
  assert.equal(code, 0, lines.join('\n'));
  const out = disk.take('out.glb'), words = JSON.parse(new TextDecoder().decode(halves(out).words));
  assert.equal(words.animations.length, 1);
  const piece = part(man, out);
  assert.ok(piece.length < man.length / 8, `${piece.length} bytes`);
  assert.deepEqual(whole(man, piece), out);
});

test('files in memory behave like files', () => {
  const disk = new Files({ '/a/../b.txt': new Uint8Array([1, 2, 3]) });
  assert.deepEqual(disk.take('./b.txt'), new Uint8Array([1, 2, 3]));
  assert.equal(disk.take('c'), undefined);
});

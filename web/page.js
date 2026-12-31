// The page: a word is pressed, the program makes the movement, the stage shows it.
import { load, untpose } from './untpose.js';
import { MOVEMENTS } from './movements.js';
import { whole } from './part.js';
import { Stage } from './stage.js';
import { credit } from './vrma/shelves.js';

const $ = id => document.getElementById(id);
const tell = text => { $('tell').textContent = text; };
const bytes = async url => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url} did not arrive (${r.status})`);
  return new Uint8Array(await r.arrayBuffer());
};

/** Several cores need two headers that the host of this page does not send; a service worker adds them, and the page starts anew once. */
async function cores() {
  try {
    if (globalThis.crossOriginIsolated || !navigator.serviceWorker || sessionStorage.cores) return;
    sessionStorage.cores = 'asked';
    await navigator.serviceWorker.register('sw.js');
    await navigator.serviceWorker.ready;
    location.reload();
    await new Promise(() => {});
  } catch { /* one core does it too, only slower */ }
}

const SAMPLE = { name: 'sample', file: 'hero.vrm', sample: true };
let hero, stage, job, buttons, playing;

/** What went wrong, for somebody who has never seen this program. */
function why(lines) {
  const said = lines.findLast(l => l.startsWith('error:'))?.replace(/^error: (hero\.\w+: )?/, '') ?? '', all = lines.join('\n');
  if (/memory allocation|out of memory/i.test(all)) return 'this device has too little memory for this character.';
  if (said.includes('no skeleton')) return 'there is no skeleton inside that I can read. Mixamo puts one into a character, for free.';
  if (/neither GLB|could not completely|unexpected end/i.test(said)) return 'the file is empty, damaged or not a GLB.';
  return said || `the program stopped. ${lines.find(l => l.includes('panicked')) ?? ''}`;
}

const broken = e => /memory|unreachable/i.test(e.message) ? 'this device has too little memory for this character.' : e.message;

/** The character that is being read, with the word that was pressed meanwhile. */
let coming;

async function own(file) {
  const kind = file.name.match(/\.(\w+)$/)?.[1].toLowerCase();
  if (!['glb', 'vrm', 'fbx'].includes(kind)) return tell(kind === 'gltf' ? 'A .gltf keeps its parts in other files. Save it as one .glb and drop that.' : 'That is no GLB, VRM or FBX file.');
  stop();
  const me = coming = {};
  tell(`Reading ${file.name}`);
  try {
    let data = new Uint8Array(await file.arrayBuffer());
    if (kind === 'fbx') data = await (await import('./fbx.js')).toGlb(data).catch(() => { throw new Error('this FBX could not be read. Save it as GLB, Blender does that for free.'); });
    const next = { name: file.name.replace(/\.\w+$/, ''), file: kind === 'vrm' ? 'hero.vrm' : 'hero.glb', data };
    if (!await take(next, me)) return;
    tell(`${file.name} is here. Pick what it should do.`);
    $('own').textContent = 'Use another character';
    $('back').hidden = false;
    if (me.wish) make(me.wish);
  } catch (e) {
    if (coming !== me) return;
    coming = undefined;
    press();
    tell(`${file.name}: ${broken(e)}`);
  }
}

/** A character comes onto the stage once the program has found its bones, unless another one was chosen meanwhile. */
async function take(next, me) {
  if (!next.front) {
    await load(part => { if (part < 1 && coming === me) tell(`Fetching the program, ${Math.round(part * 100)}%`); });
    const { code, lines } = await untpose(['rig', next.file], { [next.file]: next.data }, { threads: 1 });
    if (code) throw new Error(why(lines));
    if (!lines[0].startsWith('biped')) throw new Error('it does not stand on two legs, and the movements on this page are recordings of people. untpose on your computer can make an animal walk.');
    next.front = lines.join(' ').match(/faces \[([^\]]+)\]/)?.[1].split(',').map(Number) ?? [0, 0, 1];
  }
  if (coming !== me || !await stage.show(next.data, next.front) || coming !== me) return false;
  coming = undefined;
  hero = next;
  $('note').hidden = !next.sample;
  press();
  $('take').hidden = $('take-vrma').hidden = true;
  return true;
}

function press(move, busy = false) {
  MOVEMENTS.forEach((m, i) => {
    buttons[i].setAttribute('aria-pressed', m === move);
    buttons[i].setAttribute('aria-busy', busy && m === move);
  });
}

/** The word stays where it can be read, away from the faded ends of the list. */
function reveal(move) {
  const list = $('moves').parentElement, b = buttons[MOVEMENTS.indexOf(move)], at = b.offsetTop - list.offsetTop - list.scrollTop;
  if (at < 20 || at + b.offsetHeight > list.clientHeight - 80) list.scrollTo({ top: b.offsetTop - list.offsetTop - list.clientHeight * 0.3, behavior: 'smooth' });
}

function stop() {
  stage.busy = false;
  job?.abort();
  job = undefined;
  press();
}

/** The sample's movements were made beforehand by the same program: only their numbers are fetched. */
async function ready(move) {
  const r = await fetch(`movements/${move.file}.part.gz`);
  if (!r.ok) throw new Error(`${move.word} did not arrive (${r.status})`);
  const part = await new Response(r.body.pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
  return whole(hero.data, new Uint8Array(part));
}

async function here(move, signal) {
  const keys = await bytes(`movements/${move.file}.json`), name = `${move.file}.json`;
  signal.throwIfAborted();
  const { recording } = JSON.parse(new TextDecoder().decode(keys)), person = recording && !recording.file.startsWith('people:') && { [recording.file]: await bytes(`movements/${recording.file}`) };
  signal.throwIfAborted();
  const { file, data, notes } = hero, me = hero;
  const { code, files, lines } = await untpose(['move', file, name, 'out.glb', '--brain', 'none', '--name', move.file], { [file]: data, [name]: keys, ...person, ...notes }, { signal });
  if (code) throw new Error(why(lines));
  // What it has measured on this body need not be measured for the next movement.
  me.notes = Object.fromEntries(Object.entries(files).filter(([k]) => k.startsWith('tmp/')));
  return files['out.glb'];
}

async function make(move) {
  if (coming) {
    coming.wish = move;
    return press(move, true);
  }
  stop();
  const me = job = new AbortController(), begun = performance.now(), took = () => (performance.now() - begun) / 1000;
  const ticking = hero.sample ? 0 : setInterval(() => tell(`Fitting it to this body, ${Math.round(took())} s. It usually takes 5 to 30.`), 250);
  document.body.dataset.colour = move.colour;
  press(move, true);
  reveal(move);
  try {
    const out = await (hero.sample ? ready(move) : here(move, me.signal));
    if (me.signal.aborted) return;
    const shown = await stage.show(out, hero.front, true);
    if (me.signal.aborted || !shown) return;
    clearInterval(ticking);
    tell(hero.sample ? 'Now try it with your own character.' : `${shown.seconds.toFixed(1)} s of movement, worked out on this device in ${took().toFixed(1)} s.`);
    URL.revokeObjectURL($('take').href);
    $('take').href = URL.createObjectURL(new Blob([out], { type: 'model/gltf-binary' }));
    $('take').download = `${hero.name}-${move.word.replaceAll(' ', '-')}.glb`;
    $('take').hidden = false;
    $('take-vrma').hidden = !stage.named;
    playing = move;
    press(move);
    reveal(move);
  } catch (e) {
    if (e.name === 'AbortError') return;
    tell(`That did not work: ${broken(e)}`);
    press();
  } finally {
    clearInterval(ticking);
    if (job === me) {
      job = undefined;
      stage.busy = false;
    }
  }
}

function hands() {
  $('moves').append(...MOVEMENTS.map(m => {
    const li = document.createElement('li'), b = document.createElement('button');
    b.type = 'button';
    b.textContent = m.word;
    b.onclick = () => hero && make(m);
    li.append(b);
    return li;
  }));
  buttons = [...$('moves').querySelectorAll('button')];
  $('file').onchange = e => { if (e.target.files[0]) own(e.target.files[0]); e.target.value = ''; };
  $('back').onclick = async () => {
    stop();
    if (!await take(SAMPLE, coming = {})) return;
    $('back').hidden = true;
    $('own').textContent = 'Use your own character';
    tell('Pick what he should do.');
  };
  $('take-vrma').onclick = () => {
    const name = $('take').download.replace(/\.glb$/, ''), a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([stage.vrma(name, credit(playing.file))], { type: 'model/gltf-binary' }));
    a.download = `${name}.vrma`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
  };
  let deep = 0;
  const drag = on => $('studio').classList.toggle('dragging', on);
  addEventListener('dragenter', e => { if (e.dataTransfer?.types.includes('Files')) { deep++; drag(true); } });
  addEventListener('dragleave', () => { deep = Math.max(0, deep - 1); if (!deep) drag(false); });
  addEventListener('dragover', e => e.preventDefault());
  addEventListener('drop', e => {
    e.preventDefault();
    deep = 0;
    drag(false);
    if (e.dataTransfer.files[0]) { scrollTo({ top: 0 }); own(e.dataTransfer.files[0]); }
  });
  $('copy').onclick = async () => {
    await navigator.clipboard.writeText($('ask-ai').textContent);
    $('copy').textContent = 'Copied';
    setTimeout(() => { $('copy').textContent = 'Copy'; }, 1600);
  };
}

async function open() {
  await cores();
  hands();
  try { stage = new Stage($('stage')); } catch { return tell('This browser shows no 3D here. Try it on a computer with Chrome, Edge, Firefox or Safari.'); }
  try {
    // He stands there before the program has arrived: which way he looks is known for the sample.
    SAMPLE.data = await bytes('man.vrm');
    SAMPLE.front = [0, 0, -1];
    await stage.show(SAMPLE.data, SAMPLE.front);
    hero = SAMPLE;
    tell('Pick what he should do.');
    load().catch(() => { /* asked for again when a character is dropped */ });
  } catch (e) {
    tell(`Something did not load: ${e.message}. Reload the page.`);
  }
}
open();

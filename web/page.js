// The page: a word is pressed, the program makes the movement, the stage shows it.
import { load, untpose } from './untpose.js';
import { MOVEMENTS } from './movements.js';
import { whole } from './part.js';
import { Stage } from './stage.js';

const $ = id => document.getElementById(id);
const tell = text => { $('tell').textContent = text; };
const bytes = async url => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url} did not arrive (${r.status})`);
  return new Uint8Array(await r.arrayBuffer());
};

/** Several cores need two headers that the host of this page does not send; a service worker adds them, and the page starts anew once. */
async function cores() {
  if (globalThis.crossOriginIsolated || !navigator.serviceWorker || sessionStorage.cores) return;
  sessionStorage.cores = 'asked';
  try {
    await navigator.serviceWorker.register('sw.js');
    await navigator.serviceWorker.ready;
    location.reload();
    await new Promise(() => {});
  } catch { /* one core does it too, only slower */ }
}

const SAMPLE = { name: 'sample', file: 'hero.vrm', sample: true };
let hero, stage, job, buttons;

/** What the program says is wrong, without the name of the file it got from this page. */
const why = lines => (lines.findLast(l => l.startsWith('error:')) ?? 'error: it stopped without a word').replace(/^error: (hero\.\w+: )?/, '');

async function own(file) {
  const kind = file.name.split('.').pop().toLowerCase();
  if (!['glb', 'vrm', 'fbx'].includes(kind)) return tell(kind === 'gltf' ? 'A .gltf keeps its parts in other files. Save it as one .glb and drop that.' : `A .${kind} file does not work here. It takes GLB, VRM and FBX.`);
  stop();
  tell(`Reading ${file.name}`);
  let data = new Uint8Array(await file.arrayBuffer());
  try {
    if (kind === 'fbx') data = await (await import('./fbx.js')).toGlb(data);
    await take({ name: file.name.replace(/\.\w+$/, ''), file: kind === 'vrm' ? 'hero.vrm' : 'hero.glb', data });
    tell(`${file.name} is here. Pick what it should do.`);
    $('own').textContent = 'Use another character';
    $('back').hidden = false;
  } catch (e) {
    tell(`${file.name}: ${e.message}`);
  }
}

/** A character comes onto the stage once the program has found its bones. */
async function take(next) {
  await load(part => { if (part < 1) tell(`Fetching the program, ${Math.round(part * 100)}%`); });
  const { code, lines } = await untpose(['rig', next.file], { [next.file]: next.data }, { threads: 1 });
  if (code) throw new Error(why(lines));
  if (!lines[0].startsWith('biped')) throw new Error('it does not stand on two legs, and the movements on this page are recordings of people. untpose on your computer can make an animal walk.');
  next.front = lines.join(' ').match(/faces \[([^\]]+)\]/)?.[1].split(',').map(Number) ?? [0, 0, 1];
  await stage.show(next.data, next.front);
  hero = next;
  press();
  $('take').hidden = $('take-vrma').hidden = true;
}

function press(move, busy = false) {
  MOVEMENTS.forEach((m, i) => {
    buttons[i].setAttribute('aria-pressed', m === move);
    buttons[i].setAttribute('aria-busy', busy && m === move);
  });
}

function stop() {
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
  const { code, files, lines } = await untpose(['move', hero.file, name, 'out.glb', '--brain', 'none'], { [hero.file]: hero.data, [name]: keys }, { signal });
  if (code) throw new Error(why(lines));
  return files['out.glb'];
}

async function make(move) {
  stop();
  const me = job = new AbortController(), begun = performance.now(), took = () => (performance.now() - begun) / 1000;
  const ticking = hero.sample ? 0 : setInterval(() => tell(`Fitting it to this body, ${Math.round(took())} s`), 250);
  document.body.dataset.colour = move.colour;
  press(move, true);
  buttons[MOVEMENTS.indexOf(move)].scrollIntoView({ block: 'nearest' });
  try {
    const out = await (hero.sample ? ready(move) : here(move, me.signal));
    if (me.signal.aborted) return;
    const { seconds } = await stage.show(out, hero.front, true);
    if (me.signal.aborted) return;
    clearInterval(ticking);
    tell(hero.sample ? 'Now try it with your own character.' : `${seconds.toFixed(1)} s of movement, worked out on your computer in ${took().toFixed(1)} s.`);
    URL.revokeObjectURL($('take').href);
    $('take').href = URL.createObjectURL(new Blob([out], { type: 'model/gltf-binary' }));
    $('take').download = `${hero.name}-${move.word.replaceAll(' ', '-')}.glb`;
    $('take').hidden = false;
    $('take-vrma').hidden = !stage.named;
    press(move);
  } catch (e) {
    if (e.name === 'AbortError') return;
    tell(`That did not work: ${e.message}`);
    press();
  } finally {
    clearInterval(ticking);
    if (job === me) job = undefined;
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
    await take(SAMPLE);
    $('back').hidden = true;
    $('own').textContent = 'Use your own character';
    tell('Pick what he should do.');
  };
  $('take-vrma').onclick = () => {
    const name = $('take').download.replace(/\.glb$/, ''), a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([stage.vrma(name)], { type: 'model/gltf-binary' }));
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

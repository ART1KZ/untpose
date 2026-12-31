// The wall: one character does every movement at once. There is one renderer and one character; it takes the pose of one tile after another.
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { VRMLoaderPlugin, VRMUtils } from '@pixiv/three-vrm';
import { VRMAnimationLoaderPlugin } from '@pixiv/three-vrm-animation';
import { dispose, distance, dress, Lights, TURN } from '../stage.js';
import { Role } from './role.js';

/** So many tiles, side by side, fit into one picture of the renderer: handing over a picture costs as much as drawing a character. */
const SIDE = 3;
/** Longer than this, in milliseconds, no picture should take. A display that shows thirty a second needs 33 for each of them. */
const LONG = 40;
const calm = matchMedia('(prefers-reduced-motion: reduce)');

class Wall {
  constructor(tiles) {
    this.tiles = tiles.map((box, i) => ({ box, file: box.dataset.file, waits: 'waits' in box.dataset, canvas: box.querySelector('canvas'), late: i * 0.37 % 1.6, turn: 0, to: 0 }));
    this.canvas = document.createElement('canvas');
    const r = this.renderer = new THREE.WebGLRenderer({ canvas: this.canvas, alpha: true, antialias: true });
    r.setClearColor(0, 0);
    r.shadowMap.enabled = true;
    r.shadowMap.type = THREE.PCFShadowMap;
    this.scene = new THREE.Scene();
    this.lights = new Lights(r, this.scene, 512);
    this.camera = new THREE.PerspectiveCamera(24, 1, 0.05, 200);
    this.loader = new GLTFLoader();
    this.loader.register(parser => new VRMLoaderPlugin(parser));
    this.moves = new GLTFLoader();
    this.moves.register(parser => new VRMAnimationLoaderPlugin(parser));
    this.many = 3;
    this.slow = 16;
    this.next = 0;
    this.paused = calm.matches;
    const near = new IntersectionObserver(all => { for (const e of all) this.tiles.find(t => t.box === e.target).near = e.isIntersecting; }, { rootMargin: '20px' });
    for (const t of this.tiles) {
      near.observe(t.box);
      // Under the mouse a character turns to show its other side.
      t.box.addEventListener('pointermove', e => { if (e.pointerType === 'mouse') Object.assign(t, { over: true, to: (0.5 - e.offsetX / t.box.clientWidth) * 2.6 }); });
      t.box.addEventListener('pointerleave', () => Object.assign(t, { over: false, to: 0 }));
    }
    new ResizeObserver(() => this.fit()).observe(tiles[0]);
    this.fit();
    document.fonts.ready.then(() => this.fit());
    this.draw = this.draw.bind(this);
    requestAnimationFrame(this.draw);
  }

  fit() {
    const { clientWidth, clientHeight } = this.tiles[0].box, sharp = Math.min(Math.max(devicePixelRatio, 1.5), 2);
    const w = Math.round(clientWidth * sharp), h = Math.round(clientHeight * sharp);
    if (!w) return;
    // The character stands above the words, however many lines they take here.
    const free = Math.min(...this.tiles.map(t => t.box.querySelector('h3').offsetTop)) / clientHeight, room = { x: 0.5, y: 0.04 + free * 0.46, w: 0.94, h: free * 0.92 };
    if (w === this.w && h === this.h && room.h === this.room.h) return;
    Object.assign(this, { w, h, room });
    this.renderer.setSize(w * SIDE, h * SIDE, false);
    this.renderer.setScissorTest(true);
    this.camera.aspect = w / h;
    this.camera.setViewOffset(w, h, (0.5 - room.x) * w, (0.5 - room.y) * h, w, h);
    for (const t of this.tiles) t.drawn = false;
  }

  /** Another character for all of them. */
  async wear(bytes) {
    const turn = this.latest = {};
    const gltf = await this.loader.parseAsync(bytes, '').catch(() => { throw new Error('the file is empty or damaged.'); }), { vrm } = gltf.userData;
    if (turn !== this.latest || !vrm) dispose(gltf.scene);
    if (turn !== this.latest) return false;
    if (!vrm) throw new Error('there is no VRM character in it. The front page takes GLB and FBX too.');
    if (this.vrm) {
      this.scene.remove(this.vrm.scene);
      dispose(this.vrm.scene);
    }
    VRMUtils.rotateVRM0(vrm);
    // It is drawn several hundred times a second: the fewer pieces, shapes and skeletons, the better.
    gather(vrm);
    VRMUtils.combineMorphs(vrm);
    VRMUtils.combineSkeletons(vrm.scene);
    dress(vrm.scene, vrm);
    this.scene.add(vrm.scene);
    this.vrm = vrm;
    this.size = Math.max(1e-3, new THREE.Box3().setFromObject(vrm.scene, true).max.y);
    this.lights.over({ x: 0, z: 0 }, undefined, this.size);
    for (const t of this.tiles) Object.assign(t, { role: undefined, drawn: false, time: 0 });
    return true;
  }

  async learn(t) {
    t.asked = true;
    try {
      const r = await fetch(`${t.file}.vrma`);
      if (!r.ok) throw new Error(`${r.status}`);
      t.movement = (await this.moves.parseAsync(await r.arrayBuffer(), '')).userData.vrmAnimations[0];
    } catch { setTimeout(() => { t.asked = false; }, 5000); }
  }

  draw(now) {
    requestAnimationFrame(this.draw);
    if (!this.vrm) return;
    // As many tiles in one picture as this device can bear.
    const gap = now - (this.before ?? now);
    this.before = now;
    this.slow += (Math.min(gap, 250) - this.slow) * 0.12;
    this.many = Math.min(SIDE * SIDE, Math.max(1, this.many * (this.slow > LONG ? Math.max(0.5, Math.min(0.94, LONG / this.slow)) : 1.03)));
    const many = Math.round(this.many), shown = [];
    for (let i = 0; i < this.tiles.length && shown.length < many; i++) {
      const t = this.tiles[(this.next + i) % this.tiles.length];
      if (!t.near) continue;
      if (!t.movement) { if (!t.asked) this.learn(t); continue; }
      const still = this.paused && !t.over;
      if (still && t.drawn || now - (t.last ?? 0) < 28) continue;
      this.show(t, now, still, shown.length % SIDE * this.w, Math.floor(shown.length / SIDE) * this.h);
      shown.push(t);
      if (shown.length === many) this.next = (this.next + i + 1) % this.tiles.length;
    }
    const { w, h } = this;
    shown.forEach((t, i) => {
      if (t.canvas.width !== w || t.canvas.height !== h) Object.assign(t.canvas, { width: w, height: h });
      const flat = t.flat ??= t.canvas.getContext('2d');
      flat.clearRect(0, 0, w, h);
      flat.globalAlpha = t.role.seen;
      flat.drawImage(this.canvas, i % SIDE * w, (SIDE - 1 - Math.floor(i / SIDE)) * h, w, h, 0, 0, w, h);
      t.drawn = true;
    });
  }

  /** Draws one tile at this place of the picture, counted from below. */
  show(t, now, still, x, y) {
    const begins = !t.role;
    t.role ??= new Role(this.vrm, this.size, t.movement, t.waits);
    const dt = begins || still ? 0 : Math.min((now - t.last) / 1000, 0.2);
    // Whoever stands still shows the middle of the movement, there one sees what it is.
    if (begins) t.time = still ? t.role.length * 0.45 : -t.late;
    t.time += dt;
    t.last = now;
    t.turn += (t.to - t.turn) * (1 - Math.exp(-dt * 9));
    t.role.play(Math.max(0, t.time), dt);

    const { box } = t.role, far = distance({ high: Math.max(box.high, this.size * 0.75) * 1.05, wide: box.wide }, this.camera, this.room), a = TURN + t.turn;
    this.camera.position.set(box.x + Math.sin(a) * far, box.y + far * 0.05, box.z + Math.cos(a) * far);
    this.camera.near = far / 50;
    this.camera.far = far * 20;
    this.camera.lookAt(box.x, box.y, box.z);
    this.camera.updateProjectionMatrix();
    this.renderer.setViewport(x, y, this.w, this.h);
    this.renderer.setScissor(x, y, this.w, this.h);
    this.renderer.render(this.scene, this.camera);
  }
}

/** Older characters from VRoid have their hair in a hundred pieces that share their points and their paint. They become one. */
function gather(vrm) {
  const kinds = [], paint = o => [o.material].flat()[0];
  vrm.scene.traverse(o => {
    if (!o.isSkinnedMesh || !o.geometry.index || Object.keys(o.geometry.morphAttributes).length) return;
    const like = kinds.find(([x]) => x.parent === o.parent && x.skeleton === o.skeleton && paint(x) === paint(o) && x.geometry.attributes.position === o.geometry.attributes.position);
    if (like) like.push(o);
    else kinds.push([o]);
  });
  for (const [first, ...more] of kinds) {
    if (!more.length) continue;
    const { geometry } = first, all = new Uint32Array([first, ...more].reduce((n, o) => n + o.geometry.index.count, 0));
    let at = 0;
    for (const o of [first, ...more]) {
      all.set(o.geometry.index.array, at);
      at += o.geometry.index.count;
    }
    geometry.setIndex(new THREE.BufferAttribute(all, 1));
    for (const g of geometry.groups) g.count = all.length;
    for (const o of more) o.removeFromParent();
  }
  const worn = new Set();
  vrm.scene.traverse(o => { for (const m of [o.material].flat()) worn.add(m); });
  if (vrm.materials) vrm.materials = vrm.materials.filter(m => worn.has(m));
}

const $ = id => document.getElementById(id), tell = text => { $('tell').textContent = text; };
let wall;

const sample = async () => {
  const r = await fetch('../man.vrm');
  if (!r.ok) throw new Error(`the sample character did not arrive (${r.status})`);
  return r.arrayBuffer();
};

async function own(file) {
  if (!/\.vrm$/i.test(file.name)) return tell(`${file.name} is not a .vrm file. The front page takes GLB and FBX too.`);
  tell(`Reading ${file.name}`);
  try {
    if (!await wall.wear(await file.arrayBuffer())) return;
    tell(`${file.name} does all of them now.`);
    $('back').hidden = false;
    $('own').textContent = 'Use another character';
  } catch (e) { tell(`${file.name} could not be shown: ${e.message}`); }
}

function pause(on) {
  wall.paused = on;
  $('pause').textContent = on ? 'Let them move' : 'Hold still';
}

try {
  wall = new Wall([...document.querySelectorAll('.tile[data-file]')]);
  pause(calm.matches);
  $('controls').hidden = false;
  $('file').addEventListener('change', e => { if (e.target.files[0]) own(e.target.files[0]); e.target.value = ''; });
  $('pause').addEventListener('click', () => pause(!wall.paused));
  $('back').addEventListener('click', async () => {
    try {
      if (!await wall.wear(await sample())) return;
      $('back').hidden = true;
      $('own').textContent = 'Use your own character';
      tell('');
    } catch { tell('The sample could not be loaded. Try again.'); }
  });
  const files = e => [...e.dataTransfer?.types ?? []].includes('Files');
  let deep = 0;
  const drag = on => document.body.classList.toggle('dragging', on);
  addEventListener('dragenter', e => { if (files(e)) { e.preventDefault(); deep++; drag(true); } });
  addEventListener('dragover', e => { if (files(e)) e.preventDefault(); });
  addEventListener('dragleave', e => { if (files(e) && --deep <= 0) { deep = 0; drag(false); } });
  addEventListener('drop', e => {
    if (!files(e)) return;
    e.preventDefault();
    deep = 0;
    drag(false);
    if (e.dataTransfer.files[0]) own(e.dataTransfer.files[0]);
  });
  tell('The character is on its way.');
  if (await wall.wear(await sample())) tell('');
} catch (e) {
  tell(wall ? `${e.message}. The files below are here all the same.` : 'This browser cannot show 3D here. The files below are here all the same.');
}

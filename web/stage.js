// The studio: shows a character, plays its movement and keeps the camera on it.
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { VRMLoaderPlugin, VRMUtils } from '@pixiv/three-vrm';
import { bones, vrma } from './vrma.js';

export const TURN = 0.38;

/** The light of the studio and the floor that only its shadow shows. */
export class Lights {
  constructor(renderer, scene, sharp = 2048) {
    const room = new THREE.PMREMGenerator(renderer);
    scene.environment = room.fromScene(new RoomEnvironment(), 0.04).texture;
    scene.environmentIntensity = 0.55;
    const sun = this.sun = new THREE.DirectionalLight(0xfff4ea, 2.5);
    sun.castShadow = true;
    sun.shadow.mapSize.set(sharp, sharp);
    sun.shadow.radius = 7 * sharp / 2048;
    sun.shadow.normalBias = 0.02;
    this.floor = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.ShadowMaterial({ opacity: 0.26, color: 0x2a0b03 }));
    this.floor.rotation.x = -Math.PI / 2;
    this.floor.receiveShadow = true;
    scene.add(sun, sun.target, new THREE.HemisphereLight(0xffffff, 0xffd9c4, 1.1), this.floor);
  }

  /** They go where the character of this size is. */
  over(at, [x, , z] = [0, 0, 1], size = 1.7) {
    this.sun.target.position.set(at.x, 0, at.z);
    this.sun.position.set(at.x + (x - z * 0.75) * size * 1.6, size * 3.1, at.z + (z + x * 0.75) * size * 1.6);
    const c = this.sun.shadow.camera, far = size * 1.5;
    if (c.top !== far) {
      Object.assign(c, { left: -far, right: far, top: far, bottom: -far, near: size * 0.1, far: size * 8 });
      c.updateProjectionMatrix();
      this.floor.scale.setScalar(size * 60);
    }
    this.floor.position.set(at.x, 0, at.z);
  }
}

/** How far the camera stands for a box of this size to fill its part of the picture. */
export function distance({ wide, high }, { fov, aspect }, room) {
  const half = Math.tan(THREE.MathUtils.degToRad(fov / 2)), d = wide / 2;
  return d + Math.max(high / 2 / half / room.h, d / half / aspect / room.w);
}

/** What every character needs before it is shown. */
export function dress(model, vrm) {
  model.traverse(o => {
    if (o.isMesh) Object.assign(o, { castShadow: true, receiveShadow: !vrm, frustumCulled: false });
  });
  // An outline thinner than a pixel falls into dots: it gets one width on the screen, near or far.
  for (const m of vrm?.materials ?? []) if (m.isOutline) Object.assign(m, { outlineWidthMode: 'screenCoordinates', outlineWidthFactor: 0.0036 });
}

export class Stage {
  constructor(canvas) {
    this.canvas = canvas;
    const r = this.renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true });
    r.setClearColor(0, 0);
    r.shadowMap.enabled = true;
    r.shadowMap.type = THREE.PCFShadowMap;
    this.scene = new THREE.Scene();
    this.lights = new Lights(r, this.scene);
    this.camera = new THREE.PerspectiveCamera(24, 1, 0.05, 200);
    const c = this.controls = new OrbitControls(this.camera, canvas);
    Object.assign(c, { enablePan: false, enableZoom: false, enableDamping: true, minPolarAngle: 0.9, maxPolarAngle: 1.62 });
    // On a phone a finger that goes up or down moves the page.
    canvas.style.touchAction = 'pan-y';
    c.addEventListener('start', () => { this.held = true; });
    c.addEventListener('end', () => { this.held = false; });
    this.clock = new THREE.Clock();
    this.goal = new THREE.Vector3(0, 1, 0);
    this.far = this.farGoal = 5;
    this.size = 1.7;
    this.loader = new GLTFLoader();
    this.loader.register(parser => new VRMLoaderPlugin(parser));
    this.plain = new GLTFLoader();
    new ResizeObserver(() => this.fit()).observe(canvas);
    this.fit();
    r.setAnimationLoop(() => this.draw());
  }

  /** The words stand on the left, on a phone below: the character gets the middle of what is left. */
  fit() {
    const w = this.canvas.clientWidth || 1, h = this.canvas.clientHeight || 1, phone = w <= 820;
    this.renderer.setPixelRatio(Math.min(Math.max(devicePixelRatio, 1.5), 2));
    this.renderer.setSize(w, h, false);
    this.camera.aspect = w / h;
    this.room = phone ? { x: 0.5, y: 0.285, w: 0.94, h: 0.42 } : { x: 0.7, y: 0.52, w: 0.52, h: 0.8 };
    this.camera.setViewOffset(w, h, (0.5 - this.room.x) * w, (0.5 - this.room.y) * h, w, h);
    this.camera.updateProjectionMatrix();
    if (this.box) this.farGoal = this.distance(this.box);
  }

  distance(box) {
    return distance(box, this.camera, this.room);
  }

  /** Reads a file and puts it on the stage. `front` is where the character looks. */
  async show(bytes, front, play) {
    const turn = this.latest = {};
    const buffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
    const gltf = await this.loader.parseAsync(buffer, '').catch(() => this.plain.parseAsync(buffer.slice(0), ''));
    // Something else has been asked for while this one was read.
    if (turn !== this.latest) return void dispose(gltf.scene);
    const model = gltf.scene, vrm = gltf.userData.vrm;
    this.clear();
    this.model = model;
    this.gltf = gltf;
    this.named = vrm && bones(vrm);
    this.paint = vrm?.materials ?? [];
    dress(model, vrm);
    this.scene.add(model);
    model.updateMatrixWorld(true);
    this.bones = [];
    model.traverse(o => { if (o.isBone) this.bones.push(o); });
    if (!this.bones.length) model.traverse(o => { if (o.isMesh) this.bones.push(o); });
    const first = !this.box || front !== this.front;
    this.front = front;
    const clip = play && gltf.animations.at(-1);
    if (clip) {
      this.mixer = new THREE.AnimationMixer(model);
      this.box = this.measure(clip);
      this.start(clip);
    } else this.box = this.measure();
    this.farGoal = this.distance(this.box);
    if (first) this.stand();
    return { seconds: clip?.duration, frames: clip?.tracks[0]?.times.length };
  }

  /** The movement that plays now as a file for any VRM character; nothing if this character is none. */
  vrma(name, credit) {
    const clip = this.gltf.animations.at(-1);
    if (!this.named || !clip) return undefined;
    const at = this.actions?.map(a => a.time);
    const file = vrma({ gltf: this.gltf, clip, bones: this.named, name, credit });
    this.start(clip);
    this.actions[0].time = at?.[this.turn] ?? 0;
    return file;
  }

  /** How much room it needs, from where its bones go, and where its middle is at every moment. */
  measure(clip) {
    const all = new THREE.Box3(), now = new THREE.Box3(), p = new THREE.Vector3(), steps = clip ? 24 : 1;
    let wide = 0;
    this.path = [];
    const action = clip && this.mixer.clipAction(clip).play();
    for (let i = 0; i < steps; i++) {
      if (action) this.mixer.setTime(clip.duration * i / steps);
      this.model.updateMatrixWorld(true);
      now.makeEmpty();
      for (const b of this.bones) now.expandByPoint(b.getWorldPosition(p));
      const mid = now.getCenter(new THREE.Vector3());
      this.path.push(mid);
      wide = Math.max(wide, now.max.x - now.min.x, now.max.z - now.min.z);
      all.expandByPoint(now.min).expandByPoint(now.max);
    }
    action?.stop();
    if (!clip) {
      this.size = Math.max(1e-3, all.max.y - all.min.y);
      // A big head or a hat goes far beyond the last bone.
      const skin = new THREE.Box3().setFromObject(this.model, true);
      this.over = Math.max(this.size * 0.06, skin.max.y - all.max.y);
      this.beside = Math.max(this.size * 0.12, skin.max.x - skin.min.x - (all.max.x - all.min.x));
    }
    const top = all.max.y + this.over, low = Math.min(0, all.min.y);
    return { high: Math.max(top - low, this.size * 0.6) + this.size * 0.06, wide: wide + this.beside, middle: (top + low) / 2 };
  }

  start(clip) {
    this.length = clip.duration;
    this.actions = [clip, clip.clone()].map(c => {
      const a = this.mixer.clipAction(c);
      a.setLoop(THREE.LoopOnce);
      a.clampWhenFinished = true;
      return a;
    });
    this.turn = 0;
    this.rest = 0;
    this.actions[0].play();
  }

  /** At its end it holds for a moment and flows into its beginning. */
  again(dt) {
    const a = this.actions?.[this.turn];
    if (!a || a.time < this.length - 1e-3) return;
    this.rest += dt;
    if (this.rest < 0.7) return;
    this.rest = 0;
    this.turn = 1 - this.turn;
    this.actions[this.turn].reset().play();
    a.crossFadeTo(this.actions[this.turn], 0.35, false);
  }

  stand() {
    const [x, , z] = this.front ?? [0, 0, 1], a = Math.atan2(x, z) + TURN;
    this.goal.set(0, this.box.middle, 0);
    this.controls.target.copy(this.goal);
    this.far = this.farGoal * 1.12;
    this.camera.position.set(Math.sin(a), 0.1, Math.cos(a)).setLength(this.far).add(this.goal);
  }

  /** Somebody who stands still needs no new picture, and while the program works every core is its own: then six pictures a second will do. */
  idle() {
    const now = performance.now(), eye = this.camera.position;
    const still = !this.mixer && this.seen?.equals(eye) && Math.abs(this.far - this.farGoal) < 1e-3 * this.far;
    this.seen = eye.clone();
    const wait = this.held ? 0 : still ? 400 : this.busy ? 160 : 0;
    if (now - (this.last ?? 0) < wait) return true;
    this.last = now;
    return false;
  }

  draw() {
    if (this.idle()) return void this.controls.update();
    const dt = Math.min(this.clock.getDelta(), 0.2);
    if (this.model) {
      this.mixer?.update(dt);
      this.again(dt);
      for (const m of this.paint) m.update?.(dt);
      this.model.updateMatrixWorld(true);
      const now = new THREE.Box3(), p = new THREE.Vector3();
      for (const b of this.bones) now.expandByPoint(b.getWorldPosition(p));
      now.getCenter(p);
      this.goal.set(p.x, this.box.middle, p.z);
      const t = this.controls.target, before = t.clone();
      t.lerp(this.goal, 1 - Math.exp(-dt * 3.2));
      this.camera.position.add(before.negate().add(t));
      this.far += (this.farGoal - this.far) * (1 - Math.exp(-dt * 3.5));
      const arm = this.camera.position.clone().sub(t).setLength(this.far);
      this.camera.position.copy(t).add(arm);
      this.camera.near = this.far / 50;
      this.camera.far = this.far * 20;
      this.camera.updateProjectionMatrix();
      this.lights.over(t, this.front, this.size);
    }
    this.controls.update();
    this.renderer.render(this.scene, this.camera);
  }

  clear() {
    this.mixer?.stopAllAction();
    this.mixer = this.actions = undefined;
    if (!this.model) return;
    this.scene.remove(this.model);
    dispose(this.model);
    this.model = undefined;
  }
}

/** Every movement brings its character along: without this each of them would leave its pictures in the graphics card. */
export function dispose(model) {
  const pictures = new Set();
  model.traverse(o => {
    for (const m of [o.material].flat()) for (const v of [...Object.values(m ?? {}), ...Object.values(m?.uniforms ?? {}).map(u => u?.value)]) if (v?.isTexture) pictures.add(v.image);
  });
  VRMUtils.deepDispose(model);
  for (const p of pictures) p?.close?.();
}

// The movement on the stage as a .vrma: a file of its own that plays on every VRM character, not only on this one.
// https://github.com/vrm-c/vrm-specification/tree/master/specification/VRMC_vrm_animation-1.0
import * as THREE from 'three';

const FLOAT = 5126;
/** These belong to the eyes, which the format tells in another way. */
// A face from VRoid is moved in its three parts, brows, eyes and mouth; the feeling that a VRM knows is all of them together.
const FEELINGS = { Joy: 'happy', Fun: 'relaxed', Angry: 'angry', Sorrow: 'sad', Surprised: 'surprised' };
const NOT_HERE = new Set(['leftEye', 'rightEye', 'lookUp', 'lookDown', 'lookLeft', 'lookRight', 'neutral']);

/** The bones that a VRM names, with where they stand before anybody moves. Asked right after loading. */
export function bones(vrm) {
  vrm.scene.updateMatrixWorld(true);
  const all = [];
  for (const [name, { node }] of Object.entries(vrm.humanoid.rawHumanBones)) {
    if (NOT_HERE.has(name)) continue;
    all.push({ name, node, at: node.getWorldPosition(new THREE.Vector3()), turn: node.getWorldQuaternion(new THREE.Quaternion()) });
  }
  for (const b of all) {
    for (let p = b.node.parent; p && !b.parent; p = p.parent) b.parent = all.find(x => x.node === p);
  }
  return all;
}

/** Plays `clip` on the character from its first moment to its last and writes down what every named bone and every feeling does. */
export function vrma({ gltf, clip, bones, name, credit, fps = 30 }) {
  const { vrm } = gltf.userData, n = Math.max(2, Math.round(clip.duration * fps) + 1), mixer = new THREE.AnimationMixer(vrm.scene);
  const times = Float32Array.from({ length: n }, (_, f) => clip.duration * f / (n - 1));
  // A VRM of the old kind looks backwards; in this format everybody looks forwards.
  const back = vrm.meta?.metaVersion === '0' ? -1 : 1;
  const place = v => [v.x * back, v.y, v.z * back], turned = q => [q.x * back, q.y, q.z * back, q.w];
  const turns = bones.map(() => new Float32Array(n * 4)), hips = bones.findIndex(b => b.name === 'hips'), way = new Float32Array(n * 3);
  const feelings = faces(gltf).map(e => ({ ...e, weights: new Float32Array(n) }));
  const q = new THREE.Quaternion(), v = new THREE.Vector3();

  mixer.clipAction(clip).setLoop(THREE.LoopOnce).play().clampWhenFinished = true;
  for (let f = 0; f < n; f++) {
    mixer.setTime(Math.min(times[f], clip.duration - 1e-4));
    vrm.scene.updateMatrixWorld(true);
    // How far each bone has turned from its rest, seen from the room: that is the same for every skeleton in a T-pose.
    for (const b of bones) b.now = b.node.getWorldQuaternion(new THREE.Quaternion()).multiply(q.copy(b.turn).invert());
    bones.forEach((b, i) => {
      const own = b.parent ? b.parent.now.clone().invert().multiply(b.now) : b.now;
      const to = turned(own.normalize()), t = turns[i], k = 4 * f;
      // The short way round from the frame before.
      const flip = f && to.reduce((s, x, j) => s + x * t[k - 4 + j], 0) < 0 ? -1 : 1;
      to.forEach((x, j) => { t[k + j] = x * flip; });
    });
    way.set(place(bones[hips].node.getWorldPosition(v)), 3 * f);
    const left = new Map();
    for (const e of feelings) {
      const have = (m, i) => left.get(m)?.[i] ?? m.morphTargetInfluences[i] ?? 0;
      const all = e.binds.map(b => have(b.mesh, b.index) / b.weight), w = e.any ? Math.max(...all) : Math.min(...all);
      if (w < 0.004) continue;
      e.weights[f] = Math.min(1, w);
      for (const b of e.binds) (left.get(b.mesh) ?? left.set(b.mesh, {}).get(b.mesh))[b.index] = have(b.mesh, b.index) - w * b.weight;
    }
  }
  mixer.stopAllAction();
  mixer.uncacheRoot(vrm.scene);
  return write({ bones, times, turns, hips, way, place, name, credit, feelings: feelings.filter(e => e.weights.some(w => w > 0)) });
}

/** What the face can do and the shapes behind it. The ones made of more shapes come first: they say more about what is meant. */
function faces({ userData: { vrm }, parser }) {
  const all = [], parts = {};
  vrm.scene.traverse(mesh => {
    // Characters of the old kind keep the names of their shapes where three.js does not look.
    const from = parser.json.meshes[parser.associations.get(mesh)?.meshes];
    for (const [index, shape] of ((mesh.isMesh && (from?.extras ?? from?.primitives[0].extras)?.targetNames) || []).entries()) {
      const name = FEELINGS[String(shape).match(/Fcl_(?:BRW|EYE|MTH)_(\w+)$/)?.[1]];
      if (name) (parts[name] ??= []).push({ mesh, index, weight: 1 });
    }
  });
  for (const [name, binds] of Object.entries(parts)) all.push({ name, preset: true, any: true, binds });
  for (const e of vrm.expressionManager?.expressions ?? []) {
    const binds = (e.binds ?? e._binds ?? []).filter(b => b.primitives && b.weight > 0).flatMap(b => b.primitives.map(mesh => ({ mesh, index: b.index, weight: b.weight })));
    if (binds.length && !NOT_HERE.has(e.expressionName) && !parts[e.expressionName.toLowerCase()]) all.push({ name: e.expressionName, preset: e.expressionName in vrm.expressionManager.presetExpressionMap, binds });
  }
  return all.sort((a, b) => b.binds.length - a.binds.length);
}

function write({ bones, times, turns, hips, way, place, name, credit, feelings }) {
  const parts = [], accessors = [], bufferViews = [];
  let size = 0;
  const store = (data, type, more = {}) => {
    bufferViews.push({ buffer: 0, byteOffset: size, byteLength: data.byteLength });
    parts.push(data);
    size += data.byteLength;
    accessors.push({ bufferView: bufferViews.length - 1, componentType: FLOAT, count: data.length / { SCALAR: 1, VEC3: 3, VEC4: 4 }[type], type, ...more });
    return accessors.length - 1;
  };
  const time = store(times, 'SCALAR', { min: [times[0]], max: [times.at(-1)] });
  const nodes = bones.map(b => {
    const at = b.parent ? b.at.clone().sub(b.parent.at) : b.at;
    const children = bones.flatMap((x, i) => x.parent === b ? [i] : []);
    return { name: b.name, translation: place(at), ...(children.length && { children }) };
  });
  const samplers = [], channels = [];
  const track = (node, path, output, input = time) => { channels.push({ sampler: samplers.length, target: { node, path } }); samplers.push({ input, output, interpolation: 'LINEAR' }); };
  // A finger that keeps its bend for the whole clip needs to say so only once.
  let first;
  bones.forEach((_, i) => {
    const t = turns[i], still = t.every((x, k) => Math.abs(x - t[k % 4]) < 5e-4);
    track(i, 'rotation', store(still ? t.slice(0, 4) : t, 'VEC4'), still ? first ??= store(new Float32Array(1), 'SCALAR', { min: [0], max: [0] }) : time);
  });
  track(hips, 'translation', store(way, 'VEC3'));
  const expressions = {};
  for (const e of feelings) {
    const data = new Float32Array(3 * times.length);
    e.weights.forEach((w, f) => { data[3 * f] = w; });
    (expressions[e.preset ? 'preset' : 'custom'] ??= {})[e.name] = { node: nodes.length };
    nodes.push({ name: e.name });
    track(nodes.length - 1, 'translation', store(data, 'VEC3'));
  }
  const words = new TextEncoder().encode(JSON.stringify({
    asset: { version: '2.0', generator: 'untpose, https://github.com/ART1KZ/untpose', ...(credit && { copyright: credit }) },
    extensionsUsed: ['VRMC_vrm_animation'],
    extensions: {
      VRMC_vrm_animation: {
        specVersion: '1.0',
        humanoid: { humanBones: Object.fromEntries(bones.map((b, i) => [b.name, { node: i }])) },
        ...(feelings.length && { expressions }),
      },
    },
    scene: 0,
    scenes: [{ nodes: nodes.flatMap((_, i) => bones[i]?.parent ? [] : [i]) }],
    nodes, accessors, bufferViews, buffers: [{ byteLength: size }],
    animations: [{ name, samplers, channels }],
  }));
  const pad = (4 - words.length % 4) % 4, whole = new Uint8Array(28 + words.length + pad + size), v = new DataView(whole.buffer);
  [0x46546c67, 2, whole.length, words.length + pad, 0x4e4f534a].forEach((x, i) => v.setUint32(4 * i, x, true));
  whole.fill(32, 20 + words.length, 20 + words.length + pad).set(words, 20);
  let at = 20 + words.length + pad;
  v.setUint32(at, size, true);
  v.setUint32(at + 4, 0x004e4942, true);
  at += 8;
  for (const p of parts) { whole.set(new Uint8Array(p.buffer, p.byteOffset, p.byteLength), at); at += p.byteLength; }
  return whole;
}

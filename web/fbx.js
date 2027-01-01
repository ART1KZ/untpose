// FBX, as Mixamo and most shops give it, becomes the GLB that the program reads.
import { LoadingManager } from 'three';
import { FBXLoader } from 'three/addons/loaders/FBXLoader.js';
import { GLTFExporter } from 'three/addons/exporters/GLTFExporter.js';

/**
 * A bone that moves several meshes comes once for each of them, one inside the other. Only the outermost goes on to the next bone of the limb;
 * a mesh that hangs on the others has skin on loose ends, and the program finds no legs in it. So every mesh gets the outermost, and the others go.
 */
function once(model) {
  const outermost = b => b.parent?.ID === b.ID ? outermost(b.parent) : b, spare = new Set();
  model.traverse(o => {
    if (!o.isSkinnedMesh) return;
    o.skeleton.bones = o.skeleton.bones.map(b => {
      const bone = outermost(b);
      if (bone !== b) spare.add(b);
      return bone;
    });
  });
  for (const b of spare) b.removeFromParent();
}

export async function toGlb(data) {
  const pictures = new LoadingManager();
  // A picture that is not inside lies on somebody's disk: nothing is asked of the host of this page under its name.
  pictures.setURLModifier(url => /^(blob|data):/.test(url) ? url : 'data:,');
  let coming;
  pictures.onStart = () => { coming = new Promise(done => { pictures.onLoad = done; }); };
  const model = new FBXLoader(pictures).parse(data.buffer, '');
  // The character is there at once and its pictures a moment later; a GLB cannot be written before, nor with one that never comes.
  await coming;
  model.traverse(o => {
    for (const m of [o.material ?? []].flat()) for (const [k, v] of Object.entries(m)) if (v?.isTexture && !v.image) m[k] = null;
  });
  // An FBX says how many centimetres its unit has; a GLB counts in metres.
  model.scale.multiplyScalar((model.userData.unitScaleFactor ?? 1) / 100);
  once(model);
  // Blender writes a white glow with no strength for everything that does not glow, and the strength is lost on the way: then all of it is white.
  model.traverse(o => {
    for (const m of [o.material ?? []].flat()) {
      m.emissive?.multiplyScalar(Math.min(1, m.emissiveIntensity));
      // Several meshes can wear the same material.
      m.emissiveIntensity = 1;
    }
  });
  const out = await new GLTFExporter().parseAsync(model, { binary: true, animations: [], onlyVisible: true });
  return new Uint8Array(out);
}

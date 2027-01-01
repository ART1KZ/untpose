// FBX, as Mixamo and most shops give it, becomes the GLB that the program reads.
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
  const model = new FBXLoader().parse(data.buffer, '');
  // An FBX says how many centimetres its unit has; a GLB counts in metres.
  model.scale.multiplyScalar((model.userData.unitScaleFactor ?? 1) / 100);
  once(model);
  const out = await new GLTFExporter().parseAsync(model, { binary: true, animations: [], onlyVisible: true });
  return new Uint8Array(out);
}

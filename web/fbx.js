// FBX, as Mixamo and most shops give it, becomes the GLB that the program reads.
import { FBXLoader } from 'three/addons/loaders/FBXLoader.js';
import { GLTFExporter } from 'three/addons/exporters/GLTFExporter.js';

export async function toGlb(data) {
  const model = new FBXLoader().parse(data.buffer, '');
  // An FBX says how many centimetres its unit has; a GLB counts in metres.
  model.scale.multiplyScalar((model.userData.unitScaleFactor ?? 1) / 100);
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

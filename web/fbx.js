// FBX, as Mixamo and most shops give it, becomes the GLB that the program reads.
import { LoadingManager } from 'three';
import { FBXLoader } from 'three/addons/loaders/FBXLoader.js';
import { GLTFExporter } from 'three/addons/exporters/GLTFExporter.js';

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
  const out = await new GLTFExporter().parseAsync(model, { binary: true, animations: [], onlyVisible: true });
  return new Uint8Array(out);
}

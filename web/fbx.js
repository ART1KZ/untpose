// FBX, as Mixamo and most shops give it, becomes the GLB that the program reads.
import { FBXLoader } from 'three/addons/loaders/FBXLoader.js';
import { GLTFExporter } from 'three/addons/exporters/GLTFExporter.js';

export async function toGlb(data) {
  const model = new FBXLoader().parse(data.buffer, '');
  // Files of FBX count in centimetres.
  const out = await new GLTFExporter().parseAsync(model, { binary: true, animations: [], onlyVisible: true });
  return new Uint8Array(out);
}

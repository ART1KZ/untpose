// All movements of the page for every VRM character: `untpose-vrma.zip`, made from the sample without a browser.
import { VRMLoaderPlugin } from '@pixiv/three-vrm';
import { zipSync, strToU8 } from 'fflate';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { halves } from './part.js';
import { bones, vrma } from './vrma.js';

/** The character without its colours: pictures are what only a browser can read. */
function bare(glb) {
  const { words, numbers } = halves(glb), json = JSON.parse(new TextDecoder().decode(words));
  for (const k of ['images', 'textures', 'samplers', 'materials']) delete json[k];
  for (const m of json.meshes) for (const p of m.primitives) delete p.material;
  const vrm = json.extensions.VRM;
  vrm.materialProperties = [];
  delete vrm.meta.texture;
  json.buffers = [{ byteLength: numbers.length, uri: 'body.bin' }];
  return { json: JSON.stringify(json), numbers };
}

/** A character that nobody will look at, only its bones and shapes. */
export async function skeleton(glb) {
  const { json, numbers } = bare(glb), loader = new GLTFLoader();
  loader.register(parser => {
    const load = parser.fileLoader.load.bind(parser.fileLoader);
    parser.fileLoader.load = (url, done, ...rest) => url.endsWith('body.bin') ? done(numbers.buffer.slice(numbers.byteOffset, numbers.byteOffset + numbers.length)) : load(url, done, ...rest);
    return new VRMLoaderPlugin(parser);
  });
  return loader.parseAsync(json, '');
}

export async function movement(glb, name, credit) {
  const gltf = await skeleton(glb);
  return vrma({ gltf, clip: gltf.animations.at(-1), bones: bones(gltf.userData.vrm), name, credit });
}

/** The files by their names; `notes` go into the archive as they are. */
export const pack = (files, notes) => zipSync({ ...Object.fromEntries(Object.entries(notes).map(([k, v]) => [k, strToU8(v)])), ...files }, { level: 9 });

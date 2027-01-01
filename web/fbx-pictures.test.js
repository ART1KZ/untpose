// An FBX that wears pictures, read without a browser: `node --test`. What a browser does with a picture is played by the few lines at the top.
import assert from 'node:assert/strict';
import test from 'node:test';
import { toGlb } from './fbx.js';
import { halves } from './part.js';

const asked = [];
/** A picture arrives a moment after it was asked for, as in a browser, or the browser tells that there is none. */
class Picture extends EventTarget {
  set src(url) {
    asked.push(url);
    setTimeout(() => this.dispatchEvent(new Event(/^(blob:|data:image)/.test(url) ? 'load' : 'error')), 5);
  }
}
const canvas = () => ({ getContext: () => ({ translate() {}, scale() {}, drawImage() {} }), toBlob: done => done(new Blob(['picture'])) });
Object.assign(globalThis, {
  HTMLImageElement: Picture,
  document: { createElementNS: () => Object.assign(new Picture(), { width: 1, height: 1 }), createElement: canvas },
  FileReader: class { readAsArrayBuffer(blob) { blob.arrayBuffer().then(b => { this.result = b; this.onloadend(); }); } },
});

/** One triangle with a coat; `inside` is the picture of the coat, if the file brings it along. */
const triangle = inside => new TextEncoder().encode(`; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXVersion: 7400
}
Objects:  {
	Geometry: 1, "Geometry::", "Mesh" {
		Vertices: *9 {
			a: 0,0,0,100,0,0,0,100,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
	}
	Model: 2, "Model::body", "Mesh" {
		Version: 232
	}
	Material: 3, "Material::coat", "" {
		ShadingModel: "phong"
	}
	Texture: 4, "Texture::coat", "" {
		FileName: "C:\\somebody\\coat.png"
	}
	Video: 5, "Video::coat", "Clip" {
		RelativeFilename: "coat.png"${inside ? `
		Content: ,
			"${inside}"` : ''}
	}
}
Connections:  {
	C: "OO",2,0
	C: "OO",1,2
	C: "OO",3,2
	C: "OP",4,3, "DiffuseColor"
	C: "OO",5,4
}
`);
const words = async fbx => JSON.parse(new TextDecoder().decode(halves(await toGlb(fbx)).words));

test('an FBX keeps the pictures that are inside', async () => {
  const { images, materials } = await words(triangle('cGljdHVyZQ=='));
  assert.equal(images.length, 1);
  assert.ok(materials[0].pbrMetallicRoughness.baseColorTexture);
});

test('an FBX whose pictures stayed on another computer comes without them, and nobody is asked for them', async () => {
  asked.length = 0;
  const { images, meshes } = await words(triangle());
  assert.equal(images, undefined);
  assert.equal(meshes.length, 1);
  assert.deepEqual(asked.filter(url => url.includes('coat')), []);
});

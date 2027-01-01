// An FBX of several meshes on one skeleton, read without a browser: `node --test`.
import assert from 'node:assert/strict';
import test from 'node:test';
import { toGlb } from './fbx.js';
import { halves } from './part.js';

globalThis.FileReader = class { readAsArrayBuffer(blob) { blob.arrayBuffer().then(b => { this.result = b; this.onloadend(); }); } };

/** A thigh and a shin that move as many meshes as it is told, such as a body and its trousers. */
function leg(meshes) {
  const all = Array.from({ length: meshes }, (_, i) => 100 * (i + 1));
  const at = y => `1,0,0,0,0,1,0,0,0,0,1,0,0,${y},0,1`;
  const cluster = (id, y) => `
	Deformer: ${id}, "SubDeformer::", "Cluster" {
		Indexes: *3 {
			a: 0,1,2
		}
		Weights: *3 {
			a: 0.5,0.5,0.5
		}
		TransformLink: *16 {
			a: ${at(y)}
		}
	}`;
  return new TextEncoder().encode(`; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXVersion: 7400
}
Objects:  {
	Model: 1, "Model::thigh", "LimbNode" {
		Version: 232
	}
	Model: 2, "Model::shin", "LimbNode" {
		Version: 232
	}${all.map(n => `
	Geometry: ${n}, "Geometry::", "Mesh" {
		Vertices: *9 {
			a: 0,0,0,100,0,0,0,100,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
	}
	Model: ${n + 1}, "Model::mesh${n}", "Mesh" {
		Version: 232
	}
	Deformer: ${n + 2}, "Deformer::", "Skin" {
		Version: 101
	}${cluster(n + 3, 100)}${cluster(n + 4, 50)}`).join('')}
}
Connections:  {
	C: "OO",1,0
	C: "OO",2,1${all.map(n => `
	C: "OO",${n + 1},0
	C: "OO",${n},${n + 1}
	C: "OO",${n + 2},${n}
	C: "OO",${n + 3},${n + 2}
	C: "OO",${n + 4},${n + 2}
	C: "OO",1,${n + 3}
	C: "OO",2,${n + 4}`).join('')}
}
`);
}

test('meshes of an FBX that share a skeleton share its bones', async () => {
  for (const meshes of [1, 2, 3]) {
    const { nodes, skins } = JSON.parse(new TextDecoder().decode(halves(await toGlb(leg(meshes))).words));
    const [thigh, shin] = ['thigh', 'shin'].map(name => nodes.flatMap((n, i) => n.name === name ? [i] : []));
    assert.deepEqual([thigh.length, shin.length], [1, 1], `${meshes} meshes`);
    assert.deepEqual(nodes[thigh[0]].children, shin);
    assert.deepEqual(skins.map(s => s.joints), Array(meshes).fill([thigh[0], shin[0]]));
  }
});

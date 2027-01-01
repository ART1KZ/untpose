// An FBX that says how strongly it glows, read without a browser: `node --test`.
import assert from 'node:assert/strict';
import test from 'node:test';
import { toGlb } from './fbx.js';
import { halves } from './part.js';

globalThis.FileReader = class { readAsArrayBuffer(blob) { blob.arrayBuffer().then(b => { this.result = b; this.onloadend(); }); } };

/** Two triangles that wear the same red material, which glows white, as strongly as it is told. */
const glowing = strength => new TextEncoder().encode(`; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXVersion: 7400
}
Objects:  {${[10, 20].map(n => `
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
	}`).join('')}
	Material: 3, "Material::coat", "" {
		ShadingModel: "phong"
		Properties70:  {
			P: "DiffuseColor", "Color", "", "A",1,0,0
			P: "EmissiveColor", "Color", "", "A",1,1,1
			P: "EmissiveFactor", "Number", "", "A",${strength}
		}
	}
}
Connections:  {${[10, 20].map(n => `
	C: "OO",${n + 1},0
	C: "OO",${n},${n + 1}
	C: "OO",3,${n + 1}`).join('')}
}
`);

test('an FBX glows as strongly as it says, and not at all if it says so', async () => {
  for (const [strength, glow] of [[0, undefined], [0.5, [0.5, 0.5, 0.5]], [1, [1, 1, 1]], [3, [1, 1, 1]]]) {
    const { materials } = JSON.parse(new TextDecoder().decode(halves(await toGlb(glowing(strength))).words));
    assert.equal(materials.length, 1);
    assert.deepEqual(materials[0].emissiveFactor, glow, `strength ${strength}`);
    assert.deepEqual(materials[0].pbrMetallicRoughness.baseColorFactor, [1, 0, 0, 1]);
  }
});

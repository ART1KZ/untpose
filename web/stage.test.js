// What plays on the stage, without a browser and without a picture of it: `node --test`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import test from 'node:test';
import * as THREE from 'three';
import { skeleton } from './pack.mjs';
import { Stage } from './stage.js';
import { bones } from './vrma.js';

const man = new Uint8Array(fs.readFileSync(new URL('../assets/man.vrm', import.meta.url)));

/** The sample lifts a leg and keeps a finger bent, over and over. */
async function playing() {
  const gltf = await skeleton(man), { vrm } = gltf.userData, [leg, finger] = ['leftUpperLeg', 'leftIndexProximal'].map(name => vrm.humanoid.getRawBoneNode(name));
  const turn = a => new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), a).toArray();
  gltf.animations = [new THREE.AnimationClip('lift', 1, [
    new THREE.QuaternionKeyframeTrack(`${leg.name}.quaternion`, [0, 1], [...turn(0), ...turn(1)]),
    new THREE.QuaternionKeyframeTrack(`${finger.name}.quaternion`, [0, 1], [...turn(0.5), ...turn(0.5)]),
  ])];
  const stage = Object.assign(Object.create(Stage.prototype), { gltf, named: bones(vrm), mixer: new THREE.AnimationMixer(gltf.scene) });
  stage.start(gltf.animations[0]);
  return { stage, pose: () => [...leg.quaternion.toArray(), ...finger.quaternion.toArray()] };
}

test('a movement goes on as before when its .vrma is taken, in whichever round that is', async () => {
  const step = 0.05;
  for (const round of [0, 1, 2]) {
    const [alone, taken] = [await playing(), await playing()];
    for (let i = 0; i < 160; i++) {
      // A round takes a second and the rest at its end.
      if (i === round * 34 + 12) assert.ok(taken.stage.vrma('lift').length > 1000);
      for (const { stage } of [alone, taken]) {
        stage.mixer.update(step);
        stage.again(step);
      }
      const [a, b] = [alone.pose(), taken.pose()];
      assert.ok(a.every((x, k) => Math.abs(x - b[k]) < 1e-6), `taken in round ${round + 1}, ${(i * step).toFixed(2)} s: ${b.map(x => x.toFixed(2))} instead of ${a.map(x => x.toFixed(2))}`);
    }
  }
});

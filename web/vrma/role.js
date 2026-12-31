// One movement on one character. Many of them share the character: each sets the whole pose, and keeps the swing of the hair for itself.
import * as THREE from 'three';
import { createVRMAnimationClip, VRMLookAtQuaternionProxy } from '@pixiv/three-vrm-animation';

const HOLD = 0.7, FLOW = 0.35, STEP = 0.025, LOOKS = 24;
const q = new THREE.Quaternion(), v = new THREE.Vector3();

export class Role {
  /** `size` is how high the character reaches when it stands, hat and all. */
  constructor(vrm, size, movement, waits) {
    Object.assign(this, { vrm, waits });
    if (vrm.lookAt && !vrm.scene.children.some(o => o instanceof VRMLookAtQuaternionProxy)) vrm.scene.add(Object.assign(new VRMLookAtQuaternionProxy(vrm.lookAt), { name: 'look' }));
    const clip = createVRMAnimationClip(movement, vrm);
    this.length = clip.duration;
    this.tracks = clip.tracks.flatMap(track => {
      const dot = track.name.lastIndexOf('.'), node = vrm.scene.getObjectByName(track.name.slice(0, dot)), what = track.name.slice(dot + 1);
      if (what === 'position') stay(track);
      return node ? [{ node, what, at: track.createInterpolant() }] : [];
    });
    this.joints = [...vrm.springBoneManager?.joints ?? []];
    this.box = this.measure(size);
    this.hold = this.settled(size) ? HOLD : 0;
  }

  /** `other` is the moment it comes from, `w` how much of that one is still there. */
  pose(time, other = 0, w = 0) {
    this.vrm.humanoid.resetNormalizedPose();
    this.vrm.expressionManager?.resetValues();
    for (const { node, what, at } of this.tracks) {
      if (what === 'quaternion') {
        node.quaternion.fromArray(at.evaluate(time));
        if (w) node.quaternion.slerp(q.fromArray(at.evaluate(other)), w);
      } else if (what === 'position') {
        node.position.fromArray(at.evaluate(time));
        if (w) node.position.lerp(v.fromArray(at.evaluate(other)), w);
      } else {
        node[what] = at.evaluate(time)[0];
        if (w) node[what] += (at.evaluate(other)[0] - node[what]) * w;
      }
    }
  }

  /** Where in the movement this moment is, and what is left of the pose before. */
  at(time) {
    const { length, hold } = this;
    if (this.waits) return this.pose(length - Math.abs(time % (2 * length) - length));
    // At its end it holds for a moment and flows into its beginning.
    const round = length + hold, now = time % round;
    this.pose(Math.min(now, length), length, time > round ? Math.max(0, 1 - now / FLOW) : 0);
  }

  /** It comes to this moment from `dt` seconds before. */
  play(time, dt) {
    const { vrm, joints } = this, springs = vrm.springBoneManager;
    if (this.hair) joints.forEach((j, i) => { j._currentTail.copy(this.hair[i][0]); j._prevTail.copy(this.hair[i][1]); });
    else {
      this.at(time);
      this.arrive();
      springs?.reset();
      this.hair = joints.map(() => [new THREE.Vector3(), new THREE.Vector3()]);
    }
    // Hair needs every step of the way: one big jump would throw it into the air.
    for (let left = Math.max(1, Math.ceil(dt / STEP)), step = dt / left, first = true; left--;) {
      this.at(Math.max(0, time - left * step));
      // It measures its strands by where their ends were before, and there somebody else has been.
      if (first) this.arrive();
      first = false;
      vrm.update(step);
    }
    joints.forEach((j, i) => { this.hair[i][0].copy(j._currentTail); this.hair[i][1].copy(j._prevTail); });
  }

  arrive() {
    this.vrm.humanoid.update();
    this.vrm.scene.updateMatrixWorld(true);
  }

  /** Whether it has come to rest at its end: somebody in the middle of a step should not freeze there. */
  settled(size) {
    const { humanoid } = this.vrm, feet = ['leftFoot', 'rightFoot', 'leftHand', 'rightHand'].map(name => humanoid.getNormalizedBoneNode(name)).filter(Boolean);
    const [before, after] = [this.length - 0.2, this.length].map(time => {
      this.pose(Math.max(0, time));
      humanoid.normalizedHumanBonesRoot.updateMatrixWorld(true);
      return feet.map(b => b.getWorldPosition(new THREE.Vector3()));
    });
    return before.every((p, i) => p.distanceTo(after[i]) < size * 0.05);
  }

  /** The room it takes from its first moment to its last. */
  measure(size) {
    const { humanoid } = this.vrm, bones = Object.keys(humanoid.humanBones).map(name => humanoid.getNormalizedBoneNode(name)).filter(Boolean);
    const all = new THREE.Box3();
    this.vrm.humanoid.resetNormalizedPose();
    humanoid.normalizedHumanBonesRoot.updateMatrixWorld(true);
    // A big head or a hat goes far beyond the last bone.
    const over = Math.max(size * 0.06, size - humanoid.getNormalizedBoneNode('head').getWorldPosition(v).y);
    for (let i = 0; i <= LOOKS; i++) {
      this.pose(this.length * i / LOOKS);
      humanoid.normalizedHumanBonesRoot.updateMatrixWorld(true);
      for (const b of bones) all.expandByPoint(b.getWorldPosition(v));
    }
    const mid = all.getCenter(new THREE.Vector3()), high = all.max.y + over, low = Math.min(0, all.min.y);
    return { x: mid.x, y: (high + low) / 2, z: mid.z, high: high - low, wide: Math.max(all.max.x - all.min.x, all.max.z - all.min.z) + size * 0.12 };
  }
}

/** Whoever walks away walks on the spot: of the way of the hips only what is quicker than a step is left. */
function stay(track) {
  const { values: way, times } = track, n = times.length, reach = Math.max(1, Math.round(0.45 * (n - 1) / (times[n - 1] || 1)));
  for (const axis of [0, 2]) {
    let slow = Float32Array.from({ length: n }, (_, i) => way[3 * i + axis]);
    for (let turn = 0; turn < 2; turn++) {
      slow = slow.map((_, i) => {
        // At the ends it reaches less far, and equally far to both sides.
        const r = Math.min(reach, i, n - 1 - i);
        let sum = 0;
        for (let k = i - r; k <= i + r; k++) sum += slow[k];
        return sum / (2 * r + 1);
      });
    }
    for (let i = 0; i < n; i++) way[3 * i + axis] -= slow[i];
  }
}

"""Motion brain: fills the time between key poses with human movement.

Runs NVIDIA Kimodo (code Apache-2.0, weights under the NVIDIA Open Model License) on the processor.
  python server.py --kimodo <repo> --weights <folder> [--port 8791]
POST /fill {"frames": n, "keys": [{"frame": f, "root": [x,y,z], "rotations": [[x,y,z,w]...]}], "roles": [...],
            "seed": 1, "steps": 12, "follow": 4.0}
"""
import argparse, json, sys, time, types
from http.server import BaseHTTPRequestHandler, HTTPServer

import numpy as np
import torch

NAMES = {
    "hips": "Hips", "spine": "Spine1", "spine2": "Spine2", "chest": "Chest", "neck": "Neck1", "head": "Head",
    "clavicle.l": "LeftShoulder", "arm.l": "LeftArm", "forearm.l": "LeftForeArm", "hand.l": "LeftHand",
    "clavicle.r": "RightShoulder", "arm.r": "RightArm", "forearm.r": "RightForeArm", "hand.r": "RightHand",
    "thigh.l": "LeftLeg", "shin.l": "LeftShin", "foot.l": "LeftFoot", "toe.l": "LeftToeBase",
    "thigh.r": "RightLeg", "shin.r": "RightShin", "foot.r": "RightFoot", "toe.r": "RightToeBase",
}


class NoText(torch.nn.Module):
    """An empty prompt is all zeros in this model, so the 8B text encoder is not needed."""

    def forward(self, texts):
        return torch.zeros(len(texts), 1, 4096), [1] * len(texts)


def load(repo, weights):
    sys.path.insert(0, repo)
    if not hasattr(torch.jit, "script"):  # removed in recent PyTorch
        torch.jit.script = lambda f=None, *a, **k: f if f is not None else (lambda g: g)
    stub = types.ModuleType("kimodo.model.llm2vec")
    stub.LLM2VecEncoder = None
    sys.modules["kimodo.model.llm2vec"] = stub
    from kimodo.model.loading import instantiate_from_dict
    from omegaconf import OmegaConf

    conf = OmegaConf.merge(OmegaConf.load(f"{weights}/config.yaml"), {"checkpoint_dir": weights})
    conf = OmegaConf.to_container(conf, resolve=True)
    conf.pop("checkpoint_dir")
    conf["text_encoder"] = None
    model = instantiate_from_dict(conf, overrides={"device": "cpu"})
    model.text_encoder = NoText()
    return model.eval()


def matrices(q):
    x, y, z, w = np.moveaxis(np.asarray(q, dtype=np.float64), -1, 0)
    return np.stack([1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w),
                     2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w),
                     2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)], -1).reshape(*x.shape, 3, 3)


def quaternions(m):
    from scipy.spatial.transform import Rotation
    return Rotation.from_matrix(m.reshape(-1, 3, 3)).as_quat().reshape(*m.shape[:-2], 4)


# What to leave open when the turn of a hand or a foot was not asked for.
ENDS = {"hand.l": ("LeftHandThumbEnd", "LeftHandMiddleEnd"), "hand.r": ("RightHandThumbEnd", "RightHandMiddleEnd"),
        "foot.l": ("LeftToeBase",), "foot.r": ("RightToeBase",)}


def constraint(sk, frames, pos, rot, open_joints):
    """Fixes whole poses except the listed (key, joint) pairs: forcing those makes the model snap for one frame."""
    from kimodo.constraints import FullBodyConstraintSet

    class Partial(FullBodyConstraintSet):
        def update_constraints(self, data, index):
            super().update_constraints(data, index)
            pairs, values = index["global_joints_positions"][-1], data["global_joints_positions"][-1]
            number = {int(f): i for i, f in enumerate(self.frame_indices)}
            keep = torch.tensor([(number[int(f)], int(j)) not in open_joints for f, j in pairs])
            index["global_joints_positions"][-1], data["global_joints_positions"][-1] = pairs[keep], values[keep]

    return Partial(sk, frames, pos, rot)


def fill(model, job):

    sk = model.skeleton
    index = sk.bone_index
    parents = [int(p) for p in sk.joint_parents]
    keys, roles = job["keys"], job["roles"]
    given = {index[NAMES[r]]: i for i, r in enumerate(roles) if r in NAMES}
    rot = matrices([k["rotations"] for k in keys])
    world = np.tile(np.eye(3), (len(keys), sk.nbjoints, 1, 1))
    for j in range(sk.nbjoints):
        world[:, j] = rot[:, given[j]] if j in given else world[:, parents[j]]
    rest = sk.neutral_joints.numpy().astype(np.float64)
    pos = np.zeros((len(keys), sk.nbjoints, 3))
    for j in range(sk.nbjoints):
        p = parents[j]
        pos[:, j] = np.array([k["root"] for k in keys]) if p < 0 else pos[:, p] + world[:, p] @ (rest[j] - rest[p])
    frames = torch.tensor([k["frame"] for k in keys])
    open_joints = {(i, index[n]) for i, k in enumerate(keys) for r in k.get("free", []) for n in ENDS.get(r, ())}
    lock = constraint(sk, frames, torch.tensor(pos, dtype=torch.float32), torch.tensor(world, dtype=torch.float32), open_joints)
    face = world[0, index["Hips"]] @ np.array([0.0, 0.0, 1.0])
    torch.manual_seed(int(job.get("seed", 1)))
    out = model([""], [int(job["frames"])], int(job.get("steps", 12)), constraint_lst=[[lock]],
                cfg_weight=[1.0, float(job.get("follow", 4.0))], return_numpy=True, progress_bar=lambda x: x,
                first_heading_angle=torch.tensor([float(np.arctan2(face[0], face[2]))]))
    part = sk.get_skel_slice(sk.somaskel77) if hasattr(sk, "somaskel77") else slice(None)
    g = out["global_rot_mats"][0][:, part]
    contact = out["foot_contacts"][0]
    half = contact.shape[-1] // 2
    return {"root": out["root_positions"][0].tolist(),
            "rotations": quaternions(np.stack([g[:, index[NAMES[r]]] for r in roles], 1)).round(6).tolist(),
            "contacts": [[bool(c[:half].any()), bool(c[half:].any())] for c in contact]}


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--kimodo", required=True)
    a.add_argument("--weights", required=True)
    a.add_argument("--port", type=int, default=8791)
    a.add_argument("--threads", type=int, default=8)
    a = a.parse_args()
    torch.set_num_threads(a.threads)
    model = load(a.kimodo, a.weights)

    class Handler(BaseHTTPRequestHandler):
        timeout = 10  # A client that stops talking must not block the others.

        def do_POST(self):
            t = time.time()
            try:
                size = int(self.headers.get("Content-Length", 0))
                if not 0 < size < 50_000_000:
                    raise ValueError("the request needs a body")
                job = json.loads(self.rfile.read(size))
                if not 2 <= int(job["frames"]) <= 300:
                    raise ValueError("the model makes 2 to 300 frames (10 s) at a time")
                body, code = fill(model, job), 200
                body["seconds"] = round(time.time() - t, 1)
            except TimeoutError:
                return
            except Exception as e:  # the caller gets the reason instead of a dropped connection
                body, code = {"error": f"{type(e).__name__}: {e}"}, 500
            data = json.dumps(body).encode()
            self.send_response(code)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *args):
            pass

    print("ready", flush=True)
    HTTPServer(("127.0.0.1", a.port), Handler).serve_forever()


if __name__ == "__main__":
    main()

"""Another motion brain for `livebone move --brain 127.0.0.1:8791`. The program has its own; this one shows how to plug in a different model.

Runs NVIDIA Kimodo (code Apache-2.0, weights under the NVIDIA Open Model License) on the processor.
  python server.py --kimodo <repo> --weights <folder> [--port 8791]
POST /fill {"frames": n, "roles": [...], "seed": 1, "takes": 1, "steps": 12, "follow": 1.0, "keys": [{"frame": f, "root": [x,y,z],
            "rotations": [[x,y,z,w]...], "points": [roles to pin], "turns": [roles whose turn is pinned], "heading": true, "whole": false}]}
             whole: all joints of this pose; otherwise only the pelvis and the hands and feet named, which is what the model learned
POST /sleep stops the server.
"""
import argparse, json, os, sys, time, types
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
    model.eval()
    if HALF:
        for part in model.modules():
            if isinstance(part, torch.nn.TransformerEncoder):
                halved(part)
    return model


def halved(part):
    """Half precision for the heavy layers only: poses and constraints around them stay exact."""
    whole = part.forward

    def forward(*args, **kwargs):
        with torch.autocast("cpu", dtype=torch.bfloat16):
            return whole(*args, **kwargs).float()

    part.forward = forward


def matrices(q):
    x, y, z, w = np.moveaxis(np.asarray(q, dtype=np.float64), -1, 0)
    return np.stack([1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w),
                     2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w),
                     2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)], -1).reshape(*x.shape, 3, 3)


def quaternions(m):
    from scipy.spatial.transform import Rotation
    return Rotation.from_matrix(m.reshape(-1, 3, 3)).as_quat().reshape(*m.shape[:-2], 4)


# Only where the processor has instructions for it, elsewhere it would be slower.
try:
    HALF = bool(torch.cpu._is_avx512_bf16_supported())
except AttributeError:
    HALF = False
if "LIVEBONE_FULL" in os.environ:  # to compare
    HALF = False

# The joint that shows where the end of a chain points.
ENDS = {"hand.l": "LeftHandMiddleEnd", "hand.r": "RightHandMiddleEnd", "foot.l": "LeftToeBase", "foot.r": "RightToeBase"}


def constraint(sk, keys, pos, world):
    """Pins only what the model was trained to follow: pelvis, hands and feet, or a whole pose. Other sets of joints are ignored by it."""
    from kimodo.constraints import FullBodyConstraintSet

    index = sk.bone_index
    frames = torch.tensor([k["frame"] for k in keys])

    class Asked(FullBodyConstraintSet):
        def update_constraints(self, data, idx):
            points, turns, roots, heads = [], [], [], []
            for i, k in enumerate(keys):
                roots.append(i)
                if k.get("whole"):  # places of all joints, no turns: that is how whole poses were learned
                    points += [(i, j) for j in range(sk.nbjoints)]
                    heads.append(i)
                    continue
                points += [(i, index[NAMES[r]]) for r in k["points"]]
                turns += [(i, index[NAMES[r]]) for r in k["turns"]]
                points += [(i, index[ENDS[r]]) for r in k["turns"] if r in ENDS]
                if k["heading"]:
                    heads.append(i)
            at = lambda v: torch.tensor([[int(self.frame_indices[i]), j] for i, j in v])
            if points:
                points = list(dict.fromkeys(points))
                data["global_joints_positions"].append(torch.stack([self.global_joints_positions[i, j] for i, j in points]))
                idx["global_joints_positions"].append(at(points))
            if turns:
                data["global_joints_rots"].append(torch.stack([self.global_joints_rots[i, j] for i, j in turns]))
                idx["global_joints_rots"].append(at(turns))
            if roots:
                data["smooth_root_2d"].append(self.smooth_root_2d[roots])
                idx["smooth_root_2d"].append(self.frame_indices[roots])
                data["root_y_pos"].append(self.root_y_pos[roots])
                idx["root_y_pos"].append(self.frame_indices[roots])
            if heads:
                data["global_root_heading"].append(self.global_root_heading[heads])
                idx["global_root_heading"].append(self.frame_indices[heads])

    return Asked(sk, frames, pos, world)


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
    lock = constraint(sk, keys, torch.tensor(pos, dtype=torch.float32), torch.tensor(world, dtype=torch.float32))
    face = world[0, index["Hips"]] @ np.array([0.0, 0.0, 1.0])
    torch.manual_seed(int(job.get("seed", 1)))
    takes, follow = int(job.get("takes", 1)), float(job.get("follow", 1.0))
    # Plain sampling follows the keys softly and stays human; guidance above 1 costs three times as much and starts to snap.
    guide = {"cfg_type": "nocfg"} if follow <= 1.0 else {"cfg_weight": [1.0, follow]}
    with torch.inference_mode():
        out = model([""] * takes, [int(job["frames"])] * takes, int(job.get("steps", 12)), constraint_lst=[[lock]] * takes, return_numpy=True,
                    progress_bar=lambda x: x, first_heading_angle=torch.tensor([float(np.arctan2(face[0], face[2]))] * takes), **guide)
    part = sk.get_skel_slice(sk.somaskel77) if hasattr(sk, "somaskel77") else slice(None)
    result = []
    for i in range(takes):
        g = out["global_rot_mats"][i][:, part]
        p = out["posed_joints"][i][:, part]
        contact = out["foot_contacts"][i]
        half = contact.shape[-1] // 2
        miss = [float(np.linalg.norm(p[k["frame"], index[NAMES[r]]] - pos[n, index[NAMES[r]]])) for n, k in enumerate(keys) for r in k["points"]]
        result.append({"root": out["root_positions"][i].tolist(),
                       "rotations": quaternions(np.stack([g[:, index[NAMES[r]]] for r in roles], 1)).round(6).tolist(),
                       "contacts": [[bool(c[:half].any()), bool(c[half:].any())] for c in contact],
                       "miss": [round(float(np.mean(miss)), 3), round(max(miss), 3)] if miss else [0, 0]})
    return {"takes": result}


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--kimodo", required=True)
    a.add_argument("--weights", required=True)
    a.add_argument("--port", type=int, default=8791)
    a.add_argument("--threads", type=int, default=8)
    a.add_argument("--idle", type=float, default=0, help="stop after this many seconds without work, 0 never")
    a = a.parse_args()
    torch.set_num_threads(a.threads)
    model = load(a.kimodo, a.weights)

    class Handler(BaseHTTPRequestHandler):
        timeout = 10  # A client that stops talking must not block the others.
        last = time.time()
        awake = True

        def do_POST(self):
            t = time.time()
            if self.path == "/sleep":  # a newer livebone brings a newer server
                Handler.awake = False
                self.send_response(200)
                self.end_headers()
                return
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
            Handler.last = time.time()
            data = json.dumps(body).encode()
            self.send_response(code)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *args):
            pass

    server = HTTPServer(("127.0.0.1", a.port), Handler)
    print("ready", flush=True)
    # One request at a time; between them it only waits, and with --idle not forever.
    server.timeout = 5
    while Handler.awake and (not a.idle or time.time() - Handler.last < a.idle):
        server.handle_request()


if __name__ == "__main__":
    main()

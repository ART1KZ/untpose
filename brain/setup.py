"""Installs the motion brain once: python setup.py --accept-license [--folder <where>]

Downloads about 1.3 GB: Kimodo by NVIDIA (code, Apache-2.0), its weights Kimodo-SOMA-RP-v1.2
(NVIDIA Open Model License) and PyTorch for the processor. Needs Python 3.10 or newer, nothing else.
Afterwards livebone starts the brain by itself whenever a motion is made.
"""
import argparse, io, json, os, pathlib, shutil, subprocess, sys, urllib.request, venv, zipfile

COMMIT = "e1c219c99b4b94ba48be1fb6a1cbc64ecee4c954"
WEIGHTS = "nvidia/Kimodo-SOMA-RP-v1.2"
LICENSES = ("https://github.com/nv-tlabs/kimodo/blob/main/LICENSE",
            "https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/")
PACKAGES = ["numpy", "scipy", "einops", "omegaconf", "hydra-core", "safetensors", "pydantic", "tqdm", "huggingface_hub", "pillow", "setuptools<80"]


def main():
    home = pathlib.Path(os.environ.get("LIVEBONE_HOME", pathlib.Path.home() / ".livebone"))
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument("--folder", type=pathlib.Path, default=home / "brain", help="where to put it (default: %(default)s)")
    a.add_argument("--accept-license", action="store_true", help="you have read both licenses and accept them")
    a = a.parse_args()
    if not a.accept_license:
        sys.exit("Read these licenses first and run again with --accept-license:\n  " + "\n  ".join(LICENSES))
    if sys.version_info < (3, 10):
        sys.exit("Python 3.10 or newer is needed, this is " + sys.version.split()[0])
    folder = a.folder.expanduser().resolve()
    folder.mkdir(parents=True, exist_ok=True)
    if shutil.disk_usage(folder).free < 4e9:
        sys.exit(f"{folder} needs 4 GB of free space")

    repo = folder / "kimodo"
    if not (repo / "kimodo" / "constraints.py").exists():
        print("1/4 code", flush=True)
        with urllib.request.urlopen(f"https://github.com/nv-tlabs/kimodo/archive/{COMMIT}.zip") as r:
            pack = zipfile.ZipFile(io.BytesIO(r.read()))
        part = folder / "unpacking"
        for name in pack.namelist():
            inner = name.partition("/")[2]
            if not inner or inner.endswith("/") or ".." in inner.split("/") or not inner.startswith(("kimodo/", "LICENSE", "ATTRIBUTIONS")):
                continue
            to = part / inner
            to.parent.mkdir(parents=True, exist_ok=True)
            to.write_bytes(pack.read(name))
        part.replace(repo)

    env = folder / "venv"
    python = env / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
    if not python.exists():
        print("2/4 its own Python", flush=True)
        venv.create(env, with_pip=True)
    print("3/4 PyTorch and a few packages", flush=True)
    pip = [str(python), "-m", "pip", "install", "-q", "--disable-pip-version-check"]
    subprocess.run(pip + ["torch", "--index-url", "https://download.pytorch.org/whl/cpu"], check=True)
    subprocess.run(pip + PACKAGES, check=True)

    print("4/4 weights, 1.1 GB", flush=True)
    weights = folder / "weights"
    code = "import sys; from huggingface_hub import snapshot_download as s; s(sys.argv[1], local_dir=sys.argv[2])"
    subprocess.run([str(python), "-c", code, WEIGHTS, str(weights)], check=True)

    home.mkdir(parents=True, exist_ok=True)
    (home / "brain.json").write_text(json.dumps({"python": str(python), "kimodo": str(repo), "weights": str(weights)}, indent=1), encoding="utf-8")
    print(f"done: {home / 'brain.json'}. livebone move starts the brain by itself from now on.")


if __name__ == "__main__":
    main()

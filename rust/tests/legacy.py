"""Offline v1 regression using only the approved archive and stage 1 FLEURS fixtures."""
import hashlib
import itertools
import json
import os
from pathlib import Path
import shutil
import subprocess
import zipfile

import reference as ref


def main():
    rust = Path(__file__).resolve().parents[1]
    temp = ref.ROOT / ".cache/tmp"
    root = temp / "models-v1"
    manifest = json.loads((rust / "src/update/manifest.json").read_text(encoding="utf8"))
    pack = manifest["legacy"][0]
    archive = root / "gpu_int8.zip"
    assert archive.stat().st_size == pack["file"]["size"]
    with archive.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    if digest != pack["file"]["sha"]:
        raise ValueError("Unexpected legacy archive")
    print("archive", digest)
    dest = root / "models/gpu_int8"
    dest.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive) as z:
        for member in pack["members"]:
            blob = z.read(member["name"])
            if hashlib.sha256(blob).hexdigest() != member["sha"]:
                raise ValueError(member["name"])
            print(member["name"], len(blob), member["sha"])
            (dest / member["to"]).write_bytes(blob)
    shutil.copy(rust.parent / "models/silero_vad.onnx", root / "models")
    ref.APP = root
    ref.OUT = root / "fixtures"
    ref.OUT.mkdir(exist_ok=True)
    for i in range(30):
        for ext in ["mel", "pcm"]:
            shutil.copy(temp / "parity" / f"{i}.{ext}", ref.OUT)
    shutil.copy(temp / "parity/fir.json", ref.OUT)
    original = ref.fixtures
    ref.fixtures = lambda: itertools.islice(original(), 30)
    ref.main("cuda", False)
    release = Path(os.environ["CARGO_TARGET_DIR"]) / "release"
    runtime = ref.ROOT / ".cache/soritype-runtime/cuda"
    subprocess.run([release / "soritype.exe", "--self-test", "--device", "cuda",
                    "--runtime", runtime, "--models", root / "models"], check=True)
    subprocess.run([release / "parity.exe", "cuda", runtime, root / "models",
                    ref.OUT, "v1", "30"], check=True)

    def read(name):
        return [json.loads(s) for s in (ref.OUT / name).read_text(encoding="utf8").splitlines()]

    py, rs = read("cuda.jsonl"), read("rust-v1.jsonl")
    assert len(py) == len(rs) == 30
    for key in ["injected", "native"]:
        print(key, sum(a["ids"] == b[key] for a, b in zip(py, rs)), "/ 30")


if __name__ == "__main__":
    main()

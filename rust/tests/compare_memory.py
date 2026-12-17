"""Print paired Python/Rust medians (MiB) from memory.ps1."""
import json
from pathlib import Path
from statistics import median

OUT = Path(__file__).resolve().parents[4] / ".cache/tmp/memprobe"
STAGES = ["engine", "vad", "warm", "speech", "idle", "trim"]
FIELDS = ["Working Set", "Private Bytes", "Working Set - Private", "Working Set Peak", "gpu"]


def read(device, kind, n):
    path = OUT / f"{device}-{kind}-{n}.json"
    data = json.loads(path.read_text(encoding="utf-8-sig"))
    assert (data["device"], data["kind"], data["round"]) == (device, kind, n)
    assert [r["stage"] for r in data["rows"]] == STAGES
    assert len({r["pid"] for r in data["rows"]}) == 1
    assert len(data["clips"]) == 5
    return data


def main():
    clips = set()
    result = {}
    print("| EP | stage | WS | commit | private WS | peak WS | VRAM |")
    print("|---|---|---:|---:|---:|---:|---:|")
    for device in ("cpu", "cuda"):
        both = result[device] = {}
        for kind in ("python", "rust"):
            runs = [read(device, kind, n) for n in (1, 2, 3)]
            for run in runs:
                clips.update(run["clips"])
            both[kind] = {
                stage: {
                    field: median(run["rows"][i][field] for run in runs)
                    for field in FIELDS if field != "gpu" or device == "cuda"
                } for i, stage in enumerate(STAGES)
            }
        for stage in STAGES:
            cells = [device, stage]
            for field in FIELDS:
                if field == "gpu" and device == "cpu":
                    cells.append("-")
                else:
                    cells.append(" / ".join(f"{v[stage][field]/2**20:.1f}" for v in both.values()))
            print("| " + " | ".join(cells) + " |")
    assert len(clips) == 1, clips
    (OUT/"medians.json").write_text(json.dumps(result, indent=2), encoding="utf8")


if __name__ == "__main__":
    main()

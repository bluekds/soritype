"""Download FLEURS (google/fleurs, CC BY 4.0) - general speech read by many speakers.

  .\\run.cmd get_fleurs.py

train.py mixes some of its train sentences into training so the model keeps working for everyday speech, and uses
300 test sentences to check that it did. Writes work/fleurs/<split>/*.wav and work/fleurs/<split>.jsonl
(id, path relative to work/fleurs, text, duration). About 2 GB of downloads (kept in work/hf).
"""
import csv
import shutil
import sys
import tarfile

from common import msg, SPEC, FLEURS, write_jsonl  # first: puts the download cache in work/hf

import soundfile as sf
from huggingface_hub import hf_hub_download

csv.field_size_limit(2**31 - 1)

for split in ("test", "train"):
    print(msg(f"FLEURS {SPEC.fleurs} {split} 내려받는 중...",
              f"Downloading FLEURS {SPEC.fleurs} {split}..."), flush=True)
    tsv = hf_hub_download("google/fleurs", f"data/{SPEC.fleurs}/{split}.tsv", repo_type="dataset")
    tgz = hf_hub_download("google/fleurs", f"data/{SPEC.fleurs}/audio/{split}.tar.gz", repo_type="dataset")
    d = FLEURS / split
    done = (d / ".complete").exists() and (FLEURS / f"{split}.jsonl").exists()
    (d / ".complete").unlink(missing_ok=True)  # set again only when everything below has worked
    if not done:  # first time, or an earlier run was interrupted: unpack everything again
        if d.exists():
            shutil.rmtree(d)
        d.mkdir(parents=True)
        with tarfile.open(tgz) as t:
            for m in t.getmembers():
                if m.isfile() and m.name.endswith(".wav"):
                    m.name = m.name.rsplit("/", 1)[-1]
                    t.extract(m, d, filter="data")
    rows = []
    try:
        with open(tsv, encoding="utf-8") as f:
            for r in csv.reader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
                p = d / r[1]
                if p.exists():
                    rows.append({"id": f"fleurs_{split}_{r[0]}_{p.stem}", "path": f"{split}/{p.name}", "text": r[2],
                                 "duration": round(sf.info(p).duration, 3)})
    except Exception:
        print(msg("FLEURS 를 읽다 멈췄습니다. 다시 실행하면 새로 풉니다.",
                  "Could not read FLEURS. Run again to unpack it."))
        raise
    if len(rows) < (300 if split == "test" else 700):
        sys.exit(msg(f"FLEURS {split} 가 {len(rows)}문장뿐입니다. 다시 실행하면 새로 풉니다.",
                     f"Only {len(rows)} FLEURS {split} sentences. Run again to unpack."))
    tmp = FLEURS / f"{split}.jsonl.tmp"
    write_jsonl(tmp, rows)
    tmp.replace(FLEURS / f"{split}.jsonl")
    (d / ".complete").write_text("ok", encoding="utf-8")  # only after everything above worked
    print(msg(f"  {len(rows)}문장, {sum(r['duration'] for r in rows) / 3600:.1f}시간",
              f"  {len(rows)} sentences, {sum(r['duration'] for r in rows) / 3600:.1f} hours"), flush=True)
print("->", FLEURS)

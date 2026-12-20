"""Measure an exported model with the app's own engine, next to the model the app uses now.

  .\\run.cmd check_model.py run1                  work/models/run1 (from export_model.py)
  .\\run.cmd check_model.py <folder> [--device cpu] [--fleurs 300]

NVIDIA GPU: the gpu_int8 models, otherwise (or --device cpu) the int8 models. For each: CER on your eval segments
(reviewed labels if saved), CER on FLEURS test, and the time for one 5-second utterance.
Results (with what the new model wrote) go to work/checks/, never next to the model.
Runs with the app's Python - run.cmd does that - because onnxruntime's CUDA must not share a process with torch.
"""
import argparse
import gc
import json
import re
import sys
import time
import unicodedata
from pathlib import Path

import numpy as np
import soundfile as sf

from common import CHECKS, FLEURS, MY, OUT_MODELS, REPO, Recordings, SR, cer_counts, eval_rows, need, read_jsonl

from asr_engine import ASR  # noqa: E402

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("model", help="name under work/models, or a folder")
ap.add_argument("--device", choices=["cuda", "cpu"], default=None, help="default: cuda if it works")
ap.add_argument("--fleurs", type=int, default=300, help="FLEURS test sentences (0 = skip)")
args = ap.parse_args()
need(MY / "segments.jsonl", ".\\run.cmd prep_data.py 를 실행하세요.")
root = (OUT_MODELS / args.model if (OUT_MODELS / args.model).exists() else Path(args.model)).resolve()

import onnxruntime as ort  # noqa: E402

gpu_ok = args.device != "cpu" and "CUDAExecutionProvider" in ort.get_available_providers()
if (root / "encoder.onnx").exists():  # one model folder
    variant = "gpu_int8" if root.name == "gpu_int8" else "int8"
    new_dir, pkg = root, root.parent
    if variant == "gpu_int8" and not gpu_ok:  # the GPU model is only measured on the GPU
        if not (root.parent / "int8" / "encoder.onnx").exists():
            sys.exit("gpu_int8 모델은 NVIDIA GPU(CUDA)에서만 잽니다. CPU 로 재려면 옆의 int8 폴더를 주세요.")
        variant, new_dir = "int8", root.parent / "int8"
        print(f"CPU 로 재므로 {new_dir} 를 씁니다.")
else:  # export_model.py output: gpu_int8/ and int8/
    variant = "gpu_int8" if gpu_ok and (root / "gpu_int8" / "encoder.onnx").exists() else "int8"
    new_dir, pkg = root / variant, root
need(new_dir / "encoder.onnx", "export_model.py 로 만든 폴더를 주세요.")
tag = re.sub(r"[^\w.-]+", "_", pkg.name if new_dir.parent == pkg else new_dir.name)
cuda = gpu_ok and variant == "gpu_int8"
if args.device == "cuda" and not cuda:
    sys.exit("CUDA 를 쓸 수 없거나 gpu_int8 모델이 없습니다.")
base_dir = REPO / "models" / variant
if not all((base_dir / f).is_file() and (base_dir / f).stat().st_size
           for f in ("encoder.onnx", "decoder.onnx", "mel_filters.npy", "vocab.json")):
    sys.exit("원본 모델이 없습니다. 설정 → 모델에서 받거나 setup.cmd 를 실행하세요.")

if (base_dir / "SOURCE.txt").is_file():
    print("경고: 기준 폴더의 모델은 원본이 아닌 개인 모델입니다.", file=sys.stderr)

recs = Recordings()
mine = eval_rows()
if not mine:
    sys.exit("잴 평가 구간이 없습니다(prep_data.py 출력과 review_eval.py 에서 뺀 구간 확인).")
mine_audio = [recs.cut(r["rec"], r["start"], r["end"]) for r in mine]
fl = read_jsonl(FLEURS / "test.jsonl")[:args.fleurs] if args.fleurs and (FLEURS / "test.jsonl").exists() else []
fl_audio = [sf.read(FLEURS / r["path"], dtype="float32")[0] for r in fl]
clip = max(mine_audio, key=len)[:5 * SR] if all(len(a) < 5 * SR for a in mine_audio) \
    else next(a for a in mine_audio if len(a) >= 5 * SR)[:5 * SR]
clip_s = len(clip) / SR


def cer(asr, rows, audios):
    e = n = 0
    hyps = []
    for r, a in zip(rows, audios):
        h = asr.transcribe(a)
        err, m = cer_counts(r["text"], h)
        e, n = e + err, n + m
        hyps.append({"id": r["id"], "ref": r["text"], "hyp": h, "err": err})
    return round(100 * e / max(n, 1), 2), hyps


results = {}
for label, d in (("지금 앱 모델", base_dir), ("새 모델", new_dir)):
    if not (d / "encoder.onnx").exists():
        print(f"{label}: {d} 이 없어 건너뜁니다(저장소 폴더의 setup.cmd 가 받는 모델).")
        continue
    asr = ASR(d, device="cuda" if cuda else "cpu")
    if cuda and asr.device != "CUDAExecutionProvider":
        sys.exit(f"CUDA 를 불러오지 못했습니다({asr.device}). --device cpu 로 CPU 모델을 재세요.")
    print(f"{label}: {d} ({asr.device}) 재는 중...", flush=True)
    res = {"dir": str(d)}
    res["my"], hyps = cer(asr, mine, mine_audio)
    if fl:
        res["fleurs"], _ = cer(asr, fl, fl_audio)
    for _ in range(3):
        asr.transcribe(clip)
    ts = []
    for _ in range(10):
        t = time.perf_counter()
        asr.transcribe(clip)
        ts.append(time.perf_counter() - t)
    res["ms_5s"] = round(1000 * float(np.median(ts)))
    res["clip_s"] = round(clip_s, 2)
    results[label] = res
    if label == "새 모델":
        CHECKS.mkdir(parents=True, exist_ok=True)
        (CHECKS / f"{tag}_{variant}_hyp.jsonl").write_text(
            "".join(json.dumps(h, ensure_ascii=False) + "\n" for h in hyps), encoding="utf-8")
    del asr
    gc.collect()

print(f"\n{variant} ({'GPU' if cuda else 'CPU'}) | 내 평가 {len(mine)}구간 CER | FLEURS {len(fl)}문장 CER | "
      f"{round(clip_s, 1):g}초 발화")
for label, r in results.items():
    pad = 12 - sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in label)  # Hangul is 2 columns wide
    print(f"  {label}{' ' * pad} | {r['my']:6.2f}% | " + (f"{r['fleurs']:6.2f}%" if "fleurs" in r else "   -   ")
          + f" | {r['ms_5s']} ms")
if not results:
    sys.exit("잰 모델이 없습니다.")
(CHECKS / f"{tag}_{variant}.json").write_text(json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")
print(f"\n새 모델이 쓴 글: {CHECKS / f'{tag}_{variant}_hyp.jsonl'}")
print(f"앱에 넣기: 저장소 폴더에서  .\\setup.cmd \"{pkg}\"")

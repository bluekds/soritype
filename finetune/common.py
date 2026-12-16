"""Shared by the fine-tuning scripts: folders, CER, model loading, batched transcription.

Everything is written under finetune/work (or the folder in the SORITYPE_FT_WORK environment variable):
  work/my/       your recordings as 16 kHz wav, the segment list, eval labels (prep_data.py, review_eval.py)
  work/fleurs/   FLEURS Korean (get_fleurs.py, make_teacher.py)
  work/runs/     training runs (train.py)
  work/models/   app models made from a run (export_model.py)
  work/checks/   check_model.py results
  work/hf/       Hugging Face download cache (the base model, FLEURS archives)
"""
import json
import os
import re
import sys
import unicodedata
from pathlib import Path

FT = Path(__file__).resolve().parent
REPO = FT.parent  # the soritype folder: app engine (asr_engine.py), VAD, models/
WORK = Path(os.environ.get("SORITYPE_FT_WORK") or FT / "work").resolve()
MY = WORK / "my"
FLEURS = WORK / "fleurs"
RUNS = WORK / "runs"
OUT_MODELS = WORK / "models"
CHECKS = WORK / "checks"
os.environ.setdefault("HF_HOME", str(WORK / "hf"))  # before anything imports huggingface_hub
os.environ.setdefault("HF_HUB_VERBOSITY", "error")  # no "unauthenticated requests" notice: no login is needed
os.environ.setdefault("TRANSFORMERS_VERBOSITY", "error")
os.environ.setdefault("HF_HUB_DISABLE_TELEMETRY", "1")
# transformers 5.x would fetch optimized layers ("Hub kernels") as code from the Hub when training starts; they need
# triton (not on Windows) and are not needed here: plain PyTorch layers, nothing downloaded besides model and data.
os.environ.setdefault("USE_HUB_KERNELS", "NO")
sys.path.insert(0, str(REPO))

MODEL_ID = "CohereLabs/cohere-transcribe-2.0-nano"
SR = 16000


def read_jsonl(path):
    with open(path, encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def write_jsonl(path, rows):
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")


def normalize(text: str) -> str:
    """NFKC -> lower case -> punctuation/symbols to spaces -> single spaces."""
    t = unicodedata.normalize("NFKC", text).lower()
    t = "".join(" " if unicodedata.category(c)[0] in "PSC" else c for c in t)
    return re.sub(r"\s+", " ", t).strip()


def edit_distance(a, b) -> int:
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))
        prev = cur
    return prev[-1]


def cer_counts(ref: str, hyp: str):
    """Character errors with spaces removed (Korean spacing varies): (errors, reference length)."""
    r = normalize(ref).replace(" ", "")
    h = normalize(hyp).replace(" ", "")
    return edit_distance(r, h), len(r)


def segment_key(r):
    """What a reviewed label belongs to: the segment's place, its subtitle text and a hash of its audio.
    If any of these changed (subtitle fixed, recording replaced, prep_data.py cut differently), the label is stale."""
    return [r["id"], r["start"], r["end"], r["text"], r.get("audio", "")]


def reviewed(rows, saved):
    """Ids of rows whose saved review (eval_labels.json) still belongs to them, and the number that no longer do."""
    if "segments" not in saved:  # saved by an older review_eval.py: nothing tells what the labels belonged to
        return set(), len(saved.get("labels", {}))
    keys = {k[0]: k for k in saved["segments"] if isinstance(k, list) and k}
    ok = {r["id"] for r in rows if keys.get(r["id"]) == segment_key(r)}
    return ok, sum(1 for i in keys if i not in ok)


def eval_rows(quiet=False):
    """Eval segments of your recordings with the reviewed labels applied (work/my/eval_labels.json, if saved)."""
    rows = [r for r in read_jsonl(MY / "segments.jsonl") if r["split"] == "eval"]
    fixed = MY / "eval_labels.json"
    if fixed.exists():
        d = json.loads(fixed.read_text(encoding="utf-8"))
        ok, stale = reviewed(rows, d)
        labels, excl = d.get("labels", {}), set(d.get("exclude", [])) & ok
        rows = [dict(r, text=labels[r["id"]]) if r["id"] in ok and r["id"] in labels else r
                for r in rows if r["id"] not in excl]
        if stale:
            print(f"주의: 검수한 평가 라벨 {stale}개는 그 뒤 자막·녹음이 바뀌어 쓰지 않습니다. review_eval.py 로 다시 확인하세요.")
        if not quiet:
            print(f"검수한 평가 라벨 사용: {len(ok)}구간(뺀 구간 {len(excl)}개)")
    return [r for r in rows if normalize(r["text"])]


class Recordings:
    """16 kHz float32 audio of work/my/wav/<rec>.wav, loaded once."""

    def __init__(self):
        self.cache = {}

    def get(self, rec):
        if rec not in self.cache:
            import soundfile as sf

            self.cache[rec] = sf.read(MY / "wav" / f"{rec}.wav", dtype="float32")[0]
        return self.cache[rec]

    def cut(self, rec, start, end):
        return self.get(rec)[int(start * SR):int(end * SR)]


def check_gpu():
    """Training and the scripts around it run on an NVIDIA GPU with bfloat16: RTX 30 series (Ampere) or newer."""
    import torch

    if not torch.cuda.is_available():
        sys.exit("NVIDIA GPU(CUDA)를 쓸 수 없습니다. 학습에는 NVIDIA GPU 가 필요합니다(setup_train.cmd 의 마지막 줄 확인).")
    major, minor = torch.cuda.get_device_capability(0)
    if major < 8:
        sys.exit(f"{torch.cuda.get_device_name(0)} (compute capability {major}.{minor}): 학습에 쓰는 bfloat16 을 "
                 "제대로 지원하지 않습니다. RTX 30 시리즈 이상(compute capability 8.0+)이 필요합니다.")


def load_model(path=MODEL_ID, dtype="bfloat16", device="cuda"):
    import torch
    from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor

    if device == "cuda":
        check_gpu()

    processor = AutoProcessor.from_pretrained(MODEL_ID)
    model = AutoModelForSpeechSeq2Seq.from_pretrained(path, dtype=getattr(torch, dtype)).to(device).eval()
    return processor, model


def transcribe(processor, model, audios, batch_size=16, max_new_tokens=256):
    """audios: list of float32 arrays at 16 kHz -> list of strings (same order).
    batch_size 1 decodes exactly like the app; bigger batches are faster but now and then end a short item early."""
    import torch

    order = sorted(range(len(audios)), key=lambda i: len(audios[i]))  # similar lengths together
    res = [None] * len(audios)
    i = 0
    while i < len(order):
        idx = order[i:i + batch_size]
        inputs = processor.apply_transcription_request([audios[j] for j in idx], language="ko")
        inputs = {k: (v.to(model.device, dtype=model.dtype) if v.is_floating_point() else v.to(model.device))
                  for k, v in inputs.items() if hasattr(v, "to")}
        try:
            with torch.inference_mode():
                gen = model.generate(**inputs, max_new_tokens=max_new_tokens)
        except torch.cuda.OutOfMemoryError:
            if batch_size == 1:
                raise
            del inputs
            torch.cuda.empty_cache()
            batch_size = max(1, batch_size // 2)  # smaller GPU: try again with fewer at a time
            continue
        for j, text in zip(idx, processor.batch_decode(gen, skip_special_tokens=True)):
            res[j] = text.strip()
        i += len(idx)
    return res


def need(path, hint):
    if not Path(path).exists():
        sys.exit(f"없습니다: {path}\n먼저 {hint}")

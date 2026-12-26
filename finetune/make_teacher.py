"""Teacher labels for FLEURS: what the original model itself writes for n train sentences.

  .\\run.cmd make_teacher.py [n]            (default 700, about 2 hours of speech)

train.py mixes these into training. They are the original model's own output, not the human FLEURS text, so
they teach nothing new about general speech - they only hold the model to its old habits (spacing, numbers,
punctuation, loanword spelling) while it learns your voice. Human FLEURS text follows other conventions and would
pull the model's writing style elsewhere.
Sentences where the model's output differs from the human text by more than 20 % (or is empty) are dropped:
an empty target teaches the model to stop on speech. Writes work/fleurs/train_teacher.jsonl.
"""
import sys

import soundfile as sf

from common import msg, SPEC
from common import FLEURS, error_counts, load_model, need, read_jsonl, transcribe, write_jsonl

n = int(sys.argv[1]) if len(sys.argv) > 1 else 700
need(FLEURS / "train.jsonl", msg(".\\run.cmd get_fleurs.py 를 실행하세요.",
                        "Run .\\run.cmd get_fleurs.py first."))
rows = read_jsonl(FLEURS / "train.jsonl")[:n]
audios = [sf.read(FLEURS / r["path"], dtype="float32")[0] for r in rows]
print(msg(f"원본 모델로 FLEURS {len(rows)}문장 받아쓰는 중...",
          f"Transcribing {len(rows)} FLEURS sentences..."), flush=True)
processor, model = load_model()
hyps = transcribe(processor, model, audios, batch_size=16)
out = []
for r, h in zip(rows, hyps):
    err, m = error_counts(r["text"], h)
    if h.strip() and err <= 0.2 * max(m, 1):
        out.append(dict(r, text=h, text_human=r["text"]))
write_jsonl(FLEURS / "train_teacher.jsonl", out)
print(msg(f"{len(out)}/{len(rows)}문장 사용({len(rows) - len(out)}문장은 사람 정답과 많이 달라 뺌), "
      f"{sum(r['duration'] for r in out) / 60:.0f}분 -> {FLEURS / 'train_teacher.jsonl'}",
          f"Kept {len(out)}/{len(rows)} sentences ({SPEC.metric} up to 20%), {sum(r['duration'] for r in out) / 60:.0f} min -> {FLEURS / 'train_teacher.jsonl'}"))

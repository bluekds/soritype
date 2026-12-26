"""Fine-tune cohere-transcribe-2.0-nano on your recordings (NVIDIA GPU).

  .\\run.cmd train.py                       defaults = the settings that worked best here (see README.md)
  .\\run.cmd train.py --name try2 --lr 5e-6 --epochs 6
  .\\run.cmd train.py --bs 4 --accum 4      less GPU memory, same effective batch of 16

Each epoch: all your training segments + a random set of FLEURS teacher sentences (make_teacher.py) as long as
--mix times your audio. Each of your segments gets 0.3-3 s of your own recorded pauses in front with probability
--pad-prob, and (independently) 0.3-2 s behind, so leading/trailing quiet (as the app often sends) does not make the
model stop early. --mode top trains encoder layers --enc-from..23 and all decoder layers; --mode lora trains LoRA
adapters on them instead. In both modes the BatchNorm statistics of all encoder layers follow your audio too.
Every --eval-every epochs it measures CER or WER on your eval segments and on FLEURS test (300 sentences), decoding one
item at a time as the app does, and keeps the epoch with the lowest error rate on your segments among those whose FLEURS
CER is at most --fleurs-tol points worse than the original model's. Writes work/runs/<name>/:
  log.jsonl, summary.json, hyp_*.jsonl (what the model wrote), best/ (full model, bf16, for export_model.py)
"""
import argparse
import json
import random
import re
import sys
import time

import numpy as np
import soundfile as sf

from common import msg, LANG, SPEC
from common import FLEURS, MODEL_ID, MY, RUNS, SR, Recordings, error_counts, check_gpu, eval_rows, load_model, need
from common import corpus_cer, eligible_epoch, read_jsonl, transcribe

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("--name", default="run1", help="output folder work/runs/<name>")
ap.add_argument("--mode", choices=["top", "lora"], default="top")
ap.add_argument("--lr", type=float, default=3e-6, help="learning rate (lora: around 5e-5)")
ap.add_argument("--epochs", type=int, default=8)
ap.add_argument("--bs", type=int, default=16, help="segments per step")
ap.add_argument("--accum", type=int, default=1, help="steps to add up before each update (bs x accum = batch)")
ap.add_argument("--mix", type=float, default=1.0, help="FLEURS minutes per minute of your audio")
ap.add_argument("--enc-from", type=int, default=16, help="first encoder layer to train (of 0..23)")
ap.add_argument("--rank", type=int, default=16, help="LoRA rank (--mode lora)")
ap.add_argument("--pad-prob", type=float, default=0.5, help="share of your segments padded with your own pauses")
ap.add_argument("--eval-every", type=int, default=2)
ap.add_argument("--fleurs-tol", type=float, default=0.3, help="allowed FLEURS CER increase (points)")
ap.add_argument("--fleurs-test", type=int, default=300)
ap.add_argument("--seed", type=int, default=0)
args = ap.parse_args()
if not re.fullmatch(r"[\w-][\w.-]*", args.name) or args.name.endswith(".") or \
        re.fullmatch(r"(con|prn|aux|nul|(com|lpt)[0-9¹²³])(\..*)?", args.name, re.I):  # names Windows reserves
    sys.exit(msg(f"--name 은 폴더 이름 하나로 주세요(글자, 숫자, - _ .): {args.name}",
                 f"Use one folder name for --name (letters, numbers, - _ .): {args.name}"))
if args.fleurs_test < 1 or args.epochs < 1 or args.bs < 1 or args.accum < 1 or args.eval_every < 1:
    sys.exit(msg("--fleurs-test, --epochs, --bs, --accum, --eval-every 는 1 이상이어야 합니다.",
                 "--fleurs-test, --epochs, --bs, --accum and --eval-every must be positive."))

import torch  # noqa: E402

check_gpu()
need(MY / "segments.jsonl", msg(".\\run.cmd prep_data.py 를 실행하세요.",
                        "Run .\\run.cmd prep_data.py first."))
need(FLEURS / "train_teacher.jsonl", msg(".\\run.cmd get_fleurs.py 와 .\\run.cmd make_teacher.py 를 실행하세요.",
                        "Run get_fleurs.py and make_teacher.py first."))
RUN = RUNS / args.name
if (RUN / "best").exists():
    sys.exit(msg(f"{RUN} 에 이미 학습 결과가 있습니다. --name 으로 다른 이름을 주세요.",
                 f"{RUN} already contains a model. Choose another --name."))
RUN.mkdir(parents=True, exist_ok=True)
random.seed(args.seed)
np.random.seed(args.seed)
torch.manual_seed(args.seed)

from asr_engine import EOS, prompt
PROMPT = prompt(LANG)  # noqa: E402  the exact prompt the app decodes with

# ---------- data ----------
recs = Recordings()
segs = read_jsonl(MY / "segments.jsonl")
user_train = [(recs.cut(r["rec"], r["start"], r["end"]), r["text"]) for r in segs if r["split"] == "train"]
user_eval = eval_rows()
user_eval_audio = [recs.cut(r["rec"], r["start"], r["end"]) for r in user_eval]
if not user_train or not user_eval:
    sys.exit(msg(f"학습 구간 {len(user_train)}개, 평가 구간 {len(user_eval)}개: 둘 다 있어야 합니다(prep_data.py 출력 확인).",
                 f"Need both training and evaluation data. Found {len(user_train)} and {len(user_eval)} segments."))
fl_pool = [(sf.read(FLEURS / r["path"], dtype="float32")[0], r["text"]) for r in read_jsonl(FLEURS / "train_teacher.jsonl")]
fl_test = read_jsonl(FLEURS / "test.jsonl")[:args.fleurs_test]
if len(fl_test) < args.fleurs_test:
    sys.exit(msg(f"FLEURS test 가 {len(fl_test)}문장뿐입니다. .\\run.cmd get_fleurs.py 를 다시 실행하세요.",
                 f"Only {len(fl_test)} FLEURS test sentences. Run get_fleurs.py again."))
fl_test_audio = [sf.read(FLEURS / r["path"], dtype="float32")[0] for r in fl_test]
user_min = sum(len(a) for a, _ in user_train) / SR / 60
silence = [recs.cut(r["rec"], r["start"], r["end"]) for r in read_jsonl(MY / "silence.jsonl")] \
    if (MY / "silence.jsonl").exists() else []
if args.pad_prob and not silence:
    print(msg("녹음에서 쉼을 찾지 못해 앞뒤 무음 붙이기는 하지 않습니다.",
              "No pauses found. Skipping silence padding."))
    args.pad_prob = 0.0
print(msg(f"내 학습 {len(user_train)}구간 {user_min:.1f}분 | 내 평가 {len(user_eval)}구간 | FLEURS {len(fl_pool)}문장 | "
      f"쉼 {sum(len(x) for x in silence) / SR:.0f}초",
          f"Train {len(user_train)} segments {user_min:.1f} min | Eval {len(user_eval)} | FLEURS {len(fl_pool)} | Pauses {sum(len(x) for x in silence) / SR:.0f} s"), flush=True)


def pad_silence(a):
    def piece(sec):
        out, left = [], int(sec * SR)
        while left > 0:
            x = silence[random.randrange(len(silence))][:left]
            out.append(x)
            left -= len(x)
        return np.concatenate(out)
    room = 29.5 - len(a) / SR  # the model hears at most 30 s at once
    if random.random() < args.pad_prob and room >= 0.3:
        sec = min(random.uniform(0.3, 3.0), room)
        a, room = np.concatenate([piece(sec), a]), room - sec
    if random.random() < args.pad_prob and room >= 0.3:
        a = np.concatenate([a, piece(min(random.uniform(0.3, 2.0), room))])
    return a


# ---------- model ----------
processor, model = load_model(MODEL_ID, dtype="float32")
tok = processor.tokenizer
PAD = tok.pad_token_id if tok.pad_token_id is not None else 2
probe = processor.apply_transcription_request([np.zeros(SR, np.float32)], language=LANG)
if probe["decoder_input_ids"][0].tolist() != PROMPT:
    sys.exit(msg(f"이 transformers 버전의 시작 토큰이 앱과 다릅니다: {probe['decoder_input_ids'][0].tolist()} != {PROMPT}",
                 f"Processor prompt {probe['decoder_input_ids'][0].tolist()} differs from {PROMPT}."))
n_enc = len(model.model.encoder.layers)
top = tuple(f"model.encoder.layers.{i}." for i in range(args.enc_from, n_enc)) + ("model.decoder.layers.",)
if args.mode == "lora":
    from peft import LoraConfig, inject_adapter_in_model

    enc_layers = "|".join(str(i) for i in range(args.enc_from, n_enc))
    target = (rf"model\.encoder\.layers\.({enc_layers})\.(self_attn\.(q|k|v|o)_proj|feed_forward[12]\.(up|down)_proj)"
              rf"|model\.decoder\.layers\.\d+\.(self_attn|encoder_attn)\.(q|k|v|o)_proj")
    model = inject_adapter_in_model(LoraConfig(r=args.rank, lora_alpha=2 * args.rank, lora_dropout=0.05,
                                               target_modules=target), model)
    for n, p in model.named_parameters():
        p.requires_grad = "lora_" in n
else:
    for n, p in model.named_parameters():
        p.requires_grad = n.startswith(top)
params = [p for p in model.parameters() if p.requires_grad]
print(msg(f"학습하는 가중치 {sum(p.numel() for p in params) / 1e6:.0f}M ({args.mode})",
          f"Training {sum(p.numel() for p in params) / 1e6:.0f}M parameters ({args.mode})"), flush=True)


def batches(items):
    random.shuffle(items)
    items.sort(key=lambda x: len(x[0]))  # similar lengths together: less padding
    bl = [items[i:i + args.bs] for i in range(0, len(items), args.bs)]
    random.shuffle(bl)
    return bl


def collate(items):
    inp = processor.apply_transcription_request([a for a, _ in items], language=LANG)
    seqs = [PROMPT + tok(t, add_special_tokens=False)["input_ids"] + [EOS] for _, t in items]
    L = max(len(s) for s in seqs) - 1
    dec = torch.full((len(seqs), L), PAD)
    lab = torch.full((len(seqs), L), -100)  # -100 = not scored: the prompt and the padding
    dmask = torch.zeros((len(seqs), L), dtype=torch.long)
    for i, s in enumerate(seqs):
        n = len(s) - 1
        dec[i, :n] = torch.tensor(s[:-1])
        lab[i, :n] = torch.tensor(s[1:])
        lab[i, :len(PROMPT) - 1] = -100
        dmask[i, :n] = 1
    return {"input_features": inp["input_features"].cuda(), "attention_mask": inp["attention_mask"].cuda(),
            "decoder_input_ids": dec.cuda(), "decoder_attention_mask": dmask.cuda()}, lab.cuda()


def evaluate(tag):
    model.eval()
    out = {}
    for key, rows, audios in (("my", user_eval, user_eval_audio), ("fleurs", fl_test, fl_test_audio)):
        with torch.autocast("cuda", dtype=torch.bfloat16):
            hyps = transcribe(processor, model, audios, batch_size=1)  # as the app decodes
        e = n = 0
        with (RUN / f"hyp_{key}_{tag}.jsonl").open("w", encoding="utf-8") as f:
            for r, h in zip(rows, hyps):
                err, m = error_counts(r["text"], h)
                e, n = e + err, n + m
                f.write(json.dumps({"id": r["id"], "ref": r["text"], "hyp": h, "err": err, "n": m},
                                   ensure_ascii=False) + "\n")
        out[key] = round(100 * e / n, 2)
        out[f"_{key}"] = 100 * e / n  # unrounded, for choosing the best epoch
        if key == "fleurs" and SPEC.metric == "WER":
            rate = corpus_cer((r["text"], h) for r, h in zip(rows, hyps))
            out["_fleurs_cer"] = rate
            out["fleurs_cer"] = round(rate, 2)
        out[f"{key}_empty"] = sum(not h.strip() for h in hyps)
    model.train()
    return out


def shown(rec):
    return {k: v for k, v in rec.items() if not k.startswith("_")}


def general_score(scores):
    result = f"FLEURS {SPEC.metric} {scores['fleurs']}%"
    if SPEC.metric == "WER":
        result += f", CER {scores['fleurs_cer']}%"
    return result


log = (RUN / "log.jsonl").open("w", encoding="utf-8")
log.write(json.dumps({"args": vars(args)}) + "\n")
print(msg("원본 모델 평가 중...",
          "Evaluating the original model..."), flush=True)
base = evaluate("ep0")
print(msg(f"원본: 내 평가 CER {base['my']}%, FLEURS {base['fleurs']}%",
          f"Original {SPEC.metric}: personal {base['my']}%, {general_score(base)}"), flush=True)
log.write(json.dumps({"epoch": 0, **shown(base)}) + "\n")
opt = torch.optim.AdamW(params, lr=args.lr, weight_decay=0.01)
sched, best, step, t0 = None, None, 0, time.time()
torch.cuda.reset_peak_memory_stats()
model.train()
for ep in range(1, args.epochs + 1):
    random.shuffle(fl_pool)
    left, fl = user_min * args.mix * 60 * SR, []
    for a, t in fl_pool:
        if left <= 0:
            break
        fl.append((a, t))
        left -= len(a)
    if ep == 1 and left > 0:
        print(msg(f"주의: FLEURS teacher 문장이 모자라 섞는 양이 {sum(len(a) for a, _ in fl) / SR / 60:.0f}분입니다"
              f"(요청 {user_min * args.mix:.0f}분). make_teacher.py 에 더 큰 수를 주면 늘릴 수 있습니다.",
                  f"Only {sum(len(a) for a, _ in fl) / SR / 60:.0f} of {user_min * args.mix:.0f} min available. Increase the count in make_teacher.py."), flush=True)
    mine = [(pad_silence(a), t) for a, t in user_train] if args.pad_prob > 0 else list(user_train)
    bl = batches(mine + fl)
    if sched is None:
        total = -(-len(bl) // args.accum) * args.epochs
        warm = max(1, int(0.1 * total))
        sched = torch.optim.lr_scheduler.LambdaLR(
            opt, lambda s: (s + 1) / warm if s < warm else max(0.0, (total - s) / max(1, total - warm)))
    losses = []
    for k, items in enumerate(bl, 1):
        batch, lab = collate(items)
        with torch.autocast("cuda", dtype=torch.bfloat16):
            logits = model(**batch).logits
        loss = torch.nn.functional.cross_entropy(logits.float().transpose(1, 2), lab, ignore_index=-100)
        group = min(args.accum, len(bl) - (k - 1) // args.accum * args.accum)  # the last group may be smaller
        (loss / group).backward()
        losses.append(loss.item())
        if k % args.accum == 0 or k == len(bl):
            torch.nn.utils.clip_grad_norm_(params, 1.0)
            opt.step()
            sched.step()
            opt.zero_grad(set_to_none=True)
            step += 1
    rec = {"epoch": ep, "step": step, "loss": round(float(np.mean(losses)), 4), "min": round((time.time() - t0) / 60, 1)}
    if ep % args.eval_every == 0 or ep == args.epochs:
        rec.update(evaluate(f"ep{ep}"))
        ok = eligible_epoch(rec, base, args.fleurs_tol)
        if ok and (best is None or rec["_my"] < best["_my"]):
            best = dict(rec)
            # trained weights + every buffer (BatchNorm statistics of all layers move in training mode too)
            bufs = {n for n, _ in model.named_buffers()}
            keep = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()
                    if "lora_" in k or k.startswith(top) or k in bufs}
            torch.save(keep, RUN / "best_partial.pt")
        rec["best"] = best["epoch"] if best else None
    print(shown(rec), flush=True)
    log.write(json.dumps(shown(rec)) + "\n")
    log.flush()

vram = round(torch.cuda.max_memory_reserved() / 2**30, 1)  # what PyTorch held at most (nvidia-smi shows ~0.5 GB more)
summary = {"language": LANG, "metric": SPEC.metric, "base": shown(base), "best": best and shown(best), "minutes": round((time.time() - t0) / 60, 1),
           "gpu_mem_gb": vram,
           "gpu": torch.cuda.get_device_name(0), "args": vars(args)}
(RUN / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=1), encoding="utf-8")
log.write(json.dumps({"best": best and shown(best)}) + "\n")
if not best:
    sys.exit(msg(f"FLEURS 가 원본보다 {args.fleurs_tol}%p 넘게 나빠지지 않은 epoch 이 없어 저장하지 않았습니다. "
             "--lr 를 낮추거나 --epochs 를 줄여 다시 해 보세요. 기록: ",
                 f"No epoch met the FLEURS CER limit (+{args.fleurs_tol} points). Lower --lr or --epochs. See ") + str(RUN / "log.jsonl"))

model.load_state_dict(torch.load(RUN / "best_partial.pt"), strict=False)
if args.mode == "lora":
    from peft.tuners.lora import LoraLayer

    for mod in list(model.modules()):
        if isinstance(mod, LoraLayer):
            mod.merge()

    def unwrap(m):
        for n, ch in m.named_children():
            if isinstance(ch, LoraLayer):
                setattr(m, n, ch.get_base_layer())
            else:
                unwrap(ch)
    unwrap(model)
model.to(torch.bfloat16).save_pretrained(RUN / "best")
processor.save_pretrained(RUN / "best")
(RUN / "best" / "language.txt").write_text(LANG, encoding="utf-8")
(RUN / "best_partial.pt").unlink()
print(msg(f"\n끝 ({summary['minutes']}분, GPU 메모리 최대 {vram} GB). 고른 epoch {best['epoch']}: "
      f"내 평가 CER {base['my']}% -> {best['my']}%, FLEURS {base['fleurs']}% -> {best['fleurs']}%",
          f"\nDone in {summary['minutes']} min. Peak GPU memory {vram} GB. Epoch {best['epoch']} {SPEC.metric}: personal {base['my']}% -> {best['my']}%, "
          f"{general_score(base)} -> {general_score(best)}"))
if best["_my"] >= base["_my"]:
    print(msg("주의: 내 평가 CER 이 원본보다 낮아지지 않았습니다. 앱에 넣지 말고 자막·설정을 확인하세요.",
              "No improvement. Check subtitles and settings before adding this model."))
print(msg(f"다음: .\\run.cmd export_model.py {args.name}",
          f"Next: .\\run.cmd export_model.py {args.name}"))

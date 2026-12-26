"""Your recordings + subtitles -> training and evaluation segments.

  .\\run.cmd prep_data.py [folder] [--lang en]          (default folder: finetune\\my_data)

The folder holds recordings (wav, flac, mp3, m4a, mp4, ...) and next to each an .srt file with the same name whose
text is exactly what was said (see README.md). Writes
  work/my/wav/<name>.wav    16 kHz mono copy of each recording
  work/my/segments.jsonl    id, rec, start, end, text, split, audio (hash): subtitle cues merged into 1..25 s segments
  work/my/silence.jsonl     rec, start, end: pauses without speech (Silero VAD) in the training part; train.py pads
                            some training segments with them so the model gets used to your room's quiet
Split: the recordings are laid end to end and cut into 3-minute blocks; the 3rd of every 5 blocks is for evaluation
(~20 %). Whole blocks keep neighbouring sentences (same topic, same words) from landing on both sides.
Running it again rebuilds everything from the folder. Reviewed eval labels (work/my/eval_labels.json) stay in use
for segments whose time, subtitle text and audio did not change; review_eval.py shows the others again.
"""
import argparse
import hashlib
import re
import shutil
import sys
from pathlib import Path

import numpy as np
import soundfile as sf

import common
from common import msg, FT, MY, SR, WORK, write_jsonl

AUDIO = {".wav", ".flac", ".mp3", ".ogg", ".opus", ".m4a", ".aac", ".wma", ".mp4", ".mkv", ".mov", ".webm"}
MAX_DUR, MIN_DUR, MAX_GAP, PAD = 25.0, 1.0, 0.6, 0.15  # 25 s = the longest chunk the app and transcribe.py use
BLOCK, EVAL_EVERY, EVAL_AT = 180.0, 5, 2
SIL_MIN, SIL_MARGIN = 0.6, 0.1
OVERLAP_OK = 0.5  # cues may overlap this much (exporters round times); more means rolling captions or wrong times


def read_audio(path):
    try:
        wav, sr = sf.read(path, dtype="float32", always_2d=True)
    except Exception:  # video and formats libsndfile cannot read: ffmpeg, as the app's transcribe.py does
        from asr_engine import load_audio

        try:
            return load_audio(path)
        except FileNotFoundError:
            sys.exit(msg(f"{path.name}: 이 형식은 ffmpeg 가 필요합니다. ffmpeg 를 설치해 PATH 에 두거나, "
                     "환경 변수 FFMPEG 에 ffmpeg.exe 경로를 넣으세요. 또는 wav 로 바꿔 넣으세요.",
                        f"{path.name}: set FFMPEG to ffmpeg.exe or convert the file to WAV."))
    wav = wav.mean(1)
    if sr != SR:
        import soxr

        wav = soxr.resample(wav, sr, SR).astype(np.float32)
    return wav


TIME = r"(?:(\d+):)?(\d{1,2}):(\d{1,2})(?:[,.](\d{1,3}))?"
BAD_TIME = re.compile(rf"^\s*{TIME}\s*(?:-+>|~)")  # 00:01:02,500 -> ... : a time line with a typo
CUE_TIME = re.compile(rf"^\s*{TIME}\s*-->\s*{TIME}(?:\s.*)?$")  # anything after the times needs a space (X1:.. / align:..)


def secs(h, m, s, ms):
    return int(h or 0) * 3600 + int(m) * 60 + int(s) + int((ms or "0").ljust(3, "0")) / 1000


def decode(path):
    raw = path.read_bytes()
    if raw[:2] in (b"\xff\xfe", b"\xfe\xff"):  # UTF-16 with BOM (Notepad's "Unicode", some subtitle editors)
        return raw.decode("utf-16")
    # Only try legacy Korean encoding on Korean subtitles.
    for enc in (("utf-8-sig", "cp949") if common.LANG == "ko" else ("utf-8-sig",)):
        try:
            return raw.decode(enc)
        except UnicodeDecodeError:
            continue
    sys.exit(msg(f"{path.name}: 글자 인코딩을 읽지 못했습니다. UTF-8 로 저장해 주세요.",
                 f"{path.name}: save subtitles as UTF-8."))


def parse_srt(path):
    """-> [[start, end, text, cue number]...] sorted by time. Stops with a message on lines it cannot trust."""
    cues, cur, problems, num = [], None, [], None
    for line in decode(path).replace("\r\n", "\n").replace("\r", "\n").split("\n"):
        m = CUE_TIME.match(line)
        if m:
            if cur and cur[2] and cur[2][-1].isdecimal() and num is not None and int(cur[2][-1]) == num + 1:
                num = int(cur[2].pop())  # no blank line before this cue: that line was its number, not speech
            g = m.groups()
            cur = [secs(*g[:4]), secs(*g[4:]), [], len(cues) + 1]
            if any(int(x) >= 60 for x in (g[1], g[2], g[5], g[6])):
                problems.append(msg(f"{cur[3]}번째 자막: 분·초는 60보다 작아야 합니다 ({line.strip()})",
                        f"Cue {cur[3]}: minutes and seconds must be below 60 ({line.strip()})"))
            elif cur[1] <= cur[0]:
                problems.append(msg(f"{cur[3]}번째 자막: 끝 시간이 시작 시간보다 빠릅니다 ({line.strip()})",
                        f"Cue {cur[3]}: end before start ({line.strip()})"))
            cues.append(cur)
        elif not line.strip():
            cur = None
        elif "-->" in line or BAD_TIME.match(line):
            problems.append(msg(f"시간 줄을 읽지 못했습니다: {line.strip()} (00:01:02,500 --> 00:01:05,000 꼴이어야 합니다)",
                        f"Invalid time: {line.strip()}. Use 00:01:02,500 --> 00:01:05,000"))
        elif cur is not None:
            cur[2].append(line.strip())
        elif line.strip().isdecimal():
            num = int(line.strip())  # cue number
    if problems:
        sys.exit(f"{path.name}:\n  " + "\n  ".join(problems[:5]) + ("\n  ..." if len(problems) > 5 else ""))
    out = []
    for s, e, lines, k in cues:
        t = re.sub(r"<[^>]+>|\{\\[^}]*\}", "", common.SPEC.separator.join(lines))  # <i>, <font ...>, {\an8}
        t = re.sub(r"\s+", " ", t).strip()
        if t:
            out.append([s, e, t, k])
    if not out:
        sys.exit(msg(f"{path.name}: 읽을 수 있는 자막이 없습니다. "
                 "SRT 형식(번호, '00:01:02,500 --> 00:01:05,000' 시간 줄, 글, 빈 줄)인지 확인하세요.",
                     f"{path.name}: no readable SRT cues. Check numbering, times and blank lines."))
    out.sort()
    bad = [(a, b) for a, b in zip(out, out[1:]) if b[0] < a[1] - OVERLAP_OK - 1e-6]
    if bad:
        ex = ", ".join(msg(f"{a[3]}·{b[3]}번째",
                        f"{a[3]} and {b[3]}") for a, b in bad[:3])
        sys.exit(msg(f"{path.name}: 시간이 {OVERLAP_OK}초 넘게 겹치는 자막 줄이 {len(bad)}곳 있습니다(예: {ex}). "
                 "한 줄씩 밀려 올라가는 자막(자동 생성 자막 등)은 같은 말이 여러 줄에 들어 있어 쓸 수 없습니다. "
                 "겹치지 않게 고쳐 주세요.",
                     f"{path.name}: {len(bad)} overlaps above {OVERLAP_OK} s ({ex}). Remove rolling captions."))
    return out


def publish(new):
    """Swap the new wav folder and both lists in together; on any failure put the previous data back."""
    old = MY / "old"
    if old.exists() and any(old.iterdir()):
        sys.exit(msg(f"지난번에 되돌리지 못한 이전 데이터가 {old} 에 있습니다. 확인한 뒤 지우고 다시 실행하세요.",
                     f"Check and remove the previous backup in {old} before trying again."))
    old.mkdir(exist_ok=True)
    items = [(new, MY / "wav")] + [(new / f, MY / f) for f in ("segments.jsonl", "silence.jsonl")]
    saved, placed = [], []
    try:
        for _, dst in items:
            if dst.exists():
                dst.replace(old / dst.name)
                saved.append(dst)
        for f in ("segments.jsonl", "silence.jsonl"):
            (new / f).replace(MY / f)
            placed.append(MY / f)
        new.replace(MY / "wav")
    except OSError as e:
        for p in placed:
            try:
                p.unlink(missing_ok=True)
            except OSError:
                pass
        for dst in saved:
            try:
                if not dst.exists():
                    (old / dst.name).replace(dst)
            except OSError:
                pass
        if any(old.iterdir()):
            sys.exit(msg(f"새 데이터로 바꾸지 못했습니다: {e}\n이전 데이터가 {old} 에 있습니다. "
                     "work 폴더의 파일을 연 프로그램을 닫고, 그 안의 것을 work\\my 로 옮긴 뒤 다시 실행하세요.",
                        f"Update failed: {e}\nClose open files and restore {old} to {MY}."))
        old.rmdir()
        sys.exit(msg(f"새 데이터로 바꾸지 못해 이전 데이터를 되돌렸습니다: {e}\n"
                 "work 폴더의 파일을 연 프로그램(학습, review_eval.py 등)을 닫고 다시 실행하세요.",
                     f"Restored previous data: {e}\nClose open files and try again."))
    shutil.rmtree(old, ignore_errors=True)


def merge(cues):
    """Join neighbouring cues with short gaps into segments of up to MAX_DUR seconds."""
    segs, cur = [], None
    for s, e, t, _ in cues:
        if cur and s - cur[1] <= MAX_GAP and max(cur[1], e) - cur[0] <= MAX_DUR:
            cur[1], cur[2] = max(cur[1], e), cur[2] + common.SPEC.separator + t
        else:
            if cur:
                segs.append(cur)
            cur = [s, e, t]
    if cur:
        segs.append(cur)
    return segs


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("folder", nargs="?", default=str(FT / "my_data"))
    ap.add_argument("--lang", choices=common.LANGUAGES)
    args = ap.parse_args()
    common.select_language(args.lang)
    src = Path(args.folder).resolve()
    if src == WORK or WORK in src.parents:
        sys.exit(msg(f"{src} 는 작업 폴더(work) 안입니다. 녹음과 자막은 finetune\\my_data 같은 다른 폴더에 두세요.",
                     f"Keep recordings outside {WORK}."))
    pairs = [(p, p.with_suffix(".srt")) for p in sorted(src.iterdir()) if p.suffix.lower() in AUDIO] \
        if src.is_dir() else []
    missing = [a.name for a, s in pairs if not s.exists()]
    pairs = [(a, s) for a, s in pairs if s.exists()]
    if missing:
        print(msg("자막(.srt)이 없어 건너뜀:",
                  "Skipping files without subtitles:"), ", ".join(missing))
    by_srt = {}
    for a, s in pairs:
        by_srt.setdefault(str(s).lower(), []).append(a.name)
    dup = [v for v in by_srt.values() if len(v) > 1]
    if dup:  # the same recording twice would put the same speech in both training and evaluation
        sys.exit(msg("같은 자막을 쓰는 녹음이 둘 이상 있습니다: ",
                     "Multiple recordings share subtitles: ") + "; ".join(" / ".join(v) for v in dup)
                 + msg("\n녹음마다 하나만 남겨 주세요(예: m4a 를 wav 로 바꿨으면 m4a 는 다른 곳으로).",
                       "\nKeep one recording per subtitle file."))
    if not pairs:
        sys.exit(msg(f"{src} 에 녹음 파일과 같은 이름의 .srt 가 없습니다. README.md 의 '1. 녹음과 자막 준비' 를 보세요.",
                     f"No matching recordings and SRT files in {src}. See README.en.md."))
    cue_lists = [parse_srt(s) for _, s in pairs]  # every subtitle file is checked before anything is written

    new = MY / "wav.new"  # built here, swapped in at the end: a failed run leaves the previous data as it was
    if new.exists():
        shutil.rmtree(new)
    new.mkdir(parents=True)
    try:
        prepare(new, pairs, cue_lists)
    finally:
        if new.exists():
            shutil.rmtree(new, ignore_errors=True)
            if not any(MY.iterdir()):
                MY.rmdir()


def prepare(new, pairs, cue_lists):
    from vad import speech_regions  # Silero VAD from the app (onnxruntime)

    out, silence, offset, dropped, long_cues, past_end = [], [], 0.0, 0, 0, 0
    stems = set()
    for (audio, srt), cues in zip(pairs, cue_lists):
        rec = re.sub(r"[^\w.-]+", "_", audio.stem)
        while rec.lower() in stems:
            rec += "_"
        stems.add(rec.lower())
        wav = read_audio(audio)
        dur = len(wav) / SR
        sf.write(new / f"{rec}.wav", wav, SR, subtype="PCM_16")
        pcm = sf.read(new / f"{rec}.wav", dtype="int16")[0]  # exactly what train.py will read back
        n_cues = len(cues)
        past_end += sum(e > dur + 1.0 for s, e, _, _ in cues)
        cues = [c for c in cues if c[1] <= dur + 1.0]  # subtitles for audio that is not there
        long_cues += sum(e - s > MAX_DUR for s, e, _, _ in cues)
        cues = [c for c in cues if c[1] - c[0] <= MAX_DUR]
        segs = merge(cues)
        n0 = len(out)
        for i, (s, e, t) in enumerate(segs):
            prev_end = segs[i - 1][1] if i else 0.0
            next_start = segs[i + 1][0] if i + 1 < len(segs) else dur
            a = max(s - PAD, (prev_end + s) / 2, 0.0)  # a little air, never into the neighbour's speech
            b = min(e + PAD, (e + next_start) / 2, dur)
            if b - a < MIN_DUR or b - a > MAX_DUR + 2 * PAD + 1e-6:
                dropped += 1
                continue
            a, b = round(a, 3), round(b, 3)
            block = int((offset + (a + b) / 2) // BLOCK)
            out.append({"id": f"{rec}_{i:04d}", "rec": rec, "start": a, "end": b, "text": t,
                        "split": "eval" if block % EVAL_EVERY == EVAL_AT else "train",
                        "audio": hashlib.blake2b(pcm[int(a * SR):int(b * SR)].tobytes(), digest_size=8).hexdigest()})
        busy = [(r["start"], r["end"]) for r in out[n0:] if r["split"] == "eval"]
        regions = speech_regions(wav)
        for (_, e0), (s1, _) in zip(regions, regions[1:]):
            pieces = [(e0 + SIL_MARGIN, s1 - SIL_MARGIN)]
            for x, y in busy:  # pauses must not reuse any audio of an eval segment
                pieces = [q for a, b in pieces for q in ((a, min(b, x)), (max(a, y), b)) if q[1] > q[0]]
            for a, b in pieces:
                if b - a >= SIL_MIN and int((offset + (a + b) / 2) // BLOCK) % EVAL_EVERY != EVAL_AT:
                    silence.append({"rec": rec, "start": round(a, 3), "end": round(b, 3)})
        print(msg(f"{audio.name}: {dur / 60:.1f}분, 자막 {n_cues}줄 -> 구간 {len(out) - n0}개",
                  f"{audio.name}: {dur / 60:.1f} min, {n_cues} cues -> {len(out) - n0} segments"))
        offset += dur

    if not out:
        sys.exit(msg("쓸 수 있는 구간이 하나도 없습니다(위의 주의 참고). 이전 데이터는 그대로 둡니다.",
                     "No usable segments. Previous data kept."))
    write_jsonl(new / "segments.jsonl", out)
    write_jsonl(new / "silence.jsonl", silence)
    common.save_language()
    publish(new)
    mins = {sp: sum(r["end"] - r["start"] for r in out if r["split"] == sp) / 60 for sp in ("train", "eval")}
    n = {sp: sum(r["split"] == sp for r in out) for sp in ("train", "eval")}
    print(msg(f"\n학습 {n['train']}구간 {mins['train']:.1f}분 | 평가 {n['eval']}구간 {mins['eval']:.1f}분 | "
          f"쉼 {sum(r['end'] - r['start'] for r in silence):.0f}초 | 버린 구간 {dropped}",
              f"\nTrain {n['train']} segments {mins['train']:.1f} min | Eval {n['eval']} segments {mins['eval']:.1f} min | Pauses {sum(r['end'] - r['start'] for r in silence):.0f} s | Dropped {dropped}"))
    if long_cues:
        print(msg(f"주의: {MAX_DUR:.0f}초보다 긴 자막 {long_cues}줄은 쓰지 않았습니다. 자막을 더 짧게 나누면 쓸 수 있습니다.",
                  f"Skipped {long_cues} cues longer than {MAX_DUR:g} s. Split them into shorter cues."))
    if past_end:
        print(msg(f"주의: 녹음이 끝난 뒤의 시간이 적힌 자막 {past_end}줄은 쓰지 않았습니다(녹음과 자막 짝 확인).",
                  f"Skipped {past_end} cues past the end. Check file pairs."))
    if n["eval"] == 0:
        print(msg("주의: 평가 구간이 없습니다. 녹음을 합쳐 6분이 넘어야 평가 구간이 생깁니다(9분이 넘으면 3분).",
                  "No evaluation segments. Provide over six minutes of audio."))
    if mins["train"] < 10:
        print(msg("주의: 학습 음성이 10분이 안 됩니다. 효과가 작거나 불안정할 수 있습니다(이 저장소의 예: 약 50분).",
                  "Less than ten minutes of training audio. Results may vary."))
    if (MY / "eval_labels.json").exists():
        print(msg("검수한 평가 라벨(work/my/eval_labels.json)이 있습니다. 평가 구간이 바뀌었으면 쓰지 않으니 review_eval.py 로 다시 확인하세요.",
                  "Saved labels found. Check changed segments with review_eval.py."))
    print("->", MY / "segments.jsonl")


if __name__ == "__main__":
    main()

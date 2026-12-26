"""Transcribe audio/video files to .txt and .srt (14 languages, cohere-transcribe-2.0-nano).

    python transcribe.py lecture.mp4                       # auto: NVIDIA GPU (gpu_int8) if usable, else CPU (int8)
    python transcribe.py a.wav b.m4a --device cpu          # never use the GPU (int8 model on CPU)
    python transcribe.py talk.mp4 --model models/int8 --out results

Speech is found with Silero VAD and grouped into chunks of <= 25 s; each chunk is one SRT cue.
Video/compressed audio needs ffmpeg on PATH (or set FFMPEG=path\\to\\ffmpeg.exe).
"""
import argparse
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from languages import LANGUAGES
from asr_engine import ASR, SR, load_audio, open_default  # noqa: E402
from vad import group_regions, speech_regions  # noqa: E402


def srt_time(t):
    ms = int(round(t * 1000))
    return f"{ms // 3600000:02d}:{ms // 60000 % 60:02d}:{ms // 1000 % 60:02d},{ms % 1000:03d}"


def main():
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("files", nargs="+")
    ap.add_argument("--device", choices=["cpu", "cuda", "dml"], default=None,
                    help="cpu = do not use the GPU at all")
    ap.add_argument("--model", default=None, help="model folder (default: models/gpu_int8 with CUDA, models/int8 otherwise)")
    ap.add_argument("--out", default=None, help="output folder (default: next to each input file)")
    ap.add_argument("--threads", type=int, default=None, help="CPU threads (default: onnxruntime decides)")
    ap.add_argument("--lang", choices=LANGUAGES, default="ko")
    args = ap.parse_args()

    asr = ASR(args.model, device=args.device, threads=args.threads, lang=args.lang) if args.model else \
        open_default(args.device, args.threads, lang=args.lang)
    print(f"model {asr.model_dir.name} on {asr.device}", file=sys.stderr)
    for f in args.files:
        f = Path(f)
        t0 = time.time()
        wav = load_audio(f)
        chunks = group_regions(speech_regions(wav))
        cues = []
        for i, (a, b) in enumerate(chunks, 1):
            text = asr.transcribe(wav[int(a * SR):int(b * SR)])
            if text:
                cues.append((a, b, text))
                print(f"[{srt_time(a)[:-4]}] {text}")
        out_dir = Path(args.out) if args.out else f.parent
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / f"{f.stem}.txt").write_text("\n".join(t for _, _, t in cues) + "\n", encoding="utf-8")
        (out_dir / f"{f.stem}.srt").write_text(
            "".join(f"{i}\n{srt_time(a)} --> {srt_time(b)}\n{t}\n\n" for i, (a, b, t) in enumerate(cues, 1)),
            encoding="utf-8")
        dur = len(wav) / SR
        print(f"-- {f.name}: {dur / 60:.1f} min audio in {time.time() - t0:.1f} s -> {out_dir / f.stem}.txt/.srt",
              file=sys.stderr)


if __name__ == "__main__":
    main()

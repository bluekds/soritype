"""Near-real-time dictation from the microphone (14 languages, cohere-transcribe-2.0-nano).

    python live.py                      # auto device; partial text updates while you speak
    python live.py --device cpu         # never use the GPU
    python live.py --out notes.txt      # also append final lines to a file
    python live.py --list-devices       # show microphones;  --mic N  to pick one

How it works: Silero VAD finds speech; while you talk, the whole utterance so far is re-recognised every
--interval seconds (the grey partial line); when you pause for --silence seconds the utterance is
recognised once more and printed as a final line. Utterances are cut at --max-utt seconds.
Ctrl+C to stop.
"""
import argparse
import queue
import sys
import threading
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from languages import LANGUAGES
from asr_engine import ASR, SR, open_default  # noqa: E402
from vad import FRAME, SileroVAD  # noqa: E402

GREY, RESET, CLEAR = "\x1b[90m", "\x1b[0m", "\r\x1b[2K"


def main():
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--device", choices=["cpu", "cuda", "dml"], default=None)
    ap.add_argument("--model", default=None)
    ap.add_argument("--mic", type=int, default=None)
    ap.add_argument("--list-devices", action="store_true")
    ap.add_argument("--interval", type=float, default=0.7, help="partial re-recognition period (s)")
    ap.add_argument("--silence", type=float, default=0.6, help="pause that ends an utterance (s)")
    ap.add_argument("--max-utt", type=float, default=25.0)
    ap.add_argument("--threshold", type=float, default=0.5, help="VAD speech probability")
    ap.add_argument("--out", default=None)
    ap.add_argument("--threads", type=int, default=None)
    ap.add_argument("--test-seconds", type=float, default=None, help=argparse.SUPPRESS)
    ap.add_argument("--lang", choices=LANGUAGES, default="ko")
    args = ap.parse_args()

    import sounddevice as sd

    if args.list_devices:
        print(sd.query_devices())
        return
    if sys.platform == "win32":
        import os
        os.system("")  # enable ANSI escapes in the Windows console

    asr = ASR(args.model, device=args.device, threads=args.threads, lang=args.lang) if args.model else \
        open_default(args.device, args.threads, lang=args.lang)
    asr.transcribe(np.zeros(SR, np.float32))  # warm-up
    vad = SileroVAD()
    out = open(args.out, "a", encoding="utf-8") if args.out else None
    hint = "— 말씀하세요 (Ctrl+C 종료)" if args.lang == "ko" else "Speak now. Press Ctrl+C to stop."
    print(f"model {asr.model_dir.name} on {asr.device} {hint}", file=sys.stderr)

    frames = queue.Queue()
    try:
        sd.check_input_settings(device=args.mic, samplerate=SR, channels=1, dtype="float32")
        sd_stream = sd.InputStream(samplerate=SR, channels=1, dtype="float32", blocksize=FRAME, device=args.mic,
                                   callback=lambda d, n, t, s: frames.put(d[:, 0].copy()))
    except Exception:
        # device refuses 16 kHz: capture at its native rate and resample to 16 kHz in 512-sample frames
        rate = int(sd.query_devices(args.mic, "input")["default_samplerate"])
        acc = {"buf": np.zeros(0, np.float32)}

        def cb(d, n, t, s):
            x = d[:, 0]
            y = np.interp(np.arange(0, len(x), rate / SR), np.arange(len(x)), x).astype(np.float32)
            acc["buf"] = np.concatenate([acc["buf"], y])
            while len(acc["buf"]) >= FRAME:
                frames.put(acc["buf"][:FRAME].copy())
                acc["buf"] = acc["buf"][FRAME:]
        sd_stream = sd.InputStream(samplerate=rate, channels=1, dtype="float32",
                                   blocksize=int(FRAME * rate / SR), device=args.mic, callback=cb)
        print(f"(mic at {rate} Hz, resampled to 16 kHz)", file=sys.stderr)
    jobs = queue.Queue(maxsize=1)
    lock = threading.Lock()
    state = {"utt_id": 0}

    def worker():
        while True:
            uid, audio, final = jobs.get()
            t = time.time()
            text = asr.transcribe(audio)
            ms = (time.time() - t) * 1000
            with lock:
                if final:
                    sys.stdout.write(CLEAR + text + f"  {GREY}({len(audio) / SR:.1f}s, {ms:.0f}ms){RESET}\n")
                    if out and text:
                        out.write(text + "\n")
                        out.flush()
                elif uid == state["utt_id"]:
                    sys.stdout.write(CLEAR + GREY + text[-150:] + RESET)
                sys.stdout.flush()

    threading.Thread(target=worker, daemon=True).start()

    def submit(audio, final):
        item = (state["utt_id"], audio, final)
        if final:
            jobs.put(item)  # wait for the worker: finals are never dropped
        else:
            try:
                jobs.put_nowait(item)  # partials are skipped while the worker is busy
            except queue.Full:
                pass

    preroll, buf, speaking, quiet, last_partial = [], [], False, 0.0, 0.0
    t_start, n_frames, max_p = time.time(), 0, 0.0
    with sd_stream:
        try:
            while True:
                if args.test_seconds and time.time() - t_start > args.test_seconds:
                    print(f"test: {n_frames} frames ({n_frames * FRAME / SR:.1f} s), max VAD prob {max_p:.2f}",
                          file=sys.stderr)
                    break
                f = frames.get()
                p = vad(f)
                n_frames, max_p = n_frames + 1, max(max_p, p)
                if not speaking:
                    preroll = (preroll + [f])[-8:]  # ~0.25 s before the trigger
                    if p >= args.threshold:
                        speaking, buf, quiet, last_partial = True, preroll + [], 0.0, time.time()
                    continue
                buf.append(f)
                quiet = quiet + FRAME / SR if p < args.threshold - 0.15 else 0.0
                dur = len(buf) * FRAME / SR
                if quiet >= args.silence or dur >= args.max_utt:
                    keep = int(max(0, quiet - 0.2) * SR / FRAME)
                    audio = np.concatenate(buf[:len(buf) - keep] if keep else buf)
                    submit(audio, final=True)
                    state["utt_id"] += 1
                    speaking, preroll, buf = False, [], []
                elif time.time() - last_partial >= args.interval and dur >= 0.5:
                    submit(np.concatenate(buf), final=False)
                    last_partial = time.time()
        except KeyboardInterrupt:
            if speaking and buf:
                jobs.put((state["utt_id"], np.concatenate(buf), True))
                time.sleep(1.0)
            print(file=sys.stderr)


if __name__ == "__main__":
    main()

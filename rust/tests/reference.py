"""Generate local public-data fixtures. Run each EP in a fresh process via scripts/run.sh."""
import argparse
import hashlib
import json
import statistics
import sys
import time
from pathlib import Path

import numpy as np
import soundfile as sf

APP = Path(__file__).resolve().parents[2]
ROOT = APP.parents[1]
OUT = ROOT / ".cache/tmp/parity"
sys.path.insert(0, str(APP))
import asr_engine as engine
engine.ort.disable_telemetry_events()
from vad import SileroVAD, regions_from_probs
from asr_engine import SR

def resample(x, rate):
    """To 16 kHz with a windowed-sinc low-pass first (no aliasing from 48 kHz mics)."""
    if rate == SR or not len(x):
        return x.astype(np.float32)
    fc = 0.45 * SR / rate  # cutoff just under 8 kHz, as a fraction of the input rate
    n = np.arange(-48, 49)
    h = 2 * fc * np.sinc(2 * fc * n) * np.hamming(len(n))
    y = np.convolve(x, h / h.sum(), mode="same")
    if rate % SR == 0:
        return y[::rate // SR].astype(np.float32)
    return np.interp(np.arange(0, len(y), rate / SR), np.arange(len(y)), y).astype(np.float32)

def bench(asr, x):
    for _ in range(4):
        asr.transcribe(x)
    times = []
    for _ in range(20):
        t = time.perf_counter()
        asr.transcribe(x)
        times.append(1000 * (time.perf_counter() - t))
    return {"ms": times, "median": statistics.median(times)}

def fixtures():
    base = ROOT / "data/fleurs"
    rows = [json.loads(s) for s in (base/"test.jsonl").read_text(encoding="utf8").splitlines() if s.strip()][:300]
    assert len(rows) == 300
    audio = []
    for row in rows:
        path = (base / row["path"]).resolve()
        if not path.is_relative_to((base/"test").resolve()):
            path = (base.parent / row["path"]).resolve()
        if not path.is_relative_to((base/"test").resolve()):
            raise ValueError("not public test audio")
        x, rate = sf.read(path, dtype="float32")
        assert rate == 16000 and x.ndim == 1 and len(x) <= 480000
        audio.append(x)
        yield row["id"], row["text"], x
    for seconds in (61, 120):
        yield str(seconds), "", np.concatenate(audio)[:16000 * seconds]

def fir_cases():
    rng = np.random.default_rng(10)
    cases = []
    for rate in (8000, 16000, 44100, 48000, 96000, 192000):
        t = np.arange(2049) / rate
        for x in [np.zeros(0), np.ones(9), np.eye(1,len(t),500)[0], rng.uniform(-1, 1, len(t)),
                  *(np.sin(2*np.pi*f*t) for f in (1000,7000,10000))]:
            x = x.astype("f")
            cases.append([rate, x.tolist(), resample(x, rate).tolist()])
    (OUT/"fir.json").write_text(json.dumps(cases), encoding="utf8")

def synthetic():
    OUT.mkdir(parents=True, exist_ok=True)
    mel = engine.Mel(np.load(APP/"models/int8/mel_filters.npy"))
    print("rfft", np.fft.rfft(np.zeros(512, dtype="f")).dtype)
    for name, x in [("silence", np.zeros(16000, dtype="f")),
                    ("quiet", np.random.default_rng(10).normal(0, 1e-4, 16000).astype("f"))]:
        x.tofile(OUT/f"{name}.pcm")
        from unittest.mock import patch
        log = np.log
        def capture(values):
            raw = log(values)
            raw[:len(x)//160].tofile(OUT/f"{name}.raw")
            return raw
        with patch.object(np, "log", capture):
            mel(x).tofile(OUT/f"{name}.mel")


def main(device, verify):
    OUT.mkdir(parents=True, exist_ok=True)
    model = APP/"models"/("int8" if device == "cpu" else "gpu_int8")
    asr = engine.ASR(model, device=device, threads=8)
    assert asr.device == device.upper()+"ExecutionProvider"
    if verify:
        rows = (OUT/f"{device}.jsonl").read_text(encoding="utf8").splitlines()
        assert len(rows) == 302
        for i, (uid, _, x) in enumerate(fixtures()):
            row = json.loads(rows[i])
            assert uid == row["id"] and hashlib.sha256(x).hexdigest() == row["sha"]
            assert [asr.token_ids(c) for c in asr.split(x)] == row["ids"], uid
        print(device, "repeat 302/302")
        return
    vad = SileroVAD()
    def sha(p):
        with p.open("rb") as f:
            return hashlib.file_digest(f, "sha256").hexdigest()
    files = [model/n for n in ("encoder.onnx","decoder.onnx","mel_filters.npy","vocab.json")]
    files += [model.parent/"silero_vad.onnx", Path(engine.ort.__file__).parent/"capi/onnxruntime.dll"]
    print(device, np.__version__, engine.ort.__version__, {p.name:sha(p) for p in files})
    if device == "cpu":
        fir_cases()
    t0 = time.monotonic()
    with (OUT/f"{device}.jsonl").open("w",encoding="utf8") as out:
        for i,(uid,ref,x) in enumerate(fixtures()):
            if i == 0:
                assert len(x) >= 80000
                timing = bench(asr, x[:80000])
                (OUT/f"{device}-bench.json").write_text(json.dumps(timing))
                print("5s ms", timing["median"])
            chunks = asr.split(x)
            ids = [asr.token_ids(c) for c in chunks]
            text = " ".join(t for t in (asr.detok(v).strip() for v in ids) if t)
            if i >= 300:
                assert text == asr.transcribe(x)
            mel = np.concatenate([asr.mel(c) for c in chunks])
            if device == "cpu":
                x.tofile(OUT/f"{i}.pcm")
                mel.tofile(OUT/f"{i}.mel")
            else:
                assert np.array_equal(np.fromfile(OUT/f"{i}.mel","f"),mel.ravel())
            vad.reset()
            probs = [vad(x[j:j+512]) for j in range(0,len(x)-511,512)]
            regions = regions_from_probs(probs,len(x)/16000,min_speech=.15,pad=.25)
            samples = [[int(a*16000),int(b*16000)] for a,b in regions]
            row = dict(id=uid,ref=ref,sha=hashlib.sha256(x).hexdigest(),lens=list(map(len,chunks)),
                       ids=ids,text=text,probs=probs,regions=regions,samples=samples)
            print(json.dumps(row,ensure_ascii=False), file=out, flush=True)
            if i%25 == 0 or i>=300:
                print(i, round(time.monotonic()-t0,2))
if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--device",choices=("cpu","cuda"))
    mode.add_argument("--synthetic", action="store_true")
    parser.add_argument("--verify", action="store_true")
    args = parser.parse_args()
    if args.synthetic:
        synthetic()
    else:
        main(args.device, args.verify)

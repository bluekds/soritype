"""Run through tests/memory.ps1. Only the public parity fixture is used."""
import ctypes
import os
from pathlib import Path
import sys
import time

import numpy as np

APP = Path(__file__).resolve().parents[2]
ROOT = APP.parents[1]
sys.path.insert(0, str(APP))
import asr_engine
from vad import SileroVAD, speech_regions


def mark(stage):
    print("MEM", os.getpid(), stage, flush=True)
    if input().strip() != "ok":
        raise RuntimeError("sampler stopped")


def trim():
    if not ctypes.windll.psapi.EmptyWorkingSet(ctypes.c_void_p(-1)):
        raise ctypes.WinError()


def main(device):
    asr_engine.ort.disable_telemetry_events()
    runtime = ROOT / ".cache/soritype-runtime" / device
    with os.add_dll_directory(str(runtime)):
        asr = asr_engine.open_default(device=device, threads=8, models=APP/"models")
        if asr.device != device.upper()+"ExecutionProvider":
            raise RuntimeError(asr.device)
        mark("engine")
        vad = SileroVAD()
        mark("vad")
        for _ in range(2):
            asr.transcribe(np.zeros(16000, np.float32))
        if device == "cuda":
            trim()
            asr.transcribe(np.zeros(16000, np.float32))
        mark("warm")
        x = np.fromfile(ROOT/".cache/tmp/parity/0.pcm", np.float32, count=80000)
        assert len(x) == 80000
        for _ in range(5):
            parts = speech_regions(x, vad, min_speech=.15, pad=.25)
            a, b = int(parts[0][0]*16000), int(parts[-1][1]*16000)
            if not asr.transcribe(x[a:b]):
                raise RuntimeError("empty transcript")
            print("CLIP", a, b)
        mark("speech")
        time.sleep(10)
        mark("idle")
        trim()
        time.sleep(10)
        mark("trim")


if __name__ == "__main__":
    main(sys.argv[1])

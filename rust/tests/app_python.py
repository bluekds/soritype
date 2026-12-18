"""Only launched by app_compare.py. Substitute the public PCM and disable updates."""
import os
import sys
import time
from pathlib import Path
from time import perf_counter as clock

if os.environ.get("SORITYPE_INTERACTIVE") != "YES" or not os.environ.get("SORITYPE_BENCH"):
    raise SystemExit("Use app_compare.py on an isolated desktop")
APP = Path(__file__).resolve().parents[2]
ROOT = Path(os.environ["SORITYPE_BENCH"])
# Point at a separate v1.5.0 checkout for the Python baseline.
sys.path.insert(0, os.environ["SORITYPE_PYTHON_BASELINE"])
import numpy as np
import dictate as d


def mark(tag, *args):
    print("@", tag, clock(), *args, flush=True)


class Replay:
    rate = 16000
    level = 0.0

    def __init__(self, device):
        self.device = device

    def start(self):
        self.audio = np.fromfile(ROOT / "clip.pcm", np.float32)
        self.at = 0
        self.t = clock()
        mark("first", len(self.audio))

    def seconds(self):
        return min(len(self.audio) / self.rate, clock() - self.t + 0.01)

    def take_new(self):
        end = min((int((clock()-self.t) * 100)+1)*160, len(self.audio))
        x = self.audio[self.at:end]
        self.at = end
        if x.size:
            self.level = float(np.sqrt(np.mean(x*x)))
        return x

    def stop(self):
        return self.audio


d.Mic = Replay
d.updater.Updater.start = lambda self: None
if os.environ.get("SORITYPE_SHORT"):
    d.IDLE_TRIM_SECONDS = 5
original = d.App.__init__
finish = d.App._finish
overlay = d.Overlay.__call__
trim = d.wi.trim_memory
running = False


def init(self, asr, *args, **kwargs):
    global device
    device = asr.device.split("ExecutionProvider")[0].lower()
    warm, transcribe = asr.keep_warm, asr.transcribe

    def pulse():
        t = clock()
        warm()
        mark("warm", clock()-t)

    def decode(x):
        mark("asr", len(x))
        r = transcribe(x)
        mark("decoded", 0)
        return r

    if os.environ.get("SORITYPE_NO_WARM"):
        kwargs["keep_warm"] = False
    asr.keep_warm, asr.transcribe = pulse, decode
    original(self, asr, *args, **kwargs)


def result(self, job):
    finish(self, job)
    row = self.results[-1][1]
    mark("result", row.get("how", "nospeech"), (getattr(self,"_t_sent",None) or clock())-job.t_release)


def notify(self, state, info):
    global running
    overlay(self, state, info)
    if state == "ready":
        running = True
        mark("ready", device)

        def stop():
            if (ROOT / "stop").exists():
                self.root.quit()
            else:
                self.root.after(250, stop)
        self.root.after(250, stop)


def timed_trim():
    if running:
        mark("trim", 0)
    trim()


d.App.__init__ = init
d.App._finish = result
d.Overlay.__call__ = notify
d.wi.trim_memory = timed_trim
d.main()


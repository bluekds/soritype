"""Silero VAD v5 (ONNX, MIT) without torch. 16 kHz, 512-sample frames (32 ms) with a 64-sample context."""
from pathlib import Path

import numpy as np
import onnxruntime as ort

FRAME, CTX, SR = 512, 64, 16000


class SileroVAD:
    def __init__(self, path=Path(__file__).parent / "models" / "silero_vad.onnx"):
        so = ort.SessionOptions()
        so.intra_op_num_threads = 1
        so.inter_op_num_threads = 1
        self.sess = ort.InferenceSession(str(path), so, providers=["CPUExecutionProvider"])
        self.reset()

    def reset(self):
        self.state = np.zeros((2, 1, 128), np.float32)
        self.ctx = np.zeros((1, CTX), np.float32)

    def __call__(self, frame):
        """frame: 512 float32 samples -> speech probability."""
        x = np.concatenate([self.ctx, np.asarray(frame, np.float32)[None]], axis=1)
        out, self.state = self.sess.run(None, {"input": x, "state": self.state, "sr": np.array(SR, np.int64)})
        self.ctx = x[:, -CTX:]
        return float(out[0, 0])


def speech_regions(wav, vad=None, on=0.5, off=0.35, min_silence=0.5, min_speech=0.25, pad=0.2):
    """Offline speech regions [(start_s, end_s)] for a whole 16 kHz signal."""
    vad = vad or SileroVAD()
    vad.reset()
    probs = [vad(wav[i:i + FRAME]) for i in range(0, len(wav) - FRAME + 1, FRAME)]
    return regions_from_probs(probs, len(wav) / SR, on, off, min_silence, min_speech, pad)


def regions_from_probs(probs, dur, on=0.5, off=0.35, min_silence=0.5, min_speech=0.25, pad=0.2):
    """speech_regions from per-frame speech probabilities (frame k = samples k*FRAME .. (k+1)*FRAME), e.g. computed
    while recording; dur = length of the whole signal in seconds."""
    regions, start, quiet = [], None, 0
    for k, p in enumerate(probs):
        t = k * FRAME / SR
        if start is None:
            if p >= on:
                start, quiet = t, 0
        elif p < off:
            quiet += 1
            if quiet * FRAME / SR >= min_silence:
                end = t - (quiet - 1) * FRAME / SR
                if end - start >= min_speech:
                    regions.append((start, end))
                start = None
        else:
            quiet = 0
    if start is not None:
        regions.append((start, dur))
    return [(max(0.0, a - pad), min(dur, b + pad)) for a, b in regions]


def group_regions(regions, max_len=25.0, max_gap=1.0):
    """Merge neighbouring regions into chunks of at most max_len seconds (split long regions evenly)."""
    chunks = []
    for a, b in regions:
        if chunks and a - chunks[-1][1] <= max_gap and b - chunks[-1][0] <= max_len:
            chunks[-1] = (chunks[-1][0], b)
        else:
            chunks.append((a, b))
    out = []
    for a, b in chunks:
        n = int(np.ceil((b - a) / max_len))
        step = (b - a) / n
        out += [(a + i * step, a + (i + 1) * step) for i in range(n)]
    return out

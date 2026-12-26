"""Torch-free multilingual ASR engine for cohere-transcribe-2.0-nano (numpy + onnxruntime only).

    from asr_engine import ASR
    asr = ASR("models/int8")              # folder with encoder.onnx, decoder.onnx, mel_filters.npy, vocab.json
    text = asr.transcribe(wav_float32_16k)

    asr = open_default()                  # models/gpu_int8 on an NVIDIA GPU (CUDA), else models/int8 on the CPU

Execution provider: device="cuda" | "dml" | "cpu", or None = CUDA if it loads, else CPU.
DirectML is never picked automatically: on an RTX 4090 the fp16 model gave wrong output there (CER 50%) and the
int8/fp32 models were slower than the CPU (5 s clip: 991/555 ms vs 255 ms), so it is only an explicit option.
Audio longer than 30 s is split at the quietest point near each 30 s boundary (as the HF processor does).
"""
import json
import os
from pathlib import Path

import numpy as np
import onnxruntime as ort

ort.set_default_logger_severity(3)  # errors only (hide the harmless "Memcpy nodes added" CUDA warning)

SR = 16000


def prompt(lang):
    if lang == "ko":
        return PROMPT.copy()
    from languages import LANGUAGES
    return [13764, 7, 4, 5, 221, LANGUAGES[lang].token]


PROMPT = [13764, 7, 4, 5, 221, 110]  # ▁ <|startofcontext|> <|startoftranscript|> <|pnc|> <|verbatim|> <|ko|>
EOS = 3
N_FFT, HOP, WIN = 512, 160, 400
MAX_CHUNK_S, SEARCH_S = 30.0, 5.0


class Mel:
    """Log-mel features matching the HF CohereAsrFeatureExtractor (without its 1e-5 dither)."""

    def __init__(self, filters):  # filters: [128, 257] Slaney mel filter bank
        self.fb = np.ascontiguousarray(filters.T.astype(np.float32))  # [257, 128]
        n = np.arange(WIN)
        hann = 0.5 - 0.5 * np.cos(2 * np.pi * n / (WIN - 1))  # symmetric (periodic=False)
        self.win = np.zeros(N_FFT, np.float32)
        left = (N_FFT - WIN) // 2
        self.win[left:left + WIN] = hann

    def __call__(self, wav):
        x = np.asarray(wav, np.float32)
        x = np.concatenate([x[:1], x[1:] - 0.97 * x[:-1]])
        x = np.pad(x, (N_FFT // 2, N_FFT // 2))
        n_frames = 1 + (len(x) - N_FFT) // HOP
        idx = np.arange(N_FFT)[None, :] + HOP * np.arange(n_frames)[:, None]
        spec = np.abs(np.fft.rfft(x[idx] * self.win, n=N_FFT)) ** 2
        mel = np.log(spec.astype(np.float32) @ self.fb + 2.0 ** -24)
        valid = max(2, len(wav) // HOP)
        mel = mel[:valid]
        mean = mel.mean(0, keepdims=True)
        std = mel.std(0, ddof=1, keepdims=True)
        return ((mel - mean) / (std + 1e-5)).astype(np.float32)


class Detok:
    def __init__(self, pieces):
        self.pieces = pieces

    def __call__(self, ids):
        buf = bytearray()
        for i in ids:
            if i <= 254:  # special / control tokens
                continue
            p = self.pieces[i]
            if len(p) == 6 and p.startswith("<0x") and p.endswith(">"):
                buf.append(int(p[3:5], 16))
            else:
                buf += p.replace("▁", " ").encode("utf-8")
        text = buf.decode("utf-8", errors="replace")
        return text[1:] if text.startswith(" ") else text


def pick_providers(device=None):
    have = ort.get_available_providers()
    order = {"cuda": ["CUDAExecutionProvider"], "dml": ["DmlExecutionProvider"], "cpu": []}
    if device:
        want = order[device]
    else:
        want = ["CUDAExecutionProvider"]
    if "CUDAExecutionProvider" in want and "CUDAExecutionProvider" in have:
        _preload_cuda()
    return [p for p in want if p in have] + ["CPUExecutionProvider"]


def _preload_cuda():
    """onnxruntime-gpu 1.2x+ looks for the CUDA/cuDNN DLLs from the `onnxruntime-gpu[cuda,cudnn]` pip extras
    only after preload_dlls(). Skipped when torch is already imported: it brings its own (older) cuDNN, and
    mixing the two in one process fails, so then ORT falls back to whatever is on PATH."""
    import sys
    if hasattr(ort, "preload_dlls") and "torch" not in sys.modules:
        try:
            ort.preload_dlls()
        except Exception:
            pass


class ASR:
    def __init__(self, model_dir, device=None, threads=None, lang=None):
        self.lang = lang
        d = self.model_dir = Path(model_dir)
        so = ort.SessionOptions()
        so.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
        # onnxruntime's default (one thread per logical core) was 2.5x slower on an i7-13700KF (24 logical, P+E
        # cores, hyper-threading): 5 s clip 242 ms vs 95 ms with 8 threads. Half the logical cores, at most 8.
        so.intra_op_num_threads = threads or max(1, min(8, (os.cpu_count() or 2) // 2))
        self.providers = pick_providers(device)
        if "DmlExecutionProvider" in self.providers:
            so.enable_mem_pattern = False
            so.execution_mode = ort.ExecutionMode.ORT_SEQUENTIAL
        self.enc = ort.InferenceSession(str(d / "encoder.onnx"), so, providers=self.providers)
        self.dec = ort.InferenceSession(str(d / "decoder.onnx"), so, providers=self.providers)
        self.device = self.enc.get_providers()[0]
        self.mel = Mel(np.load(d / "mel_filters.npy"))
        self.detok = Detok(json.loads((d / "vocab.json").read_text(encoding="utf-8")))
        self.fdtype = np.float16 if self.enc.get_inputs()[0].type == "tensor(float16)" else np.float32
        self.cross_names = [o.name for o in self.enc.get_outputs()]
        self.past_names = [i.name for i in self.dec.get_inputs() if i.name.startswith("past_")]
        self.out_names = [o.name for o in self.dec.get_outputs()]  # logits, then present K/V in past_names order
        kv = [i for i in self.dec.get_inputs() if i.name.startswith("past_")][0]
        self.kv_heads, self.head_dim = kv.shape[1], kv.shape[3]

    def _decode(self, wav, max_new=None):
        feats = self.mel(wav)[None].astype(self.fdtype)
        max_new = max_new or int(len(wav) / SR * 12) + 16
        if self.device == "CUDAExecutionProvider":
            return self._decode_on_gpu(feats, max_new)
        cross = self.enc.run(None, {"input_features": feats})
        feed = dict(zip(self.cross_names, cross))
        for n in self.past_names:
            feed[n] = np.zeros((1, self.kv_heads, 0, self.head_dim), self.fdtype)
        ids = np.array([PROMPT if self.lang is None else prompt(self.lang)], np.int64)
        out_ids = []
        for _ in range(max_new):
            feed["input_ids"] = ids
            res = self.dec.run(None, feed)
            nxt = int(np.argmax(res[0][0]))
            if nxt == EOS:
                break
            out_ids.append(nxt)
            for n, v in zip(self.past_names, res[1:]):
                feed[n] = v
            ids = np.array([[nxt]], np.int64)
        return out_ids

    def keep_warm(self):
        """A few milliseconds of GPU work. Run every ~10 ms while the user is speaking so the GPU is still clocked up
        when the real job comes (RTX 4090, 10 s clip after 8 s of recording: 296 -> 122 ms; +33 W while recording)."""
        self._decode(np.zeros(SR // 10, np.float32), max_new=4)

    def _decode_on_gpu(self, feats, max_new):
        """Same greedy loop, but the encoder outputs (cross-attention K/V) and the growing KV cache stay on the GPU:
        only the token id goes up and the logits come down each step (15 s audio: 197 -> 167 ms on an RTX 4090,
        identical tokens)."""
        eio = self.enc.io_binding()
        eio.bind_cpu_input("input_features", feats)
        for n in self.cross_names:
            eio.bind_output(n, "cuda")
        self.enc.run_with_iobinding(eio)
        cross = eio.get_outputs()
        past = [ort.OrtValue.ortvalue_from_shape_and_type([1, self.kv_heads, 0, self.head_dim], self.fdtype, "cuda", 0)
                for _ in self.past_names]
        io = self.dec.io_binding()
        ids = np.array([PROMPT if self.lang is None else prompt(self.lang)], np.int64)
        out_ids = []
        for _ in range(max_new):
            io.clear_binding_inputs()
            io.clear_binding_outputs()
            io.bind_cpu_input("input_ids", ids)
            for n, v in zip(self.cross_names, cross):
                io.bind_ortvalue_input(n, v)
            for n, v in zip(self.past_names, past):
                io.bind_ortvalue_input(n, v)
            io.bind_output(self.out_names[0], "cpu")  # logits
            for n in self.out_names[1:]:  # present K/V: stay on the GPU for the next step
                io.bind_output(n, "cuda")
            self.dec.run_with_iobinding(io)
            outs = io.get_outputs()
            nxt = int(np.argmax(outs[0].numpy()[0]))
            if nxt == EOS:
                break
            out_ids.append(nxt)
            past = outs[1:]
            ids = np.array([[nxt]], np.int64)
        return out_ids

    @staticmethod
    def split(wav):
        """Split audio longer than MAX_CHUNK_S at the quietest 0.1 s window in the last SEARCH_S of each chunk."""
        chunk, search, win = int(MAX_CHUNK_S * SR), int(SEARCH_S * SR), SR // 10
        out, i = [], 0
        while len(wav) - i > chunk:
            seg = wav[i + chunk - search:i + chunk]
            e = [np.sqrt(np.mean(seg[k:k + win] ** 2)) for k in range(0, len(seg) - win, win)]
            cut = i + chunk - search + int(np.argmin(e)) * win if e else i + chunk
            out.append(wav[i:cut])
            i = cut
        out.append(wav[i:])
        return [c for c in out if len(c) > SR // 10]

    def transcribe(self, wav):
        wav = np.asarray(wav, np.float32)
        if wav.ndim > 1:
            wav = wav.mean(1)
        separator = " "
        if self.lang not in (None, "ko"):
            from languages import LANGUAGES
            separator = LANGUAGES[self.lang].separator
        return separator.join(t for t in (self.detok(self._decode(c)).strip() for c in self.split(wav)) if t)

    def token_ids(self, wav):
        return self._decode(np.asarray(wav, np.float32))


def _complete_pack(folder):
    return all((folder / f).is_file() and (folder / f).stat().st_size
               for f in ("encoder.onnx", "decoder.onnx", "mel_filters.npy", "vocab.json"))


def _selected_models(models):
    import re

    try:
        settings = json.loads((models.parent / "settings.json").read_text(encoding="utf-8-sig"))
        key = settings.get("custom_model")
        if isinstance(key, str) and re.fullmatch(r"m[0-9]{1,41}", key):
            folder = models / "custom" / key
            meta = json.loads((folder / "model.json").read_text(encoding="utf-8"))
            if meta.get("id") == key and isinstance(meta.get("name"), str) and isinstance(meta.get("source"), str):
                return folder
    except (OSError, ValueError, AttributeError):
        pass
    return models


def open_default(device=None, threads=None, models=None, lang=None):
    """Prefer the selected personal model, falling back to the original for this device."""
    import sys

    models = Path(models) if models else Path(__file__).resolve().parent / "models"
    selected = _selected_models(models)
    if device in (None, "cuda") and "CUDAExecutionProvider" in ort.get_available_providers():
        gpu = selected / "gpu_int8"
        if not _complete_pack(gpu) and (selected == models or not _complete_pack(selected / "int8")):
            gpu = next((models / n for n in ("gpu_int8", "fp16") if _complete_pack(models / n)), None)
        if gpu and _complete_pack(gpu):
            asr = ASR(gpu, device="cuda", threads=threads, lang=lang)
            if asr.device == "CUDAExecutionProvider":
                return asr
            if selected == models or _complete_pack(selected / "int8"):
                print("CUDA를 쓸 수 없어 CPU int8 모델로 전환합니다." if lang in (None, "ko") else "CUDA unavailable. Using CPU int8.", file=sys.stderr)
    if _complete_pack(selected / "int8"):
        models = selected
    if not _complete_pack(models / "int8"):
        raise FileNotFoundError("원본 모델이 없습니다. 설정 → 모델에서 받거나 setup.cmd 를 실행하세요." if lang in (None, "ko") else "Get the original model in Settings > Models.")
    if selected != models and _complete_pack(selected / "gpu_int8"):
        print("선택한 내 모델은 GPU 전용이라 현재 장치에서는 원본 int8 모델을 사용합니다." if lang in (None, "ko") else "GPU-only model. Using original CPU int8.", file=sys.stderr)
    return ASR(models / "int8", device="dml" if device == "dml" else "cpu", threads=threads, lang=lang)


def to_16k(x, rate):
    """Resample to 16 kHz: windowed-sinc low-pass when downsampling (no aliasing from 44.1/48 kHz), then linear
    interpolation. Lower rates (8 kHz phone audio) are only interpolated: they hold nothing above 8 kHz."""
    x = x.astype(np.float32)
    if rate == SR or not len(x):
        return x
    y = x
    if rate > SR:
        fc = 0.48 * SR / rate  # cutoff just under 8 kHz, as a fraction of the input rate (as good as ffmpeg on FLEURS)
        n = np.arange(-96, 97)
        h = 2 * fc * np.sinc(2 * fc * n) * np.hamming(len(n))
        y = np.convolve(x, (h / h.sum()).astype(np.float32))[96:96 + len(x)]  # centred, same length as x
    if rate % SR == 0:
        return y[::rate // SR].copy()
    step, m = rate / SR, int(len(y) * SR / rate)
    out = np.empty(m, np.float32)
    for s in range(0, m, 1 << 20):  # in blocks: an hour of audio needs no multi-GB index arrays
        p = np.arange(s, min(m, s + (1 << 20))) * step
        i = p.astype(np.int64)
        f = (p - i).astype(np.float32)
        out[s:s + len(p)] = y[i] * (1 - f) + y[np.minimum(i + 1, len(y) - 1)] * f
    return out


def load_audio(path):
    """Read any audio/video file as 16 kHz mono float32: soundfile (wav, flac, mp3, ogg), else ffmpeg."""
    try:
        import soundfile as sf

        wav, sr = sf.read(path, dtype="float32", always_2d=True)
        return to_16k(wav.mean(1), sr)
    except Exception:
        pass
    import subprocess

    cmd = [os.environ.get("FFMPEG", "ffmpeg"), "-nostdin", "-v", "error", "-i", str(path), "-vn", "-ac", "1",
           "-ar", str(SR), "-f", "f32le", "-"]
    raw = subprocess.run(cmd, check=True, capture_output=True).stdout
    return np.frombuffer(raw, np.float32).copy()

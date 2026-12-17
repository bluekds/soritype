# Third-party notices

soritype's own code is under the MIT License (`LICENSE`). It ships or downloads the following.

## Shipped with soritype

| Component | Where | License |
|---|---|---|
| [Cohere Transcribe 2.0 nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) (`CohereLabs/cohere-transcribe-2.0-nano`) | `models/gpu_int8/`, `models/int8/` (Release zips and the full installer) | Apache License 2.0: `models/COHERE_MODEL_LICENSE.txt`, and `LICENSE.txt` + `NOTICE.txt` inside each model folder / zip |
| [Silero VAD](https://github.com/snakers4/silero-vad) v5 | `models/silero_vad.onnx` | MIT: `models/SILERO_VAD_LICENSE.txt` |

**Changes to the Cohere model.** The model is not retrained. They are converted to ONNX with the encoder and decoder split, and quantized:
- `gpu_int8`: int8 weight-only MatMulNBits (block 32) with fp16 activations. In the encoder, 1x1 convolutions are written as MatMul (same weights and math).
- `int8`: dynamic int8. The encoder FFN `down_proj` weights (all 24 layers) are kept in fp32.

`mel_filters.npy` and `vocab.json` are taken from the original model's processor and tokenizer.

## Downloaded at install time (not redistributed here)

`setup.ps1` downloads these from their official sources into the app folder. Each one is under its own license.

| Component | License |
|---|---|
| [uv](https://github.com/astral-sh/uv) | MIT or Apache-2.0 |
| Python 3.12 ([python-build-standalone](https://github.com/astral-sh/python-build-standalone)) | PSF License and bundled licenses |
| onnxruntime / onnxruntime-gpu | MIT |
| NVIDIA CUDA and cuDNN runtime wheels (NVIDIA PCs only, via `onnxruntime-gpu[cuda,cudnn]`) | NVIDIA software license agreements |
| numpy | BSD-3-Clause |
| soundfile (libsndfile) | BSD-3-Clause (libsndfile: LGPL-2.1) |
| sounddevice (PortAudio) | MIT |
| pystray | LGPL-3.0 |
| Pillow | MIT-CMU (HPND) |

## Not affiliated

soritype is not affiliated with or endorsed by Cohere, Silero, or NVIDIA.

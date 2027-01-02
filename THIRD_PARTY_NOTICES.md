# Third-party notices

soritype's own code is under the MIT License (`LICENSE`). It ships or downloads the following.

## Optional local translation

The app does not include these files. When you select Download on the Translation tab, soritype downloads them directly from the original distributors.

| Component | License and source |
|---|---|
| [llama.cpp b13368](https://github.com/ggml-org/llama.cpp/releases/tag/b13368), Windows x64 Vulkan and ARM64 CPU servers and libraries | [MIT](https://github.com/ggml-org/llama.cpp/blob/b13368/LICENSE), the llama.cpp contributors |
| LLVM OpenMP runtime (libomp), from the same packages | Apache License 2.0 with LLVM Exceptions, included as `translator/b13368/LICENSE-LLVM-OpenMP` |
| [Hy-MT3-1.8B](https://huggingface.co/tencent/Hy-MT3-1.8B-GGUF), Q4_K_M GGUF, copyright 2026 Tencent | [Apache License 2.0](https://huggingface.co/tencent/Hy-MT3-1.8B-GGUF/blob/02969629feae5b30a9c084179517a5de188f8862/LICENSE.txt), included as `translator/hy-mt3-1.8b/LICENSE.txt` |

## Windows Rust packages

The setup, update and portable packages include the following files. Notices are also available offline in `runtime/licenses/`.

| Component | License and files |
|---|---|
| [FLEURS](https://huggingface.co/datasets/google/fleurs), Google and FLEURS contributors (Conneau et al., 2022) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The executable includes Korean (ko_kr) test example 58 in full (6.90 s), converted to 16 kHz mono signed 16-bit PCM, and its Korean reference transcript for self-testing. For custom model checks it also includes these test recordings and transcripts (file stems, peak normalized to signed 8-bit mono PCM at 16 kHz): ar_eg 12945779759425741682, de_de 11498165301012528270, el_gr 10973279655103868562, en_us 14337122471415370884, es_419 10149016836336603986, fr_fr 11431212784065590790, it_it 10210638754804006465, ja_jp 12677001980660723842, nl_nl 13904817993179102423, pl_pl 10675572356349146003, pt_br 10719125899539802314, vi_vn 10970996098314274277, cmn_hans_cn 10144930991730701959. |
| ONNX Runtime 1.32.0 core and shared provider | MIT, `ORT-LICENSE` and `ORT-ThirdPartyNotices.txt` |
| PortAudio (non-ASIO x64 or ARM64 DLL from sounddevice) | MIT, `PortAudio-LICENSE.txt` ([upstream](https://github.com/PortAudio/portaudio/blob/master/LICENSE.txt)) |
| Rust standard library and linked crates | `COPYRIGHT-library.html`, `Rust-MIT.txt`, `Rust-Apache-2.0.txt`, `Rust-crates.txt` (generated from the locked Windows dependency graph) |
| Microsoft Visual C++ 2022 x64 or ARM64 app-local runtime | Unmodified MSVCP140.dll, MSVCP140_1.dll, VCRUNTIME140.dll and (x64 only) VCRUNTIME140_1.dll from Microsoft.VC143.CRT. [Visual Studio redistribution terms](https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution) apply. |

On x64, optional GPU downloads include the ORT CUDA provider and NVIDIA CUDA runtime, cuBLAS and cuDNN. Their license files accompany the selected DLLs in `runtime/<version>/win-x64-gpu/licenses/`. The online installer downloads one public ASR model. Its license and notices stay next to the model.

## Models

| Component | Where | License |
|---|---|---|
| [Cohere Transcribe 2.0 nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) (`CohereLabs/cohere-transcribe-2.0-nano`) | `models/gpu_int8/`, `models/int8/`, `models/int4/` (Hugging Face or GitHub Release zips) | Apache License 2.0: `models/COHERE_MODEL_LICENSE.txt`, and `LICENSE.txt` + `NOTICE.txt` inside each model folder / zip |
| [Silero VAD](https://github.com/snakers4/silero-vad) v5 | `models/silero_vad.onnx` | MIT: `models/SILERO_VAD_LICENSE.txt` |

**Changes to the Cohere model.** The model is not retrained. They are converted to ONNX with the encoder and decoder split, and quantized:
- `gpu_int8`: int8 weight-only MatMulNBits (block 32) with fp16 activations. In the encoder, 1x1 convolutions are written as MatMul (same weights and math).
- `int4`: both graphs use symmetric 4-bit MatMulNBits (block 128, accuracy_level=4), with 1x1 convolutions converted to matrix multiplications.
- `int8`: dynamic int8. The encoder FFN `down_proj` weights (all 24 layers) are kept in fp32.

`mel_filters.npy` and `vocab.json` are taken from the original model's processor and tokenizer.

## Optional Python tools

`setup.cmd -PythonTools` downloads these from their official sources into the app folder. Each one is under its own license.

| Component | License |
|---|---|
| [uv](https://github.com/astral-sh/uv) | MIT or Apache-2.0 |
| Python 3.12 ([python-build-standalone](https://github.com/astral-sh/python-build-standalone)) | PSF License and bundled licenses |
| onnxruntime / onnxruntime-gpu | MIT |
| NVIDIA CUDA and cuDNN runtime wheels (NVIDIA PCs only, via `onnxruntime-gpu[cuda,cudnn]`) | NVIDIA software license agreements |
| numpy | BSD-3-Clause |
| soundfile (libsndfile) | BSD-3-Clause (libsndfile: LGPL-2.1) |
| sounddevice (PortAudio) | MIT |

## Not affiliated

soritype is not affiliated with or endorsed by Cohere, Moonshine AI, Silero, or NVIDIA.

## Moonshine tiny-ko

This Moonshine AI Model is licensed under the Moonshine AI Community License, Copyright © Moonshine AI Ltd. All Rights Reserved
Powered by Moonshine AI

Original model: moonshine-ai/moonshine-tiny-ko
ONNX conversion by onnx-community: onnx-community/moonshine-tiny-ko-ONNX@44c7077f359e1360d34cf288d69742b17135ce50
soritype distributes the fp32 ONNX weights without modification.

See MOONSHINE-LICENSE.txt for the Moonshine AI Community License.

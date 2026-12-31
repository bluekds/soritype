# SoriType advanced guide

[한국어](ADVANCED.md) · **English**

This guide covers installation from the repository, the file and microphone transcription scripts, and command-line options. If you are new to SoriType, we recommend the installer in the [README](../README.md).

- [Dictation language](#dictation-language-1100)
- [Speak and translate](#speak-and-translate-1140)
- [Files and folders](#files-and-folders)
- [Installing from the repository](#installing-from-the-repository-windows)
- [Transcribing files and microphone input](#transcribing-files-and-microphone-input)
- [Command-line options for the dictation app](#command-line-options-for-the-dictation-app)
- [Logs and diagnostics](#logs-and-diagnostics)
- [Performance](#performance)
- [Building the installer](#building-the-installer)

## Dictation language (1.10.0)

Choose a language in **Settings → Dictation → Language**. In `settings.json`, set the code in `"language": "ko"` to one of ar, de, el, en, es, fr, it, ja, ko, nl, pl, pt, vi, zh. To change it for one run, use a command such as `soritype.exe --lang ja`. SoriType does not detect the language automatically.

Right-click the tray icon and choose **Dictation language**. In **Settings → Shortcuts**, assign **Switch language** to alternate between your last two languages. It is off by default and unavailable in console mode.

The app saves `language` and `previous_language` together when you switch. If you started with `--lang ja` and then chose English, the previous language is Japanese. If you change the language while recording, SoriType uses the new language for that recording.

SoriType starts in Korean when you upgrade from 1.9.x or earlier or load an older settings file. It also keeps Korean if it finds an existing installation but cannot read its version.

On a new installation, SoriType selects Korean if Korean appears in the Windows user language list, preferred UI language list or keyboard layouts, or if the regional format is Korean. Otherwise it uses the Windows display language. If it cannot read that language, it uses the first preferred UI language. Both Simplified and Traditional Chinese use `zh`. Unsupported languages default to `en`.

If the settings file is temporarily unreadable, SoriType tries 3 more times. If that fails, it uses the language it read at startup or falls back to Korean. If the first save fails, SoriType saves the initial language the next time it saves settings or records an update check. It does not save a command-line override. Once saved, the language stays the same even if you change the Windows language. Korean dictation (`ko`) uses the Korean interface (**설정 → 받아쓴 글 → 받아쓰기 언어**). All other languages use the English interface (**Settings → Dictation → Language**).

Tiny supports Korean only. Switch to Standard or Light before choosing another language. If Tiny is the saved model, SoriType checks the language after applying any command-line override. It keeps Tiny for Korean and uses Standard for other languages. If you explicitly specify conflicting language and model size options, the app stops. Use `--lang ko` or `--model-size standard`. If you specified a Tiny folder directly, choose another model folder or select Korean.

For languages other than Korean, **Remove fillers and repeats** uses the clean mode of the model. `--no-clean` uses verbatim mode. The replacement list works in all languages. A rule with a blank right side deletes text only when cleanup is on. For Japanese and Chinese, rules delete matches even within words. SoriType adds no spaces between segments or at the end in these two languages. For other languages, rules delete words separated by spaces or punctuation. Outside Korean, SoriType cleans up spaces, duplicate commas and repeated sentence-ending punctuation only where a rule deleted text. It preserves spaces before punctuation elsewhere.

## Speak and translate (1.14.0)

The [README](../README.md#speak-and-translate) explains how to use it.

- **Settings:** `translate_to` is the code of the language to translate to (default `en`), and `translate_keys` is the translation key (default `[]`, off). SoriType ignores the translation key if it is the same as the hold-to-talk key, or as a toggle or switch language shortcut that uses only one key. It does not work with `--console`.
- **Glossary:** `translations.txt` in the app folder. Write one `left => right` pair per line. If your words contain the left side, SoriType tells the model to use the right side, and the reverse. It uses up to 20 pairs at a time, and changes apply from the next translation. The model may not always follow them.
- **Files:** The llama.cpp program and the model are in `translator\` in the app folder. SoriType checks their size and SHA-256 when it downloads them. Click **Delete** in the **Translation** tab to remove them.
- **How it runs:** SoriType starts `llama-server.exe` as a separate process when you start recording with the translation key. It accepts connections only from this PC (127.0.0.1), and translation requests need a key that is created each time it starts. It stops after 10 minutes without use or when you quit the app.
- **Device:** If speech recognition runs on an NVIDIA GPU and more than 2.4 GB of GPU memory is free, translation also uses the GPU. Otherwise it uses the CPU. If it used the CPU because GPU memory was low, SoriType checks the GPU again when you translate after a break of more than 2 minutes. If the GPU fails to start or to translate, SoriType uses the CPU until you restart the app. The **Translation** tab shows the device used last, for example Ready · GPU.

## Files and folders

The dictation app is `soritype.exe`. The source code is in `rust/src/`, the required DLLs and notices are in `runtime/`, and the speech recognition models are in `models/`. SoriType saves settings in `settings.json` and the replacement list in `replacements.txt`.

## Installing from the repository (Windows)

1. Run `git clone https://github.com/bluekds/soritype`, then run `.\setup.cmd` in the cloned folder. Setup downloads the portable ZIP for this version from GitHub Releases, checks its size and SHA-256 against `installer/portable.json` and extracts it. It selects the x64 or ARM64 build for Windows 10/11. On Snapdragon PCs, use the native ARM64 build (CPU). Testing on a real Snapdragon PC is still in progress. Please report any problems.
2. If the model is missing, `setup.cmd` downloads it. For public models, it tries [Hugging Face](https://huggingface.co/bluekds/cohere-transcribe-2.0-nano-onnx) first, then [GitHub models-v2](https://github.com/bluekds/soritype/releases/tag/models-v2) if needed.
3. Run `.\run_dictate.cmd` or `.\soritype.exe`. Run `.\setup.cmd` once after each repository update.

Setup keeps the settings, replacement list and models from the Python version. If the SoriType startup entry points to `dictate.py` in this folder, setup changes it to start the new app. It leaves `.tools`, `.python` and `.venv` in place.

| setup.cmd option | Usage |
|---|---|
| `-PortableZip PATH` | Use a local ZIP for this version and architecture. Setup applies the same checks as for a download. For local builds, `installer/build.ps1 -Arch both` updates the manifest. |
| `-Models PATH` | Specify an `int8` or `gpu_int8` folder or ZIP, or a parent folder containing them. You can also pass just the path as the first argument. |
| `-ModelRepo user/repo`, `-ModelRevision REVISION` | Add and select a custom model. You cannot combine this with `-Models`. |
| `-StartMenu`, `-Desktop`, `-Autostart` | Create a Start menu shortcut, create a desktop shortcut or start the app with Windows, respectively. Setup updates existing entries that point to this repository even without these options. Existing shortcuts keep their names. New shortcuts use **SoriType**, or **soritype 받아쓰기** if the Windows display language is Korean. |
| `-Stop` | Stop only the app running from this folder, then exit. |
| `-Log FILE` | Append the setup log to the specified file. |
| `-PythonTools` | Also install a Python 3.12 environment for the file and microphone tools and for fine-tuning preparation. |

For an offline installation, run `.\setup.cmd -PortableZip ".\soritype-portable-1.13.0-x64.zip" -Models ".\int8.zip"`. For ARM64, use `soritype-portable-1.13.0-arm64.zip`. NVIDIA libraries and Python packages may require separate downloads.

### Using a model you trained (Hugging Face)

Follow the [fine-tuning guide](../finetune/README.en.md) for one language at a time. The app tests a model in its training language and uses Korean for unmarked packs. You can still dictate in another language.

Since 1.9.0, **Settings → Models** shows the current model and device. Under **Add a model**, use **Folder…** to select `work\models\run1` or a single `int8` or `gpu_int8` folder. Use **ZIP…** to select `int8.zip` or `gpu_int8.zip`. For **Hugging Face…**, enter `user/repo` and a revision (default `main`). You can rename the model using Korean characters. Only add files from sources you trust.

SoriType checks which packs work on this PC and shows the download size. **Cancel** removes the temporary files. After checking the files and testing speech recognition on audio, the app selects the model. It restarts once recording and text insertion finish. With only a CPU pack, it uses the CPU. With only a GPU pack, it uses a supported NVIDIA GPU. If both are available, you can choose the device. ARM64 uses only the CPU pack. To remove the active model, first apply another model. Then select the model to remove and click **Remove model**.

Public repositories need no token. The app looks for credentials in this order.

1. `HF_TOKEN`
2. The file specified by `HF_TOKEN_PATH`
3. `%HF_HOME%\token`
4. `%USERPROFILE%\.cache\huggingface\token`

If credentials are available, you can select **Use another token** and enter it in the masked field. The app does not save the token. It keeps the token on redirects only within `https://huggingface.co`. After a redirect to another host, it stops sending the token even if redirected back. For custom models, **Mic and startup → Copy diagnostics** includes only the source type. It omits the model name, repository, path and token.

To add a model from the command line in the repository, run `.\setup.cmd -ModelRepo user/repo -ModelRevision v2`. If you used the installer, run `.\runtime\setup.cmd -ModelRepo user/repo` in the installation folder (default `%LOCALAPPDATA%\Programs\soritype`). If you upgraded from 1.5.0, the root `setup.cmd` is for the older Python version. On a fresh installation, you can also use the root `setup.cmd`.

- The repository must contain the pack you need, `onnx/gpu_int8.zip` or `onnx/int8.zip`. Create the packs with `finetune\export_model.py <name> --zip`. Each ZIP contains `encoder.onnx`, `decoder.onnx`, `mel_filters.npy` and `vocab.json` in a `gpu_int8/` or `int8/` folder.
- If the repository contains `SHA256SUMS.txt` (format `<sha256>  onnx/gpu_int8.zip`), setup checks the downloaded ZIP against it.
- `-ModelRevision` accepts a tag, branch or commit (default `main`). Tag each version to make it easier to return to an older model.
- For a private repository, sign in to Hugging Face on that PC (`hf auth login`) or set the `HF_TOKEN` environment variable. Keep the token off the command line. Setup sends it only to huggingface.co.
- You can also add a folder or ZIP with `setup.cmd -Models "D:\Downloads"`. The app registers and selects the prepared pack the next time it starts.

## Transcribing files and microphone input

Both scripts support all 14 languages. They default to Korean independently of app settings. Try `transcribe.py talk.wav --lang en` or `live.py --lang ja`. Speech and pauses determine SRT timing regardless of punctuation.

By default, the scripts use the custom model identified by `custom_model` in `settings.json`. If none is selected or the model is unavailable for the device, they look for the original Standard model. If it is missing, download Standard in **Settings → Models**. A folder specified with `--model` takes precedence.

Run `.\setup.cmd -PythonTools` in the repository. Then replace `python` below with `.\run.cmd` from the repository folder, as in `.\run.cmd transcribe.py recording.mp4`.

```powershell
python transcribe.py recording.mp4                # Auto: gpu_int8 with an NVIDIA GPU, otherwise CPU int8
python transcribe.py a.wav b.m4a --device cpu     # Do not use the GPU
python transcribe.py recording.mp4 --out results  # By default, save next to each input file
python live.py                                    # Dictate into the microphone. Press Ctrl+C to stop
python live.py --out notes.txt                    # Append finalized sentences to a file
python live.py --list-devices                     # List microphones. Select one with --mic N
```

Additional options

- `--threads N` sets the CPU thread count. The default is half the logical cores, up to 8.
- `--device dml` uses DirectML (experimental). Install `onnxruntime-directml` separately.
- `live.py --silence 0.8` sets the pause in seconds before a sentence becomes final. The default is 0.6 seconds.
- `live.py --interval 1.0` sets the interval in seconds between partial transcriptions. Increase it if your laptop CPU struggles to keep up.
- `live.py --threshold 0.6` sets the speech detection threshold. Raise it if the script mistakes noise for speech.

## Command-line options for the dictation app

On x64, if you specify only `--model` for Standard, SoriType tries the GPU libraries first if they are ready. When using a CPU model folder (`int8`), add `--device cpu` as usual. Without GPU libraries, the app runs on the CPU even if you omit this option. If you have a supported NVIDIA driver and GPU, the app shows GPU setup instructions once. If you specify `--device cuda` and the libraries are missing, the app shows instructions and exits. Run it once without arguments to set up the GPU, or use `--runtime` to specify the GPU DLL folder.

```powershell
.\soritype.exe --show-settings
.\soritype.exe --device cpu
.\soritype.exe --device cpu --model ".\finetune\work\models\run1\int8"
```

| Option | Description |
|---|---|
| `--key A5` | Hold-to-talk key in hexadecimal virtual-key codes (A5 = Right Alt). Default `A2` (Left Ctrl). Use `A3,19` for Right Ctrl or the Hanja key on Korean keyboards. |
| `--toggle A2+5B,5C` | Toggle shortcut. Default Left Ctrl + Win. Separate key groups with `+`. Use `off` to disable it. |
| `--hold 0.4` | Seconds to hold the key before listening starts. Default 0.3. |
| `--mic N` | Select a microphone. Use `--list-devices` to find its number. |
| `--type` | Type the text instead of pasting it. Leaves the clipboard untouched. |
| `--restore-delay 1.5` | Seconds to wait after pasting before restoring the clipboard. Default 0.45. |
| `--lang en` | Set the dictation language for this run only. Overrides `settings.json` without saving the change. |
| `--no-clean` | Turn off removal of fillers and repeats. |
| `--no-space` | Do not add a space at the end. |
| `--verbose` | Also show transcribed text in the console. |
| `--log dictation.txt` | Save transcribed text to a file. |
| `--device cpu` or `--device cuda` | Select the CPU or NVIDIA GPU. ARM64 supports only the CPU. The app treats `dml` as CPU. |
| `--model-size standard\|light\|tiny` | Choose Standard, Light or Tiny for this run. |
| `--model DIR`, `--threads N` | Specify a model folder and the CPU thread count. |
| `--models DIR`, `--runtime DIR` | Specify the parent folder for models and the DLL folder. |
| `--settings FILE`, `--replacements FILE` | Set the paths to the settings file and replacement list. |
| `--autostart on` or `off` | Enable or disable startup with Windows. |
| `--show-settings`, `--console` | Open Settings or run in console mode. |
| `--help`, `--version` | Show help or the version number. |

Click the tray icon to open Settings. SoriType saves shortcuts, microphone selection and other choices in `settings.json`. Command-line options take precedence.

### Choosing a model size

Since 1.9.0, SoriType keeps public model folders intact and stores custom models in `models\custom\<id>\`. The `model.json` file contains the display name and source. Each device folder contains `SOURCE.txt`. On first launch, SoriType looks for `SOURCE.txt` in the existing `int8` and `gpu_int8` folders and moves custom models. It selects a migrated model only if the PC was using Standard and a custom pack exists for the preferred device. Packs from the same repository and revision form one model. If you previously overwrote the original, you need to download it once when you first select it.

If you go back to 1.8.0, that version cannot recognize custom model folders and may download the original again. Saving settings clears your custom model selection.

In `settings.json`, `custom_model` is the custom model ID. If it is missing or invalid, SoriType uses `model_size` to select an original model. Both `--model DIR` and `--model-size` override the saved custom model.

Since 1.7.0, `model_size` in `settings.json` accepts `standard` (default), `light` or `tiny`. A missing key or invalid value selects Standard. Use `--model-size standard|light|tiny` to override the setting for one run. For example, run `soritype.exe --model-size light` or download Tiny in advance with `soritype.exe --fetch --models C:\soritype\models --device cpu --model-size tiny`.

| Value | Model and folder | Total file size | Character error rate | Time for 5 s of speech | Memory (idle / peak) |
|---|---|---:|---:|---:|---:|
| standard | Cohere `int8` or NVIDIA `gpu_int8` | 897.96 MB | 4.38% | 96.2 ms | 983 / 1,186 MB |
| light | Cohere q4-128-a4 `int4` | 453.03 MB | 4.39% | 161.5 ms | 567 / 773 MB |
| tiny | Moonshine tiny-ko fp32 `moonshine_tiny` | 112.93 MB | 8.61% | 107.3 ms | 294 / 319 MB |

Measurements used an i7-13700KF CPU and the default thread counts (8 for the encoder and 4 for the decoder, 8/8 for Tiny) on 2026-12-19.

- **Error rate** is the aggregate character error rate (CER) over the first 300 samples of the Korean FLEURS test set, excluding spaces and symbols. Standard and Light used the original audio. Tiny scored 8.61% after voice activity detection (VAD) trimmed leading and trailing silence as in the app. It scored 8.78% on the original audio with the segmentation rules in the app. With 4 CPU threads, each model produced the same 300 outputs as with its default thread counts.
- **Latency** is the median of 20 runs on the first 5 seconds of the first recording after 3 warm-up runs. It excludes model loading, speech detection and text insertion.
- **Memory** is the median private working set over 3 runs (the Memory column in Task Manager). The process ran only the engine and speech detection. Idle memory was measured 10 seconds after transcribing about 30 seconds of speech. Peak memory was measured while transcribing a 5-second clip 5 times and a roughly 30-second clip once. These figures exclude the rest of the app (tray, windows and microphone).
- File sizes cover uncompressed CPU inference files.

Tiny generates up to 16 tokens per second, including the start token. It processes up to 24 seconds of audio in one pass. For longer audio, it splits at the longest pause between 8 and 24 seconds, leaving at least 3 seconds at the end. If there is no pause, it chooses the quietest 20 ms interval. It checks each segment separately for silence. It recognizes short phrases even when the volume changes little. It discards incomplete UTF-8 byte sequences. Tiny spells out numbers in Korean, uses little punctuation and may cut off the end of short, fast phrases.

Light uses MatMulNBits for the CPU. Tiny uses a merged decoder tested on the CPU. Neither downloads the CUDA runtime even with `--device cuda`. In **Settings → Models**, choose a size and click **Apply** to check the required pack. Only if files are missing, review the size and click **Download**. Once the pack is ready, the app restarts automatically when the current dictation ends. If you cancel the download or it fails, the app keeps the current model. Switching back to Standard preserves the previous device setting. Automatic selection prefers the GPU if both a usable GPU and a GPU model are available. Custom models with `SOURCE.txt` work only with Standard.

`--model DIR` takes precedence over the size selection. Cohere uses `encoder.onnx`, `decoder.onnx`, `mel_filters.npy` and `vocab.json`. A folder runs on the CPU if the SHA-256 of its `NOTICE.txt` matches the distributed Light pack and it has no `SOURCE.txt`. For a Cohere folder you quantized yourself, add `--model-size light` to display it as Light and run it on the CPU. The saved size does not apply to an explicitly specified folder. Moonshine always runs on the CPU and uses `tokenizer.json`, `encoder_model.onnx` and `decoder_model_merged.onnx`. Both ONNX files can also go in an `onnx` subfolder. The diagnostic command `--self-test` also accepts `--model-size`.

**Powered by Moonshine AI** · The [Moonshine AI Community License](../installer/MOONSHINE-LICENSE.txt) applies to Tiny. Both the installed and portable versions include `runtime/licenses/MOONSHINE-LICENSE.txt`.

## Logs and diagnostics

- With `--log FILE`, the app appends timestamps and transcribed text to the file. Check for personal information before sharing it.
- Specify a log file with `/LOG="PATH"` for the installer or `-Log "PATH"` for `setup.cmd`. Neither automatically updates `setup.log` from the Python version.
- In the app folder, run `.\soritype.exe --self-test --device cpu --runtime .\runtime --models .\models` to check the CPU model and runtime. GPU setup failures may leave a record in `runtime\<version>\gpu-failed`. Use `--list-devices` to list devices.

## Performance

Recognition time depends on the length of the recording, the CPU thread count and the GPU. On x64, an NVIDIA GPU requires a supported driver, a GPU model and CUDA libraries. To use the CPU as well, install the `int8` model.

**Test conditions**

- **Accuracy** used the first 300 sentences of the Korean [FLEURS](https://huggingface.co/datasets/google/fleurs) test set. CER excludes spaces and punctuation.
- **Speed** is the median of 20 runs on one 5-second recording after 4 warm-up runs. It includes mel feature extraction, encoding and decoding. It excludes recording, speech detection and text insertion.
- **Test PC** used an RTX 4090 + i7-13700KF and onnxruntime 1.32 in 2026-12. The comparison with 1.5.0 (Python) used the same PC.

| Device / model | FLEURS CER | 5 s of speech | 1.5.0 Python (reference) |
|---|---:|---:|---:|
| RTX 4090, `gpu_int8` | 4.46% | 39 ms | 43 ms, CER 4.46% |
| i7-13700KF CPU, `int8`, 8 threads | 4.38% | 92 ms | 94 ms, CER 4.46% |

**Whole app (1.5.0 Python ↔ 1.6.0 Rust, same PC)**

A simulated microphone played 5 seconds of publicly available speech. The table shows the median time from key release until text appeared in the input field (20 trials × 5 runs per app). Speech detection trims leading and trailing silence before recognition, so this time can be shorter than the engine time above.

| | 1.5.0 Python | 1.6.0 Rust |
|---|---:|---:|
| GPU, keep GPU awake while recording (default) | 69 ms | 52 ms |
| GPU, keep awake off (on battery) | 143 ms | 130 ms |
| CPU (`int8`) | 95 ms | 88 ms |
| App startup time, GPU / CPU | 2.4 s / 1.9 s | 1.8 s / 1.4 s |
| Committed memory, CPU idle / peak while recording | 1.7 GB / 2.2 GB | 1.0 GB / 1.0 GB |
| Thread count (CPU) | 47 | 17 |

Measurements used `rust/tests/app_compare.py` on an RTX 4090 + i7-13700KF on 2026-12-19. See the [app comparison notes](../rust/STAGE3.md#앱-비교-기록-2026-12-19) (in Korean).

- **Memory** after transcribing the public recording and waiting 10 seconds was about 0.1 GB of RAM (working set) on GPU and about 1.0 GB on CPU. GPU memory use was about 1.0 GB. These figures are slightly lower than in 1.5.0. After 60 seconds of inactivity, the app reduces its working set further.
- **Quantization**
  - The GPU uses int8 weights (MatMulNBits) and fp16 computation. Accuracy and speed match fp16. GPU memory use and model size are about 60% of the fp16 values.
  - CPU `int8` keeps 48 encoder FFN `down_proj` layers in fp32. Using int8 throughout raised FLEURS CER from 4.7% to 6.0%. For example, the model spelled out numbers in Korean.
- **Intel and AMD GPUs** are unused because DirectML tests produced incorrect output with fp16 and ran slower than the CPU with fp32.
- For test methods and raw results, see the [engine comparison](../rust/STAGE1.md) (in Korean) and [memory measurements](../rust/MEMORY.md) (in Korean).

## Building the installer

For the build environment and reproducibility checks, see [Windows x64 and ARM64](../rust/ARM64.md) (in Korean). Build the Python installer from the `v1.5.0` tag. To repeat the Python comparison tests, check out that tag separately and set `SORITYPE_PYTHON_BASELINE` to its path.

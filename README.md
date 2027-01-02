<div align="center">

<img src="assets/tray_idle.png" width="72" alt="soritype icon">

# SoriType (소리타이프)

**Speak, and the text appears at your cursor.**

Dictation in 14 languages for Windows · Runs entirely on your PC, no internet needed · Free · Open source

**[14 dictation languages](#languages)**<br>English · Korean · Japanese · Chinese · Spanish · French · German<br>Italian · Portuguese · Dutch · Polish · Greek · Vietnamese · Arabic

**English** · [한국어](README.ko.md)

[![release](https://img.shields.io/github/v/release/bluekds/soritype)](https://github.com/bluekds/soritype/releases/latest) [![license](https://img.shields.io/github/license/bluekds/soritype)](LICENSE) ![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6)

[**⬇ Download (Windows)**](https://github.com/bluekds/soritype/releases/latest/download/soritype-setup.exe) · [Release notes and other files](https://github.com/bluekds/soritype/releases/latest)

</div>

<p align="center"><img src="assets/demo/demo-en.gif" width="800" alt="In a notes window, the speaker holds Left Ctrl, dictates a meeting update in English and releases the key, and the sentence appears at the cursor. The speaker then turns dictation on and off with Left Ctrl + Win to add a second sentence."></p>

> Choose your language in **Settings → Dictation → Language**. Korean dictation switches the interface to Korean. To switch back, open **설정 → 받아쓴 글 → 받아쓰기 언어** and select **영어 (English)**.

## Who it is for

- People who want to write **long emails, messages and documents quickly**
- People whose wrists hurt, or who find **typing difficult**
- People who want to **capture meeting notes and ideas by voice**
- People who **do not want their voice sent to an outside server**

## Features

| | |
|---|---|
| 🔒 **Stays on your PC** | Your voice is never sent over the internet. All recognition happens on your PC; the internet is used only to download the model and required components, and to check for and install updates. |
| ⌨️ **Works in any app** | Notepad, your browser, Word, chat apps: the text goes wherever the cursor is. |
| ⚡ **Fast** | Recognizes 5 seconds of speech in 0.04 seconds on an RTX 4090, and in about 0.1 seconds on a CPU (i7-13700KF). No GPU required. |
| 🧹 **Clean output** | Removes fillers and stuttered repeats, and fixes words it often gets wrong with a replacement list. Outside Korean, the model does the cleanup and results vary by language. |
| 🌐 **Speak and translate** | Hold the translation key while you speak, and SoriType inserts the translation. It works between all 14 languages, and translation also stays on your PC. It is off by default ([how to use it](#speak-and-translate)). |

## Getting started

Requires Windows 10/11 (x64 or ARM64) and a microphone. No GPU required ([requirements and performance](#requirements-and-performance)).

**1. Download**: Get [**soritype-setup.exe**](https://github.com/bluekds/soritype/releases/latest/download/soritype-setup.exe) (about 22 MB, latest version). It is the same file as `soritype-setup-<version>.exe` on the [Releases](https://github.com/bluekds/soritype/releases/latest) page. The `update` file is for PCs that already have SoriType installed.

**2. Install**: Run the downloaded file. Administrator rights are not needed.
- If a "Windows protected your PC" window appears, click **More info → Run anyway**. It appears because the program is not signed.
- If Windows Security blocks `soritype.exe` and setup cannot finish, see [Use it without installing](#use-it-without-installing-portable) below.
- The installer downloads the speech recognition model and required components. The first install takes a few minutes and downloads about 560 MB for the CPU, or up to 1,448 MB for an NVIDIA GPU. ARM64 PCs such as Snapdragon laptops use the same installer and run on the CPU. If you run into a problem, please report it in [Issues](https://github.com/bluekds/soritype/issues).

**3. Use**: When installation finishes, the app starts by default and "Ready" appears at the bottom of the screen. A microphone icon appears at the right end of the taskbar (if you do not see it, click **^**). After that, start it from **SoriType** in the Start menu. Korean installations use **soritype 받아쓰기**. By default, it starts automatically with Windows.

### Use it without installing (portable)

Use this if Windows Security blocks the installer, or if you prefer not to install.

1. Download `soritype-portable-<version>-x64.zip` from [Releases](https://github.com/bluekds/soritype/releases/latest). For ARM64 PCs such as Snapdragon laptops, download `soritype-portable-<version>-arm64.zip`.
2. Extract everything into a new folder and run `soritype.exe`. If a "Windows protected your PC" window appears, click **More info → Run anyway**.
3. The speech recognition model is not included. Right-click the microphone icon on the taskbar, open **Settings → Models** and click the button that shows the model size (about 560 MB for the CPU).

The portable version does not add a Start menu entry and cannot update itself. To update, close the app and extract the new ZIP over the same folder. Your settings and models are kept.

## How to use

Click where you want the text so that the cursor is there, then use whichever method you prefer.

| | Short dictation: **hold** | Long dictation: **toggle** |
|---|---|---|
| Start | Hold **Left Ctrl** | Press **Left Ctrl + Win** once |
| Speak | Speak while holding the key | Release the keys and speak |
| Finish | Release the key to insert the text | Press **Left Ctrl + Win** again |
| Cancel | While holding, also press **Shift** | **Esc** |

A small indicator appears at the bottom center of the screen.

| Indicator | Meaning |
|---|---|
| 🔴 Listening 3.2s ▬▬▬ | Recording (the bar shows your voice level) |
| 🟠 Transcribing… | Converting speech to text |
| 🟢 Text inserted | Done |

> 💡 Left Ctrl works as a normal Ctrl key when you tap it briefly or use it with another key or the mouse, as in Ctrl+C or Ctrl+click. If you updated from 1.12.1 or earlier, your current key stays (it was Right Ctrl by default). You can change it in **Settings → Shortcuts**. Each recording can last up to 2 minutes; after 2 minutes, SoriType transcribes what you have said so far.

Was the cursor in the wrong place? Right-click the microphone icon, open **Copy recent dictation** and choose the text to copy it to the clipboard. Then click where you want it and press Ctrl+V. The list keeps the last 10 texts and is cleared when you quit the app.

### Speak and translate

SoriType can translate what you say before inserting it. For example, you can speak Korean and insert English. This is off by default.

1. In the **Translation** tab of the settings window, click **Download** to get the translation model (about 1.4 GB, only once).
2. Choose the language under **Translate to** and a **Translation key**. The key must be different from your hold-to-talk key.
3. Hold the translation key, speak and release it. The translation goes where the cursor is, and your original words appear briefly at the bottom of the screen.

- If **Translate to** is the same as your dictation language, SoriType translates into the dictation language you used before. For example, if you switch from Korean to English dictation, what you say in English is inserted in Korean.
- **Translations can be wrong.** Check idioms, sentences without a subject, times and numbers with extra care. Korean and English have been checked the most, and Greek is the weakest.
- For terms that must be translated a certain way, click **Open glossary** and add a line such as `풀 리퀘스트 => pull request`.
- Do not move the cursor or switch chats while SoriType is translating. The text can go where the cursor is when the translation finishes.
- If translation fails, SoriType puts the original text on the clipboard. Press Ctrl+V to paste it.
- A typical sentence takes 0.1 seconds on an RTX 4090 and less than 1 second on a CPU (i7-13700KF). If you speak for more than a minute, a CPU can take more than 10 seconds.
- If dictation runs on an NVIDIA GPU and more than 2.4 GB of GPU memory is free, translation also uses the GPU. Otherwise it uses the CPU. The **Translation** tab shows the device used last, for example Ready · GPU.
- SoriType uses about 1.7 GB of extra memory only while it translates, and frees it after 10 minutes without use.
- On ARM64 PCs, translation runs on the CPU. A typical sentence took less than 1 second on a Snapdragon X Elite.

## Settings

**Click** the microphone icon on the taskbar to open the settings window. You can also right-click the icon and choose **Settings…**, or run the app from the Start menu again while SoriType is running. Changes apply and are saved immediately.

| Tab | Settings |
|---|---|
| **Shortcuts** | **Hold-to-talk** key: Left Ctrl (default), Right Ctrl (or the Hanja key), Right Alt (or the Han/Yeong key), Right Shift, Scroll Lock or Pause; or choose **Set shortcut…** and press the key you want<br>**Toggle** key: Left Ctrl + Win (default), Right Ctrl + Win, your own key (one key or a two-key combination), or off<br>**Switch language** (off by default) lets you assign one key or a pair of keys to switch between your last two languages.<br>**Keyboard type**: matters only when you use the Korean Han/Yeong (한/영) or Hanja (한자) key as a shortcut. Usually, leave it on automatic. |
| **Dictation** | Language, remove fillers and repeats, add a space at the end, insertion method (paste or type), open the replacement list |
| **Mic and startup** | Microphone to use, start with Windows, copy diagnostic information |
| **Updates** | New version notifications (checked once a day; can be turned off), check now, update |
| **Models** | View and change the model and recognition device; add or remove your own models |
| **Translation** | Language to translate to, translation key, download or delete the translation model, open the glossary |

Use **Replacements** to fix words SoriType often gets wrong, or to remove phrases you tend to say out of habit. It takes effect as soon as you save it. You can also open it from the icon's right-click menu.
```
open eye => OpenAI
you know =>
```
Each line turns what was recognized (left) into what you want (right). Leaving the right side empty removes the phrase (when **Remove fillers and repeats** is on). Here, “open eye” becomes “OpenAI” and “you know” is removed. Japanese and Chinese have no spaces between words, so a short entry is also removed inside longer words.

## Good to know

- SoriType supports 14 dictation languages ([languages](#languages)), and it runs on Windows 10 and 11 only.
- Because the program is not signed, Windows shows a protection window the first time you run it, and some antivirus software may warn about it ([FAQ](#faq)).
- It cannot type into windows running as administrator. In that case, the text is placed on the clipboard.
- Each recording can last up to 2 minutes.
- On ARM64 (Snapdragon and others), the portable version has been confirmed to run. The installer is still being tested.

## Languages

SoriType supports **14 dictation languages**. It does not detect the language automatically. Choose the language you speak in **Settings → Dictation → Language**. You can also right-click the microphone icon and choose **Dictation language**.

After you choose another language, you can use **Switch language** in **Settings → Shortcuts** to go back and forth.

- **First language:** A new installation follows Windows. It starts in Korean if your language list, keyboard layouts or regional format include Korean. Otherwise it uses your Windows display language, or English if that language is not supported. Upgrades from 1.9.x or earlier stay in Korean.
- **Interface language:** The interface is in Korean for Korean dictation and in English for all other languages. It switches right away.
- **Models:** Standard and Light support all 14 languages. Tiny supports Korean only.

The table shows error rates on 300 sentences per language, read aloud, from the public [FLEURS](https://huggingface.co/datasets/google/fleurs) data. Lower is better. CER counts characters and WER counts words, so do not compare one with the other. Expect more errors with very short phrases or casual conversation. The Korean value differs slightly from the performance table below because the scoring is a little different.

| Language | Metric | Standard CPU | Standard GPU | Light |
|---|---|---:|---:|---:|
| English (en) | WER | 4.70% | 4.70% | 4.65% |
| Korean (ko) | CER | 4.43% | 4.48% | 4.43% |
| French (fr) | WER | 5.28% | 5.23% | 5.50% |
| German (de) | WER | 4.04% | 4.00% | 4.04% |
| Italian (it) | WER | 2.22% | 2.22% | 2.39% |
| Spanish (es) | WER | 2.69% | 2.69% | 2.63% |
| Portuguese (pt) | WER | 4.15% | 4.17% | 4.45% |
| Greek (el) | WER | 7.96% | 7.93% | 8.21% |
| Dutch (nl) | WER | 4.92% | 4.95% | 5.12% |
| Polish (pl) | WER | 5.96% | 5.96% | 6.38% |
| Chinese (Mandarin) (zh) | CER | 9.10% | 9.06% | 9.46% |
| Japanese (ja) | CER | 4.20% | 4.32% | 4.37% |
| Vietnamese (vi) | WER | 5.98% | 6.03% | 5.81% |
| Arabic (ar) | WER | 11.33% | 11.30% | 11.40% |

## Requirements and performance

Requires Windows 10/11 (x64 or ARM64) and a microphone. On x64, it runs on a supported NVIDIA GPU or on the CPU; on ARM64, it runs on the CPU.

### Choosing a model size

Most people should keep **Standard**. If memory or storage is tight, choose **Light** (about the same accuracy as Standard, but a little slower). If that is still too heavy, choose **Tiny** (the lightest, but with about twice as many errors).

| Model size | Disk | Memory (idle / peak while transcribing) | Character error rate (Korean) | Time for 5 s of speech | Notes |
|---|---:|---:|---:|---:|---|
| Standard (default) | 898 MB | about 1.0 / 1.2 GB | 4.38% | 96 ms | Cohere; also runs on NVIDIA GPUs |
| Light | 453 MB | about 0.6 / 0.8 GB | 4.39% | 161 ms | Uses less memory but is a little slower. |
| Tiny | 113 MB | about 0.3 / 0.3 GB | 8.61% | 107 ms | Writes numbers as Korean words and uses less punctuation. |

- Measured on an i7-13700KF CPU with the app's default settings. Error rates are on 300 Korean FLEURS sentences; lower is better.
- Memory is the RAM used by the speech recognition engine (the Memory column in Task Manager). The peak while transcribing was measured for utterances of up to about 30 seconds.
- Standard and Light were measured on the original audio, and Tiny on audio with the leading and trailing silence trimmed, as the app does. Tiny splits speech longer than 24 seconds at pauses.
- To switch, open Settings → **Models**, choose a model under **Choose model** and click the **Apply** button. If files need to be downloaded, the button shows the download size; click it to download them. The existing model is kept. Light and Tiny run on the CPU only.
- Under **Add a model**, you can import a [model you trained yourself](finetune/README.en.md) from a folder, a ZIP file or a Hugging Face repository. The original and your own models are kept side by side, so you can switch back at any time.

**Powered by Moonshine AI** · [Tiny model license](installer/MOONSHINE-LICENSE.txt)

### Standard model: GPU and CPU

| | On an NVIDIA GPU | On the CPU |
|---|---|---|
| First download | Up to 1,448 MB (model and CUDA libraries) | About 560 MB |
| Memory (RAM, idle) | About 0.1 GB | About 1.0 GB |
| GPU memory | About 1.0 GB | – |
| Recognition time (5 s of speech) | 39 ms (RTX 4090) | 96 ms (i7-13700KF) |
| From key release to text (5 s of speech) | About 0.05 s (52 ms) | About 0.09 s (88 ms) |
| Accuracy (character error rate, Korean FLEURS) | 4.46% | 4.38% |

- Recognition time and memory cover the speech recognition engine only; recording, speech detection and text insertion are not included.
- The time from key release covers the whole app (speech detection, recognition and text insertion). It can be shorter than the engine-only recognition time, because the leading and trailing silence is trimmed before recognition.
- The microphone is opened only while recording. While waiting, SoriType only watches for the shortcut.
- On GPU PCs, SoriType keeps the GPU awake only while recording, which uses a little more power (it does not do this when a laptop runs on battery). This lets recognition start as soon as you release the key.
- On a Snapdragon X Elite (ARM64) CPU, recognizing 5 seconds of speech took 144 ms. The error rate on 30 Korean sentences was the same as on x64.
- Laptop CPUs may take longer, depending on the number of cores. Intel and AMD integrated GPUs are not used; SoriType runs on the CPU instead.
- More details: [Advanced guide → Performance](docs/ADVANCED.en.md#performance)

## FAQ

<details>
<summary><b>Do I need a GPU?</b></summary>

No. Without a GPU, or with a GPU that is not NVIDIA, SoriType runs on the CPU. On a desktop CPU (i7-13700KF), recognizing 5 seconds of speech took about 0.1 seconds; laptops may take longer, depending on the number of cores.
</details>

<details>
<summary><b>How is it different from Windows voice typing (Win+H)?</b></summary>

Windows voice typing uses Microsoft's online speech recognition (Azure), so it needs an internet connection and sends your voice to Microsoft ([Microsoft support](https://support.microsoft.com/en-us/accessibility/windows/use-voice-typing-to-talk-instead-of-type-on-your-pc)). SoriType recognizes speech on your PC without the internet. On Copilot+ PCs, its Fluid dictation feature also corrects filler words. The hold-to-talk method, repeat removal and the replacement list are different. Accuracy depends on what you say, so please try both and compare.
</details>

<details>
<summary><b>Does SoriType send my voice or text over the internet?</b></summary>

No. The speech recognition model is installed on your PC, and both recording and recognition happen there. Your voice and the transcribed text are not sent anywhere. By default, SoriType saves neither to a file. It keeps your last 10 texts in memory so that you can copy them again, and it clears this list when you quit the app. The `--log` option, if you use it, saves only the time and the transcribed text to a file.

SoriType downloads the model and components it needs when you install it or change devices, and it asks GitHub once a day whether a new version is available. It receives only the version number and update file information, and what it sends is the same as any ordinary web request (the SoriType version and your IP address). You can turn off the update check in the **Updates** tab of the settings window.

Translation also happens on your PC. SoriType downloads the translation model from GitHub and Hugging Face only when you click **Download** in the **Translation** tab.
</details>

<details>
<summary><b>My antivirus blocks it or shows a warning.</b></summary>

SoriType watches keyboard input to catch its shortcut, and it sends key input to insert the transcribed text. Because of this, some antivirus software may mistake it for a keylogger. If your hold-to-talk key is Left Ctrl, Left Shift or Left Alt, it also checks for mouse clicks and scrolling while you hold that key, so that Ctrl+click does not start dictation. It does not record key or mouse input or send it anywhere. All the code is public in this repository (`rust/src/`).
</details>

<details>
<summary><b>Windows Security blocks soritype.exe and setup fails.</b></summary>

When **Smart App Control** is on, Windows 11 may block programs that are not signed. SoriType is not signed yet. In this case, the installer for 1.12.0 and earlier says "Cannot initialize DLL or device."

- First try [the portable version](#use-it-without-installing-portable). On an ARM64 PC where the installer was blocked, the portable version ran. It may still be blocked on other PCs.
- If the portable version is blocked too, the only way is to turn off Smart App Control. Windows cannot allow a single app, and turning it off also lowers protection against other programs. Please read the [Microsoft FAQ](https://support.microsoft.com/en-us/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003) before you decide.
</details>

<details>
<summary><b>Installation finished, but it does not start.</b></summary>

If the components could not be downloaded, check your internet connection and run the installer again. The [advanced guide](docs/ADVANCED.en.md#logs-and-diagnostics) explains how to keep logs.
</details>

<details>
<summary><b>The text goes to the wrong place, or does not appear.</b></summary>

- The text goes **where the cursor was when you released the key**. Do not move the cursor until the text appears. If you switch to another window while recognition is running, SoriType places the text on the clipboard instead of typing it; press Ctrl+V where you want it.
- Windows security rules prevent typing into windows running as administrator. In that case, too, the text is placed on the clipboard.
- If the bar in the "Listening" indicator does not move, the problem is the microphone. Choose your microphone in the **Mic and startup** tab of the settings window (the default is the one selected in Windows Settings → **System → Sound → Input**). If it still does not work, check that microphone access for desktop apps is on in Windows Settings → **Privacy & security** (Windows 10: **Privacy**) → **Microphone**.
</details>

<details>
<summary><b>Does it work over Remote Desktop?</b></summary>

The shortcut works. However, SoriType records with **a microphone available on the PC where it is running**. To use the microphone on your side, the remote access program must pass it through. In Remote Desktop Connection, go to **Local Resources → Remote audio → Settings…** and choose **Record from this computer** under **Remote audio recording**.
</details>

<details>
<summary><b>How accurate is it?</b></summary>

On 300 English sentences read aloud (FLEURS), the Standard model has a word error rate of 4.7%, or about 5 errors per 100 words. See [Languages](#languages) for the other languages. Expect more errors in casual conversation and with names and technical terms. You can fix words it often gets wrong with the replacement list.

In Korean, the character error rate is about 4.4% for Standard and about 8.6% for Tiny. Technical terms are sometimes written in Korean script.
</details>

<details>
<summary><b>How do I update or uninstall it?</b></summary>

- **Update**: When a new version is out, you get a notification. Click **Update** in the **Updates** tab of the settings window; SoriType downloads the update file, checks that it matches the file on GitHub, installs it and starts again. Your settings, replacement list, glossary and downloaded models are kept.
  - To update manually, download `soritype-update-<version>.exe` (about 22 MB) from Releases and run it. Versions 1.4.0 and earlier have no Update tab, so update them once this way.
- **Uninstall**: Windows Settings → Apps → Installed apps (Windows 10: Apps & features) → **SoriType** or **soritype 받아쓰기** → Uninstall. Upgrades from 1.11.0 or earlier keep the Korean name, even on English Windows. Your own models, settings, replacement list and glossary are deleted as well, so copy any files you want to keep to another place first.
</details>

## Bug reports and suggestions

Please report bugs and suggestions in [Issues](https://github.com/bluekds/soritype/issues); English or Korean is fine. It helps to include your Windows version, your CPU and GPU, and the app version, languages, model and device, which you can copy with Settings → **Mic and startup** → **Copy diagnostics**. You do not need to upload recordings or transcribed text.

## Learn more

- [Advanced guide](docs/ADVANCED.en.md): installing from the repository, scripts that transcribe files or the microphone (14 languages, `.txt` and `.srt` subtitle output), command-line options, logs and diagnostics, building the installer
- [Fine-tuning on your own voice](finetune/README.en.md): how to train the model further on your own recordings and subtitles in any of the 14 languages (NVIDIA GPU required). After fine-tuning on about 1 hour of Korean lecture recordings, the error rate on held-out segments of the same lectures fell from 9.9% to 2.8% (general Korean: 4.5% to 4.7%). A clear improvement has not yet been confirmed on other lectures that were not used for training. In our English test, we found no evidence of improvement on recordings kept out of training.

## Credits and licenses

- Speech recognition model: [Cohere Transcribe 2.0 nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano) (Apache-2.0). It was not trained further; it was converted to ONNX and quantized to run fast on a PC.
- The Tiny model is an ONNX conversion of [Moonshine tiny-ko](https://huggingface.co/moonshine-ai/moonshine-tiny-ko), under the [Moonshine AI Community License](installer/MOONSHINE-LICENSE.txt).
- Translation model: [Tencent Hy-MT3-1.8B](https://huggingface.co/tencent/Hy-MT3-1.8B) (Apache-2.0), run with [llama.cpp](https://github.com/ggml-org/llama.cpp) (MIT). Neither is included in the app. SoriType downloads them from their original sources when you set up translation.
- Speech detection: [Silero VAD](https://github.com/snakers4/silero-vad) (MIT).
- SoriType code: [MIT](LICENSE). Other components: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- SoriType is a personal project and is not affiliated with Cohere, Moonshine AI, Tencent, llama.cpp, Silero or NVIDIA.
- The idea came from [머딕 (Murdic)](https://murdic.netlify.app/), a Korean dictation app for Mac. SoriType uses none of Murdic's code; its code was written from scratch in this repository.

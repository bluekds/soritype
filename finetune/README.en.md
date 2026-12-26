# Fine-tune SoriType on your voice

[한국어](README.md)

Train the Standard model on one speaker, microphone and vocabulary at a time. Your recordings and subtitles stay on this PC. Setup downloads software, the base model and public speech data.

**Set aside one recording before training.** Keep it out of the training folder. The clips used to select a model can overstate its accuracy on new material. Use [the comparison in step 8](#compare-on-the-recording-you-set-aside) to decide which model to use.

We trained and evaluated models in Korean and English. We ran a short Japanese training job only to check that the steps work. The other 11 languages support the same workflow. We have not measured the effect of fine-tuning in those languages.

## One English speaker

**We found no evidence that recognition improved on recordings kept out of training.**

We trained on 33.6 minutes of English parliamentary speech from one speaker in [VoxPopuli](https://huggingface.co/datasets/facebook/voxpopuli). We tested the GPU models on 6.6 minutes from **different days** that we kept out of training. Both runs used the defaults. Only the random seed changed.

| Test | Original | Seed 0 | Seed 1 |
| --- | ---: | ---: | ---: |
| Other days, standard WER (1,056 words) | 3.41% (36 errors) | 2.75% (29 errors) | 2.75% (29 errors) |
| WER after matching numbers, contractions and British and American spelling (1,061 words) | 2.64% (28 errors) | 2.54% (27 errors) | 2.64% (28 errors) |
| English FLEURS, 300 clips, WER | 4.53% | 4.89% | 4.81% |
| English FLEURS, 300 clips, CER | 2.24% | 2.42% | 2.37% |
| Korean FLEURS, 300 clips, CER | 4.46% | 4.90% | 4.56% |
| Japanese FLEURS, 300 clips, CER | 4.17% | 4.53% | 4.97% |

The training subtitles contained no contractions, so the model learned to write `it is` for `it's`. Almost all of the difference disappeared when we applied the same spelling rules to the reference and both outputs. We resampled the 30 clips to estimate 95% confidence intervals for the change in WER. They ranged from −0.85 to +0.76 percentage points for seed 0 and from −0.91 to +0.97 for seed 1. Errors increased in Korean and Japanese. **Switch back to the original model for other languages.**

### How to write subtitles

**Write subtitles the way you want the transcript to look.** If numbers, abbreviations, contractions or British and American spellings differ from the original model output, the score can improve just by learning your writing style. The score also counts differences in Vietnamese tone placement, Greek accents, German `ß` and `ss`, and French `œ` and `oe`. Arabic scoring ignores vowel marks and tatweel.

Chinese FLEURS and the transcripts used as training labels use Simplified Chinese. Training with Traditional Chinese subtitles can produce a mix of both scripts.

## What you need

- The [source repository](https://github.com/bluekds/soritype). The Windows installer does not include these scripts.
- An NVIDIA GPU with compute capability 8.0 or higher, such as an RTX 30 series card. Training uses bfloat16. Allow about 20 GB of free disk space. Our English runs used 9.1 to 13.0 GB of GPU memory. On an 8 GB GPU, start with `--bs 4 --accum 4`. Memory use depends on segment length and batch size.
- About 30 to 60 minutes of your own speech in one language and matching SRT subtitles. Use audio that resembles how you will dictate. Install ffmpeg for video and formats such as M4A.
- PowerShell and Git. To get the source and set up the transcription tools, run these commands.

```powershell
git clone https://github.com/bluekds/soritype.git
cd soritype
.\setup.cmd -PythonTools
```

For about 34 minutes of English speech on an RTX 4090, preparing the data took 11 seconds. Downloading English FLEURS took 97 seconds on our connection. Generating transcripts took 60 seconds. Training including the initial evaluation took about 13 minutes, and exporting both packs took 89 to 104 seconds.

## 1. Prepare English recordings and subtitles

Put `talk.wav` in `finetune\my_data`. To draft subtitles with the current model, run this from the repository folder.

```powershell
.\run.cmd transcribe.py finetune\my_data\talk.wav --lang en --out finetune\my_data
```

Listen and correct the text in `talk.srt`. Include repetitions, false starts and fillers. Use one spelling for names and numbers throughout. Leave timing lines alone unless you need to split or realign cues. Each cue should cover at most 25 seconds. Avoid overlapping and rolling captions.

```text
1
00:00:00,300 --> 00:00:04,800
We, um, we tested the new microphone on Friday.
```

Pair each recording with one SRT file of the same name. Remove duplicate copies in other formats.

## 2. Install the training packages once

```powershell
cd finetune
.\setup_train.cmd -Lang en
```

Check for `CUDA True` and a compute capability of at least 8.0. Update the NVIDIA driver if CUDA is unavailable. Setup creates `finetune\.venv`. The setup language controls the instructions only.

## 3. Choose a language and prepare segments

```powershell
.\run.cmd prep_data.py --lang en
```

This saves `en` in `work\language.txt` after the input and subtitles pass the checks. If the first check fails, correct the files and run the command again with the language you want. Subsequent scripts use it automatically. A new folder without a selection and older folders without this file use Korean. The scripts show Korean messages for Korean and English messages otherwise. File and microphone tools take their own `--lang` on each run.

| Scoring | Languages |
| --- | --- |
| Word error rate (WER) | Arabic `ar`, Dutch `nl`, English `en`, French `fr`, German `de`, Greek `el`, Italian `it`, Polish `pl`, Portuguese `pt`, Spanish `es`, Vietnamese `vi` |
| Character error rate (CER) | Chinese `zh`, Japanese `ja`, Korean `ko` |

Both scores count insertions, deletions and substitutions per reference unit. Lower is better. Text is normalized and lowercased. Punctuation and symbols become spaces. WER splits on whitespace. CER ignores spaces. Japanese and Chinese cues join without added spaces.

To switch languages, use a separate input folder and work folder. For example, in a new PowerShell window in `finetune`, run `$env:SORITYPE_FT_WORK = "$HOME\soritype-work-fr"` and `.\run.cmd prep_data.py .\my_data_fr --lang fr`. Keep that window for the remaining steps. Leave the existing language file in place.

Preparation converts audio to 16 kHz, joins short cues and reserves the third of every five three-minute blocks for evaluation. Check the reported durations. You need more than six minutes for any evaluation data. Run preparation again after changing the audio or subtitles.

## 4. Check evaluation labels

```powershell
.\run.cmd review_eval.py
```

A local page shows each recording, its editable label and the original transcript. Start with differences. Type what you hear and mark the segment as reviewed. Exclude unclear speech and other speakers. Wait for **Saved**, close the page and press Ctrl+C in PowerShell. Changes go to `work\my\eval_labels.json`. Changed audio, timing or subtitle text requires a new review.

## 5. Prepare general speech

```powershell
.\run.cmd get_fleurs.py
.\run.cmd make_teacher.py
```

The first script downloads the selected language from [Google FLEURS](https://huggingface.co/datasets/google/fleurs) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The second transcribes 700 training clips with the original model. These transcripts help preserve the original spelling and formatting habits. It drops empty outputs and clips with more than 20% errors against the human reference. A short sentence can fail on a single word. If too few remain, try `.\run.cmd make_teacher.py 1200`.

## 6. Train and select a checkpoint

```powershell
.\run.cmd train.py --name run1
```

By default the script trains the top eight encoder layers and the decoder for eight epochs. Each epoch mixes in an equal duration of general speech. Some segments include quiet audio from the training recording. Every two epochs it measures personal and general speech errors. On 300 FLEURS test sentences, the character error rate (CER, ignoring spaces) may rise by at most 0.3 percentage points in any language. Among the epochs that pass, the script keeps the one with the lowest personal WER or CER. If none passes, it saves no model. For languages scored by WER, training and model checks show both WER and CER on FLEURS.

Check `work\runs\run1\summary.json`. If no epoch qualifies, try a lower learning rate or fewer epochs with a new name. A small test set can fluctuate. Check both scores and read the transcripts before using the model.

| Option | Use |
| --- | --- |
| `--bs 4 --accum 4` | Reduce memory while retaining an effective batch of 16. |
| `--lr 1e-6 --epochs 4` | Try a smaller change than the default learning rate of 3e-6. |
| `--mix 1.5` | Mix 1.5 minutes of general speech per minute of your speech. |
| `--fleurs-test 300 --fleurs-tol 0.3` | Set the sample size and permitted CER increase in percentage points. |

## 7. Export the selected model

```powershell
.\run.cmd export_model.py run1 --zip
```

The output in `work\models\run1` includes `int8` for CPU and `gpu_int8` for NVIDIA GPUs. Omit `--zip` if you only need the folders. Keep the license and notice with each pack. The notice identifies the training language.

## 8. Compare both exports

```powershell
.\run.cmd check_model.py run1
.\run.cmd check_model.py run1 --device cpu
```

The first command uses CUDA when available. Check the device in the output. Each comparison uses the matching model in the repository and records results in `work\checks`. Look for lower personal WER, stable general WER and similar latency. Inspect errors and missing sentences. A model that improves one language can lose accuracy in another.

### Compare on the recording you set aside

The `check_model.py` scores above use clips that helped select the model. For a separate check, replace `D:\held-out.wav` with the path to the recording you kept out of training.

The first line takes you from `finetune` to the **repository folder**. Use the `run.cmd` in that folder. The two commands select the models explicitly and save the results in separate folders.

```powershell
cd ..
.\run.cmd transcribe.py "D:\held-out.wav" --lang en --model models\gpu_int8 --out finetune\work\compare\original
.\run.cmd transcribe.py "D:\held-out.wav" --lang en --model finetune\work\models\run1\gpu_int8 --out finetune\work\compare\run1
```

Without a GPU, replace `gpu_int8` with `int8` and add `--device cpu` to both commands. If you set `SORITYPE_FT_WORK`, use its path in place of `finetune\work`.

Open the `.txt` files in `original` and `run1` side by side. Listen and count incorrect words, ignoring differences in spelling or number formatting. Run `cd finetune` before using the training scripts again.

## 9. Add a model or switch back

In **Settings → Models → Add a model**, select **Folder** and choose `finetune\work\models\run1`, or select **ZIP** and choose one device pack. Give it a name and click **Add**. The Models tab shows the language listed in the notice. The app uses a short recording in that language to check that the model works. This test cannot verify the language label. Dictation language remains independent. Packs without language information use the Korean test. Versions 1.9 and 1.10 use that test for all packs and may reject a working model trained in another language.

To switch back, select the original Standard model and apply the change. For repository imports see the [advanced guide](../docs/ADVANCED.en.md). Only use packs you trust. Keep recordings, transcripts and models private unless you have permission to share them. See the [model license](../models/COHERE_MODEL_LICENSE.txt) and [third-party notices](../THIRD_PARTY_NOTICES.md).

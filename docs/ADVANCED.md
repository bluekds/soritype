# soritype 고급 안내

설치 프로그램 대신 저장소에서 직접 설치하거나, 파일·마이크 받아쓰기 스크립트와 명령줄 옵션을 쓰려는 분을 위한 문서입니다. 처음 쓰신다면 [README](../README.md) 의 설치 프로그램을 권합니다.

- [파일 구성](#파일-구성)
- [저장소에서 설치](#저장소에서-설치-windows)
- [직접 설치 (pip)](#직접-설치-pip)
- [파일·마이크 받아쓰기](#파일마이크-받아쓰기)
- [받아쓰기 앱 명령줄 옵션](#받아쓰기-앱-명령줄-옵션)
- [동작 세부](#동작-세부)
- [성능](#성능)
- [설치 프로그램 만들기](#설치-프로그램-만들기)

## 파일 구성

| 파일 | 용도 |
|---|---|
| `dictate.py` | 받아쓰기 앱 (트레이 아이콘) |
| `transcribe.py` | 음성·영상 파일 → `.txt` + `.srt` |
| `live.py` | 마이크 준실시간 받아쓰기 (Silero VAD, 0.7초마다 다시 인식, 0.6초 쉬면 확정) |
| `win_input.py`, `textclean.py` | dictate.py 부품: 키보드 훅·클립보드·입력 / 군말 정리·바꾸기 사전 |
| `updater.py` | 새 버전 확인(하루 한 번 GitHub 릴리스 목록)과 업데이트 |
| `replacements.txt` | 바꾸기 사전 (용어 표기, 말버릇 지우기) |
| `asr_engine.py` | 엔진 (mel 계산, ONNX 인코더/디코더, 30초 넘는 음성 자르기) |
| `vad.py` | Silero VAD v5 |
| `assets/` | 트레이·앱 아이콘 (`make_icons.py` 로 다시 만듦) |
| `models/gpu_int8/` | NVIDIA GPU 용: int8 가중치 + fp16 연산 (546 MB). git 에 없고 Release `models-v2` 의 zip |
| `models/int8/` | CPU 용: int8 동적 양자화 (898 MB). git 에 없고 Release `models-v2` 의 zip |
| `setup.cmd`, `run_dictate.cmd`, `run.cmd` | 저장소에서 설치 / 받아쓰기 앱 실행 / 스크립트 실행 |
| `installer/` | 설치 프로그램 만들기 (Inno Setup 6) |
| `finetune/` | 내 목소리로 미세조정하기 ([안내](../finetune/README.md)) |

## 저장소에서 설치 (Windows)

1. 이 저장소를 받습니다: `git clone https://github.com/bluekds/soritype` (또는 GitHub 에서 Code → Download ZIP).
2. `setup.cmd` 를 더블클릭합니다. 처음에는 몇 분 걸립니다.
   - 모델은 커서 git 에 넣지 않았습니다. [Release models-v2](https://github.com/bluekds/soritype/releases/tag/models-v2) 에 zip 으로 있습니다(NVIDIA GPU PC: `gpu_int8.zip` 495 MB, GPU 없는 PC: `int8.zip` 560 MB).
   - `setup.cmd` 가 PC 에 맞는 zip 을 받아 SHA256 을 확인하고 풉니다.
   - 이미 받은 zip 이나 `models` 폴더가 있으면: `setup.cmd "그 경로"`
   - NVIDIA GPU PC 에는 `gpu_int8` 만 받습니다. CPU 로도 돌리려면(`--device cpu`, CUDA 를 못 불러올 때의 자동 전환) `int8.zip` 도 받아 `setup.cmd "int8.zip 경로"` 로 넣으세요. 설치 프로그램에는 둘 다 들어 있습니다.
   - Python 3.12, 패키지, 설치 도구(uv)를 **모두 이 폴더 안**(`.tools`, `.python`, `.venv`, `.cache`)에 받습니다. 시스템 설정과 PATH 는 건드리지 않습니다.
   - NVIDIA GPU 가 있으면 `onnxruntime-gpu`(CUDA 라이브러리 약 1.5 GB 포함), 없으면 `onnxruntime` 을 고릅니다.
   - 끝에 모델을 불러 시험 실행하고 `OK: CUDAExecutionProvider`(또는 `CPUExecutionProvider`)를 보여 줍니다.
3. `run_dictate.cmd` 를 실행하면 작업 표시줄에 마이크 아이콘이 뜹니다.
   - 파일 받아쓰기: `run.cmd transcribe.py 녹음.mp4`
   - 마이크 받아쓰기: `run.cmd live.py`
   - PowerShell 에서는 앞에 `.\` 를 붙입니다: `.\setup.cmd`, `.\run.cmd live.py`
   - Windows 시작 시 자동 실행: 설정 창에서 켜거나, `setup.cmd -Autostart` 로 설치합니다. `setup.cmd -StartMenu` 는 시작 메뉴 바로 가기를 만듭니다.
- 폴더를 옮기면 `setup.cmd` 를 한 번 더 실행하세요 (가상환경이 Python 경로를 기억합니다).
- 지우려면 폴더째 지우면 됩니다.

### 직접 학습한 모델 쓰기 (Hugging Face)

미세조정한 모델([만드는 법](../finetune/README.md))을 Hugging Face 저장소에 올려 두면 `setup.cmd` 가 받아서 지금 모델과 바꿉니다. 같은 PC 에서 만든 모델은 `setup.cmd "폴더"` 로 바로 넣으면 됩니다. 설치 프로그램으로 설치했다면 설치 폴더(`%LOCALAPPDATA%\Programs\soritype`)의 `setup.cmd` 를 씁니다.

```
setup.cmd -ModelRepo 사용자/저장소 -ModelRevision v2
```

- 저장소에는 `onnx/gpu_int8.zip`, `onnx/int8.zip` 이 있어야 합니다(`finetune\export_model.py <이름> --zip` 이 만듭니다). 각 zip 안은 `gpu_int8/`(또는 `int8/`) 폴더에 `encoder.onnx`, `decoder.onnx`, `mel_filters.npy`, `vocab.json` 입니다.
- 저장소에 `SHA256SUMS.txt`(`<sha256>  onnx/gpu_int8.zip` 형식)가 있으면 받은 zip 을 그것으로 확인합니다.
- `-ModelRevision` 은 태그·브랜치·커밋 중 하나입니다(기본 `main`). 버전마다 태그를 붙여 두면 예전 모델로 되돌리기 쉽습니다.
- 비공개 저장소는 그 PC 에서 Hugging Face 에 로그인(`hf auth login`)하거나 `HF_TOKEN` 환경 변수를 두어야 합니다. 토큰은 명령줄에 넣지 않고 huggingface.co 에만 보냅니다.
- PC 에 맞는 모델과, 이미 있는 다른 쪽 모델(GPU PC 의 `int8` 등)을 함께 바꿉니다. 받아쓰기 앱이 켜져 있으면 끄고 바꿉니다.
- 어디서 받았는지는 `models\gpu_int8\SOURCE.txt` 에 남습니다. 설치 프로그램 전체를 다시 실행하면 기본 모델로 돌아가므로, 그때는 이 명령을 한 번 더 실행하세요(업데이트용 설치 파일은 모델을 건드리지 않습니다).

## 직접 설치 (pip)

Python 3.10 이상이 필요합니다. `onnxruntime` 패키지는 PC 에 맞는 **하나만** 설치합니다(서로 충돌). 모델 zip 은 Release 에서 받아 `models\gpu_int8\encoder.onnx` 처럼 되게 풉니다.

```powershell
python -m venv .venv
.venv\Scripts\activate

# NVIDIA GPU PC: CUDA 13 + cuDNN 9 런타임까지 pip 으로 받습니다
pip install "onnxruntime-gpu[cuda,cudnn]" numpy soundfile sounddevice pystray pillow

# GPU 없는 노트북 / 그 밖의 PC
pip install onnxruntime numpy soundfile sounddevice pystray pillow

# Snapdragon X Elite: ARM64 용 Python(python.org 의 "Windows installer (ARM64)")으로 위와 같이
pip install onnxruntime numpy soundfile sounddevice pystray pillow
```

- wav, flac, mp3, ogg 는 그대로 읽습니다(16 kHz 가 아니면 알아서 바꿈). 영상(mp4 등)이나 m4a·aac·wma 를 넣으려면 `ffmpeg` 이 PATH 에 있어야 합니다. 경로를 직접 지정하려면 `set FFMPEG=C:\도구\ffmpeg.exe`(명령 프롬프트) 또는 `$env:FFMPEG = 'C:\도구\ffmpeg.exe'`(PowerShell) 처럼 설정합니다.
- NVIDIA 드라이버가 CUDA 13 을 지원해야 합니다. CUDA 를 불러오지 못하면 자동으로 CPU int8 로 바뀌고, 그 사실을 화면에 알립니다.
- Snapdragon(ARM64)은 아직 확인하지 못했습니다. `sounddevice` 가 마이크를 못 열면 x64 Python(에뮬레이션)으로 실행해 보세요.

## 파일·마이크 받아쓰기

설치 프로그램이나 `setup.cmd` 로 설치했다면 아래 `python` 대신 설치 폴더의 `.\run.cmd` 를 씁니다(예: `.\run.cmd transcribe.py 녹음.mp4`).

```powershell
python transcribe.py 녹음.mp4                     # 자동: NVIDIA GPU 가 있으면 gpu_int8, 없으면 CPU int8
python transcribe.py a.wav b.m4a --device cpu     # GPU 를 쓰지 않음
python transcribe.py 녹음.mp4 --out 결과폴더       # 기본값은 입력 파일과 같은 폴더
python live.py                                    # 마이크로 받아쓰기, Ctrl+C 로 끝
python live.py --out 메모.txt                     # 확정된 문장을 파일에 이어 씀
python live.py --list-devices                     # 마이크 목록; --mic 번호 로 선택
```

추가 옵션:
- `--threads N`: CPU 스레드 수. 기본값은 논리 코어의 절반이며 최대 8입니다.
- `--device dml`: DirectML 사용(실험용). 아래 결과 때문에 자동으로는 고르지 않습니다.
- `live.py --silence 0.8`: 문장을 확정하기 전의 쉼 길이(초). 기본값은 0.6초입니다.
- `live.py --interval 1.0`: 부분 인식 주기(초). 노트북 CPU 가 버거우면 늘리세요.
- `live.py --threshold 0.6`: 잡음을 말로 잡으면 올리세요.

## 받아쓰기 앱 명령줄 옵션

```powershell
python dictate.py                 # 트레이 아이콘이 생기면 준비 완료
pythonw dictate.py                # 콘솔 창 없이 실행 (설치한 앱은 run_dictate.cmd)
python dictate.py --device cpu    # GPU 를 쓰지 않음
```

| 옵션 | 뜻 |
|---|---|
| `--key A5` | 길게 누르기 키. 가상 키 코드 16진수(A5 = 오른쪽 Alt). 기본 `A3,19`(오른쪽 Ctrl, 한자 키) |
| `--toggle A3,19+5B,5C` | 켜고 끄기 키 조합(`+` 로 키 묶음 구분). `off` 는 끄기 |
| `--hold 0.4` | 듣기 시작까지 눌러야 하는 시간(초). 기본 0.3 |
| `--mic N` | 마이크 선택. 번호는 `--list-devices` 로 확인 |
| `--type` | 붙여넣기 대신 글자 입력(클립보드를 쓰지 않음) |
| `--restore-delay 1.5` | 붙여넣은 뒤 원래 클립보드를 되돌리기까지의 시간(초). 기본 0.45 |
| `--no-clean` | 군말·반복 정리 끄기 |
| `--no-space` | 끝에 띄어쓰기를 붙이지 않음 |
| `--verbose` | 받아쓴 글을 콘솔에도 표시 |
| `--log 받아쓰기.txt` | 받아쓴 글을 파일에 남김 |
| `--version` | 버전 표시 |

설정 창(트레이 아이콘 클릭)에서 고른 단축키·마이크 등은 `settings.json` 에 저장됩니다. 명령줄 옵션이 있으면 그것이 우선합니다.

## 동작 세부

- 키 입력은 어떤 경우든 그대로 Windows 에 전달됩니다. 오른쪽 Ctrl 을 짧게 누르거나 Ctrl+C 처럼 다른 키와 함께 쓰면 받아쓰기를 시작하지 않습니다. Shift 등을 먼저 누른 상태에서 오른쪽 Ctrl 을 눌러도 마찬가지입니다.
- 기본 단축키는 오른쪽 Ctrl 과 한자 키를 둘 다 받습니다. 일부 한국어 키보드 배열은 오른쪽 Ctrl 자리 키를 한자 키로 보내기 때문입니다.
- 오른쪽 Alt·Win 을 쓰면 뗄 때 메뉴나 시작 메뉴가 열리지 않게 막습니다. 한/영 키를 길게 눌러 받아쓰면 언어 전환을 되돌립니다.
- 한국어 103/106키 키보드의 한/영·한자 키는 뗄 때 신호를 보내지 않습니다. 이런 키는 키 반복이 멈추는 것을 보고 뗀 것으로 알아채고, 짧게 누르면(연타 포함) 평소대로 동작합니다. Windows 의 키 반복 속도를 아주 느리게(초당 약 7회 미만) 바꿔 두면 이 두 키로는 길게 누르기를 할 수 없습니다. 짧게 누르는 연타와 구분할 수 없어서입니다. 어느 쪽인지 잘못 알아채면 설정 창의 **키보드 종류**에서 직접 고릅니다.
- 말소리가 없으면(Silero VAD) 아무것도 입력하지 않습니다.
- 받아쓴 글은 **키를 뗄 때 커서가 있던 창**에만 들어갑니다.
  - 인식하는 사이 다른 창을 누르면, 입력하지 않고 클립보드에 넣은 뒤 화면 아래에 알립니다.
  - 입력을 받지 않는 창(관리자 권한 창 등)도 같은 방식으로 처리합니다.
  - 입력할 때 Ctrl·Shift·Alt·Win 이 눌려 있으면 뗄 때까지(최대 10초) 기다립니다.
- 녹음 중에 화면 잠금이나 UAC 창 때문에 떼는 신호를 놓치면 녹음을 취소합니다. 한 번에 최대 120초까지 녹음합니다.
- 기본 정리는 길게 끈 군말("어어", "음음", "으음")과 더듬어 반복한 짧은 말("그 그", "이게 이게")만 지웁니다. "어", "음", "어음", "흠"은 실제 낱말이기도 해서 지우지 않습니다.
- 붙여넣기 방식:
  - 0.45초 뒤 원래 클립보드를 되돌려 놓고, 받아쓴 글은 클립보드 기록(Win+V)에 남기지 않습니다.
  - 클립보드에 그대로 되돌릴 수 없는 내용(Office 개체 등)이 있으면 클립보드를 건드리지 않고 그때만 글자 입력으로 넣습니다.
  - 그대로 되돌릴 수 있는 것은 글자, HTML, RTF, 이미지, 파일 목록입니다.
- 48 kHz 마이크는 저역 통과 필터를 거쳐 16 kHz 로 바꿉니다.
- 말소리 감지는 녹음하는 동안 미리 해 둡니다. 키를 뗀 뒤에는 마지막 0.1초 정도만 남습니다.
- GPU 모드에서 하는 일:
  - 녹음하는 동안 10 ms 마다 아주 작은 계산을 GPU 에 맡겨 GPU 가 절전 상태로 내려가지 않게 합니다. 내려가면 인식이 2배 넘게 느려집니다(10초 발화: 296 → 122 ms). 녹음 중에만 전력이 약 30 W 더 들고, 노트북이 배터리로 돌 때는 하지 않습니다.
  - 준비가 끝난 직후와, 마지막 받아쓰기 뒤 1분이 지나면 CUDA 라이브러리가 시작할 때만 쓴 메모리를 Windows 에 돌려줍니다(RAM 약 1 GB → 0.1 GB 이하). 바로 짧은 예열을 해서 다음 받아쓰기가 느려지지 않습니다.
- 남은 한계:
  - 브라우저나 Electron 앱 안에서 다른 입력란으로 옮기면 같은 창으로 보여서 그 입력란에 들어갑니다.
  - Ctrl+V 를 받고 0.45초 넘게 지나서야 클립보드를 읽는 아주 느린 앱에는 이전 클립보드 내용이 붙을 수 있습니다. 그런 앱에서는 `--restore-delay 1.5` 나 `--type` 을 쓰세요.

## 성능

**측정 조건**
- **정확도:** [FLEURS](https://huggingface.co/datasets/google/fleurs) 한국어 test 앞 300문장. CER 은 공백과 문장부호를 빼고 계산했습니다.
- **속도:** 5초 발화 하나(mel + 인코더 + 디코딩) 20회의 중앙값입니다.
- **측정 PC:** RTX 4090 + i7-13700KF, onnxruntime 1.32, 2026-12.

| 장치 / 엔진 | FLEURS CER | 5초 발화 | VRAM 최대 |
|---|---:|---:|---:|
| RTX 4090, ONNX gpu_int8 (**기본**) | 4.46% | 68 ms | 1.0 GB |
| i7-13700KF CPU, ONNX int8, 8스레드 (**GPU 없을 때**) | 4.46% | 105 ms | – |
| (참고) RTX 4090, PyTorch bf16 원본 | 4.41% | 193 ms | 1.75 GB |

- **받아쓰기 앱 체감 속도:** 키를 뗀 뒤 글이 들어가기까지(무음 자르기, 인식, 정리 포함), 실시간으로 녹음한 3\~12초 발화에서 RTX 4090 0.08\~0.17초입니다(2026-12-16, 아래 최적화 전 0.16\~0.42초).
- **속도를 좌우한 것과 한 일** (RTX 4090):
  - 처음 보는 길이: 말할 때마다 길이가 달라서, cuDNN 이 인코더의 1×1 합성곱 50개를 매번 새로 준비했습니다(약 80 ms). 같은 계산의 행렬곱으로 바꿨습니다(models-v2). 인코더 96\~111 → 20\~34 ms.
  - GPU 절전: 말하는 몇 초 사이 GPU 클럭이 내려가 인식이 2배 넘게 느려졌습니다. 녹음 중에 GPU 를 깨워 둡니다(위 "동작 세부").
  - 디코더: 인코더 결과와 KV 캐시를 GPU 에 둔 채 디코딩합니다(15초 발화 197 → 167 ms, 결과 동일).
  - 말소리 감지를 녹음하는 동안 미리 합니다(15초 발화에서 키를 뗀 뒤 약 33 ms 단축).
  - Python 코드 자체의 몫은 인식 시간의 2% 안팎이고, 나머지는 onnxruntime(C++/CUDA)과 numpy 입니다.
- **양자화:**
  - GPU 는 int8 가중치(MatMulNBits) + fp16 연산입니다. fp16 과 정확도·속도가 같고, VRAM·크기는 약 60% 입니다. int4 는 정확도가 떨어져 쓰지 않았습니다.
  - CPU int8 은 인코더 24개 층의 FFN `down_proj`(48개)를 fp32 로 남겼습니다. 전부 int8 로 하면 숫자를 "백", "아홉 명"처럼 한글로 쓰는 등 FLEURS 가 4.7% → 6.0% 로 나빠졌습니다.
- **CPU 스레드:** onnxruntime 기본값(논리 코어 전부)보다 8스레드가 2배 이상 빨라서 기본값을 바꿨습니다.
- **DirectML(Intel/AMD GPU):** fp16 은 출력이 틀리고, fp32 는 정확하지만 CPU 보다 느립니다. 그래서 GPU 가 NVIDIA 가 아니면 CPU int8 을 씁니다.

| PC | 설치 | 실행 | 예상 |
|---|---|---|---|
| NVIDIA GPU 데스크톱 | `onnxruntime-gpu[cuda,cudnn]` | 기본(자동 → gpu_int8) | 5초 발화 약 50\~80 ms, VRAM 약 1 GB |
| NVIDIA GPU 를 다른 작업에 쓰는 중 | 같음 | `--device cpu` | CPU 8스레드 ~100 ms |
| 일반 노트북 (Intel/AMD, GPU 없음 또는 내장) | `onnxruntime` | 기본(자동 → CPU int8) | 코어 수에 따라 수백 ms, 실시간 가능 |
| Snapdragon X Elite | ARM64 Python + `onnxruntime` | 기본(CPU int8) | 아직 측정하지 못함 |

## 설치 프로그램 만들기

`powershell -ExecutionPolicy Bypass -File installer\build.ps1` → `installer\out\` 에 전체용·업데이트용 둘 다 만듭니다.
- Inno Setup 6 이 필요합니다. 전체용은 `models\` 에 두 모델이 있어야 합니다.
- 버전은 `dictate.py` 의 `__version__` 을 따릅니다(설정 창 아래쪽·아이콘 툴팁에 표시).
- 업데이트용만 만들려면 `-UpdateOnly`.
- 업데이트용 설치 파일은 모델 없이 코드만 넣고, soritype 이 설치되지 않은 PC 에서는 실행을 거절합니다.
- 앱의 **업데이트** 버튼은 GitHub 릴리스에서 가장 높은 앱 버전(초안·사전 공개 제외, `models-v*` 제외)의 `soritype-update-<버전>.exe` 를 받아, 릴리스가 알려 주는 SHA-256 과 맞으면 `/SILENT /relaunch=1` 로 실행합니다. 그래서 새 릴리스에는 이 이름의 업데이트 파일이 꼭 있어야 하고, 태그는 `v1.2.3` 꼴이어야 합니다.
- 저장소에서 받아 쓰는 경우(설치 프로그램으로 설치하지 않음)에는 새 버전 알림만 뜨고, 업데이트는 `git pull` 로 합니다.

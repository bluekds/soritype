# soritype: PC 안에서 도는 한국어 받아쓰기 (Windows)

단축키를 누른 채 말하고 떼면, 커서가 있는 곳에 받아쓴 글이 들어갑니다. 메모장, 채팅창, 문서 어디든 됩니다.
- **음성은 PC 밖으로 나가지 않습니다.** 인식은 모두 이 PC 에서 합니다(인터넷은 설치할 때만 필요).
- 모델: [`CohereLabs/cohere-transcribe-2.0-nano`](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano)(Apache-2.0, 450M)를 ONNX 로 바꾸고 양자화했습니다.
- PyTorch 없이 `onnxruntime` + `numpy` 만으로 돌아갑니다. NVIDIA GPU 가 있으면 GPU 로, 없으면 CPU 로 돌립니다.
- 음성·영상 파일 받아쓰기(`.txt` + `.srt`)와 마이크 준실시간 받아쓰기 스크립트도 들어 있습니다.

> 자기 목소리로 모델을 미세조정하는 방법은 따로 정리하고 있습니다. 강의 음성 약 50분으로 미세조정했을 때 본인 음성 오류율(CER)이 9.5% → 3.7% 로 줄었습니다.

| 파일 | 용도 |
|---|---|
| `dictate.py` | 받아쓰기 앱 (트레이 아이콘). 단축키를 누른 채 말하고 떼면 커서 위치에 입력 |
| `transcribe.py` | 음성·영상 파일 → `.txt` + `.srt` |
| `live.py` | 마이크 준실시간 받아쓰기 (Silero VAD, 0.7초마다 다시 인식, 0.6초 쉬면 확정) |
| `win_input.py`, `textclean.py` | dictate.py 부품: 키보드 훅·클립보드·입력 / 군말 정리·바꾸기 사전 |
| `replacements.txt` | 바꾸기 사전 (용어 표기, 말버릇 지우기) |
| `asr_engine.py` | 엔진 (mel 계산, ONNX 인코더/디코더, 30초 넘는 음성 자르기) |
| `vad.py` | Silero VAD v5 |
| `assets/` | 트레이·앱 아이콘 (`make_icons.py` 로 다시 만듦) |
| `models/gpu_int8/` | NVIDIA GPU 용: int8 가중치 + fp16 연산 (521 MB). **git 에 없고 Releases 의 zip** |
| `models/int8/` | CPU 용: int8 동적 양자화 (857 MB). **git 에 없고 Releases 의 zip** |
| `setup.cmd`, `run_dictate.cmd`, `run.cmd` | 저장소에서 설치 / 받아쓰기 앱 실행 / 스크립트 실행 |
| `installer/` | 설치 프로그램 만들기 (Inno Setup 6) |

## 설치 프로그램으로 설치 (권장)

1. [Releases](https://github.com/bluekds/soritype/releases) 에서 `soritype-setup-<버전>.exe` (약 1 GB, 모델 포함)를 받아 실행합니다. 관리자 권한은 필요 없습니다.
   - 서명하지 않은 프로그램이라 Windows SmartScreen 이 "Windows의 PC 보호" 창을 띄울 수 있습니다. "추가 정보" → "실행"을 누릅니다.
2. "Windows 시작 시 자동 실행"(기본 켬), "바탕 화면 바로 가기"를 고르고 설치합니다.
   - 설치 위치: `%LOCALAPPDATA%\Programs\soritype`. NVIDIA GPU 가 있으면 GPU·CPU 모델 둘 다, 없으면 CPU 모델만 넣습니다.
   - 마지막에 PowerShell 창이 뜨고 Python 과 패키지를 내려받습니다 (인터넷 필요, 처음에는 몇 분. NVIDIA PC 는 CUDA 라이브러리 약 1.5 GB). 진행 기록은 설치 폴더의 `setup.log`.
3. 시작 메뉴의 **soritype 받아쓰기**로 실행합니다. 설치가 끝나면 바로 실행됩니다.
- 자동 실행은 트레이 메뉴 "Windows 시작 시 자동 실행"으로 언제든 켜고 끕니다.
- **업데이트**: 이미 설치한 PC 는 `soritype-update-<버전>.exe` (약 4 MB, 모델 없음)만 받아 실행하면 됩니다.
  설치된 폴더를 찾아 덮어쓰고, 실행 중인 앱은 자동으로 끕니다. 자동 실행·단축키·메뉴 설정·`replacements.txt` 는 그대로 둡니다.
  설치되지 않은 PC 에서는 실행을 거절합니다. 전체 설치 파일을 다시 실행해도 업데이트됩니다(모델까지 덮어씀).
- 제거: 설정 → 앱 → 설치된 앱 → "soritype 받아쓰기" → 제거. 내려받은 Python·패키지, 자동 실행 등록, 바로 가기까지 지웁니다.
- **백신 오탐:** 받아쓰기 앱은 단축키를 받으려고 키보드 훅을 쓰고, 글을 넣으려고 키 입력을 보냅니다. 그래서 일부 백신이 키로거로 오인해 막을 수 있습니다. 키 입력은 기록하거나 보내지 않습니다(코드 `win_input.py`, `dictate.py`).

## 저장소에서 설치 (Windows)

1. 이 저장소를 받습니다: `git clone https://github.com/bluekds/soritype` (또는 GitHub 에서 Code → Download ZIP).
2. `setup.cmd` 를 더블클릭합니다. 처음에는 몇 분 걸립니다.
   - 모델은 커서 git 에 넣지 않고 [Releases 의 models-v1](https://github.com/bluekds/soritype/releases/tag/models-v1) 에 zip 으로 올려 두었습니다
     (NVIDIA GPU PC: `gpu_int8.zip` 495 MB, GPU 없는 PC: `int8.zip` 560 MB). `setup.cmd` 가 PC 에 맞는 zip 을 받아 SHA256 을 확인하고 풉니다.
   - 이미 받은 zip 이나 `models` 폴더가 있으면: `setup.cmd "그 경로"`
   - Python 3.12, 패키지, 설치 도구(uv)를 **모두 이 폴더 안**(`.tools`, `.python`, `.venv`, `.cache`)에 받습니다. 시스템 설정과 PATH 는 건드리지 않습니다.
   - NVIDIA GPU 가 있으면 `onnxruntime-gpu`(CUDA 라이브러리 약 1.5 GB 포함), 없으면 `onnxruntime` 을 고릅니다.
   - 끝에 모델을 불러 시험 실행하고 `OK: CUDAExecutionProvider`(또는 `CPUExecutionProvider`)를 보여 줍니다.
3. `run_dictate.cmd` 를 실행하면 작업 표시줄에 마이크 아이콘이 뜹니다. 같은 단축키를 쓰는 다른 받아쓰기 앱은 꺼 두세요.
   - 파일 받아쓰기: `run.cmd transcribe.py 녹음.mp4`, 마이크 받아쓰기: `run.cmd live.py`
   - Windows 시작 시 자동 실행: 트레이 메뉴에서 켜거나, `setup.cmd -Autostart` 로 설치합니다. `setup.ps1 -StartMenu` 는 시작 메뉴 바로 가기를 만듭니다.
- 폴더를 옮기면 `setup.cmd` 를 한 번 더 실행하세요 (가상환경이 Python 경로를 기억합니다).
- 지우려면 폴더째 지우면 됩니다.

## 직접 설치 (pip)

Python 3.10 이상. `onnxruntime` 패키지는 PC 에 맞는 **하나만** 설치합니다 (서로 충돌). 모델 zip 은 Releases 에서 받아 `models\gpu_int8\encoder.onnx` 처럼 되게 풉니다.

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

- 영상(mp4)이나 압축 음성(m4a, mp3)을 넣으려면 `ffmpeg` 이 PATH 에 있어야 합니다. 경로를 직접 지정하려면 `set FFMPEG=C:\도구\ffmpeg.exe` 처럼 설정합니다. wav/flac 은 ffmpeg 없이도 됩니다.
- NVIDIA 드라이버가 CUDA 13 을 지원해야 합니다. CUDA 를 불러오지 못하면 자동으로 CPU int8 로 바뀌고, 그 사실을 화면에 알립니다.
- Snapdragon(ARM64)은 아직 확인하지 못했습니다. `sounddevice` 가 마이크를 못 열면 x64 Python(에뮬레이션)으로 실행해 보세요.

## 사용법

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

## 받아쓰기 앱 (dictate.py)

```powershell
python dictate.py                 # 트레이 아이콘이 생기면 준비 완료
pythonw dictate.py                # 콘솔 창 없이 실행
python dictate.py --device cpu    # GPU 를 쓰지 않음
```

**길게 누르기**(기본):
1. 글을 넣을 곳(메모장, 채팅창, 문서 등)에 커서를 둡니다.
2. **오른쪽 Ctrl 을 누른 채** 말합니다. 0.3초 넘게 누르고 있으면 화면 아래에 "듣는 중"이 뜹니다.
3. 키를 떼면 받아쓴 글이 커서 위치에 들어갑니다.

**켜고 끄기 모드**(길게 말할 때): 키를 계속 누르고 있지 않아도 됩니다.
1. **오른쪽 Ctrl + Win** 을 한 번 누릅니다(오른쪽 Ctrl 을 누른 채 Win, 순서는 상관없음). "듣는 중"이 뜹니다.
2. 말합니다. 그동안 다른 키를 눌러도 녹음은 계속됩니다.
3. 다시 **오른쪽 Ctrl + Win** 을 누르면 받아쓴 글이 커서 위치에 들어갑니다. **Esc** 는 취소.
- 트레이 아이콘 → 켜고 끄기 키: 오른쪽 Ctrl + Win(기본), 끄기, "다른 키 지정…"(한 개 또는 두 개를 함께 누르기, 예: Pause 하나). 길게 누르기 키 하나만으로는 지정할 수 없습니다.
- Win 키를 뗄 때 시작 메뉴가 열리지 않게 막습니다. 한 번에 최대 2분까지 받아씁니다.

화면 아래 가운데의 작은 창이 상태를 알려 줍니다. 앱을 켜면 "받아쓰기 준비됨"이 잠깐 뜨고, 녹음 중에는 빨간 점·경과 시간·말소리 크기 막대, 인식 중에는 주황 점이 보입니다. 클릭을 가로채거나 포커스를 빼앗지 않습니다.

**단축키 바꾸기**: 트레이 아이콘 → 단축키 (길게 누르기).
- 오른쪽 Ctrl(기본), 오른쪽 Alt, 오른쪽 Shift, Scroll Lock, Pause 중에서 고르거나,
- "다른 키 지정…"을 누른 뒤 원하는 키를 누릅니다(Esc 취소). 키보드마다 그 키가 실제로 보내는 신호를 그대로 씁니다. 누르고 있으면 글자가 입력되는 키(글자·숫자·Space·Enter 등)는 쓸 수 없습니다.
- 기본값은 오른쪽 Ctrl 과 한자 키를 둘 다 받습니다. 일부 한국어 키보드 배열은 오른쪽 Ctrl 자리 키를 한자 키로 보내기 때문입니다.
- Alt·Win 키를 쓰면 뗄 때 메뉴나 시작 메뉴가 열리지 않게 막습니다.
- 고른 단축키와 메뉴 설정은 `settings.json` 에 저장돼 다음 실행에도 유지됩니다. 명령줄 `--key A3,19`, `--toggle A3,19+5B,5C`(또는 `off`)가 있으면 그것이 우선합니다.

**원격 데스크톱**(Chrome 원격 데스크톱 등)으로 접속해도 단축키를 받습니다. 다만 녹음은 **앱이 돌아가는 PC 의 마이크**로 합니다. 원격 데스크톱은 접속한 쪽 마이크를 넘겨주지 않습니다.

- 오른쪽 Ctrl 을 짧게 누르거나 Ctrl+C 처럼 다른 키와 함께 쓰면 받아쓰기를 시작하지 않고, Ctrl 키도 평소대로 동작합니다. Shift 등을 먼저 누른 상태에서 오른쪽 Ctrl 을 눌러도 마찬가지입니다. 키 입력은 어떤 경우든 그대로 Windows 에 전달됩니다.
- 말소리가 없으면(Silero VAD) 아무것도 입력하지 않습니다.
- 받아쓴 글은 **키를 뗄 때 커서가 있던 창**에만 들어갑니다.
  - 인식하는 사이 다른 창을 누르면 입력하지 않고, 글을 클립보드에 넣어 둔 뒤 화면 아래에 알립니다. 원하는 곳에서 Ctrl+V 하면 됩니다.
  - 관리자 권한 창처럼 입력을 받지 않는 창도 같은 방식으로 처리합니다.
  - 입력할 때 Ctrl·Shift·Alt·Win 이 눌려 있으면 뗄 때까지(최대 10초) 기다립니다.
- 녹음 중에 화면 잠금이나 UAC 창 때문에 떼는 신호를 놓치면 녹음을 취소합니다. 한 번에 최대 120초까지 녹음합니다.
- 기본 정리: 길게 끈 군말("어어", "음음", "으음")과 더듬어 반복한 짧은 말("그 그", "이게 이게")만 지웁니다.
  - "어", "음", "어음", "흠"은 실제 낱말이기도 해서 지우지 않습니다.
  - 트레이 메뉴에서 끌 수 있고, 명령줄에서는 `--no-clean` 으로 끕니다.
- `replacements.txt` (바꾸기 사전):
  - `마이크로소프트 => Microsoft` 처럼 바꿀 말을, `이제 =>` 처럼 지울 말버릇을 적습니다. 지우는 줄은 여러 단어도 됩니다 (`그 뭐냐 =>`).
  - 바꾼 결과를 다시 바꾸지는 않습니다.
  - 저장하면 다음 받아쓰기부터 적용되고, 트레이 메뉴 "바꾸기 사전 열기"로 열 수 있습니다.
  - UTF-8 이나 ANSI(CP949)로 저장한 파일 모두 읽습니다.
- 입력 방식:
  - 기본은 붙여넣기(Ctrl+V)입니다. 0.45초 뒤 원래 클립보드를 되돌려 놓고(`--restore-delay` 로 조정), 받아쓴 글은 클립보드 기록(Win+V)에 남기지 않습니다.
  - 클립보드에 그대로 되돌릴 수 없는 내용(Office 개체 등)이 있으면, 클립보드를 건드리지 않고 그때만 글자 입력으로 넣습니다.
  - 그대로 되돌릴 수 있는 것은 글자, HTML, RTF, 이미지, 파일 목록입니다.
  - 클립보드를 아예 쓰지 않으려면 `--type` 을 붙이거나 트레이 메뉴에서 "글자 입력"을 고릅니다.
- 관리자 권한으로 실행된 창에 넣으려면 dictate.py 도 관리자 권한으로 실행해야 합니다 (Windows 보안 규칙).
- 음성과 글은 이 PC 밖으로 나가지 않으며, 콘솔에는 처리 시간만 표시합니다.
  - 받아쓴 글도 콘솔에 보려면 `--verbose` 를 붙입니다.
  - 파일로 남기려면 `--log 받아쓰기.txt` 를 붙입니다.
- 옵션:
  - `--hold 0.4`: 듣기 시작까지 눌러야 하는 시간(초)
  - `--key A5`: 다른 키 사용. 가상 키 코드 16진수로 적으며, A5 = 오른쪽 Alt 입니다.
  - `--mic N`: 마이크 선택. 번호는 `--list-devices` 로 확인합니다.
  - `--no-space`: 끝에 띄어쓰기를 붙이지 않음
- 48 kHz 마이크는 저역 통과 필터를 거쳐 16 kHz 로 바꿉니다.

남은 한계:
- 브라우저나 Electron 앱 안에서 다른 입력란으로 옮기면 같은 창으로 보여서 그 입력란에 들어갑니다.
- Ctrl+V 를 받고 0.45초 넘게 지나서야 클립보드를 읽는 아주 느린 앱에는 이전 클립보드 내용이 붙을 수 있습니다. 그런 앱에서는 `--restore-delay 1.5` 나 `--type` 을 쓰세요.

## 성능

**측정 조건**
- **정확도:** [FLEURS](https://huggingface.co/datasets/google/fleurs) 한국어 test 앞 300문장. CER 은 공백과 문장부호를 빼고 계산했습니다.
- **속도:** 5초 발화 하나(mel + 인코더 + 디코딩) 20회의 중앙값입니다.
- **측정 PC:** RTX 4090 + i7-13700KF, onnxruntime 1.32, 2026-12.

| 장치 / 엔진 | FLEURS CER | 5초 발화 | VRAM 최대 |
|---|---:|---:|---:|
| RTX 4090, ONNX gpu_int8 (**기본**) | 4.46% | 76 ms | 1.0 GB |
| i7-13700KF CPU, ONNX int8, 8스레드 (**GPU 없을 때**) | 4.46% | 105 ms | – |
| (참고) RTX 4090, PyTorch bf16 원본 | 4.41% | 193 ms | 1.75 GB |

- **받아쓰기 앱 체감 속도:** 키를 뗀 뒤 글이 들어가기까지(무음 자르기, 인식, 정리, 입력 포함) RTX 4090 실제 창 시험에서 5~15초 발화 모두 약 0.2~0.4초였습니다.
- **양자화:**
  - GPU 는 int8 가중치(MatMulNBits) + fp16 연산입니다. fp16 과 정확도·속도가 같고, VRAM·크기는 약 60% 입니다. int4 는 정확도가 떨어져 쓰지 않았습니다.
  - CPU int8 은 인코더 16~23층 FFN `down_proj` 를 fp32 로 남겼습니다. 전부 int8 로 하면 숫자를 "백", "아홉 명"처럼 한글로 쓰는 등 FLEURS 가 4.7% → 6.0% 로 나빠졌습니다.
- **CPU 스레드:** onnxruntime 기본값(논리 코어 전부)보다 8스레드가 2배 이상 빨라서 기본값을 바꿨습니다.
- **DirectML(Intel/AMD GPU):** fp16 은 출력이 틀리고, fp32 는 정확하지만 CPU 보다 느립니다. 그래서 GPU 가 NVIDIA 가 아니면 CPU int8 을 씁니다.

### 하드웨어별 권장

| PC | 설치 | 실행 | 예상 |
|---|---|---|---|
| NVIDIA GPU 데스크톱 | `onnxruntime-gpu[cuda,cudnn]` | 기본(자동 → gpu_int8) | 5초 발화 ~50~80 ms, VRAM ~1 GB |
| NVIDIA GPU 를 다른 작업에 쓰는 중 | 같음 | `--device cpu` | CPU 8스레드 ~100 ms |
| 일반 노트북 (Intel/AMD, GPU 없음 또는 내장) | `onnxruntime` | 기본(자동 → CPU int8) | 코어 수에 따라 수백 ms, 실시간 가능 |
| Snapdragon X Elite | ARM64 Python + `onnxruntime` | 기본(CPU int8) | 아직 측정하지 못함 |

## 설치 프로그램 만들기

`powershell -ExecutionPolicy Bypass -File installer\build.ps1` → `installer\out\` 에 전체용·업데이트용 둘 다 만듭니다.
- Inno Setup 6 이 필요합니다. 전체용은 `models\` 에 두 모델이 있어야 합니다.
- 버전은 `dictate.py` 의 `__version__` 을 따릅니다(트레이 메뉴 아래쪽·아이콘 툴팁에 표시).
- 업데이트용만 만들려면 `-UpdateOnly`.

## 라이선스

- soritype 코드: MIT (`LICENSE`).
- 모델: Cohere Transcribe 2.0 nano, Apache-2.0 (`models/COHERE_MODEL_LICENSE.txt`). 가중치는 그대로이고 ONNX 변환·양자화만 했습니다.
- Silero VAD: MIT (`models/SILERO_VAD_LICENSE.txt`).
- 설치 때 내려받는 Python·패키지는 각자의 라이선스를 따릅니다: `THIRD_PARTY_NOTICES.md`.

soritype 은 Cohere, Silero, NVIDIA 와 관계없는 개인 프로젝트입니다.

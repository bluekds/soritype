# soritype 고급 안내

**한국어** · [English](ADVANCED.en.md)

설치 프로그램 대신 저장소에서 직접 설치하거나, 파일·마이크 받아쓰기 스크립트와 명령줄 옵션을 쓰려는 분을 위한 문서입니다. 처음 쓰신다면 [README](../README.ko.md) 의 설치 프로그램을 권합니다.

- [받아쓰기 언어](#받아쓰기-언어-1100)
- [번역해서 넣기](#번역해서-넣기-1140)
- [파일 구성](#파일-구성)
- [저장소에서 설치](#저장소에서-설치-windows)
- [파일·마이크 받아쓰기](#파일마이크-받아쓰기)
- [받아쓰기 앱 명령줄 옵션](#받아쓰기-앱-명령줄-옵션)
- [로그와 진단](#로그와-진단)
- [성능](#성능)
- [설치 프로그램 만들기](#설치-프로그램-만들기)

## 받아쓰기 언어 (1.10.0)

설정 → 받아쓴 글 → 받아쓰기 언어에서 선택합니다. `settings.json`의 `"language": "ko"`에는 ar, de, el, en, es, fr, it, ja, ko, nl, pl, pt, vi, zh 중 하나를 씁니다. `soritype.exe --lang ja`처럼 이번 실행만 바꿀 수도 있습니다. 자동 감지는 없습니다.

트레이 아이콘을 오른쪽 클릭하고 **받아쓰기 언어**를 고르세요. **설정 → 단축키 → 언어 바꾸기**에 키를 지정하면 최근에 쓴 두 언어를 오갑니다. 기본은 쓰지 않음이며 콘솔에서는 동작하지 않습니다.

언어를 바꾸면 `language`와 `previous_language`를 함께 저장합니다. `--lang ja`로 실행한 뒤 영어를 고르면 바로 전 언어는 일본어입니다. 녹음 중에 언어를 바꾸면 그 녹음부터 새 언어로 받아 적습니다.

1.9.x 이하 설치판을 업데이트하거나 이전 설정 파일을 읽으면 한국어로 시작합니다. 기존 설치가 확인되지만 이전 버전을 읽을 수 없을 때도 한국어를 유지합니다. 새 설치에서는 Windows 사용자 언어 목록 또는 선호 UI 언어 목록이나 키보드에 한국어가 있거나 지역 형식이 한국어이면 한국어, 그렇지 않으면 Windows 표시 언어를 고릅니다. 표시 언어를 읽지 못하면 선호 UI 언어 목록의 첫 항목을 씁니다. 중국어 간체와 번체는 모두 zh이고 미지원 언어는 en입니다. 설정을 잠시 읽을 수 없으면 세 번 더 시도하고, 그래도 실패하면 시작할 때 읽어 둔 언어 또는 한국어로 실행합니다. 첫 저장이 실패하면 다음 설정 저장이나 업데이트 확인 기록에 처음 정한 언어를 함께 저장합니다. 이때 명령줄로 지정한 언어는 저장하지 않습니다. 처음 정한 값은 저장되므로 Windows 언어를 바꿔도 유지됩니다. ko는 한국어 화면, 나머지는 영어 화면(Settings → Dictation → Language)입니다.

초경량은 한국어만 지원합니다. 다른 언어를 쓸 때는 먼저 표준이나 경량으로 바꾸세요. 저장된 모델이 초경량이면 명령줄까지 반영한 언어가 한국어일 때 초경량을 유지하고 다른 언어일 때 표준 모델을 씁니다. 명령줄에서 두 옵션을 함께 지정해 충돌하면 실행을 중단합니다. `--lang ko` 또는 `--model-size standard`를 쓰세요. 초경량 폴더를 직접 지정한 경우에는 다른 모델 폴더나 한국어를 고르세요. 다른 언어에서 군말 정리는 모델의 clean 모드를 쓰며 `--no-clean`은 원문 모드를 씁니다. 사전 치환은 공통이고 오른쪽이 빈 삭제 규칙은 정리를 켰을 때만 적용합니다. 일본어와 중국어는 단어 안에서도 일치하는 부분을 지우며 조각 사이와 끝에 공백을 추가하지 않습니다. 다른 언어는 공백이나 문장부호로 구분된 말을 지웁니다. 한국어 외에는 사전으로 지운 자리에서만 빈칸과 겹치는 쉼표·문장 끝 부호를 정리합니다. 다른 곳의 문장부호 앞 공백은 유지합니다.

## 번역해서 넣기 (1.14.0)

쓰는 법은 [README](../README.ko.md#번역해서-넣기)에 있습니다.

- **설정 값:** `translate_to` 는 번역할 언어 코드(기본 `en`), `translate_keys` 는 번역 키입니다(기본 `[]`, 쓰지 않음). 말하기 키와 겹치거나, 한 키로 된 켜고 끄기·언어 바꾸기 키와 겹치면 번역 키를 쓰지 않습니다. `--console` 에서는 동작하지 않습니다.
- **용어집:** 앱 폴더의 `translations.txt` 입니다. 한 줄에 `왼쪽 => 오른쪽` 하나를 적습니다. 말한 글에 왼쪽이 있으면 오른쪽으로, 오른쪽이 있으면 왼쪽으로 옮기라고 모델에 알려 줍니다. 한 번에 20개까지 쓰며, 저장하면 다음 번역부터 적용됩니다. 모델이 따르지 않을 수도 있습니다.
- **파일:** 앱 폴더의 `translator\` 에 llama.cpp 실행 파일과 모델이 들어갑니다. 받을 때 크기와 SHA-256 을 확인합니다. **번역** 탭의 **삭제**로 지웁니다.
- **동작:** 번역 키로 녹음을 시작하면 `llama-server.exe` 를 따로 켭니다. 이 PC 안(127.0.0.1)에서만 접속할 수 있고, 켤 때마다 새로 만드는 열쇠가 있어야 번역을 요청할 수 있습니다. 10분 동안 쓰지 않거나 앱을 끄면 함께 꺼집니다.
- **장치:** 음성 인식을 NVIDIA GPU 로 돌리고 GPU 메모리가 2.4 GB 넘게 남아 있으면 번역도 GPU 로 합니다. 아니면 CPU 로 합니다. GPU 메모리가 모자라 CPU 로 했다면, 2분 넘게 쉬었다가 번역할 때 GPU 를 다시 확인합니다. GPU 로 켜거나 번역하다 실패하면 앱을 다시 켤 때까지 CPU 로 합니다. 마지막으로 쓴 장치는 **번역** 탭에 나옵니다(예: 준비됨 · GPU).

## 파일 구성

받아쓰기 앱은 `soritype.exe` 입니다. 코드는 `rust/src/`, 실행에 필요한 DLL 과 고지는 `runtime/`, 음성 인식 모델은 `models/` 에 있습니다. 설정은 `settings.json`, 바꾸기 사전은 `replacements.txt` 에 저장됩니다.

## 저장소에서 설치 (Windows)

1. `git clone https://github.com/bluekds/soritype` 로 받은 폴더에서 `.\setup.cmd` 를 실행합니다. GitHub Releases 에서 이 버전의 portable zip 을 받아 `installer/portable.json` 의 크기와 SHA-256 을 확인하고 풉니다. Windows 10/11 x64 와 ARM64 를 구별합니다. Snapdragon PC 는 ARM64 네이티브 판(CPU)을 쓰세요. Snapdragon 실기 확인 중이니 문제가 있으면 알려 주세요.
2. 모델이 없으면 `setup.cmd` 가 받습니다. 공개 모델은 [Hugging Face](https://huggingface.co/bluekds/cohere-transcribe-2.0-nano-onnx)에서 먼저 받고, 필요하면 [GitHub models-v2](https://github.com/bluekds/soritype/releases/tag/models-v2)에서 받습니다.
3. `.\run_dictate.cmd` 또는 `.\soritype.exe` 를 실행합니다. 저장소를 업데이트한 뒤에도 `.\setup.cmd` 를 한 번 실행하세요.

기존 Python 판의 설정, 사전과 모델은 그대로 씁니다. 이 폴더의 `dictate.py` 를 가리키는 soritype 자동 실행은 새 앱으로 바꿉니다. `.tools`, `.python`, `.venv` 는 지우지 않습니다.

| setup.cmd 옵션 | 쓰는 법 |
|---|---|
| `-PortableZip 경로` | 인터넷에서 앱을 받는 대신 이 버전·아키텍처의 zip 을 같은 기준으로 검사합니다. 로컬 빌드는 `installer/build.ps1 -Arch both` 가 기록을 갱신합니다. |
| `-Models 경로` | `int8` 또는 `gpu_int8` 폴더나 zip, 또는 이를 담은 상위 폴더를 지정합니다. 첫 번째 인자로 경로만 주어도 됩니다. |
| `-ModelRepo 사용자/저장소`, `-ModelRevision 버전` | 개인 모델을 추가하고 선택합니다. `-Models` 와 함께 쓸 수 없습니다. |
| `-StartMenu`, `-Desktop`, `-Autostart` | 시작 메뉴, 바탕 화면 바로 가기와 Windows 시작 시 자동 실행을 각각 설정합니다. 이 저장소를 가리키는 기존 항목은 옵션 없이도 갱신합니다. 기존 바로 가기 이름은 유지합니다. 새 이름은 Windows 표시 언어가 한국어면 **soritype 받아쓰기**, 그 밖에는 **SoriType**입니다. |
| `-Stop` | 이 폴더에서 실행 중인 앱만 끄고 끝냅니다. |
| `-Log 파일` | 설치 과정을 지정한 파일에 이어 씁니다. |
| `-PythonTools` | 파일·마이크 도구와 미세조정 준비에 쓸 Python 3.12 환경도 설치합니다. |

오프라인으로 설치하려면 `.\setup.cmd -PortableZip ".\soritype-portable-1.13.0-x64.zip" -Models ".\int8.zip"` 처럼 실행하세요. ARM64 는 `soritype-portable-1.13.0-arm64.zip` 을 씁니다. NVIDIA 라이브러리나 Python 패키지는 별도 다운로드가 필요할 수 있습니다.

### 직접 학습한 모델 쓰기 (Hugging Face)

[미세조정 안내](../finetune/README.md)를 따라 한 번에 한 언어로 학습하세요. 앱은 모델에 표시된 학습 언어로 음성을 시험합니다. 표시가 없으면 한국어로 시험합니다. 학습 언어와 다른 언어도 받아쓸 수 있습니다.

1.9.0부터 **설정 → 모델**에서 지금 쓰는 모델과 장치를 확인합니다. **내 모델 추가**에서 **폴더…**로 `work\models\run1` 또는 `int8`·`gpu_int8` 폴더 하나를 고르거나 **ZIP…**으로 `int8.zip` 또는 `gpu_int8.zip`을 고릅니다. **Hugging Face…**에서는 `사용자/저장소`와 revision(기본 `main`)을 입력합니다. 이름은 한글로 바꿀 수 있습니다. 신뢰하는 출처의 파일만 추가하세요.

이 PC에서 쓸 수 있는 팩을 확인하고 다운로드 용량을 표시합니다. **취소**하면 준비하던 파일을 지웁니다. 파일 검사와 실제 음성 인식 시험을 마치면 모델을 선택하고, 녹음과 글 입력이 끝난 뒤 앱을 다시 시작합니다. CPU 팩만 있으면 CPU, GPU 팩만 있으면 지원되는 NVIDIA GPU를 씁니다. 둘 다 있으면 장치를 고를 수 있습니다. ARM64는 CPU 팩만 씁니다. 사용 중인 모델을 지우려면 먼저 다른 모델을 적용한 뒤 지울 모델을 골라 **이 모델 삭제**를 누르세요.

공개 저장소에는 토큰이 필요 없습니다. 앱은 `HF_TOKEN`, `HF_TOKEN_PATH`가 가리키는 파일, `%HF_HOME%\token`, `%USERPROFILE%\.cache\huggingface\token` 순서로 로그인 정보를 찾습니다. 로그인 정보가 있으면 **다른 토큰 쓰기**를 선택해 가려진 칸에 입력할 수 있습니다. 토큰은 저장하지 않습니다. `https://huggingface.co` 안에서 이동할 때만 토큰을 유지하며 다른 호스트로 이동한 뒤에는 돌아와도 보내지 않습니다. **마이크·시작 → 진단 정보 복사**에는 개인 모델의 출처 종류만 들어갑니다. 모델 이름, 저장소, 경로, 토큰은 빠집니다.

명령줄로 추가하려면 저장소에서는 `.\setup.cmd -ModelRepo 사용자/저장소 -ModelRevision v2` 를 실행하세요. 설치판은 설치 폴더(기본 `%LOCALAPPDATA%\Programs\soritype`)에서 `.\runtime\setup.cmd -ModelRepo 사용자/저장소` 를 씁니다. 1.5.0 에서 업데이트한 경우 루트의 `setup.cmd` 는 이전 Python 용입니다. 신규 설치에서는 루트의 `setup.cmd` 도 쓸 수 있습니다.

- 저장소에는 `onnx/gpu_int8.zip`, `onnx/int8.zip` 중 사용할 팩이 있어야 합니다(`finetune\export_model.py <이름> --zip` 이 만듭니다). 각 zip 안은 `gpu_int8/`(또는 `int8/`) 폴더에 `encoder.onnx`, `decoder.onnx`, `mel_filters.npy`, `vocab.json` 입니다.
- 저장소에 `SHA256SUMS.txt`(`<sha256>  onnx/gpu_int8.zip` 형식)가 있으면 받은 zip 을 그것으로 확인합니다.
- `-ModelRevision` 은 태그·브랜치·커밋 중 하나입니다(기본 `main`). 버전마다 태그를 붙여 두면 예전 모델로 되돌리기 쉽습니다.
- 비공개 저장소는 그 PC 에서 Hugging Face 에 로그인(`hf auth login`)하거나 `HF_TOKEN` 환경 변수를 두어야 합니다. 토큰은 명령줄에 넣지 않고 huggingface.co 에만 보냅니다.
- 폴더나 ZIP은 `setup.cmd -Models "D:\받은곳"`으로도 추가할 수 있습니다. 앱을 다시 켜면 준비한 팩을 등록하고 선택합니다.

## 파일·마이크 받아쓰기

파일과 마이크 모두 앱과 같은 14개 언어를 지원합니다. 앱 설정과 별개로 기본값은 한국어입니다. 영어는 `transcribe.py talk.wav --lang en`, 일본어는 `live.py --lang ja`처럼 지정하세요. SRT는 문장부호와 관계없이 말소리와 쉼을 기준으로 나눕니다.

파일·마이크 스크립트는 기본으로 `settings.json`의 `custom_model`에 해당하는 개인 모델을 씁니다. 선택이 없거나 해당 장치에서 쓸 수 없으면 원본 표준 모델을 찾습니다. 원본이 없으면 설정 → 모델에서 표준을 받으세요. `--model`로 지정한 폴더가 우선합니다.

저장소에서 `.\setup.cmd -PythonTools` 를 실행한 뒤 아래 `python` 대신 저장소 폴더의 `.\run.cmd` 를 씁니다(예: `.\run.cmd transcribe.py 녹음.mp4`).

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
- `--device dml`: DirectML 사용(실험용). 별도로 onnxruntime-directml 을 설치해야 합니다.
- `live.py --silence 0.8`: 문장을 확정하기 전의 쉼 길이(초). 기본값은 0.6초입니다.
- `live.py --interval 1.0`: 부분 인식 주기(초). 노트북 CPU 가 버거우면 늘리세요.
- `live.py --threshold 0.6`: 잡음을 말로 잡으면 올리세요.

## 받아쓰기 앱 명령줄 옵션

x64 에서 표준 모델에 `--model` 만 지정하면 준비된 GPU 라이브러리를 먼저 사용합니다. CPU 모델(`int8`) 폴더를 쓸 때는 지금처럼 `--device cpu` 를 붙이세요. GPU 라이브러리가 없는 PC 에서는 붙이지 않아도 CPU 로 실행됩니다. 이때 지원되는 NVIDIA 드라이버와 GPU 가 있으면 GPU 준비 방법을 한 번 알려 드립니다. `--device cuda` 를 지정했는데 라이브러리가 없으면 안내 후 종료합니다. 이때는 인자 없이 앱을 한 번 실행해 GPU 를 준비하거나 `--runtime` 으로 GPU DLL 폴더를 지정하세요.

```powershell
.\soritype.exe --show-settings
.\soritype.exe --device cpu
.\soritype.exe --device cpu --model ".\finetune\work\models\run1\int8"
```

| 옵션 | 뜻 |
|---|---|
| `--key A5` | 길게 누르기 키. 가상 키 코드 16진수(A5 = 오른쪽 Alt). 기본 `A2`(왼쪽 Ctrl). 오른쪽 Ctrl 과 한자 키는 `A3,19` |
| `--toggle A2+5B,5C` | 켜고 끄기 키 조합(`+` 로 키 묶음 구분). 기본은 왼쪽 Ctrl + Win. `off` 는 끄기 |
| `--hold 0.4` | 듣기 시작까지 눌러야 하는 시간(초). 기본 0.3 |
| `--mic N` | 마이크 선택. 번호는 `--list-devices` 로 확인 |
| `--type` | 붙여넣기 대신 글자 입력(클립보드를 쓰지 않음) |
| `--restore-delay 1.5` | 붙여넣은 뒤 원래 클립보드를 되돌리기까지의 시간(초). 기본 0.45 |
| `--lang en` | 이번 실행에서만 받아쓰기 언어 지정. settings.json보다 우선하며 저장하지 않음 |
| `--no-clean` | 군말·반복 정리 끄기 |
| `--no-space` | 끝에 띄어쓰기를 붙이지 않음 |
| `--verbose` | 받아쓴 글을 콘솔에도 표시 |
| `--log 받아쓰기.txt` | 받아쓴 글을 파일에 남김 |
| `--device cpu` 또는 `--device cuda` | CPU 또는 NVIDIA GPU 선택. ARM64 는 CPU 전용이고 `dml` 은 CPU 로 동작합니다. |
| `--model-size standard\|light\|tiny` | 표준·경량·초경량 중 이번 실행에서 쓸 크기 |
| `--model 폴더`, `--threads N` | 직접 쓸 모델 폴더와 CPU 스레드 수 |
| `--models 폴더`, `--runtime 폴더` | 모델 상위 폴더와 DLL 폴더 |
| `--settings 파일`, `--replacements 파일` | 설정과 바꾸기 사전 경로 |
| `--autostart on` 또는 `off` | 자동 실행 등록 또는 해제 |
| `--show-settings`, `--console` | 설정 창 또는 콘솔 모드 |
| `--help`, `--version` | 도움말 또는 버전 표시 |

설정 창(트레이 아이콘 클릭)에서 고른 단축키·마이크 등은 `settings.json` 에 저장됩니다. 명령줄 옵션이 있으면 그것이 우선합니다.

### 모델 크기 선택

1.9.0부터는 공개 모델 폴더를 그대로 두고 개인 모델을 `models\custom\<id>\`에 보관합니다. `model.json`에는 표시 이름과 출처가, 각 장치 폴더에는 `SOURCE.txt`가 있습니다. 처음 켜면 기존 `int8`·`gpu_int8`의 `SOURCE.txt`를 찾아 개인 모델을 옮깁니다. 표준을 쓰던 PC에서 선호 장치용 개인 팩이 있을 때만 해당 모델을 선택합니다. 같은 저장소와 revision은 한 모델로 묶습니다. 이전에 원본을 덮어썼다면 원본을 처음 고를 때 한 번 받아야 합니다.

1.8.0으로 되돌리면 개인 모델 폴더를 인식하지 못해 원본을 다시 받을 수 있으며, 설정을 저장하면 개인 모델 선택이 지워집니다.

`settings.json`의 `custom_model`은 개인 모델의 id입니다. 없거나 올바르지 않으면 `model_size`로 원본을 고릅니다. `--model DIR`과 `--model-size`는 저장한 개인 모델보다 우선합니다.

1.7.0부터 `settings.json`의 `model_size`에는 `standard`(기본), `light`, `tiny` 중 하나를 씁니다. 키가 없거나 값이 잘못되면 표준을 씁니다. `--model-size standard|light|tiny`는 이번 실행에만 우선합니다. 예를 들어 `soritype.exe --model-size light`로 실행하거나 `soritype.exe --fetch --models C:\soritype\models --device cpu --model-size tiny`로 미리 받을 수 있습니다.

| 값 | 모델과 폴더 | 파일 합계 | 글자 오류율 | 5초 지연 | 메모리 대기 / 최대 |
|---|---|---:|---:|---:|---:|
| standard | Cohere `int8` 또는 NVIDIA `gpu_int8` | 897.96 MB | 4.38% | 96.2 ms | 983 / 1,186 MB |
| light | Cohere q4-128-a4 `int4` | 453.03 MB | 4.39% | 161.5 ms | 567 / 773 MB |
| tiny | Moonshine tiny-ko fp32 `moonshine_tiny` | 112.93 MB | 8.61% | 107.3 ms | 294 / 319 MB |

i7-13700KF CPU, 앱 기본 스레드(인코더 8, 디코더 4, 초경량은 8/8)로 잰 값입니다(2026-12-19).
- **오류율:** FLEURS 한국어 test 첫 300개에서 공백과 기호를 뺀 합산 CER 입니다. 표준과 경량은 원음 기준입니다. 초경량은 앱처럼 VAD로 앞뒤 무음을 잘랐을 때 8.61%, 원음을 앱의 분할 규칙으로 처리했을 때 8.78%입니다. CPU 4스레드로 처리해도 세 모델 모두 출력 300개가 같았습니다.
- **지연:** 첫 음성의 앞 5초를 3회 예열 후 20회 처리한 중앙값입니다. 모델 로딩, 말소리 감지, 글 넣기는 빠집니다.
- **메모리:** 엔진과 말소리 감지만 띄운 프로세스의 전용 작업 집합(작업 관리자 메모리 열)이고, 3회 중앙값입니다. 대기는 약 30초 발화를 받아쓰고 10초 뒤, 최대는 5초 발화 5회와 약 30초 발화 1회를 받아쓰는 동안 관측한 값입니다. 앱 전체(트레이, 창, 마이크)는 포함하지 않습니다.
- 크기는 압축 전 CPU 추론 파일 기준입니다.

초경량은 시작 토큰을 포함해 초당 최대 16토큰을 생성합니다. 24초 이하의 음성은 한 번에 인식합니다. 더 긴 음성은 마지막에 최소 3초를 남기면서 8~24초 구간의 가장 긴 쉼에서 나눕니다. 쉼이 없으면 가장 조용한 20 ms 구간을 고릅니다. 무음은 조각마다 따로 판단합니다. 짧은 한마디는 음량 변화가 작아도 인식합니다. 불완전한 UTF-8 바이트는 버립니다. 숫자가 한글로 나오고 문장부호가 적으며 짧고 빠른 말은 끝이 잘릴 수 있습니다.

경량은 CPU용 MatMulNBits, 초경량은 CPU에서 검증한 병합 디코더를 사용하므로 `--device cuda`를 줘도 CUDA 런타임을 받지 않습니다. 설정 → **모델**에서 크기를 고르고 **적용**을 누르면 필요한 팩을 검사합니다. 파일이 없을 때만 용량을 확인하고 **받기**를 누르세요. 준비가 끝나면 진행 중인 받아쓰기가 끝날 때 앱이 자동으로 다시 시작됩니다. 받기를 취소하거나 실패하면 기존 모델을 유지합니다. 표준으로 돌아갈 때 기존 장치 설정을 유지합니다. 자동 선택에서는 사용 가능한 GPU와 GPU 모델이 있으면 이를 우선합니다. 개인 `SOURCE.txt` 모델은 표준에서만 씁니다.

`--model DIR`은 크기 선택보다 우선합니다. Cohere는 `encoder.onnx`, `decoder.onnx`, `mel_filters.npy`, `vocab.json`을 사용합니다. 배포한 경량 팩의 `NOTICE.txt` SHA-256이 일치하고 `SOURCE.txt`가 없는 폴더는 CPU로 실행합니다. 직접 양자화한 Cohere 폴더에는 `--model-size light`를 함께 지정하면 경량으로 표시하고 CPU로 실행합니다. 저장된 크기는 직접 지정한 폴더에 적용하지 않습니다. Moonshine은 항상 CPU로 실행하며 `tokenizer.json`과 `encoder_model.onnx`, `decoder_model_merged.onnx`를 사용합니다. 두 ONNX 파일은 `onnx` 하위 폴더에도 둘 수 있습니다. 진단 명령 `--self-test`에도 `--model-size`를 지정할 수 있습니다.

**Powered by Moonshine AI** · 초경량에는 [Moonshine AI Community License](../installer/MOONSHINE-LICENSE.txt)가 적용됩니다. 설치본과 portable에는 `runtime/licenses/MOONSHINE-LICENSE.txt`가 포함됩니다.

## 로그와 진단

- 앱은 `--log 파일` 을 지정하면 그 파일에 시각과 받아쓴 글을 이어 씁니다. 공유할 때 개인정보를 확인하세요.
- 설치 프로그램은 `/LOG="경로"`, `setup.cmd` 는 `-Log "경로"` 로 기록할 파일을 지정합니다. 자동으로 기존 Python 판의 `setup.log` 를 갱신하지 않습니다.
- 앱 폴더에서 `.\soritype.exe --self-test --device cpu --runtime .\runtime --models .\models` 로 CPU 모델과 실행 환경을 검사할 수 있습니다. GPU 준비 실패 기록은 `runtime\<버전>\gpu-failed` 에 남을 수 있습니다. 장치 목록은 `--list-devices` 로 봅니다.

## 성능

인식 시간은 말한 길이, CPU 스레드 수와 GPU 에 따라 달라집니다. x64 에서 NVIDIA GPU 를 쓰려면 지원하는 드라이버, GPU 모델과 CUDA 라이브러리가 필요합니다. CPU 로도 쓰려면 `int8` 모델을 준비하세요.

**측정 조건**
- **정확도:** [FLEURS](https://huggingface.co/datasets/google/fleurs) 한국어 test 앞 300문장. CER 은 공백과 문장부호를 빼고 계산했습니다.
- **속도:** 5초 발화 하나(mel + 인코더 + 디코딩)를 4회 예열한 뒤 20회 잰 중앙값입니다. 녹음, 말소리 감지, 글 넣기는 빠집니다.
- **측정 PC:** RTX 4090 + i7-13700KF, onnxruntime 1.32, 2026-12. 같은 PC 에서 1.5.0(Python)도 함께 쟀습니다.

| 장치 / 모델 | FLEURS CER | 5초 발화 | (참고) 1.5.0 Python |
|---|---:|---:|---:|
| RTX 4090, `gpu_int8` | 4.46% | 39 ms | 43 ms, CER 4.46% |
| i7-13700KF CPU, `int8`, 8스레드 | 4.38% | 92 ms | 94 ms, CER 4.46% |

**앱 전체 (1.5.0 Python ↔ 1.6.0 Rust, 같은 PC)**
공개 음성 5초를 가짜 마이크로 넣고, 키를 뗀 뒤 입력창에 글자가 들어갈 때까지 잰 중앙값입니다(앱마다 20번 × 5회). 말소리 감지로 앞뒤 조용한 부분을 잘라 내고 인식하므로 위의 엔진 시간보다 짧을 수 있습니다.

| | 1.5.0 Python | 1.6.0 Rust |
|---|---:|---:|
| GPU, 녹음 중 GPU 깨워 두기(기본) | 69 ms | 52 ms |
| GPU, 깨워 두기 끔(배터리) | 143 ms | 130 ms |
| CPU (`int8`) | 95 ms | 88 ms |
| 앱 준비 시간 GPU / CPU | 2.4 s / 1.9 s | 1.8 s / 1.4 s |
| 커밋 메모리, CPU 대기 / 녹음 중 최대 | 1.7 GB / 2.2 GB | 1.0 GB / 1.0 GB |
| 스레드 수 (CPU) | 47 | 17 |

측정: `rust/tests/app_compare.py`, RTX 4090 + i7-13700KF, 2026-12-19([앱 비교 기록](../rust/STAGE3.md#앱-비교-기록-2026-12-19)).

- **메모리:** 공개 음성을 받아쓰고 10초 기다린 뒤 RAM(작업 집합)은 GPU 약 0.1 GB, CPU 약 1.0 GB, GPU 메모리는 약 1.0 GB 였습니다. 1.5.0 보다 조금 작습니다. 60초 동안 쓰지 않으면 작업 집합을 더 줄입니다.
- **양자화:**
  - GPU 는 int8 가중치(MatMulNBits) + fp16 연산입니다. fp16 과 정확도·속도가 같고, GPU 메모리와 크기는 약 60% 입니다.
  - CPU `int8` 은 인코더 FFN `down_proj` 48개를 fp32 로 남겼습니다. 전부 int8 로 하면 숫자를 한글로 쓰는 등 FLEURS CER 이 4.7% → 6.0% 로 나빠졌습니다.
- **Intel·AMD GPU:** DirectML 시험에서 fp16 은 출력이 틀리고 fp32 는 CPU 보다 느려 쓰지 않습니다.
- 측정 방법과 원시 기록: [엔진 비교](../rust/STAGE1.md), [메모리](../rust/MEMORY.md).

## 설치 프로그램 만들기

빌드 환경과 재현 검사는 [Windows x64와 ARM64](../rust/ARM64.md)를 참고하세요. Python 설치기는 `v1.5.0` 태그에서 빌드합니다. Python 비교 시험을 다시 할 때는 별도로 받은 해당 태그의 경로를 `SORITYPE_PYTHON_BASELINE` 에 지정합니다.

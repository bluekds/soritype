# 4a 검수 · 업데이트와 온라인 설치 구성 요소

대상은 Windows x64 앱 내부다. 설치기와 기존 Python 파일은 변경하지 않았다. 4b에서는 설치 표식과 모델·런타임 배치, 1.5.0 이전, 제거와 복구 동작을 아래 계약에 맞춰야 한다.

## 구현

- `src/update/release.rs`는 [릴리스 목록](https://api.github.com/repos/bluekds/soritype/releases?per_page=30)에서 명시적으로 공개된 정식 릴리스 중 버전 숫자 세 개가 가장 큰 것만 고른다. 해당 파일이 빠지거나 이름·호스트·크기(1~67,108,864 B)·소문자 SHA-256이 다르면 실패한다. 현재 개발판 1.6.0-alpha.1은 비교할 때만 1.6.0으로 본다. 배포 전 같은 숫자의 정식판 전환을 미리보기 사용자에게 안내해야 한다.
- `state.rs`와 `src/config.rs`는 60초 초기 대기, 1시간 재평가, 24시간·시계 역행·알린 버전 재발견, 켤 때 깨우기, 수동 확인, 중복 차단, 성공 시각과 알림 버전 병합 저장을 담당한다. 꺼둔 동안도 수동 확인할 수 있다. 수동 확인과 같은 버전 재발견은 풍선 알림을 만들지 않는다. 재확인 실패 시 이전 정보를 보존한다.
- `install.rs`는 시작 지연 뒤 유휴 시와 설치 직전에 `.cache/update/soritype-update-*`만 치운다. 사용자가 업데이트를 누르면 검증한 파일을 같은 폴더에서 이름 변경하고 설치 위치를 다시 확인한다. `/SILENT /SP- /NOCANCEL /relaunch=1`로 실행하며 job 이탈 플래그로 실패하면 그 플래그만 빼고 재시도한다. 실행 성공 후 앱 종료, 실패 시 다시 설치 가능 상태로 돌아간다. API digest는 게시 계정 자체 침해에 대비한 서명을 대신할 수 없다.
- `src/ui/{mod,model,view,diagnostics}.rs`에서 업데이트 탭·트레이·알림·릴리스 링크·지역 시각·진행률을 연결했다. `src/ui/provision.rs`는 모델 복구와 장치 변경을 관리한다. `src/main.rs`와 `src/lib.rs`에서 다운로드 명령과 모듈을 연결했다.
- `http.rs`는 reqwest 0.13.5의 native-tls와 tokio 1.54.2 단일 스레드 런타임을 사용한다. `proxy.rs`에서 HTTPS_PROXY만 전송에 쓰고 NO_PROXY를 적용한다. HTTP·HTTPS·ALL·NO·FTP_PROXY 중 하나라도 설정되면 수동 설정을 보지 않는다. 그 밖에는 WinHTTP의 WinHttpGetIEProxyConfigForCurrentUser로 현재 사용자 수동 프록시와 예외를 읽는다. HTTPS 전용 매핑, 단일 서버, `<local>`과 와일드카드를 처리한다. 원래 Python urllib처럼 PAC와 WPAD 스크립트를 자체 실행하지 않는다. 로컬 TLS 서버로 수동 설정과 우회 분기를 주입해 시험했다. 실제 회사망의 인증·자동 구성은 미검증이다.
- 전송은 GET만 쓰며 HTTPS 연결과 매 이동을 검사한다. 이동은 최대 10회, 자동 리디렉션과 라이브러리 자체 재시도는 껐다. 목록은 8 MiB, 연결·읽기 15초와 총 60초, 업데이트 파일은 60초와 총 900초다. 모델·wheel은 파일별 총 3,600초이며 429·5xx·연결 오류에 최초 요청 뒤 최대 세 번 재시도한다. 대기는 1·2·4초에서 Retry-After에 따라 최대 60초까지 늘어난다. SHA-256은 sha2 0.11.3을 쓴다.
- 대용량 부분 파일은 `ID-크기-해시.part`와 `.validator`다. 강한 ETag 또는 Last-Modified가 있으면 Range·If-Range를 보낸다. 206의 시작·끝·전체·validator를 검사하며 200은 다시 쓰고 416은 완성본 해시 확인 또는 초기화한다. 재개 시 하드 링크 부분 파일을 거부한다. 업데이트 파일은 재개하지 않고 실패 시 부분 파일을 지운다.
- `archive.rs`는 zip 6.0.0의 이름 인덱스에서 같은 이름이 합쳐질 수 있어 추출 전 중앙 디렉터리 레코드도 읽는다. 절대·상위·대체 스트림·예약 이름·중복·링크·재분석 지점·과대 크기를 거부한다. 해제 총량은 3 GiB다. 모델은 지정 목록만 허용하고 wheel의 미사용 파일은 쓰지 않는다. 게시 전에 파일별 검증과 자식 프로세스 자체 시험을 끝낸다. 기존 폴더는 같은 상위 폴더의 `*.previous-.staging-*`로 보존하고 새 이름 변경 실패 시 복구한다. 중단된 교체는 아래 복구 규칙을 따른다.

## 고정 manifest

`src/update/manifest.json`에 전체 URL, 바이트 수, SHA-256, ZIP 상대 경로와 추출 대상, 멤버별 바이트 수와 SHA-256을 넣었다. 아래 링크는 해당 파일의 정확한 URL이다. 아래 v2와 wheel은 전체 GET 없이 확인했다. v1 실물은 별도 표에 기록했다.

| 파일 | 바이트 | SHA-256 | 사용 멤버 |
|---|---:|---|---:|
| [gpu_int8.zip](https://github.com/bluekds/soritype/releases/download/models-v2/gpu_int8.zip) | 495,289,830 | `b9af517b5aff2d7fb53ce13b9892b1d91593ea6000386644c7ae788878e6985c` | 6 |
| [int8.zip](https://github.com/bluekds/soritype/releases/download/models-v2/int8.zip) | 559,952,572 | `f2aab2fa23adf93bf670fe1fc7819a05aab0445389e2bb4833d93e4edcd572f5` | 6 |
| [onnxruntime_gpu-1.32.0-cp312-cp312-win_amd64.whl](https://files.pythonhosted.org/packages/ee/3b/6ce3c2548db5f8f3e639373640fa7f7fcdbcbce7b754971c0b293ab105b5/onnxruntime_gpu-1.32.0-cp312-cp312-win_amd64.whl) | 157,765,830 | `d8bc5d7668872889d605c1e7253581e021db7dea41a142ad2ab78d6d96f3f289` | 3 |
| [nvidia_cuda_runtime-13.5.76-py3-none-win_amd64.whl](https://files.pythonhosted.org/packages/37/8c/a1a67a5279c74ee8c81645b7525f20fe9a7470015d5af6c6a0146a9b6977/nvidia_cuda_runtime-13.5.76-py3-none-win_amd64.whl) | 2,799,982 | `424d690b162ede9cfca058fb9f48a195d34cd67a424040a75fceb467b5caf9c8` | 2 |
| [nvidia_cublas-13.11.0.59-py3-none-win_amd64.whl](https://files.pythonhosted.org/packages/a9/c8/1cffcc871945b15f841dc38b0667cc9c47581e355765f6a334e5718bdf5f/nvidia_cublas-13.11.0.59-py3-none-win_amd64.whl) | 382,714,188 | `d588500dea1bbb55139862456cfb9d869c984ffd408a28f04351a47f19eec3b0` | 3 |
| [nvidia_cudnn_cu13-9.29.0.40-py3-none-win_amd64.whl](https://files.pythonhosted.org/packages/72/1f/be49a32a69014d8fb1d11542928deb9bb23c187c8164a3b4d091d33986a4/nvidia_cudnn_cu13-9.29.0.40-py3-none-win_amd64.whl) | 408,467,699 | `62d58751d449331dd064c94935a8c89b39c8812b27c10b793e1c457f7a87b0c5` | 11 |

- [models-v2](https://github.com/bluekds/soritype/releases/tag/models-v2) 릴리스 API 크기·digest와 `setup.ps1`의 두 modelSha가 일치했다. 각각 마지막 32,768바이트만 Range GET했다. 중앙 디렉터리 경로·크기·CRC32를 로컬 공개 모델 각 6개와 대조하고 그 파일들의 SHA-256을 고정했다. Silero는 설치본의 `models/silero_vad.onnx`에 포함한다.
- [ORT GPU](https://pypi.org/pypi/onnxruntime-gpu/1.32.0/json), [CUDA runtime](https://pypi.org/pypi/nvidia-cuda-runtime/13.5.76/json), [cuBLAS](https://pypi.org/pypi/nvidia-cublas/13.11.0.59/json), [cuDNN](https://pypi.org/pypi/nvidia-cudnn-cu13/9.29.0.40/json)의 PyPI JSON으로 wheel 4개를 고정했다. 합계 951,747,699바이트다. 같은 버전의 설치된 RECORD에서 이름을 확인하고 실제 파일을 해시했다. CUDA provider 1개·NVIDIA DLL 13개(그중 cuDNN 10개)·LICENSE 및 ThirdPartyNotices 5개다. 별도로 `core` 7개는 개발 CPU runtime의 ORT 코어·shared, VC 4개와 PortAudio다. 4b에서 동일한 바이너리를 사용한다.
- `src/update/models.rs`의 `PUBLIC_HF`를 켰다. [bluekds/cohere-transcribe-2.0-nano-onnx](https://huggingface.co/bluekds/cohere-transcribe-2.0-nano-onnx/tree/9f20036dcea6cd9ee9bc4abf7a1c743d4ee1a79e)의 커밋 `9f20036dcea6cd9ee9bc4abf7a1c743d4ee1a79e`에서 `onnx/<ID>.zip`을 익명으로 먼저 받는다. 두 파일 모두 HEAD에서 302로 `us.aws.cdn.hf.co`에 이동한 뒤 200과 표의 크기를 반환했다. HTTPS 이동 대상 호스트를 제한하지 않는다.
- 공개 모델은 두 공급원에 같은 manifest 크기·SHA-256과 완성본 캐시를 쓴다. HF 실패 시 남은 시간 안에 GitHub models-v2로 한 번 전환한다. 같은 주소의 재시도는 이어받기를 허용하고 공급원 전환 전에는 조각과 validator를 삭제한다. 해시 불일치도 조각을 지운다. 전환과 각 요청 직전에 취소 파일을 확인한다.
- 설치기에는 모델 ID별 최대 수신량을 표시한다. 재시도 중에는 이전 수신량을 따라잡을 때까지 표시가 멈추고, 검증 성공 후 마지막 KiB 눈금을 채운다. `tests/http_fixture.rs`에서 HF 성공·404·503·HTML·해시 오류·전송 중단·취소 파일을 로컬 HTTPS로 시험한다.
- 개인 경로는 명시적 `--model-repo`와 `--model-revision`(기본 main)만 사용한다. 비공개 인증은 4b 호출자가 기존 Get-HfToken 방식으로 구한 값을 해당 자식의 HF_TOKEN 환경에만 넣는다. Rust가 로그인 캐시 파일을 직접 탐색하지 않는다. 첫 HF 원본 요청에만 bearer를 붙이고 이동 요청·자체 시험·로그·인자에 넘기지 않는다. SHA256SUMS.txt의 해당 항목이 있으면 확인한다. 없는 경우 1 GiB 상한, 구조 및 자체 시험, 실제 해시를 SOURCE.txt에 기록하는 방식이며 독립적인 게시자 검증은 없다. 개인 ZIP은 고정 길이가 없어 실행 간 재개를 하지 않는다. 공개 모델로 대체하지 않는다.

## 검수 반영과 호환성

### GPU 준비와 동의 (opus B1·I5)

- GPU 확인은 별도 `--gpu-probe` 프로세스가 담당한다. System32의 nvcuda.dll만 열고 cuDriverGetVersion, cuInit, 장치 0의 compute capability를 확인한다. 8초를 넘기면 중단한다. CPU 강제 시작은 이 과정을 건너뛴다. 시험 PC에서 CUDA API 13050, SM 89, 드라이버 파일 버전 정수 9007199255791715를 읽었다.
- manifest의 최소 API **13000**은 ORT 1.32.0 GPU와 CUDA runtime 13.5.76, cuBLAS 13.11.0.59, cuDNN 9.29.0.40 cu13 묶음의 CUDA 주 버전 13을 기준으로 잡았다. Windows 드라이버의 제품 버전과 구별한다. 로컬 고정 DLL의 CUDA fatbin에서 ORT provider의 기계어 SM 75·80·86·89·120과 PTX 120, cuBLAS의 SM 75·80·86·90·100·120, cuBLASLt와 cuDNN precompiled의 SM 75~121 양끝을 확인했다. 이에 따라 **7.5~12.1**을 사전 후보로 제한한다. 모든 중간 세대가 동작한다고 보장하지 않는다. PTX JIT·드라이버 세부 버전·VRAM은 실제 CUDA 자체 시험으로 판정한다. 다른 세대 실기 확인이 필요하다.
- 자동 경로는 로컬 파일만 쓴다. 유효한 GPU 모델이 있으면 CPU 준비 신호 뒤 기존 runtime·이전 버전·.venv·검증된 캐시를 조사한다. CPU 모델이 없으면 같은 재사용 작업을 기동 작업자에서 한다. 부족한 wheel이 있으면 총량을 올림한 MB 버튼을 보여 준다. 모델도 없으면 합계 상한 1,448 MB를 표시한다. 장치 콤보 변경만으로 받지 않는다. 이미 설치기에서 GPU를 선택한 경우에만 4b가 CUDA `--fetch`를 호출한다.
- 실패 시 `runtime/<버전>/gpu-failed`에 driver(API), build(Windows 파일 버전), sm, 내장 manifest SHA-256, code, time(Unix 초)을 저장한다. 자체 시험은 실제 종료 코드, 시간 초과는 -2, 앱 내 CUDA 로드 후 CPU 폴백은 5다. 같은 조건에서 다시 자동 준비하지 않는다. 드라이버·SM·manifest 변경 또는 사용자 재시도로 다시 허용하며 성공 시 기록을 지운다. 용량 안내와 취소는 실패로 처리하지 않는다.
- 공개 ZIP과 wheel은 크기와 SHA-256을 재확인한 뒤 재사용한다. wheel별 검증이 끝난 추출 파일은 `win-x64-gpu.pending`에 보관한다. 재시도 때 허용 멤버만 새 staging으로 복원한다. GPU 게시 성공 후 wheel·pending을, 모델 게시 성공 후 공개 ZIP을 삭제한다. 실패 대비 디스크 공간은 추출본과 압축본을 함께 계산한다.

### models-v1 호환성 (opus I1)

[models-v1 GPU ZIP](https://github.com/bluekds/soritype/releases/download/models-v1/gpu_int8.zip)을 한 번 받아 GitHub digest, 중앙 디렉터리, 실물 여섯 파일을 대조했다. 아래 두 멤버 외에는 v2와 같다. `manifest.legacy`는 여섯 개 전체를 한 세트로 허용한다. 기존 v1을 계속 사용하며 마이크·시작 탭에서만 선택적으로 새 모델을 받는다. SOURCE.txt가 있는 사용자 모델은 원래 저장소에서 복구한다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| gpu_int8.zip | 495,279,767 | `b9a56fd7193825bf7ecda2356a1dfd62a851ec9d3a62a34ddd6bd180cb08f233` |
| encoder.onnx | 431,797,203 | `abcba31b8e6e8fa596be4381d5de641c5c3bddacc4123d307fe2eb9567168ccd` |
| NOTICE.txt | 494 | `17cc8f84a68abd34a52b3986a1721cdee87d38c4065696fc8995d9eba86ddd5c` |

CUDA 자체 시험이 종료 코드 0을 반환했다. 같은 v1에서 공개 FLEURS ko test 앞 30문장의 토큰 열은 Python mel 주입 **30/30**, Rust mel **30/30** 일치했다. 로컬 기록은 `.cache/tmp/models-v1/check.log`와 `fixtures/{cuda,rust-v1}.jsonl`에 있다.

### 준비 시간과 120초 예산 (opus I2·agy 중요 4)

트레이 등록 시도와 요청된 창 표시 뒤에 검증 작업자를 시작한다. 복구 버튼과 진행률은 마이크·시작 탭에 둔다. 모델이 없으면 사용자가 받을 때까지 트레이를 유지한다. 이때 ready를 보내지 않는다. 제어·훅·엔진 예열과 트레이 등록이 모두 끝나야 ready를 보낸다.

`runtime/<버전>/verified.json`은 볼륨·파일 ID, 크기, 마지막 수정 시각으로 SHA-256 결과를 재사용한다. 개인 모델 자체 시험의 성공 기록은 모델·Silero·runtime 파일 지문, manifest, 장치와 드라이버에 묶는다. 파일 ID를 얻지 못하면 직접 검사한다. 다운로드와 게시 시에는 새로 검증한다. 이 기록은 로컬 폴더에 쓰기 권한이 있는 공격자를 방어할 수 없다.

실제 앱은 실행하지 않았다. 아래는 개발 CPU 코어·두 모델·설치된 wheel 멤버 **2,766,164,104 B**의 검증 비용이다. 따뜻한 경우 release 시험 실측, 차가운 경우 순차 50 MB/s와 파일 열기 40개 × 20 ms를 가정한 계산이다. OS 캐시를 강제로 비우지 않았다.

| 파일 캐시 | 검증 기록 없음 | 기록 있음 |
|---|---:|---:|
| 따뜻함 | 1.544초 | 7.20 ms (3회 중앙값) |
| 차가움 | 약 58초 (읽기 55.3초 + 열기·해시) | 약 0.8초 + 기록 읽기 |

별도 1초 무음 자체 시험 3회 중앙값은 CPU 1.45초, CUDA 2.13초다. 실제 앱의 입력 준비와 트레이 시간은 포함하지 않는다. 차가운 디스크에서 설치된 GPU 파일과 모델을 추가로 2.2 GB 다시 읽고, 탐지 8초·엔진 및 UI 10초를 잡으면 기록 없이 약 120초, 기록이 있으면 약 63초다. 100 MB/s에서는 기록 없이 약 71초다. 50 MB/s 이하, 바이러스 검사, 개인 모델 자체 시험(단독 제한 120초), 복구 동의 대기까지 포함한 최악값은 **120초 이내 보장 불가**다. 4b에서 실제 부팅 직후 시험하고, 시간 초과 시 이전 앱 복귀를 유지한다. CPU가 먼저 준비되는 경우 백그라운드 GPU 준비 시간은 ready에 더하지 않는다.

### 나머지 검수 처리

- opus I3·S1, agy 중요 1을 반영했다. PID·원자 카운터·시각을 조합한다. 게시 실패면 되돌리고 성공하면 백업을 지운다. 다음 기동 시 종료된 PID의 엄격한 staging 이름과 지정 대상의 백업만 정리한다. 대상이 사라졌으면 백업부터 복원한다. 프로세스 상태가 불확실하면 남긴다.
- opus I4·S9, agy 중요 3을 반영했다. 아래 종료 코드와 JSON을 쓴다. Silero 누락은 전송 전에 거부하며 콘솔을 붙이지 않는다.
- opus S2·S4~S7·S13, agy 사소 1·3·5를 반영했다. 정책 오류와 설치 실패 사유를 보존하고, 동률은 첫 릴리스를 쓴다. 설치기 표준 핸들은 null이다. 첫 확인은 update_checked와 update_notified만 기록한다. 알림·개인정보 문구, 포커스 이동, 실제 자산 크기 표시를 복원했다. 파일을 모르는 시점에는 과거의 4 MB를 추정해 쓰지 않는다.
- opus S3·S8·S12, agy 사소 2·4를 반영했다. 완성 파일도 검증·재사용하고 ZIP의 ASCII 제어 문자를 거부한다. 실행 파일의 폴더를 신뢰 경계로 두고 그 아래의 정션은 거부한다. 설치 루트 외부의 임시 경로는 조상도 검사한다. 수동 프록시는 공백·세미콜론과 HTTPS 스킴·포트 예외를 처리한다.
- opus S10·S11·S14, agy 중요 2·사소 5를 반영했다. 토큰 양끝 공백을 제거하고 같은 호스트로 이동해도 재전송하지 않는다. 이름이 바뀐 저장소는 최종 원본 이름으로 지정해야 한다. 가짜 헤더 조립만 시험했다. 개인 모델은 중단 후 같은 실행에서도 처음부터 다시 받는다. HF에는 GitHub ZIP과 같은 바이트를 올리는 조건이다. 다르게 압축할 경우 공급원별 크기·해시를 별도로 고정해야 한다.

## 4b 설치기 계약

1. 수동 신규 설치 때만 임시 모델 폴더와 임시 CPU runtime을 준비한다. Silero를 먼저 넣는다. 1.5.0 이전 및 앱 업데이트는 기존 모델을 검사하고 `--fetch`를 호출하지 않는다. `soritype.install` 일반 파일을 exe 옆에 둔다. 이 표식, `soritype.exe`와 기존 Inno HKCU InstallLocation의 볼륨·파일 ID가 모두 맞아야 업데이트가 가능하다. 저장소·portable에는 표식을 넣지 않는다.
2. 명령 예시는 `soritype.exe --fetch --device cpu --runtime "<임시 루트>\runtime" --models "<임시 루트>\models" --cancel-file "<임시 루트>\cancel"`이다. 경로는 절대 경로다. CUDA면 device를 cuda로 바꾼다. CUDA provider가 없는 기본 runtime이면 ZIP을 먼저 검증·해제한 뒤 GPU 묶음을 준비해 임시 모델로 자체 시험한다. CUDA 요청이면 ZIP 전송 전에 드라이버와 장치 범위를 확인한다. 실패 시 CPU 모델 추가 수신 동의를 받는다. GPU runtime의 최종 상대 경로는 `runtime/<앱 버전>/win-x64-gpu`다. 임시 루트에서 이 폴더까지 설치 대상으로 옮긴다.
3. 표준 출력을 상속한 파이프로 연결하고 종료 전에 계속 읽는다. UTF-8 JSON 한 줄마다 LF다. 시도 시작, MiB 경계 및 알려진 크기 도달 시 아래처럼 쓴다. 수치는 바이트이고 attempt는 1부터 4다. aggregate_received는 현재까지 등장한 파일별 현재 위치의 합이고 aggregate_known_total은 등장한 파일의 알려진 크기 합이다. 재시작 때 위치가 줄거나 다음 wheel에서 합계가 늘 수 있다. 개인 모델 전체 크기는 null이다. 단일 파일 100% 이후에도 해시·해제·자체 시험을 기다린다.

```json
{"event":"progress","id":"int8","received":1048576,"total":559952572,"aggregate_received":1048576,"aggregate_known_total":559952572,"attempt":1}
{"event":"done"}
```

4. 종료 코드 0만 성공이다. 실패하면 stdout에 `{"event":"error","kind":"hash","code":11}` 형태로 한 줄을 쓴다. 2 arguments(필수 Silero 누락 포함), 6 network, 7 cancelled, 8 self_test(드라이버 불일치 포함), 9 disk_full, 10 permission, 11 hash, 12 invalid(패키지 구조 오류)다. DLL 검색 초기화 실패 3은 인자 처리 전이라 JSON이 없다. stderr는 별도로 연결한다. 취소는 이번 실행 전용 파일을 만든 후 프로세스가 끝날 때까지 기다린다. 해시나 파일 복사 중에는 해당 작업이 끝나야 반영될 수 있다. 4b는 임시 모델의 `.downloads`와 wheel 캐시를 재시도 사이에 유지하고 설치 대상으로 복사하지 않는다.
5. 기존 앱이 CPU로 준비되면 `gpu.rs`가 다른 스레드에서 기존 runtime·이전 버전·.venv 순으로 해시가 맞는 파일을 찾는다. 같은 볼륨은 하드 링크, 실패 시 새 복사본을 쓴다. 부족한 wheel만 동의 후 하나씩 검증·추출하고 게시 후 삭제한다. 전체를 다시 검증하고 별도 `--self-test --device cuda` 통과 후 게시한다. 녹음과 출력 정리 후 재시작한다. 실패해도 CPU는 유지하고 설정의 마이크·시작 탭에서 재시도한다. GPU 모델이 없으면 받기 버튼으로 선택하게 한다. GPU 제거와 CPU 강제 실행 때 int8이 없으면 복구를 묻는다. 사용 가능한 모델이 전혀 없으면 재시도 또는 종료를 고른다. SOURCE.txt가 있는 모델은 공개 파일로 덮어쓰지 않는다. 개발자의 명시적인 `--runtime`·`--model`은 자동 관리에서 제외한다.

## 검증

- 기본 73개 통과. 제어 재생 ID 75/75, `tests/update_state.rs` 5개, `http_fixture.rs` 8개, `packages.rs` 8개 포함. 127.0.0.1 TLS와 프록시 CONNECT는 시험 중 생성한 인증서만 시험 클라이언트에 추가했다. 시스템 저장소를 변경하지 않았다. 500·429·느린 본문·HTTPS 하향 이동·우회·206/200/416·크기·해시·취소·가짜 설치기, 중복 작업·시계 역행, 압축 공격·가짜 wheel·링크·복사·게시 실패를 시험했다.
- 기존 별도 6개와 로컬 manifest 재검증, 검증 비용 측정, GitHub 목록 live 시험을 통과했다. 목록은 0.0.0 기준 정식 1.5.0, 업데이트 파일 4,045,962바이트를 반환했다. 설치 파일은 받지 않았다. 창 시험은 네 배율 잘림 0, 타이머와 창 1→0, 20회 GDI 17→17·USER 7→7이다.
- fmt, 기본·전체 feature clippy, 측정 빌드 거부, 배포 빌드(7,188,480바이트)와 CPU·CUDA smoke를 확인했다. `check-paths.ps1`은 공개 저장소 소유자와 로그인 이름의 부분 일치 오탐을 피하려고 두 공식 HTTPS 릴리스 접두사와 정확한 공개 HF 저장소 이름만 사용자 이름 검사에서 제외한다. 별도로 넣은 로그인 이름은 UTF-8·UTF-16LE 모두 거부했다.
- 로컬 검증 로그는 `<작업 폴더>\.cache\tmp\s4a`의 basic, replay, window, local, lib, fallback, live, smoke 로그다. 실제 앱, 훅, 입력, 녹음, Run 변경, 설치기 실행은 하지 않았다.

### 재실행

`dist\soritype\rust`에서 PowerShell로 실행한다. 개발 runtime, 공개 fixture와 x64 dumpbin이 필요하다. 실제 키 입력 시험을 제외하기 위해 ignored 대상은 아래처럼 한정한다.

```powershell
$f=(Resolve-Path ..\..\..).Path
$c="$f\scripts\cargo.cmd"
$env:TEMP=$env:TMP="$f\.cache\tmp"
$env:CARGO_TARGET_DIR="$env:TEMP\soritype-target"
$env:CUDA_CACHE_DISABLE='1'
& $c fmt --check
& $c clippy --locked --all-targets -- -D warnings
& $c clippy --locked --all-features --all-targets -- -D warnings
& $c test --locked
& $c test --locked --test control_replay -- --nocapture --test-threads=1
& $c test --locked --features measure --test settings_win32 -- --ignored --nocapture
& $c test --locked --release --test mic --test engine --test packages --test stream_vad -- --ignored
& $c test --locked --lib -- --ignored
$old=$env:CUDA_VISIBLE_DEVICES
try {
    $env:CUDA_VISIBLE_DEVICES='-1'
    & $c test --locked --test fallback -- --ignored
} finally { $env:CUDA_VISIBLE_DEVICES=$old }
& $c test --locked --test http_fixture live -- --ignored --nocapture
& $c build --release --locked --features measure --bin soritype
try {
    & .\tests\check-paths.ps1 -Exe "$env:CARGO_TARGET_DIR\release\soritype.exe" -Workspace $f
    throw 'measurement build was accepted'
} catch { if ($_.Exception.Message -notlike '*Measurement build*') { throw } }
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-release.ps1
if ($LASTEXITCODE) { throw 'release' }
$db=(Get-Command dumpbin.exe).Source
powershell -NoProfile -ExecutionPolicy Bypass -File tests\smoke.ps1 -Dumpbin $db
```

### 보강 시험 재실행

위 환경에서 계속 실행한다. `tests/legacy.py`는 이미 확인한 ZIP과 1단계 공개 PCM·mel, fir.json을 사용하고 다운로드하지 않는다. 결과는 모델 저장 폴더와 분리한다. 패키지 시험을 20회 연속 통과했다.

```powershell
1..20 | ForEach-Object {
    & $c test --locked -q --test packages
    if ($LASTEXITCODE) { throw "packages $_" }
}
& $c test --release --locked --test packages startup_cost -- --ignored --nocapture
& $c build --release --locked --bin parity
$env:PYTHONDONTWRITEBYTECODE=1
& "$env:ProgramFiles\Git\bin\bash.exe" "$f/scripts/run.sh" "$pwd/tests/legacy.py"
$exe="$env:CARGO_TARGET_DIR\release\soritype.exe"
& $exe --gpu-probe | Out-String
foreach ($device in "cpu","cuda") {
    1..3 | ForEach-Object {
        Measure-Command {
            & $exe --self-test --device $device --runtime "$f\.cache\soritype-runtime\$device" --models "$pwd\..\models" | Out-Null
        }
    }
}
```

### 공개 전 남은 확인

- 승인 후 두 ZIP 전체(합계 1,055,242,402바이트)를 한 번씩 수신해 압축본 SHA-256과 실제 추출·설치·장치별 자체 시험을 확인한다. 이번에는 중앙 디렉터리와 설치된 공개 파일을 대조했다.
- 기존 DLL이 없는 별도 시험 폴더에서 PyPI wheel 4개를 받아 아카이브 내부 실제 경로, 라이선스, 전송 중단·재개, GPU 자체 시험과 자동 전환을 확인한다. 이번에는 메타데이터, 설치된 멤버 해시, 합성 압축 파일로 확인했다.
- 비공개 인증·리디렉션, 실제 시스템 프록시 변경·기업망, GPU 탈착, 실 앱 업데이트, 설치·제거와 1.5.0 전환은 별도 동의 및 4b 검증 범위다.

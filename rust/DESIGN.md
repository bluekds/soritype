# soritype Windows 받아쓰기의 Rust 전환 설계

[1단계 구현 결과와 재현 절차](STAGE1.md)

2026-12-17 · 기준은 Python 1.5.0과 models-v2 · 대상은 Windows 10/11 x64

**결론** — Rust에서 기존 두 encoder를 실행할 수 있다. 앱은 `soritype.exe` 하나로 빌드하고 모델과 네이티브 DLL은 설치 폴더에 둔다. Python, pip, uv 없이 시작한다. 추론 자체는 같은 ORT를 쓰므로 속도 향상보다 설치 재현성과 호환성을 우선한다. 첫 배포의 제약은 기존 업데이트 EXE 상한 **67,108,864바이트**다. CPU 실행에 필요한 파일을 여기에 넣고 NVIDIA 파일은 따로 준비한다. 신규 설치는 온라인으로 모델 한 종류만 받는다. Python 1.5.0에서 넘어올 때는 기존 CPU 모델로 먼저 준비를 끝내고, GPU 구성은 앱에서 이어 간다.

이 문서의 실측 범위는 두 spike뿐이다. 300문장 토큰 일치율, 디코더 GPU 바인딩, 실제 입력, 설치·이전은 아래 단계별 합격 조건이다. 실험 중 키 훅, 입력 주입, 클립보드, 마이크, 기존 앱·설정·모델 변경은 없었다.

## 0단계 실험과 재현

저장소 루트에서 PowerShell로 실행한다. 이 작업 폴더에서만 쓰는 상대 경로이며 프로세스 환경만 바꾼다. encoder 시험은 임시 공간 약 1.9 GB와 빌드 공간이 필요하다.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File rust/spikes/encoder/check.ps1
$f = (Resolve-Path ../..).Path
$env:TEMP = $env:TMP = "$f\.cache\tmp"
$env:CARGO_TARGET_DIR = "$env:TEMP\soritype-target"
& "$f\scripts\cargo.cmd" run --locked --manifest-path rust/spikes/ui/Cargo.toml
```

Cargo 1.100.1, debug, intra-op 8, 프로파일링 켬. 각 프로세스에서 합성 sin 입력 `input_features[1,100,128]`을 한 번 실행했다. 둘 다 출력 8개, 첫 텐서 [1,8,13,128]. load는 DLL 초기화부터 세션 생성까지, run은 첫 추론이다. 예열 후 지연 시간이나 음성 인식 정확도로 해석하지 않는다.

| 모델 | 입력·출력 | load | run | ORT 프로필 args.provider 이벤트 |
|---|---|---:|---:|---|
| int8 | f32 | 1.072 s | 54.96 ms | CPU 2,056 |
| gpu_int8 | f16 | 1.388 s | 613.99 ms | CUDA 1,573, CPU 343 |

`check.ps1`은 .venv 패키지에서 임시 폴더로 DLL을 복사한다. PATH를 그 폴더와 Windows 기본 경로로 제한하고 CPU는 onnxruntime.dll 단독(22,056,760 B), CUDA는 아래 전체 조합(1,884,903,016 B)으로 실행한다. GPU 등록 오류는 `error_on_failure()`로 거부하고 실제 CUDA 이벤트가 없으면 실패한다. 임시 DLL은 지우고 JSON은 작업 폴더 .cache/tmp에 남긴다. 개발 DLL 경로를 직접 사용한 첫 시험에서도 이벤트 수가 같았다. 시스템 드라이버와 VC 런타임이 있는 이 PC에서의 결과이며 각 DLL의 필요조건까지 증명하지는 않는다.

**설정 창** — windows-sys 0.61.2와 png 0.18.1로 숨긴 Win32 창에 SysTabControl32 탭 4개를 만들고 두 번째 선택을 조회했다. WM_PRINT로 이 창의 클라이언트만 저장했다. 688×350 논리 px → 1032×525 px, 맑은 고딕 10pt(-20 px), 최종 실행 약 137 ms. 확대 검수에서 비선택 탭 ‘단축키’와 ‘마이크·시작’의 받침 아래가 잘렸다. Common Controls v6 manifest가 없고 두 설명문과 버전·장치 라벨도 생략한 실험이므로 이 높이를 본 창 기준으로 쓰지 않는다. GetDpiForWindow는 120이었다. 레이아웃과 글꼴을 144 DPI로 지정한 시험이라 시스템 테마의 기본 치수, 실제 150% 모니터에서 이동·전환, 다른 탭 내용과 조작은 3단계에 검증한다.

![150% 설정 창의 받아쓴 글 탭](spikes/ui/settings-150.png)

## 모듈 경계와 실행 순서

| Python 기준 | Rust 모듈 | 소유하는 상태 |
|---|---|---|
| dictate.main, load_settings, save_settings | main, cli, config | 버전·옵션·설정 저장 순서 |
| dictate.Mic, input_devices, resample | audio::{portaudio,devices,resample} | 스트림, 샘플, 장치 이름 |
| App.on_key, win_input.KeyHook | win::hook, keys::classify | 스캔별 up 이력, 반복 분류 |
| App._control, _on_event, _tick | control, keys::{chord,capture} | 상태·시각·눌린 키·마이크·스트리밍 VAD |
| Job, App._work, _finish, _output | worker, output | FIFO 추론, 출력 직렬화와 시간 |
| 선택 기능 [말하면 번역해서 넣기](TRANSLATE.md) | translate, update::translator | 번역기 설치와 검증, 자식 프로세스, 용어집, 로컬 요청 |
| asr_engine.Mel, Detok, ASR, open_default | engine::{mel,vocab,session,decode,split} | ORT Environment와 세션, KV 수명 |
| vad.SileroVAD, speech_regions, regions_from_probs | engine::vad | 프레임 상태와 구간 계산 |
| textclean.Cleaner | clean | 성공한 마지막 사전 |
| win_input 나머지, autostart_* | win::{focus,send,clipboard,instance,power,autorun} | HWND, HGLOBAL, HANDLE의 소유권 |
| Overlay, SettingsWindow, tray_icon, open_replacements | SettingsModel, ui::{overlay,settings,tray,shell} | 창, 메뉴, 타이머, 아이콘 |
| updater.Updater, fetch_latest, download, installed_here, start_installer | update::{state,release,http,install} | 상태·검증·진행률·설치 실행 |
| setup.ps1 모델·패키지 다운로드 | fetch::{manifest,http,resume,extract}, runtime::provision | 검증된 파일과 진행률, GPU 준비 상태 |

- 메인 UI 스레드 하나가 메시지 루프와 트레이를 맡는다. 별도 트레이 스레드는 없앤다. `UiEvent` FIFO에 넣은 뒤 숨은 소유 창 HWND에 PostMessageW(WM_APP+N)로 깨워 순서대로 처리한다. 설정용 named event는 RegisterWaitForSingleObject로 기다리고 콜백은 같은 HWND에 메시지만 보낸다. 메뉴·메시지 상자의 중첩 루프에서도 처리한다. 창 파괴 전 대기를 해제하고 콜백 종료를 확인한다. 설정창이 닫혀도 트레이 루프는 산다.
- 훅 전용 스레드는 THREAD_PRIORITY_HIGHEST, GetMessageW 루프다. 초기화 결과는 5초 안에 통지한다. keyboard와 hold_keys가 한 쌍인 원자적 설정 스냅숏을 읽고 분류한 `Key{kind,vk,scan,t,nu,focus,rep_delay,rep_every}`를 제어 스레드로 보낸다. 제어 측은 이벤트의 반복 설정으로 deadline과 held를 계산한다. 입력 통과 여부만 즉시 반환한다. 잠금 대기·파일·추론을 콜백에서 배제한다. 오류 시 통과하고 Rust panic이 FFI 경계를 넘지 않게 한다.
- crossbeam-channel 0.5.17의 무제한 MPSC 하나로 키와 설정 명령을 순서대로 받는다. 제어 스레드는 가장 이른 deadline까지 recv_timeout, 매 이벤트 뒤 tick한다. 가짜 Instant와 Win32 어댑터로 같은 입력을 재생할 수 있게 상태 전이와 효과 실행을 분리한다. PortAudio 콜백은 장치 rate 기준 최소 10초의 사전 할당 SPSC 링버퍼에 잠금·할당 없이 샘플을 쓴다. 제어 스레드는 pending부터 모든 rate에서 매 이벤트 및 늦어도 100ms마다 비우고 녹음 Vec으로 옮겨 RMS를 계산한다. 이 소비 시한은 hold 판정 타이머와 별개다. 넘침은 횟수와 유실 샘플 수를 누적해 표시하고 남은 녹음을 보존한다. 상한은 유실분도 포함한 캡처 시계로 판정한다.
- 제어 → ASR·출력 단일 스레드 전용 FIFO는 `Listen | Warm | Job | Quit`. Job에 오디오 소유권, 해제 시각·대상, typing/clean/space, 선택적 확률을 고정한다. busy를 먼저 전송한다. 추론과 출력은 한 작업씩 수행하고 새 녹음은 병행한다. listening은 atomic, 제어와 ASR의 VAD 상태는 독립이다. 작업 오류는 jobfail로 한 건만 끝낸다.
- 업데이트 전용 스레드에 Check/Enable/Install/Quit를 보내고 스냅숏·진행률은 UI로 돌린다. 실행 중 중복 요청은 접수 시 거절한다. config 단일 작성자가 변경분을 순서대로 병합한다. 종료 시 새 입력 차단 → WM_QUIT·Unhook → 마이크 닫기 → 진행 중 클립보드 복구 → 저장·스레드 종료 → NIM_DELETE, 핸들·mutex 해제 순이다. 네트워크 대기는 취소 가능하게 한다. 대용량 fetch는 별도 작업에서 진행하고 UI·추론을 막지 않는다. 설치 교체 전에는 fetch를 중지하고 파일 핸들을 회수한다.

## 의존성과 DLL

버전은 두 spike의 Cargo.lock과 이후 도입할 후보를 구분한다. 본 앱은 lock을 커밋하고 --locked로 빌드한다.

| 영역 | 선택과 근거 |
|---|---|
| 추론(실행 확인) | ort/ort-sys =2.0.0-rc.15, half 2.7.1. default-features=false, std, load-dynamic, api-31, cuda, half. ORT 1.32.0의 C API로 동작했다. rc 버전은 고정하고 업데이트마다 재검증한다. `ort::init_from(path)?.build()?`의 Environment를 보관해 Session::builder에 전달한다. |
| Windows(창 확인) | windows-sys 0.61.2 W API와 RAII 래퍼. 트레이·오버레이·설정·레지스트리·프로세스에 같은 타입을 사용한다. |
| 마이크 | libloading 0.9.1로 sounddevice 0.5.6의 비 ASIO libportaudio64bit.dll(307,712 B)과 같은 바이너리를 호출한다. Pa_* C ABI만 좁게 감싼다. WASAPI 기반 cpal로 즉시 이동하면 MME의 잘린 이름·순서·기본 매퍼 호환을 보장하기 어렵다. |
| DSP | rustfft 6.4.1, npyz 0.9.1. 고정 길이 FFT와 .npy shape/dtype 검사에 쓴다. 리샘플러는 기존 FIR과 보간식을 직접 구현해 필터 지연과 길이를 맞춘다. |
| 설정·사전 | serde_json 1.0.157 Value에서 필드별 검증, regex 1.13.2로 군말과 구두점 처리. lookaround가 필요한 구문 경계는 문자로 검사한다. |
| 업데이트 | reqwest 0.13.5 비동기(default-features=false, native-tls, system-proxy 명시), tokio 1.54.2 current_thread, sha2 0.11.3 Sha256. [ClientBuilder](https://docs.rs/reqwest/latest/reqwest/struct.ClientBuilder.html)의 HTTPS 제한·read_timeout과 전체 작업 timeout_at을 함께 써 느린 전송도 중단한다. 4단계에 Windows 수동 프록시·예외 목록·자동 구성과 직접 연결을 Python과 대조한다. 시스템 프록시를 따르지 못하면 windows-sys 0.61.2 WinHTTP로 전송 계층을 교체하고 같은 제한을 재시험한다. |

0단계에서 실행한 전체 구성의 개발 원본은 작업 폴더 .venv/Lib/site-packages 아래다. [CUDA EP 문서](https://onnxruntime.ai/docs/execution-providers/CUDA-ExecutionProvider.html)와 함께 다음 버전을 재현 기준으로 둔다.

- onnxruntime_gpu 1.32.0의 onnxruntime/capi/onnxruntime.dll과 onnxruntime_providers_{shared,cuda}.dll. TensorRT와 Python 바인딩은 제외한다.
- nvidia/cu13/bin/x86_64의 cublas64_13, cublasLt64_13, nvblas64_13(13.11.0.59), cudart64_13(13.5.76), cufft64_12·cufftw64_12(12.5.0.65), curand64_10(10.4.5.76), nvJitLink_130_0(13.5.79), nvrtc64_130_0·nvrtc-builtins64_135(13.5.79) DLL.
- nvidia/cudnn/bin의 cudnn_cu13 9.29.0.40 전체 10개 DLL. cudnn64_9 및 adv, cnn, engines_precompiled, engines_runtime_compiled, engines_tensor_ir, ext, graph, heuristic, ops를 포함한다.

### 1단계 로더와 배포 후보

- x64 MSVC 대상에 `-C target-feature=+crt-static`을 지정한다. exe 진입 전 VC 런타임이 없어도 시작되어야 한다. exe·ORT·provider·PortAudio의 PE import를 dumpbin /dependents 등으로 확인한다. CPU와 GPU 모두 **같은 onnxruntime_gpu 1.32.0 wheel**의 onnxruntime.dll과 onnxruntime_providers_shared.dll을 쓴다. CPU 전용 wheel과 혼합하지 않는다. 같은 runtime 폴더에 MSVCP140.dll, MSVCP140_1.dll, VCRUNTIME140.dll, VCRUNTIME140_1.dll과 PortAudio를 둔다.
- NVIDIA 후보는 동일 빌드의 onnxruntime_providers_cuda.dll, cudart64_13, cublas64_13, cublasLt64_13, cuDNN 10개 전부다. cufft, cufftw, nvblas, curand, nvJitLink, nvrtc 및 builtins는 우선 제외한다. 독립 검수에서는 RTX 4090의 7가지 길이에서 출력이 같았다. 실제 300문장과 긴 입력·예열을 축소 구성에서 통과하고 로드된 모듈 경로까지 확인한 뒤 확정한다. 다른 GPU 세대는 별도 검증한다.
- 시작 즉시 SetDefaultDllDirectories(SYSTEM32 | USER_DIRS), AddDllDirectory로 검증된 runtime 한 곳만 등록하고 절대 경로로 로드한다. 필요성이 재현될 때만 APPLICATION_DIR을 추가한다. CWD·PATH·기존 Python 설치에서 DLL을 찾지 않는다. CPU와 GPU 런타임은 각각 완결된 버전 폴더에 둔다. 필수 파일 검사를 모두 통과하기 전에는 등록 폴더를 고정하지 않는다. GPU 코어로 Environment가 만들어진 뒤 세션이나 예열이 실패하면 자동 모드는 같은 Environment로 CPU int8을 열고 원인을 알려 준다. 1단계부터 실제 정책으로 CPU·CUDA·Pa_Initialize/Terminate 및 드라이버 지연 로딩을 검사한다. 드라이버 설치나 전역 환경 변경은 하지 않는다.
- ORT Environment는 `with_telemetry(false)`, 로그 Error(3). GPU는 등록뿐 아니라 첫 추론까지 확인한다. 검수에서 cuDNN이 없어도 세션 생성 후 첫 실행에서 실패했다. 검수의 rc.15 CUDA zero-length past·39토큰 한 문장 성공도 300문장 시험을 대체하지 않는다.
- 1단계에 이 Windows 11 Pro의 Windows Sandbox 사용 가능 여부만 조회한다. 기능을 임의로 켜지 않고 권한이 필요하면 작업반장에게 알린다. 사용 가능하면 깨끗한 Sandbox에서 VC 재배포 패키지·Python 없이 1단계 CPU 자체 시험과 4단계 설치를 각각 검증한다. 불가하면 별도 깨끗한 Windows VM을 쓴다.

## 엔진과 수치 동등성

### 입력부터 출력까지

1. `open_default`는 자동 또는 cuda일 때 gpu_int8, 없으면 fp16 순으로 시도한다. CUDA 등록·세션·예열 실패 시 두 세션을 버리고 int8 CPU로 다시 연 뒤 전환을 알린다. GPU용 그래프가 CPU에서 조용히 실행되는 것을 막는다. cpu 명시 시 GPU를 건너뛴다. --model은 지정 폴더를 유지하고 실패 이유를 표시한다. --device dml은 ‘지원 안 함, CPU 사용’을 알리고 int8을 사용한다. int8이 없으면 모델 복구 절차로 보낸다. ORT_ENABLE_ALL, --threads 양수는 그대로 전달하고 0 또는 생략 시에만 clamp(floor(논리 코어 수/2),1,8)을 쓴다.
2. 마이크의 `dictate.resample`은 빈 입력과 16 kHz를 그대로 f32로 반환한다. 48 kHz에서는 n=-48..48, fc=0.45×16000/rate, h=2fc·sinc(2fc·n)·Hamming(97)을 f64로 합계 1 정규화한다. 중앙 정렬 zero padding, np.convolve same 뒤 0번부터 3개마다 하나씩 택한다. 다른 정수배도 같은 방식, 44.1 kHz 등은 [0,len)에서 rate/16000 간격 선형 보간, 끝값 고정 후 f32. 97개 미만일 때 same 길이 max(N,97)도 비교한다. sinc(u)=sin(πu)/(πu), sinc(0)=1, Hamming(M)[k]=0.54−0.46cos(2πk/(M−1)). 8 kHz 입력도 필터와 합성곱을 f64로 수행한다. 파일용 `to_16k`는 첫 버전에서 제외한다. 임펄스·1/7/10 kHz·랜덤·8/44.1/48 kHz에서 샘플 수 동일, 최대 절대 오차 2e-6 이내를 요구한다.
3. `Mel`은 mono f32, 첫 샘플 보존 및 x[t]−0.97x[t−1], 양쪽 256 zero pad. 400점 대칭 Hann(분모 399)을 512 중앙에 두고 hop 160, 비정규화 FFT 양수부 257칸의 절댓값 제곱을 f32로 바꾼다. [128,257] 필터 전치와 행렬곱, ln(x+2^-24), 앞 max(2,N//160) 프레임만 쓴다. 대역별 f32 평균과 표본 표준편차(ddof=1)에 1e-5를 더해 정규화한다. dither 없음. 기본은 f32 FFT와 f32 누산이다. 검수 환경 NumPy 2.5.5의 f32 rfft 결과는 complex64였다. NumPy 버전과 rfft dtype을 기록하고 합산 순서를 맞춘다. f16 변환 전 모양 일치, 유한값, 발화별 RMSE ≤1e-5, 최대 절대차 ≤1e-3을 초기 기준으로 둔다. 무음·저분산은 평균 오차가 증폭되므로 별도 보고하고 기준을 넘으면 평균·표준편차와 FFT부터 추적한다.
4. encoder 입력 dtype, cross 이름, decoder past_*의 heads와 dim, present 순서를 모델에서 읽는다. 초기 past는 [1,heads,0,dim]. 첫 input_ids i64는 [13764,7,4,5,221,110], 이후 직전 ID 하나. 마지막 위치의 전체 logits에서 첫 최댓값 ID를 택한다. EOS=3이면 출력에 넣지 않고 즉시 break한다. 최대 floor(N/16000×12)+16개. CUDA는 I/O binding으로 cross와 present를 장치 0에 유지하고 새 past로 넘긴다. 매 단계 바인딩을 지우되 이전 값은 실행 완료까지 살려 둔다. ids만 올리고 logits만 내린다. **길이 0인 GPU 텐서와 바인딩 재사용**을 1단계 첫 시험으로 두고 debug와 release 모두 실행한다. past [1,4,0,128]과 cross 8 heads를 구분하며 길이 0일 때도 NULL에 slice::from_raw_parts를 호출하지 않는다. 래퍼가 막으면 같은 ort-sys API의 해당 함수만 감싼다.
5. `Detok`은 254 이하를 무시하고 <0xHH> 바이트와 ▁를 공백으로 바꾼 UTF-8을 모은 뒤 손실 허용 디코딩한다. 첫 공백 하나만 제거한다. 다채널은 평균, 각 청크 결과는 trim 후 빈 값 제외, 한 칸으로 잇는다.
6. `ASR.split`은 잔여 **480000 초과**일 때 시작점+400000부터 1600개 단위 RMS의 첫 최솟값 **시작점**에서 자른다. Python range의 끝은 배타적이라 k=0..48, 마지막 29.9초 창은 제외한다. 잔여부터 반복하고 1600 이하 조각은 버린다. 1600±1, 480000±1, 동률 무음(25초), 29.8/29.9초 최저점, 61·120초에서 모든 시작·끝 인덱스 일치를 확인한다.
7. Silero v5는 CPU, intra/inter 각 1, 발화마다 state [2,1,128]과 ctx [1,64]를 0으로 한다. 512 f32마다 앞 64개 문맥을 붙여 sr=16000 i64 scalar와 실행하고 끝 64개를 넘긴다. 조각 미만은 버린다. p≥0.5 시작, p<0.35 연속 0.5초 이상이면 첫 저확률 프레임에서 종료하고 그 외 quiet를 초기화한다. 앱은 최소 0.15초, 양쪽 0.25초 padding, 끝까지 열린 구간은 최소 길이 검사 없이 포함한다. 파일용 기본은 0.25/0.2초다. 열린 구간은 짧은 마지막 quiet도 포함해 (start,dur)로 끝낸다. Python 순서대로 f64에서 t=k×512/16000, end=t−(quiet−1)×512/16000, dur=N/16000을 구하고 padding 후 max(0,a−pad)와 min(dur,b+pad)에 각각 16000을 곱해 0 쪽으로 절삭한다. 정수식으로 단축하지 않는다. **동일 확률 벡터**는 구간과 샘플 인덱스 100% 일치가 필수다. 별도 CPU 1스레드 추론은 프레임 수 동일, 확률 최대 절대차 ≤1e-5로 판정하며 FLEURS의 임계값 교차·구간 차이를 따로 보고한다.

### 1단계에 만들 비교 도구

- `rust/tests/reference.py`를 Git Bash에서 `bash <작업 폴더>/scripts/run.sh <저장소>/rust/tests/reference.py --device cpu`로 호출하고 cuda도 별도 프로세스로 실행한다. 저장소 루트를 스크립트 기준으로 import한다. 개인 평가까지 읽는 check_model.py를 실행하지 않는다.
- 공개 Google FLEURS ko_kr(CC BY 4.0) `finetune/data/fleurs/test.jsonl`의 원래 순서 앞 300행을 사용한다. 로컬 path는 fleurs\test\… 형태라 data를 기준으로 결합하고 정규화한 결과가 data/fleurs/test 아래인지 확인한다. 누락 시 건너뛰지 않고 실패한다. soundfile f32 16k mono로 읽은 동일 PCM을 양쪽에 제공한다.
- .cache/tmp 아래 EP별로 ID, PCM·모델·DLL 해시, 버전, 실제 EP, 스레드, split 경계, 각 청크 `ASR.token_ids`, detok, `transcribe`, VAD 확률·구간과 Mel 배열을 JSONL 및 f32 파일로 저장한다. Rust 개발용 `parity` CLI는 같은 PCM에서 독립 계산한다. 배포 바이너리에는 비교용 덤프를 넣지 않는다.
- FLEURS 앞 300개에는 30초 초과 음성이 없다. 공개 문장을 순서대로 이어 정확히 61초·120초로 자른 PCM을 별도로 만들어 두 EP에서 split부터 transcribe까지 비교한다. 경계·청크 수·결합 순서와 Python mel 주입 시 청크별 토큰 일치를 확인하고 Rust mel 최종 문장 차이를 기록한다. 이 둘을 300문장 분모에는 넣지 않는다.

| 비교 경로 | CPU int8과 CUDA gpu_int8에 각각 적용할 기준 |
|---|---|
| Python mel → Rust ORT | 같은 EP의 Python을 두 번 실행해 기준선을 확인한다. f32 mel을 주입하고 모델 dtype으로 변환한다. 모든 청크의 ID와 길이가 같을 때 한 문장 일치로 계산해 **각각 300/300 필수**. 불일치 시 KV 순서·바인딩·첫 분기 logits와 argmax를 대조한다. |
| Rust mel → Rust ORT | 발화별 RMSE ≤1e-5, 최대 절대차 ≤1e-3. 전체 300문장 **CER 차이 절댓값 ≤0.15%p**. 토큰 일치 수도 기록해 CPU 270 미만 또는 CUDA 295 미만이면 FFT·누산·양자화 경계부터 원인을 조사한다. 두 수는 조사 기준이다. |

CER은 common.cer_counts처럼 NFKC·소문자·기호/문장부호/제어/공백 제외 후 편집거리 합을 참조 글자 수 합으로 나누고 반올림 전 비교한다. 독립 검수에서 Python 반복은 양쪽 300/300이었으나 f32 FFT·합산만 바꾸어도 CPU 281/300, CER 4.463%→4.356%였다. 따라서 디코더와 전체 품질을 분리한다. 이 수치는 Rust 구현의 합격 결과가 아니다.

## 동작 계약과 회귀 시험

각 행의 마지막 열은 해당 구현의 합격 사례다. 실제 입력 시험은 이후 격리된 Windows 데스크톱에서만 한다. 모든 단계의 단위·통합·VM·성능 시험과 기록은 공개 FLEURS 또는 합성 음성만 사용한다. 기존 시험의 동작과 기대값만 이식한다. data/review* 등 개인 경로를 읽는 기존 스크립트는 실행하거나 그대로 복사하지 않는다.

### 키와 상태

| 규칙 | 구현 | 검증 |
|---|---|---|
| 훅 통과 | WH_KEYBOARD_LL의 일반·SYS down/up에서 LLKHF_INJECTED와 OWN_INPUT=0x534F5249가 모두 있는 것만 자체 입력으로 무시한다. VK 0x15/0x19이면서 현재 hold_keys에 속하는 반복만(일반 모드 첫 반복부터, noup는 첫 후보 다음의 확정 반복부터) 차단하고 나머지는 CallNextHookEx로 넘긴다. | F24 자체 신호 무시, F23 원격 신호 수신, 일반 Ctrl·토글 전용 반복 통과, 콜백 실패 시 통과 |
| 길게 누르기 | 기본 A2(1.12.1까지 A3/19). idle에서 다른 수정키가 없으면 pending이 되고 즉시 마이크를 연다. 왼쪽 Ctrl·Shift·Alt는 평소 단축키에 늘 쓰이므로 0.15초 뒤에 연다. Ctrl+C마다 마이크가 열리면 블루투스 헤드셋이 통화 모드로 바뀌고, 마이크가 없는 PC에서는 오류가 뜬다. 마이크를 열기 전에 뗀 신호가 처리되면 누른 시간과 관계없이 제출하지 않는다. 0.3초 또는 --hold 후 recording. up 시각으로도 기준 이상이면 tick 전에 제출한다. | 299/300/301 ms, 오른쪽 Ctrl·한자 각각, 첫 음절 보존 |
| 왼쪽 수정키와 마우스 | hold가 왼쪽 Ctrl·Shift·Alt이면 누르고 있는 동안만 WH_MOUSE_LL을 건다. 버튼 누름과 휠을 VK 1 하나로 한 번 알리고 바로 푼다. 그 키를 떼면 설정이 바뀌었어도 풀고, 뗀 신호를 놓쳤으면 다음 마우스 움직임에서 푼다. pending/recording이면 취소 후 combo, 다른 상태에서는 무시한다. 누를 때 이미 버튼이 눌려 있으면 바로 알린다. 위치는 읽지 않는다. AltGr가 함께 보내는 가짜 왼쪽 Ctrl(scan 0x21D)은 버린다. | Ctrl+클릭·드래그·휠, 켜고 끄기 중 클릭, 직접 지정 중 클릭, 실제 훅의 설치와 해제 |
| 원래 단축키 | 기존 다른 수정키면 combo. pending/recording 중 토글 외 다른 키 down은 취소 후 combo. 반복으로 다시 시작하지 않는다. | Ctrl+C, Shift 먼저, 왼쪽 Ctrl로 취소, 짧은 탭에는 listen 없음 |
| 켜고 끄기 | 기본 A2+5B,5C(1.12.1까지 A3,19+5B,5C). 마지막으로 들어온 fresh down이 모든 그룹을 만족할 때 순서 무관. 시작 때 그룹·hold 밖 수정키가 없어야 한다. pending/recording에서 전환하면 기존 오디오 유지. | 양쪽 Win, 역순, auto-repeat, Shift 추가, 한 번에 시작·종료 중복 없음 |
| toggled | 다른 키와 손을 떼는 동작을 무시한다. 다만 두 개 조합의 수정키를 아직 모두 누른 채 일반 키를 누르면 Ctrl+Win+화살표 같은 Windows 단축키로 보고 취소 후 combo. 조합이 완성될 때 이미 마이크를 열었으므로 잠깐 열렸다 닫힌다. 녹음 중에 Ctrl+Win+화살표를 누르면 조합이 먼저 완성돼 녹음이 끝난다. 이를 막으려면 끝낼 때마다 키를 뗄 때까지 기다려야 해서 그대로 둔다. 재조합하면 제출 후 combo, Esc는 취소 후 idle. off는 빈 그룹 목록이다. | Pause 단독, Shift+F9, Esc, off 후 hold 정상 |
| 메뉴와 IME | hold 확정 시 Alt/Win은 0xE8 tap, 일반 한/영은 0x15 한 번 되돌림. 토글 시작·종료 때 현재 조합에서 눌린 메뉴 키와 한/영도 마스킹한다. 실패해도 제어 유지. | 오른쪽 Alt·Win 메뉴 없음, 짧은 한/영 그대로, 합성 입력 재진입 없음 |
| up 없는 키 판별 | VK 15/19만 처리. auto는 scan F2/F1이며 (vk,scan)별 up 관측 전까지, normal은 해제 신호 사용, noup는 강제 반복 판정. 새 누름에 SPI 반복 설정 재조회. | 한 VK에 서로 다른 scan, 모드별 전환, stuck 한자 뒤 Ctrl 해제 |
| 반복 시간 | SPI 실패 기본 delay=1, speed=31, 각 상한 3·31 적용 후 D=0.25×(delay+1), R=1/(2.5+speed×27.5/31)초. 첫 대기 1.2D+0.15, gap=clamp(3R,0.08,0.15). 첫 후보는 간격 ≥0.6D. first/repeat 뒤 gap 이내 반복으로 확정. | 0.5초 뒤 31ms 반복, 10Hz, 4Hz와 38개 탭 재생. 약 7Hz 미만은 탭 우선 |
| first 모호성 | up 없는 hold는 최초와 첫 후보를 통과시켜 한/영이 두 번 전환된다. 이후 지정 키 반복만 막고 추가 undo는 없다. cand 후 반복 없으면 앞 녹음 폐기·후보 시점으로 재시작. 다른 그룹 pend_first는 당시 held 집합을 복원해 재판정. | 120ms 연타, 350ms 뒤 hold, Win 유지 중 한자 재탭 직후 Win up, 긴 조합이 두 번 발화하지 않음 |
| 추정 해제 | 큐를 먼저 비운 뒤 마지막 반복+gap(+5ms 타이머 여유)에 판정. 새 press가 오면 이전 발화부터 끝낸다. 마지막 반복 시각·훅 당시 focus를 쓴다. | 제어 300ms 정체, 해제 후 창 이동·다른 탭에도 이전 대상 보존 |
| 일반 해제 누락 | 큐가 비고 실제 키가 올라갔으면 pending/recording 취소. 한/영·한자는 자체 기록을 쓴다. 일반 stale down은 0.5초 후 확인, combo/maxed는 250ms 감시. | 잠금·UAC 모의, up 대기 중 오취소 없음, 다음 chord 성공 |
| 상한 | 100ms마다 샘플 수/rate 검사. ≥120초에서 한 번 제출, hold는 maxed에서 해제까지 대기, 토글은 idle. | 119.9/120초, 반복 폭주 중 tick, 이후 중복 Job 0개 |
| 직접 지정 | capture/setkeys/setchord는 녹음 취소·pend_first 초기화. 10초 제한, 첫 키 전 Esc 취소. hold는 단일 VK, 토글은 최대 두 개의 서로 다른 VK를 첫 해제에 그룹화·중복 제거. up 없으면 50ms 감시. 캡처 중 메뉴 키는 원본대로 toggle에서만 0xE8로 마스킹하고 hold는 통과시킨다. | 시간 만료, 단일 토글과 hold 충돌 시 재시도, 한/영→오른쪽 Alt 그룹, 저장 횟수 확인 |
| 허용 키 | hotkey_ok와 동일하게 01,02,04–06,08,09,0D,1B,20,25–28,2E,30–5A,60–6F,BA~E2 제외(16진). 프리셋은 왼쪽 Ctrl, 오른쪽 Ctrl/한자, Alt/한영, Shift, Scroll Lock, Pause. | VK 1–255 전수, 문자 거부, F1–24·미상 키 이름, 사용자 지정 표시 |

### 녹음·정리·지연 시간

| 규칙 | 구현 | 검증 |
|---|---|---|
| 장치 이름 | Pa_GetDefaultInputDevice가 음수이거나 장치 정보가 NULL이면 빈 목록으로 시작하고 마이크 연결·재시작을 안내한다. 설정과 트레이는 계속 쓴다. 그 외 기본 장치의 hostApi(보통 MME)에서 입력 채널이 있는 장치만 시작 때 순서대로 열거한다. sounddevice.py처럼 UTF-8 우선, MME/DirectSound 실패 시 CP_ACP. Sound Mapper/사운드 매퍼 제외. 전체 원래 이름을 예약한 뒤 중복만 (2)부터 빈 번호를 붙인다. | A,A,A (2) → A,A (3),A (2). 한글·잘린 이름·숫자 변경. 동일 모델 순서가 바뀌면 물리 기기 구분 불가 |
| 선택·교체 | null은 Windows 기본. 저장 이름 정확 일치, 없으면 선택을 보존하고 연결 안 됨·기본 사용 표시. --mic N은 인덱스 우선. 유휴 때 설정 검사, 녹음 중에는 표시·저장만 하고 다음 시작 때 교체. | 분리·재시작, 실패한 두 선택 후에도 마지막으로 열렸던 장치와 저장 이름 복원 |
| 스트림 | mono f32 16k 지원 검사 후 기본 rate 사용 가능. 열기 실패 시 재탐색 1회, 마지막 성공 장치로 복귀. suggestedLatency=defaultHighInputLatency, framesPerBuffer=0. Pa_StopStream으로 멈추고 잔여를 비운 뒤 반드시 close. 예외는 오류 표시 후 해제 대기. | 키 누름→첫 샘플 시간 비교, 44.1/48/96/192k 120초와 소비 지연·넘침, USB 교체, probe/open/stop 실패, 유휴 스트림 0개 |
| 스트리밍 VAD | 16k일 때만 pending부터 새 샘플과 잔여를 연결해 512씩 처리. stop 때 확률 수×512 이후를 채운다. 실패·다른 rate면 전체 재계산. | 불규칙 콜백마다 offline 확률·구간과 비교, 중간 오류 주입 |
| 말소리 없음 | 0.2초 미만 또는 구간 없음, 정리 후 빈 값은 nospeech. 첫 구간 시작부터 마지막 끝까지 내부 쉼을 포함한다. | 3199/3200 샘플, 긴 중간 쉼, 무음과 삭제만 남는 문장 출력 0회 |
| 사전 | 호출마다 mtime_ns와 크기 검사. UTF-8 BOM 허용 후 CP949, 삭제 시 비움, 잠김·오류는 이전 규칙 유지 후 재시도. 주석·빈 좌변·구분자 없는 줄 제외, 첫 =>로 분리하고 공백 정규화. | ANSI·BOM·동일 시각 크기 변경·잠금 해제·삭제, 없을 때 편집기로 열면 예시 생성 |
| 정리 순서 | clean일 때만 독립 다단어 삭제(앞 공백/시작, 뒤 공백·구두점/끝), FILLERS·단어 삭제, STUTTER 목록의 연속 중복만 축약. 삭제어의 구두점은 반복 경계를 만든다. 이후 clean과 무관하게 긴 치환 우선 단일 패스, 문장부호 앞 공백·선행 쉼표 정리, 연속 공백 축소. | 어어·음음·으음 제거, 어·음·흠·어음·진짜 진짜 보존, 그 그 축약, 그게 어어, 그게 경계, 치환 연쇄 금지 |
| 예열 | 시작 1초 무음 2회, CUDA만 EmptyWorkingSet 후 1회 더. 제출 후 idle 60초가 지나면 한 번 trim하고 Warm. 녹음 시작 시 AC 또는 전원 미상이고 CUDA면 실제 Job 우선으로 split을 우회해 0.1초 무음 _decode(max_new=4) 계산 후 10ms sleep 반복. | CPU·배터리·중지·예열 오류 후 반복 0회, 빠른 재녹음 시 trim 연기, RAM·전력·응답 시간 기록 |
| 기록 | 기본 음성·본문 디스크 기록 없음. 메모리에 최근 받아쓴 글 10개(1.15.0부터 트레이 메뉴에서 복사, UI 스레드가 보관). 출력 핸들이 있으면 기본 타이밍 줄 `{how}: {speech_s:.1f}s 음성, 인식 {asr_ms}ms, 뗀 뒤 {release_to_text_ms}ms`를 쓰며 --verbose일 때만 정리문과 달라진 원문을 추가한다. --log는 로컬 `YYYY-MM-DD HH:MM:SS\t{text}\n`을 UTF-8로 추가한다. | 로그·네트워크에 키/음성 없음. audio_s, speech_s, asr_ms, release_to_text_ms, how 확인. paste 시간은 전송 직후로 측정 |

FILLERS는 `^(어{2,}|음{2,}|으+음+|어+음{2,})$`로 어음음도 삭제한다. PUNCT는 `,.?!…~`다. 삭제한 말의 끝 부호 양끝에서 쉼표를 제거하고 직전 토큰이 SENT_END(`.?!…`)로 끝나지 않으면 직전 끝 쉼표를 떼고 남은 부호를 붙인다. 치환 뒤 `,.?!` 앞 공백만 제거하고 …와 ~ 앞은 유지한다. 선행 쉼표·공백과 .?! 직전 쉼표를 제거한 뒤 공백을 정리한다. space=true의 한 칸은 _output 호출에만 더한다. results·콘솔·로그에는 붙이지 않는다.

### 대상과 클립보드

1. 제출 시 느린 작업보다 먼저 GetForegroundWindow와 GetGUIThreadInfo.hwndFocus를 저장한다. 좌우 Shift/Ctrl/Alt/Win이 풀릴 때까지 20ms마다 최대 10초 대기한다. 타임아웃은 held, 대상 변경은 moved. Ctrl+V 직전과 글자 입력 매 배치 전에 둘 다 재확인한다. 이때 수정키가 다시 눌리면 still_ok 실패로 moved를 반환한다. 동일 HWND인 브라우저·Electron 내부 필드 이동은 감지할 수 없다. 서로 다른 창과 한 창의 두 네이티브 Edit, 도중 수정키 재입력, 10초 경계를 시험한다.
2. ASR·출력 단일 스레드 전용 HWND_MESSAGE로 OpenClipboard를 20ms 간격 최대 25회 시도한다. 트랜잭션 전체를 직렬화하되 전송·대기 중에는 닫는다. EnumClipboardFormats 결과를 순서대로 복사하고 합계 32 MiB 초과, 미지 형식·OLE·읽기/열거 오류는 손대지 않고 typed로 전환한다. CF_UNICODETEXT/TEXT/OEMTEXT/LOCALE/DIB/DIBV5/HDROP과 win_input._COPY_NAMED 전체(HTML·RTF·PNG·파일명·Chromium·기록 제어 등)를 허용한다. CF_BITMAP은 DIB 계열 동반 시에만 복사 생략한다. 본문 코드가 주석과 달리 TEXT/OEMTEXT도 복사하는 점에 맞춘다.
3. GMEM_MOVEABLE을 전부 먼저 할당하고 EmptyClipboard, SetClipboardData 순으로 실행한다. 성공분은 OS 소유, 실패분은 해제한다. UTF-16 NUL 종료 본문과 ExcludeClipboardContentFromMonitorProcessing 1바이트 0, CanIncludeInClipboardHistory와 CanUploadToCloudClipboard 각각 DWORD 0을 넣는다. 쓰기 실패 시 즉시 복구를 시도한다. 비어 있던 경우도 시험한다.
4. Ctrl down/V down/V up/Ctrl up 후 기본 0.45초(--restore-delay) 기다린다. 오류·대상 이동을 포함한 모든 경로에서 재개방해 소유 HWND와 현재 원문이 모두 같을 때만 복원한다. CloseClipboard에서 바뀔 수 있는 sequence 번호로 판정하지 않는다. 사용자 중간 복사·잠금·부분 할당 실패·Win+V 미노출을 시험한다. 복구 실패 가능성과 늦게 읽는 앱에는 --type 또는 지연 증가 안내를 유지한다.
5. --type 또는 unsafe이면 UTF-16 단위 100개씩 KEYEVENTF_UNICODE down/up, LF는 Enter, 비 BMP는 surrogate pair. SendInput 개수 부족은 blocked. moved/held/blocked는 끝 공백을 제거한 전체 문장을 기록 제외 형식으로 클립보드에 남기고 실패하면 lost다. 부분 입력 후 일부가 남거나 비상 저장이 기존 내용을 대체할 수 있다. 이모지·줄바꿈·관리자 창·배치 중 이동·잠긴 클립보드로 시험한다.

### 설정·창·트레이

| 항목 | 구현과 시험 |
|---|---|
| 단일 실행 | --version, --list-devices, --autostart on/off는 모델·잠금 전에 처리. Local\voice_asr_dictate mutex와 Local\soritype_show_settings auto-reset 이벤트 이름 유지. 두 번째 실행에서 AllowSetForegroundWindow와 SetEvent 후 종료, 실패 시 메시지 상자 또는 stderr. 초기 로드 중 재실행·기존 창 복원·한 인스턴스만 있는지 확인한다. |
| 시작·종료 | GUI subsystem. AttachConsole(ATTACH_PARENT_PROCESS)은 --version, --list-devices, --autostart, --self-test, --verbose, --help 또는 인자 오류에만 허용한다. GetStdHandle로 유효한 출력·오류 파이프/파일을 먼저 보존하고 부족한 핸들만 연결한다. 일반 실행과 --fetch는 붙지 않는다. |
| JSON | UTF-8 BOM 수용, 비객체·손상은 기본값. keys는 유효 VK 비어 있지 않은 배열, toggle은 빈 하위 그룹을 뺀 배열의 배열([] 꺼짐). Python int 변환 불가는 해당 필드 전체를 버리고, 변환 후 범위 밖·금지 키는 해당 원소만 버린다. typing=false, clean/space=true, keyboard=auto/normal/noup, mic는 비어 있지 않은 이름 또는 null. update_check=true, update_checked=0(유한 숫자 0 이상 4e9 미만, bool 제외), update_notified=""(32자 미만). 범위 초과 숫자는 arbitrary_precision으로 격리하고 비표준 NaN은 별도 파서를 두지 않고 JSON 구문 오류로 처리한다. |
| 저장 | CLI 우선, --key와 --toggle은 hex 그룹(토글은 off 허용), --type·--no-clean·--no-space 우선. Python 1.5.0에서 무관한 UI 변경까지 CLI 값을 저장하던 동작을 고친다. 저장 기준값과 세션 덮어쓰기를 분리해 UI에서 직접 편집한 필드만 반영한다. 그 필드의 CLI 효과만 해제한다. UI 변경 즉시 keys·그룹 내부를 정렬하고 그룹 순서는 유지한다. UTF-8 들여쓰기 1, 같은 폴더 .tmp 작성 뒤 원자 교체. 업데이트 저장만 할 때 디스크를 다시 읽어 update_* 세 필드만 병합한다. 동시 변경·잠긴 파일·CLI 일시 옵션 비영속 시험. |
| 자동 실행 | 2단계는 --autostart를 코드 2로 거절하고 레지스트리에 접근하지 않는다. 3단계부터 Python 앱 등 다른 실행 대상의 Run 값은 삭제하지 않는다. HKCU\Software\Microsoft\Windows\CurrentVersion\Run의 soritype REG_SZ에 따옴표로 감싼 절대 exe 경로. 대소문자 무시로 실행 대상 경로가 현재 exe와 일치할 때만 체크·삭제, 실패 시 실제 값을 다시 표시한다. 가짜 레지스트리와 VM에서 공백 경로·로그인 확인. |
| 설정 기술 | 네이티브 Win32 + Common Controls v6 manifest(PerMonitorV2) 사용. egui는 배치·상태 갱신이 편하나 한국어 폰트 선택, 키보드 탐색·접근성, 렌더러 초기화 검증이 늘어난다. Win32는 직접 배치 비용이 있지만 표준 컨트롤과 같은 메시지 루프를 재사용한다. PMv2, WM_DPICHANGED, 글자 실측과 줄바꿈, 맑은 고딕 10/9pt. 125% 1366×768에서 논리 1000×560 이내, 100/150/200%와 모니터 이동 확인. |
| 설정 동기화 | SettingsModel이 값·변경 명령·동기화를 맡고 Win32 뷰는 그리기와 이벤트 전달만 한다. 일반 활성 창 하나, 열 때 전면 400ms 후 정상, 닫으면 타이머 해제. 단축키(프리셋·직접 지정·모드), 받아쓴 글(정리·공백·방식·사전), 마이크·시작, 업데이트 순서와 하단 버전·장치·닫기 유지. 250ms 동기화, 선택 후 600ms 되돌림 방지. 빠른 재개방에도 timer 하나, 닫으면 0개, 모든 컨트롤 양방향 시험. |
| 트레이 | Shell_NotifyIconW와 TrackPopupMenu, 기존 PNG 세 장을 리소스로 변환. listen > busy > idle. 툴팁과 비활성 키·장치 안내, 토글 켰을 때 조합 표시, 좌클릭 설정, 우클릭 설정·사전·종료. 새 버전 메뉴는 맨 위에서 업데이트 탭으로 이동. 키·버전 변경당 한 번 갱신, TaskbarCreated 후 재등록 시험. SetForegroundWindow → TrackPopupMenu → PostMessageW(WM_NULL)로 바깥 클릭 닫힘 보장. NIF_INFO 풍선, szTip은 NUL 포함 128 WCHAR 한도에서 surrogate를 나누지 않는다. |
| 오버레이 | WS_POPUP + WS_EX_LAYERED/TRANSPARENT/TOOLWINDOW/NOACTIVATE/TOPMOST, SWP_NOACTIVATE, GDI 이중 버퍼. 표시·도킹·해상도 변경 시 주 화면과 DPI 재조회, 아래 110 논리 px 중앙, 최소 300×46 논리 px, 맑은 고딕 11pt, alpha 0.92. 시간 고정 폭과 min(1,(RMS×12)^0.6), 토글 종료 안내. 오류는 .chars().take(26)으로 자른다. 뒤 창 클릭·포커스 유지 시험. |
| 표시 경쟁 | 30ms 이내 큐 처리 목표. busy 수와 listening을 따로 보관해 지난 결과가 새 녹음을 가리지 않는다. done 0.6초, nospeech 0.9초, moved/held/blocked/error/jobfail 3초, ready/lost 4초, 지정 취소 1.2초·hold 설정 2.5초·토글 설정 3초. capturebad/capturesame 재시도와 제어 오류만 녹음 종료 확인. |

3단계는 기능 동등성을 먼저 확인하고 외관 변경은 비교 측정 후로 미룬다. 탭마다 EnableThemeDialogTexture(ETDT_ENABLETAB), IsDialogMessageW, WS_GROUP/WS_TABSTOP으로 배경·Tab 이동·방향키 탐색을 확인한다. 탭 높이는 폰트 실측과 받침 여백을 포함한다. DrawTextW(DT_CALCRECT)로 전체 설명과 2~3줄 upd_status 높이를 구한 뒤 버튼을 아래로 배치한다. 작업 영역을 넘으면 스크롤한다. 캡처 버튼은 ‘누르는 키로 지정…’과 ‘지금 키를 누르세요…’를 전환한다. 연결 안 됨·직접 지정 표시 항목 재선택은 무시한다. 업데이트 하단은 설치판 용량과 저장소판 git pull 후 setup.cmd 안내로 구분한다.

콘솔 회귀 시험은 PowerShell 파이프의 --version, --list-devices 파일 리다이렉션, 부모 없는 실행, --verbose의 Ctrl+C, run_dictate.cmd 종료와 부모 Ctrl+C 뒤 트레이 생존, 시작 오류 MessageBoxW, --settings/--replacements/--model 한글·공백 경로를 포함한다. GUI exe의 종료 코드는 프로세스 핸들을 기다려 수집한다.

## 업데이트와 설치

### 기존 계약 유지

- 전용 스레드는 시작 60초 후 바쁘지 않을 때 .cache/update/soritype-update-* 잔여만 청소한다. 설치 파일 다운로드 직전에도 같은 청소를 한다. 첫 60초 중 활성화해도 즉시 깨운다. 기본 하루 1회, 1시간마다 재평가, 활성화 시 깨운다. 시계 역행 또는 이미 알린 상위 버전을 재시작 후 다시 찾을 때도 검사한다. 수동 확인은 꺼져 있어도 허용한다. 성공 시에만 checked 갱신, 수동도 notified 기록, 자동이며 아직 켜져 있고 새 버전일 때만 풍선 한 번. 자동 실패는 조용히, 수동 실패는 error, 재확인 실패는 기존 available 보존. 일반 예외는 확인 시 ‘인터넷 연결을 확인하세요’, 파일 실패 시 ‘받지 못했습니다: {e}’로 구분한다.
- GET https://api.github.com/repos/bluekds/soritype/releases?per_page=30, User-Agent soritype/버전, Accept application/vnd.github+json. 음성·본문·키·장치 식별자는 보내지 않는다. JSON 상한 8 MiB. draft와 prerelease가 명시적으로 false이고 v 선택 + 각 1–4자리 세 숫자인 태그 중 가장 큰 튜플만 비교한다. 앱 릴리스가 없으면 오류, 같거나 과거면 latest. 최고 버전에 파일이 빠져도 하위 버전으로 내리지 않는다.
- 정확히 soritype-update-X.Y.Z.exe, https://github.com/bluekds/soritype/releases/download/ 아래 같은 파일명, 정수 크기 1바이트 이상 64 MiB 이하, digest는 sha256: 뒤 소문자 hex 64자리. 설명 링크가 이 저장소 releases 아래가 아니면 releases/latest. HTTPS 전용, 매 redirect에서 scheme 검사·최대 10회, downgrade 거절. 연결·읽기 제한은 확인 15초/파일 60초, DNS부터 redirect·마지막 본문까지 단일 monotonic deadline은 각각 60/900초. 조금씩 보내는 응답도 끊는다.
- checking/downloading/installing 중 중복 작업을 막는다. UI에 마지막 확인 지역 시각(잘못된 시각 생략), 진행률, 실패 이유 표시. 지금 확인은 유휴 시, 설치는 available이면서 installed일 때, 변경점은 info가 있을 때만 가능하다. 업데이트를 누른 뒤에만 64 KiB 단위로 .part에 쓰면서 길이·SHA-256을 확인한다. 초과 즉시 중지, 부족·불일치·중단 시 정리, 일치 후 같은 폴더 rename. 해시는 릴리스 게시자 침해까지 방어하지 못한다.
- HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6C1E2B7A-4F0D-4C8E-9B3A-50524F494E54}_is1의 InstallLocation과 exe 폴더를 CreateFileW(FILE_FLAG_BACKUP_SEMANTICS)의 볼륨·파일 ID로 시작 및 실행 직전에 비교한다. Python 1.5.0은 models/int8/encoder.onnx도 요구한다. Rust 설치본은 별도 설치 표식과 해당 exe를 확인해 GPU 단독 설치도 업데이트할 수 있게 한다. 모델 건전성은 설치 전 검사에서 판단한다. 절대 경로로 `/SILENT /SP- /NOCANCEL /relaunch=1` 전달. DETACHED_PROCESS와 CREATE_NEW_PROCESS_GROUP, BREAKAWAY_FROM_JOB 실패 시 그 플래그만 빼고 재시도한다. spawn 성공 후 앱 종료, 실패 시 available로 복귀한다.

### 온라인 패키지와 공통 다운로더

| 산출물 | 내용 | 전송량 예산 |
|---|---|---|
| soritype-setup-X.Y.Z.exe | 앱·기본 runtime·고지·설치 지원 파일. Silero와 MIT 고지 포함. ASR은 온라인 설치 | 약 15–40 MB |
| soritype-update-X.Y.Z.exe | 앱·기본 runtime·Silero와 MIT 고지 갱신. ASR 모델은 유지한다. | 약 15–40 MB, 67,108,864 B 초과 시 빌드 실패 |
| soritype-portable-X.Y.Z.zip | 저장소 사용자를 위한 exe·기본 runtime·Silero·고지 | 약 15–40 MB |
| 신규 모델 | int8.zip 또는 gpu_int8.zip 중 하나와 고지 | 기존 zip 기준 약 560 또는 495 MB |
| GPU 추가 | ORT CUDA provider와 축소 NVIDIA 구성 | 검수 기준 wheel 약 952 MB, ORT 포함 설치 약 1,320 MB. 재사용 시 감소 |

기존 1.5.0 setup 1,003,614,960 B, update 4,045,962 B와 구별한다. Rust 패키지 크기는 빌드 전 추정치다. 전체 NVIDIA 구성의 검수 기준은 전송 1,287 MB, 설치 1,885 MB다. 다운로드 전 압축본 한 개, 추출본, 기존 설치와 staging이 동시에 있을 때의 최대 공간을 확인한다.

1. installer/build.ps1은 cargo metadata·--version·-Version을 일치시키고 build-release.ps1로 release --locked를 빌드한다. 배포 직전 tests/check-paths.ps1로 사용자명·컴퓨터명·절대 경로와 CodeView 경로를 검사한다. -UpdateOnly도 모델 없이 가능하다. Inno Setup 6의 기존 AppId, x64compatible, lowest, 기본 경로와 한국어 UI를 유지한다. 새 설치는 시작 메뉴와 자동 실행 기본 켬, 바탕 화면 선택. 기존 설정·사전은 보존하고 신규 사전만 생성한다.
2. 공개 모델은 `<공개 HF 저장소>`의 고정 태그 또는 커밋을 우선하고 GitHub Release models-v2를 예비로 쓴다. exe와 설치 프로그램에 동일 manifest를 넣어 변형별 정확한 크기·SHA-256, 추출 대상 encoder.onnx, decoder.onnx, mel_filters.npy, vocab.json, LICENSE/NOTICE를 검증한다. 기존 models-v2 두 zip의 해시는 setup.ps1의 modelSha와 대조한다. 두 공급원의 바이트가 다르면 원본별 크기·해시와 동일한 추출 결과를 각각 고정한다. 공통 models/silero_vad.onnx(약 2 MB)는 MIT 고지와 묶어 배포하고 HF에서 받지 않는다. 사용자 확인 전 저장소 이름·업로드를 확정하지 않는다.
3. 설치 프로그램은 임시 추출한 `soritype.exe --fetch --models <절대경로> --device cpu` 또는 `--device cuda`를 호출한다. 사용자 앱과 같은 Rust 전송 코드를 사용한다. 창 또는 상속한 진행률 파이프로 파일별·전체 바이트, 재시도, 취소를 표시한다. 공개 모델·wheel은 인증 정보 없이 HTTPS로만 받는다. 별도 요청한 개인 -ModelRepo/-ModelRevision은 기존 비공개 인증과 선택적 SHA256SUMS.txt를 유지한다. 인증은 해당 HF 원본에만 보내고 리디렉션에서 제거한다. 로그·명령행·공개 예비 경로로 전달하지 않는다.
4. 대용량 모델·wheel은 manifest ID·크기·해시별 .part와 validator를 보관한다. 재시도 때 Range와 유효한 If-Range를 사용한다. 206은 Content-Range 시작과 전체 길이가 맞아야 이어 붙인다. 200이면 처음부터 쓰고, 416이면 완성본 해시 확인 후 불일치 시 초기화한다. 원본 변경·validator 불일치·손상 시 부분본을 버린다. 네트워크 단절·429·5xx에 최대 3회 지수 지연과 제한된 Retry-After를 적용한다. 읽기 60초, 파일별 전체 60분 한도에 재시도와 리디렉션을 포함한다. 자동 재시도 소진 시 공개 모델은 예비 공급원으로 한 번 전환하고 이후 수동 재시도를 제공한다. 업데이트 EXE는 앞 절의 900초와 실패 시 삭제 규칙을 유지한다.
5. 완성 파일 전체 길이와 SHA-256이 맞아야 압축을 푼다. 허용 경로·해제 크기를 제한하고 절대 경로·상위 탈출·중복 이름·재분석 지점은 거부한다. 추출 후 파일 해시와 구조를 다시 검사하고 같은 볼륨에서 교체한다. 새 모델 시험 전까지 기존 모델을 보존한다. 사용자 모델의 SOURCE.txt와 선택 내역을 존중하며 공개 모델 해시와 다르다는 이유만으로 덮어쓰지 않는다.

### 설치 유형에 따른 시작 경로

| 유형 | PrepareToInstall에서 확인할 대상 | 시작과 복구 |
|---|---|---|
| 신규 CPU | 임시 기본 runtime, 내려받은 int8과 Silero | CPU로 준비한다. GPU를 새로 달면 gpu_int8과 runtime 추가 받기를 제안한다. |
| 신규 NVIDIA | 드라이버 탐지 후 임시 Rust 다운로더로 GPU runtime을 먼저 준비하고 gpu_int8 한 종류와 Silero로 CUDA 자체 시험 | GPU 단독으로 시작한다. 모델 선택 전 GPU 준비 불가 시 CPU 설치 동의를 받는다. 이미 GPU 모델만 받은 뒤 실패하면 int8 전환 용량을 알리고 사용자 선택으로 다시 받거나 중단한다. |
| Python 1.5.0 업데이트 또는 기존 설치 위 전체판 | 기존 {app}의 int8과 Silero에 새 기본 runtime을 사용한다. 기존 모델은 재다운로드하지 않는다. | CPU로 먼저 준비 신호를 보낸다. 이후 기존 gpu_int8이 있으면 GPU 준비를 진행한다. |
| Rust 업데이트 | int8이 있으면 CPU 검사. GPU 모델만 있으면 해당 모델과 호환 GPU runtime을 임시 경로에서 검사한다. 필요 시 새 runtime만 미리 준비한다. | ASR 모델은 받거나 바꾸지 않는다. GPU 전용 검사가 실패하면 기존 설치를 유지하고 복구 방법을 안내한다. |

**한 모델 설치와 CPU 우선의 경계** — int8 없이 CPU int8 추론은 불가능하다. CPU 우선은 1.5.0 이전과 CPU 모델 보유 PC에 적용한다. GPU 전용 신규 설치는 GPU 사전 시험 후 시작하며 실패하면 CPU 모델을 받을지 묻는다. 앱 기동 시 모델 누락·손상, GPU 제거·추가, --device cpu에 필요한 int8 부재가 확인되면 해당 모델 다시 받기를 제안한다. 사용자가 거절하면 가능한 기존 EP 또는 설정·복구 화면을 유지한다. 사용자 모델은 원래 경로에서 다시 가져오도록 안내한다. 업데이트 프로그램이 이 절차를 자동 실행하지 않는다.

### 1.5.0 → Rust 전환 순서

1. InitializeSetup에서 기존 제거 키를 확인해 업데이트 대상은 InstallLocation으로 고정한다. 다른 /DIR을 거절한다. PrepareToInstall 안에서 모든 사전 검증을 끝낸다. 앱 폴더·시작 메뉴·바탕 화면 링크의 존재, 대상·인자·작업 폴더·아이콘과 Run의 원래 값/부재를 메모리에 저장한다. 이 설치에 속하지 않는 값은 제외한다.
2. Inno [Code]가 직접 실행 경로와 명령행 인자를 정규화해 이 폴더의 dictate.py를 실행한 pythonw.exe/python.exe와 이 폴더의 soritype.exe만 종료한다. 기존 setup.ps1 -Stop의 exit 0에 의존하지 않는다. 종료·프로세스 재조회·Local\voice_asr_dictate 해제를 확인한다. 다른 복사본의 mutex가 남거나 식별할 수 없으면 그 프로세스를 건드리지 않고 중단한다. WizardSilent에서는 보조 창을 숨긴다.
3. [Files] 전에 ExtractTemporaryFile로 {tmp}에 새 exe와 기본 runtime을 푼다. `soritype.exe --self-test --device cpu --runtime "{tmp}\runtime" --models "{app}\models"`로 int8 네 파일, 1초 무음 encoder·decoder와 Silero 프레임을 검사한다. 0 성공, 2 인자, 3 DLL/EP, 4 모델, 5 추론 오류, 6 FLEURS 58번 정답 불일치(CER > 0.20)로 구분한다. 앱은 훅 시작 전 실제 세션도 검사한다. 훅·마이크·설정 저장·네트워크·단일 실행 이벤트는 사용하지 않는다. 강제 EP 시험은 자동 폴백을 금지한다. **설치 프로그램은 `--device cuda` 사전 시험의 3과 5를 모두 GPU 사용 불가로 처리한다.** CUDA 세션 생성 중 파일 누락·읽기 실패, protobuf·그래프 오류 등 명백한 모델 문제만 4다. VRAM 부족을 비롯한 나머지 CUDA 세션 생성 실패는 3, 첫 추론 중 VRAM 부족이나 cuDNN 하위 DLL 로드 실패는 5다. 이때 모델 손상으로 단정해 자동으로 다시 받지 않는다. 신규 설치는 위 표의 임시 모델 경로를 전달한다.
4. 실패하면 [Files]에 진입하지 않는다. 기존 파일·링크·등록 정보를 그대로 두고 /relaunch=1이면 이미 꺼진 기존 앱을 원래 .lnk로 다시 시작한다. 성공하면 새 soritype.exe와 runtime 아래에 배치한다. 최초 이전에서는 옛 파일을 덮지 않는다. 지원 스크립트도 runtime 아래 별도 경로에 둔다. 전환 대상은 기존 설치 소유 링크와 Run뿐이다. 링크는 exe로 바꾸고 -s 인자를 제거하며 기존 작업 폴더와 아이콘을 유지한다. 삭제된 링크나 꺼진 Run을 새로 만들지 않는다.
5. /relaunch=1이면 설치기가 Local\soritype_ready를 manual-reset, 초기 비신호로 생성하고 새 앱을 한 번 실행한다. 기존 이벤트가 남아 있으면 오래된 신호를 성공으로 쓰지 않는다. 새 앱이 모델 예열·제어·훅·트레이 준비 후 SetEvent한다. 마이크 0개는 안내 가능한 준비 상태다. 설치기는 프로세스 종료와 이벤트를 함께 최대 120초 기다린다. 시간 초과·시작 실패·오류 종료 시 이번에 시작한 자식만 중지하고 링크와 Run을 원래 pythonw 대상으로 복원한 뒤 옛 링크를 실행한다. 성공·실패 모두 핸들을 닫는다. 수동 설치 후 실행 선택 시에도 같은 확인을 한다. 수동 설치 완료 화면에서 사용자가 실행을 선택한 경우에만 설치기가 `--show-settings`를 전달한다. `/relaunch=1` 자동 업데이트와 로그인 자동 실행은 옵션 없이 준비 오버레이와 트레이만 표시한다. 설정 파일은 사용자가 설정을 처음 바꿀 때 만든다. 이는 실행 경로만 복귀시키며 Inno 제거 정보·설치 버전은 남는다. 첫 판에는 교체 journal이나 설치 전체 자동 롤백을 두지 않는다.
6. 첫 Rust 판은 .venv, .python, .tools, 옛 앱·지원 파일을 보존한다. 기존 run.cmd transcribe.py와 live.py도 유지한다. Rust가 비어 있지 않은 문장을 pasted/typed로 완료한 경우에만 버전과 성공 여부를 별도 로컬 표식에 기록한다. 음성·본문·대상은 남기지 않는다. 다음 업데이트에서 표식을 확인한 설치본만 정리 후보로 삼고 Python 도구 사용이 끊길 수 있음을 안내한다. 저장소는 제외한다.
7. 향후 정리는 설치 루트와 소유권을 확인하고 하위 reparse point를 따라가지 않고 정션 자체만 제거한다. PowerShell 5.1 재귀 삭제를 그대로 쓰지 않는다. 1.5.0 uv 정션과 오류 448을 재현해 RedirectionGuard=yes로 통과하기 전에는 기존 예외를 성급히 제거하지 않는다. 제거 시 두 앱을 종료하고 등록·링크, 다운로드한 모델, runtime·staging·캐시를 정리한다. 기존 설정·사전 삭제 안내를 유지한다. 옛 Inno 제거 목록의 재귀 항목도 경계 밖을 지우지 않는지 시험한다.

### GPU 준비와 공급망

- 설치 후 GPU 준비는 Rust 앱이 담당한다. CPU가 준비된 뒤 별도 작업에서 manifest와 일치하는 기존 runtime·.venv의 DLL과 LICENSE/NOTICE를 찾는다. 동일 볼륨이면 하드 링크, 불가하면 복사한다. 링크한 원본은 절대 제자리 수정하지 않고 활성화 직전 다시 해시를 검사한다. 이전 Python 패키지 변경으로 링크된 바이트가 달라질 위험이 있으므로 다음 기동 시에도 확인한다.
- 부족한 구성은 공식 PyPI wheel 한 개씩 받는다. 배포 manifest에 버전·URL·크기·wheel SHA-256·멤버 경로·해시를 고정한다. 검증 → 필요한 DLL 및 *.dist-info/licenses 등 LICENSE/NOTICE 추출 → wheel 삭제 순서다. NVIDIA 재배포 묶음을 별도 호스팅하지 않는다. 준비 중에도 CPU 받아쓰기를 허용한다.
- runtime/<버전>/win-x64-gpu.staging에 코어 포함 전체를 구성하고 별도 프로세스로 --self-test --device cuda --runtime <staging> --models <models>를 실행한다. 성공 후 핸들 해제·정식 폴더 rename을 마친다. 이미 로드된 ORT의 검색 경로가 남으므로 녹음·Job·출력 종료 후 앱을 안전하게 재시작해 GPU로 옮긴다. CPU runtime은 보존한다. 실패 시 CPU 유지, 설정에 ‘GPU 준비 안 됨 · 다시 시도’를 표시한다. GPU만 있는 경우는 앞의 복구 절차를 따른다.
- THIRD_PARTY_NOTICES.md에서 ORT·PortAudio·VC 런타임과 Rust 의존성을 직접 배포 항목으로 분리한다. ORT·PortAudio MIT 전문, 관련 LICENSE/NOTICE, Microsoft 재배포 가능 파일 목록과 이용 조건을 빌드 전에 확인한다. 다운로드한 모델과 NVIDIA 고지 전문은 모델 폴더와 runtime/<버전>/licenses에 보존한다. 링크 재사용 때도 빠뜨리지 않는다.

### 저장소·학습과 배포 복귀

- 저장소는 git pull 뒤 setup.cmd를 실행한다. 당분간 저장소의 dictate.py는 pythonw에서 ‘setup.cmd를 실행하세요’ 안내 창만 보여 준다. 이전 **설치판**의 실제 dictate.py와 혼동해 덮어쓰지 않는다. 소스 버전과 같은 릴리스의 portable zip을 GitHub API digest·크기·이름·경로로 검증하고 압축을 푼다. 아직 해당 릴리스가 없는 개발 브랜치는 --locked 로컬 빌드를 쓴다. run_dictate.cmd는 exe에 인자를 전달한다. 기존 바로 가기와 Run도 이 설치 소유인 경우만 갱신한다.
- setup.ps1은 -Models(Position=0)로 `setup.cmd "경로"`의 폴더/zip, -ModelRepo/-ModelRevision, -StartMenu/-Desktop/-Autostart/-Stop/-Log를 유지한다. 로컬 모델은 4파일 확인 후 교체하고 실패 시 원복한다. 신규 설치본은 앱 루트의 setup.cmd에서 Rust 지원 스크립트를 호출한다. 최초 이전의 옛 setup.cmd는 보존되므로 신규 모델 관리는 별도 runtime 경로의 Rust setup.cmd를 안내한다.
- 저장소의 `setup.cmd -PythonTools`는 기존 uv·.python·.venv·_python.cmd와 Python 패키지 준비를 유지한다. finetune/setup_train.ps1이 이를 호출한 뒤 별도 학습 환경을 만든다. finetune/run.cmd의 check_model.py 경로를 보존한다. train/export_model의 PROMPT·EOS, prep_data/check_model의 load_audio·vad·ASR 때문에 asr_engine.py와 vad.py는 Python 참조·학습용으로 남긴다. 별도 Python 도구 설치기는 만들지 않는다. transcribe.py와 live.py는 첫 판에서 이식하지 않는다. 추후 엔진 재사용과 파일별 txt/srt 검증이 쉬운 transcribe 하위 명령을 먼저 검토하고 live는 부분·확정 출력 요구를 보고 판단한다.
- GitHub 초안에서 서명 여부를 결정하고 최종 파일의 크기·해시를 확인한다. 첫 Rust 판은 **prerelease**로 배포해 Python 1.5.0이 무시하는지 확인한다. 여러 PC에서 직접 설치·이전·복귀를 시험한 뒤 같은 릴리스를 정식으로 바꾼다. 1.5.0은 중간 버전을 건너뛰므로 이후 모든 안정판에 동일한 이름·상한·GUID와 이전 경로를 유지한다. 중간 Python 릴리스가 있다면 GPU 의존성을 같은 manifest 버전으로 고정해 재사용률을 높인다.
- 심각한 장애가 있으면 더 높은 vX.Y.Z의 Python 복구판을 같은 update 파일명·64 MiB 이하로 준비한다. 저장소 안내 stub 대신 보존한 1.5.0 실제 소스와 Python 설치 코드를 사용한다. 복구용 Inno가 새 위치의 Rust `runtime\setup.ps1 -Stop`을 호출해 **두 앱**의 경로별 종료와 실패 코드를 확인한다. 루트에 남은 옛 -Stop만 부르는 기존 Python 설치기를 그대로 재게시하지 않는다. Rust 신규 설치에도 적용하도록 GPU 전용 설치 표식을 허용하고 Python 환경이 없으면 다시 준비한다. 모델은 보존하며 CPU 모델이 필요한 경우 별도 복구 안내를 제공한다. Python 자체 시험 후 링크·활성 Run을 pythonw로 돌리고 /relaunch=1을 확인한다. Rust 자동 업데이트와 exe가 격리된 경우의 수동 실행을 모두 예행한다.

## 같은 조건의 자원·성능 비교

3단계에서 엔진·입력·제어·트레이·오버레이·기능 위주의 설정 창을 갖춘 직후, 외관 수정 전에 시행한다.

1. `measure_app.sh`에 대응하는 단일 측정 스크립트가 Python 1.5.0과 Rust release를 같은 PC에서 차례로 실행한다. 공개 원본 모델·ORT 버전·EP·스레드·AC 전원·드라이버·사전·출력 모드와 FLEURS ID를 고정한다. CPU와 CUDA별로 실행 순서를 교대해 각 5회 이상, 예열한 5초 발화는 20회씩 재고 중앙값과 원시 수치·조건을 남긴다. 두 앱을 동시에 띄우지 않는다. 배경 다운로드는 완료된 상태에서 비교한다.
2. 동일한 단조 시계로 프로세스 시작→준비 알림, 키 down→첫 샘플, ASR 시작→종료, 키 해제→전송 및 격리된 Edit에 실제 글이 나타난 시각을 구분한다. 공개 PCM 재생과 같은 출력 대상을 쓴다. 붙여넣기 뒤 복원 시간은 입력 지연에 포함하지 않는다. 첫 기동과 재기동을 구분한다.
3. PID 기준 WorkingSetPrivate, WorkingSetSize, PeakWorkingSetSize, CPU 시간 차이/경과 시간/논리 코어 수와 프로세스별 GPU 전용 메모리를 수집한다. 대기 시 준비 직후·60초 idle trim 전후 각 10초 구간, 녹음·추론 중 100ms 간격 최대 WS·private WS·VRAM을 기록한다. 전용 VRAM을 측정할 수 없으면 미측정으로 표시한다. 설치 폴더의 논리 크기와 하드 링크 중복을 제외한 실제 점유량, 설치·업데이트 파일 바이트도 비교한다. 3단계는 동일 구성의 임시 패키지를 사용하고 최종 Inno 수치는 4단계에 재측정한다.
4. `test_idle_trim.py`에 대응해 3.2/7.5/12.1/5.4/9.8초 발화 뒤 idle trim과 6.3/12.1초 재발화를 재생한다. 단축 5초 시험과 실제 60초 시험을 구분한다. 시작·유휴 trim 전후 private WS, keep_warm 호출 수·주기·소요와 on/off 해제 지연을 비교한다.
5. 제안 합격선은 EP별 준비 시간·5초 추론·해제→입력·정리 후 대기 private WS 중앙값 각각 Python의 110% 이내, 대기 CPU는 Python 대비 +0.5%p 이내다. GPU trim 후 private WS 감소와 keep_warm 사용 시 해제 지연 비악화를 확인한다. 초과 시 측정 편차와 원인을 문서화하고 재검증한다. 디스크와 최대 사용량은 최초 이전의 Python 보존 비용을 별도 표시한다.

## 단계별 완료 기준

| 단계 | 대체 시험과 산출물 | 통과 조건 |
|---|---|---|
| 1 엔진·동등성 CLI | reference.py, parity, compare.py, 모듈 단위 시험, test_stream_vad.py → stream_vad.rs, --self-test, 로더 | +crt-static, PE 의존성·실제 DLL 검색 정책·축소 CUDA 구성·PortAudio 초기화 점검. Python mel 토큰 각 300/300, Rust mel 오차와 EP별 CER ±0.15%p, 일치 수 기록·기준 미달 조사, VAD 두 기준·FIR·61/120초와 split 통과. 5초 20회 중앙값 Python 대비 110% 이내. Sandbox 가능 여부와 깨끗한 CPU 환경 결과 또는 미검증 사유 명시 |
| 2 입력·상태 | test_dictate_logic.py → control_replay.rs, config.rs, mic.rs. test_dictate.py → clean.rs, output_fake.rs, 격리 환경 win_e2e.rs. stream_vad.rs에 Job 경로 추가 | 기존 check별 대응 ID 누락·실패 0개. 38탭·지연 큐·120초 재생. 마이크 0개 기동, rate별 장시간·넘침·첫 샘플 시간 확인. 두 Edit·원격 주입·관리자 창·클립보드 sentinel·비공개 형식 통과 |
| 3 UI·비교 | test_settings_window.py → settings_win32.rs, tray.rs, overlay.rs, instance.rs. test_idle_trim.py·measure_app.sh 대응 비교표 | 네 배율에서 잘림 0, 예열 후 창 열기·닫기와 오버레이 20회 뒤 GetGuiResources의 GDI/USER 각각 증감 0, 창·타이머 각 1개 이하, 두 실행에서 훅 1개, 포커스 탈취 0회, Run on/off 확인. 위 자원·지연 기준과 비교표 완료 후 꾸미기 |
| 4 배포 | test_updater.py → release.rs, http_fixture.rs, update_state.rs, installer 시험, setup/update/portable, 문서 | HTTPS downgrade·느린 응답·프록시·Range·재시도·500·길이·해시·중복 실행·시계 역행 통과. Win10/11 신규·1.5.0 직행·GPU 단독 재업데이트·제거·저장소·Python 복귀 확인. 설정·사전·사용자 모델 해시 동일(앱 자체 update_* 갱신은 설치 직전 기준), 링크·Run 유지, 사전 실패·준비 시간 초과 복귀, 64 MiB 준수 |

- 실제 CUDA 시험은 일반 VM 대신 별도 NVIDIA PC 또는 승인된 격리 Windows 사용자 환경에서 한다. 현재 사용 중인 앱·mutex·레지스트리와 충돌하는 실험은 하지 않는다. **실물 한국어 103/106키 키보드와 CPU 전용 노트북은 사용자 협조가 필요**하다. 미확인 장치는 통과로 집계하지 않는다.
- 4단계에는 README·docs/ADVANCED.md·finetune/README.md·THIRD_PARTY_NOTICES.md·설정/설치/오류 안내를 갱신한다. ‘약 4 MB’와 기존 1 GB 설치 설명, 모델·GPU 별도 다운로드와 접속처, 디스크·성능 실측, 백신 FAQ의 코드 경로, python dictate.py 대체 명령, pip·ARM64·DML 범위, git pull 후 setup.cmd, -PythonTools와 이전판 정리·제거를 반영한다.

## 2단계 구현 메모

- 검수 PC에서 120초 44.1 kHz 일괄 리샘플은 Rust 약 250 ms, Python 112 ms였다. 녹음 중 제어 스레드에서 점진 변환하고 종료 시 남은 꼬리만 처리한다. 97탭 FIR의 좌우 문맥, 보간 위치와 끝값, 짧은 입력의 길이를 일괄 결과와 대조한다.
- PortAudio 초기화와 스트림을 RAII로 관리한다. 장치 rate의 유한성·양수·지원 범위를 검사하고 변환한다. 오류·중단 경로에서도 스트림 종료와 Pa_Terminate를 보장한다.
- 일반 GUI 옵션을 추가할 때 attach_console은 파싱 결과로 진단 명령·인자 오류만 선택한다. 일반 실행과 --fetch는 제외하고 표준 핸들을 개별 보존한다.

## 남은 결정과 위험

| 결정 | 권장안 |
|---|---|
| 공개 HF 저장소 이름·고정 revision·ASR 모델 공급 | 사용자 확인 뒤 작업반장이 정한다. 양쪽 원본의 크기·해시를 먼저 고정한다. |
| GPU 전용 신규 설치 위험 | 사전 시험 실패 시 int8 다운로드 동의와 취소 경로를 시험한다. |
| GPU 전환 위험 | 로드된 DLL 혼용을 피하려고 녹음·출력 완료 후 재시작한다. 작업 중단과 트레이 재등록을 시험한다. |
| 코드 서명 | 백신 격리와 복구 실패 위험을 줄이기 위해 서명을 권한다. 비용과 관리 주체는 사용자 결정이다. |
| 다음 판의 Python 정리 | 성공 표식 확인 외에 기존 Python 도구 사용자에게 보존 선택을 제공할지 정한다. 정션 삭제 안전성 확인 전 자동 정리는 보류한다. |

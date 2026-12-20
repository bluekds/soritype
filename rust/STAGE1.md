# Rust 엔진 1단계 검수 기록

공개 FLEURS ko test 앞 300개와 이어 붙인 두 입력에서 필수 수치·속도 기준을 통과했다. 별도로 만든 극저음량 잡음에서는 음성용 mel 허용치를 넘었다. Windows Sandbox 미설치로 깨끗한 PC 시험은 미검증이다. 이 단계의 soritype.exe는 자체 시험과 버전 조회용이며 일반 받아쓰기 앱을 대체하지 않는다.

## 비교 결과

Python ORT 1.32.0, NumPy 2.5.5(rfft complex64), Rust ort 2.0.0-rc.15(api-31), 같은 모델·장치·8스레드 설정이다. Python은 EP마다 다른 프로세스로 재실행해 PCM SHA-256과 청크별 토큰을 302/302 재확인했다. Python mel은 두 모델에서 f32 바이트가 같은지 확인하고 공용으로 썼다.

| 기준 | CPU int8 | CUDA gpu_int8 축소 | CUDA 전체 |
|---|---:|---:|---:|
| Python mel 토큰 일치 | 300/300 | 300/300 | 300/300 |
| Rust mel 토큰 일치 | 281/300 | 298/300 | 298/300 |
| Python CER | 4.462951% | 4.462951% | 4.462951% |
| Rust CER | 4.384654% | 4.455833% | 4.455833% |
| 차이(%p) | −0.078297 | −0.007118 | −0.007118 |
| Python 5초 입력 중앙값(ms) | 94.232 | 42.867 | 42.867 |
| Rust 5초 입력 중앙값(ms) | 91.933 | 39.377 | 40.071 |
| Rust/Python | 97.56% | 91.86% | 93.48% |

- CER은 첫 300개에서 NFKC·소문자 처리 후 공백, 문장부호, 기호, 제어문자 등을 제외한 편집거리 합을 기준 글자 수 합으로 나눴다. ±0.15%p 안이다. 토큰 일치 수는 조사 기준 CPU 270, CUDA 295 이상이다. 같은 mel의 디코드와 detok은 모두 같았다. 축소·전체 CUDA의 시간 외 출력 JSON 302행도 전부 일치했다.
- 첫 발화 앞 80,000샘플을 transcribe로 4회 예열, 20회 측정했다. 시작·마이크·출력 시간은 제외했다. Python 기준 생성 CPU 약 88초, CUDA 47초, Rust 양쪽 mel 비교 CPU 약 154초, 축소 CUDA 65초, 전체 68초였다.
- 302건 중 가장 큰 발화별 mel RMSE 1.35042e-6, 최대 절대차 1.04606e-4로 각각 1e-5, 1e-3 이하이다. 긴 입력의 분할 길이는 61초 [462400,400000,113600], 120초 [462400,400000,456000,441600,160000]샘플이다. 전체 302건의 경계가 같았고 두 긴 입력은 두 mel 경로의 토큰과 최종 문자열도 모두 같았다.
- Silero CPU 확률 최대 절대차 0, 프레임 수 동일. 동일 확률 주입 및 독립 추론 모두 구간과 샘플 인덱스 302/302 일치. 첫 10개와 긴 두 개는 불규칙한 입력 블록으로도 오프라인과 확률·구간이 같았다.
- 97탭 FIR 및 보간은 8/16/44.1/48/96/192 kHz에서 빈 입력·짧은 입력·임펄스·난수·1/7/10 kHz 총 42건의 길이가 같고 최대 절대차 2.34e-16으로 2e-6 이하였다.
- **저분산 진단**에서 1초 무음은 오차 0이었다. 표준편차 1e-4의 합성 백색 잡음(seed 10)은 RMSE 4.96901e-5, 최대 2.26557e-3으로 음성 기준을 넘었다. 정규화 전 log mel 최대 차이는 1.90735e-6이었다. Python log mel을 Rust에서 정규화하면 원본과 완전히 같다. FFT·필터 누산·로그 단계에서 생긴 작은 차이가 낮은 분산 때문에 확대된다. 세 연산별 기여도는 미확정이다. 이 진단은 공개 음성 판정과 분리해 원시 오차와 정규화 일치를 검사하고 음성 기준 초과를 출력한다. 잡음에서도 같은 허용치가 필요하면 연산별 비교가 더 필요하다.
- 진단을 위해 정규화 함수를 분리한 뒤 release에서 302개 각각의 RMSE와 최대차를 기존 기록과 대조해 전부 일치했다. 이 빌드의 첫 문장 출력도 세 구성 모두 동일했다. 추가 20회 중앙값은 각각 94.090, 36.068, 36.536 ms였다. 표는 전체 비교 실행 값이다.

## 실행 파일과 로더

- Rust 폴더에서 빌드해야 .cargo/config.toml의 x64 MSVC +crt-static이 적용된다. 버전 유일 원본은 Cargo.toml이다. 임시 개발 번호 1.6.0-alpha.1은 정식 배포 번호가 아니다. Cargo.lock을 포함한다. 앱은 release의 soritype.exe 하나이며 parity.exe, devices.exe와 memprobe.exe는 개발용이다.
- SetDefaultDllDirectories로 System32와 등록 폴더만 허용하고 AddDllDirectory와 ORT 절대 경로를 쓴다. ORT 원격 분석을 끈다. 프로세스별 한 폴더만 등록한다. 두 EP 모두 I/O binding을 써 디코더 구현을 공유하고 CUDA KV는 장치에 유지한다. textclean을 앞당겨 구현했고 시험은 모듈 내부와 별도 통합 시험에 나눴다.
- CPU 7 DLL 23,154,128 B, 축소 CUDA 21 DLL 1,321,574,584 B, 전체 28 DLL 1,885,978,568 B이다. CPU는 GPU wheel의 코어와 shared, VC143 app-local 4개, PortAudio를 포함한다. 축소판은 CUDA provider, cudart64_13, cublas64_13, cublasLt64_13과 cuDNN 10개를 더한다. 같은 볼륨 하드 링크의 논리 크기다. 개발 runtime 파일은 원본과 연결되어 있으므로 직접 수정하지 않는다.
- dumpbin /dependents에서 exe는 KERNEL32, bcryptprimitives, ntdll, api-ms-win-core-synch-l1-2-0만 참조했다. ORT 코어는 MSVCP140, MSVCP140_1, VCRUNTIME140, VCRUNTIME140_1이 필요하다. CUDA provider는 cublasLt64_13, cublas64_13, providers_shared와 VC 등이 필요하다. PortAudio는 WINMM, ole32, SETUPAPI, KERNEL32, USER32, ADVAPI32를 참조한다. 제한한 PATH에서 자식 프로세스의 ORT·VC·CUDA 라이브러리 경로를 확인했다.
- --version 리디렉션, --self-test CPU·CUDA 모두 0(1초 무음, Silero 0.010819703). 인자 누락 2, CPU 폴더로 CUDA 강제 3, 모델 없음 4, 입력 규격이 다른 그래프 5를 확인했다. devices는 입력 가능 장치 19개, 기본 인덱스 1을 확인하고 종료했다. 녹음은 하지 않았다.
- 다른 GPU 세대에서 nvrtc가 필요할지는 미검증이다. 이 PC의 축소판은 nvrtc 없이 동작했다. cudart64_13.dll은 이 시험의 로드 목록이나 provider 직접 의존성에 없었다. 다른 환경의 호환성을 위해 약 551 KB인 이 DLL은 구성 검사에 유지한다. 모듈 경로 관측은 40 ms 간격이라 일시적으로 로드한 모듈이 누락될 수 있다.
- WindowsSandbox.exe가 설치되어 있지 않다. 관리자 권한·재부팅이 필요해 활성화하지 않았다. 깨끗한 시스템의 CPU 검증은 남아 있다. 배포 시 Silero와 MIT 고지는 포함하고 GPU 단독 설치는 사전 시험 실패 시 CPU 다운로드 동의를 받는다. GPU 전환은 녹음·출력 후 재시작한다.

## 검수 반영

- CLI 진입 시 DLL 검색을 제한한다. 필수 파일이 빠진 폴더를 거절한 뒤 GPU 폴더 등록이 가능하다. CUDA_VISIBLE_DEVICES=-1에서 강제 CUDA는 3, 자동 모드는 기존 Environment로 CPU int8 재추론에 성공하고 사유를 반환했다. 첫 추론 실패 시에도 같은 자동 전환 경로를 쓴다. 자체 시험에는 적용하지 않는다.
- CUDA 손상 protobuf 4, 별도 복사한 runtime의 cudnn_ops64_9.dll 손상 5를 확인했다. 설치기는 GPU 시험에서 3·5 모두 GPU 불가로 처리한다. VRAM 부족은 세션 생성 시 3, 첫 추론 중 5다. 사용 중인 GPU에 메모리 고갈을 유발하는 실험은 하지 않았다.
- CWD·PATH 선두에 가짜 DLL을 두고 CPU·CUDA 성공을 확인했다. nvrtc·nvJitLink·cufft도 경로 검사 대상이다. stdout·stderr 각각 단독 리디렉션과 닫힌 파이프에서 정상 종료 코드를 확인했다. RUSTFLAGS로 정적 CRT를 끈 cargo check는 compile_error!에서 차단됐다. 문서 시험에도 정적 CRT 옵션을 지정했다.
- logits는 실제 출력 [1, vocab.len()]을 검사한다. 두 EP에서 토큰 상한 0·1·4·전체·전체+1과 keep_warm 직후 재추론을 시험했다. 빈 mel 정규화, CR 단독과 Python splitlines 구분자, BOM 하나 제거를 확인한다. 독립 VAD 구간·샘플 일치도 합격식에 포함해 기존 기록 세 구성 모두 302/302를 재확인했다.
- [엔진 메모리 비교와 재실행](MEMORY.md)에 두 프로그램의 수치와 검수 추가 명령을 정리했다. 2단계의 리샘플·마이크·콘솔 과제는 DESIGN.md에 있다.

## 검수 재현

이 PC의 PowerShell에서 아래 순서로 실행한다. 각 명령이 실패하면 다음 단계 전에 원인을 확인한다. 공개 FLEURS와 기존 모델, 작업반장이 준비한 .cache\soritype-vc의 VC143 x64 재배포 DLL 4개(폴더 14.44.35112, 실제 파일 버전 14.44.35208.0)가 필요하다. Git Bash를 명시해 WSL과 구별한다.

```powershell
$f = (Resolve-Path ..\..\..).Path  # rust 폴더에서 시작. 작업 폴더 = 저장소(<작업 폴더>\dist\soritype)의 두 단계 위
Set-Location "$f\dist\soritype\rust"
$env:TEMP = $env:TMP = "$f\.cache\tmp"
$env:CARGO_TARGET_DIR = "$env:TEMP\soritype-target"
$env:PYTHONDONTWRITEBYTECODE = '1'
$env:CUDA_CACHE_DISABLE = '1'
$c = "$f\scripts\cargo.cmd"
$bash = 'C:\Program Files\Git\bin\bash.exe'
$db = 'C:\Program Files\Microsoft Visual Studio\2022\Professional\VC\Tools\MSVC\14.44.35207\bin\Hostx64\x64\dumpbin.exe'
$q = "$env:TEMP\parity"
$rt = "$f\.cache\soritype-runtime"
$exe = "$env:CARGO_TARGET_DIR\release"
$tests = "$pwd\tests"
New-Item -ItemType Directory -Force $q | Out-Null
powershell -NoProfile -ExecutionPolicy Bypass -File tests/runtime.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-release.ps1
& $c test --locked
& $c clippy --locked --all-targets -- -D warnings
& $c fmt --check
powershell -NoProfile -ExecutionPolicy Bypass -File tests/smoke.ps1 -Dumpbin $db | Tee-Object "$q/smoke.log"

# CPU가 공용 PCM과 mel을 먼저 생성한다.
foreach ($dev in 'cpu','cuda') {
    & $bash "$f/scripts/run.sh" "$tests/reference.py" --device $dev | Tee-Object "$q/ref-$dev.log"
    if ($LASTEXITCODE) { throw $dev }
    & $bash "$f/scripts/run.sh" "$tests/reference.py" --device $dev --verify | Tee-Object "$q/repeat-$dev.log"
    if ($LASTEXITCODE) { throw $dev }
}
& $bash "$f/scripts/run.sh" "$tests/reference.py" --synthetic
foreach ($label in 'cpu','cuda','full') {
    $d = if ($label -eq 'cpu') { 'cpu' } else { 'cuda' }
    & "$exe/parity.exe" $d "$rt/$label" ../models $q $label | Tee-Object "$q/run-$label.log"
    if ($LASTEXITCODE) { throw $label }
}
& $bash "$f/scripts/run.sh" "$tests/compare.py"
if ($LASTEXITCODE) { throw 'parity' }
& $c test --locked --test stream_vad -- --ignored
& $c test --locked --release --test engine -- --ignored
& $c test --locked --lib -- --ignored --nocapture
```

일반 시험 8개, 별도 데이터·환경 시험 5개, clippy 및 fmt 통과. 기록은 개발 작업 폴더의 `.cache\tmp\parity`의 summary.json, cpu/cuda.jsonl, rust-{cpu,cuda,full}.jsonl, *-bench.json, ref-*.log(해시), repeat-*.log, run-*.log, smoke.log, release-loaded.txt, release-*.imports.txt에 있다. 자체 시험만 다시 할 때는 `& "$exe/soritype.exe" --self-test --device cpu --runtime "$rt/cpu" --models "$f/dist/soritype/models" | Out-String`으로 실행한다. CUDA는 두 cpu를 cuda로 바꾼다.

## 변경 파일

- .cargo/config.toml, Cargo.toml, Cargo.lock
- src/lib.rs, src/main.rs, src/runtime.rs, src/dsp.rs, src/engine.rs, src/vad.rs, src/clean.rs
- src/bin/devices.rs, src/bin/parity.rs, src/bin/memprobe.rs
- tests/runtime.ps1, tests/smoke.ps1, tests/reference.py, tests/compare.py, tests/engine.rs, tests/stream_vad.rs
- tests/fallback.rs, tests/memory.ps1, tests/memprobe.py, tests/compare_memory.py
- DESIGN.md, STAGE1.md, MEMORY.md

기존 Python 소스, 설정, 모델, spike는 바꾸지 않았다.

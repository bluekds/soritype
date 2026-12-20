# 1단계 검수 후 엔진 메모리 비교

같은 공개 음성을 받아쓴 뒤 10초 대기했을 때 **Rust의 전용 작업 집합이 CPU에서 23.3 MiB, CUDA에서 8.0 MiB 작았다.** 두 CUDA 프로세스의 전용 GPU 메모리는 각각 1,024.2 MiB였다. 이 값은 엔진과 언어 런타임을 포함한다. 훅·마이크·트레이·창을 포함한 앱 전체 비교는 3단계에서 한다.

## 단계별 중앙값

각 칸은 **Python / Rust**, 단위는 MiB다. 각 EP에서 Python과 Rust를 한 번씩 번갈아 새로 실행하는 순서를 세 번 반복했다. 12개 프로세스 각각에서 6번 측정했다.

| EP | stage | WS | commit | private WS | peak WS | VRAM |
|---|---|---:|---:|---:|---:|---:|
| cpu | engine | 950.3 / 925.2 | 1671.5 / 914.6 | 927.4 / 909.8 | 1009.7 / 987.6 | - |
| cpu | vad | 953.9 / 927.8 | 1674.9 / 917.1 | 930.8 / 912.2 | 1009.7 / 987.6 | - |
| cpu | warm | 972.2 / 942.9 | 1727.3 / 935.5 | 948.4 / 926.7 | 1009.7 / 987.6 | - |
| cpu | speech | 1005.6 / 974.7 | 1779.3 / 986.9 | 981.7 / 958.4 | 1009.7 / 987.6 | - |
| cpu | idle | 1005.6 / 974.7 | 1779.3 / 986.9 | 981.7 / 958.4 | 1009.7 / 987.6 | - |
| cpu | trim | 1.3 / 0.3 | 1779.3 / 986.9 | 0.7 / 0.1 | 1009.7 / 987.6 | - |
| cuda | engine | 463.2 / 389.7 | 2484.3 / 1467.1 | 335.6 / 288.1 | 848.0 / 775.1 | 998.2 / 998.2 |
| cuda | vad | 468.8 / 395.6 | 2487.5 / 1471.5 | 340.9 / 293.8 | 848.0 / 775.1 | 998.2 / 998.2 |
| cuda | warm | 26.8 / 19.6 | 3106.3 / 2083.2 | 20.3 / 14.6 | 1050.9 / 1007.8 | 1024.2 / 1024.2 |
| cuda | speech | 109.0 / 99.1 | 3170.5 / 2147.6 | 97.1 / 89.1 | 1050.9 / 1007.8 | 1024.2 / 1024.2 |
| cuda | idle | 109.5 / 99.5 | 3170.5 / 2147.6 | 97.2 / 89.2 | 1050.9 / 1007.8 | 1024.2 / 1024.2 |
| cuda | trim | 1.5 / 3.9 | 3170.5 / 2147.6 | 0.9 / 1.7 | 1050.9 / 1007.8 | 1024.2 / 1024.2 |

- WS는 전체 상주 작업 집합, private WS는 작업 관리자 메모리 열에 해당하는 전용 작업 집합, peak WS는 해당 시점까지의 누적 최대 작업 집합이다. commit은 프로세스 전용 커밋(Private Bytes, PrivateUsage 대응)이다. 유휴 시 커밋 차이 CPU 792.4 MiB, CUDA 1,022.9 MiB 전체를 물리 RAM 절감량으로 해석하면 안 된다. 런타임별 기여도는 따로 분해하지 않았다.
- 두 프로그램이 PID와 단계를 출력한 뒤 응답을 기다리는 동안 동일한 외부 PowerShell 관측기가 Process 원시 카운터를 ID Process로 찾아 읽는다. VRAM은 GPU Process Memory의 해당 PID 전용 Dedicated Usage 합이다. 사용 중인 앱을 포함한 장치 전체 수치는 사용하지 않았다. 관측기 메모리는 제외했다.
- engine은 ASR 세션 생성 직후, vad는 Silero 추가 직후다. warm은 1초 무음 2회 뒤이며 CUDA만 EmptyWorkingSet 후 1회 더 실행했다. speech는 공개 FLEURS 첫 PCM 앞 5초를 5회 VAD 처리하고 받아쓴 뒤다. 60번 모두 ASR 입력 범위는 [30304, 80000)샘플이었다. idle은 10초 대기 뒤, trim은 자기 프로세스에 EmptyWorkingSet을 호출하고 추가 10초 대기한 뒤다. 마지막에는 재예열하지 않았다.
- trim 뒤 작업 집합은 크게 작아졌지만 커밋과 VRAM은 유지됐다. 다음 추론이 페이지를 다시 불러올 수 있다. 다른 앱과 일부 빌드·검사도 실행된 개발 PC의 관측치이고 깨끗한 PC는 미검증이다. Python은 기존 open_default와 wheel의 ORT·CUDA 로딩을 유지하며 개발 runtime을 검색 경로에 추가했다. Rust는 해당 wheel에서 준비한 CPU·축소 CUDA runtime을 썼다. 양쪽 모델은 int8/gpu_int8, ASR은 8스레드다.

## 재현

[STAGE1.md](STAGE1.md)의 PowerShell 변수 설정, runtime 준비, release 빌드와 공개 reference 생성 후 실행한다. probe 실행 중에는 같은 release 폴더로 다시 빌드하지 않는다. 이 PC에서 일부 Python 실행에는 Git Bash 시작 시간이 추가된다.

```powershell
& $c build --locked --release
powershell -NoProfile -ExecutionPolicy Bypass -File tests/memory.ps1 -Bash $bash
if ($LASTEXITCODE) { throw 'memory probe' }
& $bash "$f/scripts/run.sh" "$tests/compare_memory.py" | Tee-Object "$env:TEMP/memprobe/table.txt"
```

개발 작업 폴더의 `.cache\tmp\memprobe`에 {cpu,cuda}-{python,rust}-{1,2,3}.json 원시 바이트, medians.json과 table.txt를 남긴다. 두 probe는 개발용으로만 빌드·실행한다.

## 검수 반영 시험

세부 변경과 한계는 [STAGE1.md](STAGE1.md)의 검수 반영 절과 [DESIGN.md](DESIGN.md)의 설치 계약에 있다. 기존 302개 전체 기록은 독립 VAD 판정을 추가해 재비교했다. 전체 토큰·속도 벤치마크를 새로 실행하지 않았다. 이 변경에서 release mel 재검사, CPU·CUDA 상한 및 keep_warm, 강제·자동 모드, DLL·콘솔 시험은 직접 다시 실행했다. 별도 반려한 지적은 없다. 실제 VRAM 고갈, 다른 GPU 세대와 nvrtc, Windows Sandbox는 미검증이다. PortAudio RAII·rate 검사, 일반 실행 콘솔 분기와 44.1 kHz 점진 변환은 2단계로 남겼다.

```powershell
& $c test --locked
& $c test --locked --release --test engine -- --ignored
& $c test --locked --test stream_vad -- --ignored
& $c test --locked --lib -- --ignored --nocapture
$old = $env:CUDA_VISIBLE_DEVICES
try {
    $env:CUDA_VISIBLE_DEVICES = '-1'
    & $c test --locked --test fallback -- --ignored --nocapture | Tee-Object "$q/auto.log"
} finally { $env:CUDA_VISIBLE_DEVICES = $old }
powershell -NoProfile -ExecutionPolicy Bypass -File tests/smoke.ps1 -Dumpbin $db | Tee-Object "$q/review-smoke.log"
& $bash "$f/scripts/run.sh" "$tests/compare.py"
& $c fmt --check
& $c clippy --locked --all-targets -- -D warnings
# 음성 인식 실행 파일에 동적 CRT를 허용하지 않는지 확인한다. 이 명령만 의도적으로 실패해야 한다.
$old = $env:RUSTFLAGS
try {
    $env:RUSTFLAGS = '-C target-feature=-crt-static'
    & $c check --locked --lib
    if (!$LASTEXITCODE) { throw 'CRT guard missing' }
} finally { $env:RUSTFLAGS = $old }
```

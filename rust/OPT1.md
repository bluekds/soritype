# 최적화 1차

## 비교 범위

기준은 `f1269a5`의 x64 release다. 공개 FLEURS ko test 0번 앞 80,000샘플과 이를 여섯 번 이은 30초를 썼다. 프로세스를 매번 새로 띄워 CPU·CUDA별로 A→B를 세 번 반복했다. 각각 5초 입력 24회, 30초 입력 9회, CUDA 예열 중 채널 전송 21회의 전체 중앙값이다. 다른 빌드와 사용 중인 Python 앱이 있는 PC라 특히 GPU 클록과 CPU 스케줄링 편차가 컸다. 표는 엔진과 작업 큐 실험이다. 실제 키·마이크·붙여넣기·트레이를 포함한 앱 전체 수치는 별도로 잰다.

| 항목 | CPU 전 | CPU 후 | CUDA 전 | CUDA 후 |
|---|---:|---:|---:|---:|
| 세션 생성 시작부터 예열 완료 ms | 1323 | 1155 | 1774 | 1586 |
| 5초 추론 ms (휴지기 포함 실험, 추론 시간만) | 92.52 | 89.88 | 91.53 | 73.12 |
| 30초 추론 ms | 456.60 | 458.22 | 173.33 | 157.44 |
| 예열 중 전송→수신 ms | — | — | 16.29 | 1.87 |
| 수신 직후 5초 추론 ms | — | — | 49.28 | 45.17 |
| 추론 후 540 ms 프로세스 CPU 시간 core-s | 3.328 | 0.563 | 0 | 0 |
| 첫 5초 뒤 private WS / commit MiB | 970.6 / 994.5 | 973.0 / 996.7 | 86.4 / 2154.3 | 86.2 / 2155.9 |
| 30초 3회 뒤 private WS / commit MiB | 1381.2 / 1529.6 | 944.5 / 953.6 | 117.4 / 2691.6 | 101.5 / 2174.6 |
| 첫 5초 뒤 / 30초 3회 뒤 전용 VRAM MiB | — | — | 1024 / 1536 | 1032 / 1042 |
| 첫 5초 뒤 프로세스 스레드 | 18 | 14 | 28 | 17 |

- CPU 5초 중앙값은 2.9% 줄었다. 30초는 0.4% 늘었다. 5초 뒤 commit은 약 2 MiB 늘지만 긴 입력 뒤에는 약 576 MiB 줄었다. GPU도 유휴 VRAM이 8 MiB 늘고 긴 입력 뒤 494 MiB 줄었다. 메모리는 외부에서 해당 PID만 읽었다. 첫 5초 후 540 ms 시점과 장문 직후이며 60초 유휴 정리 전이다.
- 세션 측정에서 DLL 등록·모델 검증·드라이버 탐색·PortAudio는 제외했다. 입력 전 550 ms, 각 추론 후 540 ms를 쉬었다. CUDA는 클록에 따라 5초 지연 차이가 커서 별도로 AC 녹음 상황을 모사했다. 2.000~2.102초간 예열하며 별도 스레드가 큐에 보내는 시각을 키 해제로 삼았다. 최적화 뒤에도 빌드와 겹친 한 번은 대기 376.76 ms였다. ORT 한 호출 도중에는 중단하지 않으므로 1 ms는 응답 시간 보장이 아니다.
- 큐를 인코더 뒤와 매 디코더 단계 사이에서 확인한다. 단순 10 ms recv_timeout만으로는 대기 0.71 ms, 이어지는 추론 48.84 ms(대조 43.61 ms)였다. Windows 타이머 해상도를 예열 사이 대기 동안만 1 ms로 요청하고, 10 ms 마감까지 1 ms마다 recv_timeout으로 기다린다. 메시지가 오면 즉시 반환한다. 검토 실험에서 30·100 ms 간격은 첫 추론 76·109 ms, 디코더만 예열하면 89 ms였으므로 기존 10 ms, 4스텝을 유지했다. CUDA 기동 예열도 trim 뒤 첫 실행 비용을 피하기 위해 2+1회를 유지했다.
- 결과 파일은 작업 폴더 `.cache/tmp/opt1/{cpu,cuda}-{before,after}-{1,2,3}.txt`다. 메모리 행의 순서는 private WS, commit, 전용 VRAM(바이트), 스레드 수다. `coarse/`는 10 ms 단일 대기 실험이다. 비교용 빌드는 엔진 변경 직후에 만들었다. 이후 VAD 입력 임시 버퍼, 타이머, CPU 폴백의 풀 선택 등을 다듬었다. CUDA 표는 최종 대기 방식으로 재측정했다.

- 배포 exe는 fat LTO, codegen-units=1, strip=symbols 적용 후 7,281,152 → 6,704,128 B(−7.9%)다. panic=unwind와 정적 CRT를 유지했다. 배포용 경로 검사, 측정용 빌드 거부와 smoke(정상 CPU·CUDA, 오류 코드 2/3/4/5, 손상 cuDNN 5, 스트림 없이 장치 열거)가 통과했다.
- 공개 모델 두 개와 runtime 구성 파일 총 2,766,164,104 B 검증은 처음 1,626 ms, 검증 기록을 다시 읽을 때 6.18 / 5.60 / 5.10 ms였다. 이 수치는 파일 검증만 포함한다.

## 선택 근거

1. CPU 인코더의 스핀을 끄고 디코더는 최대 4스레드로 한다. CUDA는 스핀 없는 최대 4스레드 전역 풀을 쓴다. CPU는 풀을 분리해 디코더만 스핀할 수 있게 했다. CUDA 실패 후 CPU로 복귀해도 동일하다. Silero는 1스레드 세션 하나를 공유하며 각 스트림의 상태와 문맥은 독립적이다. 프레임마다 입력 데이터 복사본을 힙에 만들지 않는다.
2. CPU 후보는 별도 실험에서 5초 5회·30초 1회·trim과 1초 재예열 후 5초 1회를 구성마다 3회 반복했다. 60초를 기다리는 대신 같은 trim 동작을 바로 호출했다. 4스레드와 8스레드의 꼬리 CPU 시간은 0.44와 1.34 core-s였다. 전역 풀 8스레드는 꼬리가 0이나 첫 5초가 121.0 ms(분리 4스레드 99.4 ms)였다. CPU 예열 1회도 105.0 ms였다. 빌드 부하로 개별 측정은 80~460 ms까지 흔들려 이 표본만으로 순위를 정하지 않았다.
3. CPU arena를 끈 조합은 trim 뒤 private WS 805 MiB, 축소 조합은 811 MiB였다. arena를 끄면 30초 첫 실행 694 ms(축소 515 ms), 독립 perfbench 5초 중앙값도 134.7 ms(축소 없는 4스레드 126.8 ms)였다. CPU trim은 축소 조합에서 5초 재개 113.6 ms로 첫 추론보다 느렸고 가중치를 다시 읽는 위험이 있다. CPU 자동 trim과 arena 비활성화는 채택하지 않았다. 두 장치 모두 10초를 넘는 조각에만 인코더 RunOptions로 축소한다. CUDA 60초 정리는 유지한다.
4. 인코더·디코더·VAD 생성과 마이크 초기화를 겹친다. 설치판은 장치 판정과 PortAudio 초기화를 겹치되 초기화·사용·종료를 한 제어 스레드에 둔다. GPU 판정은 System32 nvcuda.dll 파일 ID·크기·수정 시각 및 디스플레이 장치 식별자·상태의 SHA-256으로 성공 결과만 재사용한다. 장치 제한 환경 변수가 있거나 지문을 못 얻으면 다시 탐색한다. 검증 기록에 변경이 없으면 쓰지 않는다.
5. 44.1/48 kHz 포함 모든 rate에서 변환이 끝난 프레임을 순차 처리하고 마지막 필터 꼬리까지 처리한다. FIR 계수는 녹음당 한 번 계산하고 절대 위상과 128샘플 여유를 유지해 원본을 비운다. 스트림을 정상적으로 닫은 경우에만 같은 rate의 링을 재사용한다. 디코더 cross 입력은 조각당 한 번 바인딩하고 가변 길이 출력은 매번 갱신한다.
6. 눌린 키와 예약 작업이 없으면 제어 루프는 채널에서 기다린다. Ctrl+C도 채널을 깨운다. 측정 빌드에서 외부 종료 파일을 볼 때만 별도 폴링을 허용한다. 표준 핸들이 모두 없으면 콘솔 출력 스레드를 생략한다. 오버레이는 폰트·DC·비트맵과 이전 위치를 재사용한다.
7. 설치판에서 해당 버전 GPU runtime으로 실제 붙여넣기 또는 직접 입력이 성공하고 dictation-ok가 생긴 뒤에만 더 낮은 숫자 버전의 win-x64-gpu 폴더를 정리한다. 현재·미래 버전, 같은 번호의 prerelease, 버전 외 폴더와 정션은 제외한다. CPU만 사용하면 이전 GPU 파일은 재사용을 위해 남는다.

## 정확도와 검증

- 공개 PCM 302개(앞 300문장과 61초·120초 연결 입력)에 대한 CPU, CUDA 축소본, CUDA 전체본 기록을 이전 Rust 결과와 대조했다. Python mel을 주입한 앞 300문장은 장치별 300/300, 두 장문도 토큰이 같았다. Rust mel 토큰은 CPU 281/300, CUDA 298/300이었다. CER은 Python 4.46295%, Rust CPU 4.38465%(−0.07830%p), CUDA 4.45583%(−0.00712%p)다. 최대 RMSE 1.351e−6, 최대 절대차 1.047e−4, FIR 최대차 2.34e−16 이내였다. VAD 확률 최대차 0, 구간·샘플 302/302, split 302/302였다. CUDA 두 구성은 302/302 같았다.
- 빌드가 겹친 첫 CPU 20회 중앙값은 122.52 ms로 Python 기준 103.36 ms의 118.5%였다. 이 기록은 `.cache/tmp/opt1/first-summary`에 보존했다. Windows가 실행 중인 parity.exe 교체를 거부하기도 했다. 최종 검증은 빌드와 실행을 직렬화했다. 같은 5초 입력의 연속 추론 20회 중앙값은 CPU 103.69 ms(100.3%), CUDA 축소 44.60 ms(106.4%), CUDA 전체 41.83 ms(99.8%)로 모두 110% 이내였다. 세 구성에서 각각 최종 302행 JSONL의 SHA-256이 변경 전과 일치했다. `.cache/tmp/parity/summary.json`과 `.cache/tmp/opt1/`의 summary, par-*, basic, replay, window, lib, fallback, live, panic, local, release, smoke에 기록했다.
- 기본 75개(제어 재생 13개, ID 1~75 포함), 숨긴 창 96/120/144/192 DPI 잘림 0, GDI/USER 20회 전후 17/7 → 17/7, 저분산 mel, 강제 CUDA 실패 후 같은 환경의 CPU 폴백, GitHub 목록 GET 및 release panic 복구 2개를 확인했다. 창 시험에서 레벨 갱신 중 핸들 수도 확인했다. 무음에서 첫 스텝 EOS가 가능해 취소 회귀 시험은 인코더 직후 중단을 확인한다.

- release 별도 시험 6개(엔진 2, 마이크 1, 패키지 2, 스트리밍 VAD 1), fmt, 기본 및 전체 feature clippy -D warnings가 통과했다. 8/16/44.1/48/96/192 kHz 각 120초에 대해 일괄 변환과 점진 변환 결과를 전수 비교했다. 44.1/48 kHz에서는 공개 음성으로 불규칙 콜백과 필터 꼬리를 거친 뒤 일괄 변환한 신호·VAD 확률·구간과 동일함을 확인했다.
- 실제 마이크, 키보드, 클립보드, Run, 설치기와 앱은 시험하지 않았다. 모델 재내보내기, CUDA graph, cuDNN 제거, 최적화 모델 저장, 클립보드 처리 순서 변경, 설치기 self-test 캐시는 범위에서 제외했다.

## 측정과 회귀 시험 재현

PowerShell에서 `dist/soritype/rust`를 현재 폴더로 한다. 개발 DLL 폴더, 공개 모델 및 1단계 Python 기준 파일을 미리 준비한다. 없으면 STAGE1.md의 reference 절차를 따른다. 실행 파일을 사용하는 동안 Cargo가 덮어쓰지 않도록 아래 순서를 지킨다. 실앱·입력 시험을 실행하는 전역 `--ignored`는 쓰지 않는다.

```powershell
$f=(Resolve-Path ../../..).Path
$c="$f/scripts/cargo.cmd"
$env:TEMP=$env:TMP="$f/.cache/tmp"
$env:CARGO_TARGET_DIR="$env:TEMP/soritype-target"
$env:CUDA_CACHE_DISABLE='1'
$r="$env:CARGO_TARGET_DIR/release"
$q="$env:TEMP/parity"
& $c fmt --check
& $c clippy --locked --all-targets -- -D warnings
& $c clippy --locked --all-targets --all-features -- -D warnings
& $c test --locked
& $c test --locked --test control_replay -- --nocapture --test-threads=1
& $c test --locked --features measure --test settings_win32 -- --ignored --nocapture
& $c test --locked --lib -- --ignored
& $c test --locked --release --lib -- recover_and_persist worker_recovers_after_panic
& $c test --locked --release --test mic --test engine --test packages --test stream_vad -- --ignored
$old=$env:CUDA_VISIBLE_DEVICES
try {
    $env:CUDA_VISIBLE_DEVICES='-1'
    & $c test --locked --test fallback -- --ignored
} finally { $env:CUDA_VISIBLE_DEVICES=$old }
& $c test --locked --test http_fixture live -- --ignored --nocapture
& $c build --release --locked --features measure --bin soritype
try {
    & ./tests/check-paths.ps1 -Exe "$r/soritype.exe" -Workspace $f
    throw 'accepted'
} catch { if ($_.Exception.Message -notlike '*Measurement build*') { throw } }
& ./tests/optprobe.ps1 -Build -Rounds 3
# 기존 기록 집계만 할 때
& ./tests/optprobe.ps1 -SummaryOnly
powershell -NoProfile -ExecutionPolicy Bypass -File ./build-release.ps1
if ($LASTEXITCODE) {throw 'release'}
$db=(Get-Command dumpbin.exe).Source
powershell -NoProfile -ExecutionPolicy Bypass -File ./tests/smoke.ps1 -Dumpbin $db
foreach ($label in 'cpu','cuda','full') {
    $d=if ($label -eq 'full') {'cuda'} else {$label}
    & "$r/parity.exe" $d "$f/.cache/soritype-runtime/$label" ../models $q $label
    if ($LASTEXITCODE) {throw $label}
}
& 'C:/Program Files/Git/bin/bash.exe' "$f/scripts/run.sh" "$pwd/tests/compare.py"
```

`optprobe.ps1 -Build`는 기준 커밋에서 필요한 소스만 임시 폴더에 꺼내며 현재 브랜치를 그대로 둔다. 기준 커밋 이름이 바뀌면 `-Baseline`으로 지정한다. 두 빌드에 같은 측정 코드를 쓰되 구판에서는 순차 세션 생성과 기존 sleep을 쓴다. `five1/2`는 추론 ms와 꼬리 core-s, `warm1/2`는 대기와 추론 ms, `idle1..4`·`after1..4`는 private WS·commit·VRAM MiB와 스레드 수다.

앱 전체 비교는 STAGE3.md의 격리 데스크톱 절차를 따른다. `app_compare.py` 프로토콜 2는 5초 발화마다 1.1초를 더 기다리고 on 조건에서 31초 클립과 직후 2.5초를 추가한다. 5라운드·20클립이면 종전 대비 약 22분 늘어난다. 이전 형식의 실행 폴더를 이어 쓰지 않는다. `app_table.py`는 추론 완료부터 약 1초의 CPU 시간, 해제→추론 시작, 해제→Edit p90(최근접 순위), 장문 직후 2초 메모리와 스레드 수를 표시한다. 앱의 CPU 시간은 출력 처리도 포함하며 100 ms 간격 표본으로 근사한다. 이 단계에서는 합성 표본으로 집계와 두 스크립트의 구문만 확인했다.

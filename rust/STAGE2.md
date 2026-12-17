# 2단계 검수와 콘솔 사용법

**자동 시험은 통과했다. 마이크 녹음과 콘솔 받아쓰기는 아직 시험하지 않았다.** 작업반장이 사용자 동의를 받아 수정 전 `win_e2e`에서 포커스·훅·붙여넣기 복원·비공개 형식 직접 입력·moved를 확인했다. Python 앱 실행 중 중복 실행 거절도 확인했다. 이번 수정에서는 실제 입력 시험을 다시 실행하지 않았다. 개발판 실행 파일은 `--console`을 지정해야 받아쓰기를 시작한다. 기존 Python 앱과 같은 뮤텍스를 선점한 프로세스가 있으면 안내 후 종료한다. 트레이·오버레이·설정 창·두 번째 실행으로 창 열기는 3단계다.

## 콘솔로 직접 써 보기

아래 절차는 **사용자가 직접 시험할 때만** 실행한다. 개발 환경의 `rust` 디렉터리에서 시작한다. 일반 실행과 달리 모델·런타임이 exe 옆에 없으므로 아래 경로를 명시한다.

1. 먼저 `cargo build --release --locked`가 필요하다. 아래 스크립트가 경로 치환과 정적 CRT 옵션을 적용해 빌드하고 결과를 검사한다. 빌드 성공 후 기존 Python 앱의 트레이 메뉴에서 종료한다. 설치판 바로 가기나 원래 실행 명령은 그대로 둔다. Windows 로그인 자동 실행은 바꾸지 않는다.
2. PowerShell에서 아래 빌드와 실행을 차례로 진행한다. `| Out-Host`로 실행하면 Ctrl+C 때 PowerShell이 클립보드 복원과 종료 정리가 끝나기 전에 앱을 강제 종료할 수 있다. CPU를 쓰려면 `$device`를 `'cpu'`로 바꾼다. 기존 설정을 읽고 저장하지 않는다. `--log`를 주지 않으면 전사 파일을 남기지 않는다. `--verbose`는 콘솔에 전사와 원문, 첫 콜백 지연을 표시하므로 필요한 경우에만 추가한다.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-release.ps1
if ($LASTEXITCODE) { throw 'build failed' }
# 여기서 기존 Python 앱을 종료한다.
$f = (Resolve-Path ..\..\..).Path
$app = (Resolve-Path ..).Path
$exe = "$f\.cache\tmp\soritype-target\release\soritype.exe"
$device = 'cuda'
$rt = "$f\.cache\soritype-runtime\$device"
Start-Process -NoNewWindow -Wait -FilePath $exe -ArgumentList @(
    '--console', '--device', $device,
    '--runtime', ('"' + $rt + '"'),
    '--models', ('"' + $app + '\models"'),
    '--settings', ('"' + $app + '\settings.json"'),
    '--replacements', ('"' + $app + '\replacements.txt"')
)
```

3. ‘준비됨’과 실제 EP를 확인한다. 기본 설정이라면 빈 메모장에 커서를 두고 오른쪽 Ctrl을 0.3초 넘게 누른 채 말한 뒤 놓는다. 첫 음절과 마지막 음절, 짧은 탭과 Ctrl+C가 원래대로 동작하는지 확인한다. 오른쪽 Ctrl+Win 한 번으로 켜고 다시 눌러 제출하거나 Esc로 취소한다. 저장된 단축키가 다르면 그 값을 따른다. 키를 놓는 시점에 입력 대상이 정해지며 이후 포커스를 옮기면 클립보드에 남을 수 있다. 기본 붙여넣기는 잠시 클립보드를 교체한다. 중요한 내용은 미리 따로 보관한다.
4. 출력 완료 후 콘솔에 포커스를 주고 왼쪽 Ctrl+C로 종료한다. 프로세스가 끝난 뒤 기존 Python 설치판 바로 가기 또는 사용하던 `run_dictate.cmd`로 돌아간다. 실제 설치 폴더를 덮거나 환경을 바꾸는 절차는 없다. 개발판은 `--autostart`와 실행 모드 누락을 인자 오류(2)로 안내하고 HKCU Run을 건드리지 않는다. 인자 없는 GUI 기동은 3단계에 연결한다.

## 구현

| 파일 | 역할 |
|---|---|
| Cargo.toml, Cargo.lock, src/lib.rs, src/main.rs, src/config.rs | crossbeam-channel 0.5.17, serde 1.0.230, Windows API 기능 추가. 임시 CLI와 저장 설정 분리, BOM·필드 복구, 한 칸 들여쓰기·같은 디렉터리 tmp 교체, 업데이트 필드 병합. 인자 오류 시 부모 콘솔에 붙되 유효한 리디렉션은 보존한다. |
| src/control.rs, src/win/hook.rs | 훅 스레드가 스캔별 up 이력, 반복 속도와 첫 후보, 주입 태그를 판별한다. 제어부는 단조 시각·큐·실제 키 상태의 스냅샷을 받아 전이와 효과를 반환한다. 자체 태그가 있는 주입만 무시한다. 억제 대상은 지정된 0x15와 0x19의 반복뿐이다. |
| src/audio/mod.rs, src/audio/port.rs, src/bin/devices.rs, src/dsp.rs | PortAudio 함수와 라이브러리 수명, 장치 열거·선택·복귀, 10초 SPSC 링, 모든 rate에서 매 이벤트와 최대 100 ms 간격 소비, 스트리밍 VAD와 점진 FIR·보간. StopStream 뒤 잔여 처리와 CloseStream, Terminate 후 DLL 해제를 보장한다. |
| src/console.rs, src/job.rs, src/notice.rs | 메인 스레드가 제어 루프를 실행한다. 키와 제어 명령을 하나의 채널로 받고 별도 ASR·출력 스레드에 순서대로 보낸다. GPU·AC 조건의 keep_warm, 60초 유휴 정리 및 재예열, 50개 이력과 옵션 로그를 처리한다. |
| src/output.rs, src/win/mod.rs | 사용자 입력 대기, 포커스 확인, 클립보드 형식·32 MiB 제한 및 소유 창과 원문을 확인하는 복원, Win+V·클라우드 제외, UTF-16 100단위 입력, SendInput 결과 분류. |
| tests/control_replay.rs, tests/support/mod.rs, tests/config.rs, tests/clean.rs, tests/mic.rs, tests/output_fake.rs, tests/stream_vad.rs, tests/win_e2e.rs | 아래 시험 및 격리 실행용 코드. 기존 Python 소스·모델·설정은 변경하지 않았다. |

설계에서 구체화하거나 바꾼 점은 다음과 같다.

- CLI 임시 옵션을 적용한 사본에서 **명시적으로 바꾼 필드만** 디스크 최신값에 병합한다. Python과의 호환성을 위해 비표준 NaN·Infinity도 문자열 밖에서 해당 값만 무효화한다. 0단계 문서의 구문 오류 전체 복구보다 인접 필드를 더 보존한다.
- 개발 콘솔은 별도로 콘솔 연결 대상에 포함했다. `run_with`의 명령 송신 채널로 캡처·설정·마이크 변경을 연결할 수 있다. 콘솔 자체에는 설정 편집 명령이 없다. 중복 실행 방지는 Python과 공유하는 `Local\voice_asr_dictate` 뮤텍스만 쓴다.
- 콜백은 사전 할당한 원자 슬롯과 카운터만 쓴다. 장치 자체의 overflow는 횟수만 알 수 있으며 유실 샘플 수는 링에서 확인 가능한 분량이다. 16 kHz는 완성된 512샘플 단위로 VAD를 누적하며 실패 시 전체 녹음으로 다시 계산한다. 다른 rate는 절대 샘플 위치로 필터·보간을 처리한다. 원본 버퍼는 최대 120초까지 유지하므로 높은 rate에서 RAM을 더 쓴다. 마지막 콜백까지 비웠다면 44.1/48 kHz에서 남는 필터 꼬리는 16 kHz 출력 기준 19샘플 이하다.
- 포커스 HWND를 확인할 수 없을 때는 키를 보내지 않는다. 셸에 노출된 상태 메시지와 전사 출력은 분리했다. 콘솔에서 편집기 내부의 웹 필드 이동을 같은 HWND만으로 판별할 수 없는 제한은 남는다.

- 대기 중에도 최대 0.25초마다 상태를 확인한다. Python보다 놓친 뗌을 빨리 정리하고 종료 요청에 응답하기 위한 변경이다. 녹음 중 상한은 0.1초다.
- UTF-8이 아닌 설정은 다음 저장 때 기본값에 변경 필드를 합쳐 복구한다. Rust 문자열이 표현할 수 없는 짝 없는 surrogate만 U+FFFD로 바꾼다. 올바른 쌍과 다른 필드는 유지한다.
- 기본 CUDA 모델은 gpu_int8, 폴더가 없으면 fp16 순이다. 명시한 `--model`의 CUDA 초기화나 예열 실패는 사유와 함께 종료한다. CPU로 실행하려면 `--device cpu`를 지정한다.

## 2단계 검수 반영

두 보고서의 코드 지적을 모두 반영했다. 실제 입력을 수반하는 재검증은 별도 일정으로 남겼다.

| 검수 항목 | 변경 및 검증 |
|---|---|
| opus 중요 1, 사소 1 | 같은 VK의 서로 다른 스캔이 이어지면 누락된 시각과 대상에 현재 시각·포커스를 쓴다. 한자 1D→F1과 한/영 38→F2에서 제출과 재시작을 확인했다. 보류 first는 처리 시점의 키 종류를 쓴다. 제어 1회와 ASR 작업별 panic을 잡아 오류를 알리고 스트림과 상태를 초기화한다. 가짜 장치와 작업의 panic 뒤 다음 요청이 성공했다. |
| opus 중요 2, 사소 5–8, agy 2 | 위 실행 명령과 모드 검증을 적용했다. 뮤텍스 생성 직후 오류를 읽는다. 상태와 전사 출력은 전용 스레드로 보낸다. 채널 128건을 넘기면 버리고 개수를 센다. 쓰기가 멈춘 모의 시험에서 1,000건 중 872건을 버렸다. |
| opus 사소 2–4 | 중지 오류를 알리고 남은 샘플을 제출한다. Stop 직후 Start도 계속한다. 가짜 마이크·파일로 복구와 저장 병합을 확인했다. |
| opus 사소 9 | build-release.ps1에서 작업 트리·Cargo·rustup 경로를 치환하고 PDB는 파일명만 남긴다. release smoke에서 UTF-8·UTF-16LE 경로와 정적 CRT를 검사한다. 최종 exe에서 사용자명·컴퓨터명·작업 폴더·프로필 경로 검출 0건, dumpbin /headers의 RSDS에는 soritype.pdb 파일명만 남았다. 일반 release 빌드나 release 시험이 exe를 다시 만들 수 있으므로 마지막에 스크립트로 재빌드한다. 향후 공개 저장소 URL 등과 빌드 계정명이 겹치면 문자열 검사에서 오탐할 수 있으므로 별도 빌드 계정을 사용한다. |
| opus 사소 10, agy 6 | ID 4·8은 최근 기록만, 58은 Infinity, 69·70은 저장과 녹음 상태까지 본다. deadline 직접 검사, NoUp→Auto→Normal, 훅 설정 채널, 장치 열기 실패 시 Combo, VAD 중간 실패 후 전체 재계산, 대기 중 수정키 재입력을 추가했다. |
| opus 사소 11 | 시험용 클립보드 복원은 Drop에서도 약 4초 동안 재시도한다. 작업반장의 포그라운드 잠금 해제용 F24를 유지했다. 수정본은 컴파일만 했다. |
| agy 1, 3–5 | 특수 키 20개와 미상 키 표기, 그룹 내 정렬·중복 제거, 모델 선택, VK 범위 검사, 재실행 시 STOP 초기화를 반영했다. 클립보드 형식을 다시 열거하지 않고 최소 1바이트를 할당한다. |

## 재생 검사 대응

원본 `test_dictate_logic.py` 성공 경로의 check 호출 순서로 번호를 부여했다. 잘못된 최상위 설정 3종은 각각 한 번, 잘못된 업데이트 값 7종은 원본 루프의 성공 판정 한 번으로 센다. 실패 전용 분기는 추가로 세지 않는다. **75개 고유 ID, 누락 0, 실패 0**이다. 가짜 마이크·시계, 합성 오디오, 가짜 ASR과 데스크톱을 사용한다. 개인 음성을 참조하는 Python 시험은 실행하지 않았다.

| ID | 수 | 내용 |
|---|---:|---|
| 01–09 | 9 | 긴 누름·탭, 양방향 토글, 마스킹, listen 이름, Esc, 누락된 up |
| 10–18 | 9 | 직접 지정·충돌 거절, Pause, 오른쪽 Shift+F9, 별칭, off와 기존 hold |
| 19–27 | 9 | 한/영 무해제 hold와 통과 범위, 연속 두 번, 38탭, 350 ms 후보, 이중 탭 |
| 28–36 | 9 | 고정 한자 상태에서 누락 해제, 한자+Win, noup, 실제 up과 한/영 되돌리기 |
| 37–41 | 5 | 10 Hz·4 Hz, 38탭, 120 ms 간격, 한자+Win 연속 반복 |
| 42–46 | 5 | 제어 지연 중 해제·다른 곳 재탭·이전 포커스 유지, 스캔별 up |
| 47–52 | 6 | 한자 단독 토글, Win 선해제 시 held 복원, 지연 큐에서 후보 재시작, 한/영 직접 지정 |
| 53–59 | 7 | 설정 왕복·off·키보드·필드별 오류·큰 수, 마이크 중복 이름 |
| 60–68 | 9 | 비객체 3종, mic 3종, 업데이트 필드와 NaN |
| 69–75 | 7 | 마이크 선택 즉시 적용·녹음 중 지연, probe 실패 및 연속 open 실패 복귀 |

## 실행 결과

- `cargo test --locked` 기본 시험 45개 통과. 별도 시험 6개도 통과했다. 실제 Windows 상호작용 시험 1개는 컴파일만 했다. fmt와 전체 대상 clippy 경고 0건. 정적 CRT를 끈 빌드 검사는 의도대로 실패했다.
- 추가 제어 시험은 299/300/301 ms, 120초 hold·토글, 유휴 trim, capture 10초, 큐에 대기 중인 해제, 메뉴 키와 한/영, 단축키 취소를 확인한다. 설정 동시 저장과 잠긴 파일, CLI 비영속도 통과했다.
- 가짜 콜백과 장치에서 0개 목록, 첫 콜백 타임스탬프, overflow 이후 계속 녹음, 짧은 경계 및 8/16/44.1/48/96/192 kHz 각 120초 점진 결과와 일괄 결과의 **모든 f32 샘플 일치**를 확인했다. 장치 열거는 입력 19개였다. 마이크는 열지 않았다.
- 공개 FLEURS 앞 10개와 61·120초에서 불규칙한 블록으로 Recording → Job을 통과시켜 전체 VAD와 동일한 확률·잘린 오디오를 확인했다. 가짜 출력 시험 7개에서 붙여넣기 복원, 중간 복사, 비공개 형식, held/moved/blocked/lost, UTF-16 배치·LF와 이력·출력 형식을 확인했다.
- 검수 전 2단계에서 실행한 1단계 reference·parity·compare 결과를 유지한다. Python mel은 CPU·CUDA 300/300, Rust mel은 281/300·298/300, CER 차이는 −0.07830·−0.00712%p다. 5초 20회 중앙값은 CPU Python 103.356 / Rust 96.404 ms, CUDA Python 41.919 / Rust 38.599 ms였다. 축소·전체 CUDA 302/302, 독립 VAD 확률 최대차 0, 구간·split 302/302, FIR 최대차 2.34e−16이다. 별도 저분산 잡음 진단의 한계는 [1단계 기록](STAGE1.md)과 같다. 메모리 비교표는 기존 [엔진 비교](MEMORY.md)를 유지한다.
- CPU·CUDA self-test 0, 오류 코드 2·3·4·5, GPU 숨김 시 자동 전환, 정적 CRT, 가짜 DLL 및 부분 리디렉션 확인. 기록은 `<작업 폴더>\.cache\tmp\parity` 아래 review2-replay.log, review2-tests.log, review2-smoke.log, summary.json과 reference·parity 로그다.

## 검수 명령

PowerShell의 `rust` 디렉터리에서 시작한다. 기존 1단계 개발 runtime과 공개 음성 fixture가 필요하다. 처음부터 만들려면 [1단계 검수 재현](STAGE1.md)의 runtime → reference → parity → compare 순서를 따른다. 실행 중인 parity.exe는 Windows에서 교체할 수 없으므로 완료 후 다른 release 빌드를 시작한다.

```powershell
$f = (Resolve-Path ..\..\..).Path
$env:TEMP = $env:TMP = "$f\.cache\tmp"
$env:CARGO_TARGET_DIR = "$env:TEMP\soritype-target"
$env:CUDA_CACHE_DISABLE = '1'
$env:PYTHONDONTWRITEBYTECODE = '1'
$c = "$f\scripts\cargo.cmd"
$q = "$env:TEMP\parity"
& $c test --locked | Tee-Object "$q/review2-tests.log"
& $c test --locked --test control_replay -- --nocapture --test-threads=1 | Tee-Object "$q/review2-replay.log"
$ids = [regex]::Matches((Get-Content "$q/review2-replay.log" -Raw),'ID (\d+)') | ForEach-Object { [int]$_.Groups[1].Value }
if ($ids.Count -ne 75 -or (Compare-Object (1..75) $ids)) { throw 'ID coverage' }
& $c test --locked --release --test mic --test engine --test stream_vad -- --ignored
& $c test --locked --lib -- --ignored
$old = $env:CUDA_VISIBLE_DEVICES
try {
    $env:CUDA_VISIBLE_DEVICES = '-1'
    & $c test --locked --test fallback -- --ignored
} finally { $env:CUDA_VISIBLE_DEVICES = $old }
& $c clippy --locked --all-targets -- -D warnings
& $c fmt --check
& $c test --locked --test win_e2e --no-run
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-release.ps1
if ($LASTEXITCODE) { throw 'build failed' }
& "$env:CARGO_TARGET_DIR\release\soritype.exe" --help | Out-String
# Visual Studio x64 개발 셸에서 dumpbin이 PATH에 있을 때
$db = (Get-Command dumpbin.exe).Source
powershell -NoProfile -ExecutionPolicy Bypass -File tests/smoke.ps1 -Dumpbin $db | Tee-Object "$q/review2-smoke.log"
```

## 실제 입력 시험은 사용자와 시간을 정한 뒤에만 실행

`tests/win_e2e.rs`는 무시 속성과 별도 환경 변수로 보호한다. Python·Rust 받아쓰기를 모두 종료한 **격리된 대화형 Windows 데스크톱**에서, 중요한 클립보드 내용은 따로 보관하고 실행 중 키 입력·포커스 변경·복사를 하지 않는다. 기존 클립보드의 지원 가능한 형식만 저장하고 복원할 수 없으면 교체 전에 중단한다. 실행 중 복사한 내용은 최종 복원으로 사라질 수 있고 강제 종료·잠금 시 복원이 실패할 수 있다.

탐색기의 OLE 파일 복사처럼 안전하게 저장할 수 없는 형식이면 그대로 중단한다. 시험 창에 Edit 두 개를 만들고 F24로 포그라운드 잠금을 해제한 뒤 전역 저수준 훅을 건다. 자체 F24와 외부 주입을 모사한 F23 down/up, Ctrl+V 및 공개 FLEURS 5초 클립에서 CPU로 얻은 UTF-16 텍스트를 보낸다. sentinel 복원, 비공개 형식에서 타이핑, 직접 타이핑, 두 번째 Edit로 이동 시 클립보드 대체를 확인한다. 끝에 원래 클립보드 복원을 시도한다. 마이크를 열지 않는다.

```powershell
$env:SORITYPE_INTERACTIVE = 'YES'
try { & $c test --locked --test win_e2e -- --ignored --nocapture }
finally { Remove-Item Env:SORITYPE_INTERACTIVE -ErrorAction SilentlyContinue }
```

실제 103/106키의 한/영·한자, USB 마이크 교체·첫 샘플 지연·무장치 PC 기동, 권한이 다른 대상의 UIPI 차단, 실제 Win+V 기록 제외, Windows 로그인 시작과 CPU 노트북 검증은 사용자 도움 또는 별도 환경이 필요하다. 이번 수정 중 콘솔 모드와 실제 Windows 입력 시험, 레지스트리 변경을 실행하지 않았다.

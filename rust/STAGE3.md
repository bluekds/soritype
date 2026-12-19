# 3단계 검수와 앱 실행

인자 없이 실행하면 메인 스레드가 트레이·오버레이·설정 창과 메시지 루프를 맡는다. 개발용 `--console`은 남겨 둔다. 2단계의 인자 없는 실행 거절과 자동 실행 거절은 이 단계에서 해제했다. 앱 비교용 빌드와 일반 배포 빌드를 구분한다.

## 구현과 결정

- `src/ui/mod.rs`와 `instance.rs`에서 숨은 소유 창, FIFO와 PostMessageW, RegisterWaitForSingleObject, 대기 해제와 종료를 관리한다. Python과 같은 `Local\voice_asr_dictate`를 먼저 확보한다. 두 번째 실행은 `Local\soritype_show_settings`에 신호를 보내고 끝난다. 초기화 중 요청도 보류했다가 처리한다. 모델 예열·훅·제어·트레이가 준비되면 수동 초기화 이벤트 `Local\soritype_ready`를 설정하고 종료 시 해제한다. 시작 오류는 메시지 상자로 알린다.
- `model.rs`가 선택값, 명령, 600 ms 동기화 유예, 캡처 상태와 표시 우선순위를 맡는다. `view.rs`는 네이티브 탭·버튼·콤보, 맑은 고딕, 줄바꿈과 높이 실측, 세로 스크롤, 키보드 탐색과 250 ms 동기화를 담당한다. 열 때의 400 ms 최상단 타이머는 한 번만 실행한다. `build.rs`와 `app.manifest`에서 Common Controls v6와 PerMonitorV2를 적용한다.
- 첫 실행은 준비 안내와 트레이만 표시한다. 설정 파일은 사용자가 처음 바꿀 때 만든다. 수동 설치에서 실행을 선택한 경우에만 `--show-settings`로 설정을 연다. 로그인 및 `/relaunch=1`에서는 생략한다.
- `tray.rs`가 기존 세 PNG를 include_bytes!로 내장해 HICON으로 읽는다. 상태·단축키·버전 변화에만 갱신하며 TaskbarCreated 때 다시 등록한다. `overlay.rs`가 별도 비활성 레이어 창에 메모리 DC와 비트맵으로 그린다. 녹음과 대기 작업 수를 분리한다. 외관 변경은 비교 후로 미뤘다.
- `startup.rs`는 현재 실행 파일과 경로가 일치하는 Run 값만 체크·삭제한다. Python 등 다른 대상은 켤 때도 덮어쓰지 않는다. 가짜 레지스트리로 공백 경로, 대소문자, 다른 대상, 쓰기 실패를 시험했다. 업데이트 알림 선택은 저장하되 확인·다운로드와 실제 버전 알림은 4단계다.
- `console.rs`의 제어 루프를 개발 콘솔과 GUI가 공유한다. UI 모드에서는 메인 스레드가 뮤텍스를 소유한다. `notice.rs`를 통해 장치·상태·오류·설정 변경을, `job.rs`에서 작업 결과를 UI로 전달한다. `control.rs`는 업데이트 알림 설정과 측정 전용 trim 간격을 추가했다. `output.rs`는 변경하지 않았다.
- 장치 선택은 `--device`를 바꿔 다시 시작한다. 녹음이 끝나고 ASR·출력 스레드가 대기 중인 작업과 클립보드 복원을 마친 뒤 훅과 기존 뮤텍스를 놓는다. 새 프로세스 초기화·예열 중에는 단축키가 잠시 동작하지 않는다. settings.json 형식 유지를 위해 장치 선택은 재시작한 세션에 적용한다. 다음 수동 기동은 원래 CLI 또는 자동 선택이다. GPU 전환 시험은 CPU와 CUDA DLL이 모두 있는 runtime을 사용한다. GPU 설치·다운로드는 4단계다.

## 검수 반영 내역

| 검수 | 처리 |
|---|---|
| opus 중요 1, agy 중요 2 | 트레이 등록·수정 실패 시 모달 경고와 종료를 없앴다. 1초 이내 연속 재시도는 건너뛰고 1.5초 타이머 또는 TaskbarCreated로 복구한다. 첫 등록 성공 뒤에만 준비 신호를 준다. |
| opus 중요 2, 사소 4 | 다른 작업이 대기해도 클립보드·실패 안내와 실제 오류 앞 26자를 표시한다. 시간이 지나면 대기 표시로 복귀한다. 새로 녹음 중이면 녹음 표시를 유지한다. |
| opus 중요 3, agy 중요 1 | 두 번째 실행이 실제 설정 이벤트를 보내기 전에 AllowSetForegroundWindow를 호출한다. |
| opus 중요 4, 사소 11·13, agy 사소 1 | 첫 창과 오버레이는 주 모니터의 유효 DPI를 사용한다. WM_DPICHANGED에서 같은 HWND의 폰트, 배치, 스크롤 범위를 바꾸고 키보드 탐색 시 포커스가 보이도록 스크롤한다. |
| opus 중요 5·6, 사소 15·16, agy 사소 5 | 직접 시작한 앱과 표본 수집기 정리, 원래 앱 복귀, 표식과 stderr 분리, 시도별 실패·중간 기록·재개, 드라이버 및 ORT 버전, 짝이 맞는 회차별 판정, 측정용 exe 배포 차단을 추가했다. 창 수를 열거하고 타이머와 네 탭의 탐색 순서를 검사했다. |
| agy 중요 5 | 첫 실행과 설치기 동작을 분리하고 DESIGN에 반영했다. |
| opus 사소 1·2·8, agy 중요 4 | Esc는 지정 취소에만 쓰고 Enter와 충돌하지 않도록 트레이 ID를 분리했다. 툴팁과 거부 안내를 복원했다. 뗌 없는 한자 다음 A를 눌러도 충돌한 그룹 이름을 표시하는 재생 시험을 추가했다. |
| opus 사소 3·5·7·14, agy 중요 3·사소 4 | 오른쪽 회색 트랙과 초록 레벨, 점·배경·글자·폭·높이·시간 서식, 빠진 설명 세 문장과 기존 icon.ico를 적용했다. 사전·Run 오류는 비차단으로 알리고 다른 앱의 Run 값을 구별한다. 설치 여부는 InstallLocation과 현재 폴더의 볼륨·파일 ID로 판별한다. |
| opus 사소 9, agy 사소 3 | 직접 지정한 모델은 임의 경로의 호환성을 보장할 수 없어 모든 `--model` 세션에서 장치 변경을 거절하고 이유를 알린다. 일반 전환에서 새 앱이 준비 전에 모델 열기에 실패하면 이전 장치로 한 번 다시 실행한다. 종료 요청이 오면 예약을 취소한다. |
| opus 사소 10·12, agy 사소 2 | 체크·라디오도 600 ms 유예를 두며 Tab은 선택된 라디오만 지난다. 업데이트 문구·버튼 활성화 조건을 모델로 옮겨 창이 열린 동안 반영한다. 실제 통신은 4단계다. |
| opus 사소 6, agy 사소 4 중 꾸미기 | 결정에 따라 라벨 글자 크기, 회색 설명, 구분선·테두리·정렬은 실측 뒤로 미뤘다. 반려한 지적은 없다. |

## 자동 시험

| 항목 | 결과 |
|---|---|
| 기본 시험 | 51개 통과. 제어 재생 13개, 고유 ID 75/75 포함 |
| 별도 시험 | engine 2, mic 1, stream_vad 1, lib 1, fallback 1 통과 |
| 설정·표시 모델 | settings_model에서 프리셋·직접 지정, 연결 안 됨, 체크와 라디오, 변경 명령과 역동기화, 트레이·표시 경쟁, 가짜 Run을 확인 |
| 네 배율 | 96/120/144/192 DPI 각각 기본 문구·탭·콤보·버튼 잘림 0, Tab 순서와 오른쪽 방향키 확인 |
| 수명 | 설정 창과 동기화 타이머 열림 1, 닫힘 0. 예열 뒤 150%에서 창과 오버레이를 20회 생성·해제한 결과 GDI 17→17, USER 7→7 |
| 시험용 IPC·트레이 | PID별 뮤텍스 중복 거절, 설정 이벤트 콜백 메시지와 ready 신호, 고유 트레이 ID 등록·세 상태·재등록·삭제 확인 |
| 배포 | fmt, 전체 대상 clippy, 측정용 feature 빌드, build-release, 정적 CRT·경로 검사, CPU·CUDA self-test와 오류 코드 smoke |

`<작업 폴더>\.cache\review\rust-ui-r3\settings-{96,120,144,192}-{0,1,2,3}.bmp`와 `overlay.bmp`에 WM_PRINT 결과를 남긴다. 같은 폴더의 `overlay-comparison.png`는 왼쪽에 숨긴 Python Tk 원본의 Canvas 좌표·색·문구를 125%로 다시 그린 그림, 오른쪽에 Rust WM_PRINT를 놓았다. 왼쪽의 글꼴 래스터화는 Tk 화면과 다를 수 있다. 0부터 단축키, 받아쓴 글, 마이크·시작, 업데이트 순서다. 설정 창은 화면 밖에서 NOACTIVATE로 인쇄하고 오버레이는 숨겼다. 배율 시험은 좌표·폰트에 DPI를 주입한다. 실제 Windows 배율 변경과 모니터 이동, 임의 길이의 외부 장치명, 뒤 창 클릭·포커스 유지는 대화형 확인이 남았다. 실제 훅·입력·마이크·Run 변경과 전체 앱 비교는 이번 자동 시험에 포함하지 않았다.

### 다시 실행

PowerShell에서 `dist\soritype\rust`로 이동한다. 기존 개발 runtime·공개 FLEURS fixture 및 x64 dumpbin을 사용한다. 처음 준비할 때는 [1단계](STAGE1.md)를 따른다. `--ignored`를 전체 대상에 사용하지 않는다.

```powershell
$f = (Resolve-Path ..\..\..).Path
$c = "$f\scripts\cargo.cmd"
$env:TEMP = $env:TMP = "$f\.cache\tmp"
$env:CARGO_TARGET_DIR = "$env:TEMP\soritype-target"
$env:CUDA_CACHE_DISABLE = '1'
$env:PYTHONDONTWRITEBYTECODE = '1'
$q = "$env:TEMP\parity"
& $c fmt --check
& $c clippy --locked --all-targets -- -D warnings
& $c clippy --locked --all-features --all-targets -- -D warnings
& $c test --locked | Tee-Object "$q/review3-tests.log"
& $c test --locked --test control_replay -- --nocapture --test-threads=1 | Tee-Object "$q/review3-replay.log"
& $c test --locked --features measure --test settings_win32 -- --ignored --nocapture | Tee-Object "$q/review3-window.log"
& $c test --locked --release --test mic --test engine --test stream_vad -- --ignored
& $c test --locked --lib -- --ignored
$old = $env:CUDA_VISIBLE_DEVICES
try {
    $env:CUDA_VISIBLE_DEVICES = '-1'
    & $c test --locked --test fallback -- --ignored
} finally { $env:CUDA_VISIBLE_DEVICES = $old }
powershell -NoProfile -ExecutionPolicy Bypass -File .\build-release.ps1
if ($LASTEXITCODE) { throw 'build failed' }
$db = (Get-Command dumpbin.exe).Source
powershell -NoProfile -ExecutionPolicy Bypass -File tests/smoke.ps1 -Dumpbin $db | Tee-Object "$q/review3-smoke.log"
```

## 실제 앱 시험은 사용자 동의 후 격리된 대화형 데스크톱에서만

1. **Python 앱을 켠 채로 스크립트를 시작한다.** `tests/app_session.ps1`이 같은 세션의 원래 실행 명령을 메모리에 보관한다. 작업 폴더나 앱 폴더에 `run_dictate.cmd`가 있으면 우선 사용한다. 별도 위치라면 `$env:SORITYPE_RESUME`에 해당 cmd 절대 경로를 지정한다. 스크립트 안내가 나오면 Python 앱을 트레이에서 종료하고 Enter를 누른다. 원래 바로 가기를 보존하고 중요한 클립보드 내용은 따로 보관한다. 아래 시험은 실제 뮤텍스, 트레이, 전역 키 훅을 쓴다. 단축키를 누르면 실제 마이크를 열고 인식 결과를 현재 포커스에 넣는다. 예상 5~10분이다.
2. 위 배포 빌드를 마친 뒤 실행한다. 스크립트는 새 임시 설정과 사전을 사용하고 준비 신호를 최대 90초 기다린다. 기본 시험에서는 로그인 자동 실행을 변경하지 않는다. 별도 깨끗한 VM에서만 `-TestRunValue`로 실제 Run 켜기·끄기를 시험한다. 기존 값이 있으면 중단한다.

```powershell
$env:SORITYPE_INTERACTIVE = 'YES'
try {
    powershell -NoProfile -ExecutionPolicy Bypass -File tests/app_e2e.ps1 -Device cuda
} finally { Remove-Item Env:SORITYPE_INTERACTIVE -ErrorAction SilentlyContinue }
```

3. 준비 오버레이만 표시되고 설정 창과 파일은 생성되지 않았는지 본 뒤 Enter를 누른다. 두 번째 실행 뒤 설정 창 하나가 앞으로 오는지 본다. 직접 지정 중 Esc로 창이 닫히지 않는지, 글자 입력을 선택하고 다시 열어 Tab으로 지나도 값이 유지되는지 본다. 트레이 좌클릭·우클릭·바깥 클릭, 사전, 네 탭과 캡처, 모니터 이동·배율 변경, 빈 메모장에 오른쪽 Ctrl 길게 누르기와 Ctrl+Win 토글, 오버레이 뒤 클릭과 포커스 유지, 103/106키 한/영·한자, 마이크 전환, Win+V 제외를 확인한다. 트레이에서 종료하고 Enter를 누른다. 성공·오류·시간 초과 시 스크립트가 직접 띄운 PID만 정리한 뒤 Python 앱을 다시 시작한다. 다른 앱이 이미 뮤텍스를 차지하면 중복 실행하지 않는다. 터미널 강제 종료나 전원 차단 시에는 원래 바로 가기로 수동 복귀한다. 자동 키 주입 시험은 [2단계](STAGE2.md)의 win_e2e 절차를 다른 앱이 꺼진 상태에서 따로 실행한다.
4. 재시작 시험은 스크립트가 원래 PID를 기다리므로 별도 수행한다. 복귀한 Python 앱을 직접 종료한다. 같은 CLI에서 CUDA runtime을 사용해 녹음 중 CPU를 선택한다. 글 입력과 클립보드 복원이 끝난 뒤 PID가 바뀌고 CPU로 준비되는지 확인한 후 GPU로 돌아간다. 개발 앱을 트레이로 종료하고 원래 Python 바로 가기 또는 run_dictate.cmd로 복귀한다. 인자 없는 직접 실행은 exe 옆에 runtime과 models가 갖춰진 패키지에서 한다.

장치 전환용 별도 실행 예시는 다음과 같다. 실제 개발 exe는 모델과 runtime이 옆에 없으므로 이 예시에서는 Windows 로그인 자동 실행을 켜지 않는다. 설치판에서 바로 실행할 때는 별도 경로 옵션이 필요 없다.

```powershell
$app = (Resolve-Path ..).Path
$dir = "$env:TEMP\app-switch"
New-Item -ItemType Directory -Force $dir | Out-Null
Start-Process -FilePath "$env:CARGO_TARGET_DIR\release\soritype.exe" -ArgumentList @(
    '--device','cuda','--runtime',('"'+$f+'\.cache\soritype-runtime\cuda"'),
    '--models',('"'+$app+'\models"'),'--settings',('"'+$dir+'\settings.json"'),
    '--replacements',('"'+$dir+'\replacements.txt"')
)
```

## 앱 비교 절차

실측값은 아직 없다. 전원 연결, 동일 드라이버·ORT·공개 모델, 스레드 8개, 빈 사전, 붙여넣기, 같은 공개 FLEURS 0.pcm 앞 5초를 사용한다. Python은 원본을 변경하지 않고 별도 프로세스의 Mic만 대체하고 업데이트를 끈다. Rust의 `--fake-mic`은 measure feature에서만 허용한다. 두 프로그램 모두 10 ms 단위로 경과 시간만큼 샘플을 공급하고 정지 때 남은 PCM을 처리한다. 첫 샘플 지연은 가짜 입력 준비 시간이며 실제 하드웨어 지연과 구분한다.

1. 사용자가 자리를 비울 시간을 정한다. 위와 같이 Python 앱을 켜 둔 채 시작하고 안내가 나오면 트레이에서 종료한다. 별도 Windows 데스크톱에 다른 입력 프로그램을 두지 않는다. 중요한 클립보드는 따로 보관한다. 앱 두 개에 각각 실제 훅을 걸며 F24, F23 down/up, Ctrl+V를 사용한다. 시험용 Edit가 끝날 때까지 키·마우스·포커스·클립보드를 조작하지 않는다. 저장할 수 없는 클립보드라면 시작 전에 중단한다.
2. 짧은 검증은 아래 명령으로 약 7~9분이다. 정식 측정은 `--short --rounds 1 --clips 1` 세 옵션을 모두 빼고 실행한다. 약 110~125분을 예상한다. 사용자와 시간을 정해 실행하며 PCM 재생 중 방 소리는 녹음하지 않는다.

```powershell
$bash = (Get-Command bash.exe).Source  # Git Bash 경로를 사용한다
$tests = "$pwd\tests"
& $c build --locked --release --features measure --bin soritype
if ($LASTEXITCODE) { throw 'probe build failed' }
$env:SORITYPE_INTERACTIVE = 'YES'
try {
    & $bash "$f/scripts/run.sh" "$tests/app_compare.py" --interactive --short --rounds 1 --clips 1
    if ($LASTEXITCODE) { throw 'measurement failed' }
    $run = Get-ChildItem "$env:TEMP\app-compare" -Directory | Sort-Object Name -Descending | Select-Object -First 1
    & $bash "$f/scripts/run.sh" "$tests/app_table.py" $run.FullName
} finally {
    Remove-Item Env:SORITYPE_INTERACTIVE -ErrorAction SilentlyContinue
    powershell -NoProfile -ExecutionPolicy Bypass -File .\build-release.ps1
}
```

3. `app_compare.py`는 CPU와 CUDA에서 Python과 Rust를 번갈아 각 5회, 발화 20회씩 실행한다. GPU는 keep_warm을 끈 대조군도 실행한다. 기본군은 3.2/7.5/12.1/5.4/9.8초, idle 60초, 6.3/12.1초를 추가한다. 5초를 넘는 입력은 같은 공개 클립을 반복한다. CPU는 실제 trim이 없으므로 같은 시간대 대조 구간이다. 단축 모드는 idle 5초, 정리 직전 4초를 쓴다.
4. `app_sample.ps1`이 대상 PID의 100 ms 표본을 기록한다. QPC 기준 준비·첫 샘플·추론·해제→전송·Edit 반영, warm 주기와 소요, 대기 CPU·private WS·WS·commit·VRAM, peak WS, 녹음과 추론·출력 구간 최대값을 구분한다. 시작 직후와 정리 전후의 약 10초 구간을 쓴다. 짧은 추론 순간의 최대값은 표본 사이에서 빠질 수 있다. VRAM 카운터가 없으면 미측정이다.
5. `.cache\tmp\app-compare\<시각>`의 trial.json, samples.json과 comparison.md를 검토한다. 설치 크기는 같은 모델과 의존성을 갖춘 비교용 두 패키지를 `<임시 폴더>\python`, `<임시 폴더>\rust`에 마련한 뒤 표 생성 명령에 `--packages <임시 폴더>`를 추가한다. 파일별 AllocationSize와 파일 ID로 하드 링크 중복을 제외한다. 같은 임시 폴더 최상위의 설치·업데이트 exe 크기도 표에 넣는다. 개발 저장소 전체를 입력하지 않는다. 최종 설치 파일과 Python 유지 비용은 4단계에 다시 잰다.
6. stdout 표식과 stderr.log를 분리한다. 발화 직후 partial.json, 표본마다 samples.jsonl을 갱신한다. 표식 누락·시간 초과는 해당 시도만 failed.json에 남긴다. 중단 뒤에는 같은 옵션에 `--resume <기존 측정 폴더 절대 경로>`를 덧붙인다. 정상 trial.json은 재사용하고 실패 폴더는 따로 보존한다. 표는 양쪽이 완료된 같은 회차만 집계하고 단축 또는 5쌍 미만은 판정을 보류한다. 비교 스크립트는 Python 앱을 자동 복귀시킨다. 두 대화형 스크립트의 구문만 검사했고 표 생성기는 합성 기록으로 검증했다.
7. 장치별 준비·추론·해제→입력·trim 후 private WS의 중앙값 비율 110% 이내, 대기 CPU 차이 +0.5%p 이내와 GPU trim 감소, warm 지연 비악화를 본다. 실패하면 기록한 프로세스만 종료됐는지 확인하고 남은 개발 앱은 트레이에서 종료한다. 측정용 빌드가 일반 exe를 대체하므로 위 finally의 배포 재빌드를 확인한다. 원래 Python 앱의 복귀를 확인한다.

## 앱 비교 기록 (2026-12-19)

1.5.0 Python(903fa05 고정 사본)과 1.6.0 Rust(b6e18bb, measure 빌드)를 위 절차의 정식 측정으로 비교했다. RTX 4090 + i7-13700KF, ORT 1.32, 공개 모델, 전원 연결, 각 장치·모드 짝 5회, 발화 20회씩.

- 첫 실행 30회 중 27회 성공. 실패 3회(CUDA keep_warm 켬, Python 1·Rust 2)는 모두 키를 뗀 뒤 10초 안에 Edit 에 글자가 들어오지 않은 시간 초과였다. `--resume` 으로 다시 측정해 30/30을 채웠고 재현되지 않았다. 원인은 확인하지 못했다. 이후 같은 실패 때 전경 창·포커스·늦은 result 표식을 `diag.json` 에 남기도록 `app_compare.py` 를 고쳤다.
- 모든 판정 항목이 통과했다.

| 중앙값 | Python | Rust |
|---|---:|---:|
| CPU 해제→Edit (p90) | 94.6 ms (103.1) | 88.1 ms (95.2) |
| CUDA keep_warm 켬 해제→Edit (p90) | 69.4 ms (88.8) | 52.1 ms (61.1) |
| CUDA keep_warm 끔 해제→Edit (p90) | 142.9 ms (149.0) | 129.9 ms (133.8) |
| 준비 CPU / CUDA | 1935 / 2379 ms | 1406 / 1828 ms |
| CPU 추론 / CUDA 추론(켬) | 85.5 / 48.9 ms | 81.4 / 44.0 ms |
| 스레드 CPU / CUDA | 47 / 56 | 17 / 20 |
| CPU 준비 후 commit / 녹음 최대 commit | 1749 / 2275 MiB | 1019 / 1027 MiB |
| CUDA 준비 후 commit / GPU | 3128 / 1024 MiB | 2156 / 1032 MiB |
| CPU 추론 후 1초 core-s | 2.30 | 0.26 |

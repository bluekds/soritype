# 4b-1 설치기·빌드 검증

## 결과

Inno Setup 6.7.4, x64 Windows, 앱 패키지 1.6.0-alpha.1 기준이다. 이번 작업은 컴파일과 정적 검사, 분리한 기능 시험까지 진행했다. **설치기·제거기와 실제 앱은 실행하지 않았다.** 현재 출력은 미리보기용이다. Python 1.5.0의 자동 업데이트 목록에 노출할 때는 Cargo 버전을 정식 세 자리 숫자로 올리고 다시 빌드해야 한다. 미리보기 파일의 이름만 바꾸면 안 된다.

작업 폴더의 `.cache/tmp/fix4b/a`와 `b`에 같은 도구·입력·Cargo 캐시로 build.ps1을 두 번 실행했다. 아래 세 파일 모두 두 번의 크기와 SHA-256이 같았다. 다른 PC에서의 클린 빌드는 미검증이다.

| 파일 | 바이트 | SHA-256 | 내장 파일 |
|---|---:|---|---:|
| soritype-setup-1.6.0-alpha.1.exe | 12,487,076 | `94021F625C2CBE957DAA4A6D19375EE1DAFEFC0C71082241605FBED718703278` | 27 |
| soritype-update-1.6.0-alpha.1.exe | 12,485,972 | `6FC5EBA746287C8B8811EA6FBA2A72D517D54CAAB5E72DF54A90AB57006F0BB4` | 25 |
| soritype-portable-1.6.0-alpha.1.zip | 12,735,405 | `C078880F5BF0B881ABB9E5D48BC856F951285AF0FA8601D36BD7F3FF81894875` | 24 |

- 공통 24개(35,218,120 B)는 exe, ORT 코어와 shared, VC DLL 4개, PortAudio, manifest, 설치 지원 파일 3개, 고지 9개, Silero와 모델 고지 2개다. 업데이트에는 설치 표식 `soritype.install`이 추가되고 신규 설치에는 기본 사전과 루트 setup.cmd도 들어간다. portable에는 설치 표식이 없다. ASR 가중치·Python·GPU DLL·측정용 바이너리는 세 파일 모두에 넣지 않았다.
- `installer/check-packages.py`는 Inno 6.7 헤더의 CRC를 확인하고 LZMA 메타데이터를 풀어 목적지 문자열, 파일 수, 원본 크기와 SHA-256 레코드를 비교한다. 실행 파일의 실제 추출 동작은 따로 시험해야 한다. ZIP은 항목별 내용을 직접 읽어 대조했다. `payload.json`, `setup-list.txt`, `update-list.txt`, `*-build.log`는 검수용이므로 배포하지 않는다.
- `-Version 0.0.0` 거부, Rust `-UpdateOnly` 별도 컴파일과 목록 검사, Python `-Python -UpdateOnly` 빌드(1.5.0, 4,045,963 B)도 통과했다. 업데이트 상한은 67,108,864 B다. Python 전체판 빌드는 이번에 실행하지 않았다.
- Rust 기본 77개, 재생 ID 75개, 기존 별도 6개와 manifest·기동 비용, GitHub 목록 GET 통과. 숨김 창 96/120/144/192 DPI 잘림 0, 타이머·창 1→0, GDI/USER 17/7→17/7. fmt, clippy 전체 기능, release 경로 검사, CPU·CUDA smoke 통과. 기록은 `.cache/tmp/fix4b/`에 있다.
- `installer/test-logic.ps1`은 가짜 경로(한글·공백·대괄호), 타 설치·인자 구별, 링크·Run 소유 판정과 옵션 변환(PowerShell), 실제 임시 GPU 하드 링크·교체·복구, 읽기 전용 파일·잠금 해제 후 재시도, 합성 모델 폴더와 ZIP, 두 번째 배치 실패 및 필수 파일 누락 시 보존을 확인했다. 실제 COM·레지스트리와 Pascal 코드를 실행한 시험은 아니다.
- GPU 단독 업데이트 경로는 별도 임시 폴더에서 4a의 공개 v1과 개발 DLL·라이선스 파일로 확인했다. 기존 라이브러리가 없으면 `--runtime-only reuse`가 종료 13과 `consent_required`를 반환했다. 임시 이전 버전 아래에 검증된 멤버를 연결하자 다운로드 없이 자식 CUDA 자체 시험 및 새 runtime 게시가 종료 0으로 완료됐다.

## 검수 반영과 복구 범위

- **opus I1, M5~7, M14 / agy 중요 1·3**. 설치 표식이 남은 등록 경로라면 exe가 격리된 상태에서도 업데이트한다. 경로까지 사라졌으면 전체 setup으로 빈 폴더에서 시작한다. 다른 파일이 든 미확인 폴더는 거부한다. CPU 자체 시험과 앱 ready 대기에는 각각 120초를 준다. [Files] 시작부터 기존 설치 전체에 대해 빌드 때 생성한 대상 목록으로 복구한다. 기존 파일은 백업에서 되돌리고 원래 없던 파일은 지운다. 표식·Silero·고지·지원 스크립트·시험 기록도 포함한다. 변경한 링크만 원본 바이트로 되돌리고 Run 값과 부재도 복구한다. 복구 오류는 기록하고 혼합된 앱을 실행하지 않는다. 신규 설치의 첫 실행 실패는 설치 완료와 앱 시작 실패를 나눠 안내한다. 강제 전원 차단과 Inno 자체 제거 등록 이력까지 되감는 기능은 없다.
- **opus I2 / agy 중요 2**. 다운로드 직전과 [Files] 진입 전에 tmp와 app 볼륨의 여유 공간을 검사한다. 기존 설치분은 이미 가용량에서 빠져 있다. 각 위치 기본 96 MiB에 새 모델이면 임시 1,280 MiB(압축·해제), 최종 640 MiB를 더한다. GPU면 추가로 임시 2,432 MiB(wheel·DLL), 최종 1,408 MiB(복사 대체 포함)를 잡는다. 같은 볼륨은 합산하고 두 번째 검사 때 이미 점유한 임시 다운로드분은 다시 더하지 않는다. 링크를 쓸 수 있는 시스템에서는 보수적인 상한이다. Rust도 모델·wheel을 받기 전에 잔여량을 검사하고 부족하면 9로 끝난다.
- **opus I3 / agy 사소 3**. 이전 runtime이 없어도 재사용 후보 탐색을 계속한다. GPU 폴더를 같은 볼륨에서 파일별 하드 링크로 구성하고 실패하면 복사한다. 같은 버전 재설치 백업은 게시 실패 때 되돌린다. 다른 구버전은 새 관리형 GPU로 실제 글을 입력한 뒤에만 저우선 스레드의 단일 prune 함수로 정리한다.
- **opus I4, M8·9·13 / agy 중요 4**. 제거기에 지원 스크립트 원본을 내장해 임시 경로에서 실행한다. 설정·사전·개인 모델 삭제 안내와 확인 뒤 앱을 종료한다. Win32 긴 경로로 읽기 전용을 풀고 정션을 따라가지 않는다. 잠긴 항목은 잠금을 풀고 재시도한다.
- **agy 중요 5 / opus M11**. 프로세스·링크·Run의 소유 판정은 paths.ps1에서 같은 절대 경로와 CommandLineToArgvW를 쓴다. Python 인터프리터 옵션은 제거하고 --type, --no-space, --no-clean, --verbose, --model, --device, --settings, --log, --replacements, --threads, --mic, --hold, --restore-delay, --key, --toggle만 넘긴다. 모르는 옵션·단발성 명령·따옴표나 제어 문자가 든 Python 값은 버린다. 기존 Rust 인자는 유지한다. 실제 COM·Run 변경과 복구는 아래 4·6번에서 필수로 확인한다.
- **opus M1~4 / agy 사소 1**. rust/target.ps1에서 호출자의 CARGO_TARGET_DIR를 우선한다. 빌드 작업 폴더는 finally에서 정리한다. 텍스트 줄바꿈, PE 재현 링크 옵션, 파일과 ZIP 시각을 고정했다. -Python은 1.5.0 당시 고지를 별도로 사용한다. 게시본과 동일한 서명·압축 바이트를 보증하지 않는다.
- **opus M10·12 / agy 사소 2·4**. 장치 선택 전에 드라이버를 검사한다. 지원 스크립트는 임시 모델 검증 뒤 교체 직전에 종료하고 다시 켜도록 안내한다. 공개 요청의 HF_TOKEN을 지우고 중단 때 자식을 회수한다. 누적 진행 바이트는 64비트다.
- **최적화 #11**. 설치기의 --installer-proof는 시험 전후 exe, DLL, 모델 4개, Silero, manifest, 장치와 GPU 드라이버·화면 지문이 같을 때만 self-test.sha256을 남긴다. 설치 후 같은 내용일 때만 추가 자체 시험을 생략한다. 파일 ID 기반 일반 캐시와 별도로 사용한다. 임시 exe에서 CPU·CUDA 각각 1초 무음과 64자리 기록 생성을 확인했다. 실제 설치·첫 기동 시간 단축은 미측정이다.

## 변경한 경로와 설계 결정

- `installer/build.ps1`은 잠긴 Cargo metadata·선택한 -Version·실행 파일 --version을 대조한다. `rust/build-release.ps1`과 경로 검사를 거치며 기본 DLL·Silero·ORT 고지의 해시와 크기를 검사한다. 임시 staging과 결과를 작업 폴더 안에 둔다. ISCC에 전달하는 `external.iss`는 고정 manifest로 생성한다. 설치기 안에 대용량 파일을 넣지 않고 허용된 외부 멤버만 크기와 경로를 지정해 배치한다.
- 기존 Inno와 빌드 스크립트를 `installer/python.iss`, `build-python.ps1`로 분리했다. `-Python`은 4b-2까지 과거 앱을 다시 만들기 위한 옵션이다. 기존 Python 소스, 저장소 setup·run 진입점과 README·docs는 유지했다.
- `installer/soritype.iss`는 기존 AppId·기본 경로·x64compatible·lowest·한국어 UI를 유지한다. 새 설치는 빈 폴더에만 한다. CPU를 기본으로 하고 장치 선택 페이지에서 드라이버·SM을 검사한다. 4a와 같이 장치 검사 후 GPU 모델과 라이브러리를 준비한다. CUDA 시험까지 통과하지 못하면 별도로 CPU 560 MB 동의를 받는다. 취소 때 자동으로 다른 모델을 받지 않는다. 무인 설치는 보조 창을 숨기고 추가 동의가 필요하면 중단한다.
- `PrepareToInstall`은 새 패키지의 exe·기본 runtime과 지원 스크립트를 임시 경로로 추출한다. 등록 경로를 고정하고 기존 링크의 원본 바이트, Run 값과 존재 여부를 메모리에 보관한다. 프로세스 열거·정확한 인자 분리·종료 및 재조회, 준비 신호 대기는 [Code]가 **새로 추출한** `runtime/setup.ps1`과 `paths.ps1`에 맡긴다. 구판 setup.ps1을 호출하지 않는다. PID 재사용을 피하려고 핸들을 잡은 뒤 생성 시각·실행 경로·명령행을 대조한다. 다른 사본의 mutex가 남으면 중단한다. 일반 업데이트는 기존 int8과 Silero를 CPU 자체 시험한다. 실패 시 [Files]로 넘어가지 않는다.
- `rust/src/update/{models,gpu}.rs`에서 GPU 모델만 있는 기존 설치의 `--fetch --device cuda --runtime-only reuse`를 추가했다. --models는 기존 설치, --runtime은 임시 코어를 가리킨다. 모델 다운로드 없이 기존 runtime과 .venv를 재사용한다. 종료 13일 때만 사용자가 동의한 뒤 `--runtime-only download`로 부족한 wheel을 받는다. 나머지 JSON·종료 코드·취소 파일은 STAGE4A.md와 같다. Inno는 표준 출력에서 파일별·누적 바이트와 시도를 읽는다.
- 첫 이전은 기존 Python 환경과 도구를 보존한다. 기존 소유 링크만 exe로 바꾸고 작업 폴더·아이콘을 유지한다. 삭제한 링크나 비어 있던 Run은 복원하지 않는다. 자동 재시작은 인자 없이, 수동 설치 후 실행 선택 시에만 --show-settings로 시작한다. 새 manual-reset 이벤트를 만들지 못하거나 자식이 종료되거나 120초를 넘기면 해당 자식만 정리하고 이전 실행 경로로 돌아간다. Rust 재업데이트는 이전 exe와 기본 DLL 및 지원 파일의 임시 사본도 사용한다. Inno 등록 버전과 전체 설치 이력을 되감지 않는다. `rust/src/job.rs`는 설치본에서 비어 있지 않은 pasted·typed 첫 성공에만 `runtime/<버전>/dictation-ok` 빈 파일을 만든다.
- 기존 무조건 Run 삭제·재귀 삭제 항목이 이어지지 않도록 UninstallLogMode=overwrite를 쓴다. 제거 시 설치 위치와 표식을 확인하고 이 설치의 링크와 Run만 지운다. 이전 Python 파일은 이름을 지정해 정리하고, 데이터 폴더·모델·runtime은 하위 정션을 따라가지 않는다. 1.5.0 uv 환경의 실제 제거 확인 전에는 RedirectionGuard=no를 유지한다. 설정과 사전 삭제를 안내한다.
- 신규 설치의 `installer/bootstrap.cmd`는 루트 setup.cmd로 복사된다. 이전 설치의 옛 setup.cmd를 유지하므로 Rust 모델 관리는 `runtime\setup.cmd`를 쓴다. -Models(위치 0)·-ModelRepo·-ModelRevision·-StartMenu·-Desktop·-Autostart·-Stop·-Log를 지원한다. 직접 지정한 로컬 모델은 네 파일을 확인하고 같은 볼륨에서 교체한다. 로컬 출처를 표시해 공개 해시 때문에 덮어쓰지 않는다.
- `THIRD_PARTY_NOTICES.md`, `installer/notices.ps1`, `PortAudio-LICENSE.txt`에서 직접 배포·다운로드·구판 Python 고지를 구분한다. 잠긴 Windows 일반 의존성 138개의 고지와 Rust 표준 라이브러리, ORT·[PortAudio](https://github.com/PortAudio/portaudio/blob/master/LICENSE.txt) 전문을 포함했다. VC143.CRT의 비디버그 x64 DLL 4개는 [Microsoft Visual Studio 2022 배포 목록](https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution#visual-c-runtime-files)의 VC/Redist 출처 파일과 manifest를 사용한다. 게시자는 보유한 Visual Studio 사용권과 재배포 조건을 확인해야 한다.

## 다시 빌드하기

저장소 루트에서 Windows PowerShell을 사용한다. 작업 폴더의 Rust 래퍼, 잠긴 crate 캐시, 1단계 개발 CPU runtime, ORT 패키지, Silero, ISCC 6.7.4와 한국어 언어 파일이 필요하다. ISCC는 -Iscc로 따로 지정할 수도 있다. 아래는 설치기를 실행하지 않는 명령이다.

```powershell
$f=(Resolve-Path ..\..).Path
$env:TEMP=$env:TMP="$f\.cache\tmp"
$env:CARGO_TARGET_DIR="$env:TEMP\soritype-target"
$env:PYTHONDONTWRITEBYTECODE=1
$env:CUDA_CACHE_DISABLE=1
$out="$env:TEMP\fix4b\a"
$ver='1.6.0-alpha.1'
powershell -NoProfile -ExecutionPolicy Bypass -File installer\test-logic.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Version $ver -Out $out
if ($LASTEXITCODE) { throw 'build failed' }
& "$env:ProgramFiles\Git\bin\bash.exe" "$f/scripts/run.sh" "$pwd/installer/check-packages.py" $out $ver
$second="$env:TEMP\fix4b\b"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Version $ver -Out $second
if ($LASTEXITCODE) { throw 'second build failed' }
& "$env:ProgramFiles\Git\bin\bash.exe" "$f/scripts/run.sh" "$pwd/installer/check-packages.py" $second $ver
foreach ($file in Get-ChildItem -LiteralPath $out -Filter 'soritype-*') {
    if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath (Join-Path $second $file.Name)).Hash) {throw $file.Name}
}
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Version $ver -UpdateOnly -Out "$env:TEMP\fix4b\update"
& "$env:ProgramFiles\Git\bin\bash.exe" "$f/scripts/run.sh" "$pwd/installer/check-packages.py" "$env:TEMP\fix4b\update" $ver --update-only
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Python -UpdateOnly -Out "$env:TEMP\fix4b\legacy"
```

Rust 회귀 검사는 `rust/STAGE4A.md`의 재실행 블록을 따른다. 측정용 빌드 후 배포 빌드를 다시 만들어야 한다. --ignored는 문서에 지정한 대상에 한정한다.

## 작업반장의 실제 시험 절차

**사용자와 일정을 잡은 뒤 별도 Windows 테스트 사용자 또는 VM 스냅샷을 권장한다.** 폴더만 달리해도 HKCU의 같은 AppId, Run, 시작 메뉴, 바탕 화면, 세션 mutex는 공유된다. 실제 등록 설치가 있는 계정에서 다른 /DIR로 덮어쓰지 않는다. 각 유형은 깨끗한 상태에서 시작한다. 마이크·입력·클립보드 시험은 추가 동의를 받은 경우에만 한다.

별도 계정은 시험 계정이 읽을 수 있는 패키지 사본과 그 계정의 `%LOCALAPPDATA%\soritype-install-test\<유형>`을 쓴다. NVIDIA는 실물 GPU가 연결된 PC에서 한다. 기존 계정은 등록 설치가 없을 때만 진행한다. 모든 유형마다 테스트 전 스냅샷을 만들고 유형 종료 시 초기화한다. 같은 계정이라면 HKCU의 Run\\soritype 값과 형식·부재, Uninstall\\{6C1E2B7A-4F0D-4C8E-9B3A-50524F494E54}_is1의 InstallLocation·DisplayVersion, 앱·시작 메뉴·바탕 화면 링크 원본과 전체 파일 목록을 따로 보관한다. 시험과 무관한 Run 값은 건드리지 않는다.

1. 사용자 Python 앱은 트레이로 정상 종료한다. 원래 실행 명령과 시작 위치를 기록한다. 테스트 계정의 Run·제거 키와 링크를 확인한다. 임시 설치 위치는 작업 폴더 아래 `.cache\tmp\install-test\<유형>`으로 하고 한글·공백·대괄호를 포함한 경로도 시험한다. 각 실행에 `/LOG="<시험 폴더 밖의 로그 경로>"`를 준다. 등록 위치, 설정, 사전, 모델 SHA-256과 링크의 대상·인자·아이콘·작업 위치를 직전과 비교한다. 앱 가동 후 update_* 자동 기록은 구분한다.
2. **신규 CPU** (100 Mbps에서 약 2~4분). setup에 /DIR을 주고 CPU를 선택한다. 파일별·누적 진행률·시도 수와 취소 코드 7을 확인한다. 같은 볼륨과 분리한 볼륨 각각 공간이 부족하면 필요량을 표시하고 받기 전에 멈춰야 한다. 무인 신규 설치는 /MERGETASKS="!autostart,!desktopicon"으로 보조 창과 두 항목이 없는지 확인한다. 취소 시 제거 키·링크·Run과 새 설치가 남지 않는지 확인한 후 다시 시도한다. int8만 있고 Silero와 고지가 있는지, 자동 실행 기본 켬·바탕 화면 기본 끔인지 확인한다. 수동 실행을 선택하면 설정이 열리고 트레이와 ready가 정상이어야 한다. 선택하지 않으면 실행하지 않아야 한다.
3. **신규 NVIDIA** (약 4~8분). 같은 절차로 GPU를 선택해 최대 약 1.45 GB를 받는 데 동의한다. GPU 모델 한 종류와 버전별 runtime만 확인한다. 장치 미지원 또는 CUDA 실패 시 CPU 추가 전송에 동의하기 전에 멈추는지 확인한다. 실패·취소 후 재시도도 확인한다.
4. **Python 1.5.0 직행** (구판 준비 별도, 전환 약 1~3분). 이전 정식 setup 또는 `-Python` 전체 빌드를 설치하고 사용자 변경 사전과 가짜 설정을 준비한다. 한 링크는 지우고 다른 링크는 아이콘을 바꾼다. Run 유무와 Run만 있는 경우, -u -s 및 공백 있는 --model, --device cpu, 알 수 없는 인자를 섞은 경우를 나눠 시험한다. 먼저 잘못된 /DIR 거부를 확인하고, 정확한 설치본에 update를 `/SILENT /SP- /NOCANCEL /relaunch=1`로 실행한다. 기존 설치 위 setup도 별도 복제 상태에서 시험한다. Python을 끄고 CPU 시험이 성공한 뒤 새 exe로 전환해야 한다. 모델 전송 0, 기존 파일·툴·설정·사전 보존, 링크·Run 소유권, 설정 창 없이 ready를 확인한다. 다른 경로의 앱이 mutex를 가진 경우에는 그 앱을 끄지 않고 중단해야 한다.
5. **Rust 재업데이트** (약 1~3분, 필요한 wheel 전송 시간 별도). CPU 설치와 GPU 전용 설치 각각에서 재실행한다. exe를 격리한 뒤 표식만으로 복구하고 폴더까지 없애면 빈 경로에서 전체 설치한다. 같은 볼륨일 때 구·신 DLL의 파일 ID를 비교한다. 첫 GPU 받아쓰기 성공 전후의 구버전 보존·정리는 별도 동의 후 확인한다. GPU 전용은 int8을 새로 받지 않고 이전 DLL을 재사용해야 한다. 임시 복제본에서 필요한 DLL을 빼면 무인 업데이트는 전송 없이 중단하고 기존 앱을 다시 켜야 한다. 수동은 추가 전송 동의를 확인한다. 로그인·업데이트 자동 실행에서 설정 창이 열리지 않는지 확인한다.
6. **실패 복귀** (사례별 1~3분). Python과 Rust 양쪽에서 [Files] 도중 DLL 잠금·취소를 유도한다. 원본 파일 해시·표식 유무·링크·Run과 임시 GPU 백업 정리를 비교한다. Python 복귀 직후 재업데이트도 시험한다. 테스트 사본에서만 int8의 vocab.json을 임시 이동해 사전 실패를 유도하고 [Files] 전후의 파일과 등록이 같은지 확인한 뒤 원복한다. 준비 실패는 시험 세션에서만 기존 ready 이벤트를 별도로 만든 상태로 유도한다. 시간 초과는 시험용 빌드에서 ready 신호를 생략해 확인한다. 120초 뒤 설치기가 시작한 자식만 정리되고 기존 링크·Run과 옛 앱이 돌아오는지 확인한다. 준비 성공 후에만 정상 상태로 간주한다. 문제가 있으면 스냅샷으로 복귀한다.
7. **제거** (약 1~3분). 설정·사전·개인 모델을 미리 백업한다. 제거 취소 때 앱이 계속 도는지 확인한다. 실제 uv 정션이 있는 이전 설치에서 runtime/setup.ps1 부재, 260자 초과, 읽기 전용, 파일 잠금 후 해제·재시도를 각각 시험한다. 테스트 경계 안의 별도 디렉터리를 가리키는 하위 정션과 표식 파일, 다른 설치를 가리키는 링크·Run도 시험한다. Windows 앱 제거로 두 앱 종료와 등록·소유 링크·모델·runtime·캐시 제거를 확인한다. 정션 대상과 타 설치 항목은 살아 있어야 한다. 각 유형 뒤 스냅샷 또는 별도 테스트 계정을 초기화하고 원 사용자 세션에서 원래 명령으로 Python 앱을 다시 켠다.

**공통 원복(agy 사소 5)**. 시험 경로가 일치하는 프로세스만 종료하고 시험 설치의 `unins000.exe /VERYSILENT /SUPPRESSMSGBOXES`를 실행한다. 실패하면 VM 스냅샷으로 복귀한다. 수동 복구 시 시험 경로를 가리키는 제거 키, Run 값과 링크만 정리한다. 정션 자체를 먼저 해제하고 대상의 keep.txt가 보존됐는지 확인한다. 백업한 원래 값과 링크를 복원하고 시험 앱과 ready·mutex가 남지 않았는지 확인한다. 원래 사용자의 작업 폴더에서 원래 명령(run_dictate.cmd 등)으로 재시작한다.

시간은 네트워크와 디스크에 따른 추정이다. Win10/11, 실제 자동 업데이트 버튼, 부팅 직후의 120초 예산과 1.5.0 uv 정션 제거는 미검증이다. 준비 신호 실패 시 설치 등록 정보까지 완전히 복원하지 않으므로 실제 배포 전 반드시 격리된 상태에서 확인한다.

## 4b-2에 넘길 일

저장소 setup.cmd·setup.ps1의 portable digest 검증과 로컬 빌드 선택, -PythonTools와 학습용 스크립트, run_dictate.cmd, dictate.py 안내 전환, README·ADVANCED·버전/용량 문구를 함께 바꾼다. 이전 버전으로 돌아가는 Python 정식판과 다음 판의 환경 정리 조건, 공개 HF 활성화, 코드 서명은 별도 결정으로 남긴다. 기존 Python 빌드 분기는 stub 전환 전에 원본을 보존하거나 이전 커밋에서 빌드하도록 정리한다.

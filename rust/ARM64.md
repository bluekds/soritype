# Windows x64와 ARM64

기본 빌드는 공용 setup과 update, 각각의 portable을 만든다. 앱과 Python 1.5.0이 찾는 업데이트 이름은 `soritype-update-X.Y.Z.exe` 그대로다. 두 앱 모두 64 MiB 상한을 지키며 미리보기 버전은 정식 업데이트로 배포하지 않는다. Inno Setup 6.7.4의 `x64os or arm64`와 `IsArm64`로 실제 OS를 판정한다. x64 에뮬레이션 가능 여부는 사용하지 않는다. 사전 시험용 파일과 [Files] 대상은 같은 원본에서 가져오며, 임시 이름에만 아키텍처를 붙인다. ARM64는 CPU 전용으로 NVIDIA 항목·탐지·준비·정리를 건너뛴다. 표준의 명시적 cuda 요청은 실패한다. 경량과 초경량은 장치 선택과 무관하게 CPU로 실행한다. Python 및 Rust 바로 가기와 Run 값에 남아 있는 --device cuda는 ARM64 전환 때만 cpu로 바꾼다. 사용자 지정 --model 경로는 유지하므로 해당 모델의 CPU 호환성은 확인해야 한다. 기존 경로만 종료하고 정답 시험 후에만 링크와 Run을 바꾼다. /relaunch=1 준비 대기와 복귀 조건은 STAGE4B와 같다.

## 빌드와 검사

작업 폴더에서 PowerShell로 실행한다. x64 호스트에 MSVC ARM64 빌드 도구·SDK와 Rust aarch64-pc-windows-msvc 표준 라이브러리가 필요하다. ARM64 VC 경로가 다르면 -ArmRedist로 Microsoft.VC143.CRT 디렉터리를 지정한다. 두 빌드 스크립트 모두 -Arch x64 또는 -Arch arm64를 지원한다. 단독판 설치 파일에는 아키텍처 접미사가 붙으며 check-packages.py에도 --arch x64 또는 --arch arm64를 준다.

```powershell
$w=$PWD.Path
$env:CUDA_CACHE_DISABLE=1
$t="$w\.cache\tmp"
$env:TEMP=$env:TMP=$t
$env:CARGO_TARGET_DIR="$t\soritype-target"
Set-Location "$w\.wt\soritype1120"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\test-logic.ps1
foreach($id in 'a20','b20'){
  $dir="$t\armbuild\$id"
  powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Arch both -Out $dir
  if($LASTEXITCODE){throw 'build'}
  & "$env:ProgramFiles\Git\bin\bash.exe" "$w/scripts/run.sh" "$PWD/installer/check-packages.py" $dir 1.13.0
  if($LASTEXITCODE){throw 'package check'}
  Get-FileHash "$dir\soritype-*"
}
powershell -NoProfile -ExecutionPolicy Bypass -File rust\tests\snap-kit.ps1 -Packages "$t\armbuild\a20"
```

release 시험이 일반 빌드 경로의 exe를 바꿀 수 있으므로 cargo test --release 뒤에는 build-release.ps1을 다시 거쳐 smoke를 실행한다. 두 타깃 모두 정적 CRT·경로 치환·/Brepro·PDB 파일명 처리와 금지 문자열 검사, dumpbin /headers 검사를 적용한다. 패키징 중 모든 exe·DLL의 PE machine을 직접 검사한다. check-packages.py는 portable의 바이트를 다시 검사하고 Inno 내부의 임시 이름·설치 경로·크기·SHA-256 레코드를 payload-아키텍처.json과 대조한다. IsArm64 조건에 연결된 파일과 자체 시험용 임시 파일의 데이터 인덱스까지 비교한다. x64 ZIP에 ARM64 PortAudio를 넣은 오류 주입 시험은 machine 검사에서 거부됐다.

## ARM64 원본

rust/arm-runtime.ps1에 PyPI 원본 URL과 wheel SHA-256을 고정했다. wheel은 .cache/wheels에 보관하고 동시 다운로드는 각자 임시 이름을 사용한다. TEMP가 .cache/tmp 또는 그 아래면 유지하고 나머지는 .cache/tmp로 제한한다. VC는 VS Redist의 MSVC 버전 디렉터리에서 아래 세 파일의 크기와 SHA-256이 모두 맞는 ARM64 CRT를 찾는다. -ArmRedist도 같은 검사를 받는다.

| 항목 | SHA-256 |
|---|---|
| onnxruntime 1.32.0 cp311 win_arm64 (16,027,290 B) | 23361cdf98afac352d10aa7d9e0a10ceaeb02d38430fb693c6eff370196db62d |
| onnxruntime.dll | D3587771474D96427CC5683FA49440127E928622A5E9DF0F3E24209AE1FC42AD |
| onnxruntime_providers_shared.dll | 130C624880CF5BBC5536202D59C842708C6E0482837409AD151CA9947D7BEEF1 |
| sounddevice 0.5.6 py3-none-win_arm64 (1,009,630 B) | c8ae19173e5f27f8c12d4b5eee2dbfe542cee125d591e663e0fb4dfb75246d45 |
| libportaudioarm64.dll → libportaudio64bit.dll (비 ASIO) | E39E95E95C0CB262C70CA4E676E440CF34BE5643FE5A31CDFE23E8AB6F1422CB |

ORT 코어와 shared의 dumpbin /dependents에 따라 ARM64 VC143.CRT에서 msvcp140.dll, msvcp140_1.dll, vcruntime140.dll을 쓴다. x64는 기존 4개를 유지한다.

## 전환과 실제 설치 시험

1. ARM64 신규 설치의 장치 페이지에 인터넷 안내와 CPU 약 560 MB 한 항목만 표시되는지 확인한다. 무인 설치는 CPU를 쓴다. x64에서는 임시 추출 실패 때 NVIDIA 항목이 비활성인지 확인한다. 임시 DLL 잠금을 풀고 뒤로 갔다 다시 진행해 같은 설치기에서 파일 준비가 성공하는지 확인한다.
2. PowerShell은 실행할 exe의 PE machine, IsWow64Process2의 nativeMachine, 환경 변수 순으로 판정한다. 이전 x64 설치에서 넘어올 때는 설치기가 임시로 푼 새 exe가 기준이다. x64 에뮬레이션 PowerShell에서도 GPU 모델 단독 반입을 거부하고 CPU만 받는지 확인한다.
3. Python과 Rust 각 기존판의 링크 및 Run 값에 --device cuda, --device=cuda, --device "cuda"를 넣고 전환한다. ARM64에서 장치만 cpu로 바뀌는지, 다시 로그인한 뒤 정상 시작하는지 본다. 장치 인자가 잘못된 바로 가기는 오류 창을 보여야 한다. 콘솔, 리디렉션 또는 기계용 옵션이면 오류 창이 없어야 한다.
4. 정답 검사 성공과 ready 복귀, 실패 시 원복, 기존 설정·사전·모델 유지, 제거 시 링크·Run 정리를 확인한다. 이 항목들은 실기에서 별도로 수행한다.

## Snapdragon 확인

2026-12-28에 실제 ARM64 PC에서 1.12.0을 확인했다. 설치기는 스마트 앱 컨트롤이 서명 없는 soritype.exe의 실행을 거부해 준비 단계에서 멈췄고, portable은 실행됐다. 같은 exe인데 결과가 다른 이유는 확인하지 못했다. 설치기의 설치·업데이트·제거는 아직 실기에서 확인하지 못했다.

2027-01-02에 Snapdragon X Elite(X1E80100, 논리 코어 12개, RAM 16 GB, Windows 26300, 스마트 앱 컨트롤 꺼짐)에서 1.15.0 portable과 번역 엔진을 측정했다.

| 받아쓰기(공개 int8, CPU) | 5초 | 30초 | 오류 | x64와 같은 토큰 |
|---|---:|---:|---:|---:|
| 기본(6스레드) | 143.9 ms | 869.3 ms | 25/1,430자 | 28/30 |
| 8스레드 | 269.3 ms | 1,320.3 ms | 25/1,430자 | 27/30 |

자체 시험은 세 번 모두 CER 0으로 통과했다. 오류율 1.7483%는 x64와 같다. 프로세스 commit은 약 1.0 GB였다.

| 번역(llama.cpp b13368, Hy-MT3-1.8B Q4_K_M, 15문장) | 중앙값 | 최대 | 토큰/초 | x64와 같은 문장 |
|---|---:|---:|---:|---:|
| CPU 6스레드, `--no-repack`(앱 설정) | 788 ms | 1,985 ms | 40.9 | 11/15 |
| CPU 6스레드, repack | 1,037 ms | 2,303 ms | 29.1 | 10/15 |
| CPU 4·8·10스레드, repack | 986~1,061 ms | 2,163~2,308 ms | 27.4~29.3 | 10/15 |
| Adreno X1-85, Vulkan | 15,119 ms | 29,114 ms | 31.8 | 0/15 |
| Adreno X1-85, OpenCL | 장치 없음 | – | – | – |

한→영 10문장과 영→한 5문장을 앱과 같은 서버 인자와 프롬프트로 한 번씩 번역했다. 앱 설정에서 x64와 다른 네 문장은 표현만 달랐다. Vulkan의 답은 모두 같은 글자의 반복이었다. 그래서 1.16.0은 ARM64에서 CPU 번역만 연다. 서버는 2.4초에 준비됐고 작업 집합은 1.6 GB였다. 앱이 직접 번역기를 켜는 시험은 아직 하지 않았다.

작업 폴더 .cache/tmp/arm64-check/arm64-check.zip을 쓰기 가능한 로컬 폴더에 완전히 풀고 run.cmd를 두 번 클릭한다. 인터넷 연결과 모델 다운로드·압축 해제를 위한 여유 공간 2 GB 이상을 권한다. 처음에는 공개 CPU 모델 약 560 MB를 받는다. 제출할 것은 results.txt 하나다. 실패 시 마지막 단계와 종료 코드를 확인한다. 모델과 임시 파일은 묶음 안에 둔다. 확인 후 압축을 푼 폴더를 지우면 된다. 훅·녹음·붙여넣기·설치는 하지 않는다.

- ARM64 portable로 --fetch, --self-test 3회(종료 0, CER ≤ 0.20), 개발용 snapprobe 기본과 8스레드, --list-devices 순이다. 장치 이름은 저장하지 않는다. 기본 인코더 스레드는 논리 코어 절반을 1~8로 제한한다. 12코어이면 6이고 디코더는 최대 4다.
- 공개 FLEURS ko_kr test 0~29의 16 kHz f32 PCM과 라벨만 사용한다. 5초는 0번 앞부분, 30초는 순서대로 이어서 자른다. 각 5회의 중앙값과 세션 준비·첫 무음 예열 시간을 ms로 기록한다. 예열·5초·30초 뒤 프로세스별 private WS, commit(바이트), 스레드 수를 기록한다. WMI 카운터를 읽지 못하면 private WS가 unavailable로 표시된다.
- x64 공개 int8 기준은 25/1,430자 오류(CER 1.7483%)다. 동일 PC에서 재실행한 기본·8스레드 모두 토큰 30/30이었다. 공백·문장부호를 제외한 문자 편집 거리의 합을 전체 기준 문자 수로 나눈다. 커널 차이로 토큰이 달라질 수 있어 CER 증감(%p)을 함께 본다. 30개 표본은 300문장 동등성 시험을 대신하지 않는다.
- ARM64 Windows 10·11에서 실제 설치·업데이트·제거와 마이크 동작은 별도 시험이다. 특히 Windows 10 ARM64에서 x64 에뮬레이션 없이 설치기·PowerShell 지원 스크립트·ORT·장치 열거가 모두 동작하는지 확인한다.

## 빌드 결과와 검증 범위

작업 폴더의 .cache/tmp/armbuild/a20과 b20에 1.13.0을 -Arch both로 두 번 빌드했다. 두 빌드 사이에 앱 크레이트의 배포 산출물을 지웠다. 네 파일 모두 바이트 단위로 일치했다(a20=b20). 두 ZIP의 크기와 SHA-256은 installer/portable.json과 일치했다. check-packages.py는 양쪽에서 각각 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다. 파일 수는 1.12.1(a19)과 같다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.13.0-arm64.zip | 13026865 | E21244B751AC18ADF0A0CC9CBC60AEC6CE4DA395A83CB8BEE208FB3073386AD5 |
| soritype-portable-1.13.0-x64.zip | 13601471 | 6B91F615DBD707BC33868390798F1F4D7936B353B33E94E2784375D22A14DF26 |
| soritype-setup-1.13.0.exe | 22094976 | 0092151B50AF8DE781C217B958BFB55E4B8241B759F84D025FF866445021B55A |
| soritype-update-1.13.0.exe | 22093770 | 87A019C8C02282AD43F5139A04B8C2853FF8396C5D3846BF1C414061653FC575 |

x64의 ORT는 기존 PyPI onnxruntime_gpu 1.32.0 cp312 win_amd64에서 가져온 CPU용 코어와 shared, PortAudio는 sounddevice 0.5.6 비 ASIO 파일이다. ARM64는 위 두 wheel을 사용했다. VC는 양쪽 모두 VS 2022 Redist 14.44.35112 Microsoft.VC143.CRT의 파일 버전 14.44.35208.0이다. ARM64 VC 파일은 dumpbin에서 AA64 ARM64X로 표시된다.

| 아키텍처 | 파일 | 바이트 | SHA-256 |
|---|---|---:|---|
| x64 | soritype.exe | 8592384 | 81A9375025525763459D3AB0B1A75E7538FE0EEA3E460DAC9492E12602D9AD50 |
| x64 | libportaudio64bit.dll | 307712 | EC080194F01E4095C7FB43DBD7ED05AF922C5B34295056A9FF56782741D65481 |
| x64 | msvcp140.dll | 557648 | 8F141B4454FA78DB34BC1F28C571B4DA0E00CD2C43F7AD0E282F313036826AAE |
| x64 | msvcp140_1.dll | 35952 | 4D547DB5EB3AABFB1BBE25604C37FE1C253FBA3BF25FAE654D78D7CD44B7DD3D |
| x64 | onnxruntime.dll | 22056760 | BF15AEF3DBB3BF486596731C59D870F0F0F38FB2AE2A4071F4FD0755CA0B32CF |
| x64 | onnxruntime_providers_shared.dll | 21816 | 26531E1788DB4652DD47E8C4BF85F47A52C169FADB9C18CA25131F71B455C00B |
| x64 | vcruntime140.dll | 124496 | 0205071C36C17F1EFBD70178C852CB7D49985C484202752B8704B7AC6B184E60 |
| x64 | vcruntime140_1.dll | 49744 | 963E45EDD064545962E216C12D68071CED94DC8E11862A18F07F14EB2690A57C |
| arm64 | soritype.exe | 6987776 | F7602C36F2ADA870F1D18B3A90ED6756160E2F75CCE40892E9872EC89A145743 |
| arm64 | libportaudio64bit.dll | 293888 | E39E95E95C0CB262C70CA4E676E440CF34BE5643FE5A31CDFE23E8AB6F1422CB |
| arm64 | msvcp140.dll | 1372216 | EE918FDE07B3185554DF930E5247C38981476397FACE274A947DBD2F24EB2A52 |
| arm64 | msvcp140_1.dll | 50760 | 98866E1E7F6FD6C8E5E218BB91610423E0CEA9315212272C78053392F9925C8F |
| arm64 | onnxruntime.dll | 20798816 | D3587771474D96427CC5683FA49440127E928622A5E9DF0F3E24209AE1FC42AD |
| arm64 | onnxruntime_providers_shared.dll | 21304 | 130C624880CF5BBC5536202D59C842708C6E0482837409AD151CA9947D7BEEF1 |
| arm64 | vcruntime140.dll | 199200 | 052D409B2BA20BDF22196AEB27D97EB29B218CF4D0289E9204B958A2E072EF98 |

- 작업 폴더의 .cache/tmp/run_checks4.ps1을 수정 없이 실행했다. x64 기본 85개 통과(10개 기본 제외), settings_win32 1개(GDI/USER 17/7 유지), heavy 4개, fallback 1개 통과. 기본·전체 기능 clippy, fmt, build-release, smoke, test-logic, 설치기 컴파일은 종료 0. 마지막 check-packages는 고정된 1.6.0-alpha.1 파일명 때문에 실패해 같은 출력에 1.6.1을 지정해 통과했다. a9·b9과 검사 스크립트 출력 네 파일은 바이트까지 일치했다. 두 ZIP의 크기와 SHA-256은 installer/portable.json과 같고 두 빌드의 결과가 일치했다. test-portable.ps1은 a9에서 임시·지속 잠금과 복구, 임시 폴더 정리 및 백업 위치 경고 시험을 첫 시도부터 5회 연속 통과했다. Inno 경로와 해시 기록은 setup 35개, update 33개, portable x64 24개, ARM64 23개를 확인했다.
- run_checks4의 단순 금지 문자열 집계 1건은 공개 저장소 소유자 이름의 부분 일치다. 두 exe에서 정해진 GitHub 릴리스 URL 두 접두사와 정확한 HF 저장소 이름을 빼면 0곳이다. 두 exe 모두 check-paths.ps1의 UTF-8·UTF-16LE 검사를 통과했다.
- ARM64는 cargo clippy --locked --target aarch64-pc-windows-msvc --lib --bins --all-features -- -D warnings 통과. --all-targets는 테스트용 ring 0.17.14 빌드가 clang을 찾지 못해 미완료다. 배포 빌드는 이 의존성을 쓰지 않는다.
- 5a8cdcc 당시 전달용 arm64-check.zip은 30,512,422 B, SHA-256 54B957344B0F81435196F5365DEEF7D47A3BD28BCE886F278E0E4E192DE10F4C이다. 이 해시는 이번 전달본에만 해당한다. ZIP CRC와 59개 항목을 확인했다. ARM64 portable 원본 23개와 공개 PCM 30개의 바이트가 일치하며 나머지는 run.cmd, run.ps1, snapprobe.exe, 라벨·x64 토큰·고지 3개다. ARM64 snapprobe.exe SHA-256은 CE1623FB0324DC4658C9AF9947F17CB71159DA5666612AB29A205FDB850807EA이다. ARM64에서 실행한 측정값은 아직 없다.

## 5a8cdcc 이후 설치기 회귀 확인

- a3는 a2와 비교해 setup 35개와 update 33개 경로 목록이 동일하다. 두 아키텍처의 payload에서 바뀐 파일은 runtime/paths.ps1과 runtime/setup.ps1뿐이다. 설치기 자체에는 soritype.iss 변경도 들어갔다.
- Windows PowerShell 5.1에서 값이 없으면 Get-ItemPropertyValue는 SilentlyContinue를 지정해도 PSArgumentException을 던졌다. test-logic은 쓰기 없이 별도 키로 이 오류를 재현했다. 이제 Get-SoriRunValue는 키 또는 값이 없으면 null을 반환한다. Write-SoriOwners와 Stop·Remove는 임시 사본에서 통과했다.
- 설치기는 ExtractNative, 임시 폴더 교체, BackupRust 백업과 복구, 링크 삭제와 시험 표식 정리에 실패하면 작업별로 최대 15회 시도한다. 대기는 100 ms부터 100 ms씩 늘려 1초로 제한하며 합계는 최대 9.5초다. PowerShell은 GPU 게시·복구·Commit, 모델 교체와 원복, 소유권 표식 삭제, 트리 정리에서 잠금 관련 오류에 같은 간격을 쓴다. 각 실패의 시도 번호와 Windows 오류를 기록한다. 실제 백신 환경 설치는 별도 확인이 필요하다.

## 0f285c0 이후 회귀 확인

- x64 설치 대상은 setup 27개, update 25개, portable 24개로 이름이 같다. 변경된 세 파일은 soritype.exe(콘솔 없는 오류 안내와 버전 문자열), runtime/setup.ps1 및 runtime/paths.ps1(PE 판정과 전환 인자)이다. ARM64에는 runtime/manifest.json 변경도 있다. DLL 목록은 이름순, JSON은 두 아키텍처 모두 LF와 두 칸 들여쓰기다.
- build.ps1은 두 exe의 내장 버전과 공용 파일 이름 집합·해시를 확인한다. check-packages.py는 공용 파일 15개의 Check가 비어 있고 각 데이터 인덱스가 올바른지도 검사한다. 빌드 시 ARM64에만 runtime/licenses/ARM-only.txt를 주입하면 Asymmetric shared payload names로 거부했다. payload-arm64.json에만 같은 이름을 추가해도 검사기가 거부했다. 크기를 유지하고 한 바이트 바꾼 msvcp140.dll의 명시적 경로도 해시 검사에서 거부했다.
- test-logic.ps1은 가짜 PE 헤더 두 종류와 인자 보존, ARM64의 GPU 전용 반입 거부, 임시 준비 재시도 조건을 확인한다. 실제 백신 잠금, 뒤로 가기, 무콘솔 오류 창은 위 실기 절차로 확인해야 한다. ARM64의 명시적 CUDA와 환경 변수 SORITYPE_RETURN_DEVICE=cuda는 기동 장치로 허용하지 않는다.
- snap-kit.ps1은 공개 int8 멤버 6개의 크기·SHA-256, FLEURS PCM 30개와 라벨 해시를 확인한다. 이미 전달한 ZIP과 비교하면 역슬래시 항목이 55개에서 0개로 줄었고 ARM64용 네 파일만 바뀌었다. 측정 코드·음성·기준 토큰은 동일하다. ZIP 59개 항목의 CRC와 portable 23개 파일의 바이트 일치도 확인했다.

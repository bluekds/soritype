# Windows x64와 ARM64

기본 빌드는 공용 setup과 update, 각각의 portable을 만든다. 앱과 Python 1.5.0이 찾는 업데이트 이름은 `soritype-update-X.Y.Z.exe` 그대로다. 두 앱 모두 64 MiB 상한을 지키며 미리보기 버전은 정식 업데이트로 배포하지 않는다. Inno Setup 6.7.4의 `x64os or arm64`와 `IsArm64`로 실제 OS를 판정한다. x64 에뮬레이션 가능 여부는 사용하지 않는다. 사전 시험용 파일과 [Files] 대상은 같은 원본에서 가져오며, 임시 이름에만 아키텍처를 붙인다. ARM64는 CPU 전용으로 NVIDIA 페이지·탐지·준비·정리를 건너뛴다. 새 명시적 cuda 요청은 실패한다. Python 바로 가기와 Run 값에 남아 있는 --device cuda는 ARM64 전환 때만 cpu로 바꾼다. 사용자 지정 --model 경로는 유지하므로 해당 모델의 CPU 호환성은 확인해야 한다. 기존 경로만 종료하고 정답 시험 후에만 링크와 Run을 바꾼다. /relaunch=1 준비 대기와 복귀 조건은 STAGE4B와 같다.

## 빌드와 검사

작업 폴더에서 PowerShell로 실행한다. x64 호스트에 MSVC ARM64 빌드 도구·SDK와 Rust aarch64-pc-windows-msvc 표준 라이브러리가 필요하다. ARM64 VC 경로가 다르면 -ArmRedist로 Microsoft.VC143.CRT 디렉터리를 지정한다. 두 빌드 스크립트 모두 -Arch x64 또는 -Arch arm64를 지원한다. 단독판 설치 파일에는 아키텍처 접미사가 붙으며 check-packages.py에도 --arch x64 또는 --arch arm64를 준다.

```powershell
$w=$PWD.Path
$t="$w\.cache\tmp"
$env:TEMP=$env:TMP=$t
$env:CARGO_TARGET_DIR="$t\soritype-target"
Set-Location "$w\dist\soritype"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\test-logic.ps1
foreach($id in 'a','b'){
  $dir="$t\armbuild\$id"
  powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Out $dir
  if($LASTEXITCODE){throw 'build'}
  & "$env:ProgramFiles\Git\bin\bash.exe" "$w/scripts/run.sh" "$PWD/installer/check-packages.py" $dir 1.6.0-alpha.1
  if($LASTEXITCODE){throw 'package check'}
  Get-FileHash "$dir\soritype-*"
}
powershell -NoProfile -ExecutionPolicy Bypass -File rust\tests\snap-kit.ps1 -Packages "$t\armbuild\a"
```

release 시험이 일반 빌드 경로의 exe를 바꿀 수 있으므로 cargo test --release 뒤에는 build-release.ps1을 다시 거쳐 smoke를 실행한다. 두 타깃 모두 정적 CRT·경로 치환·/Brepro·PDB 파일명 처리와 금지 문자열 검사, dumpbin /headers 검사를 적용한다. 패키징 중 모든 exe·DLL의 PE machine을 직접 검사한다. check-packages.py는 portable의 바이트를 다시 검사하고 Inno 내부의 임시 이름·설치 경로·크기·SHA-256 레코드를 payload-아키텍처.json과 대조한다. IsArm64 조건에 연결된 파일과 자체 시험용 임시 파일의 데이터 인덱스까지 비교한다. x64 ZIP에 ARM64 PortAudio를 넣은 오류 주입 시험은 machine 검사에서 거부됐다.

## ARM64 원본

rust/arm-runtime.ps1에 PyPI 원본 URL과 wheel SHA-256을 고정했다. 빌드 캐시는 작업 폴더 .cache/tmp/armbuild에 둔다.

| 항목 | SHA-256 |
|---|---|
| onnxruntime 1.32.0 cp311 win_arm64 (16,027,290 B) | 23361cdf98afac352d10aa7d9e0a10ceaeb02d38430fb693c6eff370196db62d |
| onnxruntime.dll | D3587771474D96427CC5683FA49440127E928622A5E9DF0F3E24209AE1FC42AD |
| onnxruntime_providers_shared.dll | 130C624880CF5BBC5536202D59C842708C6E0482837409AD151CA9947D7BEEF1 |
| sounddevice 0.5.6 py3-none-win_arm64 (1,009,630 B) | c8ae19173e5f27f8c12d4b5eee2dbfe542cee125d591e663e0fb4dfb75246d45 |
| libportaudioarm64.dll → libportaudio64bit.dll (비 ASIO) | E39E95E95C0CB262C70CA4E676E440CF34BE5643FE5A31CDFE23E8AB6F1422CB |

ORT 코어와 shared의 dumpbin /dependents에 따라 ARM64 VC143.CRT에서 msvcp140.dll, msvcp140_1.dll, vcruntime140.dll을 쓴다. x64는 기존 4개를 유지한다.

## Snapdragon 확인

작업 폴더 .cache/tmp/arm64-check/arm64-check.zip을 쓰기 가능한 로컬 폴더에 완전히 풀고 run.cmd를 두 번 클릭한다. 인터넷 연결과 모델 다운로드·압축 해제를 위한 여유 공간 2 GB 이상을 권한다. 처음에는 공개 CPU 모델 약 560 MB를 받는다. 제출할 것은 results.txt 하나다. 실패 시 마지막 단계와 종료 코드를 확인한다. 모델과 임시 파일은 묶음 안에 둔다. 확인 후 압축을 푼 폴더를 지우면 된다. 훅·녹음·붙여넣기·설치는 하지 않는다.

- ARM64 portable로 --fetch, --self-test 3회(종료 0, CER ≤ 0.20), 개발용 snapprobe 기본과 8스레드, --list-devices 순이다. 장치 이름은 저장하지 않는다. 기본 인코더 스레드는 논리 코어 절반을 1~8로 제한한다. 12코어이면 6이고 디코더는 최대 4다.
- 공개 FLEURS ko_kr test 0~29의 16 kHz f32 PCM과 라벨만 사용한다. 5초는 0번 앞부분, 30초는 순서대로 이어서 자른다. 각 5회의 중앙값과 세션 준비·첫 무음 예열 시간을 ms로 기록한다. 예열·5초·30초 뒤 프로세스별 private WS, commit(바이트), 스레드 수를 기록한다. WMI 카운터를 읽지 못하면 private WS가 unavailable로 표시된다.
- x64 공개 int8 기준은 25/1,430자 오류(CER 1.7483%)다. 동일 PC에서 재실행한 기본·8스레드 모두 토큰 30/30이었다. 공백·문장부호를 제외한 문자 편집 거리의 합을 전체 기준 문자 수로 나눈다. 커널 차이로 토큰이 달라질 수 있어 CER 증감(%p)을 함께 본다. 30개 표본은 300문장 동등성 시험을 대신하지 않는다.
- ARM64 Windows 10·11에서 실제 설치·업데이트·제거와 마이크 동작은 별도 시험이다. 특히 Windows 10 ARM64에서 x64 에뮬레이션 없이 설치기·PowerShell 지원 스크립트·ORT·장치 열거가 모두 동작하는지 확인한다.

## 빌드 결과와 검증 범위

작업 폴더 .cache/tmp/armbuild/a와 b에 두 차례 빌드했다. 아래 네 파일은 각각 두 빌드와 run_checks4의 별도 출력에서 바이트 수와 SHA-256이 같았다. 공용 update는 직전 x64 전용 12,592,481 B에서 8,214,928 B 늘어 19.84 MiB이며 64 MiB 한도보다 46,301,455 B 작다.

| 배포 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.6.0-alpha.1-arm64.zip | 12304623 | 709DF074E13C031235E894E8D1D9A828BD704A3B33631DF704C64034DFBE7A84 |
| soritype-portable-1.6.0-alpha.1-x64.zip | 12862010 | EAEF175E016764A5063FFDB0AF980040C3000888113A82A7AF62A4BF375900BB |
| soritype-setup-1.6.0-alpha.1.exe | 20808528 | EB074ABEBDC0C076D438D49A60AD35766ECEB4DCD35E7250A1A2C38F6E5C4D5D |
| soritype-update-1.6.0-alpha.1.exe | 20807409 | ADF5B24161F583658CBDC1FA1C4580A697C1B4033DC74C504E284DC7C267A691 |

x64의 ORT는 기존 PyPI onnxruntime_gpu 1.32.0 cp312 win_amd64에서 가져온 CPU용 코어와 shared, PortAudio는 sounddevice 0.5.6 비 ASIO 파일이다. ARM64는 위 두 wheel을 사용했다. VC는 양쪽 모두 VS 2022 Redist 14.44.35112 Microsoft.VC143.CRT의 파일 버전 14.44.35208.0이다. ARM64 VC 파일은 dumpbin에서 AA64 ARM64X로 표시된다.

| 아키텍처 | 파일 | 바이트 | SHA-256 |
|---|---|---:|---|
| x64 | soritype.exe | 6968320 | 2BA4600324E9513FE2CA512E114B9DA67EFDAF5EB8DEA7787F0869D385F9A8B6 |
| x64 | libportaudio64bit.dll | 307712 | EC080194F01E4095C7FB43DBD7ED05AF922C5B34295056A9FF56782741D65481 |
| x64 | msvcp140.dll | 557648 | 8F141B4454FA78DB34BC1F28C571B4DA0E00CD2C43F7AD0E282F313036826AAE |
| x64 | msvcp140_1.dll | 35952 | 4D547DB5EB3AABFB1BBE25604C37FE1C253FBA3BF25FAE654D78D7CD44B7DD3D |
| x64 | onnxruntime.dll | 22056760 | BF15AEF3DBB3BF486596731C59D870F0F0F38FB2AE2A4071F4FD0755CA0B32CF |
| x64 | onnxruntime_providers_shared.dll | 21816 | 26531E1788DB4652DD47E8C4BF85F47A52C169FADB9C18CA25131F71B455C00B |
| x64 | vcruntime140.dll | 124496 | 0205071C36C17F1EFBD70178C852CB7D49985C484202752B8704B7AC6B184E60 |
| x64 | vcruntime140_1.dll | 49744 | 963E45EDD064545962E216C12D68071CED94DC8E11862A18F07F14EB2690A57C |
| arm64 | soritype.exe | 5423104 | 4F0E121018C3737E483DB285AD0482B97F1FCD2B5FA5DFC159C770B49046B3CF |
| arm64 | libportaudio64bit.dll | 293888 | E39E95E95C0CB262C70CA4E676E440CF34BE5643FE5A31CDFE23E8AB6F1422CB |
| arm64 | msvcp140.dll | 1372216 | EE918FDE07B3185554DF930E5247C38981476397FACE274A947DBD2F24EB2A52 |
| arm64 | msvcp140_1.dll | 50760 | 98866E1E7F6FD6C8E5E218BB91610423E0CEA9315212272C78053392F9925C8F |
| arm64 | onnxruntime.dll | 20798816 | D3587771474D96427CC5683FA49440127E928622A5E9DF0F3E24209AE1FC42AD |
| arm64 | onnxruntime_providers_shared.dll | 21304 | 130C624880CF5BBC5536202D59C842708C6E0482837409AD151CA9947D7BEEF1 |
| arm64 | vcruntime140.dll | 199200 | 052D409B2BA20BDF22196AEB27D97EB29B218CF4D0289E9204B958A2E072EF98 |

- run_checks4는 기존 출력 폴더를 지우지 않도록 새 임시 출력 경로를 사용했다. x64 기본 78개 통과(10개 기본 제외), settings_win32 1개(GDI/USER 17/7 유지), heavy 4개, fallback 1개 통과. 기본·전체 기능 clippy, fmt, build-release, smoke, test-logic, 설치기 컴파일, check-packages 모두 종료 0. Inno 경로와 해시 기록은 setup 35개, update 33개, portable x64 24개, ARM64 23개를 확인했다.
- run_checks4의 단순 금지 문자열 집계 1건은 공개 GitHub 소유자 이름의 부분 일치다. 두 exe에서 각각 ASCII 5곳이며 정해진 GitHub 릴리스 URL 두 접두사를 빼면 0곳이다. 두 exe와 ARM64 snapprobe 모두 check-paths.ps1의 UTF-8·UTF-16LE 검사를 통과했다.
- ARM64는 cargo clippy --locked --target aarch64-pc-windows-msvc --lib --bins --all-features -- -D warnings 통과. --all-targets는 테스트용 ring 0.17.14 빌드가 clang을 찾지 못해 미완료다. 배포 빌드는 이 의존성을 쓰지 않는다.
- 전달용 arm64-check.zip은 30,511,809 B, SHA-256 F9CCAFB51F5AB8D26249FA7783A3169869B7520200968604BDEF07A804CB58E3이다. 이 해시는 이번 전달본에만 해당한다. ZIP CRC와 59개 항목을 확인했다. ARM64 portable 원본 23개와 공개 PCM 30개의 바이트가 일치하며 나머지는 run.cmd, run.ps1, snapprobe.exe, 라벨·x64 토큰·고지 3개다. ARM64 snapprobe.exe SHA-256은 CE1623FB0324DC4658C9AF9947F17CB71159DA5666612AB29A205FDB850807EA이다. ARM64에서 실행한 측정값은 아직 없다.

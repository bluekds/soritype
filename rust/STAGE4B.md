> 패키지 표는 x64·ARM64 공용 설치기 기준이다. 이전 성능 측정은 x64 단독판 기록이다. 아키텍처별 검증 절차는 [ARM64.md](ARM64.md)를 따른다.


# 4b 설치기·빌드 검증

## 결과

Inno Setup 6.7.4, x64 Windows, 앱 패키지 1.6.1 기준이다. 실제 설치 기록은 b206a45 기준이며, 수정본(a4)은 다운로드 취소·첫 설정 창 표시·제거 실패 안내를 실제로 다시 확인했다. 1.6.1 정식 빌드는 코드 서명을 하지 않는다. 아래 실제 설치 시험은 이전 판의 기록이다.

공개 모델은 [4a의 고정 HF 커밋](STAGE4A.md)에서 익명으로 먼저 받는다. 실패하면 GitHub models-v2에서 처음부터 다시 받는다. 두 공급원에 같은 크기와 SHA-256을 적용한다. 취소 시 전환하지 않는다.

작업 폴더의 `.cache/tmp/armbuild/a9`과 `b9`에서 `-Arch both`로 빌드한 네 파일의 크기와 SHA-256이 각각 일치했다. 다른 PC에서의 클린 빌드는 미검증이다.

| 파일 | 바이트 | SHA-256 | 내장 파일 |
|---|---:|---|---:|
| soritype-portable-1.6.1-arm64.zip | 12,311,292 | F3515059DB62C0B04FCDB348593AC9BFF1F29A0FCE60A5D36ABE67288968CEB8 | 23 |
| soritype-portable-1.6.1-x64.zip | 12,868,411 | A36FA478742B64AB3B3D6151E9CB0AFAD4FA0C31DE5B2F960E9F8120E10F97EA | 24 |
| soritype-setup-1.6.1.exe | 20,821,476 | EDA9C4E53A1A1DBFAB3F9D83E4993D6C8D323D5C1649DB004AE7E6B2420ED315 | 35 |
| soritype-update-1.6.1.exe | 20,820,382 | 518ABF891EE304091343E513E4AE27F1A57170BD187F048F6052FE61FED67BD7 | 33 |

## 1.6.1

- x64에서 `--model`을 쓰고 `--runtime`을 생략하면 관리형 GPU 파일의 검증 캐시를 공유한다. 같은 크기의 DLL로 교체해도 다시 검사한다. GPU 라이브러리가 없고 장치를 생략하면 같은 모델을 CPU로 실행한다. 관리형 경로의 Driver::check를 통과할 때만 GPU 준비 방법을 한 번 알린다. 공개 gpu_int8을 임시 int8 폴더로 복사해 CPU 자체 시험에서 CER 0을 확인했다. `--device cuda`를 명시하면 인자 없이 한 번 실행하거나 `--runtime`을 지정하도록 안내하고 종료한다. CPU 모델(int8) 폴더에는 `--device cpu`를 쓴다.
- 포터블 교체가 중단돼 old에 파일이 남았을 때만 경로를 경고하고 보존한다. 빈 old와 게시가 끝난 단계는 경고 없이 정리한다. test-logic 직후 a9의 test-portable을 `*>`로 첫 실행부터 5회 연속 통과했다. 이전 실패 ZIP과 첫 파일은 정상이었다. 두 번째 항목에서 압축 해제 오류를 유도하자 예외가 기록되고 finally가 실행됐다. 이전 무출력 종료 원인은 미확인이다.

## 1.6.0 기록

- a6와 비교해 설치 경로는 그대로다. 양쪽 soritype.exe와 runtime의 paths.ps1, setup.ps1, 신규 설치의 기본 사전과 설치기 코드가 바뀌었다.
- 작업반장이 a6(b05ea8e)에서 Python 1.3.1을 거쳐 1.5.0으로 설치한 NVIDIA 환경을 확인했다. 1.5.0 실행 중 /SILENT /SP- /NOCANCEL /relaunch=1로 업데이트를 시작하고 0.7초 후 기존 앱을 닫자 8초 만에 종료 0과 Rust ready를 확인했다. .venv CUDA를 다운로드 없이 재사용했고 설정 창은 “1.6.0 · 음성 인식: GPU”였다. 오른쪽 Alt 설정과 사전 해시, 모델 파일 ID는 그대로였고 Run과 링크 두 개는 soritype.exe를 가리켰다. 제거 후 잔여물은 없었다.
- Python Run·링크의 --model 인자는 유지한다.
- 저장소 설치는 잠긴 파일의 추출·교체·복구를 재시도한다. 다음 실행에서 .portable- 뒤에 32자리 GUID가 붙은 임시 폴더를 정리하되 게시 완료 표시가 없는 old 백업은 남긴다.
- 공용 설치기의 내장 파일 수는 양쪽 아키텍처의 파일을 합산하고 공통 파일은 한 번만 센다. 업데이트에는 설치 표식 `soritype.install`이 추가되고 신규 설치에는 기본 사전과 루트 setup.cmd도 들어간다. portable에는 설치 표식이 없다. ASR 가중치·Python·GPU DLL·측정용 바이너리는 네 파일 모두에 넣지 않았다.
- `installer/check-packages.py`는 Inno 6.7 헤더의 CRC를 확인하고 LZMA 메타데이터를 풀어 목적지 문자열, 파일 수, 원본 크기와 SHA-256 레코드를 비교한다. 실행 파일의 실제 추출 동작은 따로 시험해야 한다. ZIP은 항목별 내용을 직접 읽어 대조했다. `payload-*.json`, `setup-list.txt`, `update-list.txt`, `*-build.log`는 검수용이므로 배포하지 않는다.
- `-Version 0.0.0` 거부, Rust `-UpdateOnly` 별도 컴파일과 목록 검사, Python `-Python -UpdateOnly` 빌드(1.5.0, 독립 검수 시 4,045,903 B)도 통과했다. Python 판은 재현 빌드 대상이 아니다. 업데이트 상한은 67,108,864 B다. Python 전체판 빌드는 이번에 실행하지 않았다.
- Rust 기본 78개, 재생 ID 75개, 기존 별도 6개와 manifest·기동 비용, GitHub 목록 GET 통과. 숨김 창 96/120/144/192 DPI 잘림 0, 타이머·창 1→0, GDI/USER 17/7→17/7. fmt, clippy 전체 기능, release 경로 검사, CPU·CUDA smoke 통과. 기록은 `.cache/tmp/answer4b/`에 있다.
- `installer/test-logic.ps1`은 가짜 경로(한글·공백·대괄호), 타 설치·인자 구별, 링크·Run 소유 판정과 옵션 변환(PowerShell), 실제 임시 GPU 하드 링크·교체·복구, 읽기 전용 파일·잠금 해제 후 재시도, 합성 모델 폴더와 ZIP, 두 번째 배치 실패 및 필수 파일 누락 시 보존을 확인했다. 실제 COM·레지스트리와 Pascal 코드를 실행한 시험은 아니다.
- GPU 단독 업데이트 경로는 별도 임시 폴더에서 4a의 공개 v1과 개발 DLL·라이선스 파일로 확인했다. 기존 라이브러리가 없으면 `--runtime-only reuse`가 종료 13과 `consent_required`를 반환했다. 임시 이전 버전 아래에 검증된 멤버를 연결하자 다운로드 없이 자식 CUDA 자체 시험 및 새 runtime 게시가 종료 0으로 완료됐다.

- 정답 검사 추가 전의 마무리 검수 N1~6에서 시험용 업데이트 `TEST-ONLY-no-ready-1.6.0-alpha.1.exe`(12,487,061 B, SHA-256 `B507D6214EFE64F7FACC34F8BAB2F92CA37A6ABA73E39F5D76256148F150A632`)를 별도로 컴파일했다. 일반 check-paths와 배포 출력 폴더 지정은 모두 거부됐다. test-logic으로 중단된 GPU 교체와 미완료 Commit을 복구했고 공간 검사 순서와 단일 확인 문구는 소스에서 검사했다. 당시 실제 공간 부족·제거 동작과 120초 대기는 미검증이었다.

## b206a45 실제 설치 시험과 후속 수정

- 개발 앱 실행 중 무인 설치는 5회 모두 다른 앱 종료를 안내했다. CPU 신규 설치는 int8만 받았고 Run·시작 메뉴 등록, 바탕 화면 링크 없음, 설정 창·트레이와 ready를 확인했다. 실행 중 무인 업데이트는 8초가 걸렸다. 모델 전송 없이 파일·Run을 유지했고 설정 창 없이 재시작해 ready에 도달했다.
- onnxruntime.dll 읽기 잠금 상태에서 업데이트를 취소하면 종료 5, 파일 5개의 해시와 Run·링크가 유지됐다. 제거 거절은 종료 1로 변경이 없었다. .cache 파일을 배타 잠금하면 제거가 실패했고 잠금 해제 후 무인 재시도로 정리됐다.
- NVIDIA 신규 설치는 약 2분이 걸렸다. gpu_int8만 받았고 CUDA DLL 로드와 전용 VRAM 1,032 MB를 확인했다. 무인 업데이트는 13초가 걸렸다. 전송 없이 onnxruntime_providers_cuda.dll 파일 ID가 유지됐고 .installer-* 잔여물이 없었다. 실행 중 제거에 성공했고 Run 내보내기는 시험 전과 같았다.
- 진행 중 창이 비활성화되던 문제는 진행 콜백에서 창을 활성화하고 기본 취소 버튼과 닫기를 같은 취소 처리로 연결해 수정했다. 첫 설정 창의 CPU 오표시는 엔진 준비 전 ‘준비 중’, 준비 후 실제 장치를 표시하도록 바꿨다. 제거 준비 오류는 로그와 메시지로 알리고 이후 링크·Run 정리 코드를 건너뛴다.
- 수정본(a4) 실제 확인: CPU 다운로드 중 ‘다운로드 취소’ 버튼과 창 닫기(X)가 각각 눌렸다. 둘 다 취소 문구를 표시하고 종료 7로 끝났으며 설치 폴더와 등록이 남지 않았다. NVIDIA 신규 설치 직후 첫 설정 창은 ‘음성 인식: GPU’를 표시했다. .cache 파일을 잠그고 제거하면 접두어 없는 안내 후 종료 1로 등록이 유지됐고, 잠금 해제 후 무인 재시도로 정리됐다. Run 내보내기는 시험 전과 같았다.
- 설치기에서 준비 단계 예외는 PrepareToInstall의 실패 문구로 반환한다. ssPostInstall에서 GPU 런타임 게시, 바로 가기 COM 작업, 자동 실행 등록에 실패하면 복구를 시도하고 PostFailed를 설정한다. 완료 페이지에서는 실행 상자를 숨기고 신규 설치·기존판 복귀·복구 실패를 구분해 안내한다. 업데이트 후 재실행이 ready 시간 초과 등으로 복귀해도 종료 코드는 5다.

## FLEURS 정답 확인

1초 무음 ASR과 Silero 512샘플 검사를 유지하고 공개 FLEURS ko_kr test 58번 전체 6.90초를 같은 세션에서 받아쓴다. 입력은 공개 비교 자료 `58.pcm`의 전체 110,400개 f32 샘플에 32,768을 곱하고 반올림·포화한 16 kHz mono signed PCM16LE다. `src/fleurs-ko-58.pcm`은 220,800 B, SHA-256 `C3142EFF0749298D8FB8DD03DBABBB3CF1D1C53505AF69490C5B0E1A71A54F5E`다. 출처와 CC BY 4.0 고지는 THIRD_PARTY_NOTICES.md에 있다.

기준은 공개 test.jsonl 59행의 “소방 구조 대원들이 결국 오후 11시 35분까지 불을 껐다.”다. 양쪽 문자열에서 유니코드 문자·숫자만 남기고 편집 거리를 기준 24자로 나눈다. CER ≤ 0.20은 4개 오류(16.67%)까지 허용하며 5개(20.83%)부터 거부한다. 모델별 표기 차이를 허용하되 빈 문자열과 “危危危…” 같은 반복 오인식을 차단하는 기능 점검이다. 11·35를 모두 한글로 바꾼 경우도 단위 시험에서 거부한다. 숫자 한 글자만 틀리는 오류나 전체 한국어 품질까지 검출하는 기준은 아니다.

0번 앞 5초는 발화가 잘리고 공개 모델 출력과 개인 모델의 차이가 31.25%여서 제외했다. 58번은 전체 발화이며 작업반장의 Python 사전 측정에서 공개 CPU·GPU, 개인 GPU의 CER이 모두 0이었다.

| Rust release 모델 | 횟수 | CER | 추가 검사 중앙값 | 전체 자체 시험 중앙값 |
|---|---:|---:|---:|---:|
| 공개 CPU int8 | 5 | 0 | 136.4 ms | 1,683 ms |
| 공개 CUDA gpu_int8 | 5 | 0 | 79.9 ms | 2,122 ms |
| 개인 GPU 모델(작업반장 측정) | 3 | 0 | 84.7 ms | 미측정 |

공개 모델은 CPU와 CUDA를 번갈아 새 프로세스로 실행했다. 추가 검사 시간은 무음과 Silero 직후부터 PCM 변환·인식·CER 산출까지의 answer_ms다. 전체 시간은 프로세스 실행부터 종료까지이며 설치기 증명 해시 계산은 제외했다. 원시 기록은 작업 폴더의 .cache/tmp/answer4b/bench.csv에 있다. smoke.ps1은 모델 사본의 어휘를 같은 길이의 X 목록으로 바꿔 추론이 성공해도 코드 6으로 끝나는지 확인한다.

저장소 루트에서 아래 명령으로 공개 모델을 다시 확인한다. $f와 CARGO_TARGET_DIR는 아래 빌드 절과 같이 지정한다.

```powershell
$env:CUDA_CACHE_DISABLE=1
1..5 | ForEach-Object {
    foreach ($d in 'cpu','cuda') {
        & "$env:CARGO_TARGET_DIR\release\soritype.exe" --self-test --device $d --runtime "$f\.cache\soritype-runtime\$d" --models "$pwd\models" | Out-String
        if ($LASTEXITCODE) {throw "self-test $LASTEXITCODE"}
    }
}
```

| --self-test 종료 코드 | 의미 |
|---:|---|
| 0 | 무음, Silero, 정답 확인 모두 통과 |
| 2 | 인자 오류 |
| 3 | DLL 또는 EP 초기화 실패 |
| 4 | 모델 로드 오류 |
| 5 | 추론 실행 실패 |
| 6 | 추론은 완료됐지만 정답 CER 초과 |

Inno는 CPU 사전 시험의 6만 내부 안내 번호 14로 바꿔 --fetch의 6(네트워크)과 구분한다. 1.5.0 전환은 [Files] 전에 멈추며 /relaunch=1이면 이전 앱을 다시 시작한다. GPU 준비·모델 받기의 자식 시험은 0만 성공하고 --fetch는 자체 시험 실패를 8로 보고한다. 실패 시 시험 증명은 만들지 않는다.

기존 provision은 공개 CPU, CPU 모델도 있는 GPU 설치, --model·--runtime 직접 지정, 설치기 증명 또는 캐시 적중 시 새 시험 프로세스를 띄우지 않을 수 있다. 설치판·portable·콘솔 모두 console::prepare가 실제 세션 예열 후 같은 정답 검사를 실행한다. GPU 실패 후 CPU 재시도도 독립적으로 검사하며 통과한 뒤에만 Hook::start, 출력 스레드, ready에 도달한다. 따라서 별도 프로세스 생략 시에도 실패한 세션의 글이 입력되지 않는다. ARM64 차단 분기는 추가하지 않았다. ARM64 실기와 실제 앱·설치기는 이번 시험에 포함하지 않았다.


## 검수 반영과 복구 범위

- **opus I1, M5~7, M14 / agy 중요 1·3**. 설치 표식이 남은 등록 경로라면 exe가 격리된 상태에서도 업데이트한다. 경로까지 사라졌으면 전체 setup으로 빈 폴더에서 시작한다. 다른 파일이 든 미확인 폴더는 거부한다. CPU 자체 시험과 앱 ready 대기에는 각각 120초를 준다. [Files] 시작부터 기존 설치 전체에 대해 빌드 때 생성한 대상 목록으로 복구한다. 기존 파일은 백업에서 되돌리고 원래 없던 파일은 지운다. 표식·Silero·고지·지원 스크립트·시험 기록도 포함한다. 변경한 링크만 원본 바이트로 되돌리고 Run 값과 부재도 복구한다. 복구 오류는 기록하고 혼합된 앱을 실행하지 않는다. 신규 설치의 첫 실행 실패는 설치 완료와 앱 시작 실패를 나눠 안내한다. 강제 전원 차단과 Inno 자체 제거 등록 이력까지 되감는 기능은 없다.
- **opus I2 / agy 중요 2**. 다운로드 직전과 [Files] 진입 전에 tmp와 app 볼륨의 여유 공간을 검사한다. 기존 설치분은 이미 가용량에서 빠져 있다. 각 위치 기본 96 MiB에 새 모델이면 임시 1,280 MiB(압축·해제), 최종 640 MiB를 더한다. 신규 GPU 또는 download 동의 시 추가로 임시 2,432 MiB(wheel·DLL), 최종 1,408 MiB(복사 대체 포함)를 잡는다. 같은 볼륨은 합산하고 두 번째 검사 때 이미 점유한 임시 다운로드분은 다시 더하지 않는다. 기존 GPU의 reuse 단계와 그 뒤 파일 복사는 기본량만 검사한다. 종료 13 후 download 동의 시 큰 용량을 다시 검사한다. Rust도 모델·wheel을 받기 전에 잔여량을 검사하고 부족하면 9로 끝난다.
- **opus I3 / agy 사소 3**. 이전 runtime이 없어도 재사용 후보 탐색을 계속한다. GPU 폴더를 같은 볼륨에서 파일별 하드 링크로 구성하고 실패하면 복사한다. 같은 버전 재설치 백업은 게시 실패 때 되돌린다. 이전 게시가 중단되면 남은 .installer-new를 지우고 현재 폴더가 없을 때 .installer-old를 복구한다. 현재 폴더가 있으면 미완료 Commit을 정리한다. 설치판에서 CPU·GPU 어느 쪽이든 글 입력에 성공하면 저우선 스레드에서 구버전 관리형 GPU 폴더와 그 뒤 빈 버전 폴더만 정리한다. 현재 버전은 보존한다.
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
- 첫 이전은 기존 Python 환경과 도구를 보존한다. 기존 소유 링크만 exe로 바꾸고 작업 폴더는 유지하며 아이콘은 soritype.exe,0으로 지정한다. 삭제한 링크나 비어 있던 Run은 복원하지 않는다. 자동 재시작은 인자 없이, 수동 설치 후 실행 선택 시에만 --show-settings로 시작한다. 새 manual-reset 이벤트를 만들지 못하거나 자식이 종료되거나 120초를 넘기면 해당 자식만 정리하고 이전 실행 경로로 돌아간다. Rust 재업데이트는 이전 exe와 기본 DLL 및 지원 파일의 임시 사본도 사용한다. Inno 등록 버전과 전체 설치 이력을 되감지 않는다. `rust/src/job.rs`는 설치본에서 비어 있지 않은 pasted·typed 첫 성공에만 `runtime/<버전>/dictation-ok` 빈 파일을 만든다.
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
$out="$env:TEMP\armbuild\a9"
$ver='1.6.1'
powershell -NoProfile -ExecutionPolicy Bypass -File installer\test-logic.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Arch both -Version $ver -Out $out
if ($LASTEXITCODE) { throw 'build failed' }
& "$env:ProgramFiles\Git\bin\bash.exe" "$f/scripts/run.sh" "$pwd/installer/check-packages.py" $out $ver
$second="$env:TEMP\armbuild\b9"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Arch both -Version $ver -Out $second
if ($LASTEXITCODE) { throw 'second build failed' }
& "$env:ProgramFiles\Git\bin\bash.exe" "$f/scripts/run.sh" "$pwd/installer/check-packages.py" $second $ver
foreach ($file in Get-ChildItem -LiteralPath $out -Filter 'soritype-*') {
    if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath (Join-Path $second $file.Name)).Hash) {throw $file.Name}
}
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -Version $ver -UpdateOnly -Out "$env:TEMP\answer4b\update"
& "$env:ProgramFiles\Git\bin\bash.exe" "$f/scripts/run.sh" "$pwd/installer/check-packages.py" "$env:TEMP\answer4b\update" $ver --update-only
powershell -NoProfile -ExecutionPolicy Bypass -File installer\test-portable.ps1 -Out $out
```

Rust 회귀 검사는 `rust/STAGE4A.md`의 재실행 블록을 따른다. 측정용 빌드 후 배포 빌드를 다시 만들어야 한다. --ignored는 문서에 지정한 대상에 한정한다.

## 실제 시험 절차 (N1)

### 내일 필수 묶음 · 약 2~2.5시간

100 Mbps·NVMe에서 준비 15분, CPU 25분, GPU 25분, Python 1.5.0 직행 30분, 잠금·제거와 정리 30~50분을 잡는다. 구판 전체 설치 파일을 미리 준비한다. 각 유형은 같은 계정에서 한 번에 하나만 진행한다. 아래 명령은 설치·제거, 실제 단축키 훅과 시작 메뉴·레지스트리 변경을 수반한다. 사용자와 정한 시간에만 실행한다. 키 주입·녹음·붙여넣기는 이 묶음에 없다.

| 같은 계정의 위험 | 예방과 원복 |
|---|---|
| 개발 앱 mutex | 첫 사례만 켜 둔다. 이후 트레이로 종료하고 마지막에 원래 run_dictate.cmd를 다시 실행한다. |
| 같은 AppId 및 제거 이력 | InstallLocation이 정확히 해당 시험 폴더일 때만 제거한다. 유형마다 제거 키·Run·링크가 모두 없어야 다음으로 넘어간다. |
| 자동 실행 | 무인 신규 설치는 /MERGETASKS="!autostart,!desktopicon"을 준다. 재부팅·로그아웃을 피하고 인자 시험의 Run은 제거 직후 다시 조회한다. |
| 시작 메뉴·바탕 화면 | 시험 폴더 안의 대상을 가리키는 링크만 제거한다. |
| 키 훅·클립보드 | ready 대기 중 키보드와 마이크를 사용하지 않는다. 확인 후 시험 앱은 트레이로 종료한다. |
| ready 이벤트 | 별도 핸들은 finally에서 닫는다. 이전 시험 프로세스를 남기지 않는다. |
| 정션 | 대상은 시험 루트 아래 junction-target으로 한정하고 링크 자체만 해제한다. |
| 공간 | 설치·임시 볼륨 여유 10 GB 이상 권장. 전체 GPU 설치와 구판을 겹치지 않는다. |
| 등록 정보 복구 | Run·Uninstall을 먼저 내보낸다. 전체 reg 파일을 일괄 병합하면 다른 앱의 변경도 되돌리므로 대조용으로만 둔다. |

#### 준비 및 공통 명령

일반 권한 Windows PowerShell 한 창에서 실행한다. <작업 폴더>는 finetune 폴더다. 현재 원복 목표는 **제거 키, Run의 soritype 값, 시작 메뉴·바탕 화면 링크 모두 없음**이다. 사전 조회가 다르면 중단하고 별도 계정 또는 VM에서 진행한다. 이때 패키지는 시험 계정이 읽을 수 있는 위치에 복사하고 시험 폴더는 그 계정의 쓰기 가능한 위치에 둔다.

```powershell
$ErrorActionPreference='Stop'
$f=(Resolve-Path '<작업 폴더>').Path
$dev="$f\dist\soritype"
$t="$f\.cache\tmp\install-test"
$b="$t\backup"
$logs="$t\logs"
New-Item -ItemType Directory -Force -Path $b,$logs | Out-Null
$pkg="$f\.cache\tmp\armbuild\a9"
$setup="$pkg\soritype-setup-1.6.1.exe"
$update="$pkg\soritype-update-1.6.1.exe"
$legacy="$t\packages\soritype-setup-1.5.0.exe"
$cv='Software\Microsoft\Windows\CurrentVersion'
$uk="HKCU:\$cv\Uninstall\{6C1E2B7A-4F0D-4C8E-9B3A-50524F494E54}_is1"
$rk="HKCU:\$cv\Run"
$links=foreach($k in 'Programs','DesktopDirectory'){
    Join-Path ([Environment]::GetFolderPath($k)) 'soritype 받아쓰기.lnk'
}
function Assert-SoriClean {
    if ((Test-Path -LiteralPath $uk) -or
        ((Test-Path -LiteralPath $rk) -and ((Get-Item $rk).GetValueNames() -contains 'soritype')) -or
        ($links | Where-Object {Test-Path -LiteralPath $_})) {throw '제거 키·Run·링크 확인 필요'}
}
Assert-SoriClean
foreach($key in 'Run','Uninstall'){
    if(Test-Path "HKCU:\$cv\$key"){
        reg.exe export "HKCU\$cv\$key" "$b\$key.reg" /y
        if($LASTEXITCODE){throw '백업 실패'}
    }
}
Get-PSDrive -PSProvider FileSystem
Get-FileHash -LiteralPath $setup,$update,$legacy
function Invoke-SoriCase($exe,$tag,$options) {
    $line=$options+' /LOG="'+$logs+'\'+$tag+'.log"'
    $p=Start-Process -FilePath $exe -ArgumentList $line -PassThru
    $p.WaitForExit()
    "$tag exit=$($p.ExitCode)"
}
function Assert-SoriLocation($dir) {
    $where=(Get-ItemPropertyValue -LiteralPath $uk -Name InstallLocation).TrimEnd('\')
    if ($where -ne $dir -or $dir -notin "$t\cpu","$t\gpu","$t\py") {throw '시험 경로 불일치'}
}
function Undo-SoriCase($dir,$tag) {
    Assert-SoriLocation $dir
    Invoke-SoriCase "$dir\unins000.exe" $tag '/VERYSILENT /SUPPRESSMSGBOXES'
    Assert-SoriClean
}
function Test-SoriReady {
    $h=[Threading.EventWaitHandle]::OpenExisting('Local\soritype_ready')
    try {if (!$h.WaitOne(0)) {throw 'ready 실패'}} finally {$h.Dispose()}
}
$silent='/VERYSILENT /SP- /SUPPRESSMSGBOXES /MERGETASKS="!autostart,!desktopicon"'
$upArgs='/SILENT /SP- /NOCANCEL /relaunch=1 /MERGETASKS="!autostart,!desktopicon"'
```

구판은 실제 정식 1.5.0 전체 파일을 위 $legacy 위치에 두고 출처와 크기를 대조한다. 백업에는 다른 프로그램 정보도 있으므로 외부에 공유하지 않는다. 각 실행 직후 종료 코드와 로그를 검사한다. 정상 설치는 0이어야 하며 준비 실패 복귀 여부는 코드 외에 파일과 링크까지 확인한다.

#### 1. 다른 사본 중단 → 개발 앱 종료

```powershell
$d="$t\mutex"
Invoke-SoriCase $setup mutex ($silent+' /DIR="'+$d+'"')
Assert-SoriClean
```

개발 앱이 켜진 상태에서 다른 앱 종료 안내와 설치 중단, 모델 전송 없음, 개발 트레이 유지가 정상이다. 예기치 않게 설치되면 다음 단계로 넘어가지 말고 아래 공통 원복을 따른다. 이제 개발 앱을 트레이에서 종료한다. 이후 중단하더라도 마지막 개발 앱 재실행까지 마친다.

#### 2. CPU 기본·취소 → Rust CPU 업데이트 → 파일 잠금·제거 재시도

```powershell
$d="$t\cpu"
Invoke-SoriCase $setup cpu-cancel ('/DIR="'+$d+'"')
Assert-SoriClean
Invoke-SoriCase $setup cpu-new ('/DIR="'+$d+'"')
Assert-SoriLocation $d
Test-SoriReady
```

첫 실행은 CPU 받기 중 취소 후 마법사도 닫는다. 로그와 진행률, 취소 7, 폴더가 없거나 비었는지 확인한다. 두 번째는 CPU 기본값, 자동 실행 켬·바탕 화면 끔, 실행 선택으로 설정 창과 트레이, int8만 설치, Silero·고지를 확인한다. 앱을 트레이로 종료한다.

```powershell
Invoke-SoriCase $update cpu-update $upArgs
Test-SoriReady
```

모델 전송이 없고 설정 창이 열리지 않아야 한다. 시험 앱을 트레이에서 종료한 다음 실행한다. 잠금은 읽기 공유만 허용해 사전 백업은 되지만 [Files] 덮어쓰기는 실패하게 한다.

```powershell
$files=@("$d\soritype.exe","$d\soritype.install","$d\runtime\onnxruntime.dll","$d\replacements.txt",$links[0])
$before=Get-FileHash -LiteralPath $files
$lock=[IO.File]::Open("$d\runtime\onnxruntime.dll",'Open','Read','Read')
try {Invoke-SoriCase $update cpu-lock '/SP-'} finally {$lock.Dispose()}
Compare-Object $before (Get-FileHash -LiteralPath $files) -Property Path,Hash
Assert-SoriLocation $d
```

잠금 오류에서 **중단**을 고른다. 로그에서 [Files] 진입 후 중단을 확인하고 해시 차이가 없고 Run·링크가 유지되는지 본다. 같은 버전이라 실패가 나지 않으면 다른 버전으로 나중에 다시 시험한다. 이어 제거기를 열어 안내가 한 번인지 보고 먼저 취소한다. 그다음 시험 캐시를 잠그고 제거에 동의한 뒤 잠금을 풀고 재시도한다.

```powershell
Invoke-SoriCase "$d\unins000.exe" remove-cancel '/NORESTART'
Assert-SoriLocation $d
New-Item -Type Directory -Force "$d\.cache" | Out-Null
$lock=[IO.File]::Open("$d\.cache\locked.test",'CreateNew','Write','None')
try {Invoke-SoriCase "$d\unins000.exe" remove-lock '/NORESTART'} finally {$lock.Dispose()}
Undo-SoriCase $d remove-retry
```

#### 3. NVIDIA 기본 → Rust GPU 재사용 → 일반 제거

```powershell
$d="$t\gpu"
Invoke-SoriCase $setup gpu-new ('/DIR="'+$d+'"')
Assert-SoriLocation $d
Test-SoriReady
$dll="$d\runtime\1.6.1\win-x64-gpu\onnxruntime_providers_cuda.dll"
fsutil.exe file queryfileid $dll
```

수동 NVIDIA 선택과 전송에 동의한다. gpu_int8만 설치되고 설정에서 GPU 사용을 확인한 뒤 트레이에서 종료한다.

```powershell
Invoke-SoriCase $update gpu-update $upArgs
Test-SoriReady
fsutil.exe file queryfileid $dll
Get-ChildItem -Force "$d\runtime\1.6.1"
```

같은 NTFS 볼륨에서는 재사용 DLL의 ID 유지, 추가 전송·설정 창·.installer-old·.installer-new 없음이 정상이다. 트레이로 종료한 다음 일반 제거한다.

```powershell
Assert-SoriLocation $d
Invoke-SoriCase "$d\unins000.exe" gpu-remove '/NORESTART'
Assert-SoriClean
```

#### 4. 1.5.0 인자 있는 링크와 Run → Rust 직행

```powershell
$d="$t\py"
Invoke-SoriCase $legacy py-new ($silent+' /DIR="'+$d+'"')
Assert-SoriLocation $d
$sh=New-Object -ComObject WScript.Shell
$l=$sh.CreateShortcut($links[0])
if(!$l.TargetPath.StartsWith("$d\",[StringComparison]::OrdinalIgnoreCase) -or !$l.Arguments.Contains('dictate.py')){throw '시험 링크 아님'}
$l.Arguments+=' --device cpu --type'
$l.Save()
if(!(Test-Path -LiteralPath $rk)){throw 'Run 키가 없어 중단'}
if((Get-Item $rk).GetValueNames() -contains 'soritype'){throw '예상 밖의 기존 Run'}
New-ItemProperty -LiteralPath $rk -Name soritype -PropertyType String -Value ('"'+$l.TargetPath+'" '+$l.Arguments)
$files=@("$d\replacements.txt","$d\models\int8\encoder.onnx","$d\models\int8\decoder.onnx")
$before=Get-FileHash -LiteralPath $files
Invoke-SoriCase $update py-direct $upArgs
Test-SoriReady
Compare-Object $before (Get-FileHash -LiteralPath $files) -Property Path,Hash
$sh.CreateShortcut($links[0]) | Select-Object TargetPath,Arguments,WorkingDirectory,IconLocation
. "$dev\installer\runtime\paths.ps1"
Get-SoriRunValue $rk
```

구판 설치 중 인터넷 연결과 패키지 설치 종료를 확인한다. 구판 설치기와 새 앱이 같은 위치에 있고 모델 재전송과 차이가 없으며 링크·Run 모두 시험 exe와 --device cpu, --type을 가리켜야 한다. 설정 창은 자동으로 열리지 않는다. 구판 .venv와 .python이 보존되는지 확인한다. 시험 앱 종료 후 원복한다. 실제 uv 정션의 경계·잠금 변형은 나중 묶음에서 추가 확인한다.

```powershell
Undo-SoriCase $d py-remove
```

#### 공통 원복과 개발 앱 재시작 · 중단해도 필수

시험 앱을 트레이에서 종료하고 해당 시험 폴더의 제거기를 우선 쓴다. 잠금이 있으면 해제한 뒤 다시 실행한다. 다음은 제거기가 실패해 잔여 등록만 정리할 때의 명령이다. $d는 직전 사례에서 사용한 정확한 경로다. 다른 앱의 등록이나 시험 경계 밖 파일은 그대로 둔다. 재설치·재시도가 필요하면 수동 등록 정리 전에 마친다.

```powershell
if ($d -notin "$t\mutex","$t\cpu","$t\gpu","$t\py"){throw '시험 경계 밖'}
if (Test-Path -LiteralPath $uk) {
    $loc=(Get-ItemPropertyValue -LiteralPath $uk -Name InstallLocation).TrimEnd('\')
    if ($loc -ne $d) {throw '다른 설치'}
    Remove-Item -LiteralPath $uk -Recurse
}
. "$dev\installer\runtime\paths.ps1"
$line=Get-SoriRunValue $rk
if ($line -and (Test-SoriRun $d $line)){Remove-ItemProperty -LiteralPath $rk -Name soritype}
$sh=New-Object -ComObject WScript.Shell
foreach ($p in $links) {
    if(Test-Path -LiteralPath $p){
        $l=$sh.CreateShortcut($p)
        if (Test-SoriRun $d ('"'+$l.TargetPath+'" '+$l.Arguments)){Remove-Item -LiteralPath $p}
    }
}
```

모든 시험 종료 시 잔여 시험 프로세스가 없고 등록 세 항목이 없는지 확인한다. 수동 정리 후에도 시험 폴더에 사본이 남으면 로그와 백업을 보존하고 정션을 확인한 뒤 해당 시험 폴더만 정리한다. 아래 복귀 명령은 오류가 났어도 생략하지 않는다. 개발 앱이 이미 켜져 있는 첫 사례 중단 때만 중복 실행을 피한다.

```powershell
try { Assert-SoriClean } finally {
    Push-Location $dev
    try { & .\run_dictate.cmd } finally { Pop-Location }
}
```

개발 앱의 원래 트레이와 준비 안내를 확인한다. 예상과 다른 항목은 백업과 대조하고 남의 값은 바꾸지 않는다.

### 나중 묶음 · 전체 사례 합계 약 4~6시간

위 준비 블록과 같은 세션에서 각 유형을 독립적으로 설치한다. 시험 앱을 종료한 뒤 매번 Undo-SoriCase와 공통 원복으로 끝낸다.

- **공간 부족**. 관리자 권한으로 준비한 소형 VHD가 필요하다. 별도 계정이나 VM에서 임시·설치 볼륨을 같게, 다시 다르게 두고 CPU·GPU 신규 설치를 반복한다. 다운로드 전과 파일 복사 전 필요량 표시를 확인한다. 기존 GPU reuse는 기본 96+96 MiB만 검사하고 종료 13 뒤 수동 download 동의 시 추가 검사하는지 본다. VHD는 시험 뒤 분리한다.
- **제거 경계**. 실제 1.5.0 uv 환경과 260자 초과 경로, 읽기 전용, 지원 스크립트 부재, 타 설치 링크와 Run을 각각 시험한다. 정션은 아래처럼 시험 안쪽의 별도 대상만 사용한다. 제거 후 keep.txt와 타 설치 항목이 살아 있어야 한다.
- **추가 설치·전환**. CPU 무인 설치와 수동 실행 미선택, 지원하지 않는 GPU와 실패 후 CPU 동의, 잘못된 /DIR, Run 없음·Run만 있음, setup으로 이전, exe 격리·등록 폴더 삭제, GPU DLL 누락 무인 중단과 수동 동의, vocab.json 누락 시 [Files] 진입 전 복귀, Python과 Rust 각각 파일 복사 중 취소를 시험한다. 별도 사용자 동의 후에만 CPU·GPU 받아쓰기 성공 전후의 구버전 정리와 현재 버전 보존을 확인한다.

```powershell
$d="$t\cpu"
Invoke-SoriCase $setup later-cpu ($silent+' /DIR="'+$d+'"')
Assert-SoriLocation $d
New-Item -Type Directory -Force "$t\junction-target","$d\.cache" | Out-Null
Set-Content -LiteralPath "$t\junction-target\keep.txt" -Value 'keep'
New-Item -ItemType Junction -Path "$d\.cache\external" -Target "$t\junction-target"
Get-ChildItem -LiteralPath $d -Recurse -Force -Attributes ReparsePoint
Undo-SoriCase $d later-junction
Get-Content -LiteralPath "$t\junction-target\keep.txt"
```

#### ready 시간 초과 시험 전용 빌드

배포와 다른 Cargo 프로필과 폴더를 쓴다. 저장소 루트에서 다음을 실행한다. -InstallTest는 -UpdateOnly만 허용하고 -Out을 거부한다. 별도 검사 모드에서는 시험 표식이 반드시 있어야 하고 일반 check-paths.ps1은 표식이 있으면 실패한다. 이 파일은 배포하지 않는다.

```powershell
Set-Location $dev
$env:CARGO_TARGET_DIR="$f\.cache\tmp\soritype-target"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build.ps1 -InstallTest -UpdateOnly
if ($LASTEXITCODE) {throw '시험 빌드 실패'}
$testUpdate="$t\packages-no-ready\TEST-ONLY-no-ready-1.6.1.exe"
powershell -NoProfile -ExecutionPolicy Bypass -File rust\tests\check-paths.ps1 -Exe "$env:CARGO_TARGET_DIR\install-test\soritype.exe" -Workspace $f
if (!$LASTEXITCODE) {throw '배포 차단 실패'}
```

격리 시험 때만 이어서 실행한다. 시험판도 실제 훅이 동작하므로 120초 동안 단축키와 마이크를 사용하지 않는다.

```powershell
$d="$t\cpu"
Invoke-SoriCase $setup timeout-base ($silent+' /DIR="'+$d+'"')
Assert-SoriLocation $d
$before=Get-FileHash -LiteralPath "$d\soritype.exe","$d\runtime\onnxruntime.dll",$links[0]
Invoke-SoriCase $testUpdate timeout $upArgs
Compare-Object $before (Get-FileHash -LiteralPath "$d\soritype.exe","$d\runtime\onnxruntime.dll",$links[0]) -Property Path,Hash
```

120초 뒤 설치기가 시작한 자식만 종료되고 이전 버전이 다시 실행되며 설치기가 코드 5로 끝나는지 확인한다. Run 부재, 해시 차이 없음, 백업·임시 폴더 정리를 확인한다. 제거 등록 버전은 바뀔 수 있다. 이전 앱을 트레이로 종료하고 아래 명령 뒤 공통 원복을 따른다.

```powershell
Undo-SoriCase $d timeout-remove
```

## 4b-2 저장소 전환

저장소 setup.cmd는 installer/portable.json의 크기와 해시를 검사한다. -Arch both 전체 빌드에서만 이 파일을 갱신한다. 로컬 ZIP 시험과 Python 도구는 [고급 안내](../docs/ADVANCED.md)를 참고한다. 4b-1 당시의 -Python 분기는 삭제했고 Python 앱을 빌드하려면 v1.5.0 태그를 쓴다.

## 다음 판

- 1.5.0의 .venv·.python·루트 setup.ps1 등은 복귀와 개인 도구 보존을 위해 남긴다. gpu.rs의 reuse는 검증된 .venv DLL을 하드 링크로 연결하고 실패하면 복사한다. paths.ps1의 게시 단계도 같은 방식이다. 하드 링크는 원본 이름을 지워도 남고 공유 중인 용량은 반환되지 않는다. 새 런타임의 독립 실행과 받아쓰기 성공, 복귀 불필요, 설치기 소유 및 사용자 변경 여부를 확인한 뒤 정리해야 한다.
- python-tools.ps1의 irm … | iex는 선택 도구 설치 경로다. 별도 버전 고정·무결성 검사와 기존 Python 환경 호환 시험을 거쳐 교체한다.
- 첫 progress 전에는 취소 버튼 처리가 늦어진다. 준비 작업을 나누고 자식 회수와 임시 파일 정리가 보장되는 지점에 취소 처리를 추가한다.

## 1.7.0 모델 크기 선택

표준은 기존 Cohere int8 또는 gpu_int8을 사용한다. 경량은 Cohere q4-128-a4(int4), 초경량은 Moonshine tiny-ko fp32(moonshine_tiny)다. 작은 두 모델은 CPU 전용이다. 표준의 개인 모델과 장치 인자는 크기를 바꿀 때 유지한다. 크기를 고른 뒤 적용을 누르면 검사하고, 받을 파일이 있을 때만 용량과 받기 버튼을 표시한다. 준비와 자체 시험 뒤 저장하고 기존 재시작 절차를 사용한다.

Moonshine은 시작 토큰 포함 초당 16토큰까지 생성한다. 24초를 넘을 때만 8~24초 사이의 가장 긴 쉼에서 나눈다. 끝에 최소 3초를 남긴다. 각 조각의 20 ms 프레임 에너지 중 네 번째로 큰 값을 기준으로 삼는다. 4프레임 미만만 소리가 있으면 건너뛴다. 분할한 조각과 0.5초 이상인 고정 잡음 후보(부호 전환율 1/3 이상)에만 기준의 40% 미만인 프레임이 2개 이상인지 확인한다. 짧은 단일 발화에는 음량 변화 조건을 적용하지 않는다. UTF-8이 불완전한 바이트는 버린다. 10초 초과 입력에서는 인코더 실행 후 CPU 메모리 아레나 축소를 요청한다. 표준과 경량의 분할 규칙은 바꾸지 않았다.

### FLEURS 한국어 test300

Python fp32 기준 구현에서 EOS로 끝난 원음 299개는 Rust 무분할 출력과 299/299 일치했다. 0부터 센 21번은 Python의 초당 13토큰 상한에 걸려 동등성 검사에서 제외했다. 모든 CER의 분모는 공백과 기호를 제외한 14,049자다. VAD는 앱과 같은 regions·indices로 앞뒤만 잘랐다. 인접 쌍은 원음 0+1, 2+3 순으로 붙였다. 각 칸은 CER / 깨진 문자 수 / 무분할 대비 꼬리 추가 발화 수다.

| 입력 | 무분할 | 14초 | 24초 |
|---|---:|---:|---:|
| 원음 300개 | 8.78% / 0 / 0 | 10.27% / 0 / 35 | 8.78% / 0 / 0 |
| VAD 적용 300개 | 8.61% / 0 / 0 | 8.67% / 0 / 0 | 8.61% / 0 / 0 |
| 인접 150쌍 | 11.22% / 0 / 0 | 10.12% / 0 / 16 | 9.54% / 0 / 0 |

세 정책에 초당 16토큰과 바이트 처리를 공통 적용했다. 분할한 조각은 같은 에너지 기준으로 검사했다. 꼬리는 공백·기호를 없앤 무분할 출력의 마지막 8자 뒤에 원문 말끝에 없는 내용이 붙은 경우다. 이 검사는 모든 인식 오류를 찾아내지는 않는다.

24초 정책을 선택했다. 세 집합 모두 14초보다 오류가 적었고, 인접 쌍은 무분할보다 236자 줄었다. 원음은 무분할보다 오류가 한 글자 늘었다. 무분할이 두 번째 발화를 통째로 놓친 쌍이 있어 추가된 부분의 첫 4자가 원문에 있는 경우는 꼬리에서 제외했다. 14초 비교군은 짧은 무음 꼬리가 따로 생겨 잡음이 발화로 인식될 수 있다. 앱은 꼬리에 최소 3초를 남긴다.

CPU 4스레드 release에서 첫 발화 앞 5초를 모델별 3회 예열한 후 20회 처리한 중앙값은 표준 102.03 ms, 경량 189.26 ms, 초경량 106.37 ms다. 표준과 경량은 직전 수치이며 이번에는 초경량 수치를 갱신했다. 경량은 직전 300개 비교에서 617/14,049(4.39%)였다. test300·light300·latency_5s 시험은 작업 폴더 .cache/tmp/models-v3의 팩과 16 kHz f32le 원음 0.pcm~299.pcm, ko.jsonl(행마다 [참조, Python 출력])을 읽는다. 결과는 TEMP에 쓴다.

### 작은 말소리 회귀 시험

rust/tests/fixtures/moonshine.rs는 엔진 시험 모듈에서 읽는다. opus3_floor에서 FLEURS 첫 60개를 세 개씩 이어 VAD로 자른 24초 초과 19건씩을 비교했다. 원래 크기·×0.3·×0.1에서 CER 8.65%·9.41%·21.22%, 첫 발화 뒤에 300 ms 큰 소리를 넣은 ×0.3·×0.1에서는 42.91%·64.06%였다. 다섯 조건 모두 건너뛴 조각은 없고 필터를 끈 결과와 CER가 같았다. 단일 ×0.1 입력 60개도 두 방식 모두 빈 결과 0개, CER 20.92%였다.

agy_quiet에서 1번 뒤의 130·170·204번, 큰 소리 뒤 ×0.25 발화, 타건음 뒤 130번, 220 ms 발화를 인식했다. 0.25·0.5·1초 무음과 1초 잡음은 빈 결과였다. opus2_short는 .cache/tmp/r170-opus-tmp/short의 w0~w7.wav를 네 음량으로 시험해 32개 모두 무음 필터를 끈 결과와 일치했다.

### 검증

cargo test --locked 95개 통과, 18개 기본 제외. Win32 설정 창 시험은 96·120·144·192 DPI에서 잘림 0, GDI/USER 17/7 유지. local_packs, clippy --locked --all-targets 및 --all-features 추가 구성(-D warnings), fmt --check, test-logic과 test-portable(a12)이 통과했다. a12와 b12을 각각 -Arch both로 빌드해 네 배포 파일의 바이트 일치와 portable.json의 일치를 확인했다. check-packages.py는 양쪽 모두 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다. ARM64 실기 시험은 별도다.

### models-v3

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| int4.zip | 293394026 | DF611F7905CF89B21506A06FCB14B189274498B205288B9E28D68A4486653EA4 |
| moonshine_tiny.zip | 101314719 | 4D804ED680AB5151759F4B69B3325681E3E223E5D72CCAD9FAACF0E7A6779367 |

### 배포 파일

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.7.0-arm64.zip | 12356061 | 459532AF4199E579D22E3B8414803F9BA1C1FD806410F0EE01139FC564F5B41A |
| soritype-portable-1.7.0-x64.zip | 12917533 | 5C00A8100C4363327A670DCE14510EBF45D03582B450483F50AC128236718F8E |
| soritype-setup-1.7.0.exe | 20895291 | 2D349708A7485FAEEE1E8B643FA73A0CCB4D7FC4E7A404A96B275F15340727A7 |
| soritype-update-1.7.0.exe | 20894224 | B2FAAD6B75EC127B2A3031F1AD7C528BA6093BC85C5523F60FB85E714DC7FF71 |

## 1.8.0 설정 창

시안 A에 따라 상단 네 탭을 유지하고 회색 바탕에 흰 카드와 굵은 소제목을 배치했다. 설명은 한글 어절 단위로 줄을 바꾸고 긴 마이크 이름과 업데이트 상태에 맞춰 높이를 조절한다. 고대비에서는 시스템 색을 쓰고 배율이 바뀌면 글꼴과 배치를 다시 계산한다.

창과 자식 컨트롤에서 Esc와 Ctrl+Tab, Ctrl+Shift+Tab을 처리하고 다시 활성화할 때 포커스를 복원한다. 받아쓰기와 단축키 지정을 취소한 Esc가 창까지 닫지 않도록 했다.

가장 긴 탭을 기준으로 스크롤바 자리를 확보하고 현재 탭의 높이에 맞춰 범위와 위치를 줄였다. 스크롤이 필요 없는 탭에서는 자리를 확보한 스크롤바를 SIF_DISABLENOSCROLL로 비활성화한다. Esc 입력과 취소 기록의 차이는 32비트 순환을 고려해 취소가 같은 시각이거나 2초 미만 늦을 때만 인정한다. settings_keys에서 순환 양방향, 5초와 2³¹+1 ms 지난 기록, 1999·2000 ms 경계를 검사했다.

cargo test --locked에서 96개 통과, 18개 기본 제외. measure 기능의 settings_win32 숨은 창 시험에서 96·120·144·192 DPI의 배치와 키 처리, 20회 반복 전후 GDI/USER 개수 일치를 확인하고 BMP 40장을 생성했다. 긴 마이크 이름을 표시한 탭 맨 아래에서 다른 세 탭으로 각각 전환해 탭 막대 가로 위치와 상단 노출, 스크롤 위치 0, 닫기 아래 여백 0~16 논리 px을 확인했다.

clippy --locked --all-targets의 기본 기능과 --all-features 모두 -D warnings로 통과했다. fmt --check, cargo check --locked --target aarch64-pc-windows-msvc, test-logic.ps1과 test-portable.ps1(a13)도 통과했다. 설치기 실행과 ARM64 실기 시험은 별도다.

작업 폴더의 .cache/tmp/armbuild/a13과 b13에서 -Arch both로 두 번 빌드했다. 네 배포 파일은 각각 바이트 단위로 일치했고 두 ZIP의 크기와 SHA-256은 installer/portable.json과 같았다. check-packages.py는 두 빌드에서 각각 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.8.0-arm64.zip | 12362386 | 4A148C078B499EC7C1F98403768F8E03A8270DC801435EA526464BD2254BC92B |
| soritype-portable-1.8.0-x64.zip | 12926646 | 9CDBE2902C5EBA6C0C3B6501E0B5EFE851F6D86C127E72EAA0C4FB30977C24B7 |
| soritype-setup-1.8.0.exe | 20910558 | 06203E5140A85C25099220520BAD51930D02FFC9A721E56C79A9B2827DCA18DC |
| soritype-update-1.8.0.exe | 20909488 | 3BF47C25980327CD3275239FF92A8DA7FB7C268C43A91B82301CFE2308462EE1 |

## 1.9.0 모델 관리

- 탭 204에서 원본과 개인 모델을 고른다. 폴더 이름은 m과 숫자만 사용하고 표시 이름과 출처는 model.json에 둔다. settings.json의 custom_model과 model_size를 한 번에 저장한다. 재시작 실패 시 두 값 모두 복원한다. 1.8.0의 Settings::parse는 아는 키만 읽는다.
- 시작 전에 SOURCE.txt의 저장소와 revision별로 묶는다. Local model은 내 모델로 묶고 이름이 겹치면 번호를 붙인다. 기존 표준 사용자의 선호 장치 팩만 선택한다. setup으로 명시적으로 추가한 모델은 다음 실행에서 선택한다. --runtime만 지정한 경우에도 저장한 개인 모델 경로를 적용한 뒤 지정한 DLL을 사용한다. .migration.json을 먼저 게시하고 디렉터리를 rename한다. 설정 저장 뒤에만 기록을 지우므로 재실행 시 같은 id로 이어 간다. setup과 직접 실행한 개인 --fetch는 .pending- 아래 준비하고 다음 시작 때 등록한다.
- 설정 창 추가는 같은 볼륨에서 준비한다. 장치별 팩에 기존 압축 검사와 알려진 음성 정답 시험을 적용한 뒤 모델 전체를 게시한다. 각 모델에 VAD를 복사해 기존 엔진과 설치기 검사를 함께 사용한다. 토큰은 HTTPS HF 동일 출처 안에서만 유지하고 진단에는 출처 종류만 쓴다.
- tests/catalog.rs에서 이전, 중단 복구, 선택과 삭제, CLI 우선순위 및 FLEURS 토큰 일치(무거운 시험)를 확인한다. http_fixture는 로컬 TLS 서버로 인증 범위와 해시 오류를 검증한다. settings_win32는 새 탭, 추가 창, 고대비와 768p를 숨김 창에서 검사한다. installer/test-logic.ps1은 가짜 모델로 보존과 제거를 검사한다.

cargo test --locked에서 122개 통과, 19개 기본 제외. catalog는 기본 제외된 모델 이전 후 음성 인식 시험까지 10개가 통과했다. measure 기능의 settings_win32 숨김 창 시험에서 96·120·144·192 DPI 모두 잘림 0건, 반복 전후 GDI/USER 23/7로 동일했다. BMP 58장을 저장했다.

clippy --locked --all-targets는 기본 기능과 --all-features 모두 -D warnings로 통과했다. fmt --check, cargo check --locked --target aarch64-pc-windows-msvc, installer/test-logic.ps1도 통과했다. installer/test-portable.ps1은 a14에서 3회 연속 통과했다. 실제 설치·업데이트와 ARM64 기기 시험은 별도다.

작업 폴더의 .cache/tmp/armbuild/a14와 b14에 1.9.0을 -Arch both로 두 번 빌드했다. 네 파일 모두 바이트 단위로 일치했다(a14=b14). 두 ZIP의 크기와 SHA-256은 installer/portable.json과 일치했고 Moonshine 라이선스는 원문과 같았다. check-packages.py는 양쪽에서 각각 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다. 모델 관리 기능은 기존 실행 파일과 설치 스크립트에 포함되어 1.8.0(a13)과 파일 목록이 같다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.9.0-arm64.zip | 12453185 | 76FAB2810F1B04A3651678A13A6AF79EDCC369B22DC869E4B4C3E6E76B6B845A |
| soritype-portable-1.9.0-x64.zip | 13026457 | 295EB60F28998E8A3BE4728D7609653AC0617E934B94499A1FB8D9F5618BF9BB |
| soritype-setup-1.9.0.exe | 21073023 | B39F315AD13BB0511EE03F182DC2D83C8144CB6DE16A338474C215E0716D6412 |
| soritype-update-1.9.0.exe | 21071922 | 455B18A4CE9872035CF73AA7DA26F771C6F311B96F85436690328C550FF4BA42 |

## 1.10.0 언어

설계 결정과 측정 요약은 [LANG.md](LANG.md)에 있다.

cargo test --locked에서 132개 통과, 21개 기본 제외. catalog는 기본 제외된 시험까지 10개가 통과했다. measure 기능의 settings_win32 숨김 창 시험은 한국어와 영어 화면에서 96·120·144·192 DPI 모두 잘림 0건이고, 언어 전환 20회 전후 GDI/USER가 같았다. language:: 의 기본 제외 시험은 공개 int8과 gpu_int8에서 통과했다. 한국어 글 다듬기는 1.9.0 코드와 무작위 60만 건을 비교해 모두 같았다.

clippy 두 구성, fmt --check, ARM64 cargo check, installer/test-logic.ps1을 통과했다. installer/test-portable.ps1은 a15에서 8회 중 7회 통과했다. 첫 회는 첫 x64 압축 해제 직후 출력 없이 끝났다. Windows PowerShell 이벤트에 이 프로세스의 시작만 있고 종료가 없으며, 풀린 exe는 payload와 해시가 같았다. 1.6.0 때 한 번 있던 현상과 같은 지점이고 portable.ps1은 1.9.0과 같다. 원인은 확인하지 못했다. 이후 7회는 연속 통과했다.

작업 폴더의 .cache/tmp/armbuild/a15와 b15에 1.10.0을 -Arch both로 두 번 빌드했다. 두 빌드 사이에 앱 크레이트의 배포 산출물을 지웠다. 네 파일 모두 바이트 단위로 일치했다(a15=b15). 두 ZIP의 크기와 SHA-256은 installer/portable.json과 일치했다. check-packages.py는 양쪽에서 각각 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다. 언어 기능은 기존 실행 파일과 설치 스크립트에 포함되어 1.9.0(a14)과 파일 수가 같다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.10.0-arm64.zip | 12503081 | F493456908845A83A69C9E79CCD5690A202ADCDEAF6EAE906BB7BCEE394E988E |
| soritype-portable-1.10.0-x64.zip | 13077429 | DB4E7541972037C6C66439E19F9EA4108AF225AC136EEF1D19E9DC506C8C31BA |
| soritype-setup-1.10.0.exe | 21166128 | E7D6C963BB64C43E928095BF29E6A8A9EE7AD3478F9F1C630293E8E04EC51412 |
| soritype-update-1.10.0.exe | 21164874 | F457B72224644E4B30B71A69E6C2E5B80B73591C991409207DFCA29F5FE37732 |

## 1.11.0 미세조정 언어

설계 결정과 측정 요약은 [LANG.md](LANG.md)의 1.11.0 항목에 있다.

cargo test --locked에서 136개 통과, 23개 기본 제외. catalog는 기본 제외된 시험까지 12개가 통과했다. measure 기능의 settings_win32 숨김 창 시험은 학습 언어가 두 줄로 나오는 모델 탭까지 96·120·144·192 DPI에서 통과했다. 기본 제외 시험 original_languages는 공개 int8과 gpu_int8로 14개 언어의 시험 음성을 모두 통과했다.

clippy 두 구성, fmt --check, ARM64 cargo check, installer/test-logic.ps1을 통과했다. installer/test-portable.ps1은 a16에서 5회 연속 통과했다. 실제 설치·업데이트와 새 모델을 설치된 앱에 추가하는 시험은 별도다.

작업 폴더의 .cache/tmp/armbuild/a16과 b16에 1.11.0을 -Arch both로 두 번 빌드했다. 두 빌드 사이에 앱 크레이트의 배포 산출물을 지웠다. 네 파일 모두 바이트 단위로 일치했다(a16=b16). 두 ZIP의 크기와 SHA-256은 installer/portable.json과 일치했다. check-packages.py는 양쪽에서 각각 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다. 새 언어의 시험 음성은 실행 파일에 포함되어 1.10.0(a15)과 파일 수가 같다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.11.0-arm64.zip | 13004820 | FA21F347A40999F3BCEAC016BB0ED0EECE56301A6E298E8753F346C0DD96C0ED |
| soritype-portable-1.11.0-x64.zip | 13581417 | 220376B83E1CBF9A8EA47342A1D231F42A2302F21080D88586289641F6C3FF08 |
| soritype-setup-1.11.0.exe | 22057800 | 06791052E03CCC15D5F52436C9828EB6168A2CE4CA72EABE7E2DDE2F70AF01B4 |
| soritype-update-1.11.0.exe | 22056555 | 85F1D9EFEA5B88B0D964565500F276AA52050E3BC5CB5442D88DA22F1BAD8CD2 |

## 1.11.1 바로 가기

WScript.Shell은 바로 가기 경로를 프로세스의 ANSI 코드 페이지로 바꾼다. 코드 페이지가 1252인 프로세스에서 `soritype 받아쓰기.lnk` 저장은 0x8007007B로 실패하고 읽으면 대상이 비어 있다. 1.11.0까지의 설치기는 이 실패를 설치 실패로 처리했다. 실제 영어 Windows가 아니라 activeCodePage 매니페스트로 코드 페이지만 바꿔 재현했다.

- 설치기와 runtime 스크립트에서 WScript.Shell을 없앴다. 새 바로 가기는 Inno의 CreateShellLink로, 기존 바로 가기 갱신과 PowerShell의 읽기·쓰기는 IShellLinkW와 IPersistFile로 한다. SetPath가 작업 폴더를 바꿀 수 있어 갱신 때 원래 값을 다시 넣는다.
- 한국어로 설치하면 soritype 받아쓰기, 그 밖에는 SoriType이다. portable은 Windows 표시 언어로 정한다. 이미 있는 우리 바로 가기와 제거 목록의 이름은 유지한다. 한 위치에 둘이 있으면 둘 다 갱신한다. 표식은 owner0~2가 한국어, owner3이 Run, owner4~6이 영어 이름이다.
- 새 바로 가기를 만들지 못해도 설치를 끝내고 한 번 알린다. 기존 바로 가기를 갱신하지 못하면 이전처럼 되돌린다.
- 기존 설치인데 여섯 위치 어디에도 우리 바로 가기가 없으면 설치 폴더와 시작 메뉴에 만든다. 1.11.0 이하의 설치가 실패한 PC를 위한 것이다.
- 읽을 바로 가기가 없으면 Add-Type을 쓰지 않는다. TEMP 경로에 코드 페이지 밖의 글자가 있으면 PowerShell 5.1의 C# 컴파일이 실패해 새 설치가 첫 단계에서 멈추기 때문이다. 이런 PC에서 업데이트와 제거가 실패하는 문제는 1.11.0과 같이 남아 있다.

실행 파일의 소스는 1.11.0과 같고 버전만 다르다. cargo test --locked 136개, catalog 12개, settings_win32, clippy 두 구성, fmt --check, ARM64 cargo check, installer/test-logic.ps1을 통과했다. installer/test-portable.ps1은 a17에서 5회 연속 통과했다. 공개 전에는 실제 영어 Windows 설치와 전체 되돌리기를 시험하지 않았다(설치는 1.12.0 항목 참고).

작업 폴더의 .cache/tmp/armbuild/a17과 b17에 1.11.1을 -Arch both로 두 번 빌드했다. 두 빌드 사이에 앱 크레이트의 배포 산출물을 지웠다. 네 파일 모두 바이트 단위로 일치했다(a17=b17). 두 ZIP의 크기와 SHA-256은 installer/portable.json과 일치했다. check-packages.py는 양쪽에서 각각 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다. 파일 수는 1.11.0(a16)과 같다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.11.1-arm64.zip | 13005218 | 82785CF9753E8E63E4DBE7A15E9B119BB2B91AFF2B38BFFA81BB0392BFE1D5E9 |
| soritype-portable-1.11.1-x64.zip | 13582094 | AF4BA4B79240169BA026530966BF9783820AEC04B0BF1F0D2E2522B1F96AC501 |
| soritype-setup-1.11.1.exe | 22061288 | A3C47157A0FB1460776F282D25D6479084C467BCA7370EDB6A7C4F0A3A83CC9D |
| soritype-update-1.11.1.exe | 22060125 | C89170609D76F4FAD11724E99C82235DAC970E4F9117D61A8F96AB8247280C0B |

## 1.12.0 언어 바꾸기

설계 결정은 [LANG.md](LANG.md)의 1.12.0 항목에 있다. 설치기는 1.11.1과 같다.

cargo test --locked에서 145개 통과, 23개 기본 제외. catalog는 기본 제외된 시험까지 12개가 통과했다. measure 기능의 settings_win32 숨김 창 시험은 네 줄이 된 단축키 탭까지 두 화면 언어와 96·120·144·192 DPI에서 통과했다. 언어 단축키를 끈 상태의 제어 상태 기계는 1.11.1과 무작위 입력 12만 열을 비교해, 길게 누르기와 켜고 끄기를 같은 키 하나로 고르는 명령을 거절하는 것 말고는 차이가 없었다.

clippy 두 구성, fmt --check, ARM64 cargo check, installer/test-logic.ps1을 통과했다. installer/test-portable.ps1은 a18에서 5회 연속 통과했다. 실제 키 입력으로는 시험하지 않았다.

1.11.1 설치기는 공개 뒤 영어 Windows Server 2025(코드 페이지 1252)의 GitHub Actions에서 확인했다. 1.11.0의 새 설치는 바로 가기 저장 오류로 종료 코드 5였고, 1.11.1은 새 설치, 1.11.0 실패 뒤의 덮어 설치, 바로 가기 실행, 제거를 모두 마쳤다.

작업 폴더의 .cache/tmp/armbuild/a18과 b18에 1.12.0을 -Arch both로 두 번 빌드했다. 두 빌드 사이에 앱 크레이트의 배포 산출물을 지웠다. 네 파일 모두 바이트 단위로 일치했다(a18=b18). 두 ZIP의 크기와 SHA-256은 installer/portable.json과 일치했다. check-packages.py는 양쪽에서 각각 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다. 파일 수는 1.11.1(a17)과 같다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.12.0-arm64.zip | 13022870 | A04067B11CDB801649ECE5A6B5966AAA3E953A7C9FB04B7E318828A1BD9FB3FA |
| soritype-portable-1.12.0-x64.zip | 13596815 | F2D2C6BF8DC5C454B5969D3FCED1989E5526CDA7384309CEEB7A2F0AFF2E4FF9 |
| soritype-setup-1.12.0.exe | 22084891 | C6FD183A779C4DA623EACDF51F7775589AAF5BF7386DD9C096370856F8C46DE1 |
| soritype-update-1.12.0.exe | 22083720 | 45FBA57221E97E4508C4265CA4BBA9E777FFFA393F1A599C7E2A05ED1A11B743 |

## 1.12.1 실행 거부 안내

앱 코드는 버전 번호를 빼고 1.12.0과 같다. Windows가 준비 단계의 soritype.exe를 시작하지 않으면 설치기는 종료 코드 3으로 바꿔 "DLL 또는 실행 장치를 초기화하지 못했습니다"라고 잘못 안내했다. 이제 CreateProcess 오류를 그대로 받아 정책 거부(1260, 4550~4559, 4580~4583)는 15, 그 밖의 시작 실패는 16으로 나눈다. 15는 스마트 앱 컨트롤과 portable을 안내하고, 기존 설치에서는 이전 버전이 남아 있다고 알린다. 16은 Windows 오류 문구를 보인다. 두 경우 모두 같은 exe가 필요한 CPU 모델 받기를 권하지 않는다. 기존 설치의 시험은 setup.ps1이 같은 코드로 끝낸다. 전에는 1로 끝나 "설치 준비 오류 1"이 나왔다.

installer/test-logic.ps1은 오류 번호 경계와, 실행할 수 없는 파일로 실제 Test 동작이 16을 돌려주는지 확인한다. soritype.iss의 함수를 그대로 옮긴 시험용 설치기로 ExecAndLogOutput이 실패할 때 Windows 오류 번호가 넘어오는 것과 두 언어의 화면을 확인했다. 실제 스마트 앱 컨트롤에서는 시험하지 않았다.

cargo test --locked에서 145개 통과, 23개 기본 제외. catalog 12개, settings_win32, clippy 두 구성, fmt --check, ARM64 cargo check, installer/test-logic.ps1을 통과했다. installer/test-portable.ps1은 a19에서 5회 연속 통과했다.

작업 폴더의 .cache/tmp/armbuild/a19와 b19에 1.12.1을 -Arch both로 두 번 빌드했다. 두 빌드 사이에 앱 크레이트의 배포 산출물을 지웠다. 네 파일 모두 바이트 단위로 일치했다(a19=b19). 두 ZIP의 크기와 SHA-256은 installer/portable.json과 일치했다. check-packages.py는 양쪽에서 각각 portable x64 25개, ARM64 24개, setup 36개, update 34개를 확인했다. 파일 수는 1.12.0(a18)과 같다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.12.1-arm64.zip | 13023118 | 3DE95F4AFA48C7A504DCC6929C2E6A83F7B0AACE7274419265E80D24F9C58F46 |
| soritype-portable-1.12.1-x64.zip | 13597024 | CD8C3F05BD4C2414DC713CB4135ABEE541AD49118BE28AFA3197EF3EDCEBB077 |
| soritype-setup-1.12.1.exe | 22086559 | 6E9A6204A9A449420E948118098D45ECE9E22EA597AE31E86DD46357F8EF3C36 |
| soritype-update-1.12.1.exe | 22085382 | 62B782CE43E195053C8D5C78AF831D8910A9C1083C0DDB52B165C9F397D7A0F0 |

## 1.13.0 기본 키를 왼쪽 Ctrl로

오른쪽 Ctrl이 없는 노트북이 많아 새 설치의 기본값을 왼쪽 Ctrl(길게 누르기)과 왼쪽 Ctrl + Win(켜고 끄기)으로 바꿨다. 기존 사용자의 키는 바꾸지 않는다. 1.10부터는 첫 실행에서 키를 저장하고, 1.6~1.9의 업데이트 확인은 키 없이 저장한다. 그래서 설정 파일에 키가 없으면 오른쪽 Ctrl로 읽고, 설정 파일 없이 legacy-ko 표식만 있어도 오른쪽 Ctrl을 유지한다. 새 버전의 업데이트 확인이 먼저 파일을 만들 때는 새 기본값을 함께 적는다.

왼쪽 Ctrl은 평소에 늘 쓰는 키라서 네 가지를 함께 바꿨다. 마이크는 0.15초 뒤에 연다. 누르고 있는 동안 마우스를 쓰면 취소한다. 조합 키를 누른 채 다른 키를 누르면 켜고 끄기를 취소한다. AltGr가 보내는 가짜 왼쪽 Ctrl은 무시한다. 자세한 규칙은 DESIGN.md의 "키와 상태"에 있다.

cargo test --locked에서 153개 통과, 24개 기본 제외. catalog 12개, settings_win32, clippy 두 구성, fmt --check, ARM64 cargo check, installer/test-logic.ps1을 통과했다. installer/test-portable.ps1은 a20에서 5회 연속 통과했다. 마우스 훅은 실제 데스크톱에서 설치, 한 번 알림, 반복 입력, 키 해제, 누르는 동안의 설정 변경을 확인했다(기본 제외 시험 mouse_hook_lives_only_while_a_left_modifier_is_held). 사람이 실제 키보드와 마이크로 받아쓰는 시험과 AltGr 자판 시험은 하지 않았다.

작업 폴더의 .cache/tmp/armbuild/a20과 b20에 1.13.0을 -Arch both로 두 번 빌드했다. 두 빌드 사이에 앱 크레이트의 배포 산출물을 지웠다. 네 파일 모두 바이트 단위로 일치했다(a20=b20). 두 ZIP의 크기와 SHA-256은 installer/portable.json과 일치했고 check-packages.py는 양쪽에서 통과했다.

| 파일 | 바이트 | SHA-256 |
|---|---:|---|
| soritype-portable-1.13.0-arm64.zip | 13026865 | E21244B751AC18ADF0A0CC9CBC60AEC6CE4DA395A83CB8BEE208FB3073386AD5 |
| soritype-portable-1.13.0-x64.zip | 13601471 | 6B91F615DBD707BC33868390798F1F4D7936B353B33E94E2784375D22A14DF26 |
| soritype-setup-1.13.0.exe | 22094976 | 0092151B50AF8DE781C217B958BFB55E4B8241B759F84D025FF866445021B55A |
| soritype-update-1.13.0.exe | 22093770 | 87A019C8C02282AD43F5139A04B8C2853FF8396C5D3846BF1C414061653FC575 |

# soritype 설치: Python, 패키지를 모두 이 폴더 안(.tools .python .venv .cache)에 받습니다.
# 시스템 설정과 PATH 는 건드리지 않습니다. 지우려면 폴더째 지우면 됩니다.
#   -StartMenu  시작 메뉴에 "soritype 받아쓰기" 바로 가기   -Desktop  바탕 화면에도   -Autostart  Windows 시작 시 자동 실행
#   -Stop  이 폴더의 실행 중인 받아쓰기 앱만 끄고 끝냄 (설치 프로그램이 업데이트·제거 전에 씀)
#   -Log 파일  진행 기록을 파일에도 남김 (설치 프로그램이 씀)
#   -ModelRepo 사용자/저장소 [-ModelRevision 태그]  Hugging Face 저장소의 모델로 바꿈 (직접 학습한 모델 등)
param([string]$Models, [string]$ModelRepo, [string]$ModelRevision = 'main', [switch]$StartMenu, [switch]$Desktop,
      [switch]$Autostart, [switch]$Stop, [string]$Log)
$ErrorActionPreference = 'Continue'  # PS 5.1: native stderr (uv progress) must not abort; exit codes are checked
$here = $PSScriptRoot
function Get-AppProcess {
    $me = "$here\dictate.py".ToLower()
    Get-CimInstance Win32_Process -Filter "Name='pythonw.exe' or Name='python.exe'" |
        Where-Object { $_.CommandLine -and $_.CommandLine.ToLower().Contains($me) }
}
function Stop-App {
    $p = Get-AppProcess
    $p | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    $p | ForEach-Object { Wait-Process -Id $_.ProcessId -Timeout 15 -ErrorAction SilentlyContinue }
    return [bool]$p
}
if ($Stop) { Stop-App | Out-Null; exit 0 }
if ($Log) { Start-Transcript -LiteralPath $Log -Force | Out-Null }
trap { Write-Host "오류: $_" -ForegroundColor Red; if ($Log) { try { Stop-Transcript | Out-Null } catch {} }; exit 1 }
$env:UV_INSTALL_DIR = "$here\.tools"
$env:UV_NO_MODIFY_PATH = '1'
$env:UV_PYTHON_INSTALL_DIR = "$here\.python"
$env:UV_CACHE_DIR = "$here\.cache\uv"
$env:UV_PYTHON_PREFERENCE = 'only-managed'

function Say($msg, $color = 'Cyan') { Write-Host $msg -ForegroundColor $color }

$repo = 'bluekds/soritype'
$modelTag = 'models-v2'  # gpu_int8.zip / int8.zip 이 있는 Release (프로그램 Release 에는 설치 파일만 올라감)
$modelSha = @{  # 받은 zip 이 올린 것과 같은지 확인
    'gpu_int8' = 'b9af517b5aff2d7fb53ce13b9892b1d91593ea6000386644c7ae788878e6985c'
    'int8'     = 'f2aab2fa23adf93bf670fe1fc7819a05aab0445389e2bb4833d93e4edcd572f5'
}

# NVIDIA GPU 가 있으면 GPU 모델·GPU 판 onnxruntime
$nvidia = $false
try { $nvidia = [bool](& nvidia-smi -L 2>$null | Select-String 'GPU') } catch {}
$need = if ($nvidia) { 'gpu_int8' } else { 'int8' }

function Expand-Model($zip, $dest = "$here\models") {
    Say "모델 압축 풀기: $zip -> $dest"
    New-Item -ItemType Directory -Force $dest | Out-Null
    & tar -xf $zip -C $dest 2>$null
    if ($LASTEXITCODE) { Expand-Archive -LiteralPath $zip -DestinationPath $dest -Force }
}
function Test-Model { (Test-Path -LiteralPath "$here\models\$need\encoder.onnx") -or ($nvidia -and (Test-Path -LiteralPath "$here\models\int8\encoder.onnx")) }

# 1) 모델 넣기 (선택): setup.cmd "경로"  - gpu_int8 / int8 폴더나 gpu_int8.zip / int8.zip 이 든 폴더,
#    gpu_int8 / int8 폴더 하나, 또는 gpu_int8.zip / int8.zip. 다 확인한 뒤에 지금 모델과 바꿉니다.
if ($Models) {
    $Models = $Models.Trim().Trim('"')
    if ($Models -notmatch '^[A-Za-z]:\\$') { $Models = $Models.TrimEnd('\') }  # cmd hands "D:\x\" over as D:\x"
    if (-not (Test-Path -LiteralPath $Models)) { throw "없는 경로입니다: $Models (전체 경로를 따옴표로 감싸 주세요)" }
    $Models = (Resolve-Path -LiteralPath $Models).ProviderPath
    $leaf = Split-Path $Models -Leaf
    $jobs = @()
    if ($Models -like '*.zip') {
        $n = [IO.Path]::GetFileNameWithoutExtension($Models)
        if ($n -notin 'gpu_int8', 'int8') { throw "zip 이름은 gpu_int8.zip 또는 int8.zip 이어야 합니다: $Models" }
        $jobs += , @($n, $Models)
    } elseif ($leaf -in 'gpu_int8', 'int8' -and (Test-Path -LiteralPath "$Models\encoder.onnx")) {
        $jobs += , @($leaf, $Models)
    } else {
        foreach ($n in 'gpu_int8', 'int8') {  # a folder that is there is checked below, even if incomplete
            if (Test-Path -LiteralPath "$Models\$n" -PathType Container) { $jobs += , @($n, "$Models\$n") }
            elseif (Test-Path -LiteralPath "$Models\$n.zip" -PathType Leaf) { $jobs += , @($n, "$Models\$n.zip") }
        }
    }
    if (-not $jobs) { throw "모델이 없습니다: $Models 안에 gpu_int8 / int8 폴더(encoder.onnx 가 든 것)나 gpu_int8.zip / int8.zip 이 있어야 합니다" }
    $stage = "$here\.cache\newmodel"
    foreach ($j in $jobs) {
        $full = [IO.Path]::GetFullPath($j[1])
        foreach ($own in [IO.Path]::GetFullPath("$here\models"), [IO.Path]::GetFullPath($stage)) {
            if ($full -ieq $own -or $full.StartsWith("$own\", [StringComparison]::OrdinalIgnoreCase)) {
                throw "이 폴더의 $(Split-Path $own -Leaf) 안에 있는 모델은 넣을 수 없습니다. 다른 곳에 있는 모델을 주세요: $full"
            }
        }
    }
    # 모두 풀고 확인한 다음에만 앱을 끄고 바꿉니다. 바꾸다 실패하면 원래 모델로 되돌립니다.
    if (Get-ChildItem -LiteralPath "$stage\old" -Force -ErrorAction SilentlyContinue) {
        throw "지난번에 바꾸지 못한 원래 모델이 $stage\old 에 남아 있습니다. models 폴더로 옮기거나 지운 뒤 다시 실행하세요."
    }
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction Stop }
    foreach ($j in $jobs) {
        $n, $src = $j
        if ($src -like '*.zip') { Expand-Model $src "$stage\new\$n" }
        else {
            Say "모델 복사: $src"
            New-Item -ItemType Directory -Force "$stage\new\$n" | Out-Null
            Copy-Item -LiteralPath $src -Destination "$stage\new\$n\$n" -Recurse -Force -ErrorAction Stop
        }
        $miss = @('encoder.onnx', 'decoder.onnx', 'mel_filters.npy', 'vocab.json') | Where-Object { -not (Test-Path -LiteralPath "$stage\new\$n\$n\$_" -PathType Leaf) }
        if ($miss) {
            Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
            throw "$src 의 $n 모델에 $($miss -join ', ') 이(가) 없습니다. 지금 모델을 그대로 둡니다."
        }
    }
    if (Stop-App) { Say '실행 중인 받아쓰기 앱을 껐습니다. 설치가 끝나면 다시 켜세요.' 'Yellow' }
    if (Get-AppProcess) {
        Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
        throw '받아쓰기 앱을 끄지 못했습니다. 알림 영역의 soritype 아이콘에서 끈 뒤 다시 실행하세요. 지금 모델을 그대로 둡니다.'
    }
    New-Item -ItemType Directory -Force "$here\models", "$stage\old" | Out-Null
    $moved = @(); $placed = @()
    try {
        foreach ($j in $jobs) {
            $n = $j[0]
            if (Test-Path -LiteralPath "$here\models\$n") {
                Move-Item -LiteralPath "$here\models\$n" -Destination "$stage\old\$n" -ErrorAction Stop
                $moved += $n
            }
            Move-Item -LiteralPath "$stage\new\$n\$n" -Destination "$here\models\$n" -ErrorAction Stop
            $placed += $n
        }
    } catch {
        $err = $_
        foreach ($n in $placed) { Remove-Item -LiteralPath "$here\models\$n" -Recurse -Force -ErrorAction SilentlyContinue }
        foreach ($n in $moved) {
            if (-not (Test-Path -LiteralPath "$here\models\$n")) {
                Move-Item -LiteralPath "$stage\old\$n" -Destination "$here\models\$n" -ErrorAction SilentlyContinue
            }
        }
        if (-not (Get-ChildItem -LiteralPath "$stage\old" -Force -ErrorAction SilentlyContinue)) {
            Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
            throw "모델을 바꾸지 못해 원래 모델로 되돌렸습니다 ($err). 받아쓰기 앱이나 models 폴더의 파일을 연 프로그램을 닫고 다시 실행하세요."
        }
        throw "모델을 바꾸지 못했습니다 ($err). 원래 모델이 $stage\old 에 있습니다: models 폴더로 옮겨 주세요."
    }
    foreach ($j in $jobs) {
        [IO.File]::WriteAllText("$here\models\$($j[0])\SOURCE.txt", "copied from $($j[1])`r`n", [Text.UTF8Encoding]::new($true))
        Say "models\$($j[0]) 을 바꿨습니다" 'Green'
    }
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}

# 2) uv (Python 설치 도구) - 이 폴더의 .tools 에
$uv = "$here\.tools\uv.exe"
if (-not (Test-Path -LiteralPath $uv)) {
    Say 'uv 내려받는 중 (.tools)'
    Invoke-RestMethod https://astral.sh/uv/install.ps1 | Invoke-Expression
}
if (-not (Test-Path -LiteralPath $uv)) { throw "uv 설치 실패: $uv 없음" }

# 3) Python 3.12 + .venv 폴더. .venv\Scripts\python.exe 는 쓰지 않습니다: uv 가 만드는 그 실행 래퍼는 일부 PC 에서
#    시작하다 멈춥니다. 패키지 설치·실행 모두 .python 의 진짜 python.exe 에 .venv\Lib\site-packages 를 붙여 씁니다.
if (-not (Test-Path -LiteralPath "$here\.venv\pyvenv.cfg")) {
    Say 'Python 3.12 준비 중 (.python, .venv)'
    & $uv venv --python 3.12 "$here\.venv" 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE) { throw 'Python 가상환경 만들기 실패' }
}
$home_ = (Get-Content -LiteralPath "$here\.venv\pyvenv.cfg" -Encoding UTF8 | Where-Object { $_ -match '^home\s*=' }) -replace '^home\s*=\s*', ''
$py = "$home_\python.exe"
if (-not (Test-Path -LiteralPath $py)) { throw "Python 을 찾지 못했습니다: $py (setup.cmd 를 다시 실행하거나 .venv 폴더를 지우고 다시 실행)" }
$sp = "$here\.venv\Lib\site-packages"
New-Item -ItemType Directory -Force $sp | Out-Null

# 4) onnxruntime: NVIDIA GPU 가 있으면 GPU 판(CUDA·cuDNN 포함, 약 1.5 GB), 없으면 CPU 판. 둘은 같은 폴더를 써서
#    함께 있으면 안 되므로, 다른 판이 깔려 있으면(GPU 를 달거나 뺀 경우) 패키지를 새로 설치합니다.
if ($nvidia) { $ort = 'onnxruntime-gpu[cuda,cudnn]'; $want = 'onnxruntime_gpu' }
else { $ort = 'onnxruntime'; $want = 'onnxruntime' }
$wrong = Get-ChildItem -LiteralPath $sp -Directory -Filter 'onnxruntime*.dist-info' | Where-Object { ($_.Name -split '-')[0] -ne $want }
if ($wrong) {
    Say '다른 종류의 onnxruntime 이 있어 패키지를 새로 설치합니다'
    Remove-Item -LiteralPath $sp -Recurse -Force
    New-Item -ItemType Directory -Force $sp | Out-Null
}
Say "패키지 설치 중 ($ort) - 처음에는 몇 분 걸립니다"
& $uv pip install --python $py --target $sp $ort numpy soundfile sounddevice pystray pillow 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE) { throw '패키지 설치 실패' }

# 5) 모델을 Hugging Face 저장소에서 (선택): setup.cmd -ModelRepo 사용자/저장소 [-ModelRevision 태그]
#    저장소에 onnx/gpu_int8.zip, onnx/int8.zip 이 있어야 하고, SHA256SUMS.txt 가 있으면 그것으로 확인합니다.
#    비공개 저장소는 Hugging Face 로그인(hf auth login) 또는 HF_TOKEN 환경 변수가 필요합니다. 있던 모델은 바꿉니다.
function Get-HfToken {
    if ($env:HF_TOKEN) { return $env:HF_TOKEN.Trim() }
    foreach ($f in @($env:HF_TOKEN_PATH, $(if ($env:HF_HOME) { "$env:HF_HOME\token" }), "$env:USERPROFILE\.cache\huggingface\token")) {
        if ($f -and (Test-Path -LiteralPath $f)) { return (Get-Content -LiteralPath $f -Raw).Trim() }
    }
    return $null
}
function Get-HfFile($file, $out) {
    $url = "https://huggingface.co/$ModelRepo/resolve/$ModelRevision/$file"
    $tok = Get-HfToken
    $hdr = "$here\.cache\hf-header.txt"  # token in a file, not on the command line (curl sends it to huggingface.co only)
    Remove-Item -LiteralPath $out -ErrorAction SilentlyContinue
    try {
        if ($tok) {
            [IO.File]::WriteAllText($hdr, "Authorization: Bearer $tok")
            & curl.exe -fL --retry 3 -H "@$hdr" -o $out $url
        } else { & curl.exe -fL --retry 3 -o $out $url }
        $ok = -not $LASTEXITCODE
    } finally { Remove-Item -LiteralPath $hdr -ErrorAction SilentlyContinue }
    if (-not $ok) { Remove-Item -LiteralPath $out -ErrorAction SilentlyContinue }
    return $ok
}
if ($ModelRepo) {
    New-Item -ItemType Directory -Force "$here\.cache" | Out-Null
    if (-not (Get-HfToken)) { Say '(Hugging Face 로그인 정보가 없어 공개 저장소로만 받을 수 있습니다)' 'Yellow' }
    $sums = "$here\.cache\SHA256SUMS.txt"
    $haveSums = Get-HfFile 'SHA256SUMS.txt' $sums
    $names = @($need) + @('gpu_int8', 'int8' | Where-Object { $_ -ne $need -and (Test-Path -LiteralPath "$here\models\$_\encoder.onnx") })
    $stopped = $false
    foreach ($n in $names) {
        $zip = "$here\.cache\$n.zip"
        Say "모델 내려받는 중: $ModelRepo ($ModelRevision) 의 onnx/$n.zip"
        if (-not (Get-HfFile "onnx/$n.zip" $zip)) {
            Say "  받지 못했습니다. 저장소 이름, 태그, Hugging Face 로그인(비공개 저장소)을 확인하세요." 'Red'
            continue
        }
        $sha = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
        $expect = $null
        if ($haveSums) {
            $line = Get-Content -LiteralPath $sums | Where-Object { $_ -match "^[0-9a-f]{64}\s+\*?onnx/$n\.zip$" } | Select-Object -First 1
            if ($line) { $expect = ($line -split '\s+')[0] }
        }
        $new = "$here\.cache\newmodel"
        if (Test-Path -LiteralPath $new) { Remove-Item -LiteralPath $new -Recurse -Force }
        if ($expect -and $sha -ne $expect) {
            Say "  onnx/$n.zip 이 저장소의 SHA256SUMS.txt 와 다릅니다. 지금 모델을 그대로 둡니다." 'Red'
        } else {
            Expand-Model $zip $new
            if (-not (Test-Path -LiteralPath "$new\$n\encoder.onnx")) {
                Say "  onnx/$n.zip 안에 $n\encoder.onnx 가 없습니다. 지금 모델을 그대로 둡니다." 'Red'
            } else {
                if (-not $stopped) { $stopped = $true; if (Stop-App) { Say '  실행 중인 받아쓰기 앱을 껐습니다. 설치가 끝나면 다시 켜세요.' 'Yellow' } }
                if (Test-Path -LiteralPath "$here\models\$n") { Remove-Item -LiteralPath "$here\models\$n" -Recurse -Force }
                Move-Item -LiteralPath "$new\$n" -Destination "$here\models\$n"
                [IO.File]::WriteAllText("$here\models\$n\SOURCE.txt",
                    "https://huggingface.co/$ModelRepo  revision $ModelRevision  onnx/$n.zip sha256 $sha`r`n")
                Say "  models\$n 을 바꿨습니다$(if (-not $expect) { ' (SHA256SUMS.txt 없음: 해시 확인 생략)' })" 'Green'
            }
        }
        if (Test-Path -LiteralPath $new) { Remove-Item -LiteralPath $new -Recurse -Force }
        Remove-Item -LiteralPath $zip -ErrorAction SilentlyContinue
    }
    Remove-Item -LiteralPath $sums -ErrorAction SilentlyContinue
}

# 6) 모델: 없으면 GitHub Release 에서 받기 (curl.exe, Windows 10 1803 이상에 들어 있음)
if (-not (Test-Model)) {
    $zip = "$here\.cache\$need.zip"
    New-Item -ItemType Directory -Force "$here\.cache" | Out-Null
    Say "모델 내려받는 중: $repo Release $modelTag 의 $need.zip (약 500 MB)"
    & curl.exe -fL --retry 3 -o $zip "https://github.com/$repo/releases/download/$modelTag/$need.zip"
    if ($LASTEXITCODE -and (Get-Command gh -ErrorAction SilentlyContinue)) {  # 저장소가 비공개일 때: 로그인된 gh 로
        & gh release download $modelTag --repo $repo --pattern "$need.zip" --dir "$here\.cache" --clobber 2>&1 | ForEach-Object { "$_" }
    }
    if (Test-Path -LiteralPath $zip) {
        $sha = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
        if ($sha -eq $modelSha[$need]) { Expand-Model $zip }
        else { Say "받은 $need.zip 이 올린 파일과 다릅니다(SHA256 $sha). 지우고 건너뜁니다." 'Red' }
        Remove-Item -LiteralPath $zip -ErrorAction SilentlyContinue
    }
}
$hasGpu = Test-Path -LiteralPath "$here\models\gpu_int8\encoder.onnx"
$hasCpu = Test-Path -LiteralPath "$here\models\int8\encoder.onnx"
if (-not ($hasGpu -or $hasCpu)) {
    Say "`n모델($need)이 없습니다. 다음 중 하나로 넣고 setup.cmd 를 다시 실행하세요." 'Yellow'
    Say "  - 인터넷 연결을 확인하고 setup.cmd 를 다시 실행 (자동으로 받습니다)" 'Yellow'
    Say "  - 브라우저로 https://github.com/$repo/releases/tag/$modelTag 에서 $need.zip 을 받은 뒤: setup.cmd `"받은 zip 경로`"" 'Yellow'
    Say "  - 다른 곳에 둔 models 폴더: setup.cmd `"그 폴더 경로`"" 'Yellow'
    exit 1
}
if (-not $nvidia -and -not $hasCpu) {
    Say "`nNVIDIA GPU 가 없어 CPU 모델(models\int8)이 필요합니다. int8 폴더를 models\ 안에 넣으세요." 'Yellow'
    exit 1
}

# 7) 시험 실행: 모델을 불러 1초 무음을 인식해 봅니다
Say '시험 실행 중'
$home_ = (Get-Content -LiteralPath "$here\.venv\pyvenv.cfg" -Encoding UTF8 | Where-Object { $_ -match '^home\s*=' }) -replace '^home\s*=\s*', ''
$env:PYTHONPATH = "$here\.venv\Lib\site-packages"
$env:PYTHONNOUSERSITE = '1'
$env:PYTHONUTF8 = '1'
$env:SORITYPE_HERE = $here  # passed this way: a folder name with ' would break a Python string literal
& "$home_\python.exe" -c "import os, sys; sys.path.insert(0, os.environ['SORITYPE_HERE']); import numpy as np, sounddevice; from asr_engine import open_default; a = open_default(); a.transcribe(np.zeros(16000, np.float32)); print('OK:', a.device)" 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE) { throw '시험 실행 실패 (위 오류 확인)' }

# 8) 바로 가기 (pythonw 로 바로 실행: 콘솔 창 없음. dictate.py 가 .venv 를 스스로 찾음)
function New-Shortcut($path) {
    $sh = New-Object -ComObject WScript.Shell
    $l = $sh.CreateShortcut($path)
    $l.TargetPath = "$home_\pythonw.exe"
    $l.Arguments = "-s `"$here\dictate.py`""
    $l.WorkingDirectory = $here
    $l.IconLocation = "$here\assets\icon.ico"
    $l.Description = 'soritype 받아쓰기: 단축키를 누른 채 말하고 떼기'
    $l.Save()
}
$name = 'soritype 받아쓰기.lnk'
New-Shortcut "$here\$name"
if ($StartMenu) { New-Shortcut (Join-Path ([Environment]::GetFolderPath('Programs')) $name); Say '시작 메뉴에 바로 가기를 만들었습니다.' }
if ($Desktop) { New-Shortcut (Join-Path ([Environment]::GetFolderPath('Desktop')) $name); Say '바탕 화면에 바로 가기를 만들었습니다.' }
if ($Autostart) {
    & "$home_\python.exe" -s "$here\dictate.py" --autostart on 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE) { throw '자동 실행 등록 실패' }
}

if ($Log) { try { Stop-Transcript | Out-Null } catch {} }
Say "`n설치 완료. `"$name`"(또는 run_dictate.cmd)을 실행하면 작업 표시줄에 마이크 아이콘이 뜹니다." 'Green'
if ($nvidia -and -not $hasGpu) { Say '(NVIDIA GPU 가 있지만 gpu_int8 모델이 없어 CPU 로 돌립니다. gpu_int8 을 넣으면 더 빠릅니다.)' 'Yellow' }

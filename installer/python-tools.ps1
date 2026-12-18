# Called only by setup.ps1 -PythonTools. Reuse the existing managed interpreter.
param([string]$here)
$ErrorActionPreference='Continue' # Windows PowerShell treats uv progress on stderr as errors.
$env:UV_INSTALL_DIR = "$here\.tools"
$env:UV_NO_MODIFY_PATH = '1'
$env:UV_PYTHON_INSTALL_DIR = "$here\.python"
$env:UV_CACHE_DIR = "$here\.cache\uv"
$env:UV_PYTHON_PREFERENCE = 'only-managed'

function Say($msg, $color = 'Cyan') { Write-Host $msg -ForegroundColor $color }

$nvidia = $false
if (!(Test-SoriArm64 '')) {
    try { $nvidia = [bool](& nvidia-smi -L 2>$null | Select-String 'GPU') } catch {}
}
# uv (Python 설치 도구) - 이 폴더의 .tools 에
$uv = "$here\.tools\uv.exe"
if (-not (Test-Path -LiteralPath $uv)) {
    Say 'uv 내려받는 중 (.tools)'
    Invoke-RestMethod https://astral.sh/uv/install.ps1 | Invoke-Expression
}
if (-not (Test-Path -LiteralPath $uv)) { throw "uv 설치 실패: $uv 없음" }

# Python 3.12 + .venv 폴더. .venv\Scripts\python.exe 는 쓰지 않습니다: uv 가 만드는 그 실행 래퍼는 일부 PC 에서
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

# onnxruntime: NVIDIA GPU 가 있으면 GPU 판(CUDA·cuDNN 포함, 약 1.5 GB), 없으면 CPU 판. 둘은 같은 폴더를 써서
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
& $uv pip install --python $py --target $sp $ort numpy soundfile sounddevice 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE) { throw '패키지 설치 실패' }

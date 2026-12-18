# soritype 미세조정 준비: 학습용 패키지(PyTorch CUDA 판 등, 약 5 GB)를 finetune\.venv 에 설치합니다.
# 저장소 폴더의 setup.cmd -PythonTools 를 먼저 실행해 두세요 (그 uv 와 Python 을 같이 씁니다). 다시 실행해도 됩니다.
$ErrorActionPreference = 'Continue'  # PS 5.1: native stderr (uv progress) must not abort; exit codes are checked
$here = $PSScriptRoot
$root = Split-Path $here -Parent
trap { Write-Host "오류: $_" -ForegroundColor Red; exit 1 }
function Say($msg, $color = 'Cyan') { Write-Host $msg -ForegroundColor $color }

$uv = "$root\.tools\uv.exe"
if (-not (Test-Path -LiteralPath $uv)) { throw "먼저 저장소 폴더($root)의 setup.cmd -PythonTools 를 실행하세요 (.tools\uv.exe 가 없습니다)" }
$env:UV_PYTHON_INSTALL_DIR = "$root\.python"
if (-not $env:UV_CACHE_DIR) { $env:UV_CACHE_DIR = "$root\.cache\uv" }
$env:UV_PYTHON_PREFERENCE = 'only-managed'

$gpu = $null
try { $gpu = & nvidia-smi --query-gpu=name,memory.total,driver_version --format=csv,noheader 2>$null | Select-Object -First 1 } catch {}
if (-not $gpu) { throw '학습에는 NVIDIA GPU 가 필요한데, nvidia-smi 로 찾지 못했습니다 (드라이버 설치 확인)' }
Say "GPU: $gpu"

if (-not (Test-Path -LiteralPath "$here\.venv\pyvenv.cfg")) {
    Say 'Python 3.12 가상환경 만드는 중 (finetune\.venv)'
    & $uv venv --python 3.12 "$here\.venv" 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE) { throw '가상환경 만들기 실패' }
}
$home_ = (Get-Content -LiteralPath "$here\.venv\pyvenv.cfg" -Encoding UTF8 | Where-Object { $_ -match '^home\s*=' }) -replace '^home\s*=\s*', ''
$py = "$home_\python.exe"
if (-not (Test-Path -LiteralPath $py)) { throw "Python 을 찾지 못했습니다: $py (finetune\.venv 폴더를 지우고 다시 실행)" }
$sp = "$here\.venv\Lib\site-packages"
New-Item -ItemType Directory -Force $sp | Out-Null

Say '패키지 설치 중 (PyTorch CUDA 12.8 판 등). 처음에는 몇 분 걸립니다'
& $uv pip install --python $py --target $sp --torch-backend cu128 -r "$here\requirements.txt" 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE) { throw '패키지 설치 실패' }

$env:PYTHONPATH = $sp
$env:PYTHONNOUSERSITE = '1'
$ok = & $py -c "import torch; c = torch.cuda.is_available(); print('torch', torch.__version__, '/ CUDA', c, '/', torch.cuda.get_device_name(0) if c else '-', '/ cc', '%d.%d' % torch.cuda.get_device_capability(0) if c else '-')" 2>&1 | ForEach-Object { "$_" }
$ok | ForEach-Object { Say $_ }
if ($LASTEXITCODE) { throw 'PyTorch 를 불러오지 못했습니다(위 오류 확인). Microsoft Visual C++ 재배포 패키지가 없으면 설치한 뒤 다시 실행하세요.' }
if ("$ok" -notmatch 'CUDA True') { throw 'PyTorch 가 GPU 를 쓰지 못합니다. NVIDIA 드라이버를 최신으로 올린 뒤 다시 실행하세요.' }
if ("$ok" -match 'cc (\d+)\.' -and [int]$Matches[1] -lt 8) { throw '이 GPU 는 학습에 쓰는 bfloat16 을 제대로 지원하지 않습니다. RTX 30 시리즈 이상(compute capability 8.0+)이 필요합니다.' }
Say '준비 끝. 다음: .\run.cmd prep_data.py  (자세한 순서는 finetune\README.md)' 'Green'

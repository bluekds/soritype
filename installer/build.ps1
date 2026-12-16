# soritype 설치 프로그램 만들기 (installer\out\):
#   soritype-setup-<버전>.exe   전체 설치 (모델 포함, 약 1 GB) - 처음 설치용
#   soritype-update-<버전>.exe  업데이트 (코드만, 약 4 MB) - 이미 설치된 PC 용
#   powershell -ExecutionPolicy Bypass -File installer\build.ps1      (둘 다, 버전 = dictate.py 의 __version__)
#   ... -UpdateOnly  업데이트용만 (모델 불필요)
# Inno Setup 6 의 ISCC.exe 가 필요합니다 (-Iscc 로 지정, 없으면 흔한 위치를 찾음).
# 모델(gpu_int8, int8)은 git 에 없으니 models\ 에 있어야 합니다 (또는 -Models 로 지정).
param([string]$Version, [string]$Iscc, [string]$Models, [string]$Out, [switch]$UpdateOnly)
$codeVer = (Select-String -Path "$PSScriptRoot\..\dictate.py" -Pattern '^__version__ = "(.+)"').Matches[0].Groups[1].Value
if (-not $codeVer) { throw 'dictate.py 에서 __version__ 을 찾지 못했습니다' }
if (-not $Version) { $Version = $codeVer }
elseif ($Version -ne $codeVer) { throw "버전 불일치: -Version $Version, dictate.py $codeVer (dictate.py 의 __version__ 을 먼저 바꾸세요)" }
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
if (-not $Iscc) {
    $cands = @("$here\..\..\..\.cache\tools\innosetup\ISCC.exe",
               "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
               "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe")
    $Iscc = $cands | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $Iscc) { $Iscc = (Get-Command iscc -ErrorAction SilentlyContinue).Source }
}
if (-not $Iscc) { throw 'ISCC.exe 를 찾지 못했습니다. Inno Setup 6 을 설치하거나 -Iscc 로 경로를 주세요.' }
if (-not $Out) { $Out = "$here\out" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$made = @()
if (-not $UpdateOnly) {
    if (-not $Models) { $Models = "$here\..\models" }
    $Models = (Resolve-Path $Models).Path
    foreach ($n in 'gpu_int8', 'int8') {
        if (-not (Test-Path "$Models\$n\encoder.onnx")) { throw "모델이 없습니다: $Models\$n" }
    }
    & $Iscc /Q "/DAppVersion=$Version" "/DModelsDir=$Models" "/DOutDir=$Out" "$here\soritype.iss"
    if ($LASTEXITCODE) { throw "ISCC 실패 ($LASTEXITCODE)" }
    $made += "$Out\soritype-setup-$Version.exe"
}
& $Iscc /Q "/DAppVersion=$Version" /DUpdate "/DOutDir=$Out" "$here\soritype.iss"
if ($LASTEXITCODE) { throw "ISCC 실패 (업데이트용, $LASTEXITCODE)" }
$made += "$Out\soritype-update-$Version.exe"
Get-Item $made | Select-Object Name, @{n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }, @{n = 'SHA256'; e = { (Get-FileHash $_.FullName).Hash.ToLower() } }

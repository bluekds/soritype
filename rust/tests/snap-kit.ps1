param([Parameter(Mandatory)][string]$Packages)
$ErrorActionPreference='Stop'
$w=(Resolve-Path "$PSScriptRoot\..\..\..\..").Path
$env:TEMP=$env:TMP="$w\.cache\tmp"
. "$PSScriptRoot\..\target.ps1"
$root=[IO.Directory]::CreateDirectory("$env:TEMP\arm64-check").FullName
$kit=[IO.Directory]::CreateDirectory("$root\kit-$([guid]::NewGuid().ToString('N'))").FullName
$zip=@(Get-ChildItem -LiteralPath $Packages -Filter 'soritype-portable-*-arm64.zip')
if($zip.Count -ne 1){throw 'Provide one ARM64 portable'}
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::ExtractToDirectory($zip[0].FullName,$kit)
$probe="$env:CARGO_TARGET_DIR\aarch64-pc-windows-msvc\release\snapprobe.exe"
& "$PSScriptRoot\check-paths.ps1" -Exe $probe -Workspace $w
foreach ($file in @($probe,"$kit\soritype.exe") + @(Get-ChildItem "$kit\runtime\*.dll" | ForEach-Object {$_.FullName})) {
    $b=[IO.File]::ReadAllBytes($file)
    if ([BitConverter]::ToUInt16($b,[BitConverter]::ToInt32($b,60)+4) -ne 0xAA64) {throw "Expected ARM64: $file"}
}
Copy-Item -LiteralPath $probe -Destination "$kit\snapprobe.exe"
Copy-Item -LiteralPath "$PSScriptRoot\snap-run.ps1" -Destination "$kit\run.ps1"
@'
@echo off
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0run.ps1"
echo See results.txt
pause
'@ | Set-Content "$kit\run.cmd" -Encoding ASCII
$pcm=[IO.Directory]::CreateDirectory("$kit\samples").FullName
$src="$env:TEMP\parity"
$rows=Get-Content "$src\cpu.jsonl" -Encoding UTF8 -First 30 | ForEach-Object {$_|ConvertFrom-Json}
if ($rows.Count -ne 30) {throw 'Missing FLEURS reference'}
$labels=$rows | ForEach-Object {$_.ref}
[IO.File]::WriteAllText("$pcm\labels.json",($labels|ConvertTo-Json))
foreach($i in 0..29){
    if($rows[$i].id -notlike 'fleurs_test_*' -or (Get-FileHash "$src\$i.pcm").Hash -ne $rows[$i].sha){throw "Public fixture mismatch: $i"}
    Copy-Item "$src\$i.pcm" $pcm
}
'Google and FLEURS contributors (Conneau et al., 2022). Korean test 0-29, mono 16 kHz float32 PCM and reference text, x64 model tokens. https://huggingface.co/datasets/google/fleurs CC BY 4.0 https://creativecommons.org/licenses/by/4.0/' | Set-Content "$pcm\LICENSE.txt" -Encoding ASCII
& "$env:CARGO_TARGET_DIR\release\snapprobe.exe" $pcm "$w\.cache\soritype-runtime\cpu" "$PSScriptRoot\..\..\models" reference
if($LASTEXITCODE){throw 'x64 baseline'}
$out="$root\arm64-check.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($kit,"$kit.zip")
if ((Get-Item "$kit.zip").Length -gt 50MB) {throw 'Unexpected kit size'}
[IO.File]::Copy("$kit.zip",$out,$true)
Remove-Item -LiteralPath "$kit.zip"
Get-Item $out | Select-Object FullName,Length
Get-FileHash $out

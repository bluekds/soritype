# Run after building. Do not launch the installed app or open an audio stream.
param([string]$Dumpbin = 'dumpbin.exe', [switch]$DebugBuild)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..\..\..").Path
$rt = "$root\.cache\soritype-runtime"
$out = "$root\.cache\tmp\parity"
$models = (Resolve-Path "$PSScriptRoot\..\..\models").Path
$profile = if ($DebugBuild) { 'debug' } else { 'release' }
$bin = "$env:CARGO_TARGET_DIR\$profile"
$app = "$bin\soritype.exe"
if (!$DebugBuild) { & "$PSScriptRoot\check-paths.ps1" -Exe $app -Workspace $root }
New-Item -ItemType Directory -Force $out | Out-Null
foreach ($dll in $app,"$rt\cuda\onnxruntime.dll","$rt\cuda\onnxruntime_providers_cuda.dll","$rt\cuda\libportaudio64bit.dll") {
    $log = & $Dumpbin /dependents "$dll"
    if ($LASTEXITCODE) { throw "dumpbin $dll" }
    if ($dll -eq $app -and ($log -match '^\s+(VCRUNTIME|MSVCP|api-ms-win-crt)')) { throw 'dynamic CRT' }
    $log | Set-Content -Encoding UTF8 "$out\$profile-$([IO.Path]::GetFileName($dll)).imports.txt"
}
function Test-SoritypeCommand([int]$Expected, [string[]]$Options) {
    $ErrorActionPreference = 'Continue'
    $text = & $app @Options 2> "$out\$profile-stderr-$Expected.txt" | Out-String
    $ErrorActionPreference = 'Stop'
    if ($LASTEXITCODE -ne $Expected) { throw "$Options returned $LASTEXITCODE, expected $Expected" }
    if ($Expected -eq 0 -and !$text.Trim()) { throw 'missing redirected output' }
    "$Expected $Options $text"
}
function Test-Pipe([string]$Options,[int]$Expected,[bool]$ReadError,[bool]$Closed) {
    $p = [Diagnostics.Process]::new()
    $p.StartInfo.FileName = $app
    $p.StartInfo.Arguments = $Options
    $p.StartInfo.UseShellExecute = $false
    $p.StartInfo.RedirectStandardError = $ReadError
    $p.StartInfo.RedirectStandardOutput = !$ReadError
    try {
        [void]$p.Start()
        $reader = if ($ReadError) { $p.StandardError } else { $p.StandardOutput }
        if ($Closed) { $reader.Close() }
        elseif (!$reader.ReadToEnd().Trim()) { throw "empty partial redirect: $Options" }
        $p.WaitForExit()
        if ($p.ExitCode -ne $Expected) { throw "partial redirect: $Options returned $($p.ExitCode)" }
    } finally { $p.Dispose() }
}
$previous = $env:PATH
$visible = $env:CUDA_VISIBLE_DEVICES
$fake = "$out\fake-$([guid]::NewGuid())"
New-Item -ItemType Directory $fake | Out-Null
foreach ($name in 'onnxruntime','onnxruntime_providers_shared','onnxruntime_providers_cuda','cublas64_13','nvrtc64_130_0','cudnn64_9','libportaudio64bit') {
    [IO.File]::WriteAllText("$fake\$name.dll",'invalid')
}
Push-Location -LiteralPath $fake
try {
    $env:PATH = "$fake;$env:SystemRoot\System32;$env:SystemRoot"
    foreach ($closed in $false,$true) {
        Test-Pipe '--version' 0 $false $closed
        Test-Pipe '--invalid' 2 $true $closed
    }
    Test-Pipe ('--self-test --device cpu --runtime "' + $rt + '\cpu" --models "' + $models + '"') 0 $false $true
    & "$bin\devices.exe" "$rt\cpu"
    if ($LASTEXITCODE) { throw 'PortAudio' }
    Test-SoritypeCommand 0 @('--version')
    foreach ($d in 'cpu','cuda') {
        Test-SoritypeCommand 0 @('--self-test','--device',$d,'--runtime',"$rt\$d",'--models',$models)
    }
    # Keep the output shape valid but deliberately detokenize every prediction incorrectly.
    $wrong="$fake\wrong"
    [void][IO.Directory]::CreateDirectory("$wrong\int8")
    try {
        foreach($name in 'encoder.onnx','decoder.onnx','mel_filters.npy'){
            [IO.File]::Copy("$models\int8\$name","$wrong\int8\$name")
        }
        [IO.File]::Copy("$models\silero_vad.onnx","$wrong\silero_vad.onnx")
        $count=([IO.File]::ReadAllText("$models\int8\vocab.json") | ConvertFrom-Json).Count
        [IO.File]::WriteAllText("$wrong\int8\vocab.json",('['+('"X",' * ($count-1))+'"X"]'))
        Test-SoritypeCommand 6 @('--self-test','--device','cpu','--runtime',"$rt\cpu",'--models',$wrong)
    } finally { [IO.Directory]::Delete($wrong,$true) }
    # Inspect only this probe's own dependency paths, including lazy CUDA imports.
    $probe = Start-Process -FilePath $app -WindowStyle Hidden -PassThru -ArgumentList (
        '--self-test --device cuda --runtime "' + $rt + '\cuda" --models "' + $models + '"')
    $loaded = @{}
    while (!$probe.HasExited) {
        try {
            $probe.Refresh()
            foreach ($m in $probe.Modules) {
                if ($m.ModuleName -match '^(onnxruntime|cublas|cudnn|cudart|nvrtc|nvJitLink|cufft|msvcp140|vcruntime140)') {
                    $loaded[$m.ModuleName] = $m.FileName
                }
            }
        } catch { if (!$probe.HasExited) { throw } }
        Start-Sleep -Milliseconds 40
    }
    $loaded.Values | Sort-Object | Set-Content "$out\$profile-loaded.txt" -Encoding UTF8
    if ($probe.ExitCode -ne 0 -or !$loaded.ContainsKey('onnxruntime_providers_cuda.dll')) { throw 'CUDA runtime probe' }
    foreach ($path in $loaded.Values) {
        if ((Split-Path $path -Parent) -ine "$rt\cuda") { throw "Unexpected module: $path" }
    }
    Test-SoritypeCommand 2 @('--self-test')
    Test-SoritypeCommand 3 @('--self-test','--device','cuda','--runtime',"$rt\cpu",'--models',$models)
    Test-SoritypeCommand 4 @('--self-test','--device','cpu','--runtime',"$rt\cpu",'--models',$out)
    # Load a valid ONNX graph with an incompatible input signature as the VAD.
    $bad = "$out\bad-input"
    New-Item -ItemType Directory -Force "$bad\int8" | Out-Null
    foreach ($name in 'vocab.json','mel_filters.npy','encoder.onnx','decoder.onnx') {
        if (!(Test-Path "$bad\int8\$name")) {
            Copy-Item -LiteralPath "$models\int8\$name" -Destination "$bad\int8\$name"
        }
    }
    if (!(Test-Path "$bad\silero_vad.onnx")) {
        Copy-Item -LiteralPath "$models\int8\decoder.onnx" -Destination "$bad\silero_vad.onnx"
    }
    Test-SoritypeCommand 5 @('--self-test','--device','cpu','--runtime',"$rt\cpu",'--models',$bad)
    # Broken protobuf is a model error even on a working CUDA installation.
    $brokenModel = "$bad\gpu_int8"
    New-Item -ItemType Directory -Force $brokenModel | Out-Null
    foreach ($name in 'vocab.json','mel_filters.npy') {
        Copy-Item -LiteralPath "$models\gpu_int8\$name" -Destination "$brokenModel\$name"
    }
    [IO.File]::WriteAllBytes("$brokenModel\encoder.onnx", [byte[]](255,255,255))
    Test-SoritypeCommand 4 @('--self-test','--device','cuda','--runtime',"$rt\cuda",'--models',$bad)
    $env:CUDA_VISIBLE_DEVICES = '-1'
    Test-SoritypeCommand 3 @('--self-test','--device','cuda','--runtime',"$rt\cuda",'--models',$models)
    $env:CUDA_VISIBLE_DEVICES = $visible

    # Unique destination. File.Copy creates independent files, never hard links.
    $copy = "$out\broken-$([guid]::NewGuid())"
    New-Item -ItemType Directory $copy | Out-Null
    try {
        foreach ($file in Get-ChildItem "$rt\cuda\*.dll") {
            [IO.File]::Copy($file.FullName, "$copy\$($file.Name)", $false)
        }
        [IO.File]::WriteAllText("$copy\cudnn_ops64_9.dll",'invalid')
        $ErrorActionPreference = 'Continue'
        & $app --self-test --device cuda --runtime $copy --models $models 2> "$out\$profile-cudnn.txt" | Out-Null
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        if ($code -notin 3,5) { throw "bad cuDNN returned $code" }
        "$code broken cuDNN"
    } finally {
        Get-ChildItem -LiteralPath $copy -File | Remove-Item
        Remove-Item -LiteralPath $copy
    }
} finally {
    Pop-Location
    $env:PATH = $previous
    $env:CUDA_VISIBLE_DEVICES = $visible
    Get-ChildItem -LiteralPath $fake -File | Remove-Item
    Remove-Item -LiteralPath $fake
}

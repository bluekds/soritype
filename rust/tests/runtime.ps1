# Run from Windows PowerShell. Use separate, previously unused directories for new versions.
param([string]$Root = (Resolve-Path "$PSScriptRoot\..\..\..\..").Path)
$ErrorActionPreference = 'Stop'
$sp = "$Root\.venv\Lib\site-packages"
$capi = "$sp\onnxruntime\capi"
$cu = "$sp\nvidia\cu13\bin\x86_64"
$base = "$Root\.cache\soritype-runtime"
foreach ($kind in 'cpu','cuda','full') {
    $dir = "$base\$kind"
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $files = @("$capi\onnxruntime.dll","$capi\onnxruntime_providers_shared.dll",
        "$sp\_sounddevice_data\portaudio-binaries\libportaudio64bit.dll")
    $files += 'msvcp140','msvcp140_1','vcruntime140','vcruntime140_1' |
        ForEach-Object { "$Root\.cache\soritype-vc\$_.dll" }
    if ($kind -ne 'cpu') {
        $files += "$capi\onnxruntime_providers_cuda.dll"
        $dnn = Get-ChildItem "$sp\nvidia\cudnn\bin\*.dll"
        if ($dnn.Count -ne 10) { throw 'Unexpected cuDNN set' }
        $files += $dnn.FullName
        if ($kind -eq 'full') { $files += (Get-ChildItem "$cu\*.dll").FullName }
        else { $files += "$cu\cudart64_13.dll","$cu\cublas64_13.dll","$cu\cublasLt64_13.dll" }
    }
    foreach ($src in $files) {
        $dest = Join-Path $dir (Split-Path $src -Leaf)
        if (!(Test-Path -LiteralPath $dest)) { New-Item -ItemType HardLink -Path $dest -Target $src | Out-Null }
        elseif ((Get-FileHash $src).Hash -ne (Get-FileHash $dest).Hash) { throw "Stale DLL: $dest" }
    }
    $actual = Get-ChildItem "$dir\*.dll"
    if ($actual.Count -ne $files.Count) { throw "Unexpected files in $dir" }
    "$kind DLLs: $($actual.Count), bytes: $(($actual | Measure-Object Length -Sum).Sum)"
}

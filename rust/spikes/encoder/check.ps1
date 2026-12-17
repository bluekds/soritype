$ErrorActionPreference = 'Stop'
$f = (Resolve-Path "$PSScriptRoot\..\..\..\..\..").Path
$p = "$f\.venv\Lib\site-packages"
$env:TEMP = $env:TMP = "$f\.cache\tmp"
$env:CARGO_TARGET_DIR = "$env:TEMP\soritype-target"
$env:CUDA_CACHE_DISABLE = '1'
& "$f\scripts\cargo.cmd" build --locked --manifest-path "$PSScriptRoot\Cargo.toml"
if ($LASTEXITCODE) { throw 'build' }
$stage = Join-Path $env:TEMP ("ort-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $stage | Out-Null
$oldPath = $env:Path
try {
    $env:Path = "$stage;$env:SystemRoot\System32;$env:SystemRoot"
    Copy-Item "$p\onnxruntime\capi\onnxruntime.dll" $stage
    foreach ($mode in 'cpu','cuda') {
        if ($mode -eq 'cuda') {
            Copy-Item "$p\onnxruntime\capi\onnxruntime_providers_cuda.dll","$p\onnxruntime\capi\onnxruntime_providers_shared.dll","$p\nvidia\cu13\bin\x86_64\*.dll","$p\nvidia\cudnn\bin\*.dll" $stage
        }
        ($bytes = (Get-ChildItem $stage | Measure-Object Length -Sum).Sum)
        $lines = & "$env:CARGO_TARGET_DIR\debug\encoder.exe" $mode $stage
        $lines
        if ($LASTEXITCODE) { throw $mode }
        $profile = ($lines[-1] -replace '^profile ','') | ConvertFrom-Json
        $eps = (Get-Content -Raw -LiteralPath $profile | ConvertFrom-Json).args.provider
        $eps | Group-Object | Format-Table Name,Count
        if ($eps -notcontains "${mode}ExecutionProvider") { throw "missing EP: $mode" }
    }
} finally {
    $env:Path = $oldPath
    if ((Split-Path $stage -Parent) -eq "$f\.cache\tmp" -and (Split-Path $stage -Leaf) -match '^ort-[0-9a-f-]{36}$') {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}

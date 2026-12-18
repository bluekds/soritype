param([string]$Version,[string]$Iscc,[string]$Models,[string]$Out,[switch]$UpdateOnly,[switch]$Python,
      [string]$Runtime,[string]$Packages)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..").ProviderPath
$work=(Resolve-Path -LiteralPath "$root\..\..").ProviderPath
$env:TEMP=$env:TMP="$work\.cache\tmp"
$env:CARGO_TARGET_DIR="$env:TEMP\soritype-target"
$cargo="$work\scripts\cargo.cmd"
if (!$Out) { $Out="$env:TEMP\soritype-packages" }
$Out=[IO.Directory]::CreateDirectory($Out).FullName
if ($Python) {
    & "$PSScriptRoot\build-python.ps1" -Out $Out -Version $Version -Iscc $Iscc -Models $Models -UpdateOnly:$UpdateOnly
    return
}
if (!$Iscc) {
    $Iscc=@("$work\.cache\tools\innosetup\ISCC.exe","$([Environment]::GetFolderPath('ProgramFilesX86'))\Inno Setup 6\ISCC.exe",
            "$env:ProgramFiles\Inno Setup 6\ISCC.exe","$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") |
        Where-Object { [IO.File]::Exists($_) } | Select-Object -First 1
    if (!$Iscc) { $Iscc=(Get-Command ISCC.exe).Source }
}
if (!$Runtime) { $Runtime="$work\.cache\soritype-runtime\cpu" }
if (!$Packages) { $Packages="$work\.venv\Lib\site-packages" }
if (!$Models) { $Models="$root\models" }
$manifest=Get-Content -LiteralPath "$root\rust\src\update\manifest.json" -Encoding UTF8 -Raw | ConvertFrom-Json
Push-Location -LiteralPath "$root\rust"
try {
    $meta=(& $cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc | Out-String) | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata' }
    $v=($meta.packages | Where-Object id -eq $meta.resolve.root).version
    if (!$v -or ($Version -and $v -cne $Version) -or $v -cnotmatch '^\d+\.\d+\.\d+(-[a-zA-Z0-9.-]+)?$') {throw "Version mismatch: $Version / $v"}
    $Version=$v
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$root\rust\build-release.ps1"
    if ($LASTEXITCODE) {throw 'build-release'}
    $exe="$env:CARGO_TARGET_DIR\release\soritype.exe"
    & "$root\rust\tests\check-paths.ps1" -Exe $exe -Workspace $work
    $reported=(& $exe --version | Out-String).Trim()
    if ($LASTEXITCODE -or $reported -cne "soritype $Version") {throw "Binary mismatch: $reported"}
    $stage=[IO.Directory]::CreateDirectory("$env:TEMP\soritype-pack-$([guid]::NewGuid().ToString('N'))").FullName
    $payload="$stage\payload"
    foreach($dir in 'runtime\licenses','models') { [void][IO.Directory]::CreateDirectory("$payload\$dir") }
    function Copy-CheckedFile($source,$dest,$pin) {
        [IO.File]::Copy($source,$dest)
        if ($pin -and ((Get-Item -LiteralPath $dest).Length -ne $pin.size -or (Get-FileHash -LiteralPath $dest).Hash -ne $pin.sha)) {throw "Manifest mismatch: $dest"}
    }
    Copy-CheckedFile $exe "$payload\soritype.exe"
    foreach($pin in $manifest.core){ Copy-CheckedFile "$Runtime\$($pin.name)" "$payload\runtime\$($pin.to)" $pin }
    foreach($name in 'silero_vad.onnx','SILERO_VAD_LICENSE.txt','COHERE_MODEL_LICENSE.txt'){Copy-CheckedFile "$Models\$name" "$payload\models\$name"}
    if ((Get-FileHash -LiteralPath "$payload\models\silero_vad.onnx").Hash -ne 'f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31'){throw 'Silero mismatch'}
    foreach($name in 'LICENSE','THIRD_PARTY_NOTICES.md'){Copy-CheckedFile "$root\$name" "$payload\runtime\licenses\$name"}
    foreach($pin in $manifest.wheels[0].members | Where-Object to -like 'licenses/*'){
        Copy-CheckedFile "$Packages\$($pin.name)" "$payload\runtime\licenses\ORT-$([IO.Path]::GetFileName($pin.name))" $pin
    }
    Copy-CheckedFile "$PSScriptRoot\PortAudio-LICENSE.txt" "$payload\runtime\licenses\PortAudio-LICENSE.txt"
    foreach($name in 'setup.ps1','setup.cmd','paths.ps1'){Copy-CheckedFile "$PSScriptRoot\runtime\$name" "$payload\runtime\$name"}
    Copy-CheckedFile "$root\rust\src\update\manifest.json" "$payload\runtime\manifest.json"
    & "$PSScriptRoot\notices.ps1" -Meta $meta -Dest "$payload\runtime\licenses" -Work $work
    [IO.File]::WriteAllText("$stage\soritype.install",$Version)
    # Whitelist external files and specify their sizes before PrepareToInstall downloads them.
    $external=foreach($model in $manifest.models){
        foreach($pin in $model.members){@{path="models\$($pin.name)";size=$pin.size;check="Install$($model.file.id)"}}
    }
    $gpu=@($manifest.core)+@($manifest.wheels|ForEach-Object {$_.members})
    foreach($pin in $gpu){$external+=@{path="runtime\$Version\win-x64-gpu\$($pin.to)";size=$pin.size;check="InstallRuntime"}}
    $lines=foreach($item in $external){
        $path=$item.path.Replace('/','\')
        'Source: "{tmp}\payload\'+$path+'"; DestDir: "{app}\'+[IO.Path]::GetDirectoryName($path)+'"; ExternalSize: '+$item.size+'; Flags: external ignoreversion; Check: '+$item.check
    }
    [IO.File]::WriteAllLines("$stage\external.iss",[string[]]$lines,[Text.Encoding]::UTF8)
    $made=@()
    foreach($kind in 'update','setup'){
        if($UpdateOnly -and $kind -eq 'setup'){continue}
        $argsIS=@("/DAppVersion=$Version","/DStage=$stage","/DOutDir=$Out")
        if($kind -eq 'update'){$argsIS+='/DUpdate'}
        & $Iscc @argsIS "$PSScriptRoot\soritype.iss" | Tee-Object -FilePath "$Out\$kind-build.log" | Out-Null
        if($LASTEXITCODE){throw "ISCC $kind"}
        $path="$Out\soritype-$kind-$Version.exe"
        if($kind -eq 'update' -and (Get-Item -LiteralPath $path).Length -gt 64MB){throw 'Update exceeds 64 MiB'}
        $made+=$path
    }
    if(!$UpdateOnly){
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip="$Out\soritype-portable-$Version.zip"
        Add-Type -AssemblyName System.IO.Compression
        $archive=[IO.Compression.ZipFile]::Open("$stage\portable.zip",[IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach($item in Get-ChildItem -LiteralPath $payload -File -Recurse) {
                $relative=$item.FullName.Substring($payload.Length+1).Replace('\','/')
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive,$item.FullName,$relative)
            }
        } finally { $archive.Dispose() }
        [IO.File]::Copy("$stage\portable.zip",$zip,$true)
        $made+=$zip
    }
    Get-ChildItem -LiteralPath $payload -Recurse -File | ForEach-Object {
        [pscustomobject]@{name=$_.FullName.Substring($payload.Length+1);size=$_.Length;sha=(Get-FileHash -LiteralPath $_.FullName).Hash}
    } | ConvertTo-Json | Set-Content -LiteralPath "$Out\payload.json" -Encoding UTF8
    foreach($path in $made){ "$([IO.Path]::GetFileName($path)) $((Get-Item -LiteralPath $path).Length) $((Get-FileHash -LiteralPath $path).Hash)" }
} finally { Pop-Location }

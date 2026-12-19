param([string]$Version,[string]$Iscc,[string]$Models,[string]$Out,[switch]$UpdateOnly,
      [string]$Runtime,[string]$Packages,[switch]$InstallTest,[ValidateSet('both','x64','arm64')][string]$Arch='both',[string]$ArmRedist)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..").ProviderPath
$work=(Resolve-Path -LiteralPath "$root\..\..").ProviderPath
. "$root\rust\temp.ps1"
. "$root\rust\target.ps1"
$cargo="$work\scripts\cargo.cmd"
$profile='release'
$extra=@()
if ($InstallTest) {
    if (!$UpdateOnly -or $Out) {throw 'install-test requires -UpdateOnly and a fixed test output directory (omit -Out)'}
    $profile='install-test'
    $extra+='-InstallTest'
    $Out="$env:TEMP\install-test\packages-no-ready"
}
if (!$Out) { $Out="$env:TEMP\soritype-packages" }
$Out=[IO.Directory]::CreateDirectory($Out).FullName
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
$stage=$null
Push-Location -LiteralPath "$root\rust"
try {
    $meta=(& $cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc | Out-String) | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata' }
    $v=($meta.packages | Where-Object id -eq $meta.resolve.root).version
    if (!$v -or ($Version -and $v -cne $Version) -or $v -cnotmatch '^\d+\.\d+\.\d+(-[a-zA-Z0-9.-]+)?$') {throw "Version mismatch: $Version / $v"}
    $Version=$v
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$root\rust\build-release.ps1" -Arch $Arch @extra
    if ($LASTEXITCODE) {throw 'build-release'}
    $arches=if($Arch -eq 'both'){'x64','arm64'}else{@($Arch)}
    $suffix=if($Arch -eq 'both'){''}else{"-$Arch"}
    $stage=[IO.Directory]::CreateDirectory("$env:TEMP\soritype-pack-$([guid]::NewGuid().ToString('N'))").FullName
    $spec=@()
    $names=@()
    $common=@{}
    $sharedNames=$null
    foreach($cpu in $arches) {
    $dir=$env:CARGO_TARGET_DIR
    if($cpu -eq 'arm64'){$dir+='\aarch64-pc-windows-msvc'}
    $exe="$dir\$profile\soritype.exe"
    & "$root\rust\tests\check-paths.ps1" -Exe $exe -Workspace $work -InstallTest:$InstallTest
    if($cpu -eq 'x64'){
        $reported=(& $exe --version | Out-String).Trim()
        if ($LASTEXITCODE -or $reported -cne "soritype $Version") {throw "Binary mismatch: $reported"}
    }
    $payload="$stage\$cpu"
    foreach($dir in 'runtime\licenses','models') { [void][IO.Directory]::CreateDirectory("$payload\$dir") }
    function Copy-CheckedFile($source,$dest,$pin) {
        [IO.File]::Copy($source,$dest)
        if ($pin -and ((Get-Item -LiteralPath $dest).Length -ne $pin.size -or (Get-FileHash -LiteralPath $dest).Hash -ne $pin.sha)) {throw "Manifest mismatch: $dest"}
    }
    Copy-CheckedFile $exe "$payload\soritype.exe"
    if($cpu -eq 'arm64'){
        & "$root\rust\arm-runtime.ps1" -Dest "$payload\runtime" -Redist $ArmRedist
    } else { foreach($pin in $manifest.core){ Copy-CheckedFile "$Runtime\$($pin.name)" "$payload\runtime\$($pin.to)" $pin } }
    foreach($name in 'silero_vad.onnx','SILERO_VAD_LICENSE.txt','COHERE_MODEL_LICENSE.txt'){Copy-CheckedFile "$Models\$name" "$payload\models\$name"}
    if ((Get-FileHash -LiteralPath "$payload\models\silero_vad.onnx").Hash -ne 'f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31'){throw 'Silero mismatch'}
    foreach($name in 'LICENSE','THIRD_PARTY_NOTICES.md'){Copy-CheckedFile "$root\$name" "$payload\runtime\licenses\$name"}
    if($cpu -eq 'x64'){foreach($pin in $manifest.wheels[0].members | Where-Object to -like 'licenses/*'){
        Copy-CheckedFile "$Packages\$($pin.name)" "$payload\runtime\licenses\ORT-$([IO.Path]::GetFileName($pin.name))" $pin
    }
    }
    Copy-CheckedFile "$PSScriptRoot\MOONSHINE-LICENSE.txt" "$payload\runtime\licenses\MOONSHINE-LICENSE.txt"
    Copy-CheckedFile "$PSScriptRoot\PortAudio-LICENSE.txt" "$payload\runtime\licenses\PortAudio-LICENSE.txt"
    foreach($name in 'setup.ps1','setup.cmd','paths.ps1'){Copy-CheckedFile "$PSScriptRoot\runtime\$name" "$payload\runtime\$name"}
    Copy-CheckedFile "$root\rust\src\update\manifest.json" "$payload\runtime\manifest.json"
    & "$PSScriptRoot\notices.ps1" -Meta $meta -Dest "$payload\runtime\licenses" -Work $work
    foreach($name in 'LICENSE','THIRD_PARTY_NOTICES.md','PortAudio-LICENSE.txt','Rust-crates.txt') {
        $p="$payload\runtime\licenses\$name"
        [IO.File]::WriteAllText($p,[IO.File]::ReadAllText($p).Replace(([string][char]13+[char]10),[string][char]10))
    }
    $p="$payload\runtime\manifest.json"
    [IO.File]::WriteAllText($p,[IO.File]::ReadAllText($p).Replace(([string][char]13+[char]10),[string][char]10))
    foreach($name in 'SILERO_VAD_LICENSE.txt','COHERE_MODEL_LICENSE.txt') {
        $p="$payload\models\$name"
        [IO.File]::WriteAllText($p,[IO.File]::ReadAllText($p).Replace(([string][char]13+[char]10),[string][char]10))
    }
    if($cpu -eq 'arm64'){
        $p="$payload\runtime\manifest.json"
        $json=[IO.File]::ReadAllText($p)
        $entries=foreach($dll in Get-ChildItem "$payload\runtime\*.dll" | Sort-Object Name){
            $hash=(Get-FileHash -LiteralPath $dll.FullName).Hash.ToLowerInvariant()
            @('    {',('      "name": "'+$dll.Name+'",'),('      "to": "'+$dll.Name+'",'),('      "size": '+$dll.Length+','),('      "sha": "'+$hash+'"'),'    }') -join [char]10
        }
        $start=$json.IndexOf('  "wheels":')
        $end=$json.IndexOf('  "legacy":')
        if($start -lt 0 -or $end -le $start){throw 'Unexpected runtime manifest schema'}
        $text=$json.Substring(0,$start)+'  "wheels": [],'+[char]10+'  "core": ['+[char]10+($entries -join (','+[char]10))+[char]10+'  ],'+[char]10+$json.Substring($end)
        $null=$text|ConvertFrom-Json
        [IO.File]::WriteAllText($p,$text)
    }
    $shared=@()
    $listing=foreach($item in Get-ChildItem -LiteralPath $payload -Recurse -File){
        $rel=$item.FullName.Substring($payload.Length+1)
        $names+=$rel
        $hash=(Get-FileHash -LiteralPath $item.FullName).Hash
        $machine=$null
        $condition=''
        $src=$item.FullName
        $dst='{app}'+[IO.Path]::GetDirectoryName('\'+$rel).TrimEnd('\')
        if ($item.Extension -in '.exe','.dll' -or $rel -eq 'runtime\manifest.json') {
            if($item.Extension -ne '.json'){
                $bytes=[IO.File]::ReadAllBytes($src)
                if($item.Extension -eq '.exe' -and ![Text.Encoding]::ASCII.GetString($bytes).Contains("soritype $Version`n")){throw "Embedded version mismatch: $cpu"}
                $machine=[BitConverter]::ToUInt16($bytes,[BitConverter]::ToInt32($bytes,60)+4).ToString('X4')
                if(($cpu -eq 'arm64' -and $machine -ne 'AA64') -or ($cpu -eq 'x64' -and $machine -ne '8664')){throw "Bad $cpu PE: $rel $machine"}
            }
            $condition=if ($cpu -eq 'arm64'){'; Check: IsArm64'}else{'; Check: not IsArm64'}
            $spec+='Source: "'+$src+'"; DestDir: "{tmp}"; DestName: "'+$cpu+'-'+$item.Name+'"; Flags: dontcopy'
        }
        [pscustomobject]@{name=$rel;size=$item.Length;sha=$hash;machine=$machine}
        if(!$condition){
            $shared+=$rel
            if($common.ContainsKey($rel)){if($common[$rel] -ne $hash){throw "Shared file differs: $rel"};continue}
            $common[$rel]=$hash
        }
        $spec+='Source: "'+$src+'"; DestDir: "'+$dst+'"; Flags: ignoreversion'+$condition
    }
    if ($null -eq $sharedNames) {$sharedNames=$shared}
    elseif (Compare-Object $sharedNames $shared -CaseSensitive){throw 'Asymmetric shared payload names'}
    $listing|ConvertTo-Json|Set-Content -LiteralPath "$Out\payload-$cpu.json" -Encoding UTF8
    }
    [IO.File]::WriteAllLines("$stage\files.iss",[string[]]$spec,[Text.Encoding]::UTF8)
    [IO.File]::WriteAllText("$stage\soritype.install",$Version)
    # Whitelist external files and specify their sizes before PrepareToInstall downloads them.
    # Setup offers only the standard packs. Optional CPU models are installed in-app.
    $external=foreach($model in $manifest.models){
        if($model.file.id -notin 'int8','gpu_int8'){continue}
        foreach($pin in $model.members){@{path="models\$($pin.name)";size=$pin.size;check="Install$($model.file.id)"}}
    }
    # Generate a rollback list from the exact package (including nested notices).
    $backup=@('soritype.install','runtime\self-test.sha256')+@($names|Sort-Object -Unique)
    $code=@('procedure BackupRust(Save: Boolean);','begin')
    foreach($rel in $backup){$code+="  SaveOrRestore('$rel',Save);"}
    $code+='end;'
    # Keep recovery code inside the uninstaller, independent of the installed runtime.
    $code+='procedure WriteSupport;'
    $code+='begin'
    foreach($name in 'paths.ps1','setup.ps1'){
        $b64=[Convert]::ToBase64String([IO.File]::ReadAllBytes("$payload\runtime\$name"))
        for($i=0;$i -lt $b64.Length;$i+=512) {
            $part=$b64.Substring($i,[Math]::Min(512,$b64.Length-$i))
            $code+="  if not SaveStringToFile(Work+'\$name.b64','$part',True) then RaiseException('Support extraction failed');"
        }
    }
    $code+='end;'
    [IO.File]::WriteAllLines("$stage\backup.iss",[string[]]$code,[Text.Encoding]::UTF8)
    Copy-CheckedFile "$root\replacements.txt" "$stage\replacements.txt"
    Copy-CheckedFile "$PSScriptRoot\bootstrap.cmd" "$stage\bootstrap.cmd"
    $epoch=[DateTime]::new(2025,1,1,0,0,0,[DateTimeKind]::Utc)
    foreach($item in Get-ChildItem -LiteralPath $stage -Recurse -File){$item.LastWriteTimeUtc=$epoch}
    $lines=foreach($item in $external){
        $path=$item.path.Replace('/','\')
        'Source: "{tmp}\payload\'+$path+'"; DestDir: "{app}\'+[IO.Path]::GetDirectoryName($path)+'"; ExternalSize: '+$item.size+'; Flags: external ignoreversion; Check: '+$item.check
    }
    [IO.File]::WriteAllLines("$stage\external.iss",[string[]]$lines,[Text.Encoding]::UTF8)
    $made=@()
    foreach($kind in 'update','setup'){
        if($UpdateOnly -and $kind -eq 'setup'){continue}
        $argsIS=@("/DAppVersion=$Version","/DStage=$stage","/DOutDir=$Out","/DDriverMin=$($manifest.driver_min)","/DSmMin=$($manifest.sm_min)","/DSmMax=$($manifest.sm_max)")
        if($Arch -ne 'both'){$argsIS+="/DOnly$Arch"}
        if($kind -eq 'update'){$argsIS+='/DUpdate'}
        if($InstallTest){$argsIS+='/DNoReadyTest'}
        & $Iscc @argsIS "$PSScriptRoot\soritype.iss" | Tee-Object -FilePath "$Out\$kind-build.log" | Out-Null
        if($LASTEXITCODE){throw "ISCC $kind"}
        $path="$Out\soritype-$kind-$Version$suffix.exe"
        if($InstallTest){$path="$Out\TEST-ONLY-no-ready-$Version.exe"}
        if($kind -eq 'update' -and (Get-Item -LiteralPath $path).Length -gt 64MB){throw 'Update exceeds 64 MiB'}
        $made+=$path
    }
    $portable=[ordered]@{version=$Version}
    if(!$UpdateOnly){foreach($cpu in $arches){
        $payload="$stage\$cpu"
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip="$Out\soritype-portable-$Version-$cpu.zip"
        Add-Type -AssemblyName System.IO.Compression
        $archive=[IO.Compression.ZipFile]::Open("$stage\portable-$cpu.zip",[IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach($item in Get-ChildItem -LiteralPath $payload -File -Recurse) {
                $relative=$item.FullName.Substring($payload.Length+1).Replace('\','/')
                $entry=$archive.CreateEntry($relative)
                $entry.LastWriteTime=[DateTimeOffset]::new($epoch)
                $inputFile=$item.OpenRead()
                try {
                    $outputStream=$entry.Open()
                    try {$inputFile.CopyTo($outputStream)} finally {$outputStream.Dispose()}
                } finally {$inputFile.Dispose()}
            }
        } finally { $archive.Dispose() }
        [IO.File]::Copy("$stage\portable-$cpu.zip",$zip,$true)
        $made+=$zip
        $portable[$cpu]=[ordered]@{size=(Get-Item -LiteralPath $zip).Length;sha256=(Get-FileHash -LiteralPath $zip).Hash.ToLowerInvariant()}
    }
    }
    if (!$UpdateOnly -and $Arch -eq 'both') {
        $pins="$PSScriptRoot\portable.json"
        $json=($portable | ConvertTo-Json -Compress)+[char]10
        if (![IO.File]::Exists($pins) -or [IO.File]::ReadAllText($pins) -cne $json) {
            [IO.File]::WriteAllText($pins,$json)
        }
    }
    foreach($path in $made){ "$([IO.Path]::GetFileName($path)) $((Get-Item -LiteralPath $path).Length) $((Get-FileHash -LiteralPath $path).Hash)" }
} finally {
    Pop-Location
    if ($stage -and [IO.Path]::GetDirectoryName($stage) -eq [IO.Path]::GetFullPath($env:TEMP) -and [IO.Path]::GetFileName($stage) -match '^soritype-pack-[a-f0-9]{32}$') {
        . "$PSScriptRoot\runtime\paths.ps1"
        Remove-SoriTree $env:TEMP $stage
    }
}

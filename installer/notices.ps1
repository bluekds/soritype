param($Meta,$Dest,$Work)
$ErrorActionPreference='Stop'
$tree=& "$Work\scripts\cargo.cmd" tree --offline --locked --prefix none --edges normal --format '{p}'
if($LASTEXITCODE){throw 'cargo tree'}
$used=@{}
foreach($row in $tree){if($row -match '^(\S+) v(\S+)'){$used["$($Matches[1]) $($Matches[2])"]=$true}}
$notices=[Text.StringBuilder]::new()
foreach($pkg in $Meta.packages){
    $id="$($pkg.name) $($pkg.version)"
    if(!$used.ContainsKey($id) -or $pkg.id -eq $Meta.resolve.root){continue}
    $used.Remove($id)
    [void]$notices.AppendLine("===== $id | $($pkg.license) =====")
    $dir=[IO.Path]::GetDirectoryName($pkg.manifest_path)
    if($pkg.name -eq 'npyz'){
        [void]$notices.AppendLine('Copyright 2021 Michael Lamparski. Based on npy, Copyright 2018 Pavel Potoček.')
        [void]$notices.AppendLine(([IO.File]::ReadAllText("$PSScriptRoot\..\LICENSE") -split 'Permission is hereby',2 | Select-Object -Last 1).Insert(0,'Permission is hereby'))
        continue
    }
    $files=Get-ChildItem -LiteralPath $dir -File | Where-Object Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT)'
    if(!$files){throw "Missing notices: $id"}
    foreach($file in $files){
        [void]$notices.AppendLine($file.Name)
        [void]$notices.AppendLine([IO.File]::ReadAllText($file.FullName))
    }
}
if($used.Count -ne 1 -or !($used.Keys -match '^soritype ')){throw "Missing crates: $($used.Keys)"}
[IO.File]::WriteAllText("$Dest\Rust-crates.txt",$notices.ToString())
$doc="$Work\.cache\rust\rustup\toolchains\stable-x86_64-pc-windows-msvc\share\doc\rust"
[IO.File]::Copy("$doc\COPYRIGHT-library.html","$Dest\COPYRIGHT-library.html")
foreach($license in 'MIT','Apache-2.0'){[IO.File]::Copy("$doc\licenses\$license.txt","$Dest\Rust-$license.txt")}

param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\..\rust\temp.ps1"
. "$PSScriptRoot\runtime\paths.ps1"
. "$PSScriptRoot\portable.ps1"
foreach ($name in '..\setup.ps1','portable.ps1','python-tools.ps1','runtime\setup.ps1') {
    $errors=$null
    $null=[Management.Automation.Language.Parser]::ParseFile("$PSScriptRoot\$name",[ref]$null,[ref]$errors)
    if ($errors) {throw $errors[0]}
}
$manifest=Get-Content -LiteralPath "$PSScriptRoot\portable.json" -Raw | ConvertFrom-Json
$base="$env:TEMP\시험 [portable] $([guid]::NewGuid())"
try {
    [void][IO.Directory]::CreateDirectory($base)
    foreach ($arch in 'x64','arm64') {
        $zip="$base\로컬 [$arch].zip"
        [IO.File]::Copy((Resolve-Path -LiteralPath "$Out\soritype-portable-$($manifest.version)-$arch.zip").ProviderPath,$zip)
        $stage=[IO.Directory]::CreateDirectory("$base\$arch").FullName
        Expand-SoriPortable $stage $manifest $arch $zip
        Install-SoriPortable $base $stage
        if ((Test-SoriArm64 "$base\soritype.exe") -ne ($arch -eq 'arm64')) {throw 'wrong PE'}
        foreach ($field in 'size','sha256') {
            $bad=$manifest | ConvertTo-Json | ConvertFrom-Json
            if ($field -eq 'size') {$bad.$arch.size++} else {$bad.$arch.sha256='0'*64}
            $reject=[IO.Directory]::CreateDirectory("$stage\$field").FullName
            try {Expand-SoriPortable $reject $bad $arch $zip;throw 'accepted corrupt pin'}
            catch {if ($_.Exception.Message -notlike '*불일치*') {throw}}
            if ([IO.Directory]::Exists("$reject\new")) {throw 'extracted before verification'}
        }
    }
    $stale="$base\.portable-$([guid]::NewGuid().ToString('N'))"
    $backup="$base\.portable-$([guid]::NewGuid().ToString('N'))"
    [void][IO.Directory]::CreateDirectory("$stale\new")
    $empty="$base\.portable-$([guid]::NewGuid().ToString('N'))"
    [void][IO.Directory]::CreateDirectory("$empty\old\runtime")
    [void][IO.Directory]::CreateDirectory("$backup\old\runtime")
    [IO.File]::WriteAllText("$backup\old\runtime\item","old")
    $warnings=@(Remove-SoriPortableStages $base 3>&1)
    if ($warnings.Count -ne 1 -or $warnings[0].Message -cne "이전 파일 보관 위치: $backup\old") {throw 'backup warning'}
    if ([IO.Directory]::Exists($stale) -or [IO.Directory]::Exists($empty) -or ![IO.Directory]::Exists($backup)) {throw 'stage cleanup'}
    [IO.File]::WriteAllText("$backup\published","")
    if (@(Remove-SoriPortableStages $base 3>&1).Count) {throw "unexpected published warning"}
    if ([IO.Directory]::Exists($backup)) {throw 'completed stage cleanup'}
    Add-Type -TypeDefinition @"
using System;
using System.Threading;
public static class SoriTestLock {
    public static void ReleaseSoon(IDisposable file) {
        ThreadPool.QueueUserWorkItem(delegate { Thread.Sleep(500); file.Dispose(); });
    }
}
"@
    $root="$base\locks"
    [void][IO.Directory]::CreateDirectory("$root\runtime")
    [IO.File]::WriteAllText("$root\soritype.exe",'old')
    [IO.File]::WriteAllText("$root\runtime\item",'old')
    foreach ($temporary in $false,$true) {
        $stage="$base\stage-$temporary"
        [void][IO.Directory]::CreateDirectory("$stage\new\runtime")
        [IO.File]::WriteAllText("$stage\new\runtime\item",'new')
        [IO.File]::WriteAllText("$stage\new\soritype.exe",'new')
        $lock=[IO.File]::OpenRead("$root\soritype.exe")
        try {
            if ($temporary) {[SoriTestLock]::ReleaseSoon($lock)}
            Install-SoriPortable $root $stage
            if (!$temporary) {throw 'published locked file'}
        } catch {
            if ($temporary -or $_.Exception.Message -notmatch 'Attempt 15 \(Win32 32\)') {throw}
        } finally {$lock.Dispose()}
        $expected=if ($temporary) {'new'} else {'old'}
        foreach ($file in 'runtime\item','soritype.exe') {
            if ([IO.File]::ReadAllText("$root\$file") -cne $expected) {throw "lock rollback: $file"}
        }
    }
    "PASS stage cleanup, persistent lock rollback and transient lock retry"
    "PASS PowerShell $($PSVersionTable.PSVersion) parse, literal paths, both pinned ZIPs, PE, size/hash rejection before extraction"
} finally {Remove-SoriTree $env:TEMP $base}

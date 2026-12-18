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
    "PASS PowerShell $($PSVersionTable.PSVersion) parse, literal paths, both pinned ZIPs, PE, size/hash rejection before extraction"
} finally {Remove-SoriTree $env:TEMP $base}

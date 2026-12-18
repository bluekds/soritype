param([switch]$InstallTest,[ValidateSet('both','x64','arm64')][string]$Arch='both',[string]$Dumpbin)
# Build in a child powershell.exe so remapping never affects the caller's environment.
$ErrorActionPreference = 'Stop'
$workspace = (Resolve-Path "$PSScriptRoot\..\..\..").Path
$env:TEMP = $env:TMP = "$workspace\.cache\tmp"
. "$PSScriptRoot\target.ps1"
$cargo = "$workspace\scripts\cargo.cmd"
Push-Location -LiteralPath $PSScriptRoot
$previous = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # Encoded rustflags replace config.toml, including its static CRT option.
    $flags = @('-C','link-arg=/Brepro','-C','target-feature=+crt-static','-C','link-arg=/PDBALTPATH:%_PDB%')
    # rustc applies the last matching rule. The wrapper may retain scripts\..
    # in paths even when Cargo canonicalizes the registry root.
    foreach ($base in $workspace,"$workspace\scripts\..") {
        foreach ($entry in @(
            @{path=$base; dest='/workspace'},
            @{path="$base\.cache\rust\cargo"; dest='/cargo'},
            @{path="$base\.cache\rust\rustup"; dest='/rustup'}
        )) {
            foreach ($prefix in $entry.path, $entry.path.Replace('\','/')) {
                $flags += "--remap-path-prefix=$prefix=$($entry.dest)"
            }
        }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    $profile=if($InstallTest){'install-test'}else{'release'}
    if(!$Dumpbin){
        $vs=& "$([Environment]::GetFolderPath('ProgramFilesX86'))\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -property installationPath
        $Dumpbin=(Get-ChildItem "$vs\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" | Sort-Object FullName -Descending | Select-Object -First 1).FullName
    }
    foreach($cpu in 'x64','arm64'){
        if($Arch -notin 'both',$cpu){continue}
        $opts=@('build','--profile',$profile,'--locked')
        if($InstallTest){$opts+=@('--features','install-test','--bin','soritype')}
        $dir=$env:CARGO_TARGET_DIR
        $machine='8664'
        if($cpu -eq 'arm64'){
            $opts+=@('--target','aarch64-pc-windows-msvc')
            if(!$InstallTest){$opts+=@('--bin','soritype','--bin','snapprobe')}
            $dir+='\aarch64-pc-windows-msvc'
            $machine='AA64'
        }
        & $cargo @opts
        if ($LASTEXITCODE) { throw "cargo build failed: $LASTEXITCODE" }
        $exe="$dir\$profile\soritype.exe"
        & "$PSScriptRoot\tests\check-paths.ps1" -Exe $exe -Workspace $workspace -InstallTest:$InstallTest
        $headers=& $Dumpbin /headers $exe
        if($LASTEXITCODE -or !($headers -match "^\s*$machine\s")){throw "Bad machine: $cpu"}
        Write-Host "$cpu $machine"
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previous
    Pop-Location
}

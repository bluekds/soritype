param([switch]$InstallTest)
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
    $profile='release'
    if ($InstallTest) {
        $profile='install-test'
        & $cargo build --profile install-test --features install-test --bin soritype --locked
    } else { & $cargo build --release --locked }
    if ($LASTEXITCODE) { throw "cargo build failed: $LASTEXITCODE" }
    & "$PSScriptRoot\tests\check-paths.ps1" -Exe "$env:CARGO_TARGET_DIR\$profile\soritype.exe" -Workspace $workspace -InstallTest:$InstallTest
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previous
    Pop-Location
}

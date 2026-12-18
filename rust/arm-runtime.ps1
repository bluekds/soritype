param([Parameter(Mandatory)][string]$Dest,[string]$Redist)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$cache=[IO.Directory]::CreateDirectory(([IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\.cache\wheels"))).FullName
$vcPins=@(
    @{name='msvcp140.dll';size=1372216;sha='EE918FDE07B3185554DF930E5247C38981476397FACE274A947DBD2F24EB2A52'}
    @{name='msvcp140_1.dll';size=50760;sha='98866E1E7F6FD6C8E5E218BB91610423E0CEA9315212272C78053392F9925C8F'}
    @{name='vcruntime140.dll';size=199200;sha='052D409B2BA20BDF22196AEB27D97EB29B218CF4D0289E9204B958A2E072EF98'}
)
function Test-ArmRuntime($dir) {
    foreach($pin in $vcPins){
        $path="$dir\$($pin.name)"
        if (![IO.File]::Exists($path) -or (Get-Item -LiteralPath $path).Length -ne $pin.size -or (Get-FileHash -LiteralPath $path).Hash -ne $pin.sha){return $false}
    }
    return $true
}
if(!$Redist){
    $vs=& "$([Environment]::GetFolderPath('ProgramFilesX86'))\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -property installationPath
    $Redist=Get-Item "$vs\VC\Redist\MSVC\*\arm64\Microsoft.VC143.CRT" -ErrorAction SilentlyContinue |
        Where-Object {Test-ArmRuntime $_.FullName} | Select-Object -First 1 -ExpandProperty FullName
}
if(!$Redist -or !(Test-ArmRuntime $Redist)){throw 'Missing or mismatched ARM64 VC143.CRT (14.44.35208.0). Supply -ArmRedist matching the pinned sizes and SHA-256.'}

function Copy-WheelMembers($Url,$Sha,$Members) {
    $wheel=Join-Path $cache ([IO.Path]::GetFileName($Url))
    if (![IO.File]::Exists($wheel)) {
        $part="$wheel.$([guid]::NewGuid().ToString('N')).part"
        try {
            & curl.exe --proto '=https' --fail --silent --show-error --max-filesize 50000000 --output $part $Url
            if ($LASTEXITCODE -or (Get-FileHash -LiteralPath $part).Hash -ne $Sha){throw 'wheel download failed'}
            try {[IO.File]::Move($part,$wheel)} catch {if (![IO.File]::Exists($wheel)){throw}}
        } finally {[IO.File]::Delete($part)}
    }
    if ((Get-FileHash -LiteralPath $wheel).Hash -ne $Sha){throw 'wheel integrity failure'}
    $archive=[IO.Compression.ZipFile]::OpenRead($wheel)
    try {
        foreach($entry in $Members.Keys){
            [IO.Compression.ZipFileExtensions]::ExtractToFile($archive.GetEntry($entry),"$Dest\$($Members[$entry])",$true)
        }
    } finally {$archive.Dispose()}
}
Copy-WheelMembers 'https://files.pythonhosted.org/packages/bd/ff/e14181a5315745007f06612d963c6f739b371452b089b5b8109c2379bd32/onnxruntime-1.32.0-cp311-cp311-win_arm64.whl' '23361cdf98afac352d10aa7d9e0a10ceaeb02d38430fb693c6eff370196db62d' @{
    'onnxruntime/capi/onnxruntime.dll'='onnxruntime.dll'
    'onnxruntime/capi/onnxruntime_providers_shared.dll'='onnxruntime_providers_shared.dll'
    'onnxruntime/LICENSE'='licenses\ORT-LICENSE'
    'onnxruntime/ThirdPartyNotices.txt'='licenses\ORT-ThirdPartyNotices.txt'
}
Copy-WheelMembers 'https://files.pythonhosted.org/packages/60/a4/b0c21c9f215a6fd9606b8f8748c21212dc098e5d5a2d93068c50edcf19b4/sounddevice-0.5.6-py3-none-win_arm64.whl' 'c8ae19173e5f27f8c12d4b5eee2dbfe542cee125d591e663e0fb4dfb75246d45' @{
    '_sounddevice_data/portaudio-binaries/libportaudioarm64.dll'='libportaudio64bit.dll'
}
foreach($pin in $vcPins){
    [IO.File]::Copy("$Redist\$($pin.name)","$Dest\$($pin.name)")
}
if (!(Test-ArmRuntime $Dest)){throw 'ARM64 VC copy verification failed'}

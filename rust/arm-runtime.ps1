param([Parameter(Mandatory)][string]$Dest,[Parameter(Mandatory)][string]$Redist)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$cache=[IO.Directory]::CreateDirectory("$env:TEMP\armbuild").FullName
function Copy-WheelMembers($Url,$Sha,$Members) {
    $wheel=Join-Path $cache ([IO.Path]::GetFileName($Url))
    if (![IO.File]::Exists($wheel)) {
        & curl.exe --proto '=https' --fail --silent --show-error --max-filesize 50000000 --output "$wheel.part" $Url
        if ($LASTEXITCODE -or (Get-FileHash -LiteralPath "$wheel.part").Hash -ne $Sha){throw 'wheel download failed'}
        [IO.File]::Move("$wheel.part",$wheel)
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
foreach($name in 'msvcp140.dll','msvcp140_1.dll','vcruntime140.dll'){
    [IO.File]::Copy("$Redist\$name","$Dest\$name")
}

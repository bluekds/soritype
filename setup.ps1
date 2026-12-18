[CmdletBinding(PositionalBinding=$false)]
param([Parameter(Position=0)][string]$Models,[string]$ModelRepo,[string]$ModelRevision='main',
      [switch]$StartMenu,[switch]$Desktop,[switch]$Autostart,[switch]$Stop,[string]$Log,
      [string]$PortableZip,[switch]$PythonTools)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\installer\runtime\paths.ps1"
. "$PSScriptRoot\installer\portable.ps1"
if ($Stop) {Stop-SoriApp $PSScriptRoot;return}
if ($Models -and $ModelRepo) {throw '-Models와 -ModelRepo는 하나만 지정하세요.'}
if ($Models) {$Models=(Resolve-Path -LiteralPath $Models.Trim('"')).ProviderPath}
if (!$Models -and !$ModelRepo) {
    foreach ($id in 'int8','gpu_int8') {
        $dir="$PSScriptRoot\models\$id"
        if ([IO.File]::Exists("$dir\SOURCE.txt") -and ![IO.File]::Exists("$dir\encoder.onnx")) {
            throw "개인 모델 파일이 없습니다. $id 폴더를 확인하거나 -Models 또는 -ModelRepo 로 복원하세요."
        }
    }
}
if ($Log) {Start-Transcript -LiteralPath $Log -Append | Out-Null}
try {
    $arch=if (Test-SoriArm64 '') {'arm64'} else {'x64'}
    $manifest=Get-Content -LiteralPath "$PSScriptRoot\installer\portable.json" -Raw -Encoding UTF8 | ConvertFrom-Json
    $guard=[Threading.Mutex]::new($false,'Local\soritype_portable_setup')
    $locked=$false
    try {
        try {$locked=$guard.WaitOne(0)} catch [Threading.AbandonedMutexException] {$locked=$true}
        if (!$locked) {throw '다른 portable 설치가 진행 중입니다.'}
        Remove-SoriPortableStages $PSScriptRoot
        $published=$false
        $stage="$PSScriptRoot\.portable-$([guid]::NewGuid().ToString('N'))"
        [void][IO.Directory]::CreateDirectory($stage)
        try {
            Expand-SoriPortable $stage $manifest $arch $PortableZip
            Stop-SoriApp $PSScriptRoot
            Install-SoriPortable $PSScriptRoot $stage
            $published=$true
            [IO.File]::WriteAllText("$stage\published","")
        } finally {
            if ($published -or ![IO.Directory]::Exists("$stage\old") -or !(Get-ChildItem -LiteralPath "$stage\old" -File -Recurse -Force)) {
                Remove-SoriTree $PSScriptRoot $stage
            }
        }
    } finally {
        if ($locked) {$guard.ReleaseMutex()}
        $guard.Dispose()
    }
    # Silero and the model notices are already tracked in this checkout.
    & "$PSScriptRoot\runtime\setup.ps1" -Models $Models -ModelRepo $ModelRepo -ModelRevision $ModelRevision -MigrateRun -StartMenu:$StartMenu -Desktop:$Desktop -Autostart:$Autostart
    if ($PythonTools) {& "$PSScriptRoot\installer\python-tools.ps1" $PSScriptRoot}
    Write-Host '준비가 끝났습니다. run_dictate.cmd 로 실행하세요.'
} finally {if ($Log) {Stop-Transcript | Out-Null}}

# Interactive only. Never start against an occupied desktop.
param([ValidateSet('cpu','cuda')][string]$Device='cpu',[switch]$TestRunValue)
$ErrorActionPreference='Stop'
if ($env:SORITYPE_INTERACTIVE -cne 'YES') {throw 'Requires SORITYPE_INTERACTIVE=YES and user consent.'}
$root=(Resolve-Path "$PSScriptRoot\..\..\..\..").Path
$exe="$root\.cache\tmp\soritype-target\release\soritype.exe"
$rt="$root\.cache\soritype-runtime\$Device"
$app=(Resolve-Path "$PSScriptRoot\..\..").Path
$out="$root\.cache\tmp\app-e2e-$([guid]::NewGuid())"
& "$PSScriptRoot\check-paths.ps1" -Exe $exe -Workspace $root
. "$PSScriptRoot\app_session.ps1"
$original=Get-AppSession
$one=$two=$ready=$null
try {
if ($original.pid) {Read-Host 'Exit the Python app from the tray, then press Enter'}
$lock=$null
if ([Threading.Mutex]::TryOpenExisting('Local\voice_asr_dictate',[ref]$lock)) {
    $lock.Dispose()
    throw 'Exit the running app first.'
}
New-Item -ItemType Directory $out | Out-Null
$created=$false
$ready=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,'Local\soritype_ready',[ref]$created)
    if (!$created) {throw 'A ready event already exists.'}
    if ($TestRunValue) {
        $run='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
        if ((Get-Item $run).GetValueNames() -contains 'soritype') {throw 'Existing Run value. Use a clean VM.'}
        try {
            $x=Start-Process -FilePath $exe -NoNewWindow -ArgumentList '--autostart on' -PassThru -Wait
            if ($x.ExitCode -or (Get-Item $run).GetValue('soritype') -ine ('"'+$exe+'"')) {throw 'Run on'}
        } finally {
            $x=Start-Process -FilePath $exe -NoNewWindow -ArgumentList '--autostart off' -PassThru -Wait
            if ($x.ExitCode -or (Get-Item $run).GetValueNames() -contains 'soritype') {throw 'Run off'}
        }
    }
    $params=@('--device',$Device,'--runtime',('"'+$rt+'"'),'--models',('"'+$app+'\models"'),
        '--settings',('"'+$out+'\settings.json"'),'--replacements',('"'+$out+'\replacements.txt"'))
    $one=Start-Process -FilePath $exe -PassThru -ArgumentList $params
    if (!$ready.WaitOne(90000) -or $one.HasExited) {throw 'App not ready. Check the error dialog.'}
    if (Test-Path "$out\settings.json"){throw 'Unexpected first-run settings'}
    Read-Host 'Verify ready overlay and NO settings window, then press Enter'
    $two=Start-Process -FilePath $exe -PassThru -ArgumentList $params
    if (!$two.WaitForExit(5000) -or $two.ExitCode -or $one.HasExited) {throw 'second instance'}
    Read-Host 'Verify reopened settings, tray, overlay and typing per STAGE3.md. Exit from tray, then press Enter'
    if (!$one.WaitForExit(15000) -or $one.ExitCode -or $ready.WaitOne(0)) {throw 'shutdown'}
    Write-Host 'PASS startup, ready event, second process and shutdown'
} finally {
    try {
        foreach ($child in $two,$one) {
            if ($child -and !$child.HasExited) {
                try { $child.Kill(); $child.WaitForExit() } catch { Write-Warning $_ }
            }
        }
    } finally {
        if ($ready){$ready.Dispose()}
        Resume-AppSession $original
    }
}

# Snapshot in memory only. Never persist a user's command line.
param([switch]$Json)
function Get-AppSession {
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $apps = @(Get-CimInstance Win32_Process -Filter "SessionId=$session AND (Name='pythonw.exe' OR Name='python.exe')" |
        Where-Object { $_.CommandLine -match '(?i)(?:^|[\s"\\/])dictate\.py(?=["\s]|$)' })
    if ($apps.Count -gt 1) {throw 'Multiple Python apps. Use an isolated session.'}
    $launcher = $env:SORITYPE_RESUME
    if (!$launcher) {
        foreach ($base in "$PSScriptRoot\..\..\..\..","$PSScriptRoot\..\..") {
            if (Test-Path -LiteralPath "$base\run_dictate.cmd" -PathType Leaf) {
                $launcher=(Resolve-Path -LiteralPath "$base\run_dictate.cmd").Path
                break
            }
        }
    }
    if ($launcher) {
        $launcher=(Resolve-Path -LiteralPath $launcher).Path
        if ([IO.Path]::GetFileName($launcher) -ine 'run_dictate.cmd') {throw 'Expected run_dictate.cmd'}
    }
    if (!$launcher -and (!$apps.Count -or !$apps[0].ExecutablePath)) {
        throw 'Start Python first or set SORITYPE_RESUME to run_dictate.cmd'
    }
    [pscustomobject]@{launcher=$launcher;command=$apps[0].CommandLine;exe=$apps[0].ExecutablePath;pid=$apps[0].ProcessId}
}
function Resume-AppSession($original) {
    if ($original.pid -and (Get-Process -Id $original.pid -ErrorAction SilentlyContinue)) {return}
    $mutex=$null
    if ([Threading.Mutex]::TryOpenExisting('Local\voice_asr_dictate',[ref]$mutex)) {
        $mutex.Dispose()
        Write-Warning 'Another app already owns the mutex. Verify Python manually.'
        return
    }
    if ($original.launcher) {
        Start-Process -FilePath $original.launcher -WorkingDirectory (Split-Path $original.launcher) -WindowStyle Hidden
    } else {
        $created=Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{
            CommandLine=$original.command;CurrentDirectory=(Resolve-Path "$PSScriptRoot\..\..").Path
        }
        if ($created.ReturnValue) {throw 'Python restart failed. Use the original shortcut.'}
    }
}
if ($Json) {
    $ErrorActionPreference='Stop'
    [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
    Get-AppSession | ConvertTo-Json -Compress
}

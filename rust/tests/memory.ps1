# One external observer for both probes, with PID-scoped Windows raw counters.
param([string]$Bash = 'C:\Program Files\Git\bin\bash.exe')
$ErrorActionPreference = 'Stop'
$f = (Resolve-Path "$PSScriptRoot\..\..\..\..").Path
$out = "$f\.cache\tmp\memprobe"
New-Item -ItemType Directory -Force $out | Out-Null
$proc = [Diagnostics.PerformanceCounterCategory]::new('Process')
$gpu = [Diagnostics.PerformanceCounterCategory]::new('GPU Process Memory')
function Read-Snapshot($id,$stage,$device) {
    $all = $proc.ReadCategory()
    $keys = @($all['ID Process'].Values | Where-Object RawValue -eq $id)
    if ($keys.Count -ne 1) { throw "PID $id not found" }
    $key = $keys[0].InstanceName
    $vram = $null
    if ($device -eq 'cuda') {
        $values = @($gpu.ReadCategory()['Dedicated Usage'].Values | Where-Object InstanceName -like "pid_${id}_*")
        if (!$values.Count) { throw "No GPU counter for $id" }
        $vram = ($values | Measure-Object RawValue -Sum).Sum
    }
    $row = [ordered]@{stage=$stage; pid=$id; gpu=$vram}
    foreach ($name in 'Working Set','Private Bytes','Working Set - Private','Working Set Peak') {
        $row[$name] = $all[$name][$key].RawValue
        if (!$row[$name]) { throw "Missing $name" }
    }
    [pscustomobject]$row
}
function Invoke-MemoryProbe($kind,$device,$round) {
    $label = "$device-$kind-$round"
    $p = [Diagnostics.Process]::new()
    $info = $p.StartInfo
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    if ($kind -eq 'python') {
        $info.FileName = $Bash
        $info.Arguments = '"'+$f+'/scripts/run.sh" "'+$PSScriptRoot+'/memprobe.py" '+$device
    } else {
        $info.FileName = "$env:CARGO_TARGET_DIR\release\memprobe.exe"
        $info.Arguments = $device
    }
    $rows = @()
    $clips = @()
    try {
        [void]$p.Start()
        while ($null -ne ($line = $p.StandardOutput.ReadLine())) {
            if ($line -match '^MEM (\d+) (\w+)$') {
                $rows += Read-Snapshot ([int]$Matches[1]) $Matches[2] $device
                $p.StandardInput.WriteLine('ok')
            } elseif ($line -like 'CLIP *') { $clips += $line }
            else { Write-Host $line }
        }
        $p.WaitForExit()
        if ($p.ExitCode -or $rows.Count -ne 6 -or $clips.Count -ne 5) { throw "$label failed" }
        [ordered]@{device=$device;kind=$kind;round=$round;clips=$clips;rows=$rows} |
            ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 "$out\$label.json"
        Write-Host "$label done"
    } finally {
        if ($p.StartInfo.RedirectStandardInput -and !$p.HasExited) { $p.StandardInput.Close() }
        $p.Dispose()
    }
}
foreach ($device in 'cuda','cpu') {
    foreach ($round in 1..3) {
        foreach ($kind in 'python','rust') { Invoke-MemoryProbe $kind $device $round }
    }
}

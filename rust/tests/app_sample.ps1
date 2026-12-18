# Read only the child PID. Stopwatch and Python perf_counter share QPC on Windows.
param([int]$Target,[string]$Folder,[string]$Device)
$ErrorActionPreference='Stop'
$proc=[Diagnostics.PerformanceCounterCategory]::new('Process')
$gpu=$null
if ($Device -eq 'cuda') {
    try { $gpu=[Diagnostics.PerformanceCounterCategory]::new('GPU Process Memory') } catch {}
}
$child=[Diagnostics.Process]::GetProcessById($Target)
$rows=[Collections.Generic.List[object]]::new()
function Get-TimeSeconds { [Diagnostics.Stopwatch]::GetTimestamp()/[Diagnostics.Stopwatch]::Frequency }
while (!$child.HasExited -and !(Test-Path "$Folder\stop")) {
    $start=Get-TimeSeconds
    $all=$proc.ReadCategory()
    $ids=@($all['ID Process'].Values | Where-Object RawValue -eq $Target)
    if ($ids.Count -ne 1) { throw 'PID not found' }
    $key=$ids[0].InstanceName
    $vram=$null
    if ($gpu) {
        try {
            $g=@($gpu.ReadCategory()['Dedicated Usage'].Values | Where-Object InstanceName -like "pid_${Target}_*")
            if ($g.Count) { $vram=($g | Measure-Object RawValue -Sum).Sum }
        } catch { $vram=$null }
    }
    $child.Refresh()
    $rows.Add([ordered]@{t=$start;threads=$child.Threads.Count;ws=$all['Working Set'][$key].RawValue;private=$all['Working Set - Private'][$key].RawValue;commit=$all['Private Bytes'][$key].RawValue;peak=$all['Working Set Peak'][$key].RawValue;gpu=$vram;cpu=$child.TotalProcessorTime.TotalSeconds})
    $rows[-1] | ConvertTo-Json -Compress | Add-Content "$Folder\samples.jsonl" -Encoding UTF8
    if ($rows.Count -eq 1) { New-Item -ItemType File "$Folder\sampling" | Out-Null }
    $remaining=[int](100-1000*((Get-TimeSeconds)-$start))
    if ($remaining -gt 0) {Start-Sleep -Milliseconds $remaining}
}
$rows | ConvertTo-Json -Depth 4 | Set-Content "$Folder\samples.json" -Encoding UTF8

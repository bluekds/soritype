param([switch]$SummaryOnly,[switch]$Build,[string]$Baseline='f1269a5',[int]$Rounds=3,[ValidateSet("cpu","cuda")][string[]]$Devices=@('cpu','cuda'))
$ErrorActionPreference='Stop'
$f=(Resolve-Path "$PSScriptRoot/../../../..").Path
$out="$f/.cache/tmp/opt1"
if ($Build) {
    $env:TEMP=$env:TMP="$f/.cache/tmp"
    $env:CARGO_TARGET_DIR="$env:TEMP/soritype-target"
    $cargo="$f/scripts/cargo.cmd"
    $work="$out/source-$([guid]::NewGuid())"
    New-Item -ItemType Directory -Force $work | Out-Null
    & git -C "$PSScriptRoot/../.." archive --format=zip "--output=$work/base.zip" $Baseline assets rust/src rust/.cargo rust/Cargo.toml rust/Cargo.lock rust/build.rs rust/app.manifest rust/tests/engine.rs
    if ($LASTEXITCODE) {throw 'baseline archive'}
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::ExtractToDirectory("$work/base.zip","$work/base")
    $prior="$work/base/rust"
    New-Item -ItemType Directory "$prior/examples" | Out-Null
    # Only the two call sites that changed between the baseline and this probe.
    $code=[IO.File]::ReadAllText("$PSScriptRoot/../examples/optprobe.rs")
    $code=$code -replace '(?s)let \(mut e, vad\).*?let _live = vad.clone\(\);', 'let mut e=Engine::new(&env,&models.join(device.folder()),device,8)?;let _vad=Vad::new(&env,&models)?;let _live=Vad::new(&env,&models)?;'
    $code=$code -replace '(?s)e\.warm_until\(.*?break t;\s*}', 'e.keep_warm()?;thread::sleep(Duration::from_millis(10));'
    if ($code -match 'warm_until|warm_pause|vad.clone') {throw 'baseline adapter'}
    [IO.File]::WriteAllText("$prior/examples/optprobe.rs",$code)
    foreach ($kind in 'before','after') {
        $dir=if ($kind -eq 'before') {$prior} else {"$PSScriptRoot/.."}
        Push-Location $dir
        try {
            & $cargo build --locked --release --example optprobe
            if ($LASTEXITCODE) {throw "build $kind"}
            Copy-Item "$env:CARGO_TARGET_DIR/release/examples/optprobe.exe" "$out/$kind.exe" -Force
        } finally { Pop-Location }
    }
}
$proc=[Diagnostics.PerformanceCounterCategory]::new('Process')
$gpu=[Diagnostics.PerformanceCounterCategory]::new('GPU Process Memory')
function Invoke-Probe($kind,$device,$round) {
    $p=[Diagnostics.Process]::new()
    $i=$p.StartInfo
    $i.UseShellExecute=$false
    $i.CreateNoWindow=$true
    $i.RedirectStandardInput=$i.RedirectStandardOutput=$true
    $i.FileName="$out/$kind.exe"
    $i.Arguments='"'+$f+'" '+$device
    $rows=@()
    try {
        [void]$p.Start()
        while ($null -ne ($line=$p.StandardOutput.ReadLine())) {
            if ($line -match '^MEM (\d+) (\w+)$') {
                $id=$p.Id
                $all=$proc.ReadCategory()
                $key=@($all['ID Process'].Values | Where-Object RawValue -eq $id)[0].InstanceName
                $private=$all['Working Set - Private'][$key].RawValue
                $commit=$all['Private Bytes'][$key].RawValue
                $vram=0
                if ($device -eq 'cuda') {
                    $vram=($gpu.ReadCategory()['Dedicated Usage'].Values | Where-Object InstanceName -like "pid_${id}_*" | Measure-Object RawValue -Sum).Sum
                    if (!$vram) {throw 'no GPU counter'}
                }
                $p.Refresh()
                $rows+="$($Matches[2]) $private $commit $vram $($p.Threads.Count)"
                $p.StandardInput.WriteLine('ok')
            } else { $rows+=$line }
        }
        $p.WaitForExit()
        if ($p.ExitCode) { throw "$kind $device failed" }
        $rows | Set-Content -Encoding ascii "$out/$device-$kind-$round.txt"
    } finally {
        $p.StandardInput.Close()
        $p.Dispose()
    }
}
if (!$SummaryOnly) {
foreach($device in $Devices){
    foreach($round in 1..$Rounds){
        foreach($kind in 'before','after'){ Invoke-Probe $kind $device $round }
    }
}

}
function Get-Median($values){
    $a=@($values | Sort-Object)
    ($a[[int][Math]::Floor(($a.Count-1)/2)]+$a[[int][Math]::Floor($a.Count/2)])/2
}
foreach ($device in $Devices){
    foreach ($kind in 'before','after'){
        $table=[ordered]@{}
        foreach ($round in 1..$Rounds){
            foreach ($line in Get-Content "$out/$device-$kind-$round.txt"){
                $parts=$line.Split(' ')
                for ($j=1;$j -lt $parts.Count;$j++){
                    $key=$parts[0]+$j
                    $v=[double]::Parse($parts[$j],[cultureinfo]::InvariantCulture)
                    if ($parts[0] -in 'idle','after' -and $j -le 3){$v/=1MB}
                    $table[$key]=@($table[$key] | Where-Object { $null -ne $_ }) + $v
                }
            }
        }
        $result=[ordered]@{device=$device;build=$kind}
        foreach ($key in $table.Keys){$result[$key]=Get-Median $table[$key]}
        $result | ConvertTo-Json -Compress
    }
}

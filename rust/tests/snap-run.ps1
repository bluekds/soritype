# Run only from the unpacked ARM64 kit. Do not start the desktop application.
$ErrorActionPreference='Stop'
Set-Location -LiteralPath $PSScriptRoot
$env:TMP=$env:TEMP=$PSScriptRoot
$result="$PSScriptRoot\results.txt"
[IO.File]::WriteAllText($result,'')
function Write-Result($line){
    Write-Host $line
    [IO.File]::AppendAllText($result,"$line"+[Environment]::NewLine)
}
function Invoke-Check($label,$options){
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $proc=New-Object Diagnostics.Process
    $psi=$proc.StartInfo
    $psi.WorkingDirectory=$PSScriptRoot
    $psi.FileName="$PSScriptRoot\soritype.exe"
    $psi.UseShellExecute=$false
    $psi.RedirectStandardOutput=$true
    $psi.RedirectStandardError=$true
    $psi.Arguments=$options
    try {
        [void]$proc.Start()
        $err=$proc.StandardError.ReadToEndAsync()
        $last=''
        while($null -ne ($line=$proc.StandardOutput.ReadLine())){
            if($label -eq 'fetch'){Write-Progress -Activity 'Public CPU model' -Status "Downloading and verifying ($($watch.Elapsed.TotalSeconds.ToString('F0'))s)"}
            $last=$line
        }
        $proc.WaitForExit()
        $null=$err.Result
        $rc=$proc.ExitCode
        Write-Result "$label exit=$rc elapsed_ms=$($watch.ElapsedMilliseconds)"
        if($label -like 'self*' -and $last -match 'CER=[0-9.]+ answer_ms=[0-9.]+'){Write-Result $Matches[0]}
        if($rc){throw "$label failed ($rc)"}
    }finally{$proc.Dispose()}
}
function Invoke-Probe($mode){
    $proc=New-Object Diagnostics.Process
    $psi=$proc.StartInfo
    $psi.WorkingDirectory=$PSScriptRoot
    $psi.FileName="$PSScriptRoot\snapprobe.exe"
    $psi.Arguments="samples runtime models $mode"
    $psi.UseShellExecute=$false
    $psi.RedirectStandardInput=$true
    $psi.RedirectStandardOutput=$true
    try{
        [void]$proc.Start()
        while($null -ne ($line=$proc.StandardOutput.ReadLine())){
            if($line -like 'MEM *'){
                $proc.Refresh()
                $private='unavailable'
                try{
                    $row=Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($proc.Id)"
                    if($row.WorkingSetPrivate){$private=$row.WorkingSetPrivate}
                }catch{}
                Write-Result "$line private_ws_bytes=$private commit_bytes=$($proc.PrivateMemorySize64) threads=$($proc.Threads.Count)"
                $proc.StandardInput.WriteLine('ok')
            }else{Write-Result $line}
        }
        $proc.WaitForExit()
        if($proc.ExitCode){throw "probe failed ($mode)"}
    }finally{$proc.Dispose()}
}
try{
    Write-Result "Windows build $([Environment]::OSVersion.Version.Build)"
    $options='--device cpu --runtime "'+$PSScriptRoot+'\runtime" --models "'+$PSScriptRoot+'\models"'
    Invoke-Check fetch "--fetch $options"
    Write-Progress -Activity 'Public CPU model' -Completed
    foreach($i in 1..3){Invoke-Check "self-test-$i" "--self-test $options"}
    Invoke-Probe default
    Invoke-Probe 8
    Invoke-Check list-devices '--list-devices'
    Write-Result 'Done'
}catch{
    Write-Result "Stopped at line $($_.InvocationInfo.ScriptLineNumber)"
    Write-Host $_.Exception.Message
    exit 1
}

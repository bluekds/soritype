# This module has no side effects when loaded. Process enumeration and shutdown are explicit.
function Get-SoriPath([string]$Path) {
    if ($Path -notmatch '^(?:[A-Za-z]:[\\/]|\\\\)') {return ''}
    try {return [IO.Path]::GetFullPath($Path).TrimEnd('\')} catch {return ''}
}
function Split-SoriCommand([string]$Line) {
    if (!$Line) {return}
    if (!('SoriArgs' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SoriArgs {
    [DllImport("shell32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CommandLineToArgvW(string line, out int count);
    [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr p);
    public static string[] Parse(string line) {
        int count;
        var p=CommandLineToArgvW(line, out count);
        if (p==IntPtr.Zero) throw new System.ComponentModel.Win32Exception();
        try {
            string[] args=new string[count];
            for (int i=0;i<count;i++) args[i]=Marshal.PtrToStringUni(Marshal.ReadIntPtr(p,i*IntPtr.Size));
            return args;
        } finally {LocalFree(p);}
    }
}
'@
    }
    [SoriArgs]::Parse($Line.Trim())
}
function Test-SoriOwner([string]$Root,[string]$Image,[string[]]$Arguments) {
    $base=Get-SoriPath $Root
    $exe=Get-SoriPath $Image
    if (!$base -or !$exe) {return $false}
    if ($exe -eq "$base\soritype.exe") {return $true}
    if ([IO.Path]::GetFileName($exe) -notin 'python.exe','pythonw.exe') {return $false}
    foreach ($token in $Arguments) {
        if ($token -cin '-s','-u','-B','-E','-I','-O','-OO','-S') {continue}
        return (Get-SoriPath $token) -eq "$base\dictate.py"
    }
    return $false
}
function Test-SoriRun($Root,$Line) {
    $tokens=@(Split-SoriCommand $Line)
    if (!$tokens.Count) {return $false}
    Test-SoriOwner $Root $tokens[0] @($tokens | Select-Object -Skip 1)
}
function Get-SoriProcesses($Root) {
    foreach ($row in Get-CimInstance Win32_Process -Filter "Name='soritype.exe' or Name='python.exe' or Name='pythonw.exe'" -ErrorAction Stop) {
        if (!$row.ExecutablePath) {continue}
        $tokens=@(Split-SoriCommand $row.CommandLine)
        if (Test-SoriOwner $Root $row.ExecutablePath @($tokens|Select-Object -Skip 1)) { $row }
    }
}
function Stop-SoriApp($Root) {
    foreach($row in Get-SoriProcesses $Root) {
        $proc=Get-Process -Id $row.ProcessId -ErrorAction SilentlyContinue
        if (!$proc) {continue}
        try {
            # Hold the handle before rechecking identity to avoid killing a reused PID.
            $null=$proc.Handle
            $again=Get-CimInstance Win32_Process -Filter "ProcessId=$($row.ProcessId)"
            if (!$again -or $proc.HasExited) {continue}
            if ($again.CreationDate -ne $row.CreationDate -or $again.ExecutablePath -ne $row.ExecutablePath -or $again.CommandLine -cne $row.CommandLine) {throw 'Process changed'}
            $proc.Kill()
            if (!$proc.WaitForExit(15000)) {throw '종료 시간 초과'}
        } finally { $proc.Dispose() }
    }
    if (Get-SoriProcesses $Root) {throw '기존 앱이 아직 실행 중입니다.'}
}
function Start-SoriAndWait($Root,[bool]$Show) {
    $created=$false
    $ready=[Threading.EventWaitHandle]::new($false,[Threading.EventResetMode]::ManualReset,'Local\soritype_ready',[ref]$created)
    $child=$null
    $ok=$false
    try {
        if (!$created) {throw '기존 준비 신호가 남아 있습니다.'}
        $info=[Diagnostics.ProcessStartInfo]::new("$Root\soritype.exe")
        $info.UseShellExecute=$false
        $info.WorkingDirectory=$Root
        if ($Show) {$info.Arguments='--show-settings'}
        $child=[Diagnostics.Process]::Start($info)
        $clock=[Diagnostics.Stopwatch]::StartNew()
        while ($clock.ElapsedMilliseconds -lt 120000) {
            if ($child.HasExited) {throw "앱 종료 코드 $($child.ExitCode)"}
            if ($ready.WaitOne(100) -and !$child.HasExited) {$ok=$true;return}
        }
        throw '앱 준비 시간 초과'
    } finally {
        $ready.Dispose()
        if ($child) {
            try {
                if (!$ok -and !$child.HasExited) {$child.Kill(); if (!$child.WaitForExit(15000)) {throw '새 앱 종료 실패'}}
            } finally { $child.Dispose() }
        }
    }
}
function Remove-SoriTree([string]$Root,[string]$Path) {
    $base=Get-SoriPath $Root
    $path=Get-SoriPath $Path
    if (!$base -or !$path.StartsWith("$base\",[StringComparison]::OrdinalIgnoreCase)) {throw '정리 경로 오류'}
    $item=Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
    if (!$item) {return}
    if ($item.PSIsContainer) {
        if (!($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            foreach($file in $item.GetFileSystemInfos()){Remove-SoriTree $base $file.FullName}
        }
        [IO.Directory]::Delete($path,$false)
    } else {
        [IO.File]::Delete($path)
    }
}

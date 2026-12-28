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
            try {$proc.Kill()} catch {if (!$proc.HasExited) {throw}}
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

# Retry a single operation, never replay a publish or rollback transaction.
function Invoke-SoriIO([scriptblock]$Operation) {
    for ($attempt=1; ; $attempt++) {
        try {& $Operation;return}
        catch {
            $cause=$_.Exception.GetBaseException()
            $code=$cause.HResult -band 0xffff
            if ($cause -is [ComponentModel.Win32Exception]) {$code=$cause.NativeErrorCode}
            if ($code -notin 5,32,33,145,1224) {throw}
            $message="Attempt $attempt (Win32 $code): $($cause.Message) - $([ComponentModel.Win32Exception]::new($code).Message)"
            Write-Warning $message
            if ($attempt -ge 15) {throw $message}
            Start-Sleep -Milliseconds ([Math]::Min(1000,100*$attempt))
        }
    }
}

function Remove-SoriTree([string]$Root,[string]$Path) {
    $base=Get-SoriPath $Root
    $path=Get-SoriPath $Path
    if (!$base -or !$path.StartsWith("$base\",[StringComparison]::OrdinalIgnoreCase)) {throw '정리 경로 오류'}
    if (!('SoriCleanup' -as [type])) {
        Add-Type -TypeDefinition @'
using System;

using System.ComponentModel;
using System.Runtime.InteropServices;

public static class SoriCleanup {
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    struct Entry {
        public uint attributes;
        [MarshalAs(UnmanagedType.ByValArray,SizeConst=10)] public uint[] info;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=260)] public string name;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=14)] public string alias;
    }
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern IntPtr FindFirstFile(string path,out Entry e);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool FindNextFile(IntPtr handle,out Entry e);
    [DllImport("kernel32.dll")] static extern bool FindClose(IntPtr handle);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern uint GetFileAttributes(string path);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool SetFileAttributes(string path,uint attr);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool DeleteFile(string path);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool RemoveDirectory(string path);
    public static void Remove(string path) {
        uint attr=GetFileAttributes(path);
        if(attr==uint.MaxValue) {
            int error=Marshal.GetLastWin32Error();
            if(error==2 || error==3) return;
            throw new Win32Exception(error,path);
        }
        bool dir=(attr&16)!=0;
        if((attr&1024)==0) {
            if(dir) {
                Entry e;
                var h=FindFirstFile(path+@"\*",out e);
                if(h!=new IntPtr(-1)) {
                    try {
                        do {
                            if(e.name!="." && e.name!="..") Remove(path+@"\"+e.name);
                        } while(FindNextFile(h,out e));
                        int err=Marshal.GetLastWin32Error();
                        if(err!=18) throw new Win32Exception(err,path);
                    } finally { FindClose(h); }
                }
            }
            if((attr&1)!=0 && !SetFileAttributes(path,128))
                throw new Win32Exception(Marshal.GetLastWin32Error(),path);
        }
        if(!(dir ? RemoveDirectory(path) : DeleteFile(path)))
            throw new Win32Exception(Marshal.GetLastWin32Error(),path);
    }
}
'@
    }
    if ($path.StartsWith('\\')) {$path='UNC\'+$path.Substring(2)}
    Invoke-SoriIO { [SoriCleanup]::Remove('\\?\'+$path) }
}
# 15: Windows policy such as Smart App Control. 16: any other start failure.
# Keep the list in step with StartFailure in soritype.iss.
function Get-SoriStartFailure($Exception) {
    while ($Exception -and $Exception -isnot [ComponentModel.Win32Exception]) {$Exception=$Exception.InnerException}
    $code=if ($Exception) {$Exception.NativeErrorCode} else {0}
    if ($code -eq 1260 -or ($code -ge 4550 -and $code -le 4559) -or ($code -ge 4580 -and $code -le 4583)) {return 15}
    return 16
}
function Test-SoriArm64([string]$Exe) {
    if ($Exe -and [IO.File]::Exists($Exe)) {
        try {
            $reader=[IO.BinaryReader]::new([IO.File]::OpenRead($Exe))
            try {
                if ($reader.ReadUInt16() -eq 0x5A4D) {
                    $reader.BaseStream.Position=60
                    $reader.BaseStream.Position=$reader.ReadUInt32()
                    if ($reader.ReadUInt32() -eq 0x4550) {
                        $machine=$reader.ReadUInt16()
                        if ($machine -eq 0xAA64) {return $true}
                        if ($machine -eq 0x8664) {return $false}
                    }
                }
            } finally {$reader.Dispose()}
        } catch { Write-Verbose 'Cannot read PE machine. Checking native OS.' }
    }
    try {
        if (!('SoriNative' -as [type])) {
            Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SoriNative {
    [DllImport("kernel32.dll")]
    public static extern bool IsWow64Process2(IntPtr process, out ushort current, out ushort native);
}
'@
        }
        [UInt16]$current=0
        [UInt16]$native=0
        if ([SoriNative]::IsWow64Process2([IntPtr](-1),[ref]$current,[ref]$native)) {return $native -eq 0xAA64}
    } catch { Write-Verbose 'Native machine unavailable.' }
    return ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'ARM64')
}
function Get-SoriLaunchArgs($Root,$Line,$Arm=(Test-SoriArm64 "$Root\soritype.exe")) {
    $tokens=@(Split-SoriCommand $Line)
    if (!$tokens.Count -or !(Test-SoriOwner $Root $tokens[0] @($tokens|Select-Object -Skip 1))) {return $null}
    if ([IO.Path]::GetFileName($tokens[0]) -eq 'soritype.exe') {
        $tail=$Line.Trim() -creplace '^(?:"[^"]*"|\S+)\s*',''
        if (!$Arm) {return $tail}
        # Consume quoted strings as units so e.g. --model "dir --device cuda" survives.
        return [regex]::Replace($tail,'(?<!\S)("--device=cuda"|(?:--device(?:=|\s+)|"--device"\s+)(?:"cuda"|cuda))(?=\s|$)|"(?:\\.|[^"\\])*"',{
            param($hit)
            if (!$hit.Groups[1].Success) {return $hit.Value}
            return $hit.Value.Replace('cuda','cpu')
        })
    }
    $i=1
    while ($tokens[$i].StartsWith('-')) {$i++}
    $safe=@()
    while (++$i -lt $tokens.Count) {
        $pair=$tokens[$i].Split([char[]]'=',2)
        $flag=$pair[0]
        if ($flag -cin '--type','--no-space','--no-clean','--verbose' -and $pair.Count -eq 1) {$safe+=$flag;continue}
        if ($flag -cnotin '--model','--device','--settings','--log','--replacements','--threads','--mic','--hold','--restore-delay','--key','--toggle') {continue}
        if ($pair.Count -eq 2) {$value=$pair[1]}
        elseif ($i+1 -lt $tokens.Count -and !$tokens[$i+1].StartsWith('--')) {$value=$tokens[++$i]}
        else {continue}
        if (!$value -or $value -match '["\x00-\x1f]|^--') {continue}
        if ($Arm -and $flag -eq '--device' -and $value -eq 'cuda') {$value='cpu'}
        $safe+=$flag
        $safe+='"'+($value -replace '(\\+)$','$1$1')+'"'
    }
    return ($safe -join ' ')
}
function Get-SoriRunValue($Key='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run') {
    try {$item=Get-Item -LiteralPath $Key -ErrorAction Stop}
    catch [Management.Automation.ItemNotFoundException] {return $null}
    try {return $item.GetValue('soritype')}
    finally {$item.Close()}
}
function Get-SoriOwnerExe($Root,$Dest,$Action) {
    if ($Action -eq 'Remove') {return "$Root\soritype.exe"}
    return "$Dest\..\soritype.exe"
}
$SoriNames='soritype 받아쓰기','SoriType'
function Initialize-SoriShortcut {
    if ('SoriShortcut' -as [type]) {return}
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;
[ComImport, Guid("00021401-0000-0000-C000-000000000046")] class SoriShellLink {}
[ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")] interface IShellLinkW {
    void GetPath([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder f,int c,IntPtr fd,int fl);
    void GetIDList(out IntPtr p);
    void SetIDList(IntPtr p);
    void GetDescription([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder n,int c);
    void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string n);
    void GetWorkingDirectory([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder d,int c);
    void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string d);
    void GetArguments([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder a,int c);
    void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string a);
    void GetHotkey(out short k);
    void SetHotkey(short k);
    void GetShowCmd(out int s);
    void SetShowCmd(int s);
    void GetIconLocation([Out,MarshalAs(UnmanagedType.LPWStr)] StringBuilder i,int c,out int n);
    void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string i,int n);
    void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string p,int r);
    void Resolve(IntPtr h,int f);
    void SetPath([MarshalAs(UnmanagedType.LPWStr)] string f);
}

public sealed class SoriShortcut {
    public string TargetPath, Arguments, WorkingDirectory, Description, IconLocation;
    public int IconIndex;

    public static SoriShortcut Read(string path) {
        var link = (IShellLinkW)new SoriShellLink();
        try {
            ((IPersistFile)link).Load(path, 0);
            var result = new SoriShortcut();
            var text = new StringBuilder(32768);
            link.GetPath(text, text.Capacity, IntPtr.Zero, 0);
            result.TargetPath = text.ToString();
            link.GetArguments(text.Clear(), text.Capacity);
            result.Arguments = text.ToString();
            link.GetWorkingDirectory(text.Clear(), text.Capacity);
            result.WorkingDirectory = text.ToString();
            link.GetDescription(text.Clear(), text.Capacity);
            result.Description = text.ToString();
            link.GetIconLocation(text.Clear(), text.Capacity, out result.IconIndex);
            result.IconLocation = text.ToString();
            return result;
        } finally { Marshal.FinalReleaseComObject(link); }
    }

    public void Save(string path, bool update) {
        var link = (IShellLinkW)new SoriShellLink();
        try {
            var file = (IPersistFile)link;
            string directory = WorkingDirectory;
            if (update) {
                file.Load(path, 0);
                var text = new StringBuilder(32768);
                link.GetWorkingDirectory(text, text.Capacity);
                directory = text.ToString();
            }
            link.SetPath(TargetPath);
            link.SetArguments(Arguments ?? "");
            link.SetIconLocation(IconLocation, IconIndex);
            // SetPath can implicitly replace an existing working directory.
            link.SetWorkingDirectory(directory);
            if (!update) link.SetDescription(Description);
            file.Save(path, true);
        } finally { Marshal.FinalReleaseComObject(link); }
    }
}
'@
}
function Get-SoriLinks($Root,$Dir,$Arm=(Test-SoriArm64 "$Root\soritype.exe")) {
    foreach ($n in 0,1) {
        $path=Join-Path $Dir ($SoriNames[$n]+'.lnk')
        if (![IO.File]::Exists($path)) {continue}
        # Add-Type can fail on some TEMP paths. A new installation must not need it here.
        Initialize-SoriShortcut
        try {$link=[SoriShortcut]::Read($path)}
        catch {Write-Warning "Cannot read shortcut $path : $_";continue}
        $a=Get-SoriLaunchArgs $Root ('"'+$link.TargetPath+'" '+$link.Arguments) $Arm
        if ($null -ne $a) {[pscustomobject]@{Path=$path;Args=$a;Offset=4*$n}}
    }
}
function Set-SoriShortcut($Root,$Dir,[switch]$OwnedOnly,$Language=(Get-UICulture).TwoLetterISOLanguageName) {
    $owned=@(Get-SoriLinks $Root $Dir)
    if (!$owned.Count) {
        if ($OwnedOnly) {return}
        $path=Join-Path $Dir ($SoriNames[[int]($Language -ne 'ko')]+'.lnk')
        try {
            if ([IO.File]::Exists($path)) {throw "Shortcut already exists: $path"}
            Initialize-SoriShortcut
            $link=[SoriShortcut]::new()
            $link.TargetPath=$link.IconLocation="$Root\soritype.exe"
            $link.WorkingDirectory=$Root
            if ($Language -eq 'ko') {$link.Description='soritype 받아쓰기: 단축키를 누른 채 말하고 떼기'}
            else {$link.Description='SoriType: Hold the shortcut to speak, then release'}
            $link.Save($path,$false)
        }
        catch {
            Write-Warning "Cannot create shortcut $path : $_"
            if (!$script:SoriShortcutWarning) {
                $script:SoriShortcutWarning=$true
                if ($Language -eq 'ko') {Write-Warning '바로 가기를 만들지 못했습니다. 설치 폴더의 soritype.exe 를 실행하세요.'}
                else {Write-Warning 'Could not create a shortcut. Run soritype.exe in the installation folder.'}
            }
        }
        return
    }
    $link=[SoriShortcut]::new()
    $link.TargetPath=$link.IconLocation="$Root\soritype.exe"
    $backups=@{}
    try {
        foreach ($item in $owned) {
            $backups[$item.Path]=[IO.File]::ReadAllBytes($item.Path)
            $link.Arguments=$item.Args
            $link.Save($item.Path,$true)
        }
    } catch {
        foreach ($path in $backups.Keys) {
            try {[IO.File]::WriteAllBytes($path,$backups[$path])}
            catch {Write-Warning "Cannot restore shortcut $path : $_"}
        }
        throw
    }
}
function Write-SoriOwners($Root,$Dest,$Action,$Programs=[Environment]::GetFolderPath('Programs'),$DesktopDir=[Environment]::GetFolderPath('DesktopDirectory')) {
    $arm=Test-SoriArm64 (Get-SoriOwnerExe $Root $Dest $Action)
    $i=0
    foreach($dir in $Root,$Programs,$DesktopDir) {
        foreach ($link in Get-SoriLinks $Root $dir $arm) {
            [IO.File]::WriteAllText("$Dest\owner$($i+$link.Offset)","!$($link.Args)",[Text.Encoding]::UTF8)
        }
        $i++
    }
    $line=Get-SoriRunValue
    $a=Get-SoriLaunchArgs $Root $line $arm
    if ($null -ne $a) {[IO.File]::WriteAllText("$Dest\owner3","!$a",[Text.Encoding]::UTF8)}
}
function Initialize-SoriLink {
    if (!('SoriLink' -as [type])) {
        Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class SoriLink {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode)]
    public static extern bool CreateHardLink(string dest, string src, System.IntPtr reserved);
}
'@
    }
}
function Publish-SoriGPU($Root,$Source,$Version,$Action) {
    if ($Version -notmatch '^\d+\.\d+\.\d+(-[a-zA-Z0-9.-]+)?$') {throw 'version'}
    $parent="$Root\runtime\$Version"
    $dest="$parent\win-x64-gpu"
    $old="$parent\.installer-old"
    $tmp="$parent\.installer-new"
    $flag="$Source\gpu-new"
    if ($Action -eq 'Publish') {
        Initialize-SoriLink
        [void][IO.Directory]::CreateDirectory($parent)
        # A previous process may have stopped between the two directory renames.
        Remove-SoriTree $parent $tmp
        if ([IO.Directory]::Exists($old)) {
            if ([IO.Directory]::Exists($dest)) {Remove-SoriTree $parent $old}
            else {Invoke-SoriIO { [IO.Directory]::Move($old,$dest) }}
        }
        Invoke-SoriIO { [IO.File]::Delete($flag) }
        [void][IO.Directory]::CreateDirectory($tmp)
        try {
            $from="$Source\runtime\$Version\win-x64-gpu"
            foreach($file in [IO.Directory]::EnumerateFiles($from,'*','AllDirectories')) {
                $out=$tmp+$file.Substring($from.Length)
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($out))
                if (![SoriLink]::CreateHardLink($out,$file,[IntPtr]::Zero)) { [IO.File]::Copy($file,$out) }
            }
            if ([IO.Directory]::Exists($dest)) {Invoke-SoriIO { [IO.Directory]::Move($dest,$old) }}
            try {[IO.File]::WriteAllText($flag,'1')}
            catch {if ([IO.Directory]::Exists($old)) {Invoke-SoriIO { [IO.Directory]::Move($old,$dest) }};throw}
            Invoke-SoriIO { [IO.Directory]::Move($tmp,$dest) }
        } finally {Remove-SoriTree $parent $tmp}
    } elseif ($Action -eq 'Undo') {
        if ([IO.File]::Exists($flag)) {Remove-SoriTree $parent $dest;Invoke-SoriIO { [IO.File]::Delete($flag) }}
        if ([IO.Directory]::Exists($old)) {Invoke-SoriIO { [IO.Directory]::Move($old,$dest) }}
    } elseif ($Action -eq 'Commit') {Remove-SoriTree $parent $old;Invoke-SoriIO { [IO.File]::Delete($flag) }}
}

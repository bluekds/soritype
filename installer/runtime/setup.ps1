[CmdletBinding(PositionalBinding=$false)]
param([Parameter(Position=0)][string]$Models,[string]$ModelRepo,[string]$ModelRevision='main',
      [switch]$StartMenu,[switch]$Desktop,[switch]$Autostart,[switch]$MigrateRun,[switch]$Stop,[string]$Log,
      [string]$InstallRoot,[string]$Version,[ValidateSet('Stop','Launch','Remove','Publish','Undo','Commit','Test')][string]$Action,[switch]$ShowSettings)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\paths.ps1"
$base=Get-SoriPath ([IO.Path]::GetDirectoryName($PSScriptRoot))
if ($InstallRoot) {
    if (!$Action) {throw 'Action required'}
    $base=Get-SoriPath $InstallRoot
}
if (!$base -or !$base.Contains('\') -or $base -eq [IO.Path]::GetPathRoot($base).TrimEnd('\')) {throw '설치 경로 오류'}
$exe="$base\soritype.exe"
$registry='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$name='soritype 받아쓰기.lnk'
function Set-SoriShortcut($path,[switch]$OwnedOnly) {
    if ($OwnedOnly -and ![IO.File]::Exists($path)) {return}
    $link=(New-Object -ComObject WScript.Shell).CreateShortcut($path)
    if ([IO.File]::Exists($path) -and !(Test-SoriOwner $base $link.TargetPath @(Split-SoriCommand ('app '+$link.Arguments)|Select-Object -Skip 1))) {
        if ($OwnedOnly) {return}
        throw "다른 바로 가기: $path"
    }
    $launch=Get-SoriLaunchArgs $base ('"'+$link.TargetPath+'" '+$link.Arguments)
    $link.TargetPath=$exe
    $link.WorkingDirectory=$base
    $link.Arguments=[string]$launch
    $link.IconLocation="$exe,0"
    $link.Description='soritype 받아쓰기: 단축키를 누른 채 말하고 떼기'
    $link.Save()
}
function Copy-SoriModel($Path,$New,$Id) {
    $allowed='encoder.onnx','decoder.onnx','mel_filters.npy','vocab.json','LICENSE.txt','NOTICE.txt','SOURCE.txt'
    $dir="$New\$Id"
    [void][IO.Directory]::CreateDirectory($dir)
    if ([IO.Directory]::Exists($Path)) {
        foreach ($file in $allowed) {
            if ([IO.File]::Exists("$Path\$file")) {[IO.File]::Copy("$Path\$file","$dir\$file")}
        }
    } else {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive=[IO.Compression.ZipFile]::OpenRead($Path)
        try {
            foreach ($entry in $archive.Entries) {
                $relative=$entry.FullName.Replace('\','/')
                if ($relative -ceq "$Id/") {continue}
                if (($entry.ExternalAttributes -band 1024) -or (($entry.ExternalAttributes -shr 16) -band 0xf000) -eq 0xa000 -or $entry.Name -cnotin $allowed -or $relative -cne "$Id/$($entry.Name)" -or $entry.Length -gt 1GB) {throw '잘못된 ZIP 항목'}
                $output=[IO.File]::Open("$dir\$($entry.Name)",'CreateNew','Write','None')
                try {
                    $inputStream=$entry.Open()
                    try {
                        $buffer=[byte[]]::new(65536)
                        while (($n=$inputStream.Read($buffer,0,$buffer.Length)) -gt 0) {
                            if ($output.Position+$n -gt $entry.Length) {throw 'ZIP 크기 초과'}
                            $output.Write($buffer,0,$n)
                        }
                        if ($output.Position -ne $entry.Length) {throw 'ZIP 길이 오류'}
                    } finally {$inputStream.Dispose()}
                } finally {$output.Dispose()}
            }
        } finally {$archive.Dispose()}
    }
    foreach($file in $allowed[0..3]) {
        if ((Get-Item -LiteralPath "$dir\$file").Length -le 0) {throw "모델 오류: $file"}
    }
    if (!$script:PublicFetch -and ![IO.File]::Exists("$dir\SOURCE.txt")) {[IO.File]::WriteAllText("$dir\SOURCE.txt",'Local model')}
}
function Install-SoriModels($Path) {
    $arm=Test-SoriArm64 "$base\soritype.exe"
    $src=(Resolve-Path -LiteralPath $Path.Trim('"')).ProviderPath.TrimEnd('\')
    $stage="$base\models\.import-$([guid]::NewGuid().ToString('N'))"
    $ids=@(); $moved=@(); $placed=@()
    try {
        foreach ($id in 'int8','gpu_int8') {
            if ($arm -and $id -eq 'gpu_int8') {continue}
            $candidate=$null
            if ([IO.Path]::GetFileName($src) -in $id,"$id.zip") {$candidate=$src}
            elseif ([IO.Directory]::Exists("$src\$id")) {$candidate="$src\$id"}
            elseif ([IO.File]::Exists("$src\$id.zip")) {$candidate="$src\$id.zip"}
            if ($candidate) {
                Copy-SoriModel $candidate "$stage\new" $id
                $ids+=$id
            }
        }
        if ($arm -and !$ids.Count) {throw 'ARM64에는 int8 CPU 모델이 필요합니다.'}
        if (!$ids.Count) {throw 'int8 또는 gpu_int8 모델이 필요합니다.'}
        [void][IO.Directory]::CreateDirectory("$stage\old")
        Stop-SoriApp $base
        if (!$script:PublicFetch) {
            $script:PendingModels="$base\models\.pending-$([guid]::NewGuid().ToString('N'))"
            Invoke-SoriIO { [IO.Directory]::Move("$stage\new",$script:PendingModels) }
            return
        }
        try {
            foreach($id in $ids) {
                $dst="$base\models\$id"
                if ([IO.Directory]::Exists($dst)) {Invoke-SoriIO { [IO.Directory]::Move($dst,"$stage\old\$id") };$moved+=$id}
                Invoke-SoriIO { [IO.Directory]::Move("$stage\new\$id",$dst) }
                $placed+=$id
            }
        } catch {
            foreach($id in $placed){Invoke-SoriIO { [IO.Directory]::Move("$base\models\$id","$stage\new\$id") }}
            foreach($id in $moved){Invoke-SoriIO { [IO.Directory]::Move("$stage\old\$id","$base\models\$id") }}
            throw
        }
        Remove-SoriTree $stage "$stage\old"
    } finally {
        if (![IO.Directory]::Exists("$stage\old") -or !(Get-ChildItem -LiteralPath "$stage\old" -Force -ErrorAction Stop)) {Remove-SoriTree $base $stage}
        else {Write-Warning "이전 모델 보관 위치: $stage\old"}
    }
}
function Add-SoriOptionalPack($Device,$Stage,$CanGpu,$GpuDeclined) {
    if (!$CanGpu -or $GpuDeclined) {return}
    if ($Device -eq 'cpu') {$second='cuda'; $label='GPU(NVIDIA)'; $id='gpu_int8'}
    else {$second='cpu'; $label='CPU'; $id='int8'}
    if ((Read-Host "$label 모델도 같은 저장소에서 받을까요? (y/N)") -ne 'y') {return}
    # Keep partial output out of the directory scanned by Install-SoriModels.
    $extra="$Stage\optional"
    try {
        [void][IO.Directory]::CreateDirectory($extra)
        [IO.File]::Copy("$Stage\silero_vad.onnx","$extra\silero_vad.onnx")
        Invoke-SoriFetch $second $extra
        [IO.Directory]::Move("$extra\$id","$Stage\$id")
    } catch {
        Write-Warning "$label 모델을 받지 못했습니다. 먼저 받은 모델만 추가합니다."
    }
}
function Invoke-SoriFetch($Device,$Stage) {
    $p=[Diagnostics.ProcessStartInfo]::new($exe)
    $p.UseShellExecute=$false
    $p.RedirectStandardOutput=$true
    $p.Arguments='--fetch --device '+$Device+' --models "'+$stage+'" --runtime "'+$base+'\runtime"'
    if ($ModelRepo) {
        if ($ModelRepo -notmatch '^[\w.-]+/[\w.-]+$' -or $ModelRevision -notmatch '^[\w./-]+$') {throw '잘못된 저장소 이름이나 revision'}
        $p.Arguments+=' --stage-private --model-repo "'+$ModelRepo+'" --model-revision "'+$ModelRevision+'"'
        if (!$env:HF_TOKEN) {
            foreach($path in @($env:HF_TOKEN_PATH,$(if($env:HF_HOME){"$env:HF_HOME\token"}),"$env:USERPROFILE\.cache\huggingface\token")) {
                if ($path -and [IO.File]::Exists($path)) {$p.EnvironmentVariables['HF_TOKEN']=[IO.File]::ReadAllText($path).Trim();break}
            }
        }
    }
    if (!$ModelRepo) {$p.EnvironmentVariables.Remove('HF_TOKEN')}
    $child=[Diagnostics.Process]::Start($p)
    try {
        while (($line=$child.StandardOutput.ReadLine()) -ne $null) {Write-Host $line}
        $child.WaitForExit()
        if ($child.ExitCode) {throw "모델 받기 실패 ($($child.ExitCode))"}
    } finally {
        try {if (!$child.HasExited) {$child.Kill();$child.WaitForExit()}}
        finally {$child.Dispose()}
    }
}

function Get-SoriTestSize($Models) {
    if ([IO.File]::Exists("$Models\int8\encoder.onnx")) {return 'standard'}
    if ([IO.File]::Exists("$Models\int4\encoder.onnx")) {return 'light'}
    if ([IO.File]::Exists("$Models\moonshine_tiny\encoder_model.onnx")) {return 'tiny'}
}
function Test-SoriCustom($Models,$Gpu) {
    if (![IO.Directory]::Exists("$Models\custom") -or [IO.File]::GetAttributes("$Models\custom") -band [IO.FileAttributes]::ReparsePoint) {return $false}
    foreach ($item in Get-ChildItem -LiteralPath "$Models\custom" -Directory -ErrorAction SilentlyContinue) {
        if ($item.Name -cnotmatch '^m[0-9]{1,41}$' -or $item.Attributes -band [IO.FileAttributes]::ReparsePoint) {continue}
        try {
            $json=[IO.FileInfo]::new("$($item.FullName)\model.json")
            $vad=[IO.FileInfo]::new("$($item.FullName)\silero_vad.onnx")
            if (!$vad.Exists -or !$vad.Length -or !$json.Exists -or $json.Length -ge 4096 -or ($json.Attributes -bor $vad.Attributes) -band [IO.FileAttributes]::ReparsePoint) {continue}
            $meta=Get-Content -LiteralPath "$($item.FullName)\model.json" -Raw -Encoding UTF8 -ErrorAction Stop | ConvertFrom-Json -ErrorAction Stop
            if ($meta.id -cne $item.Name -or $meta.name -isnot [string] -or $meta.source -isnot [string] -or $meta.name.Length -gt 24) {continue}
        } catch {continue}
        foreach ($id in 'int8','gpu_int8') {
            if ($id -eq 'gpu_int8' -and !$Gpu) {continue}
            $pack="$($item.FullName)\$id"
            if (![IO.Directory]::Exists($pack) -or [IO.File]::GetAttributes($pack) -band [IO.FileAttributes]::ReparsePoint) {continue}
            $ok=$true
            foreach ($file in 'SOURCE.txt','encoder.onnx','decoder.onnx','mel_filters.npy','vocab.json') {
                $info=[IO.FileInfo]::new("$($item.FullName)\$id\$file")
                if (!$info.Exists -or $info.Length -eq 0 -or $info.Attributes -band [IO.FileAttributes]::ReparsePoint) {$ok=$false;break}
            }
            if ($ok) {return $true}
        }
    }
    return $false
}
if ($Log) {Start-Transcript -LiteralPath $Log -Append | Out-Null}
try {
    if ($Action -in 'Publish','Undo','Commit') {Publish-SoriGPU $base ([IO.Path]::GetDirectoryName($PSScriptRoot)) $Version $Action;return}
    if ($Action -eq 'Test') {
        $work=[IO.Path]::GetDirectoryName($PSScriptRoot)
        if (!$Models) {$Models="$base\models"}
        $size=Get-SoriTestSize $Models
        if (!$size) {exit 0} # No CPU model. The app will offer recovery on startup.
        $p=[Diagnostics.ProcessStartInfo]::new("$work\soritype.exe",'--self-test --device cpu --runtime "'+$PSScriptRoot+'" --models "'+$Models+'" --model-size '+$size+' --installer-proof')
        $p.UseShellExecute=$false
        $p.CreateNoWindow=$true
        $p.EnvironmentVariables.Remove('HF_TOKEN')
        $child=[Diagnostics.Process]::Start($p)
        try {
            if (!$child.WaitForExit(120000)) {$child.Kill();$child.WaitForExit();exit 5}
            exit $child.ExitCode
        } finally {$child.Dispose()}
    }
    if ($Action -in 'Stop','Remove') {
        foreach ($i in 0..3) {Invoke-SoriIO { [IO.File]::Delete("$PSScriptRoot\owner$i") }}
        Write-SoriOwners $base $PSScriptRoot $Action
    }
    if ($Stop -or $Action -eq 'Stop') {Stop-SoriApp $base;return}
    if ($Action -eq 'Launch') {Start-SoriAndWait $base $ShowSettings.IsPresent;return}
    if ($Action -eq 'Remove') {
        if (!(Test-Path -LiteralPath "$PSScriptRoot\uninstall-only") -or (!(Test-Path -LiteralPath "$base\soritype.install") -and !(Test-Path -LiteralPath "$base\dictate.py"))) {throw '설치 표식 오류'}
        Stop-SoriApp $base
        [IO.File]::Delete("$base\legacy-ko")
        $modelsDir="$base\models"
        if ([IO.Directory]::Exists($modelsDir)) {
            if ([IO.File]::GetAttributes($modelsDir) -band [IO.FileAttributes]::ReparsePoint) {
                Remove-SoriTree $base $modelsDir
            } else {
                foreach($item in Get-ChildItem -LiteralPath $modelsDir -Force) {
                    if ($item.Name -in 'gpu_int8','int8','int4','moonshine_tiny','.downloads','custom' -or $item.Name -match '^(?:(int8|gpu_int8|int4|moonshine_tiny)\.previous-)?\.staging-\d+(-\d+){1,2}$|^\.(import|pending)-[a-f0-9]{32}$') {
                        Remove-SoriTree $modelsDir $item.FullName
                    }
                }
            }
        }
        if ([IO.Directory]::Exists($modelsDir) -and !([IO.File]::GetAttributes($modelsDir) -band [IO.FileAttributes]::ReparsePoint)) {[IO.File]::Delete("$modelsDir\.migration.json")}
        foreach($dir in '.python','.venv','.tools','.cache','__pycache__','runtime') {Remove-SoriTree $base "$base\$dir"}
        return
    }
    $arm=Test-SoriArm64 $exe
    if ($Models -and $ModelRepo) {throw '-Models와 -ModelRepo는 하나만 지정하세요.'}
    if ($Models) {Install-SoriModels $Models;Write-Host '모델 추가를 위해 앱을 종료했습니다. 다시 켜세요.'}
    elseif ($ModelRepo -or (![IO.File]::Exists("$base\models\int8\encoder.onnx") -and ($arm -or ![IO.File]::Exists("$base\models\gpu_int8\encoder.onnx")))) {
        $probe=if (!$arm) {(& $exe --gpu-probe | Out-String) | ConvertFrom-Json}
        $policy=Get-Content -LiteralPath "$PSScriptRoot\manifest.json" -Raw -Encoding UTF8 | ConvertFrom-Json
        $canGpu=!$arm -and $probe.version -ge $policy.driver_min -and $probe.sm -ge $policy.sm_min -and $probe.sm -le $policy.sm_max
        if ($ModelRepo -or !(Test-SoriCustom "$base\models" $canGpu)) {
            $device='cpu'
            if ($canGpu -and (Read-Host 'NVIDIA 모델과 필요한 라이브러리를 받을까요? 최대 약 1.45 GB (y/N)') -eq 'y') {$device='cuda'}
            Write-Host '모델 준비가 끝나면 앱을 종료합니다. 추가 뒤 다시 켜세요.'
            $stage="$base\models\.import-$([guid]::NewGuid().ToString('N'))"
            [void][IO.Directory]::CreateDirectory($stage)
            try {
                [IO.File]::Copy("$base\models\silero_vad.onnx","$stage\silero_vad.onnx")
                Invoke-SoriFetch $device $stage
                if ($ModelRepo) {Add-SoriOptionalPack $device $stage $canGpu ($canGpu -and $device -eq 'cpu')}
                $script:PublicFetch=!$ModelRepo
                Install-SoriModels $stage
            } finally {Remove-SoriTree $base $stage}
        }
    }
    Set-SoriShortcut "$base\$name"
    if ($StartMenu -or $MigrateRun) {
        Set-SoriShortcut (Join-Path ([Environment]::GetFolderPath('Programs')) $name) -OwnedOnly:(!$StartMenu)
    }
    if ($Desktop -or $MigrateRun) {
        Set-SoriShortcut (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) $name) -OwnedOnly:(!$Desktop)
    }
    $value=if ($Autostart -or $MigrateRun) {Get-SoriRunValue $registry}
    if ($Autostart -or ($MigrateRun -and (Test-SoriRun $base $value))) {
        $launch=Get-SoriLaunchArgs $base $value $arm
        if ($value -and !(Test-SoriRun $base $value)) {throw '다른 설치의 자동 실행 항목입니다.'}
        if (!(Test-Path -LiteralPath $registry)) {New-Item -Path $registry | Out-Null}
        New-ItemProperty -LiteralPath $registry -Name soritype -PropertyType String -Value (('"'+$exe+'" '+$launch).TrimEnd()) -Force | Out-Null
    }
} finally {if ($Log) {Stop-Transcript | Out-Null}}

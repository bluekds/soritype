# No real shell links, Run key, process enumeration or app. Use only synthetic inputs.
$ErrorActionPreference='Stop'
$work=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..\..").ProviderPath
. "$PSScriptRoot\..\rust\temp.ps1"
. "$PSScriptRoot\runtime\paths.ps1"
$base="$env:TEMP\한 글 [설치] $([guid]::NewGuid().ToString('N'))"
function Assert-Sori([bool]$ok,$message) {if(!$ok){throw $message}}
$old='"'+$base+'\.python\py\pythonw.exe" -s "'+$base+'\dictate.py"'
$new='"'+$base+'\soritype.exe"'
$other='"'+$base+'2\soritype.exe"'
foreach($cmd in $old,$new,$old.Replace('pythonw.exe','python.exe'),$old.Replace('\dictate.py','/temp/../DICTATE.py')){
    Assert-Sori (Test-SoriRun $base $cmd) "expected owner: $cmd"
}
foreach($cmd in $other,$old.Replace('-s','-c'),$old.Replace('dictate.py','dictate.py.bak'),$old.Replace('dictate.py','other.py'),$old.Replace('pythonw.exe','other.exe'),''){
    Assert-Sori (!(Test-SoriRun $base $cmd)) "unexpected owner: $cmd"
}
$extra=$old.Replace('-s','-u -s -B')+' --device cuda --model "a b" --unknown nope --type --autostart on'
Assert-Sori ((Get-SoriLaunchArgs $base $extra $false) -ceq '--device "cuda" --model "a b" --type') 'preserve supported options only'
Assert-Sori ((Get-SoriLaunchArgs $base ($old+' --model "gpu custom"') $false) -ceq '--model "gpu custom"') 'migrate GPU model without explicit device'
Assert-Sori ((Get-SoriLaunchArgs $base ($old+' --device=cuda --type') $true) -ceq '--device "cpu" --type') 'migrate Python device on ARM64'
Assert-Sori ($null -eq (Get-SoriLaunchArgs $base $other)) 'ignore foreign invocation'
Assert-Sori ((Get-SoriLaunchArgs $base ($new+' --device=cpu')) -ceq '--device=cpu') 'rust options'
Assert-Sori ($null -ne (Get-SoriLaunchArgs $base $old)) 'no extra arguments'
foreach($original in $old,$new,$other,$null) {
    $fake=[pscustomobject]@{Run=$original;Link=$original;Working='keep';Icon='retain'}
    $snapshot=$fake.PSObject.Copy()
    if($null -ne (Get-SoriLaunchArgs $base $fake.Run)){$fake.Run=$new;$fake.Link=$new;$fake.Icon="$base\soritype.exe,0"}
    if($original -eq $old){Assert-Sori ($fake.Link -eq $new -and $fake.Icon -eq "$base\soritype.exe,0" -and $fake.Working -eq 'keep') 'switch'}
    else {Assert-Sori ($fake.Run -eq $original -and $fake.Link -eq $original) 'foreign or absent'}
    $fake=$snapshot
    Assert-Sori ($fake.Run -ceq $original -and $fake.Link -ceq $original -and $fake.Icon -eq 'retain') 'restore'
}
Assert-Sori ((Get-SoriOwnerExe $base 'temp' 'Remove') -eq "$base\soritype.exe") 'uninstaller uses installed app'
Assert-Sori ((Get-SoriOwnerExe $base 'temp' 'Stop') -eq 'temp\..\soritype.exe') 'installer uses staged app'
$iss=[IO.File]::ReadAllText("$PSScriptRoot\soritype.iss")
Assert-Sori ($iss -match '(?s)ssPostInstall.+?PostFailed := True;.+?Restore\(Relaunch\);\s+if not Broken then SuppressibleMsgBox\(PostFailureText,[^;]+;\s+exit;' -and $iss.Contains('if PostFailed then Result := 5;')) 'post-install failure restores, reports and fails'
Assert-Sori ($iss -match '(?s)PageID=wpFinished.+?PostFailed then begin\s+LaunchBox.Visible := False;.+?FinishedLabel.Caption := PostFailureText;') 'failure page'
Assert-Sori ($iss -match 'PostFailed := True;\s+Restore\(True\);') 'ready rollback fails'
Assert-Sori ($iss -match "Link.IconLocation := Root\+'\\soritype.exe,0';\s+if not Owned") 'migrated link icon'
$build=[IO.File]::ReadAllText("$PSScriptRoot\build.ps1")
$check=[scriptblock]::Create($build).Ast.Find({
    param($node)
    $node -is [Management.Automation.Language.InvokeMemberExpressionAst] -and
    $node.Member.Value -eq 'Contains' -and $node.Extent.Text.Contains('soritype $Version')
},$true)
Assert-Sori ($null -ne $check) 'embedded version check missing'
& {
    $version='1.6.0'
    $match=[scriptblock]::Create($check.Extent.Text)
    foreach ($suffix in '','0','-alpha.1') {
        $bytes=[Text.Encoding]::ASCII.GetBytes("soritype $version$suffix`n")
        Assert-Sori ((& $match) -eq ($suffix -eq '')) "embedded version suffix $suffix"
    }
}
# Import only the two model functions from the support script.
$ast=[scriptblock]::Create([IO.File]::ReadAllText("$PSScriptRoot\runtime\setup.ps1")).Ast
foreach ($def in $ast.EndBlock.Statements) {
    if ($def -is [Management.Automation.Language.FunctionDefinitionAst] -and $def.Name -in 'Copy-SoriModel','Install-SoriModels') {
        . ([scriptblock]::Create($def.Extent.Text))
    }
}
function Stop-SoriApp($Root){Assert-Sori ($Root -eq $base) 'fake stop'}
try {
    [void][IO.Directory]::CreateDirectory($base)
    # Redirect the copied helper to a read-only, unrelated key and synthetic link folders.
    $fixture="$base\owner-test"
    [void][IO.Directory]::CreateDirectory($fixture)
    $run='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    $empty='HKCU:\Software\Microsoft'
    Assert-Sori ($null -eq (Get-Item -LiteralPath $empty).GetValue('soritype')) 'fixture requires absent value'
    $paths=[IO.File]::ReadAllText("$PSScriptRoot\runtime\paths.ps1")
    Assert-Sori ($paths.Contains($run)) 'Run fixture redirect'
    $paths=$paths.Replace($run,$empty).Replace("[Environment]::GetFolderPath('Programs')",'$Root').Replace("[Environment]::GetFolderPath('DesktopDirectory')",'$Root')
    $paths+="`nfunction Stop-SoriApp { param(`$Root) }"
    [IO.File]::WriteAllText("$fixture\paths.ps1",$paths,[Text.Encoding]::UTF8)
    [IO.File]::Copy("$PSScriptRoot\runtime\setup.ps1","$fixture\setup.ps1")
    [IO.File]::WriteAllText("$fixture\uninstall-only",'1')
    [IO.File]::WriteAllText("$base\soritype.install",'1')
    & {
        . "$fixture\paths.ps1"
        Write-SoriOwners $base $fixture
        Assert-Sori (![IO.File]::Exists("$fixture\owner3")) 'absent Run owner'
        Assert-Sori ($null -eq (Get-SoriRunValue "$empty\$([guid]::NewGuid())")) 'absent Run key'
    }
    $managed = 'int4','moonshine_tiny','int4.previous-.staging-0-1','moonshine_tiny.previous-.staging-0-1-2','.staging-0-1'
    foreach ($name in $managed + 'int4-keep') {
        [void][IO.Directory]::CreateDirectory("$base\models\$name")
        [IO.File]::WriteAllText("$base\models\$name\item",'test')
    }
    foreach ($action in 'Stop','Remove') {
        [IO.File]::WriteAllText("$fixture\owner3",'stale')
        & "$fixture\setup.ps1" -InstallRoot $base -Action $action
        Assert-Sori (![IO.File]::Exists("$fixture\owner3")) "$action clears stale owner"
    }
    foreach ($name in $managed) {Assert-Sori (![IO.Directory]::Exists("$base\models\$name")) "Remove $name"}
    Assert-Sori ([IO.File]::Exists("$base\models\int4-keep\item")) 'keep unknown folder'
    $pe="$base\soritype.exe"
    foreach($machine in 0xAA64,0x8664){
        $header=[byte[]]::new(128)
        [BitConverter]::GetBytes([uint16]0x5a4d).CopyTo($header,0)
        [BitConverter]::GetBytes(80).CopyTo($header,60)
        [BitConverter]::GetBytes(0x4550).CopyTo($header,80)
        [BitConverter]::GetBytes([uint16]$machine).CopyTo($header,84)
        [IO.File]::WriteAllBytes($pe,$header)
        $expectedArm=$machine -eq 0xAA64
        Assert-Sori ((Test-SoriArm64 $pe) -eq $expectedArm) "PE $machine"
        foreach($device in '--device cuda','--device=cuda','--device "cuda"','"--device=cuda"','"--device" "cuda"','--device=cudart'){
            $line='--model "a --device cuda b"  '+$device+' --type'
            $want=if ($expectedArm -and !$device.EndsWith('cudart')) {$line.Replace("  $device ",('  '+$device.Replace('cuda','cpu')+' '))}else{$line}
            Assert-Sori ((Get-SoriLaunchArgs $base "$new $line") -ceq $want) "Rust launch $machine $device"
        }
        if ($expectedArm){
            [void][IO.Directory]::CreateDirectory("$base\source\gpu_int8")
            $blocked=$false
            try {Install-SoriModels "$base\source\gpu_int8"} catch {$blocked=$_.Exception.Message -like '*ARM64*'}
            Assert-Sori $blocked 'ARM64 import rejects GPU without caller state'
        }
    }
    foreach($id in 'int8','gpu_int8'){
        $dir=[IO.Directory]::CreateDirectory("$base\source\$id").FullName
        foreach($name in 'encoder.onnx','decoder.onnx','vocab.json','mel_filters.npy'){[IO.File]::WriteAllText("$dir\$name",'new')}
    }
    [void][IO.Directory]::CreateDirectory("$base\models\int8")
    [IO.File]::WriteAllText("$base\models\int8\encoder.onnx",'old')
    [IO.File]::WriteAllText("$base\models\gpu_int8",'conflict')
    $failed=$false
    try {Install-SoriModels "$base\source"} catch {$failed=$true}
    Assert-Sori ($failed -and [IO.File]::ReadAllText("$base\models\int8\encoder.onnx") -eq 'old') 'rollback'
    [IO.File]::Delete("$base\models\gpu_int8")
    Install-SoriModels "$base\source"
    Assert-Sori ([IO.File]::Exists("$base\models\gpu_int8\SOURCE.txt")) 'source marker'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory("$base\source\int8","$base\int8.zip",[IO.Compression.CompressionLevel]::Optimal,$true)
    Install-SoriModels "$base\int8.zip"
    Assert-Sori ([IO.File]::ReadAllText("$base\models\int8\encoder.onnx") -eq 'new') 'ZIP'
    [IO.File]::Delete("$base\source\int8\encoder.onnx")
    $failed=$false
    try {Install-SoriModels "$base\source\int8"} catch {$failed=$true}
    Assert-Sori ($failed -and [IO.File]::ReadAllText("$base\models\int8\encoder.onnx") -eq 'new') 'missing member'
    $v='1.2.3'
    $rel="runtime\$v\win-x64-gpu"
    $src="$base\payload"
    foreach($path in "$base\$rel","$src\$rel") {[void][IO.Directory]::CreateDirectory($path)}
    [IO.File]::WriteAllText("$base\$rel\a.dll",'old')
    [IO.File]::WriteAllText("$src\$rel\a.dll",'new')
    Publish-SoriGPU $base $src $v Publish
    Assert-Sori ([IO.File]::ReadAllText("$base\$rel\a.dll") -eq 'new') 'publish'
    [IO.File]::WriteAllText("$src\$rel\a.dll",'linked')
    Assert-Sori ([IO.File]::ReadAllText("$base\$rel\a.dll") -eq 'linked') 'hard link'
    Publish-SoriGPU $base $src $v Undo
    Assert-Sori ([IO.File]::ReadAllText("$base\$rel\a.dll") -eq 'old') 'undo GPU'
    Publish-SoriGPU $base $src $v Publish
    Publish-SoriGPU $base $src $v Commit
    Assert-Sori (![IO.Directory]::Exists("$base\runtime\$v\.installer-old")) 'clean old'
    # Interrupted before publication: restore the only copy, then roll back a new attempt.
    $parent="$base\runtime\$v"
    [IO.Directory]::Move("$base\$rel","$parent\.installer-old")
    [IO.File]::WriteAllText("$parent\.installer-old\keep",'original')
    [void][IO.Directory]::CreateDirectory("$parent\.installer-new")
    [IO.File]::WriteAllText("$parent\.installer-new\junk",'partial')
    Publish-SoriGPU $base $src $v Publish
    Assert-Sori (![IO.File]::Exists("$base\$rel\junk")) 'discard partial stage'
    Publish-SoriGPU $base $src $v Undo
    Assert-Sori ([IO.File]::Exists("$base\$rel\keep")) 'restore interrupted rename'
    # Interrupted Commit: preserve the installed tree, not its stale backup.
    [void][IO.Directory]::CreateDirectory("$parent\.installer-old")
    [IO.File]::WriteAllText("$parent\.installer-old\obsolete",'previous')
    Publish-SoriGPU $base $src $v Publish
    Publish-SoriGPU $base $src $v Undo
    Assert-Sori ([IO.File]::Exists("$base\$rel\keep") -and ![IO.File]::Exists("$base\$rel\obsolete")) 'recover interrupted commit'
    [IO.File]::SetAttributes("$base\$rel\a.dll",'ReadOnly')
    Remove-SoriTree $base "$base\$rel"
    Assert-Sori (![IO.Directory]::Exists("$base\$rel")) 'readonly cleanup'
    $attempts=[Collections.Generic.List[int]]::new()
    Invoke-SoriIO {
        $attempts.Add(1)
        if ($attempts.Count -eq 1) {throw [ComponentModel.Win32Exception]::new(32)}
    }
    Assert-Sori ($attempts.Count -eq 2) 'temporary sharing violation recovered'
    $retry=[IO.Directory]::CreateDirectory("$base\retry").FullName
    $lock=[IO.File]::Open("$retry\locked",'CreateNew','Write','None')
    $failed=$false
    try {Remove-SoriTree $base $retry} catch {$failed=$true} finally {$lock.Dispose()}
    Assert-Sori ($failed -and [IO.File]::Exists("$retry\locked")) 'lock preserved'
    Remove-SoriTree $base $retry
    Assert-Sori (![IO.Directory]::Exists($retry)) 'retry removal'
    $iss=[IO.File]::ReadAllText("$PSScriptRoot\soritype.iss")
    Assert-Sori ($iss.Contains('if Installing and Existing then BackupRust(False)') -and $iss.Contains('if CurStep=ssInstall then Installing := True')) 'rollback before switch'
    Assert-Sori ($iss.Contains('CheckSpace(True)') -and $iss.Contains("if Result='' then CheckSpace(False)")) 'space gates'
    Assert-Sori ($iss.Contains('WriteSupport;') -and !$iss.Contains("Helper(Root+'\runtime\setup.ps1'")) 'independent uninstaller'
    Assert-Sori ($iss.Contains('x64os or arm64') -and $iss.Contains("if IsArm64 then Src := 'arm64-'") -and $iss.Contains("if not IsArm64 then DevicePage.Add('NVIDIA") -and $iss.Contains("if not IsArm64 and HasRust")) 'ARM64 native extraction and CPU-only selection'
    Assert-Sori ($iss.Contains("RetryIO('move',ExpandConstant") -and $iss.Contains("RetryIO('move',Temp,Work)") -and !$iss.Contains('if not Probed then ExtractNative')) 'retry temporary extraction'
    Assert-Sori ($iss.Contains('Result := Existing and ((PageID=DevicePage.ID)') -and $iss.Contains('인터넷 연결이 필요합니다.')) 'ARM CPU download notice'
    # Inspect both gates and the order in which reuse gives way to a consented download.
    Assert-Sori ($iss.Contains("ReusingGPU := Mode='reuse';") -and $iss.Contains("if (Chosen='cuda') and not ReusingGPU then begin")) 'reuse must only reserve base space'
    Assert-Sori ($iss -match "(?s)Mode='reuse';\s+CheckSpace\(True\).*Fetch\('reuse'\).*Rc=13.*Fetch\('download'\).*CheckSpace\(False\)") 'recheck download and file copy'
    Assert-Sori ($iss.Contains('ConfirmUninstall=') -and !$iss.Contains("SuppressibleMsgBox('개인 모델")) 'single confirmation'
    Assert-Sori ($iss.Contains('if Rc=6 then Rc := 14;') -and $iss.Contains('14: Result :=') -and $iss.Contains('Result := Failure(Rc);') -and $iss.Contains("if (Result<>'') and Stopped then Restore(Relaunch);")) 'wrong result before file copy'
    'PASS missing Run key/value, Stop/Remove, ownership, link/Run arguments, GPU hard links, locked-file retry, directory/ZIP import and rollback'
} finally {
    Remove-SoriTree $env:TEMP $base
}

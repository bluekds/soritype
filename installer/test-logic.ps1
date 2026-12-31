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
Assert-Sori ($iss.Contains('LanguageDetectionMethod=uilanguage') -and $iss.Contains('ShowLanguageDialog=no') -and $iss.Contains('UsePreviousLanguage=no') -and $iss.IndexOf('Name: "en"') -lt $iss.IndexOf('Name: "ko"')) 'Windows UI language with English fallback'
Assert-Sori ($iss.Contains('DestName: "legacy-ko"; Flags: onlyifdoesntexist; Check: UpgradeInstall') -and $iss.Contains('begin Result := Existing and LegacyKorean; end;')) 'preserve Korean on upgrades without settings'
Assert-Sori ($iss.Contains("RegQueryStringValue(HKCU,UninstallKey,'DisplayVersion',PreviousVersion)") -and $iss.Contains('LegacyKorean := BeforeLanguageSelection(PreviousVersion)') -and $iss.Contains('((Major < 1) or ((Major = 1) and (Minor < 10)))')) 'known versions before 1.10'
Assert-Sori ($iss.Contains('LegacyKorean := Existing;') -and $iss.Contains('Result := (Major < 0) or (Minor < 0) or') -and $iss.Contains('if Sep < 2 then exit;')) 'unknown installed version keeps Korean'
Assert-Sori ($iss.Contains('if (Dots < 1) or (Dots > 3) then exit;') -and $iss.Contains("if (V[I] < '0') or (V[I] > '9') then exit;")) 'validate all version components'
function Test-SoriLegacyVersion([string]$VersionText) {
    if ($VersionText -notmatch '^[0-9]+(\.[0-9]+){1,3}$') {return $true}
    $parts=$VersionText.Split('.')
    return ([int]$parts[0] -lt 1 -or ([int]$parts[0] -eq 1 -and [int]$parts[1] -lt 10))
}
foreach($invalid in $null,'','v1.9.0','nonsense','1.bad.0','1.10.bad'){
    Assert-Sori (Test-SoriLegacyVersion $invalid) 'invalid previous version uses Korean'
}
Assert-Sori ($iss.Contains('Type: files; Name: "{app}\legacy-ko"') -and [IO.File]::ReadAllText("$PSScriptRoot\runtime\setup.ps1").Contains('[IO.File]::Delete("$base\legacy-ko")')) 'uninstall cleans the language marker'
foreach($v in '0.9.0','1.8.0','1.9.9','1.10.0','1.11.1','2.0.0'){
    $legacy=Test-SoriLegacyVersion $v
    Assert-Sori ($legacy -eq ([version]$v -lt [version]'1.10.0')) "language marker $v"
}
Assert-Sori ($iss.Contains("KoreanName = '$($SoriNames[0])';") -and $iss.Contains("EnglishName = '$($SoriNames[1])';")) 'shared localized shortcut names'
Assert-Sori ($iss.Contains('UninstallDisplayName={code:DisplayTitle}') -and $iss.Contains('(PreviousName=KoreanName) or (PreviousName=EnglishName)')) 'preserve recognized uninstall names'
Assert-Sori ($iss.Contains('not Owned[(I+3) mod 6]') -and $iss.Contains('for I := 0 to 5 do if Owned[I] then RetryDelete(Links[I])')) 'check both shortcut names before creation and removal'
foreach($key in 'StartAtLogin','DesktopLink','ConfirmUninstall'){foreach($lang in 'ko','en'){Assert-Sori ($iss.Contains("$lang.$key=")) "missing $lang.$key"}}
Assert-Sori ($iss -match '(?s)ssPostInstall.+?PostFailed := True;.+?Restore\(Relaunch\);\s+if not Broken then SuppressibleMsgBox\(PostFailureText,[^;]+;\s+exit;' -and $iss.Contains('if PostFailed then Result := 5;')) 'post-install failure restores, reports and fails'
Assert-Sori ($iss -match '(?s)PageID=wpFinished.+?PostFailed then begin\s+LaunchBox.Visible := False;.+?FinishedLabel.Caption := PostFailureText;') 'failure page'
Assert-Sori ($iss -match 'PostFailed := True;\s+Restore\(True\);') 'ready rollback fails'
Assert-Sori ($iss.Contains('OleCheck(Link.SetIconLocation(Exe, 0))') -and $iss.Contains('OleCheck(Persist.Load(Path, 0))')) 'update existing shortcut in place'
$runtimePaths=[IO.File]::ReadAllText("$PSScriptRoot\runtime\paths.ps1")
foreach ($production in $iss,$runtimePaths,[IO.File]::ReadAllText("$PSScriptRoot\runtime\setup.ps1")) {
    Assert-Sori (!$production.Contains('WScript'+'.Shell')) 'Unicode shortcut APIs only'
}
foreach($desc in 'soritype 받아쓰기: 단축키를 누른 채 말하고 떼기','SoriType: Hold the shortcut to speak, then release'){
    Assert-Sori ($iss.Contains($desc) -and $runtimePaths.Contains($desc)) 'shared shortcut descriptions'
}
Assert-Sori ($iss.IndexOf("'DisplayName',PreviousName") -gt $iss.IndexOf('Existing := False;')) 'check install before using old name'
Assert-Sori ($iss.Contains('Result := Existing;') -and $iss.Contains('for I := 0 to 5 do if Owned[I] then Result := False;') -and $iss.Contains('ApplyShortcuts(False);')) 'repair only when all six are absent, including update'
Assert-Sori ($iss.Contains('if ShortcutFailed and not WizardSilent then') -and $iss.Contains('if NewInstall and not HadRun then')) 'no silent dialog or Run repair'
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
# Import only model functions from the support script.
$ast=[scriptblock]::Create([IO.File]::ReadAllText("$PSScriptRoot\runtime\setup.ps1")).Ast
foreach ($def in $ast.EndBlock.Statements) {
    if ($def -is [Management.Automation.Language.FunctionDefinitionAst] -and $def.Name -in 'Copy-SoriModel','Install-SoriModels','Get-SoriTestSize','Test-SoriCustom','Add-SoriOptionalPack') {
        . ([scriptblock]::Create($def.Extent.Text))
    }
}
function Stop-SoriApp($Root){Assert-Sori ($Root -eq $base) 'fake stop'}
try {
    [void][IO.Directory]::CreateDirectory($base)
    $testRoot="$base\test-size"
    Assert-Sori (!(Get-SoriTestSize $testRoot)) 'missing all models'
    foreach ($case in @(@('moonshine_tiny\encoder_model.onnx','tiny'),@('int4\encoder.onnx','light'),@('int8\encoder.onnx','standard'))) {
        $file="$testRoot\$($case[0])"
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file))
        [IO.File]::WriteAllText($file,'x')
        Assert-Sori ((Get-SoriTestSize $testRoot) -eq $case[1]) "test size $file"
    }
    [void][IO.Directory]::CreateDirectory("$testRoot\custom\m1\gpu_int8")
    Assert-Sori (!(Test-SoriCustom $testRoot $true)) 'empty custom'
    [IO.File]::WriteAllText("$testRoot\custom\m1\silero_vad.onnx",'x')
    [IO.File]::WriteAllText("$testRoot\custom\m1\model.json",'{"id":"m1","name":"demo","source":"Local model"}')
    foreach ($file in 'SOURCE.txt','encoder.onnx','decoder.onnx','mel_filters.npy','vocab.json') {[IO.File]::WriteAllText("$testRoot\custom\m1\gpu_int8\$file",'x')}
    Assert-Sori ((Test-SoriCustom $testRoot $true) -and !(Test-SoriCustom $testRoot $false)) 'GPU-only custom'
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
    # A separate process: this one may already have compiled the type.
    $quoted=$fixture.Replace("'","''")
    $probe=& powershell.exe -NoProfile -ExecutionPolicy Bypass -Command ". '$quoted\paths.ps1'; `$n=@(Get-SoriLinks 'C:\none' '$quoted\none' `$false).Count; `$n+[int][bool]('SoriShortcut' -as [type])"
    Assert-Sori ("$probe" -eq '0') 'no Add-Type without a shortcut to read'
    [IO.File]::WriteAllText("$fixture\uninstall-only",'1')
    [IO.File]::WriteAllText("$base\soritype.install",'1')
    & {
        . "$fixture\paths.ps1"
        $programs="$fixture\programs"
        $desk="$fixture\desk"
        foreach($dir in $programs,$desk){[void][IO.Directory]::CreateDirectory($dir)}
        $ko="$programs\$($SoriNames[0]).lnk"
        $en="$desk\$($SoriNames[1]).lnk"
        Set-SoriShortcut $base $programs -Language ko
        Set-SoriShortcut $base $desk -Language en
        Assert-Sori ([IO.File]::Exists($ko) -and [IO.File]::Exists($en)) 'fresh ko and en'
        # One compatibility fixture from the legacy writer, with an ASCII name.
        $compat=Join-Path $env:TEMP ("legacy-"+[guid]::NewGuid()+'.lnk')
        try {
            $legacyLink=(New-Object -ComObject WScript.Shell).CreateShortcut($compat)
            $legacyLink.TargetPath="$env:windir\notepad.exe"
            $legacyLink.Arguments='--type'
            $legacyLink.Save()
            Assert-Sori ([SoriShortcut]::Read($compat).Arguments -eq '--type') 'legacy shortcut reader'
        } finally {[IO.File]::Delete($compat)}
        $wide="$fixture\ภาษาไทย-𠀀"
        [void][IO.Directory]::CreateDirectory($wide)
        $path="$wide\ทดสอบ-𠀀.lnk"
        $custom=[SoriShortcut]::new()
        $custom.TargetPath="$base\.python\py\pythonw.exe"
        $custom.Arguments='-s "'+$base+'\dictate.py" --type'
        $custom.WorkingDirectory=$wide
        $custom.Description='คำอธิบาย 𠀀'
        $custom.IconLocation="$wide\ไอคอน.ico"
        $custom.IconIndex=7
        $custom.Save($path,$false)
        $loaded=[SoriShortcut]::Read($path)
        foreach ($field in 'TargetPath','Arguments','WorkingDirectory','Description','IconLocation','IconIndex') {
            Assert-Sori ($loaded.$field -ceq $custom.$field) "Unicode shortcut $field"
        }
        [IO.File]::Delete($path)
        $custom.WorkingDirectory=$fixture
        $custom.Save($ko,$false)
        Set-SoriShortcut $base $programs -Language en
        $migrated=[SoriShortcut]::Read($ko)
        Assert-Sori ($migrated.TargetPath -eq "$base\soritype.exe" -and $migrated.Arguments -eq '--type' -and $migrated.WorkingDirectory -eq $fixture -and $migrated.Description -ceq $custom.Description -and $migrated.IconLocation -eq "$base\soritype.exe" -and $migrated.IconIndex -eq 0) 'legacy Python migration preserves metadata'
        Set-SoriShortcut $base $desk -Language ko -OwnedOnly
        Assert-Sori ([IO.File]::Exists($ko) -and [IO.File]::Exists($en) -and @(Get-SoriLinks $base $desk).Count -eq 1 -and @(Get-SoriLinks $base $programs).Count -eq 1) 'preserve each original name'
        $second="$programs\$($SoriNames[1]).lnk"
        [IO.File]::Copy($en,$second)
        Write-SoriOwners $base $fixture Stop $programs $desk
        foreach($i in 1,5,6){Assert-Sori ([IO.File]::Exists("$fixture\owner$i")) "marker $i"}
        foreach($file in $ko,$second){$custom.Save($file,$false)}
        $lock=[IO.File]::Open($second,'Open','Read','Read')
        $failed=$false
        try {Set-SoriShortcut $base $programs -Language en 3>$null} catch {$failed=$true} finally {$lock.Dispose()}
        Assert-Sori ($failed -and [SoriShortcut]::Read($ko).TargetPath -eq $custom.TargetPath) 'roll back both on locked update'
        Set-SoriShortcut $base $programs -Language en
        foreach($file in $ko,$second){
            $updated=[SoriShortcut]::Read($file)
            Assert-Sori ($updated.TargetPath -eq "$base\soritype.exe" -and $updated.Arguments -eq '--type' -and $updated.Description -ceq $custom.Description) 'update both owned names'
        }
        $foreign=[SoriShortcut]::new()
        $foreign.TargetPath=$foreign.IconLocation="$fixture\other.exe"
        $foreign.WorkingDirectory=$fixture
        $foreign.Description='foreign'
        $foreign.Save($second,$false)
        Set-SoriShortcut $base $programs -Language en
        foreach($dir in $programs,$desk){foreach($owned in Get-SoriLinks $base $dir){[IO.File]::Delete($owned.Path)}}
        Assert-Sori (![IO.File]::Exists($ko) -and ![IO.File]::Exists($en) -and [IO.File]::Exists($second)) 'remove only ours'
        $warnings=@(Set-SoriShortcut $base $programs -Language en 3>&1)
        $warnings+=@(Set-SoriShortcut $base $programs -Language en 3>&1)
        Assert-Sori (@($warnings | Where-Object {$_ -like '*Run soritype.exe*'}).Count -eq 1) 'one nonfatal shortcut notice'
        Assert-Sori ([SoriShortcut]::Read($second).TargetPath -eq $foreign.TargetPath) 'never overwrite foreign SoriType'
        function Test-RepairNeeded {
            foreach($dir in $base,$programs,$desk){if(Get-SoriLinks $base $dir){return $false}}
            return $true
        }
        Assert-Sori (Test-RepairNeeded) 'foreign alone does not prevent repair'
        foreach($dir in $base,$programs,$desk){
            foreach($lang in 'ko','en'){
                if($dir -eq $programs -and $lang -eq 'en'){[IO.File]::Delete($second)}
                Set-SoriShortcut $base $dir -Language $lang
                Assert-Sori (!(Test-RepairNeeded)) "single owned $dir $lang prevents repair"
                [IO.File]::Delete((Get-SoriLinks $base $dir).Path)
            }
        }
        Assert-Sori (Test-RepairNeeded) 'no owned shortcuts'
        Write-SoriOwners $base $fixture Stop $programs $desk
        Assert-Sori (![IO.File]::Exists("$fixture\owner3")) 'absent Run owner'
        Assert-Sori ($null -eq (Get-SoriRunValue "$empty\$([guid]::NewGuid())")) 'absent Run key'
    }
    $managed = 'custom','.pending-00000000000000000000000000000000','int4','moonshine_tiny','int4.previous-.staging-0-1','moonshine_tiny.previous-.staging-0-1-2','.staging-0-1'
    foreach ($name in $managed + 'int4-keep') {
        [void][IO.Directory]::CreateDirectory("$base\models\$name")
        [IO.File]::WriteAllText("$base\models\$name\item",'test')
    }
    $journal="$base\models\.migration.json"
    [IO.File]::WriteAllText($journal,'plan')
    [void][IO.Directory]::CreateDirectory("$base\translator\b13368")
    [IO.File]::WriteAllText("$base\translator\b13368\item",'test')
    foreach ($action in 'Stop','Remove') {
        [IO.File]::WriteAllText("$fixture\owner3",'stale')
        & "$fixture\setup.ps1" -InstallRoot $base -Action $action
        if ($action -eq 'Stop') {
            Assert-Sori ([IO.File]::ReadAllText("$base\models\custom\item") -eq 'test') 'update preserves custom'
            Assert-Sori ([IO.File]::ReadAllText($journal) -eq 'plan') 'update preserves migration'
            Assert-Sori ([IO.File]::Exists("$base\translator\b13368\item")) 'update preserves translator'
        } else {
            Assert-Sori (![IO.File]::Exists($journal)) 'Remove migration'
            Assert-Sori (![IO.Directory]::Exists("$base\models\custom")) 'Remove custom'
            Assert-Sori (![IO.Directory]::Exists("$base\translator")) 'Remove translator'
        }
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
    & {
        function Read-Host($Prompt) {
            if ($Prompt -ne 'CPU 모델도 같은 저장소에서 받을까요? (y/N)') {throw 'unexpected prompt'}
            'y'
        }
        function Invoke-SoriFetch($Device,$Stage) {
            [void][IO.Directory]::CreateDirectory("$Stage\int8")
            throw 'mock failure'
        }
        $stage=[IO.Directory]::CreateDirectory("$base\optional-test").FullName
        [IO.File]::WriteAllText("$stage\silero_vad.onnx",'vad')
        Copy-Item -LiteralPath "$base\source\gpu_int8" -Destination $stage -Recurse
        Add-SoriOptionalPack cpu $stage $true $true
        $warning=Add-SoriOptionalPack cuda $stage $true $false 3>&1
        Assert-Sori ("$warning" -like '*먼저 받은 모델*' -and [IO.Directory]::Exists("$stage\optional\int8")) 'warn on optional failure'
        $script:PublicFetch=$false
        Install-SoriModels $stage
        Assert-Sori ([IO.File]::Exists("$script:PendingModels\gpu_int8\encoder.onnx") -and ![IO.Directory]::Exists("$script:PendingModels\int8")) 'publish first pack only'
    }
    $script:PublicFetch=$true
    $failed=$false
    try {Install-SoriModels "$base\source"} catch {$failed=$true}
    Assert-Sori ($failed -and [IO.File]::ReadAllText("$base\models\int8\encoder.onnx") -eq 'old') 'rollback'
    [IO.File]::Delete("$base\models\gpu_int8")
    $script:PublicFetch=$false
    [void][IO.Directory]::CreateDirectory("$base\models\custom\m1")
    [IO.File]::WriteAllText("$base\models\custom\m1\item",'keep')
    Install-SoriModels "$base\source"
    Assert-Sori ([IO.File]::ReadAllText("$base\models\custom\m1\item") -eq 'keep') 'portable preserves custom'
    Assert-Sori ([IO.File]::ReadAllText("$base\models\int8\encoder.onnx") -eq 'old') 'portable preserves original'
    Assert-Sori ([IO.File]::Exists("$PendingModels\gpu_int8\SOURCE.txt")) 'source marker'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory("$base\source\int8","$base\int8.zip",[IO.Compression.CompressionLevel]::Optimal,$true)
    $script:PendingModels=$null
    Install-SoriModels "$base\int8.zip"
    Assert-Sori ([IO.File]::ReadAllText("$PendingModels\int8\encoder.onnx") -eq 'new') 'ZIP'
    [IO.File]::Delete("$base\source\int8\encoder.onnx")
    $failed=$false
    try {Install-SoriModels "$base\source\int8"} catch {$failed=$true}
    Assert-Sori ($failed -and [IO.File]::ReadAllText("$PendingModels\int8\encoder.onnx") -eq 'new') 'missing member'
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
    Assert-Sori ($iss.Contains('x64os or arm64') -and $iss.Contains("if IsArm64 then Src := 'arm64-'") -and $iss.Contains("if not IsArm64 then DevicePage.Add(LocalText('NVIDIA") -and $iss.Contains("if not IsArm64 and HasRust")) 'ARM64 native extraction and CPU-only selection'
    Assert-Sori ($iss.Contains("RetryIO('move',ExpandConstant") -and $iss.Contains("RetryIO('move',Temp,Work)") -and !$iss.Contains('if not Probed then ExtractNative')) 'retry temporary extraction'
    Assert-Sori ($iss.Contains('Result := Existing and ((PageID=DevicePage.ID)') -and $iss.Contains('인터넷 연결이 필요합니다.')) 'ARM CPU download notice'
    Assert-Sori ($iss.Contains('TestModels := ExistingModels;') -and $iss.Contains('if Existing then Models := TestModels;') -and $iss.Contains(' -Action Test -Models ')) 'self-test migrated model'
    # Inspect both gates and the order in which reuse gives way to a consented download.
    Assert-Sori ($iss.Contains("ReusingGPU := Mode='reuse';") -and $iss.Contains("if (Chosen='cuda') and not ReusingGPU then begin")) 'reuse must only reserve base space'
    Assert-Sori ($iss -match "(?s)Mode='reuse';\s+CheckSpace\(True\).*Fetch\('reuse'\).*Rc=13.*Fetch\('download'\).*CheckSpace\(False\)") 'recheck download and file copy'
    Assert-Sori ($iss.Contains('ConfirmUninstall=') -and !$iss.Contains("SuppressibleMsgBox('개인 모델")) 'single confirmation'
    Assert-Sori ($iss.Contains('if Rc=6 then Rc := 14;') -and $iss.Contains('14: Result :=') -and $iss.Contains('Result := Failure(Rc);') -and $iss.Contains("if (Result<>'') and Stopped then Restore(Relaunch);")) 'wrong result before file copy'
    foreach ($case in @(1260,15),@(4549,16),@(4550,15),@(4551,15),@(4559,15),@(4560,16),@(4579,16),@(4580,15),@(4583,15),@(4584,16),@(193,16),@(5,16)) {
        $inner=[ComponentModel.Win32Exception]::new([int]$case[0])
        Assert-Sori ((Get-SoriStartFailure ([InvalidOperationException]::new('outer',$inner))) -eq $case[1]) "start failure $($case[0])"
    }
    Assert-Sori ((Get-SoriStartFailure ([InvalidOperationException]::new('no code'))) -eq 16) 'start failure without a Windows code'
    # Run the production Test action with a file that Windows cannot start.
    $stage=[IO.Directory]::CreateDirectory("$base\start").FullName
    [void][IO.Directory]::CreateDirectory("$stage\runtime")
    [void][IO.Directory]::CreateDirectory("$stage\models\int8")
    foreach ($name in 'setup.ps1','paths.ps1') {[IO.File]::Copy("$PSScriptRoot\runtime\$name","$stage\runtime\$name")}
    [IO.File]::WriteAllText("$stage\models\int8\encoder.onnx",'x')
    [IO.File]::WriteAllText("$stage\soritype.exe",'not a program')
    & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$stage\runtime\setup.ps1" -InstallRoot $stage -Action Test -Models "$stage\models"
    Assert-Sori ($LASTEXITCODE -eq 16) "unstartable app: $LASTEXITCODE"
    Assert-Sori ($iss.Contains('ewWaitUntilTerminated,Rc,@OnOutput) then Rc := StartFailure(Rc);') -and $iss.Contains('(Rc<>15) and (Rc<>16) and not WizardSilent') -and
        $iss.Contains('if (Error=1260) or ((Error>=4550) and (Error<=4559)) or ((Error>=4580) and (Error<=4583)) then Result := 15')) 'explain a blocked app and do not offer the CPU model'
    'PASS missing Run key/value, Stop/Remove, ownership, link/Run arguments, GPU hard links, locked-file retry, directory/ZIP import and rollback'
} finally {
    Remove-SoriTree $env:TEMP $base
}

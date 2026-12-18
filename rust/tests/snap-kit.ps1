param([Parameter(Mandatory)][string]$Packages)
$ErrorActionPreference='Stop'
$w=(Resolve-Path "$PSScriptRoot\..\..\..\..").Path
. "$PSScriptRoot\..\temp.ps1"
. "$PSScriptRoot\..\target.ps1"
$root=[IO.Directory]::CreateDirectory("$env:TEMP\arm64-check").FullName
$kit=[IO.Directory]::CreateDirectory("$root\kit-$([guid]::NewGuid().ToString('N'))").FullName
$zip=@(Get-ChildItem -LiteralPath $Packages -Filter 'soritype-portable-*-arm64.zip')
if($zip.Count -ne 1){throw 'Provide one ARM64 portable'}
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::ExtractToDirectory($zip[0].FullName,$kit)
$probe="$env:CARGO_TARGET_DIR\aarch64-pc-windows-msvc\release\snapprobe.exe"
& "$PSScriptRoot\check-paths.ps1" -Exe $probe -Workspace $w
foreach ($file in @($probe,"$kit\soritype.exe") + @(Get-ChildItem "$kit\runtime\*.dll" | ForEach-Object {$_.FullName})) {
    $b=[IO.File]::ReadAllBytes($file)
    if ([BitConverter]::ToUInt16($b,[BitConverter]::ToInt32($b,60)+4) -ne 0xAA64) {throw "Expected ARM64: $file"}
}
Copy-Item -LiteralPath $probe -Destination "$kit\snapprobe.exe"
Copy-Item -LiteralPath "$PSScriptRoot\snap-run.ps1" -Destination "$kit\run.ps1"
@'
@echo off
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0run.ps1"
echo See results.txt
pause
'@ | Set-Content "$kit\run.cmd" -Encoding ASCII
$pcm=[IO.Directory]::CreateDirectory("$kit\samples").FullName
$src="$w\.cache\tmp\parity"
# SHA-256 of the 30 public FLEURS PCM files, independent of the local reference log.
$hashes=@(
    '5A7E4DEF47E63625FDA04A49DE69244F3E7D053F397B967DC2C3C28E96E466E4'
    '53B24F6ECCF16ABEF03E83DBFA60885E0DC10C0924181D79CF23BE141A98F77B'
    '42C8EF60DAE4C87D1EA615FF2B3A28D699FFE9C005BEC8BCE486232FD3F54FCF'
    '27B24FE144B8DEA868DA7C38C096EA671A553FE5B434246BF8CC449A960BE59B'
    '8296296B08AC41D4F4FF158639C4A41D323E3427465A7E3F490D28B1914C4540'
    '984212A6553CDFCEE232FACA59C5416563A8EF9EDDDF75E89C1D96AD9150149B'
    '2EE203DA9EAD90D2A65F0BB8E74A85A8A5E49832A0233299BE43B1D9D1AD0C95'
    'EE6111ED495811DB86E4B5CFA986AE85B3E0894FADC3F9BBE925B12B246CFE82'
    'D549CD5E017975AF0B4176359974A12E71975314AA322CA1233DDE03C4C1303B'
    '290564253AD09F4B5E5603F57A8274D08415148B8F4D14BE68BE93C559333DEE'
    'DB2DAD69ACBFD71925E313365797124F5FF6C88827683ACC03463B0F7ABE8913'
    'AECF81723EB9E90DA084A80BA8E3E0A31D9210AE1ABF4618A8D88AFCA07803A7'
    '2C5497419459625AB63AC4557795E56398AADC4CE5FFBD937559CAE14757FC11'
    '11D8844732DAE79F954E0F616D7B45C7226359BE350E6132D756B234BA722969'
    '211362FCC3B74F549697B14E18DE5AD681F4F3033F097AAE9468F784CFC7635E'
    'E97906E08790CC709085394BC7805B8C6E64C0EC34FFAD809C71A8D79602298B'
    '8D31D1D43C6DBB8A4CE884101AB1848DF01BB648DC89B2C773CBE4D8742FC9DE'
    '80120481C9C6795C4CAB0825380F580E9651AC7B8DBDD0C9EF2D5BE8CDC7E1A5'
    '1DFD37485B4CBA4652514C5A8384322CBC7C35C6C5A66EBFECAF09EBBFE01BCD'
    '4FC57805B456FC411B4BBCEDAFF06334C18F8836D2D659DCE84DCF0F662DA042'
    '86FCE75A0A887D9558A089762D4C5FBD86B4A7FF1B08963BD5241D8C300D2AEB'
    'D305EDFD21DAE9A87E6F365DE3355E1C787CEB5E915C7E5D7DFA7B9C04D9834A'
    '1981D4BB546792FD209281B0B1F7A368EDD35CFDE4A3AC867EB0217BA8C7ACD2'
    '89D210DCB01215E08356D7C966CC2FADDA9B93F8D9B958ACC3A81CEE57E57995'
    '13F3BBE9F5B15CB8C639360270577CC79BF502907421E441CABD3AA19B3ED4EC'
    'D87B5C7738C4B9589CD5E77B16D543B17D20CA3215CD8E07A9CA643C8D3CB12B'
    '91DA329AB7A82024F40F8A3705FD83AD8D946340F44B6AEC9147B41970329A60'
    '348D4F35CEB356941D5F6D9FD2BADD6EC70156FFE54675548A48D1BEC20C82D0'
    '1B5C4E2FFE2CAFE3F1113C7A85FFDB9C75636058F9BAA0B0C7C498D11DD673A0'
    '073D405F1730EBE011205ED92284C810C3DCB94A5D4C7F8014E7279E034CC1EA'
)
$rows=Get-Content "$src\cpu.jsonl" -Encoding UTF8 -First 30 | ForEach-Object {$_|ConvertFrom-Json}
if ($rows.Count -ne 30) {throw 'Missing FLEURS reference'}
$labels=$rows | ForEach-Object {$_.ref}
$sha=[Security.Cryptography.SHA256]::Create()
try {
    $digest=[BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes(($labels -join [char]10)))).Replace('-','')
    if ($digest -ne '40B392B6475A0D1E2AEC7C7F558574A6C0A44C1D3B80D718F1BC654390A9CE2B') {throw 'Public labels mismatch'}
} finally {$sha.Dispose()}
[IO.File]::WriteAllText("$pcm\labels.json",($labels|ConvertTo-Json))
foreach($i in 0..29){
    if($rows[$i].id -notlike 'fleurs_test_*' -or $rows[$i].sha -ne $hashes[$i]){throw "Public fixture mismatch: $i"}
    Copy-Item "$src\$i.pcm" $pcm
    if ((Get-FileHash -LiteralPath "$pcm\$i.pcm").Hash -ne $hashes[$i]){throw "PCM mismatch: $i"}
}
'Google and FLEURS contributors (Conneau et al., 2022). Korean test 0-29, mono 16 kHz float32 PCM and reference text, x64 model tokens. https://huggingface.co/datasets/google/fleurs CC BY 4.0 https://creativecommons.org/licenses/by/4.0/' | Set-Content "$pcm\LICENSE.txt" -Encoding ASCII
$modelRoot="$PSScriptRoot\..\..\models"
$manifest=Get-Content "$PSScriptRoot\..\src\update\manifest.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$members=@(($manifest.models | Where-Object {$_.file.id -eq 'int8'}).members)
if($members.Count -ne 6 -or [IO.File]::Exists("$modelRoot\int8\SOURCE.txt")){throw 'Expected public int8 model'}
foreach($member in $members){
    $file="$modelRoot\$($member.name)"
    if ((Get-Item -LiteralPath $file).Length -ne $member.size -or (Get-FileHash -LiteralPath $file).Hash -ne $member.sha){throw "Public int8 mismatch: $($member.name)"}
}
& "$env:CARGO_TARGET_DIR\release\snapprobe.exe" $pcm "$w\.cache\soritype-runtime\cpu" $modelRoot reference
if($LASTEXITCODE){throw 'x64 baseline'}
$out="$root\arm64-check.zip"
Add-Type -AssemblyName System.IO.Compression
$archive=[IO.Compression.ZipFile]::Open("$kit.zip",[IO.Compression.ZipArchiveMode]::Create)
try {
    foreach($item in Get-ChildItem -LiteralPath $kit -File -Recurse | Sort-Object FullName) {
        $relative=$item.FullName.Substring($kit.Length+1).Replace('\','/')
        $entry=$archive.CreateEntry($relative)
        $entry.LastWriteTime=[DateTimeOffset]::new(2025,1,1,0,0,0,[TimeSpan]::Zero)
        $reader=$item.OpenRead()
        try {
            $writer=$entry.Open()
            try {$reader.CopyTo($writer)} finally {$writer.Dispose()}
        } finally {$reader.Dispose()}
    }
} finally {$archive.Dispose()}
if ((Get-Item "$kit.zip").Length -gt 50MB) {throw 'Unexpected kit size'}
[IO.File]::Copy("$kit.zip",$out,$true)
Remove-Item -LiteralPath "$kit.zip"
Get-Item $out | Select-Object FullName,Length
Get-FileHash $out

# No real shell links, registry, process enumeration or app. Use only synthetic inputs.
$ErrorActionPreference='Stop'
$work=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..\..").ProviderPath
$env:TEMP=$env:TMP="$work\.cache\tmp"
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
foreach($original in $old,$new,$other,$null) {
    $fake=[pscustomobject]@{Run=$original;Link=$original;Working='keep';Icon='retain'}
    $snapshot=$fake.PSObject.Copy()
    if(Test-SoriRun $base $fake.Run){$fake.Run=$new;$fake.Link=$new}
    if($original -eq $old){Assert-Sori ($fake.Link -eq $new -and $fake.Icon -eq 'retain' -and $fake.Working -eq 'keep') 'switch'}
    else {Assert-Sori ($fake.Run -eq $original -and $fake.Link -eq $original) 'foreign or absent'}
    $fake=$snapshot
    Assert-Sori ($fake.Run -ceq $original -and $fake.Link -ceq $original) 'restore'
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
    'PASS ownership, simulated link/Run, directory/ZIP import and rollback'
} finally {
    Remove-SoriTree $env:TEMP $base
}

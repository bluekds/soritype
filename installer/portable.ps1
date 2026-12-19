function Remove-SoriPortableStages($Root) {
    foreach ($dir in Get-ChildItem -LiteralPath $Root -Directory -Force -Filter '.portable-*') {
        if ($dir.Name -notmatch '^\.portable-[0-9a-f]{32}$' -or
            ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) {continue}
        $path=$dir.FullName
        # Preserve interrupted replacements for manual recovery.
        if ([IO.Directory]::Exists("$path\old") -and ![IO.File]::Exists("$path\published")) {
            # Keep it when the files cannot be listed.
            $kept=$true
            try {$kept=[bool](Get-ChildItem -LiteralPath "$path\old" -File -Recurse -Force -ErrorAction Stop)} catch {}
            if ($kept) {
                Write-Warning "이전 파일 보관 위치: $path\old"
                continue
            }
        }
        try {Remove-SoriTree $Root $path} catch {Write-Warning "정리 실패: $path"}
    }
}

function Expand-SoriPortable($Stage,$Manifest,$Arch,$LocalZip) {
    $pin=$Manifest.$Arch
    if ($Manifest.version -cnotmatch '^\d+\.\d+\.\d+$' -or $Arch -notin 'x64','arm64' -or
        $pin.size -le 0 -or $pin.sha256 -cnotmatch '^[a-f0-9]{64}$') {throw 'portable.json 오류'}
    $zip="$Stage\portable.zip"
    if ($LocalZip) {
        [IO.File]::Copy((Resolve-Path -LiteralPath $LocalZip).ProviderPath,$zip)
    } else {
        $v=$Manifest.version
        $url="https://github.com/bluekds/soritype/releases/download/v$v/soritype-portable-$v-$Arch.zip"
        $client=[Net.WebClient]::new()
        try {$client.DownloadFile($url,$zip)} finally {$client.Dispose()}
    }
    if ((Get-Item -LiteralPath $zip).Length -ne $pin.size -or
        (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $pin.sha256) {throw 'portable ZIP 크기 또는 SHA-256 불일치'}
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Invoke-SoriIO {
        if ([IO.Directory]::Exists("$Stage\new")) {Remove-SoriTree $Stage "$Stage\new"}
        [IO.Compression.ZipFile]::ExtractToDirectory($zip,"$Stage\new")
    }
    foreach ($rel in 'soritype.exe','runtime\setup.ps1','runtime\paths.ps1','runtime\manifest.json') {
        if (![IO.File]::Exists("$Stage\new\$rel")) {throw "portable ZIP 파일 누락: $rel"}
    }
}
function Install-SoriPortable($Root,$Stage) {
    # Keep versioned GPU folders and any unowned files. Publish the executable last.
    $files=@(Get-ChildItem -LiteralPath "$Stage\new\runtime" -File -Recurse)
    $files+=Get-Item -LiteralPath "$Stage\new\soritype.exe"
    $placed=@()
    try {
        foreach ($file in $files) {
            $rel=$file.FullName.Substring("$Stage\new\".Length)
            $dest="$Root\$rel"
            [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($dest))
            if ([IO.File]::Exists($dest)) {
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName("$Stage\old\$rel"))
                Invoke-SoriIO { [IO.File]::Move($dest,"$Stage\old\$rel") }
            }
            $placed+=$rel
            Invoke-SoriIO { [IO.File]::Move($file.FullName,$dest) }
        }
    } catch {
        $failure=$_
        foreach ($rel in $placed) {
            try {
                Invoke-SoriIO { [IO.File]::Delete("$Root\$rel") }
                if ([IO.File]::Exists("$Stage\old\$rel")) {Invoke-SoriIO { [IO.File]::Move("$Stage\old\$rel","$Root\$rel") }}
            } catch {Write-Warning "복원 실패: $rel ($Stage\old)"}
        }
        throw $failure
    }
}

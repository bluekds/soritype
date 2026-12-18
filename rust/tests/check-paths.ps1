param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Workspace,[switch]$InstallTest)
$ErrorActionPreference = 'Stop'
$bytes = [IO.File]::ReadAllBytes($Exe)
$needles = [ordered]@{
    username=$env:USERNAME
    computer=$env:COMPUTERNAME
    workspace=$Workspace
    slashWorkspace=$Workspace.Replace('\','/')
    profile=$env:USERPROFILE
}
# Latin-1 keeps the byte offsets intact. UTF-16LE strings may start on either parity.
$latin = [Text.Encoding]::GetEncoding(28591)
$raw = $latin.GetString($bytes)
$isTest=$raw.Contains('SORITYPE_INSTALL_TEST_NO_READY')
if ($isTest -and !$InstallTest) {throw 'install-test build is not distributable'}
if ($InstallTest -and !$isTest) {throw 'Missing install-test marker'}
foreach ($marker in 'SORITYPE_BENCH','--fake-mic','clip.pcm') {
    if ($raw.Contains($marker) -or $raw.Contains($latin.GetString([Text.Encoding]::Unicode.GetBytes($marker)))) {
        throw 'Measurement build is not distributable'
    }
}
# A Windows login can be a substring of the public repository owner. Only exempt
# the exact immutable release prefixes and pinned HF repo, never a bare name or a path.
$public = $raw.Replace('https://api.github.com/repos/bluekds/soritype/releases?', '').Replace('https://github.com/bluekds/soritype/releases/', '').Replace('bluekds/cohere-transcribe-2.0-nano-onnx', '')
foreach ($key in $needles.Keys) {
    $haystack = if ($key -eq 'username') { $public } else { $raw }
    $s = $needles[$key]
    if (!$s) { throw "Missing value for $key" }
    foreach ($enc in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode) {
        foreach ($variant in $s,$s.ToLowerInvariant(),$s.ToUpperInvariant()) {
            $pattern = $latin.GetString($enc.GetBytes($variant))
            if ($haystack.IndexOf($pattern,[StringComparison]::OrdinalIgnoreCase) -ge 0) {
                throw "Private build identifier in binary: $key ($($enc.WebName))"
            }
        }
    }
}
if ($raw -match '(?is)RSDS.{20}(?:[A-Z]:[\\/]|\\\\)') { throw 'Absolute CodeView path' }
Write-Host 'PASS release binary path check (UTF-8, UTF-16LE)'

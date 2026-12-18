# Keep isolated builds under the workspace's temporary root.
$defaultTemp=[IO.Path]::GetFullPath("$PSScriptRoot\..\..\..\.cache\tmp")
$selectedTemp=$defaultTemp
if ($env:TEMP) {
    $requestedTemp=[IO.Path]::GetFullPath($env:TEMP).TrimEnd('\')
    if ($requestedTemp.StartsWith($defaultTemp+'\',[StringComparison]::OrdinalIgnoreCase)) {
        $selectedTemp=$requestedTemp
    }
}
$env:TEMP=$env:TMP=[IO.Directory]::CreateDirectory($selectedTemp).FullName

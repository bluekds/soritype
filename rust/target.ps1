if (!$env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR="$env:TEMP\soritype-target" }
$env:CARGO_TARGET_DIR=[IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)

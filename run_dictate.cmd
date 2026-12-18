@echo off
if not exist "%~dp0soritype.exe" (
  echo Run setup.cmd first.
  exit /b 1
)
start "" "%~dp0soritype.exe" %*

@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup.ps1" %*
set "SORI_EXIT=%errorlevel%"
pause
exit /b %SORI_EXIT%

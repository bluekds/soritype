@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0runtime\setup.ps1" %*
exit /b %errorlevel%

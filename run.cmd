@echo off
rem Run any script here with the installed Python, e.g.
rem   run.cmd transcribe.py lecture.mp4
rem   run.cmd live.py
rem   run.cmd dictate.py --verbose      (console, shows what was typed)
setlocal
call "%~dp0_python.cmd"
if not defined PYDIR (
  echo Run setup.cmd first.
  exit /b 1
)
set "S=%~1"
if exist "%~dp0%~1" set "S=%~dp0%~1"
shift
set "ARGS="
:loop
if "%~1"=="" goto run
set ARGS=%ARGS% %1
shift
goto loop
:run
"%PYDIR%\python.exe" "%S%" %ARGS%

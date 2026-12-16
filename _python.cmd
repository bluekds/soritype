@echo off
rem Shared by run_dictate.cmd / run.cmd: find the Python that setup.cmd put in .venv and set up its environment.
rem The base interpreter + PYTHONPATH is used instead of .venv\Scripts\python.exe: uv's launcher there hangs on
rem some PCs. Sets PYDIR (folder of python.exe / pythonw.exe).
set "PYDIR="
if not exist "%~dp0.venv\pyvenv.cfg" goto :eof
rem pyvenv.cfg is UTF-8: read it in code page 65001 so a folder name in Korean (or any language) survives.
for /f "tokens=2 delims=:." %%c in ('chcp') do set "_CP=%%c"
chcp 65001 >nul
for /f "usebackq tokens=1,* delims==" %%a in ("%~dp0.venv\pyvenv.cfg") do (
  if /i "%%a"=="home " set "PYDIR=%%b"
)
if defined _CP chcp %_CP: =% >nul
set "_CP="
if defined PYDIR set "PYDIR=%PYDIR:~1%"
set "PYTHONPATH=%~dp0.venv\Lib\site-packages"
set PYTHONNOUSERSITE=1
set PYTHONUTF8=1

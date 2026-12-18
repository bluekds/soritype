@echo off
rem Run a fine-tuning script with the packages from setup_train.cmd:  run.cmd prep_data.py [args]
rem check_model.py runs with the app's Python instead (onnxruntime on the GPU must not share a process with torch).
rem The base interpreter + PYTHONPATH is used, not .venv\Scripts\python.exe (uv's launcher hangs on some PCs).
setlocal
if "%~1"=="" (
  echo Usage: .\run.cmd prep_data.py  ^(see README.md for the steps^)
  exit /b 1
)
set "S=%~1"
if /i "%~nx1"=="check_model.py" goto app
if not exist "%~dp0.venv\pyvenv.cfg" (
  echo Run setup_train.cmd first.
  exit /b 1
)
set "PYDIR="
rem pyvenv.cfg is UTF-8: read it in code page 65001 so a folder name in Korean (or any language) survives.
for /f "tokens=2 delims=:." %%c in ('chcp') do set "_CP=%%c"
chcp 65001 >nul
for /f "usebackq tokens=1,* delims==" %%a in ("%~dp0.venv\pyvenv.cfg") do (
  if /i "%%a"=="home " set "PYDIR=%%b"
)
if defined _CP chcp %_CP: =% >nul
set "_CP="
if not defined PYDIR (
  echo finetune\.venv is broken: delete that folder and run setup_train.cmd again.
  exit /b 1
)
set "PYDIR=%PYDIR:~1%"
set "PYTHONPATH=%~dp0.venv\Lib\site-packages"
set PYTHONNOUSERSITE=1
set PYTHONUTF8=1
goto run
:app
call "%~dp0..\_python.cmd"
if not defined PYDIR (
  echo Run setup.cmd -PythonTools in the soritype folder first.
  exit /b 1
)
:run
if exist "%~dp0%~nx1" set "S=%~dp0%~nx1"
shift
set "ARGS="
:loop
if "%~1"=="" goto go
set ARGS=%ARGS% %1
shift
goto loop
:go
"%PYDIR%\python.exe" "%S%" %ARGS%

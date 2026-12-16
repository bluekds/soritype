@echo off
rem Start the dictation tray app (hold right Ctrl, speak, release). Options go to dictate.py, e.g. --type
call "%~dp0_python.cmd"
if not defined PYDIR (
  echo Run setup.cmd first.
  pause
  exit /b 1
)
start "" "%PYDIR%\pythonw.exe" "%~dp0dictate.py" %*

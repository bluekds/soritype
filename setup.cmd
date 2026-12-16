@echo off
rem soritype setup: Python + packages into this folder (.tools .python .venv .cache). Run again any time.
rem   setup.cmd                      install / update
rem   setup.cmd "D:\models"          use gpu_int8 / int8 (folders or zips) from that folder instead of downloading
rem   setup.cmd -ModelRepo user/repo -ModelRevision v2   replace the model with one from a Hugging Face repo
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup.ps1" %*
echo.
pause

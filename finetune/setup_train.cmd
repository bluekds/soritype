@echo off
rem Install the fine-tuning packages into finetune\.venv (PyTorch with CUDA, about 5 GB).
rem Run setup.cmd -PythonTools in the soritype folder first: this uses its uv and Python.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup_train.ps1" %*
echo.
pause

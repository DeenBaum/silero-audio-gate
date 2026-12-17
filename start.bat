@echo off
setlocal
cd /d "%~dp0"

rem Prefer the existing, tested environment (Python 3.10 with all packages).
if exist ".venv310\Scripts\python.exe" (
    ".venv310\Scripts\python.exe" vad_audio_gate.py
    if errorlevel 1 (
        echo.
        echo The program exited with an error.
        pause
    )
    exit /b 0
)

set "PY_CMD=py -3"
where py >nul 2>nul
if errorlevel 1 set "PY_CMD=python"

if not exist ".venv\Scripts\python.exe" (
    echo Creating virtual Python environment ...
    %PY_CMD% -m venv .venv
    if errorlevel 1 goto :error
    ".venv\Scripts\python.exe" -m pip install --disable-pip-version-check --upgrade pip
    ".venv\Scripts\python.exe" -m pip install --disable-pip-version-check -r requirements.txt
    if errorlevel 1 goto :error
)

".venv\Scripts\python.exe" vad_audio_gate.py
if errorlevel 1 (
    echo.
    echo The program exited with an error.
    pause
)
exit /b 0

:error
echo.
echo Installation failed. Is Python 3.10+ installed?
pause
exit /b 1

@echo off
setlocal
cd /d "%~dp0"

rem Use the existing project environment for building if it is available.
set "BUILD_VENV=.venv-build"
if exist ".venv310\Scripts\python.exe" set "BUILD_VENV=.venv310"

set "PY_CMD="
py -3.10 -c "import sys" >nul 2>nul && set "PY_CMD=py -3.10"
if not defined PY_CMD py -3 -c "import sys" >nul 2>nul && set "PY_CMD=py -3"
if not defined PY_CMD set "PY_CMD=python"

if not exist "%BUILD_VENV%\Scripts\python.exe" (
    echo Creating build environment in %BUILD_VENV% ...
    %PY_CMD% -m venv "%BUILD_VENV%"
    if errorlevel 1 goto :error
)

"%BUILD_VENV%\Scripts\python.exe" -m pip install --disable-pip-version-check -q -r requirements.txt pyinstaller
if errorlevel 1 goto :error

rem The model is not in the repository (.gitignore) - download it if needed.
if not exist "models\silero_vad.onnx" (
    echo Downloading Silero VAD model ...
    if not exist "models" mkdir "models"
    powershell -NoProfile -ExecutionPolicy Bypass -Command "Invoke-WebRequest -Uri 'https://raw.githubusercontent.com/snakers4/silero-vad/57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx' -OutFile 'models\silero_vad.onnx' -UseBasicParsing"
    if errorlevel 1 (
        echo Model download failed. Please place the file manually at models\silero_vad.onnx.
        goto :error
    )
)

"%BUILD_VENV%\Scripts\python.exe" -m PyInstaller --noconfirm --clean SileroVADAudioGate.spec
if errorlevel 1 goto :error

echo.
echo Done: dist\SileroVADAudioGate.exe
exit /b 0

:error
echo.
echo Build failed. Is Python 3.10+ installed?
pause
exit /b 1

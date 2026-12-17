# -*- mode: python ; coding: utf-8 -*-
"""PyInstaller-Spezifikation fuer SileroVADAudioGate.exe (One-File, ohne Konsole)."""

import os
import sys

_icon = 'assets/icon.ico' if sys.platform == 'win32' and os.path.isfile('assets/icon.ico') else None

a = Analysis(
    ['vad_audio_gate.py'],
    pathex=[],
    binaries=[],
    datas=[
        ('models/silero_vad.onnx', 'models'),
        ('assets/icon.ico', 'assets'),
        ('assets/icon.png', 'assets'),
    ],
    hiddenimports=[],
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    # Achtung: PIL darf hier nicht ausgeschlossen werden (Tray-Symbol braucht Pillow).
    excludes=['scipy', 'torch', 'matplotlib', 'pandas', 'IPython'],
    noarchive=False,
    optimize=0,
)

# PyInstaller sammelt die MSVC-Runtime-DLLs je nach PATH aus unterschiedlichen
# Quellen (z. B. einer alten msvcp140.dll aus einem JDK). Das fuehrt bei
# onnxruntime zu "DLL load failed" bzw. einem Access Violation. Deshalb die
# Runtime-DLLs entfernen und einheitlich die aktuellen aus System32 nehmen.
_RUNTIME_DLLS = (
    'msvcp140.dll',
    'msvcp140_1.dll',
    'vcruntime140.dll',
    'vcruntime140_1.dll',
    'concrt140.dll',
)
_runtime_lower = {name.lower() for name in _RUNTIME_DLLS}
a.binaries = TOC(
    [entry for entry in a.binaries if os.path.basename(entry[0]).lower() not in _runtime_lower]
)
_system32 = os.path.join(os.environ.get('SystemRoot', r'C:\Windows'), 'System32')
for _name in _RUNTIME_DLLS:
    _src = os.path.join(_system32, _name)
    if os.path.isfile(_src):
        a.binaries.append((_name, _src, 'BINARY'))

pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.datas,
    [],
    name='SileroVADAudioGate',
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=False,
    upx_exclude=[],
    runtime_tmpdir=None,
    console=False,
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
    icon=_icon,
)

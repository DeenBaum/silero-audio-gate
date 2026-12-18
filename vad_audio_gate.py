#!/usr/bin/env python3
# -*- coding: utf-8 -*-
# SPDX-License-Identifier: MIT
"""Silero VAD Audio-Gate.

The selected audio input (microphone, line-in, virtual cable) is captured
continuously. The input signal (unchanged; only resampled/channel-mapped if
necessary) is forwarded to the selected output only while Silero VAD detects
speech. During silence, the program writes digital silence (0.0) to the output.

The output is typically the playback side of a virtual audio cable (e.g.
VB-CABLE "CABLE Input"). Other programs can then use the recording side
("CABLE Output") as a microphone.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import queue
import shutil
import struct
import sys
import threading
import time
import urllib.request
from collections import deque
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

import numpy as np
import onnxruntime as ort
import sounddevice as sd
import soxr

try:
    import tkinter as tk
    from tkinter import messagebox, ttk
except ImportError as exc:  # pragma: no cover
    raise SystemExit(
        "tkinter is not available. Please install Python from python.org "
        "(including Tcl/Tk) or install tk."
    ) from exc


APP_NAME = "Silero VAD Audio-Gate"
APP_DIR = Path(__file__).resolve().parent


def _resource_dir() -> Path:
    """Folder containing bundled resources (the temporary package when frozen by PyInstaller)."""
    if getattr(sys, "frozen", False) and hasattr(sys, "_MEIPASS"):
        return Path(sys._MEIPASS)  # type: ignore[attr-defined]
    return APP_DIR


RESOURCE_DIR = _resource_dir()
BUNDLED_MODEL_PATH = RESOURCE_DIR / "models" / "silero_vad.onnx"
ICON_PNG_PATH = RESOURCE_DIR / "assets" / "icon.png"
ICON_ICO_PATH = RESOURCE_DIR / "assets" / "icon.ico"


def _ico_available_sizes(path: Path) -> List[int]:
    """Reads the image sizes contained in the ICO file (for DPI-aware selection)."""
    fallback = [16, 24, 32, 48, 64, 128, 256]
    try:
        data = path.read_bytes()
        if len(data) < 6:
            return fallback
        count = struct.unpack_from("<H", data, 4)[0]
        sizes: List[int] = []
        for i in range(count):
            off = 6 + i * 16
            if off + 16 > len(data):
                break
            width, height = data[off], data[off + 1]
            sizes.append(width or 256)
        return sorted(set(sizes)) or fallback
    except OSError:
        return fallback
if sys.platform == "win32":
    LOCAL_DATA_DIR = Path(os.environ.get("LOCALAPPDATA") or (Path.home() / "AppData" / "Local"))
else:
    LOCAL_DATA_DIR = Path(os.environ.get("XDG_DATA_HOME") or (Path.home() / ".local" / "share"))
_data_dir_override = os.environ.get("SILERO_VAD_AUDIO_GATE_DATA_DIR", "").strip()
if _data_dir_override:
    APP_DATA_DIR = Path(_data_dir_override).expanduser()
else:
    APP_DATA_DIR = LOCAL_DATA_DIR / "SileroVADAudioGate"
CONFIG_PATH = APP_DATA_DIR / "config.json"
DOWNLOAD_MODEL_PATH = APP_DATA_DIR / "models" / "silero_vad.onnx"

# Modell v6.3 (Silero VAD, MIT-Lizenz). Der Commit-Pin macht den Download
# reproduzierbar; die zweite URL ist ein Fallback auf den aktuellen Stand.
MODEL_URLS = (
    "https://raw.githubusercontent.com/snakers4/silero-vad/"
    "57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx",
    "https://raw.githubusercontent.com/snakers4/silero-vad/"
    "master/src/silero_vad/data/silero_vad.onnx",
)

VAD_SR = 16000
VAD_WINDOW = 512          # Samples bei 16 kHz = 32 ms
VAD_CONTEXT = 64          # Kontext-Samples, die das ONNX-Modell mitspeichert
VAD_FRAME_MS = 1000.0 * VAD_WINDOW / VAD_SR
BLOCK_MS = 10.0           # Groesse der Audio-Callback-Bloecke in Millisekunden
DEFAULT_THRESHOLD = 0.50
DEFAULT_PRE_ROLL_MS = 250
DEFAULT_HANGOVER_MS = 300
DEFAULT_NEG_OFFSET = 0.15

# Noise suppression models (DPDFNet, Ceva-IP, Apache-2.0).
# The models are not bundled with the program; they are downloaded on demand.
DPDFNET_MODEL_URL = "https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/{filename}"
DPDFNET_MODEL_DIR = APP_DATA_DIR / "models" / "dpdfnet"
DPDFNET_DEFAULT_MODEL = "dpdfnet2_48khz_hr"
DPDFNET_MODEL_ORDER = (
    "dpdfnet2_48khz_hr",
    "dpdfnet8_48khz_hr",
    "baseline",
    "dpdfnet2",
    "dpdfnet4",
    "dpdfnet8",
)
DPDFNET_MODELS: Dict[str, Dict[str, Any]] = {
    "dpdfnet2_48khz_hr": {
        "label": "DPDFNet-2 (48 kHz)",
        "file": "dpdfnet2_48khz_hr.onnx",
        "size": 10493337,
        "sha256": "7F0575A5CEC0BA4FFD8F8BD657E06D007E4CCDD955D76FAAB922B9D3291DC14B",
    },
    "dpdfnet8_48khz_hr": {
        "label": "DPDFNet-8 (48 kHz)",
        "file": "dpdfnet8_48khz_hr.onnx",
        "size": 14857107,
        "sha256": "7B3AFBB260A08FE9AF3D16E3BDA992971BE1E7E951D1DEE7C2D235F5C43F5631",
    },
    "baseline": {
        "label": "DPDFNet Baseline (16 kHz)",
        "file": "baseline.onnx",
        "size": 8722707,
        "sha256": "371D26182AFF0E1E0D31354E24C81F79CD57458F5A7DD003FC10A7EBF64255E0",
    },
    "dpdfnet2": {
        "label": "DPDFNet-2 (16 kHz)",
        "file": "dpdfnet2.onnx",
        "size": 10178747,
        "sha256": "4F0EE28935B4A32ABECC717D745416976565834D839601ACF43031094B4DC94C",
    },
    "dpdfnet4": {
        "label": "DPDFNet-4 (16 kHz)",
        "file": "dpdfnet4.onnx",
        "size": 11633337,
        "sha256": "42A386D3601922F474C4309927E1F471CCE422E9BD8E3FD3967BB943BAC36C01",
    },
    "dpdfnet8": {
        "label": "DPDFNet-8 (16 kHz)",
        "file": "dpdfnet8.onnx",
        "size": 14542517,
        "sha256": "899D4F23F3FF86EDBFFA8C537E4BCBDC49DA1B4E84E0EF390611E0604A3B26CB",
    },
}

# Gespeicherte Einstellungen (config.json im Benutzer-Datenordner).
DEFAULT_CONFIG: Dict[str, Any] = {
    "version": 1,
    "input_device": "",
    "output_device": "",
    "threshold": DEFAULT_THRESHOLD,
    "pre_roll_ms": DEFAULT_PRE_ROLL_MS,
    "hangover_ms": DEFAULT_HANGOVER_MS,
    "gate_disabled": False,
    "denoise_enabled": False,
    "denoise_model": DPDFNET_DEFAULT_MODEL,
}

AUTOSTART_WIN_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
AUTOSTART_WIN_NAME = "SileroVADAudioGate"
AUTOSTART_LINUX_FILE = Path.home() / ".config" / "autostart" / "silero-vad-audio-gate.desktop"


# ---------------------------------------------------------------------------
# Modell
# ---------------------------------------------------------------------------

def ensure_model(path: Optional[Path] = None) -> Path:
    """Finds the ONNX model or downloads it if necessary.

        Search order: explicitly given path, bundled model (PyInstaller),
        project folder, user folder. If none exists, the model is downloaded to
        %LOCALAPPDATA%\SileroVADAudioGate\models\ (where it is kept).

    """
    candidates: List[Path] = []
    if path is not None:
        candidates.append(Path(path))
    candidates.extend(
        [BUNDLED_MODEL_PATH, APP_DIR / "models" / "silero_vad.onnx", DOWNLOAD_MODEL_PATH]
    )
    for candidate in candidates:
        try:
            if candidate.is_file() and candidate.stat().st_size > 100_000:
                return candidate
        except OSError:
            continue

    target = DOWNLOAD_MODEL_PATH if getattr(sys, "frozen", False) else (
        APP_DIR / "models" / "silero_vad.onnx"
    )
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_suffix(".download")
    last_error: Optional[Exception] = None
    for url in MODEL_URLS:
        try:
            req = urllib.request.Request(url, headers={"User-Agent": f"{APP_NAME}/1.0"})
            with urllib.request.urlopen(req, timeout=60) as response, open(tmp, "wb") as fh:
                shutil.copyfileobj(response, fh)
            if tmp.stat().st_size < 100_000:
                raise RuntimeError("Downloaded file is too small.")
            tmp.replace(target)
            return target
        except Exception as exc:  # noqa: BLE001 - naechste URL versuchen
            last_error = exc
            try:
                tmp.unlink(missing_ok=True)
            except OSError:
                pass
    raise RuntimeError(
        "The Silero VAD model could not be found or downloaded.\n"
        f"Expected at: {target}\n"
        "Please download the file manually from\n"
        "https://github.com/snakers4/silero-vad/raw/master/src/silero_vad/data/silero_vad.onnx\n"
        f"and place it at models/silero_vad.onnx.\n\nLast error: {last_error}"
    )


class SileroVAD:
    """Streaming wrapper for the Silero VAD ONNX model (v5/v6, 8/16 kHz).

        State (state + 64 samples of context) is carried over between calls.
        Each call to probability() requires exactly 512 samples of mono audio
        at 16 kHz.

    """

    def __init__(self, model_path: Path):
        opts = ort.SessionOptions()
        opts.inter_op_num_threads = 1
        opts.intra_op_num_threads = 1
        opts.log_severity_level = 3
        self._session = ort.InferenceSession(
            str(model_path), sess_options=opts, providers=["CPUExecutionProvider"]
        )
        self.reset()

    def reset(self) -> None:
        self._state = np.zeros((2, 1, 128), dtype=np.float32)
        self._context = np.zeros((1, VAD_CONTEXT), dtype=np.float32)

    def probability(self, samples_512: np.ndarray) -> float:
        x = np.asarray(samples_512, dtype=np.float32).reshape(1, VAD_WINDOW)
        x = np.concatenate([self._context, x], axis=1)
        outputs = self._session.run(
            None,
            {
                "input": x,
                "state": self._state,
                "sr": np.array(VAD_SR, dtype=np.int64),
            },
        )
        out, state = outputs[0], outputs[1]
        self._state = np.asarray(state, dtype=np.float32)
        self._context = x[:, -VAD_CONTEXT:].copy()
        return float(np.asarray(out).reshape(-1)[0])


# ---------------------------------------------------------------------------
# Noise suppression (DPDFNet)
# ---------------------------------------------------------------------------

def dpdfnet_model_candidates(model_id: str) -> List[Path]:
    """Possible locations of a DPDFNet ONNX model (user data folder, project folder)."""
    info = DPDFNET_MODELS[model_id]
    return [DPDFNET_MODEL_DIR / info["file"], APP_DIR / "models" / "dpdfnet" / info["file"]]


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for block in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest().upper()


def ensure_dpdfnet_model(model_id: str, status_cb: Optional[Any] = None) -> Path:
    """Returns the path of a DPDFNet model, downloading it on demand.

    The model files (Apache-2.0, Ceva-IP/DPDFNet) are not part of the repository;
    they are stored in %LOCALAPPDATA%\\SileroVADAudioGate\\models\\dpdfnet\\.
    """
    if model_id not in DPDFNET_MODELS:
        raise ValueError(f"Unknown DPDFNet model: {model_id}")
    info = DPDFNET_MODELS[model_id]
    expected_size = int(info["size"])
    expected_hash = str(info["sha256"]).upper()
    for candidate in dpdfnet_model_candidates(model_id):
        try:
            if candidate.is_file() and candidate.stat().st_size == expected_size:
                return candidate
        except OSError:
            continue

    target = DPDFNET_MODEL_DIR / info["file"]
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_suffix(target.suffix + ".download")
    url = DPDFNET_MODEL_URL.format(filename=info["file"])
    if status_cb is not None:
        try:
            status_cb(f"Downloading noise suppression model {info['label']} ...")
        except Exception:
            pass
    last_error: Optional[Exception] = None
    for attempt in range(1, 4):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": f"{APP_NAME}/1.0"})
            with urllib.request.urlopen(req, timeout=180) as response, open(tmp, "wb") as fh:
                shutil.copyfileobj(response, fh)
            size = tmp.stat().st_size
            if size != expected_size:
                raise RuntimeError(f"Unexpected file size ({size} instead of {expected_size} bytes).")
            if _sha256_file(tmp) != expected_hash:
                raise RuntimeError("Checksum mismatch (SHA-256).")
            tmp.replace(target)
            return target
        except Exception as exc:  # noqa: BLE001 - retry a few times
            last_error = exc
            try:
                tmp.unlink(missing_ok=True)
            except OSError:
                pass
            if attempt < 3:
                time.sleep(1.5)
    raise RuntimeError(
        f"The noise suppression model {info['label']} could not be downloaded.\n"
        f"URL: {url}\nExpected file: {target}\n"
        "Please download the file manually and place it at that path.\n\n"
        f"Last error: {last_error}"
    )


def _vorbis_window(window_len: int) -> np.ndarray:
    half = window_len / 2.0
    indices = np.arange(window_len, dtype=np.float64)
    s = np.sin(0.5 * np.pi * (indices + 0.5) / half)
    return np.sin(0.5 * np.pi * s * s).astype(np.float32)


class DPDFNetDenoiser:
    """Streaming wrapper for DPDFNet speech enhancement ONNX models.

    The streaming STFT frontend (causal analysis/synthesis with a Vorbis window,
    50 % overlap) is adapted from the dpdfnet Python package 0.6.0
    (https://github.com/ceva-ip/DPDFNet, Apache-2.0; see third_party/dpdfnet/LICENSE).
    The ONNX model keeps its own state (RNN/conv caches, normalisation), which is
    carried over between calls. Input and output are mono float32 at the model's
    native sample rate (8/16/48 kHz, read from the ONNX metadata).
    """

    def __init__(self, model_path: Path):
        opts = ort.SessionOptions()
        opts.inter_op_num_threads = 1
        opts.intra_op_num_threads = 1
        opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
        opts.log_severity_level = 3
        self._session = ort.InferenceSession(
            str(model_path), sess_options=opts, providers=["CPUExecutionProvider"]
        )
        meta = self._session.get_modelmeta().custom_metadata_map
        try:
            self.sample_rate = int(meta["sample_rate"])
            self.win_len = int(meta["window_length"])
            self.hop = int(meta["hop_length"])
            state_size = int(meta["state_size"])
            erb_size = int(meta["erb_norm_state_size"])
            spec_size = int(meta["spec_norm_state_size"])
            erb_init = np.array(
                [float(x) for x in meta["erb_norm_init"].split(",")], dtype=np.float32
            )
            spec_init = np.array(
                [float(x) for x in meta["spec_norm_init"].split(",")], dtype=np.float32
            )
        except (KeyError, ValueError) as exc:
            raise RuntimeError(
                f"Unsupported DPDFNet ONNX model (missing metadata: {exc})"
            ) from exc
        if self.sample_rate <= 0 or self.win_len <= 0 or self.hop <= 0 or self.hop > self.win_len:
            raise RuntimeError("Invalid DPDFNet model metadata.")
        init_state = np.zeros(state_size, dtype=np.float32)
        init_state[:erb_size] = erb_init[:erb_size]
        init_state[erb_size : erb_size + spec_size] = spec_init[:spec_size]
        self._init_state = init_state
        self._window = _vorbis_window(self.win_len)
        inputs = self._session.get_inputs()
        outputs = self._session.get_outputs()
        if len(inputs) < 2 or len(outputs) < 2:
            raise RuntimeError("Unexpected DPDFNet ONNX signature (expected spec + state).")
        self._in_spec = inputs[0].name
        self._in_state = inputs[1].name
        self._out_spec = outputs[0].name
        self._out_state = outputs[1].name
        self.reset()

    def reset(self) -> None:
        self._state = self._init_state.copy()
        self._in_buf = np.zeros(0, dtype=np.float32)
        self._out_buf = np.zeros(self.win_len, dtype=np.float32)

    def process(self, chunk: np.ndarray) -> np.ndarray:
        """Processes mono float32 samples at the model rate; returns enhanced samples.

        The output can be shorter than the input (one model window is buffered;
        the algorithmic delay is roughly window + hop, i.e. about 40 ms).
        """
        chunk = np.asarray(chunk, dtype=np.float32).reshape(-1)
        if chunk.size == 0:
            return np.zeros(0, dtype=np.float32)
        if len(self._in_buf):
            self._in_buf = np.concatenate([self._in_buf, chunk])
        else:
            self._in_buf = chunk
        outputs: List[np.ndarray] = []
        while len(self._in_buf) >= self.win_len:
            windowed = self._in_buf[: self.win_len] * self._window
            spec = np.fft.rfft(windowed, n=self.win_len)
            spec_t = np.stack([spec.real, spec.imag], axis=-1).astype(np.float32)[
                None, None, :, :
            ]
            spec_e, state = self._session.run(
                [self._out_spec, self._out_state],
                {self._in_spec: spec_t, self._in_state: self._state},
            )
            self._state = np.ascontiguousarray(state, dtype=np.float32)
            ri = np.asarray(spec_e, dtype=np.float32)[0, 0]
            frame = np.fft.irfft(ri[:, 0] + 1j * ri[:, 1], n=self.win_len) * self._window
            self._out_buf += frame.astype(np.float32)
            outputs.append(self._out_buf[: self.hop].copy())
            remaining = self.win_len - self.hop
            self._out_buf[:remaining] = self._out_buf[self.hop :]
            self._out_buf[remaining:] = 0.0
            self._in_buf = self._in_buf[self.hop :]
        if not outputs:
            return np.zeros(0, dtype=np.float32)
        return np.concatenate(outputs).astype(np.float32)


# ---------------------------------------------------------------------------
# Einstellungen und Autostart
# ---------------------------------------------------------------------------

def _coerce_float(value: Any, default: float, low: float, high: float) -> float:
    try:
        number = float(value)
    except (TypeError, ValueError):
        return default
    if not math.isfinite(number):
        return default
    return max(low, min(high, number))


def _coerce_int(value: Any, default: int, low: int, high: int) -> int:
    try:
        number = int(round(float(value)))
    except (TypeError, ValueError):
        return default
    return max(low, min(high, number))


def load_config() -> Dict[str, Any]:
    """Loads the last saved settings (falls back to defaults on errors)."""
    config: Dict[str, Any] = dict(DEFAULT_CONFIG)
    try:
        raw = json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return config
    if not isinstance(raw, dict):
        return config
    config["threshold"] = _coerce_float(raw.get("threshold"), float(config["threshold"]), 0.01, 0.99)
    config["pre_roll_ms"] = _coerce_int(raw.get("pre_roll_ms"), int(config["pre_roll_ms"]), 0, 2000)
    config["hangover_ms"] = _coerce_int(raw.get("hangover_ms"), int(config["hangover_ms"]), 0, 2000)
    for key in ("input_device", "output_device"):
        value = raw.get(key)
        if isinstance(value, str):
            config[key] = value
    config["gate_disabled"] = bool(raw.get("gate_disabled", False))
    config["denoise_enabled"] = bool(raw.get("denoise_enabled", False))
    model = raw.get("denoise_model")
    if isinstance(model, str) and model in DPDFNET_MODELS:
        config["denoise_model"] = model
    return config


def save_config(config: Dict[str, Any]) -> None:
    """Atomically writes the settings to CONFIG_PATH (errors are ignored)."""
    try:
        CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        tmp = CONFIG_PATH.with_name(CONFIG_PATH.name + ".tmp")
        tmp.write_text(json.dumps(config, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        tmp.replace(CONFIG_PATH)
    except OSError:
        pass


def _windows_autostart_command() -> str:
    if getattr(sys, "frozen", False):
        return f'"{sys.executable}" --autostart'
    exe = Path(sys.executable)
    pyw = exe.with_name("pythonw.exe")
    if pyw.is_file():
        exe = pyw
    return f'"{exe}" "{Path(__file__).resolve()}" --autostart'


def _linux_autostart_command() -> str:
    def quote(arg: str) -> str:
        arg = (
            arg.replace("\\", "\\\\")
            .replace('"', '\\"')
            .replace("`", "\\`")
            .replace("$", "\\$")
            .replace("%", "%%")
        )
        return f'"{arg}"'

    if getattr(sys, "frozen", False):
        return f"{quote(sys.executable)} --autostart"
    return " ".join(
        quote(part) for part in (sys.executable, str(Path(__file__).resolve()), "--autostart")
    )


def autostart_command() -> str:
    """Command line executed on autostart (for diagnostics/tests)."""
    if sys.platform == "win32":
        return _windows_autostart_command()
    if sys.platform.startswith("linux"):
        return _linux_autostart_command()
    return ""


def is_autostart_enabled() -> bool:
    try:
        if sys.platform == "win32":
            import winreg

            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, AUTOSTART_WIN_KEY, 0, winreg.KEY_READ) as key:
                winreg.QueryValueEx(key, AUTOSTART_WIN_NAME)
            return True
        if sys.platform.startswith("linux"):
            return AUTOSTART_LINUX_FILE.is_file()
    except OSError:
        return False
    return False


def set_autostart_enabled(enabled: bool) -> Tuple[bool, str]:
    """Adds the program to autostart or removes it. Returns (ok, error_text)."""
    try:
        if sys.platform == "win32":
            import winreg

            with winreg.CreateKeyEx(
                winreg.HKEY_CURRENT_USER, AUTOSTART_WIN_KEY, 0, winreg.KEY_SET_VALUE
            ) as key:
                if enabled:
                    winreg.SetValueEx(
                        key, AUTOSTART_WIN_NAME, 0, winreg.REG_SZ, _windows_autostart_command()
                    )
                else:
                    try:
                        winreg.DeleteValue(key, AUTOSTART_WIN_NAME)
                    except FileNotFoundError:
                        pass
            return True, ""
        if sys.platform.startswith("linux"):
            try:
                if enabled:
                    AUTOSTART_LINUX_FILE.parent.mkdir(parents=True, exist_ok=True)
                    content = (
                        "[Desktop Entry]\n"
                        "Type=Application\n"
                        "Name=Silero VAD Audio-Gate\n"
                        "Comment=Audio gate with Silero VAD\n"
                        f"Exec={_linux_autostart_command()}\n"
                        "Terminal=false\n"
                        "X-GNOME-Autostart-enabled=true\n"
                    )
                    AUTOSTART_LINUX_FILE.write_text(content, encoding="utf-8")
                else:
                    try:
                        AUTOSTART_LINUX_FILE.unlink()
                    except FileNotFoundError:
                        pass
                return True, ""
            except OSError as exc:
                return False, str(exc)
        return False, "Autostart is not supported on this operating system."
    except Exception as exc:  # noqa: BLE001
        return False, f"{type(exc).__name__}: {exc}"


# ---------------------------------------------------------------------------
# Audiogeraete
# ---------------------------------------------------------------------------

def query_audio_devices() -> List[Dict[str, Any]]:
    """Lists audio devices, preferring WASAPI entries (no duplicates)."""
    hostapis = sd.query_hostapis()
    devices = sd.query_devices()

    wasapi = {i for i, h in enumerate(hostapis) if "wasapi" in str(h["name"]).lower()}

    def collect(only_wasapi: bool) -> List[Dict[str, Any]]:
        entries: List[Dict[str, Any]] = []
        for idx, d in enumerate(devices):
            if only_wasapi and d["hostapi"] not in wasapi:
                continue
            entries.append(
                {
                    "index": idx,
                    "name": str(d["name"]).strip(),
                    "hostapi": str(hostapis[d["hostapi"]]["name"]),
                    "max_input": int(d["max_input_channels"]),
                    "max_output": int(d["max_output_channels"]),
                    "default_sr": int(round(float(d["default_samplerate"]))),
                    "wasapi": d["hostapi"] in wasapi,
                }
            )
        return entries

    entries = collect(True) if wasapi else []
    has_in = any(e["max_input"] > 0 for e in entries)
    has_out = any(e["max_output"] > 0 for e in entries)
    if not entries or not has_in or not has_out:
        entries = collect(False)
    return entries


def _rate_supported(device_index: int, channels: int, kind: str, rate: int) -> bool:
    try:
        if kind == "input":
            sd.check_input_settings(
                device=device_index, channels=channels, dtype="float32", samplerate=rate
            )
        else:
            sd.check_output_settings(
                device=device_index, channels=channels, dtype="float32", samplerate=rate
            )
        return True
    except Exception:
        return False


def choose_sample_rate(
    device_index: int, channels: int, kind: str, default_sr: int
) -> int:
    """Chooses a sample rate supported by the device (default rate preferred)."""
    candidates: List[int] = []
    for sr in (default_sr, 48000, 44100, 32000, 16000, 96000):
        sr = int(round(sr))
        if sr > 0 and sr not in candidates:
            candidates.append(sr)
    for sr in candidates:
        if _rate_supported(device_index, channels, kind, sr):
            return sr
    direction = "input" if kind == "input" else "output"
    raise RuntimeError(
        f"No supported sample rate was found for the {direction} (device {device_index}) "
        f"(tested: {', '.join(map(str, candidates))} Hz).\n"
        "Please assign a supported format to the device in the Windows sound "
        "settings or check the device."
    )


# ---------------------------------------------------------------------------
# Audio-Gate (Streaming-Engine)
# ---------------------------------------------------------------------------

class AudioGate:
    """Real-time gate: input -> (optional DPDFNet denoiser) -> (Silero VAD) -> output.

        The signal path is split into small blocks (10 ms):

        * The input callback copies the blocks into a queue.
        * A worker thread optionally runs the DPDFNet noise suppression on the
          mono signal (before the VAD, at the model's native sample rate) and
          resamples the result back to the input rate.
        * The VAD (resampled to 16 kHz mono) decides with hysteresis + hangover
          whether speech is active. Noise suppression stays active independently
          of the gate (also in bypass mode).
        * When speech is active, blocks are forwarded to the output. When the gate
          opens, only as much pre-roll buffer is output as has elapsed since the
          first weak speech hint (candidate threshold), limited by the configured
          pre-roll. This preserves the word onset without permanently delaying the
          audio by the full pre-roll.
        * Otherwise nothing is placed in the output queue; the output callback then
          writes zeros.
        * set_gate_enabled(False) disables the gate: every input block is then
          passed through without VAD checking (bypass).

        Variables prefixed with an underscore are only written from their own
        thread (callback/worker thread); simple reads from the GUI are wrapped by
        get_status().

    """

    def __init__(
        self,
        model_path: Path,
        input_device: int,
        output_device: int,
        in_ch: int,
        out_ch: int,
        sr_in: int,
        sr_out: int,
        threshold: float = DEFAULT_THRESHOLD,
        pre_roll_ms: int = DEFAULT_PRE_ROLL_MS,
        hangover_ms: int = DEFAULT_HANGOVER_MS,
        gate_enabled: bool = True,
        denoise_model_path: Optional[Path] = None,
        denoise_model_name: Optional[str] = None,
        neg_threshold: Optional[float] = None,
        out_queue_blocks: int = 300,
        in_queue_blocks: int = 100,
    ) -> None:
        self.input_device = int(input_device)
        self.output_device = int(output_device)
        self.in_ch = max(1, int(in_ch))
        self.out_ch = max(1, int(out_ch))
        self.sr_in = int(sr_in)
        self.sr_out = int(sr_out)

        self.threshold = float(min(0.99, max(0.01, threshold)))
        if neg_threshold is None:
            neg_threshold = max(0.01, self.threshold - DEFAULT_NEG_OFFSET)
        self.neg_threshold = float(min(self.threshold, max(0.0, neg_threshold)))
        self.pre_roll_ms = max(0, int(pre_roll_ms))
        self.hangover_ms = max(0, int(hangover_ms))
        # Schwelle fuer einen ersten, schwachen Sprachhinweis. Sie bestimmt, wie
        # weit beim Oeffnen des Gates zurueckgespult wird (adaptiver Vorlauf).
        self.candidate_threshold = float(min(self.threshold, max(0.08, self.threshold * 0.4)))
        # True = VAD-Gate aktiv; False = Bypass (Eingang wird immer durchgeleitet).
        self._gate_enabled = bool(gate_enabled)

        self.in_blocksize = max(1, int(round(self.sr_in * BLOCK_MS / 1000.0)))
        self.out_blocksize = max(1, int(round(self.sr_out * BLOCK_MS / 1000.0)))
        self._max_out_blocks = max(4, int(out_queue_blocks))
        self._max_in_blocks = max(4, int(in_queue_blocks))

        self.vad = SileroVAD(model_path)
        self.denoise_model_name = denoise_model_name
        self.denoiser: Optional[DPDFNetDenoiser] = None
        if denoise_model_path is not None:
            self.denoiser = DPDFNetDenoiser(Path(denoise_model_path))

        self._lock = threading.Lock()
        self._error: Optional[str] = None
        self._running = False
        self._in_stream: Optional[sd.InputStream] = None
        self._out_stream: Optional[sd.OutputStream] = None
        self._worker_thread: Optional[threading.Thread] = None

        # Laufzeit-/Lesevariablen
        self._prob = 0.0
        self._rms = 0.0
        self._speech_active = False
        self._gate_open = False
        self._silence_ms = 0.0
        self._in_dropped = 0
        self._in_overflows = 0
        self._out_status = 0

        self._prepare_runtime()

    # -- Zustand ----------------------------------------------------------

    def _prepare_runtime(self) -> None:
        """Resets buffers, resamplers and counters for a (new) run."""
        self._in_q: "queue.Queue[np.ndarray]" = queue.Queue(maxsize=self._max_in_blocks)
        self._out_q: "queue.Queue[np.ndarray]" = queue.Queue(maxsize=self._max_out_blocks)
        self._out_leftover: Optional[np.ndarray] = None

        self.vad.reset()
        self._vad_resampler: Optional[soxr.ResampleStream] = None
        if self.sr_in != VAD_SR:
            self._vad_resampler = soxr.ResampleStream(
                self.sr_in, VAD_SR, 1, dtype="float32", quality="HQ"
            )
        self._vad_buf = np.zeros(0, dtype=np.float32)

        # Optional noise suppression (before the VAD): resampling between the
        # input sample rate and the model's native sample rate.
        self._den_in_resampler: Optional[soxr.ResampleStream] = None
        self._den_out_resampler: Optional[soxr.ResampleStream] = None
        self._den_out_buf = np.zeros(0, dtype=np.float32)
        if self.denoiser is not None:
            self.denoiser.reset()
            if self.sr_in != self.denoiser.sample_rate:
                self._den_in_resampler = soxr.ResampleStream(
                    self.sr_in, self.denoiser.sample_rate, 1, dtype="float32", quality="HQ"
                )
                self._den_out_resampler = soxr.ResampleStream(
                    self.denoiser.sample_rate, self.sr_in, 1, dtype="float32", quality="HQ"
                )

        self._out_resampler: Optional[soxr.ResampleStream] = None
        if self.sr_in != self.sr_out:
            self._out_resampler = soxr.ResampleStream(
                self.sr_in, self.sr_out, self.out_ch, dtype="float32", quality="HQ"
            )
        self._out_accum = np.zeros((0, self.out_ch), dtype=np.float32)

        pre_roll_blocks = int(round(self.pre_roll_ms / BLOCK_MS))
        self._history: "deque[np.ndarray]" = deque(maxlen=pre_roll_blocks)

        with self._lock:
            self._error = None
        self._prob = 0.0
        self._rms = 0.0
        self._speech_active = False
        self._gate_open = False
        self._silence_ms = 0.0
        self._candidate_frames = 0
        self._pending_flush_blocks = 0
        self._last_flush_blocks = 0
        self._in_dropped = 0
        self._in_overflows = 0
        self._out_status = 0

    def _set_error(self, message: str) -> None:
        with self._lock:
            if self._error is None:
                self._error = message

    def set_gate_enabled(self, enabled: bool) -> None:
        """Switches the VAD gate on (True) or off (False) while running.

                When False, the input is continuously forwarded to the output without
                VAD checking (bypass). VAD calculations continue for the display.

        """
        with self._lock:
            self._gate_enabled = bool(enabled)

    # -- Streams / Threads -------------------------------------------------

    def start(self) -> None:
        if self._running:
            return
        self._prepare_runtime()
        self._running = True
        self._worker_thread = threading.Thread(
            target=self._worker, name="silero-vad-worker", daemon=True
        )
        try:
            self._out_stream = sd.OutputStream(
                device=self.output_device,
                channels=self.out_ch,
                samplerate=self.sr_out,
                dtype="float32",
                blocksize=self.out_blocksize,
                latency="low",
                callback=self._out_callback,
            )
            self._in_stream = sd.InputStream(
                device=self.input_device,
                channels=self.in_ch,
                samplerate=self.sr_in,
                dtype="float32",
                blocksize=self.in_blocksize,
                latency="low",
                callback=self._in_callback,
            )
            self._worker_thread.start()
            self._out_stream.start()
            self._in_stream.start()
        except Exception:
            self._running = False
            self._close_streams()
            self._signal_worker_stop()
            raise

    def stop(self) -> None:
        self._running = False
        self._close_streams()
        self._signal_worker_stop()
        self._out_leftover = None

    def _close_streams(self) -> None:
        for attr in ("_in_stream", "_out_stream"):
            stream = getattr(self, attr, None)
            if stream is None:
                continue
            try:
                stream.stop()
            except Exception:
                pass
            try:
                stream.close()
            except Exception:
                pass
            setattr(self, attr, None)

    def _signal_worker_stop(self) -> None:
        thread = self._worker_thread
        if thread is None:
            return
        sentinel_sent = False
        try:
            self._in_q.put_nowait(None)  # type: ignore[arg-type]
            sentinel_sent = True
        except queue.Full:
            try:
                self._in_q.get_nowait()
            except queue.Empty:
                pass
            try:
                self._in_q.put_nowait(None)  # type: ignore[arg-type]
                sentinel_sent = True
            except queue.Full:
                pass
        if sentinel_sent and thread.is_alive():
            thread.join(timeout=2.0)
        self._worker_thread = None
        # Restliche Bloecke verwerfen (die Streams sind bereits gestoppt).
        for q in (self._in_q, self._out_q):
            while True:
                try:
                    q.get_nowait()
                except queue.Empty:
                    break

    # -- Callbacks ---------------------------------------------------------

    def _in_callback(self, indata, frames, time_info, status) -> None:  # noqa: ANN001
        if status:
            self._in_overflows += 1
        try:
            self._in_q.put_nowait(indata.copy())
        except queue.Full:
            self._in_dropped += 1

    def _out_callback(self, outdata, frames, time_info, status) -> None:  # noqa: ANN001
        if status:
            self._out_status += 1
        outdata.fill(0.0)
        pos = 0
        while pos < frames:
            if self._out_leftover is None:
                try:
                    self._out_leftover = self._out_q.get_nowait()
                except queue.Empty:
                    break
            n = min(len(self._out_leftover), frames - pos)
            outdata[pos : pos + n] = self._out_leftover[:n]
            pos += n
            if n == len(self._out_leftover):
                self._out_leftover = None
            else:
                self._out_leftover = self._out_leftover[n:]

    def _worker(self) -> None:
        while True:
            block = self._in_q.get()
            if block is None:
                break
            try:
                self._handle_input_block(block)
            except Exception as exc:  # noqa: BLE001
                self._set_error(f"Error in audio processing: {exc}")
                break

    # -- Verarbeitung ------------------------------------------------------

    def _map_channels(self, block: np.ndarray) -> np.ndarray:
        """Adapts the input channel count to the output (without changing the level)."""
        if self.in_ch == self.out_ch:
            return block
        if self.in_ch == 1:
            return np.repeat(block, self.out_ch, axis=1)
        if self.out_ch == 1:
            return block.mean(axis=1, keepdims=True, dtype=np.float32)
        if self.in_ch > self.out_ch:
            return block[:, : self.out_ch]
        reps = int(math.ceil(self.out_ch / self.in_ch))
        return np.tile(block, (1, reps))[:, : self.out_ch]

    def _update_speech_state(self, prob: float) -> None:
        self._prob = prob
        if not self._speech_active:
            if prob >= self.threshold:
                # Trigger-Frame + bisherige Kandidaten-Frames + ein Frame Reserve
                # fuer die Modell-/Blocklaufzeit; gedeckelt durch den Vorlauf.
                total_frames = self._candidate_frames + 1
                needed_ms = (total_frames + 1) * VAD_FRAME_MS + BLOCK_MS
                self._pending_flush_blocks = int(math.ceil(needed_ms / BLOCK_MS))
                self._candidate_frames = 0
                self._speech_active = True
                self._silence_ms = 0.0
            elif prob >= self.candidate_threshold:
                self._candidate_frames += 1
            else:
                self._candidate_frames = 0
        else:
            if prob < self.neg_threshold:
                self._silence_ms += VAD_FRAME_MS
                if self._silence_ms >= self.hangover_ms:
                    self._speech_active = False
                    self._silence_ms = 0.0
                    self._candidate_frames = 0
            else:
                self._silence_ms = 0.0

    def _put_out(self, block: np.ndarray) -> None:
        try:
            self._out_q.put_nowait(block)
        except queue.Full:
            # Ausgang kam nicht hinterher: aeltesten Block verwerfen, aktuellen behalten.
            try:
                self._out_q.get_nowait()
            except queue.Empty:
                pass
            try:
                self._out_q.put_nowait(block)
            except queue.Full:
                pass

    def _push_gated(self, block: np.ndarray) -> None:
        """Forwards an input block (in output channel count) to the output."""
        x = np.ascontiguousarray(block, dtype=np.float32)
        if self._out_resampler is not None:
            x = self._out_resampler.resample_chunk(x, last=False)
            if x.ndim == 1:
                x = x[:, None]
        if len(x) == 0:
            return
        if len(self._out_accum):
            self._out_accum = np.concatenate([self._out_accum, x], axis=0)
        else:
            self._out_accum = x
        while len(self._out_accum) >= self.out_blocksize:
            chunk = np.ascontiguousarray(self._out_accum[: self.out_blocksize], dtype=np.float32)
            self._out_accum = self._out_accum[self.out_blocksize :]
            self._put_out(chunk)

    def _handle_input_block(self, block: np.ndarray) -> None:
        """Processes one 10 ms input block (can also be used individually for tests)."""
        block = np.asarray(block, dtype=np.float32)
        if block.ndim == 1:
            block = block[:, None]
        if block.shape[1] != self.in_ch:
            raise ValueError(
                f"Channel count mismatch: expected {self.in_ch}, got {block.shape[1]}"
            )

        mono = block.mean(axis=1, dtype=np.float32)
        if mono.size:
            self._rms = float(np.sqrt(np.mean(np.square(mono), dtype=np.float64)))
        else:
            self._rms = 0.0

        if self.denoiser is not None:
            self._handle_denoised_input(mono)
        else:
            self._process_gate_block(self._map_channels(block), mono)

    def _handle_denoised_input(self, mono: np.ndarray) -> None:
        """Runs DPDFNet on the mono input and feeds denoised 10 ms blocks to the gate."""
        x = mono
        if self._den_in_resampler is not None:
            x = self._den_in_resampler.resample_chunk(mono, last=False)
            if x.ndim > 1:
                x = x[:, 0]
        y = self.denoiser.process(x)  # type: ignore[union-attr]
        if len(y):
            y = np.asarray(y, dtype=np.float32)
            if self._den_out_resampler is not None:
                y = self._den_out_resampler.resample_chunk(y, last=False)
                if y.ndim > 1:
                    y = y[:, 0]
            if len(y):
                if len(self._den_out_buf):
                    self._den_out_buf = np.concatenate([self._den_out_buf, y])
                else:
                    self._den_out_buf = np.array(y, dtype=np.float32, copy=True)
        while len(self._den_out_buf) >= self.in_blocksize:
            denoised = np.ascontiguousarray(
                self._den_out_buf[: self.in_blocksize], dtype=np.float32
            )
            self._den_out_buf = self._den_out_buf[self.in_blocksize :]
            out_block = np.repeat(denoised[:, None], self.out_ch, axis=1)
            self._process_gate_block(out_block, denoised)

    def _process_gate_block(self, out_block: np.ndarray, vad_mono: np.ndarray) -> None:
        """Runs the VAD on *vad_mono* and forwards *out_block* (output channels) to the gate logic."""
        # 1) VAD-Teil auf 16 kHz Mono herunterrechnen und in 512er-Fenstern auswerten.
        vad_samples = vad_mono
        if self._vad_resampler is not None:
            vad_samples = self._vad_resampler.resample_chunk(vad_mono, last=False)
            if vad_samples.ndim > 1:
                vad_samples = vad_samples[:, 0]
        if len(vad_samples):
            vad_samples = np.asarray(vad_samples, dtype=np.float32)
            if len(self._vad_buf):
                self._vad_buf = np.concatenate([self._vad_buf, vad_samples])
            else:
                self._vad_buf = vad_samples
            while len(self._vad_buf) >= VAD_WINDOW:
                frame = np.ascontiguousarray(self._vad_buf[:VAD_WINDOW], dtype=np.float32)
                self._vad_buf = self._vad_buf[VAD_WINDOW:]
                self._update_speech_state(self.vad.probability(frame))

        # 2) Gate: weitergeben, sobald Sprache aktiv ist; sonst Vorlauf-Historie fuellen.
        if not self._gate_enabled:
            # Gate deaktiviert: Bypass, Eingang immer durchleiten (ohne Vorlauf/Nachlauf).
            self._gate_open = True
            self._history.clear()
            self._push_gated(out_block)
        elif self._speech_active:
            if not self._gate_open:
                self._gate_open = True
                # Adaptiver Vorlauf: nur die letzten Bloecke bis zum ersten
                # schwachen Sprachhinweis ausgeben (maximal pre_roll_ms).
                flush_count = 0
                if self._history:
                    blocks = list(self._history)
                    flush_count = min(len(blocks), max(0, self._pending_flush_blocks))
                    if flush_count > 0:
                        for old_block in blocks[-flush_count:]:
                            self._push_gated(old_block)
                self._last_flush_blocks = flush_count
                self._history.clear()
                self._pending_flush_blocks = 0
            self._push_gated(out_block)
        else:
            if self._gate_open:
                self._gate_open = False
                self._history.clear()
            if self._history.maxlen:
                self._history.append(out_block)

    # -- Status ------------------------------------------------------------

    def get_status(self) -> Dict[str, Any]:
        with self._lock:
            error = self._error
            gate_enabled = self._gate_enabled
        in_stream = self._in_stream
        out_stream = self._out_stream
        streams_ok = bool(
            in_stream is not None
            and out_stream is not None
            and in_stream.active
            and out_stream.active
        )
        return {
            "running": self._running,
            "streams_ok": streams_ok,
            "error": error,
            "prob": float(self._prob),
            "speech_active": bool(self._speech_active),
            "gate_open": bool(self._gate_open),
            "gate_enabled": bool(gate_enabled),
            "last_flush_blocks": int(self._last_flush_blocks),
            "rms": float(self._rms),
            "in_dropped": int(self._in_dropped),
            "in_overflows": int(self._in_overflows),
            "out_status": int(self._out_status),
        }


# ---------------------------------------------------------------------------
# GUI
# ---------------------------------------------------------------------------

class AudioGateApp:
    PREFERRED_OUTPUTS = (
        "cable input",
        "unitra speaker",
        "virtual cable",
        "virtual audio cable",
        "voicemeeter input",
        "voicemeeter aux input",
        "voicemeeter vaio3 input",
        "voiceemeter input",
        "vac",
    )

    def __init__(self, root: tk.Tk, autostart: bool = False) -> None:
        self.root = root
        self.root.title(APP_NAME)
        self.root.minsize(900, 540)

        self.config = load_config()
        self.autostart_mode = bool(autostart)
        self._autostart_attempts = 0
        self.gate: Optional[AudioGate] = None
        # Beim Autostart wird das Gate immer aktiviert (also nie Bypass).
        self.gate_disabled = bool(self.config.get("gate_disabled", False)) and not self.autostart_mode
        self.inputs: List[Dict[str, Any]] = []
        self.outputs: List[Dict[str, Any]] = []
        self.setting_widgets: List[ttk.Spinbox] = []
        self.model_path: Optional[Path] = None
        self._level_smooth = 0.0

        self._closing = False
        self._icon_photo = None
        self._win_icon_handles: List[int] = []
        self._win_icon_sizes: Optional[Tuple[int, int]] = None
        self.tray_icon = None
        self._tray_thread: Optional[threading.Thread] = None
        self._tray_commands: "queue.Queue[str]" = queue.Queue()
        self._poll_after_id: Optional[str] = None
        self._autostart_after_id: Optional[str] = None
        self._topmost_after_id: Optional[str] = None

        self._build_ui()
        self._set_window_icon()
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)
        self.root.bind("<Unmap>", self._on_unmap, add="+")
        if self.autostart_mode:
            # Beim Autostart nicht kurz das Fenster aufblitzen lassen.
            self.root.withdraw()
        self._init_model()
        self._reload_devices(initial=True)
        self._start_tray()
        if self.autostart_mode:
            if self.tray_icon is None:
                # Kein Tray verfuegbar: Fenster sichtbar lassen, damit die App
                # erreichbar bleibt.
                self._show_window()
            self.root.after(100, self._auto_start_gate)
        self._poll()

    # -- Einstellungen speichern / Autostart ------------------------------

    def _current_config(self) -> Dict[str, Any]:
        def parse_float(text: str, default: float) -> float:
            try:
                return _coerce_float(text.strip().replace(",", "."), default, 0.01, 0.99)
            except AttributeError:
                return default

        def parse_int(text: str, default: int) -> int:
            try:
                return _coerce_int(text.strip().replace(",", "."), default, 0, 2000)
            except AttributeError:
                return default

        in_idx = self.in_combo.current()
        out_idx = self.out_combo.current()
        input_name = ""
        output_name = ""
        if 0 <= in_idx < len(self.inputs):
            input_name = str(self.inputs[in_idx]["name"])
        if 0 <= out_idx < len(self.outputs):
            output_name = str(self.outputs[out_idx]["name"])
        return {
            "version": 1,
            "input_device": input_name,
            "output_device": output_name,
            "threshold": parse_float(self.threshold_var.get(), float(DEFAULT_THRESHOLD)),
            "pre_roll_ms": parse_int(self.pre_roll_var.get(), DEFAULT_PRE_ROLL_MS),
            "hangover_ms": parse_int(self.hangover_var.get(), DEFAULT_HANGOVER_MS),
            "gate_disabled": bool(self.gate_disabled),
            "denoise_enabled": bool(self.denoise_var.get()),
            "denoise_model": self._selected_denoise_model(),
        }

    def _selected_denoise_model(self) -> str:
        idx = self.denoise_model_combo.current()
        if 0 <= idx < len(DPDFNET_MODEL_ORDER):
            return DPDFNET_MODEL_ORDER[idx]
        return DPDFNET_DEFAULT_MODEL

    def _on_denoise_changed(self, *_args: Any) -> None:
        self._save_config()
        if self._closing or self.gate is not None:
            return
        if self.denoise_var.get():
            model_id = self._selected_denoise_model()
            self.status_var.set(
                f"Noise suppression enabled: {DPDFNET_MODELS[model_id]['label']} "
                "(the model is downloaded automatically on first start if needed)."
            )
        else:
            self.status_var.set("Noise suppression disabled.")

    def _save_config(self) -> None:
        if self._closing:
            return
        try:
            save_config(self._current_config())
        except Exception:
            pass

    def _on_setting_changed(self, *_args: Any) -> None:
        self._save_config()

    def _on_device_changed(self, *_args: Any) -> None:
        self._update_output_hint()
        self._save_config()

    def _on_autostart_toggled(self) -> None:
        wanted = bool(self.autostart_var.get())
        ok, error = set_autostart_enabled(wanted)
        if not ok:
            self.autostart_var.set(is_autostart_enabled())
            messagebox.showerror(
                "Autostart", f"Autostart could not be changed:\n{error}"
            )
            return
        if wanted:
            self.status_var.set(
                "Autostart enabled: on next login the program starts in the "
                "notification area and activates the gate automatically."
            )
        else:
            self.status_var.set("Autostart disabled.")

    def _auto_start_gate(self) -> None:
        """Starts the gate automatically (autostart mode), with retries if necessary."""
        self._autostart_after_id = None
        if self._closing:
            return
        if self._autostart_attempts:
            self._reload_devices(use_saved=True)
        # Beim Autostart ist das Gate immer aktiv (kein Bypass).
        self.gate_disabled = False
        self.gate_btn.configure(text=self._gate_button_text())
        devices_ok = self._saved_devices_available()
        if not devices_ok:
            self.status_var.set("Autostart: waiting for the saved audio devices ...")
            started = False
        else:
            started = self._start(silent=True)
        if started:
            self._autostart_attempts = 0
            self._save_config()
            return
        self._autostart_attempts += 1
        if self._autostart_attempts <= 5:
            self._autostart_after_id = self.root.after(2000, self._auto_start_gate)
        else:
            if not devices_ok:
                self.status_var.set(
                    "Autostart: saved input or output device was not found."
                )
            # Nach mehreren Fehlversuchen das Fenster zeigen, damit die
            # Fehlermeldung in der Statuszeile sichtbar ist.
            if self.tray_icon is not None:
                self._show_window()

    # -- Fenstersymbol und Minimieren in den Infobereich -------------------

    def _set_window_icon(self) -> None:
        """Sets the application icon for windows, taskbar and dialogs."""
        if sys.platform == "win32" and ICON_ICO_PATH.is_file():
            try:
                self.root.iconbitmap(default=str(ICON_ICO_PATH))
            except Exception:
                pass
            try:
                self.root.update_idletasks()
                self._apply_windows_icons()
            except Exception:
                pass
            # Tk setzt beim ersten Anzeigen ggf. seine eigenen (16/32-px-)Icons
            # erneut; nach dem Mappen noch einmal die DPI-gerechten setzen.
            self.root.bind("<Map>", self._on_root_mapped, add="+")
            return
        if ICON_PNG_PATH.is_file():
            try:
                self._icon_photo = tk.PhotoImage(file=str(ICON_PNG_PATH))
                self.root.iconphoto(True, self._icon_photo)
            except Exception:
                pass

    def _on_root_mapped(self, event) -> None:  # noqa: ANN001
        try:
            if event.widget is self.root or str(event.widget) == str(self.root):
                self.root.after_idle(self._apply_windows_icons)
        except tk.TclError:
            pass

    def _apply_windows_icons(self) -> None:
        """Sets large/small window icons at DPI-appropriate sizes (Windows).

                Tk sets fixed 16x16/32x32 icons on Windows. On displays with scaling
                above 100% (or for the 24 px taskbar icons on Windows 11) these are
                upscaled and look blurry. Therefore we load suitable sizes directly
                from the multi-resolution ICO file.

        """
        if sys.platform != "win32" or self._closing or not ICON_ICO_PATH.is_file():
            return
        try:
            import ctypes

            user32 = ctypes.WinDLL("user32", use_last_error=True)
            user32.GetParent.argtypes = [ctypes.c_void_p]
            user32.GetParent.restype = ctypes.c_void_p
            user32.LoadImageW.argtypes = [
                ctypes.c_void_p,
                ctypes.c_wchar_p,
                ctypes.c_uint,
                ctypes.c_int,
                ctypes.c_int,
                ctypes.c_uint,
            ]
            user32.LoadImageW.restype = ctypes.c_void_p
            user32.SendMessageW.argtypes = [
                ctypes.c_void_p,
                ctypes.c_uint,
                ctypes.c_size_t,
                ctypes.c_ssize_t,
            ]
            user32.SendMessageW.restype = ctypes.c_ssize_t
            user32.DestroyIcon.argtypes = [ctypes.c_void_p]
            user32.DestroyIcon.restype = ctypes.c_int

            hwnd = user32.GetParent(ctypes.c_void_p(self.root.winfo_id()))
            if not hwnd:
                hwnd = self.root.winfo_id()
            if not hwnd:
                return
            hwnd_ptr = ctypes.c_void_p(hwnd)

            dpi = 0
            if hasattr(user32, "GetDpiForWindow"):
                user32.GetDpiForWindow.argtypes = [ctypes.c_void_p]
                user32.GetDpiForWindow.restype = ctypes.c_uint
                dpi = int(user32.GetDpiForWindow(hwnd_ptr))
            if not dpi and hasattr(user32, "GetDpiForSystem"):
                user32.GetDpiForSystem.restype = ctypes.c_uint
                dpi = int(user32.GetDpiForSystem())
            if not dpi:
                dpi = 96
            scale = max(1.0, dpi / 96.0)
            sizes = _ico_available_sizes(ICON_ICO_PATH)

            def pick(target: float) -> int:
                for size in sizes:
                    if size >= target:
                        return size
                return sizes[-1]

            # Quellgroessen bewusst etwas grosszuegiger waehlen, damit Windows
            # fuer Taskleiste (24/32/48 px) und Alt+Tab nur herunterskalieren muss.
            small_size = pick(max(24.0 * scale, 24.0))
            big_size = pick(max(32.0 * scale, 48.0))

            IMAGE_ICON = 1
            LR_LOADFROMFILE = 0x0010
            LR_DEFAULTSIZE = 0x0040
            WM_SETICON = 0x0080
            ICON_SMALL = 0
            ICON_BIG = 1

            def load_icon(size: int) -> Optional[int]:
                handle = user32.LoadImageW(
                    None, str(ICON_ICO_PATH), IMAGE_ICON, size, size, LR_LOADFROMFILE
                )
                if not handle:
                    handle = user32.LoadImageW(
                        None,
                        str(ICON_ICO_PATH),
                        IMAGE_ICON,
                        0,
                        0,
                        LR_LOADFROMFILE | LR_DEFAULTSIZE,
                    )
                return int(handle) if handle else None

            new_handles: List[int] = []
            small_handle = load_icon(small_size)
            if small_handle:
                user32.SendMessageW(hwnd_ptr, WM_SETICON, ICON_SMALL, small_handle)
                new_handles.append(small_handle)
            big_handle = load_icon(big_size)
            if big_handle:
                user32.SendMessageW(hwnd_ptr, WM_SETICON, ICON_BIG, big_handle)
                new_handles.append(big_handle)
            if new_handles:
                old_handles = self._win_icon_handles
                self._win_icon_handles = new_handles
                self._win_icon_sizes = (small_size, big_size)
                for old_handle in old_handles:
                    try:
                        user32.DestroyIcon(ctypes.c_void_p(old_handle))
                    except Exception:
                        pass
        except Exception:
            pass

    def _load_tray_image(self):  # noqa: ANN202
        try:
            from PIL import Image
        except Exception:
            return None
        for path in (ICON_PNG_PATH, ICON_ICO_PATH):
            try:
                if path.is_file():
                    with Image.open(path) as img:
                        return img.convert("RGBA").copy()
            except Exception:
                continue
        try:
            return Image.new("RGBA", (64, 64), (11, 94, 102, 255))
        except Exception:
            return None

    def _start_tray(self) -> None:
        """Starts the notification-area (system tray) icon.

                If pystray/Pillow is missing or tray support is unavailable, the
                program keeps running without a tray; minimizing then behaves normally.

        """
        try:
            import pystray
        except Exception:
            self.tray_icon = None
            return
        image = self._load_tray_image()
        if image is None:
            self.tray_icon = None
            return
        try:
            menu = pystray.Menu(
                pystray.MenuItem("Show window", self._tray_show, default=True),
                pystray.MenuItem(
                    lambda _item: "Enable gate" if self.gate_disabled else "Disable gate",
                    self._tray_toggle_gate,
                ),
                pystray.Menu.SEPARATOR,
                pystray.MenuItem("Quit", self._tray_quit),
            )
            icon = pystray.Icon("silero-vad-audio-gate", image, APP_NAME, menu)
        except Exception:
            self.tray_icon = None
            return
        self.tray_icon = icon
        self._tray_thread = threading.Thread(
            target=self._run_tray, args=(icon,), name="silero-vad-tray", daemon=True
        )
        self._tray_thread.start()

    def _run_tray(self, icon) -> None:  # noqa: ANN001
        try:
            icon.run()
        except Exception:
            if self.tray_icon is icon:
                self.tray_icon = None

    def _tray_show(self, icon=None, item=None) -> None:  # noqa: ANN001
        self._tray_commands.put("show")

    def _tray_toggle_gate(self, icon=None, item=None) -> None:  # noqa: ANN001
        self._tray_commands.put("toggle_gate")

    def _tray_quit(self, icon=None, item=None) -> None:  # noqa: ANN001
        self._tray_commands.put("quit")

    def _process_tray_commands(self) -> bool:
        """Executes tray commands in the Tk main thread. True = window closed."""
        for _ in range(20):
            try:
                command = self._tray_commands.get_nowait()
            except queue.Empty:
                break
            if command == "show":
                self._show_window()
            elif command == "toggle_gate":
                self._toggle_gate()
            elif command == "quit":
                self._on_close()
                return True
        return False

    def _on_unmap(self, event) -> None:  # noqa: ANN001
        """Intercepts minimizing and moves the window to the notification area."""
        if self.tray_icon is None:
            return
        try:
            if event.widget is not self.root and str(event.widget) != str(self.root):
                return
            self.root.after_idle(self._check_iconified)
        except tk.TclError:
            pass

    def _check_iconified(self) -> None:
        if self.tray_icon is None or self._closing:
            return
        try:
            if self.root.state() == "iconic":
                self.root.withdraw()
        except tk.TclError:
            pass

    def _show_window(self) -> None:
        try:
            self.root.deiconify()
            self.root.state("normal")
            self.root.lift()
            self.root.focus_force()
            self.root.attributes("-topmost", True)
            self._topmost_after_id = self.root.after(150, self._release_topmost)
        except tk.TclError:
            pass

    def _release_topmost(self) -> None:
        self._topmost_after_id = None
        try:
            self.root.attributes("-topmost", False)
        except tk.TclError:
            pass

    # -- Aufbau ------------------------------------------------------------

    def _build_ui(self) -> None:
        main = ttk.Frame(self.root, padding=14)
        main.grid(row=0, column=0, sticky="nsew")
        self.root.rowconfigure(0, weight=1)
        self.root.columnconfigure(0, weight=1)
        main.columnconfigure(1, weight=1)

        ttk.Label(main, text=APP_NAME, font=("Segoe UI", 15, "bold")).grid(
            row=0, column=0, columnspan=3, sticky="w"
        )
        ttk.Label(
            main,
            text=(
                "Forwards the selected input to the output only when Silero VAD "
                "detects speech. During silence, silence is output."
            ),
            wraplength=800,
            justify="left",
        ).grid(row=1, column=0, columnspan=3, sticky="w", pady=(2, 12))

        ttk.Label(main, text="Input (recording source):").grid(
            row=2, column=0, sticky="w", padx=(0, 10), pady=4
        )
        self.in_combo = ttk.Combobox(main, state="readonly", width=60)
        self.in_combo.grid(row=2, column=1, sticky="ew", pady=4)
        self.in_combo.bind("<<ComboboxSelected>>", lambda _e: self._on_device_changed())

        self.refresh_btn = ttk.Button(
            main, text="Refresh devices", command=self._reload_devices
        )
        self.refresh_btn.grid(row=2, column=2, sticky="e", padx=(10, 0), pady=4)

        ttk.Label(main, text="Output (for other programs):").grid(
            row=3, column=0, sticky="w", padx=(0, 10), pady=4
        )
        self.out_combo = ttk.Combobox(main, state="readonly", width=60)
        self.out_combo.grid(row=3, column=1, sticky="ew", pady=4)
        self.out_combo.bind("<<ComboboxSelected>>", lambda _e: self._on_device_changed())

        self.hint_var = tk.StringVar()
        ttk.Label(
            main,
            textvariable=self.hint_var,
            wraplength=800,
            justify="left",
            foreground="#555555",
        ).grid(row=4, column=0, columnspan=3, sticky="w", pady=(2, 10))

        settings = ttk.LabelFrame(main, text="VAD settings", padding=(10, 8))
        settings.grid(row=5, column=0, columnspan=3, sticky="ew", pady=(0, 10))

        self.threshold_var = tk.StringVar(value=f"{float(self.config.get('threshold', DEFAULT_THRESHOLD)):.2f}")
        self.pre_roll_var = tk.StringVar(value=str(int(self.config.get("pre_roll_ms", DEFAULT_PRE_ROLL_MS))))
        self.hangover_var = tk.StringVar(value=str(int(self.config.get("hangover_ms", DEFAULT_HANGOVER_MS))))
        specs: List[Tuple[str, tk.StringVar, float, float, float]] = [
            ("Speech threshold (0.01–0.99):", self.threshold_var, 0.01, 0.99, 0.05),
            ("Pre-roll max. in ms (0–2000):", self.pre_roll_var, 0, 2000, 50),
            ("Hangover in ms (0–2000):", self.hangover_var, 0, 2000, 50),
        ]
        for i, (label, var, lo, hi, inc) in enumerate(specs):
            ttk.Label(settings, text=label).grid(
                row=0, column=i * 2, sticky="w", padx=(0 if i == 0 else 18, 6)
            )
            spin = ttk.Spinbox(
                settings, from_=lo, to=hi, increment=inc, textvariable=var, width=7
            )
            spin.grid(row=0, column=i * 2 + 1, sticky="w")
            self.setting_widgets.append(spin)

        self.autostart_var = tk.BooleanVar(value=is_autostart_enabled())
        self.autostart_check = ttk.Checkbutton(
            settings,
            text=(
                "Start automatically when the PC starts "
                "(in the notification area; the gate is activated automatically)"
            ),
            variable=self.autostart_var,
            command=self._on_autostart_toggled,
        )
        self.autostart_check.grid(row=1, column=0, columnspan=6, sticky="w", pady=(8, 0))

        self.denoise_var = tk.BooleanVar(value=bool(self.config.get("denoise_enabled", False)))
        self.denoise_check = ttk.Checkbutton(
            settings,
            text="Noise suppression (DPDFNet, before VAD)",
            variable=self.denoise_var,
            command=self._on_denoise_changed,
        )
        self.denoise_check.grid(row=2, column=0, columnspan=2, sticky="w", pady=(8, 0))
        self.setting_widgets.append(self.denoise_check)
        self.denoise_model_combo = ttk.Combobox(
            settings,
            state="readonly",
            width=26,
            values=[DPDFNET_MODELS[m]["label"] for m in DPDFNET_MODEL_ORDER],
        )
        configured_model = str(self.config.get("denoise_model", DPDFNET_DEFAULT_MODEL))
        if configured_model not in DPDFNET_MODELS:
            configured_model = DPDFNET_DEFAULT_MODEL
        self.denoise_model_combo.current(DPDFNET_MODEL_ORDER.index(configured_model))
        self.denoise_model_combo.grid(row=2, column=2, columnspan=2, sticky="w", pady=(8, 0))
        self.denoise_model_combo.bind("<<ComboboxSelected>>", lambda _e: self._on_denoise_changed())
        ttk.Label(
            settings,
            text="(model is downloaded on first start)",
            foreground="#555555",
        ).grid(row=2, column=4, columnspan=2, sticky="w", pady=(8, 0))

        for var in (self.threshold_var, self.pre_roll_var, self.hangover_var):
            var.trace_add("write", self._on_setting_changed)

        ctrl = ttk.Frame(main)
        ctrl.grid(row=6, column=0, columnspan=3, sticky="ew")
        ctrl.columnconfigure(4, weight=1)

        self.start_btn = ttk.Button(ctrl, text="Start", command=self._toggle)
        self.start_btn.grid(row=0, column=0, sticky="w")

        self.gate_btn = ttk.Button(
            ctrl, text=self._gate_button_text(), command=self._toggle_gate, width=20
        )
        self.gate_btn.grid(row=0, column=1, sticky="w", padx=(8, 0))

        self.state_badge = tk.Label(
            ctrl,
            text="● OFF",
            bg="#666666",
            fg="white",
            font=("Segoe UI", 10, "bold"),
            width=15,
            pady=4,
        )
        self.state_badge.grid(row=0, column=2, padx=(12, 12))

        ttk.Label(ctrl, text="Speech probability:").grid(row=0, column=3, sticky="e")
        self.prob_var = tk.DoubleVar(value=0.0)
        self.prob_bar = ttk.Progressbar(
            ctrl, maximum=100.0, length=180, variable=self.prob_var
        )
        self.prob_bar.grid(row=0, column=4, sticky="ew", padx=(8, 8))
        self.prob_text = ttk.Label(ctrl, text="0.00", width=6)
        self.prob_text.grid(row=0, column=5, sticky="e")

        level_frame = ttk.Frame(main)
        level_frame.grid(row=7, column=0, columnspan=3, sticky="ew", pady=(10, 6))
        level_frame.columnconfigure(1, weight=1)
        ttk.Label(level_frame, text="Input level:").grid(row=0, column=0, sticky="w")
        self.level_var = tk.DoubleVar(value=0.0)
        self.level_bar = ttk.Progressbar(
            level_frame, maximum=100.0, variable=self.level_var
        )
        self.level_bar.grid(row=0, column=1, sticky="ew", padx=(10, 0))

        self.status_var = tk.StringVar(value="Ready.")
        ttk.Label(
            main,
            textvariable=self.status_var,
            wraplength=800,
            justify="left",
            foreground="#333333",
        ).grid(row=8, column=0, columnspan=3, sticky="w", pady=(6, 0))

    # -- Modell / Geräte ---------------------------------------------------

    def _init_model(self) -> None:
        self.status_var.set("Loading Silero VAD model ...")
        self.root.update_idletasks()
        try:
            self.model_path = ensure_model()
            self.status_var.set("Ready.")
        except Exception as exc:  # noqa: BLE001
            self.model_path = None
            self.status_var.set("Silero VAD model is not available.")
            messagebox.showerror("Silero VAD model missing", str(exc))

    def _device_labels(self, devices: List[Dict[str, Any]]) -> List[str]:
        seen: Dict[str, int] = {}
        labels: List[str] = []
        for dev in devices:
            label = dev["name"] if dev["wasapi"] else f"{dev['name']} [{dev['hostapi']}]"
            seen[label] = seen.get(label, 0) + 1
            if seen[label] > 1:
                label = f"{label} (#{dev['index']})"
            labels.append(label)
        return labels

    def _preferred_input_index(self) -> int:
        for i, dev in enumerate(self.inputs):
            name = dev["name"].lower()
            if any(k in name for k in ("mikrofon", "microphone")) and not any(
                k in name for k in ("steam", "voicemeeter", "cable", "virtual")
            ):
                return i
        return 0 if self.inputs else -1

    def _preferred_output_index(self) -> int:
        for keyword in self.PREFERRED_OUTPUTS:
            for i, dev in enumerate(self.outputs):
                if keyword in dev["name"].lower():
                    return i
        return 0 if self.outputs else -1

    def _select_device_combo(self, combo, devices, wanted_name: str, preferred_index) -> None:  # noqa: ANN001
        """Selects a device preferably by its name (from the configuration)."""
        if wanted_name:
            for i, dev in enumerate(devices):
                if dev["name"] == wanted_name:
                    combo.current(i)
                    return
        idx = preferred_index() if devices else -1
        if idx >= 0:
            combo.current(idx)
        else:
            combo.set("")

    def _reload_devices(self, initial: bool = False, use_saved: bool = False) -> None:
        if initial or use_saved:
            wanted_in = str(self.config.get("input_device", ""))
            wanted_out = str(self.config.get("output_device", ""))
        else:
            in_idx = self.in_combo.current()
            out_idx = self.out_combo.current()
            wanted_in = self.inputs[in_idx]["name"] if 0 <= in_idx < len(self.inputs) else ""
            wanted_out = self.outputs[out_idx]["name"] if 0 <= out_idx < len(self.outputs) else ""
        try:
            devices = query_audio_devices()
        except Exception as exc:  # noqa: BLE001
            messagebox.showerror(
                "Audio devices", f"Audio devices could not be queried:\n{exc}"
            )
            return

        self.inputs = [d for d in devices if d["max_input"] > 0]
        self.outputs = [d for d in devices if d["max_output"] > 0]
        in_labels = self._device_labels(self.inputs)
        out_labels = self._device_labels(self.outputs)

        self.in_combo["values"] = in_labels
        self.out_combo["values"] = out_labels

        self._select_device_combo(
            self.in_combo, self.inputs, wanted_in, self._preferred_input_index
        )
        self._select_device_combo(
            self.out_combo, self.outputs, wanted_out, self._preferred_output_index
        )

        self._update_output_hint()
        if not self.inputs or not self.outputs:
            self.status_var.set("No matching audio devices found.")
        # Beim initialen Laden / Autostart-Wiederholungen die gespeicherten
        # Geraetenamen nicht durch einen Fallback ueberschreiben.
        if not (initial or use_saved):
            self._save_config()

    def _saved_devices_available(self) -> bool:
        """Are the last saved devices present and selected?"""
        wanted_in = str(self.config.get("input_device", ""))
        wanted_out = str(self.config.get("output_device", ""))
        if wanted_in:
            in_idx = self.in_combo.current()
            if not (0 <= in_idx < len(self.inputs)) or self.inputs[in_idx]["name"] != wanted_in:
                return False
        if wanted_out:
            out_idx = self.out_combo.current()
            if not (0 <= out_idx < len(self.outputs)) or self.outputs[out_idx]["name"] != wanted_out:
                return False
        return True

    def _update_output_hint(self, *_args: Any) -> None:
        idx = self.out_combo.current()
        if idx < 0 or idx >= len(self.outputs):
            self.hint_var.set(
                "Please select an output. A virtual microphone requires a "
                "virtual audio cable (e.g. VB-CABLE)."
            )
            return
        name = self.outputs[idx]["name"].lower()
        if "cable input" in name:
            text = (
                "Other programs should select 'CABLE Output (VB-Audio Virtual Cable)' "
                "as the microphone/input."
            )
        elif "unitra speaker" in name:
            text = (
                "Other programs should select 'Unitra Microphone' as the microphone/input "
                "(open-source UnitraMic driver, Microsoft-signed)."
            )
        elif "voicemeeter" in name or "voiceemeter" in name:
            text = (
                "Voicemeeter must be running and must route this input to a bus. "
                "Other programs should then select 'Voicemeeter Out …' as the microphone."
            )
        else:
            text = (
                "Note: This output is not a virtual microphone. To let other programs "
                "use the signal as an input, install a virtual audio cable "
                "(e.g. VB-CABLE) and select its 'CABLE Input' as the output."
            )
        self.hint_var.set(text)

    # -- Steuerung ---------------------------------------------------------

    def _set_controls_running(self, running: bool) -> None:
        if running:
            self.in_combo.configure(state="disabled")
            self.out_combo.configure(state="disabled")
            self.refresh_btn.configure(state="disabled")
            for widget in self.setting_widgets:
                widget.configure(state="disabled")
            self.denoise_model_combo.configure(state="disabled")
            self.start_btn.configure(text="Stop")
        else:
            self.in_combo.configure(state="readonly")
            self.out_combo.configure(state="readonly")
            self.refresh_btn.configure(state="normal")
            for widget in self.setting_widgets:
                widget.configure(state="normal")
            self.denoise_model_combo.configure(state="readonly")
            self.start_btn.configure(text="Start")

    def _toggle(self) -> None:
        if self.gate is None:
            self._start()
        else:
            self._stop()

    def _gate_button_text(self) -> str:
        return "Enable gate" if self.gate_disabled else "Disable gate"

    def _toggle_gate(self) -> None:
        """Switches the VAD gate off (passthrough) or back on."""
        self.gate_disabled = not self.gate_disabled
        self.gate_btn.configure(text=self._gate_button_text())
        gate = self.gate
        if gate is not None:
            gate.set_gate_enabled(not self.gate_disabled)
            if self.gate_disabled:
                self.state_badge.configure(text="● PASSTHROUGH", bg="#1f5fa8")
        self._save_config()

    def _report_problem(self, title: str, message: str, silent: bool = False) -> None:
        if silent:
            self.status_var.set(f"{title}: {message}".replace("\n", " "))
        else:
            messagebox.showerror(title, message)

    def _parse_settings(self, silent: bool = False) -> Optional[Tuple[float, int, int]]:
        try:
            threshold = float(self.threshold_var.get().strip().replace(",", "."))
            if not 0.01 <= threshold <= 0.99:
                raise ValueError
        except ValueError:
            self._report_problem(
                "Invalid setting",
                "The speech threshold must be a number between 0.01 and 0.99.",
                silent,
            )
            return None
        try:
            pre_roll_ms = int(round(float(self.pre_roll_var.get().strip().replace(",", "."))))
            if not 0 <= pre_roll_ms <= 2000:
                raise ValueError
        except ValueError:
            self._report_problem(
                "Invalid setting",
                "The pre-roll must be an integer between 0 and 2000 ms.",
                silent,
            )
            return None
        try:
            hangover_ms = int(round(float(self.hangover_var.get().strip().replace(",", "."))))
            if not 0 <= hangover_ms <= 2000:
                raise ValueError
        except ValueError:
            self._report_problem(
                "Invalid setting",
                "The hangover must be an integer between 0 and 2000 ms.",
                silent,
            )
            return None
        return threshold, pre_roll_ms, hangover_ms

    def _start(self, silent: bool = False) -> bool:
        if self.model_path is None:
            self._report_problem(
                "Model missing", "The Silero VAD model is not available.", silent
            )
            return False
        if not self.inputs or not self.outputs:
            self._report_problem(
                "No audio devices",
                "No matching input/output audio devices were found.",
                silent,
            )
            return False
        in_idx = self.in_combo.current()
        out_idx = self.out_combo.current()
        if in_idx < 0 or in_idx >= len(self.inputs) or out_idx < 0 or out_idx >= len(self.outputs):
            self._report_problem(
                "Selection missing", "Please select an input and an output.", silent
            )
            return False
        parsed = self._parse_settings(silent=silent)
        if parsed is None:
            return False
        threshold, pre_roll_ms, hangover_ms = parsed

        in_dev = self.inputs[in_idx]
        out_dev = self.outputs[out_idx]
        in_ch = max(1, min(2, in_dev["max_input"]))
        out_ch = max(1, min(2, out_dev["max_output"]))

        try:
            sr_in = choose_sample_rate(in_dev["index"], in_ch, "input", in_dev["default_sr"])
            sr_out = choose_sample_rate(out_dev["index"], out_ch, "output", out_dev["default_sr"])
        except Exception as exc:  # noqa: BLE001
            self._report_problem("Sample rate not supported", str(exc), silent)
            return False

        denoise_path: Optional[Path] = None
        denoise_name: Optional[str] = None
        if self.denoise_var.get():
            denoise_name = self._selected_denoise_model()

            def _status(message: str) -> None:
                self.status_var.set(message)
                try:
                    self.root.update_idletasks()
                except Exception:
                    pass

            try:
                denoise_path = ensure_dpdfnet_model(denoise_name, status_cb=_status)
            except Exception as exc:  # noqa: BLE001
                self._report_problem("Noise suppression model", str(exc), silent)
                return False

        gate: Optional[AudioGate] = None
        try:
            self.status_var.set("Starting audio processing ...")
            self.root.update_idletasks()
            gate = AudioGate(
                model_path=self.model_path,
                input_device=in_dev["index"],
                output_device=out_dev["index"],
                in_ch=in_ch,
                out_ch=out_ch,
                sr_in=sr_in,
                sr_out=sr_out,
                threshold=threshold,
                pre_roll_ms=pre_roll_ms,
                hangover_ms=hangover_ms,
                gate_enabled=not self.gate_disabled,
                denoise_model_path=denoise_path,
                denoise_model_name=denoise_name,
            )
            gate.start()
        except Exception as exc:  # noqa: BLE001
            if gate is not None:
                try:
                    gate.stop()
                except Exception:
                    pass
            if silent:
                self.status_var.set(f"Failed to start: {exc}".replace("\n", " "))
            else:
                self.status_var.set("Failed to start.")
                messagebox.showerror(
                    "Failed to start",
                    "Audio processing could not be started:\n\n" + str(exc),
                )
            return False

        self.gate = gate
        self._level_smooth = 0.0
        self._set_controls_running(True)
        if sr_in == sr_out:
            route = f"{sr_in} Hz, {in_ch} → {out_ch} channels"
        else:
            route = f"{sr_in} Hz, {in_ch} channels → {sr_out} Hz, {out_ch} channels (resampling)"
        if denoise_name is not None:
            route += f", noise suppression: {DPDFNET_MODELS[denoise_name]['label']}"
        self.status_var.set(f"Running: {in_dev['name']}  →  {out_dev['name']}  ({route})")
        self._save_config()
        return True

    def _stop(self, show_error: bool = False, error_msg: Optional[str] = None) -> None:
        gate = self.gate
        self.gate = None
        if gate is not None:
            try:
                gate.stop()
            except Exception:
                pass
        self._set_controls_running(False)
        self._level_smooth = 0.0
        self.level_var.set(0.0)
        self.prob_var.set(0.0)
        self.prob_text.configure(text="0.00")
        self.state_badge.configure(text="● OFF", bg="#666666")
        if show_error:
            self.status_var.set("Stopped due to an audio error.")
            messagebox.showerror("Audio error", error_msg or "Unknown error")
        else:
            self.status_var.set("Stopped.")

    def _on_close(self) -> None:
        if self._closing:
            return
        self._save_config()
        self._closing = True
        for attr in ("_poll_after_id", "_autostart_after_id", "_topmost_after_id"):
            after_id = getattr(self, attr, None)
            setattr(self, attr, None)
            if after_id is not None:
                try:
                    self.root.after_cancel(after_id)
                except Exception:
                    pass
        gate = self.gate
        self.gate = None
        if gate is not None:
            try:
                gate.stop()
            except Exception:
                pass
        icon = self.tray_icon
        self.tray_icon = None
        if icon is not None:
            try:
                icon.stop()
            except Exception:
                pass
        try:
            self.root.destroy()
        except tk.TclError:
            pass
        handles = self._win_icon_handles
        self._win_icon_handles = []
        if handles and sys.platform == "win32":
            try:
                import ctypes

                user32 = ctypes.WinDLL("user32")
                user32.DestroyIcon.argtypes = [ctypes.c_void_p]
                user32.DestroyIcon.restype = ctypes.c_int
                for handle in handles:
                    user32.DestroyIcon(ctypes.c_void_p(handle))
            except Exception:
                pass

    # -- Periodische Aktualisierung ---------------------------------------

    def _poll(self) -> None:
        if self._closing:
            return
        try:
            if self._process_tray_commands():
                return
            gate = self.gate
            if gate is not None:
                st = gate.get_status()
                prob = max(0.0, min(1.0, float(st["prob"])))
                self.prob_var.set(prob * 100.0)
                self.prob_text.configure(text=f"{prob:.2f}")

                rms = float(st["rms"])
                level_db = 20.0 * math.log10(rms) if rms > 1e-9 else -90.0
                level_norm = max(0.0, min(1.0, (level_db + 60.0) / 60.0))
                self._level_smooth = max(level_norm, self._level_smooth * 0.80)
                self.level_var.set(self._level_smooth * 100.0)

                active = bool(st["speech_active"])
                if not st.get("gate_enabled", True):
                    self.state_badge.configure(text="● PASSTHROUGH", bg="#1f5fa8")
                elif active:
                    self.state_badge.configure(text="● SPEECH", bg="#1b7f3b")
                else:
                    self.state_badge.configure(text="● SILENCE", bg="#666666")

                if st["error"]:
                    self._stop(show_error=True, error_msg=str(st["error"]))
                elif st["running"] and not st["streams_ok"]:
                    self._stop(
                        show_error=True,
                        error_msg=(
                            "An audio stream ended unexpectedly "
                            "(device disconnected or reset by the system?)."
                        ),
                    )
            else:
                self.prob_var.set(0.0)
                self.prob_text.configure(text="0.00")
                self._level_smooth = 0.0
                self.level_var.set(0.0)
                self.state_badge.configure(text="● OFF", bg="#666666")
        finally:
            if not self._closing:
                try:
                    self._poll_after_id = self.root.after(50, self._poll)
                except tk.TclError:
                    pass


def _enable_dpi_awareness() -> None:
    if sys.platform != "win32":
        return
    try:
        import ctypes

        try:
            ctypes.windll.shcore.SetProcessDpiAwareness(1)
        except Exception:
            ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass


def _show_fatal(message: str) -> None:
    """Shows an error message even without a console (important for --windowed EXE)."""
    try:
        if sys.stdout is not None:
            print(message)
    except Exception:
        pass
    if sys.platform == "win32":
        try:
            import ctypes

            ctypes.windll.user32.MessageBoxW(None, message, APP_NAME, 0x10)
        except Exception:
            pass


def run_selftest(report_path: Optional[str] = None) -> int:
    """Checks the bundled components (model, ONNX, resampling, devices).

        Called via `--selftest [report.txt]` and intended for verifying the EXE.
        Exit code 0 = everything OK.

    """
    lines: List[str] = []
    ok = True

    def log(message: str) -> None:
        lines.append(message)

    try:
        model_path = ensure_model()
        log(f"frozen={bool(getattr(sys, 'frozen', False))}")
        log(f"model={model_path} ({model_path.stat().st_size} bytes)")

        vad = SileroVAD(model_path)
        probs = [vad.probability(np.zeros(VAD_WINDOW, dtype=np.float32)) for _ in range(5)]
        log("vad_probs=" + ",".join(f"{p:.4f}" for p in probs))

        # Programmsymbol und Tray-Abhaengigkeiten.
        icon_png_ok = ICON_PNG_PATH.is_file()
        icon_ico_ok = ICON_ICO_PATH.is_file()
        log(f"icon_png={icon_png_ok} icon_ico={icon_ico_ok} icon_dir={ICON_PNG_PATH.parent}")
        if not (icon_png_ok and icon_ico_ok):
            ok = False
        try:
            from PIL import Image

            with Image.open(ICON_PNG_PATH) as img:
                log(f"icon_size={img.size[0]}x{img.size[1]}")
        except Exception as exc:  # noqa: BLE001
            ok = False
            log(f"icon_error={type(exc).__name__}: {exc}")
        try:
            import pystray  # noqa: F401

            log("tray_backend=ok")
        except Exception as exc:  # noqa: BLE001
            log(f"tray_backend=unavailable ({type(exc).__name__}: {exc})")
        log(f"config_path={CONFIG_PATH}")
        log(f"autostart_enabled={is_autostart_enabled()} autostart_command={autostart_command()!r}")

        present_models = [
            m for m in DPDFNET_MODEL_ORDER
            if any(c.is_file() for c in dpdfnet_model_candidates(m))
        ]
        log(f"dpdfnet_models_present={present_models}")
        if present_models:
            smoke_id = present_models[0]
            smoke_path = next(c for c in dpdfnet_model_candidates(smoke_id) if c.is_file())
            try:
                den = DPDFNetDenoiser(smoke_path)
                t0 = time.perf_counter()
                out_len = 0
                chunk = np.zeros(den.win_len, dtype=np.float32)
                for _ in range(4):
                    out_len += len(den.process(chunk))
                log(
                    f"dpdfnet_smoke={smoke_id} sr={den.sample_rate} win={den.win_len} hop={den.hop} "
                    f"out_samples={out_len} elapsed_ms={(time.perf_counter() - t0) * 1000:.1f}"
                )
                if out_len <= 0:
                    ok = False
            except Exception as exc:  # noqa: BLE001
                ok = False
                log(f"dpdfnet_smoke_error={type(exc).__name__}: {exc}")

        gate = AudioGate(
            model_path, input_device=0, output_device=1, in_ch=1, out_ch=2,
            sr_in=48000, sr_out=48000, threshold=0.5, pre_roll_ms=100,
            hangover_ms=100, out_queue_blocks=100, in_queue_blocks=100,
        )
        for _ in range(10):
            gate._handle_input_block(np.zeros((gate.in_blocksize, 1), dtype=np.float32))
        st = gate.get_status()
        log(f"gate_48k_prob={st['prob']:.4f} speech={st['speech_active']} gate_open={st['gate_open']}")

        # Bypass-Test: Gate deaktiviert -> jeder Eingangsblock wird durchgelassen.
        gate.set_gate_enabled(False)
        for _ in range(5):
            gate._handle_input_block(np.full((gate.in_blocksize, 1), 0.01, dtype=np.float32))
        bypass_blocks = 0
        while True:
            try:
                gate._out_q.get_nowait()
                bypass_blocks += 1
            except queue.Empty:
                break
        bypass_status = gate.get_status()
        log(
            f"bypass_blocks={bypass_blocks} (expected 5) "
            f"gate_enabled={bypass_status['gate_enabled']}"
        )
        if bypass_blocks != 5 or bypass_status["gate_enabled"]:
            ok = False
        gate.set_gate_enabled(True)

        gate2 = AudioGate(
            model_path, input_device=0, output_device=1, in_ch=1, out_ch=2,
            sr_in=16000, sr_out=48000, threshold=0.5, pre_roll_ms=100,
            hangover_ms=100, out_queue_blocks=100, in_queue_blocks=100,
        )
        for _ in range(10):
            gate2._handle_input_block(np.zeros((gate2.in_blocksize, 1), dtype=np.float32))
        st2 = gate2.get_status()
        log(f"gate_resample_prob={st2['prob']:.4f} speech={st2['speech_active']}")

        devices = query_audio_devices()
        inputs = sum(1 for d in devices if d["max_input"] > 0)
        outputs = sum(1 for d in devices if d["max_output"] > 0)
        log(f"devices_total={len(devices)} inputs={inputs} outputs={outputs}")
        out_names = [d["name"] for d in devices if d["max_output"] > 0]
        preferred = next(
            (name for kw in AudioGateApp.PREFERRED_OUTPUTS for name in out_names if kw in name.lower()),
            None,
        )
        log(f"preferred_output={preferred!r}")
    except Exception as exc:  # noqa: BLE001
        ok = False
        log(f"ERROR {type(exc).__name__}: {exc}")

    text = "\n".join(lines)
    if report_path:
        try:
            Path(report_path).write_text(text + "\n", encoding="utf-8")
        except OSError:
            pass
    try:
        if sys.stdout is not None:
            print(text)
    except Exception:
        pass
    return 0 if ok else 1


def run_gui_selftest(report_path: Optional[str] = None) -> int:
    """Automatically checks GUI icon, tray icon and minimize/restore.

        Called via `--selftest-gui [report.txt]`. The window appears for about
        2-3 seconds and is then closed automatically.

    """
    lines: List[str] = []
    ok = True

    def log(message: str) -> None:
        lines.append(message)

    def pump(root: "tk.Tk", condition, timeout: float = 2.0) -> bool:  # noqa: ANN001
        deadline = time.time() + timeout
        while time.time() < deadline:
            root.update()
            if condition():
                return True
            time.sleep(0.03)
        root.update()
        return bool(condition())

    root: Optional[tk.Tk] = None
    app: Optional[AudioGateApp] = None
    try:
        root = tk.Tk()
        app = AudioGateApp(root)
        tray_ok = pump(
            root,
            lambda: app.tray_icon is not None and bool(getattr(app.tray_icon, "visible", False)),
            timeout=4.0,
        )
        log(
            f"tray_visible={tray_ok} "
            f"tray_icon={type(app.tray_icon).__name__ if app.tray_icon else None}"
        )
        if sys.platform == "win32":
            log(f"windows_icon_sizes={getattr(app, '_win_icon_sizes', None)}")
        if not tray_ok:
            ok = False

        log(
            f"denoise_enabled={app.denoise_var.get()} "
            f"denoise_model={app._selected_denoise_model()} "
            f"denoise_combo_state={app.denoise_model_combo.cget('state')}"
        )
        log(f"window_state_initial={root.state()}")
        root.iconify()
        minimized = pump(root, lambda: root.state() == "withdrawn", timeout=2.0)
        log(f"minimized_to_tray={minimized} state={root.state()}")
        if not minimized:
            ok = False

        app._tray_show()
        restored = pump(root, lambda: root.state() == "normal", timeout=2.0)
        log(f"restored_from_tray={restored} state={root.state()}")
        if not restored:
            ok = False

        app._tray_toggle_gate()
        toggled = pump(root, lambda: app.gate_disabled, timeout=1.5)
        log(f"tray_toggle_gate_off={toggled} gate_disabled={app.gate_disabled}")
        if not toggled:
            ok = False
        app._tray_toggle_gate()
        toggled_back = pump(root, lambda: not app.gate_disabled, timeout=1.5)
        log(f"tray_toggle_gate_on={toggled_back} gate_disabled={app.gate_disabled}")
        if not toggled_back:
            ok = False

        log(f"icon_png={ICON_PNG_PATH.is_file()} icon_ico={ICON_ICO_PATH.is_file()}")
    except Exception as exc:  # noqa: BLE001
        ok = False
        log(f"ERROR {type(exc).__name__}: {exc}")
    finally:
        if app is not None:
            try:
                app._on_close()
            except Exception:
                pass
        elif root is not None:
            try:
                root.destroy()
            except Exception:
                pass

    text = "\n".join(lines)
    if report_path:
        try:
            Path(report_path).write_text(text + "\n", encoding="utf-8")
        except OSError:
            pass
    try:
        if sys.stdout is not None:
            print(text)
    except Exception:
        pass
    return 0 if ok else 1


def main() -> int:
    argv = sys.argv[1:]
    if "--selftest" in argv:
        idx = argv.index("--selftest")
        report_path = None
        if len(argv) > idx + 1 and not argv[idx + 1].startswith("--"):
            report_path = argv[idx + 1]
        return run_selftest(report_path)
    if "--selftest-gui" in argv:
        idx = argv.index("--selftest-gui")
        report_path = None
        if len(argv) > idx + 1 and not argv[idx + 1].startswith("--"):
            report_path = argv[idx + 1]
        _enable_dpi_awareness()
        return run_gui_selftest(report_path)

    _enable_dpi_awareness()
    try:
        root = tk.Tk()
    except tk.TclError as exc:
        _show_fatal(f"GUI could not be started: {exc}")
        return 1
    AudioGateApp(root, autostart="--autostart" in argv)
    root.mainloop()
    return 0


if __name__ == "__main__":
    sys.exit(main())

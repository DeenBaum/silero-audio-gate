# Silero VAD Audio-Gate

<p align="center">
  <img src="assets/icon.png" alt="Application icon: microphone with sound waves" width="160">
</p>

<p align="center">
  <a href="README.md">English</a> | <a href="README_de.md">Deutsch</a>
</p>

A Python program with a graphical user interface that captures a selectable audio
input and forwards it to an output **only when Silero VAD currently detects
speech**. During silence, the program writes digital silence to the output.

The output is typically a **virtual audio cable** (e.g. VB-CABLE). Other programs
(Zoom, Discord, OBS, games, recording software, …) can then select the cable's
recording side as a microphone – they hear only speech, not the silence in between.

The repository contains the source code. A prebuilt Windows EXE is **not** checked
into Git (`dist/` is listed in `.gitignore`); it can be built locally at any time
using `build_exe.bat`.

> **Note:** This program (code and documentation) was created with AI.
> The author mainly uses it as an add-on to TeamSpeak 6.
> So far, the program has been **tested on Windows only**; the Linux instructions
> have not been verified on a Linux system.

## Building the Windows EXE (optional, no Python on the target machine)

There is **no EXE** in the Git repository. The standalone EXE is built locally
from the source code:

1. Double-click `build_exe.bat`. It creates a build environment if necessary,
   installs PyInstaller, downloads `models/silero_vad.onnx` automatically if the
   file is missing (see “Downloading the model (Silero VAD)”), and builds
   `dist\SileroVADAudioGate.exe` using `SileroVADAudioGate.spec`.
2. The result is located at `dist\SileroVADAudioGate.exe` (local only, not in
   Git). To publish it, attach the EXE to a GitHub release, for example, rather
   than placing it in the repository.

Properties of the EXE built this way:

- Just double-click it – **no Python** is required on the target machine.
- The EXE contains Python, the program components (Tk GUI, `sounddevice` with
  PortAudio, `onnxruntime`, `soxr`, `numpy`, `pystray`, `Pillow`), the MSVC
  runtime, the Silero VAD model and the application icon. On startup it extracts
  itself into a temporary directory (first start about 1–2 s, usually faster
  afterwards).
- **No console window** opens (`--windowed`); the EXE carries the application
  icon from `assets/icon.ico` (window, taskbar and notification area).
- Minimizing moves the window to the notification area (system tray); the gate
  keeps running. Clicking the tray icon brings the window back; the tray menu also
  contains “Disable gate” / “Enable gate” and “Quit”.
- Autostart at PC startup (optional checkbox): the program starts in the
  notification area and automatically activates the gate with the last saved
  settings (see “Autostart and saved settings”).
- The EXE is not code-signed; Windows SmartScreen may ask on first start
  (“More info” → “Run anyway”). Some antivirus scanners report false positives for
  unsigned PyInstaller EXEs – add an exception in that case.
- The spec file bundles the MSVC runtime DLLs from `C:\Windows\System32` so that
  onnxruntime starts reliably.
- Self-test of the EXE (writes a report including bypass, icon, tray and autostart
  info; exit code 0 = OK):

  ```bat
  dist\SileroVADAudioGate.exe --selftest selftest.txt
  ```

- GUI/tray test of the EXE (the window appears for 2–3 seconds, minimizes to the
  tray, is restored, toggles the gate via the tray and closes itself):

  ```bat
  dist\SileroVADAudioGate.exe --selftest-gui tray-test.txt
  ```

## Downloading the model (Silero VAD)

The ONNX model (`models/silero_vad.onnx`, about 2.2 MB) is **not in the
repository** because of `.gitignore`. The source version downloads it
automatically on first start. **For a PyInstaller build (Windows or Linux), the
file must be present in the project folder beforehand**, otherwise the build
fails. On Windows, `build_exe.bat` downloads it automatically if it is missing.

Target path (relative to the `silero-audio-gate` project folder):

```text
silero-audio-gate/
└── models/
    └── silero_vad.onnx
```

**Windows (PowerShell):**

```powershell
New-Item -ItemType Directory -Force models | Out-Null
Invoke-WebRequest -Uri "https://raw.githubusercontent.com/snakers4/silero-vad/57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx" -OutFile "models\silero_vad.onnx"
```

**Linux/macOS (curl):**

```bash
mkdir -p models
curl -L -o models/silero_vad.onnx https://raw.githubusercontent.com/snakers4/silero-vad/57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx
```

The link points to the fixed v6.3 state (commit `57053ec…`) used by the project.
Alternatively, use the current master state:
`https://raw.githubusercontent.com/snakers4/silero-vad/master/src/silero_vad/data/silero_vad.onnx`.

Optional verification (file size about 2,204,103 bytes):

```powershell
# Windows
Get-FileHash models\silero_vad.onnx -Algorithm SHA256
```

```bash
# Linux/macOS
sha256sum models/silero_vad.onnx
```

Expected SHA-256:
`F6F4407B41E05E277E7F5CFD9B9AE957B1DFE763C6076A934734C0B448E09B31`

## Requirements (source version)

- Windows 10/11 (64-bit)
- For the EXE built with `build_exe.bat` on the target machine: no Python, only a
  virtual audio cable (see below).
- To run via Python: Python 3.10 or newer; the python.org installer already
  includes `tkinter`.
- For the virtual microphone output: a virtual audio cable, e.g. **VB-CABLE**
  (<https://vb-audio.com/Cable/>) or **VoiceMeeter**
  (<https://vb-audio.com/Voicemeeter/>). Installing an audio driver usually
  requires administrator rights and possibly a reboot.

> **Why a virtual cable?** Windows does not allow normal programs to create a new
> audio input (a “microphone”) themselves – that requires an audio driver. The
> program therefore outputs to the playback side of such a cable; other programs
> use the recording side as their microphone.

## Installation and start (source version)

1. Install VB-CABLE (if not already present) and reboot the PC if necessary.
2. Double-click `start.bat`. On first start, a local Python environment is created
   and the dependencies are installed. If `models/silero_vad.onnx` is missing, the
   program downloads it automatically on first start (or download it manually
   beforehand, see “Downloading the model (Silero VAD)”).
3. Alternatively, manually in this folder:

   ```bat
   py -3 -m venv .venv
   .venv\Scripts\python.exe -m pip install -r requirements.txt
   .venv\Scripts\python.exe vad_audio_gate.py
   ```

## Linux (source and build with `python -m venv`)

An EXE built on Windows does not run on Linux (and the repository does not contain
an EXE anyway). The source version is prepared for Linux; however, the audio engine
has only been tested on Windows so far, so the following Linux steps are based on
documentation and have not been verified on a Linux system.

### System packages (Debian/Ubuntu example)

```bash
sudo apt update
sudo apt install python3 python3-venv python3-tk libportaudio2
# optional, if the tray icon does not appear (AppIndicator):
sudo apt install python3-gi gir1.2-ayatanaappindicator3-0.1
```

On Fedora the packages are named `python3`, `python3-tkinter`, `portaudio`, for
example; on Arch `python`, `tk`, `portaudio`. For a PyInstaller build, the package
containing the Python shared library may also be required (`python3-dev` on
Debian/Ubuntu).

### Virtual environment with `python -m venv`

```bash
cd silero-audio-gate
python -m venv .venv            # use python3 instead of python if needed
source .venv/bin/activate
python -m pip install --upgrade pip
python -m pip install -r requirements.txt
# provide the model (the app would also download it automatically on first start):
mkdir -p models
curl -L -o models/silero_vad.onnx https://raw.githubusercontent.com/snakers4/silero-vad/57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx
python vad_audio_gate.py
```

On Linux, `python-xlib` (tray icon under X11) is installed automatically via
`requirements.txt`. Depending on the desktop/panel (e.g. GNOME/Wayland), the tray
icon may not be available; the program then runs without a tray icon and minimizes
normally to the taskbar.

### Optional: build a single-file binary with PyInstaller

**Before building**, `models/silero_vad.onnx` must be present (see “Downloading the
model (Silero VAD)”), for example:

```bash
mkdir -p models
curl -L -o models/silero_vad.onnx https://raw.githubusercontent.com/snakers4/silero-vad/57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx
python -m pip install pyinstaller
python -m PyInstaller --noconfirm --clean SileroVADAudioGate.spec
./dist/SileroVADAudioGate
```

On Linux this produces an executable ELF file `dist/SileroVADAudioGate` (without
`.exe`). A Windows `.exe` can only be built on Windows (PyInstaller does not
cross-compile). The application icon is embedded into the EXE from
`assets/icon.ico` on Windows; on Linux the window uses `assets/icon.png`.

### Virtual microphone on Linux (PipeWire/PulseAudio)

Linux does not need VB-CABLE; a virtual microphone can be created with `pactl`
(PipeWire with PulseAudio compatibility or PulseAudio):

```bash
pactl load-module module-null-sink sink_name=vadgate sink_properties=device.description=VADGate
pactl load-module module-remap-source master=vadgate.monitor source_name=vadgate_mic source_properties=device.description="VAD-Gate Mikrofon"
```

In the program, select `VADGate` as the output; other programs select
`VAD-Gate Mikrofon` as the microphone. The modules disappear after a reboot and can
be added to the autostart configuration, for example.

## Usage with VB-CABLE

1. Start the program.
2. **Input (recording source):** select a microphone, line-in or any other recording
   source.
3. **Output (for other programs):** select `CABLE Input (VB-Audio Virtual Cable)`.
   The program detects VB-CABLE and selects it automatically as the preferred output.
4. Click **Start**. The status badge switches to `● SPEECH` (green) when speech is
   detected, otherwise `● SILENCE` (grey).
5. In the target program, select `CABLE Output (VB-Audio Virtual Cable)` as the
   microphone/input. Alternatively, set `CABLE Output` as the default device in
   Windows under *Settings → System → Sound → Input*.

Important: do not mix up the two ends of the cable:

| Program / device | Port used |
|---|---|
| This program | Output = **CABLE Input** (playback) |
| Other programs | Input = **CABLE Output** (recording) |

### Disabling the gate (passthrough)

The **Disable gate** button lets you switch off VAD control – even while the
program is running:

- The input is then forwarded to the output continuously without speech detection
  (bypass, including silence and without pre-roll/hangover).
- The status badge switches to `● PASSTHROUGH` (blue); speech probability and
  input level are still displayed.
- The button then reads **Enable gate**; clicking it enables the gate again.
- The setting persists across stop/start. If the gate is disabled before starting,
  the program starts directly in bypass mode.

### Minimizing to the notification area (tray)

- **Minimizing** moves the window to the notification area (Windows: taskbar
  notification area/system tray); the gate keeps running.
- Clicking the icon (or **“Show window”** in the tray menu) brings the window
  back.
- The tray menu also offers **“Disable gate” / “Enable gate”** and
  **"Quit"**.
- Closing via the **X** exits the program completely (including stopping the gate).
- The application icon is generated with `tools/make_icon.py` and included as
  `assets/icon.ico` (Windows) and `assets/icon.png` (tray, Linux).
- The ICO file contains sizes 16–256 px as BMP/DIB entries (not PNG-compressed),
  because Tk on Windows cannot read PNG entries in ICO files correctly and would
  otherwise use the smallest image for the taskbar. In addition, the program sets
  the window icons itself on Windows at DPI-appropriate sizes (e.g. 48 px at 150 %
  scaling) so that the taskbar, title bar and Alt+Tab are displayed sharply.
- On Linux, the tray icon depends on the desktop/panel; without tray support the
  window minimizes normally to the taskbar.

### Autostart and saved settings

In the **VAD settings** section there is a checkbox:
**"Start automatically when the PC starts (in the notification area; the gate is activated automatically)"**.

- **Enable:** the program starts automatically on the next login – without a
  console window, directly in the notification area (tray). The gate starts
  **automatically** with the last saved settings; VAD control is always active in
  this case (no bypass).
- **Disable:** the autostart entry is removed again.
- **Windows:** entry `SileroVADAudioGate` under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (no administrator required).
  The entry points to the EXE (or to `pythonw.exe` + `vad_audio_gate.py` when
  starting via Python) with the argument `--autostart`. If the EXE or folder is
  moved, toggle the autostart checkbox off and on again so the entry points to the
  new path.
- **Linux:** `~/.config/autostart/silero-vad-audio-gate.desktop` is created or
  removed.

**Saved settings:** input device, output device, speech threshold, pre-roll,
hangover and the bypass state (“Disable gate”) are saved on every change and
on exit:

- Windows: `%LOCALAPPDATA%\SileroVADAudioGate\config.json`
- Linux: `~/.local/share/SileroVADAudioGate/config.json`

On a normal start these values are loaded again (including the bypass state); on
autostart the gate is additionally started automatically. If a saved device is
missing during autostart (e.g. a USB microphone is not ready yet), the program
retries starting for a few seconds and then shows the window with an error
message. On Windows, autostart can also be viewed/disabled in Task Manager under
“Startup apps”. For tests/portable use, the data folder (configuration and model
fallback) can be redirected via the environment variable
`SILERO_VAD_AUDIO_GATE_DATA_DIR`.

### Alternatives to VB-CABLE

The program works with any virtual audio cable that appears in Windows as a
playback/recording pair. The output list is not tied to VB-CABLE.

- **UnitraMic** (open source, MIT, Microsoft attestation-signed):
  <https://github.com/unitra-ai/Unitra.Mic.Driver/releases> – provides
  `Unitra Speaker` (playback) and `Unitra Microphone` (recording). Select
  `Unitra Speaker` as the output; other programs use `Unitra Microphone` as the
  microphone. The signed driver package (`UnitraMic-signed-x64.zip`, Windows 10
  19041+ / Windows 11 x64) is installed once as administrator (e.g. Device Manager
  → Action → Add legacy hardware → “Have Disk” and select `VirtualAudioDriver.inf`).
- **VoiceMeeter** (if installed): the selected input (e.g. `Voicemeeter Input` /
  `Voicemeeter AUX Input`) must be routed to a bus (A1–A5 or B1–B3) in VoiceMeeter.
  Other programs then select the corresponding `Voicemeeter Out …` input as the
  microphone. The program prefers `Voicemeeter … Input` automatically when no other
  virtual cable is found.

Without an installed virtual audio driver, Windows cannot provide a new microphone
for other programs; in that case the output can only go to a normal playback
device (e.g. speakers/headphones).

## How it works

```
Input ──► 10 ms blocks ──► optional DPDFNet noise suppression (mono, model rate)
                               │
                               ├─► VAD branch: resample to 16 kHz mono
                               │              └─► Silero VAD (512 samples = 32 ms)
                               │                    └─► hysteresis + hangover
                               └─► Gate: speech active?  yes ─► output (incl. pre-roll buffer)
                                                          no  ─► nothing (output writes 0.0)
```

- Audio is processed in 10 ms blocks (input and output). The VAD runs on 16 kHz mono
  and returns a speech probability every 32 ms.
- **Noise suppression (optional):** when enabled, DPDFNet runs **before the VAD** on
  the mono signal. The VAD therefore sees the denoised audio, and the denoised audio
  is what gets gated and forwarded. It is controlled by its own checkbox and stays
  active independently of the gate (also with “Disable gate” / passthrough). The
  denoiser adds about 40 ms of algorithmic delay; stereo input is downmixed to mono
  and the denoised signal is output on all output channels.
- **Speech threshold** (default `0.50`): “speech” starts at this value. A lower
  threshold (`threshold − 0.15`) applies for ending speech so short pauses do not
  make detection flicker.
- **Hangover** (default `300 ms`): after the last speech frame, audio continues to
  be forwarded for this long so that sentence endings and short pauses are not cut
  off.
- **Pre-roll max.** (default `250 ms`): up to 250 ms of audio is buffered so word
  beginnings are not lost. When the gate opens, playback backs up **adaptively**
  only as far as needed since the first weak speech hint (candidate threshold =
  40 % of the speech threshold, at least 0.08) – typically 80–120 ms. The configured
  pre-roll is the upper bound. With `Pre-roll max. = 0` latency is lowest (only VAD
  detection + about 60 ms), but word beginnings may be cut off.
- Between speech passages, the program outputs silence (the output stream stays
  active). Silence between sentences is therefore removed; that is the purpose of
  the gate.
- Apart from the optional noise suppression, audio is not modified in the gate
  section (no gain, no noise gating, no filtering). Only when necessary:
  - **Channel count:** mono input is placed on both output channels; stereo stays
    stereo; for mono output, the channels are averaged. With noise suppression
    enabled, the mono-denoised signal is placed on all output channels.
  - **Sample rate:** if input and output rates differ (e.g. webcam 16 kHz → cable
    48 kHz), the output is resampled with `soxr` in high quality. At equal rates,
    no resampling takes place.
- Everything runs locally and offline (once the models are available). No audio
  data is stored or transmitted.

## Noise suppression (DPDFNet)

An optional noise suppressor based on **DPDFNet** (Ceva-IP) can be enabled with
the checkbox **“Noise suppression (DPDFNet, before VAD)”**. The model is selected
in the dropdown next to it. The suppressor runs **before the VAD/gate**, so the
gate sees denoised audio and the denoised signal is what reaches the output. It
is a separate switch: **“Disable gate”** does not turn it off.

| Selection | Model ID | Native rate | ONNX size | Notes |
|---|---|---|---|---|
| `DPDFNet-2 (48 kHz)` *(default)* | `dpdfnet2_48khz_hr` | 48 kHz | ~10.5 MB | Full-band, good quality/CPU balance |
| `DPDFNet-8 (48 kHz)` | `dpdfnet8_48khz_hr` | 48 kHz | ~14.9 MB | Full-band, highest quality, higher CPU load |
| `DPDFNet Baseline (16 kHz)` | `baseline` | 16 kHz | ~8.7 MB | Fastest 16 kHz model |
| `DPDFNet-2 (16 kHz)` | `dpdfnet2` | 16 kHz | ~10.2 MB | Balanced 16 kHz model |
| `DPDFNet-4 (16 kHz)` | `dpdfnet4` | 16 kHz | ~11.6 MB | Higher-quality 16 kHz model |
| `DPDFNet-8 (16 kHz)` | `dpdfnet8` | 16 kHz | ~14.5 MB | Highest-quality 16 kHz model |

- **Download:** the models are **not** part of the repository (see `.gitignore`).
  When noise suppression is enabled for the first time, the selected model is
  downloaded automatically to
  `%LOCALAPPDATA%\SileroVADAudioGate\models\dpdfnet\` (Linux:
  `~/.local/share/SileroVADAudioGate/models/dpdfnet/`) and verified (file size and
  SHA-256). Manual download: `https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/<file>.onnx`
  (e.g. `dpdfnet2_48khz_hr.onnx`) into that folder.
- **Sample rates:** the 48 kHz HR models process full-band audio directly. The
  16 kHz models resample the input to 16 kHz and back, so frequencies above 8 kHz
  are not present in the output (fine for voice chat, not full-band).
- **Latency:** the streaming frontend adds about **40 ms** (20 ms window + hop).
  This is added to the gate latency while noise suppression is enabled.
- **CPU:** measured on this machine (single core, 48 kHz, one stream): DPDFNet-2
  48 kHz ≈ 0.15× real time (≈ 15 % of one core), DPDFNet-8 48 kHz ≈ 0.38×,
  DPDFNet-4 16 kHz ≈ 0.17×. If audio drops out, choose a smaller model.
- **Mono:** DPDFNet processes one channel; stereo input is downmixed to mono and
  the denoised mono signal is written to all output channels.
- The model and variant can only be changed while the program is stopped (like
  the other settings).

## Settings

| Setting | Default | Meaning |
|---|---|---|
| Speech threshold | 0.50 | 0.01–0.99. Lower = more sensitive (more false triggers with noise), higher = stricter. |
| Pre-roll max. | 250 ms | 0–2000 ms. Upper bound for the adaptive pre-roll buffer; protects word beginnings. Smaller = less latency (0 = maximum latency reduction, word beginnings may be cut off). |
| Hangover | 300 ms | 0–2000 ms. Keeps the gate open after the last speech, protects sentence endings; does not increase runtime latency. |
| Noise suppression | off | Enables DPDFNet noise suppression before the VAD/gate (independent of “Disable gate”). |
| Noise suppression model | DPDFNet-2 (48 kHz) | DPDFNet variant (see table above); downloaded automatically if missing. |

The settings can only be changed while the program is stopped.

## Understanding and reducing latency

The audible delay is made up of several sections. Measured reference values on
Windows 11, 48 kHz, VB-CABLE with default settings:

| Section | Typical latency | Adjustment |
|---|---|---|
| DPDFNet noise suppression (optional) | about 0.04 s (20 ms window + hop) | disable noise suppression if not needed |
| VAD gate incl. adaptive pre-roll | about 0.08–0.12 s (with pre-roll max. 250 ms; without pre-roll about 0.06 s) | lower “Pre-roll max.” (e.g. 80–100 ms) |
| WASAPI streams (input + output, shared mode) | about 2 × 22 ms | little; `latency='low'` is already the minimum here |
| VB-CABLE (default latency 7168 samples) | about 0.10–0.15 s | lower in the VB-CABLE Control Panel (biggest gain) |
| Target program (capture buffer, jitter buffer, noise suppression/AGC) | about 0.02–0.3 s or more depending on the app | use smaller buffers in the target app, disable effects for testing |

**Hangover** only extends the end of a speech passage, not the latency. In bypass
mode (“Disable gate”), the pre-roll is eliminated; streams and cable remain.

### Lowering VB-CABLE latency

1. Start `C:\Program Files\VB\CABLE\VBCABLE_ControlPanel.exe`.
2. Set **Latency** (not to be confused with “Max Latency”) to a smaller value, e.g.
   `3x 512 smp` (1536 samples ≈ 32 ms at 48 kHz) or `3x 1024 smp` (3072 samples
   ≈ 64 ms). Leave the internal sample rate at `48000 Hz`.
3. Watch the statistics: if the buffer counters stay without red markings and there
   are no dropouts, the value is fine. On warnings/dropouts, choose the next higher
   level (e.g. `3x 2048` or back to `7168`).
4. According to VB-Audio, changing “Max Latency” requires a reboot; the current
   latency can be changed directly in the Control Panel. The internal buffer must
   be at least `3 × largest buffer of the participating applications` – if the
   target program uses large buffers, set it higher accordingly.

### Check the target application

Quite often a large part of the delay comes from the program that records
`CABLE Output` (e.g. jitter buffer, noise suppression, echo cancellation or an
additional monitor/loopback path). Test with a lean recorder (WASAPI, small buffer,
no effects) to compare. If the input sample rate in the target program is 48 kHz
and the internal VB-CABLE sample rate is also 48 kHz, no additional conversion
takes place.

## Troubleshooting

- **“Unsupported sample rate” / “Invalid sample rate”:** Some devices only support
  certain rates in WASAPI shared mode (e.g. a webcam only 16 kHz). The program
  automatically selects a suitable rate; if that fails, set a supported format for
  the device in the Windows sound settings or choose another device.
- **No input level reading:** In *Windows Settings → Privacy → Microphone*, allow
  access for desktop apps; check the level; if necessary disable “Exclusive mode”
  in the device properties. With headsets, sometimes select the correct microphone
  (headset vs. microphone array).
- **Other programs hear nothing:** Check whether the target program really uses
  `CABLE Output` as its input and whether the level arrives there. Check the Windows
  volume mixer for the program. In this program, the output must be `CABLE Input`.
- **Delay (about 1 s):** See “Understanding and reducing latency”. The biggest
  levers are the VB-CABLE latency in the Control Panel (default ≈ 0.15 s), the
  pre-roll max. (default 250 ms; adaptively usually 80–120 ms is used) and the
  buffers/effects in the target program. Hangover does not increase latency.
- **Clipped word beginnings:** Increase pre-roll max. (e.g. 300–350 ms) and/or
  hangover.
- **Gate triggers too often on noise:** Increase the speech threshold (e.g. 0.65).
- **Gate triggers too rarely / quiet speech:** Lower the speech threshold (e.g.
  0.35) and increase the input level in Windows.
- **Crackling or dropouts:** Bluetooth headsets in “hands-free” mode often have low
  quality; use USB/analog devices or 48 kHz devices. With Voicemeeter, check that it
  is running and the bus is routed.
- **Message “An audio stream ended unexpectedly” (audio stream ended
  unexpectedly):** The device was disconnected or taken over by another program in
  exclusive mode. Start again.
- **No virtual cable in the output list:** The program also works with normal
  outputs (e.g. speakers). To provide a microphone for other programs, install
  VB-CABLE and then click “Refresh devices” (refresh devices).
- **Noise suppression model cannot be downloaded:** Check the internet connection
  or download the ONNX file manually from
  `https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/<file>.onnx` and place
  it in `%LOCALAPPDATA%\SileroVADAudioGate\models\dpdfnet\` (the exact path is
  shown in the error message).
- **Dropouts / high CPU with noise suppression:** Choose `DPDFNet-2 (48 kHz)` or
  `DPDFNet Baseline (16 kHz)` instead of `DPDFNet-8`; DPDFNet-8 needs about 2.5×
  the CPU of DPDFNet-2 at 48 kHz.
- **Noise suppression seems to do nothing:** It is independent of “Disable gate”;
  check the checkbox “Noise suppression (DPDFNet, before VAD)” and the status line
  (it shows the active model while running). The 16 kHz models remove frequencies
  above 8 kHz – use a 48 kHz HR model for full-band audio.

## Files

| File | Purpose |
|---|---|
| `dist\SileroVADAudioGate.exe` | Build output (not in Git, see `.gitignore`) – standalone Windows EXE, created with `build_exe.bat` |
| `vad_audio_gate.py` | Program (GUI + audio engine), also the source for the EXE |
| `SileroVADAudioGate.spec` | PyInstaller spec (model, icons, DLLs, excludes) |
| `build_exe.bat` | Builds the Windows EXE (`dist\SileroVADAudioGate.exe`); downloads missing model automatically |
| `requirements.txt` | Python packages: `sounddevice`, `numpy`, `onnxruntime`, `soxr`, `pystray`, `Pillow` (Linux: `python-xlib`) |
| `start.bat` | Starts the source version on Windows; creates a Python environment if needed |
| `assets\icon.ico`, `assets\icon.png` | Application icon for EXE/window/taskbar and tray/Linux |
| `tools\make_icon.py` | Regenerates the icon files (requires Pillow) |
| `models/silero_vad.onnx` | Silero VAD model (v6.3, ONNX) – **not in Git** (see `.gitignore`); download before building or let the app fetch it automatically (see “Downloading the model”) |
| `third_party\dpdfnet\LICENSE` | Apache-2.0 license of DPDFNet / dpdfnet (noise suppression) |
| `%LOCALAPPDATA%\SileroVADAudioGate\models\dpdfnet\*.onnx` | DPDFNet noise suppression models – **not in Git**; downloaded automatically on first use of a variant |
| `README.md`, `README_de.md` | English and German documentation |
| `LICENSE` | MIT license for this project |
| `.gitignore` | Ignores virtual environments, caches and build outputs (`dist/`, `build/`), among other things |

## Origin and licenses

- **Silero VAD** – <https://github.com/snakers4/silero-vad>, MIT license.
  The ONNX model comes from this repository (`src/silero_vad/data/silero_vad.onnx`,
  commit `57053ec…`, v6.3) and is not in Git (see “Downloading the model (Silero
  VAD)”). If the file is missing, the program downloads it from there on startup;
  for a build it must be present at `models/silero_vad.onnx` beforehand.
- **DPDFNet** (noise suppression) – <https://github.com/ceva-ip/DPDFNet>,
  models on <https://huggingface.co/Ceva-IP/DPDFNet>, **Apache-2.0** (Ceva-IP).
  The ONNX models are not in Git; they are downloaded on demand. The streaming
  STFT frontend in `vad_audio_gate.py` (`DPDFNetDenoiser`) is adapted from the
  `dpdfnet` Python package 0.6.0 (Apache-2.0); the license text is in
  [`third_party/dpdfnet/LICENSE`](third_party/dpdfnet/LICENSE).
- `sounddevice` (MIT), `numpy` (BSD-3-Clause), `onnxruntime` (MIT),
  `soxr` (LGPL-2.1-or-later), `pystray` (LGPL-3.0), `Pillow` (MIT-CMU),
  `python-xlib` (LGPL-2.1, Linux only) – their respective licenses apply.
- The application icon was created for this project with `tools/make_icon.py`.

## License

The project's own source code, documentation and project assets (including
`vad_audio_gate.py`, `tools/make_icon.py`, `assets/icon.*`, `README.md`,
`README_de.md`, `SileroVADAudioGate.spec`) are released under the **MIT License** –
see [`LICENSE`](LICENSE).

The third-party components used or bundled in an EXE built with `build_exe.bat`
(Silero VAD model, DPDFNet models and adapted streaming frontend, `sounddevice`,
`numpy`, `onnxruntime`, `soxr`, `pystray`, `Pillow`, `python-xlib`, PyInstaller
runtime) remain under their own licenses (see above). The MIT license of this
project does not replace them; when redistributing the EXE, the terms of the
third-party components must also be observed.

## Legal notice

The program processes and forwards audio content. If voices of third parties are
recorded or forwarded, applicable data protection and media laws must be observed
(e.g. consent of the persons concerned).

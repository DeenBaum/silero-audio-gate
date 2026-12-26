# Silero VAD Audio-Gate

<p align="center">
  <img src="assets/icon.png" alt="Application icon: microphone with sound waves" width="160">
</p>

<p align="center">
  <a href="README.md">English</a> | <a href="README_de.md">Deutsch</a>
</p>

A Rust program with a graphical user interface (egui/eframe) that captures a
selectable audio input and forwards it to an output **only when Silero VAD
currently detects speech**. During silence, the program writes digital silence to
the output.

The output is typically a **virtual audio cable** (e.g. VB-CABLE). Other programs
(Zoom, Discord, OBS, games, recording software, …) can then select the cable's
recording side as a microphone – they hear only speech, not the silence in between.

The repository contains the Rust source code. Audio input/output uses `cpal`,
Silero VAD (and optional DPDFNet noise suppression) run locally through ONNX
Runtime (`ort`), and resampling uses `rubato`.

![Silero VAD Audio-Gate screenshot](assets/screenshot.png)

> **Note:** This program (code and documentation) was created with AI.
> The author mainly uses it as an add-on to TeamSpeak 6.
> The program was originally tested on Windows only; it builds and passes its
> tests on Linux. The Linux audio path has been verified on Linux Mint
> (X11/Cinnamon with PipeWire/PulseAudio); an ALSA fallback is available. The user
> interface is in English.

## Requirements

- A recent stable Rust toolchain with edition 2024 support (Rust 1.85 or newer)
  and Cargo.
- Windows 10/11 (64-bit) or Linux.
- For the virtual microphone output: a virtual audio cable, e.g. **VB-CABLE**
  (<https://vb-audio.com/Cable/>) or **VoiceMeeter**
  (<https://vb-audio.com/Voicemeeter/>). Installing an audio driver usually
  requires administrator rights and possibly a reboot.
- On Linux, the usual build dependencies for `cpal`/ALSA and `eframe` (X11/Wayland/
  OpenGL), for example on Debian/Ubuntu: `build-essential pkg-config
  libasound2-dev libgl1-mesa-dev libx11-dev libxkbcommon-dev libwayland-dev`.
  ONNX Runtime binaries are downloaded automatically during the Cargo build by
  the `ort` crate.

> **Why a virtual cable?** Windows does not allow normal programs to create a new
> audio input (a “microphone”) themselves – that requires an audio driver. The
> program therefore outputs to the playback side of such a cable; other programs
> use the recording side as their microphone.

## Building and running (Rust)

```bash
cargo build --release
```

Start the binary:

```bash
# Linux
./target/release/silero-audio-gate

# Windows (PowerShell or cmd)
target\release\silero-audio-gate.exe
```

Alternatively, build and run in one step:

```bash
cargo run --release
```

Command-line option:

- `--autostart`: starts hidden in the notification area (normally used by the
  autostart entry).

Install VB-CABLE (if not already present) and reboot the PC if necessary before
using a virtual microphone output.

### Linux virtual microphone (PipeWire/PulseAudio)

Linux does not need VB-CABLE. On startup, the program automatically creates a
virtual microphone via `pactl` (PipeWire with PulseAudio compatibility or
PulseAudio) when `pactl` and the audio server are available:

- `VADGate`: output/playback sink
- `VAD-Gate Mikrofon`: recording source for other programs

The program prefers `VADGate` as the output when it is available; other programs
select `VAD-Gate Mikrofon` as the microphone. The modules are unloaded again when
the program exits. If `pactl` is missing or the modules cannot be created, the
program still starts and shows a note in the **Audio devices** card. Existing
modules with these names are reused and also unloaded on exit.

Manual fallback (for example if the virtual microphone was not created
automatically):

```bash
pactl load-module module-null-sink sink_name=vadgate sink_properties=device.description=VADGate
pactl load-module module-remap-source master=vadgate.monitor source_name=vadgate_mic "source_properties='device.description=\"VAD-Gate Mikrofon\"'"
```

To remove leftover modules after a crash or manually loaded ones without
rebooting, list the loaded modules and unload the `module-remap-source` and
`module-null-sink` entries by their IDs (unload the remap source first):

```bash
pactl list short modules | grep -E 'module-(null-sink|remap-source)'
pactl unload-module <ID of module-remap-source>
pactl unload-module <ID of module-null-sink>
```

Or unload both in one step:

```bash
pactl list short modules | awk '$2 == "module-remap-source" || $2 == "module-null-sink" { print $1 }' | xargs -r -n1 pactl unload-module
```

If the manual `pactl` commands were added to autostart, remove them there as
well; the program manages the modules itself.

## Downloading the model (Silero VAD)

The ONNX model (`models/silero_vad.onnx`, about 2.2 MB) is **not in the
repository** because of `.gitignore`. The Rust binary checks for the model on
startup and **automatically downloads it if it is missing**. It looks in the
data folder (`<data folder>/models/silero_vad.onnx`), next to the executable and
in the current working directory (`models/silero_vad.onnx`). If no file is found,
it downloads the model into the data folder's `models/` directory.

The data folder defaults to the directory containing the executable (when
running via `cargo run --release`, that is `target/release/`). It can be
redirected with the environment variable `SILERO_VAD_AUDIO_GATE_DATA_DIR`.

You can also place the file manually in the project folder before starting; the
working-directory lookup will find it:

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

## Usage with VB-CABLE

1. Start the program.
2. **Audio devices → Input (recording source):** select a microphone, line-in or
   any other recording source.
3. **Audio devices → Output (for other programs):** select
   `CABLE Input (VB-Audio Virtual Cable)`. The program detects VB-CABLE and selects
   it automatically as the preferred output. The **Refresh** button re-enumerates
   the available devices.
4. Click **Start**. The **Live monitor** card displays the current speech
   probability with a meter, an input level meter and an output level meter. The
   threshold marker on the speech probability meter can be dragged directly with
   the mouse (the cursor changes to a pointing hand over the marker) to adjust the
   speech threshold, also while the program is running.
5. In the target program, select `CABLE Output (VB-Audio Virtual Cable)` as the
   microphone/input. Alternatively, set `CABLE Output` as the default device in
   Windows under *Settings → System → Sound → Input*.

Important: do not mix up the two ends of the cable:

| Program / device | Port used |
|---|---|
| This program | Output = **CABLE Input** (playback) |
| Other programs | Input = **CABLE Output** (recording) |

### Voice detection / passthrough

The **Voice Detection** toggle at the top of the window switches VAD control on or
off – even while the program is running:

- When switched off, the input is forwarded to the output continuously without
  speech detection (bypass, including silence and without pre-roll/hangover).
- In bypass mode, the input is forwarded continuously without speech detection;
  speech probability and input level are still displayed.
- Switching it on enables the gate again.
- The setting persists across stop/start and restarts. If voice detection is
  disabled before starting, the program starts directly in bypass mode. In
  autostart mode the gate is always active (bypass is turned off).

### Notification area (tray)

- The program creates a tray icon when the desktop supports it. The tray menu
  offers **“Show window”**, **“Disable gate” / “Enable gate”** and **“Quit”**.
- Clicking the tray icon also brings the window back to the front.
- Minimizing hides the window in the notification area (tray) when a tray icon is
  available and the gate keeps running; use **Show window** or click the tray icon
  to restore it. Without tray support, minimizing keeps the window in the taskbar.
- Closing via the **X** exits the program completely (including stopping the gate).
- The application icon is embedded from `assets/icon.png` (window and tray).
- On Linux, the tray icon depends on the desktop/panel; without tray support the
  program runs without a tray icon.

### Autostart and saved settings

At the top right there is an **Autostart** checkbox (tooltip:
“Start automatically when the PC starts (in the notification area; the gate is
activated automatically)”).

- **Enable:** the program starts automatically on the next login – directly in the
  notification area (tray). The gate starts **automatically** with the last saved
  settings; VAD control is always active in this case (no bypass).
- **Disable:** the autostart entry is removed again.
- **Windows:** entry `SileroVADAudioGate` under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (no administrator required).
  The entry points to the built executable with the argument `--autostart`. If the
  executable or folder is moved, toggle the autostart checkbox off and on again so
  the entry points to the new path.
- **Linux:** `~/.config/autostart/silero-vad-audio-gate.desktop` is created or
  removed, with `Exec=<path to executable> --autostart`.

**Saved settings:** input device, output device, speech threshold, pre-roll,
hangover, the bypass state (“Disable gate”), and the noise suppression settings
are saved on every change and on exit in `config.json` inside the data folder:

- Default: next to the executable (for a `cargo run --release` build:
  `target/release/config.json`).
- Override: set `SILERO_VAD_AUDIO_GATE_DATA_DIR` to the desired directory
  (configuration and downloaded models/fallback live there).

On a normal start these values are loaded again (including the bypass state); on
autostart the gate is additionally started automatically. If the model is still
being prepared or a saved device is missing during autostart (e.g. a USB
microphone is not ready yet), the program retries for a few seconds. On Windows,
autostart can also be viewed/disabled in Task Manager under “Startup apps”.

### Alternatives to VB-CABLE

The program works with any virtual audio cable that appears in Windows as a
playback/recording pair. The output list is not tied to VB-CABLE; the program
prefers VB-CABLE, then UnitraMic, then VoiceMeeter inputs.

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
  microphone.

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
    48 kHz), the output is resampled with `rubato` (high-quality sinc) in high
    quality. At equal rates, no resampling takes place.
- Everything runs locally and offline (once the models are available). No audio
  data is stored or transmitted.

## Noise suppression (DPDFNet)

An optional noise suppressor based on **DPDFNet** (Ceva-IP) can be switched on or
off with the **Noise Suppression** toggle at the top of the window – also while
the program is running. The model is selected in **VAD settings**. The suppressor
runs **before the VAD/gate**, so the gate sees denoised audio and the denoised
signal is what reaches the output. It is a separate switch: **Voice Detection**
does not turn it off.

| Selection | Model ID | Native rate | ONNX size | Notes |
|---|---|---|---|---|
| `DPDFNet-2 (48 kHz)` | `dpdfnet2_48khz_hr` | 48 kHz | ~10.5 MB | Full-band, good quality/CPU balance |
| `DPDFNet-8 (48 kHz)` *(default)* | `dpdfnet8_48khz_hr` | 48 kHz | ~14.9 MB | Full-band, highest quality, higher CPU load |
| `DPDFNet Baseline (16 kHz)` | `baseline` | 16 kHz | ~8.7 MB | Fastest 16 kHz model |
| `DPDFNet-2 (16 kHz)` | `dpdfnet2` | 16 kHz | ~10.2 MB | Balanced 16 kHz model |
| `DPDFNet-4 (16 kHz)` | `dpdfnet4` | 16 kHz | ~11.6 MB | Higher-quality 16 kHz model |
| `DPDFNet-8 (16 kHz)` | `dpdfnet8` | 16 kHz | ~14.5 MB | Highest-quality 16 kHz model |

- **Download:** the models are **not** part of the repository (see `.gitignore`).
  When noise suppression is started for the first time, the selected model is
  downloaded automatically to `<data folder>/models/dpdfnet/` (default: `models/dpdfnet/`
  next to the executable) and verified (file size and SHA-256), with up to three
  attempts. Manual download: `https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/<file>.onnx`
  (e.g. `dpdfnet2_48khz_hr.onnx`) into that folder (or into `models/dpdfnet/` in
  the project folder, which is also checked).
- **Sample rates:** the 48 kHz HR models process full-band audio directly. The
  16 kHz models resample the input to 16 kHz and back, so frequencies above 8 kHz
  are not present in the output (fine for voice chat, not full-band).
- **Latency:** the streaming frontend adds about **40 ms** (20 ms window + hop).
  This is added to the gate latency while noise suppression is enabled.
- **CPU:** reference values for one core at 48 kHz with one stream: DPDFNet-2
  48 kHz ≈ 0.15× real time, DPDFNet-8 48 kHz ≈ 0.38×, DPDFNet-4 16 kHz ≈ 0.17×.
  If audio drops out, choose a smaller model.
- **Mono:** DPDFNet processes one channel; stereo input is downmixed to mono and
  the denoised mono signal is written to all output channels.
- The model and variant can only be changed while the program is stopped (like
  the other VAD settings). The **Noise Suppression** toggle itself works while
  running; if the selected model is missing, it is downloaded on demand.

## Settings

| Setting | Default | Meaning |
|---|---|---|
| Speech threshold | 0.50 | 0.01–0.99. Lower = more sensitive (more false triggers with noise), higher = stricter. |
| Pre-roll max. | 250 ms | 0–2000 ms. Upper bound for the adaptive pre-roll buffer; protects word beginnings. Smaller = less latency (0 = maximum latency reduction, word beginnings may be cut off). |
| Hangover | 300 ms | 0–2000 ms. Keeps the gate open after the last speech, protects sentence endings; does not increase runtime latency. |
| Noise suppression | on | Enables DPDFNet noise suppression before the VAD/gate (independent of “Disable gate”). |
| Noise suppression model | DPDFNet-8 (48 kHz) | DPDFNet variant (see table above); downloaded automatically if missing. |

Device selection, pre-roll, hangover and the noise suppression model can only be
changed while the program is stopped. The speech threshold can also be changed
while running by dragging the marker on the speech probability meter. The **Voice
Detection** and **Noise Suppression** toggles at the top and the autostart
checkbox can be changed at any time.

## Understanding and reducing latency

The audible delay is made up of several sections. Measured reference values on
Windows 11, 48 kHz, VB-CABLE with default settings:

| Section | Typical latency | Adjustment |
|---|---|---|
| DPDFNet noise suppression (optional) | about 0.04 s (20 ms window + hop) | disable noise suppression if not needed |
| VAD gate incl. adaptive pre-roll | about 0.08–0.12 s (with pre-roll max. 250 ms; without pre-roll about 0.06 s) | lower “Pre-roll max.” (e.g. 80–100 ms) |
| Shared-mode audio streams (input + output) | about 2 × 20–25 ms | little; buffer size is chosen automatically |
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

- **“The device does not support 32-bit float audio streams in shared mode” /
  “No supported sample rate was found”:** Some devices only support certain
  formats/rates in shared mode. The program automatically tries suitable channels
  and rates; if that fails, set a supported format for the device in the Windows
  sound settings or choose another device.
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
- **Audio stream error / “Stopped due to an audio error”:** The device was
  disconnected or taken over by another program in exclusive mode. Check the error
  message and start again.
- **No virtual cable in the output list:** The program also works with normal
  outputs (e.g. speakers). To provide a microphone for other programs, install
  VB-CABLE and then click **Refresh** (refresh devices).
- **Noise suppression model cannot be downloaded:** Check the internet connection
  or download the ONNX file manually from
  `https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/<file>.onnx` and place
  it in `<data folder>/models/dpdfnet/` (the exact path is shown in the error
  message).
- **Dropouts / high CPU with noise suppression:** Choose `DPDFNet-2 (48 kHz)` or
  `DPDFNet Baseline (16 kHz)` instead of `DPDFNet-8`; DPDFNet-8 needs about 2.5×
  the CPU of DPDFNet-2 at 48 kHz.
- **Noise suppression seems to do nothing:** It is independent of **Voice
  Detection**; check the **Noise Suppression** toggle at the top and the status
  line (it shows the active model while running). The 16 kHz models remove
  frequencies above 8 kHz – use a 48 kHz HR model for full-band audio.

## Files

| File | Purpose |
|---|---|
| `Cargo.toml`, `Cargo.lock` | Rust package manifest and locked dependency versions |
| `src/main.rs` | Entry point, window setup, `--autostart` flag |
| `src/app.rs` | egui user interface and application state |
| `src/audio.rs` | `cpal` device enumeration and audio streams |
| `src/gate.rs` | Gate logic, pre-roll/hangover and audio processing pipeline |
| `src/vad.rs`, `src/onnx.rs` | Silero VAD inference via ONNX Runtime (`ort`) |
| `src/denoise.rs` | Optional DPDFNet noise suppression frontend |
| `src/resample.rs` | Streaming resampler (`rubato`) |
| `src/model.rs` | Model discovery, download and verification |
| `src/config.rs` | Settings persistence (`config.json`) |
| `src/tray.rs`, `src/autostart.rs` | Tray icon and autostart integration |
| `assets/icon.png`, `assets/icon.ico` | Application icons (Rust embeds `icon.png` in window and tray) |
| `assets/screenshot.png` | Screenshot of the user interface (used in this README) |
| `models/silero_vad.onnx` | Silero VAD model (v6.3, ONNX) – **not in Git** (see `.gitignore`); downloaded automatically by the Rust binary if missing (see “Downloading the model”) |
| `<data folder>/models/dpdfnet/*.onnx` | DPDFNet noise suppression models – **not in Git**; downloaded automatically on first use of a variant |
| `README.md`, `README_de.md` | English and German documentation |
| `LICENSE` | MIT license for this project |
| `.gitignore` | Ignores build outputs, caches, logs and model files |

## Origin and licenses

- **Silero VAD** – <https://github.com/snakers4/silero-vad>, MIT license.
  The ONNX model comes from this repository (`src/silero_vad/data/silero_vad.onnx`,
  commit `57053ec…`, v6.3) and is not in Git (see “Downloading the model (Silero
  VAD)”). If the file is missing, the Rust binary downloads it on startup.
- **DPDFNet** (noise suppression) – <https://github.com/ceva-ip/DPDFNet>,
  models on <https://huggingface.co/Ceva-IP/DPDFNet>, **Apache-2.0** (Ceva-IP).
  The ONNX models are not in Git; they are downloaded on demand. The streaming
  STFT frontend in `src/denoise.rs` follows the `DPDFNetDenoiser` implementation
  from the upstream `dpdfnet` package 0.6.0 (Apache-2.0).
- Rust crates used by the project (among others `eframe`/`egui`, `cpal`, `ort`,
  `rubato`, `rustfft`, `ureq`, `sha2`, `serde`/`serde_json`, `image`,
  `tray-icon`, `crossbeam-channel`/`crossbeam-queue`) are used under their
  respective licenses; see `Cargo.lock` and the crates' license metadata.
- The application icon assets `assets/icon.png` and `assets/icon.ico` belong to
  this project.

## License

The project's own source code, documentation and project assets (including the
Rust source under `src/`, `assets/icon.*`, `README.md` and `README_de.md`) are
released under the **MIT License** – see [`LICENSE`](LICENSE).

The third-party components and models (Silero VAD model, DPDFNet models and
adapted streaming frontend, Rust crates, Rust ONNX Runtime binaries) remain under
their own licenses (see above). The MIT license of this project does not replace
them; when redistributing binaries or models, the terms of the third-party
components must also be observed.

## Legal notice

The program processes and forwards audio content. If voices of third parties are
recorded or forwarded, applicable data protection and media laws must be observed
(e.g. consent of the persons concerned).

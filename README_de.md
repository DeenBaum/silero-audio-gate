# Silero VAD Audio-Gate

<p align="center">
  <img src="assets/icon.png" alt="Programmsymbol: Mikrofon mit Schallwellen" width="160">
</p>

<p align="center">
  <a href="README_de.md">Deutsch</a> | <a href="README.md">English</a>
</p>

Ein Python-Programm mit grafischer Oberfläche, das einen wählbaren Audio-Eingang
erfasst und **nur dann** an einen Ausgang weitergibt, wenn **Silero VAD** gerade
Sprache erkennt. Bei Stille schreibt das Programm digitale Stille auf den Ausgang.

Als Ausgang wird typischerweise ein **virtuelles Audiokabel** (z. B. VB-CABLE)
verwendet. Andere Programme (Zoom, Discord, OBS, Spiele, Aufnahmeprogramme, …)
können dann die Aufnahmeseite dieses Kabels als Mikrofon auswählen – sie hören
also nur die Sprache, nicht die Stille dazwischen.

Das Repository enthält den Quellcode. Eine fertige Windows-EXE ist **nicht** im
Git eingecheckt (`dist/` steht in `.gitignore`); sie kann jederzeit lokal mit
`build_exe.bat` gebaut werden.

> **Hinweis:** Dieses Programm (Code und Dokumentation) wurde mit KI erstellt.
> Der Autor nutzt es hauptsächlich als Ergänzung zu TeamSpeak 6.
> Das Programm wurde bisher **nur unter Windows getestet**; die Linux-Anleitung
> ist nicht auf einem Linux-System verifiziert. Die Benutzeroberfläche ist auf Englisch.

## Windows-EXE bauen (optional, ohne Python auf dem Zielrechner)

Im Git-Repository liegt **keine EXE**. Die eigenständige EXE wird lokal aus dem
Quellcode gebaut:

1. `build_exe.bat` doppelklicken. Es legt bei Bedarf eine Build-Umgebung an,
   installiert PyInstaller, lädt `models/silero_vad.onnx` automatisch herunter,
   falls die Datei fehlt (siehe „Modell herunterladen (Silero VAD)“), und baut
   `dist\SileroVADAudioGate.exe` anhand von `SileroVADAudioGate.spec`.
2. Das Ergebnis liegt unter `dist\SileroVADAudioGate.exe` (nur lokal, nicht im
   Git). Zum Veröffentlichen die EXE z. B. an ein GitHub-Release anhängen, nicht
   ins Repository legen.

Eigenschaften der so gebauten EXE:

- Einfach doppelklicken – auf dem Zielrechner wird **kein Python** benötigt.
- Die EXE enthält Python, die Programmelemente (Tk-Oberfläche, `sounddevice` mit
  PortAudio, `onnxruntime`, `soxr`, `numpy`, `pystray`, `Pillow`), die
  MSVC-Runtime, das Silero-VAD-Modell und das Programmsymbol. Beim Start entpackt
  sie sich in ein temporäres Verzeichnis (erster Start ca. 1–2 s, danach meist schneller).
- Es öffnet sich **kein Konsolenfenster** (`--windowed`); die EXE trägt das
  Programmsymbol aus `assets/icon.ico` (Fenster, Taskleiste und Infobereich).
- Minimieren legt das Fenster in den Infobereich (System Tray); das Gate läuft
  weiter. Ein Klick auf das Tray-Symbol holt das Fenster zurück, das Tray-Menü
  enthält außerdem „Disable gate“ / „Enable gate“ und „Quit“.
- Autostart beim PC-Start (optional per Checkbox): Programm startet im
  Infobereich und aktiviert das Gate automatisch mit den zuletzt gespeicherten
  Einstellungen (Details im Abschnitt „Autostart und gespeicherte Einstellungen“).
- Die EXE ist nicht code-signiert; Windows SmartScreen kann beim ersten Start
  nachfragen („Weitere Informationen“ → „Trotzdem ausführen“). Manche Virenscanner
  melden bei unsignierten PyInstaller-EXE falsch positiv – dann Ausnahme setzen.
- Die Spec-Datei bindet die MSVC-Runtime-DLLs aus `C:\Windows\System32` ein,
  damit onnxruntime zuverlässig startet.
- Funktionstest der EXE (schreibt einen Bericht inkl. Bypass-, Symbol-, Tray-
  und Autostart-Info, Exit-Code 0 = OK):

  ```bat
  dist\SileroVADAudioGate.exe --selftest selftest.txt
  ```

- GUI-/Tray-Test der EXE (das Fenster erscheint für 2–3 Sekunden, minimiert sich
  ins Tray, wird zurückgeholt, schaltet das Gate per Tray um und schließt sich):

  ```bat
  dist\SileroVADAudioGate.exe --selftest-gui tray-test.txt
  ```

## Modell herunterladen (Silero VAD)

Das ONNX-Modell (`models/silero_vad.onnx`, ca. 2,2 MB) ist wegen `.gitignore`
**nicht im Repository**. Die Quellcode-Version lädt es beim ersten Start
automatisch herunter. **Für einen PyInstaller-Build (Windows oder Linux) muss
die Datei vorher im Projektordner liegen**, sonst schlägt der Build fehl.
`build_exe.bat` erledigt den Download unter Windows automatisch, wenn die Datei
fehlt.

Zielpfad (ausgehend vom Projektordner `silero-audio-gate`):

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

Der Link zeigt auf den festen Stand v6.3 (Commit `57053ec…`), den das Projekt
verwendet. Alternativ der jeweils aktuelle Stand:
`https://raw.githubusercontent.com/snakers4/silero-vad/master/src/silero_vad/data/silero_vad.onnx`.

Optional prüfen (Dateigröße ca. 2.204.103 Bytes):

```powershell
# Windows
Get-FileHash models\silero_vad.onnx -Algorithm SHA256
```

```bash
# Linux/macOS
sha256sum models/silero_vad.onnx
```

Erwarteter SHA-256:
`F6F4407B41E05E277E7F5CFD9B9AE957B1DFE763C6076A934734C0B448E09B31`

## Voraussetzungen (Quellcode-Version)

- Windows 10/11 (64 Bit)
- Für die mit `build_exe.bat` gebaute EXE auf dem Zielrechner: kein Python,
  lediglich ein virtuelles Audiokabel (siehe unten).
- Für den Start über Python: Python 3.10 oder neuer; bei der Installation von
  python.org ist `tkinter` bereits enthalten.
- Für den virtuellen Mikrofon-Ausgang: ein virtuelles Audiokabel, z. B.
  **VB-CABLE** (<https://vb-audio.com/Cable/>) oder **VoiceMeeter**
  (<https://vb-audio.com/Voicemeeter/>). Die Installation eines Audio-Treibers
  erfordert in der Regel Administratorrechte und ggf. einen Neustart.

> **Warum ein virtuelles Kabel?** Windows erlaubt normalen Programmen nicht,
> selbst einen neuen Audio-Eingang (ein „Mikrofon“) anzulegen – dafür ist ein
> Audio-Treiber nötig. Das Programm gibt daher an die Wiedergabeseite eines
> solchen Kabels aus; andere Programme nehmen die Aufnahmeseite als Mikrofon.

## Installation und Start (Quellcode-Version)

1. VB-CABLE installieren (falls noch nicht vorhanden) und den PC ggf. neu starten.
2. `start.bat` doppelklicken. Beim ersten Start wird eine lokale
   Python-Umgebung angelegt und die Abhängigkeiten werden installiert.
   Fehlt `models/silero_vad.onnx`, lädt das Programm es beim ersten Start
   automatisch herunter (oder manuell vorab, siehe Abschnitt „Modell
   herunterladen (Silero VAD)“).
3. Alternativ manuell in diesem Ordner:

   ```bat
   py -3 -m venv .venv
   .venv\Scripts\python.exe -m pip install -r requirements.txt
   .venv\Scripts\python.exe vad_audio_gate.py
   ```

## Linux (Quellcode und Build mit `python -m venv`)

Eine unter Windows gebaute EXE läuft nicht unter Linux (im Repository liegt
ohnehin keine EXE). Die Quellcode-Version ist für Linux vorbereitet; die
Audio-Engine wurde bisher nur unter Windows getestet,
die folgenden Linux-Schritte sind daher nach Dokumentation erstellt und nicht
auf einem Linux-System verifiziert.

### Systempakete (Beispiel Debian/Ubuntu)

```bash
sudo apt update
sudo apt install python3 python3-venv python3-tk libportaudio2
# optional, falls das Tray-Symbol nicht erscheint (AppIndicator):
sudo apt install python3-gi gir1.2-ayatanaappindicator3-0.1
```

Unter Fedora heißen die Pakete z. B. `python3`, `python3-tkinter`, `portaudio`;
unter Arch `python`, `tk`, `portaudio`. Für einen PyInstaller-Build kann zusätzlich
das Paket mit der Python-Shared-Library nötig sein (unter Debian/Ubuntu
`python3-dev`).

### Virtuelle Umgebung mit `python -m venv`

```bash
cd silero-audio-gate
python -m venv .venv            # ggf. python3 statt python
source .venv/bin/activate
python -m pip install --upgrade pip
python -m pip install -r requirements.txt
# Modell bereitstellen (beim ersten Start lädt die App es auch automatisch):
mkdir -p models
curl -L -o models/silero_vad.onnx https://raw.githubusercontent.com/snakers4/silero-vad/57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx
python vad_audio_gate.py
```

`python-xlib` (Tray-Symbol unter X11) wird auf Linux automatisch über
`requirements.txt` mitinstalliert. Je nach Desktop/Panel (z. B. GNOME/Wayland)
kann das Tray-Symbol nicht verfügbar sein; das Programm läuft dann ohne Tray
weiter und minimiert normal in die Taskleiste.

### Optional: Einzeldatei-Binary mit PyInstaller bauen

**Vor dem Build** muss `models/silero_vad.onnx` vorhanden sein (siehe Abschnitt
„Modell herunterladen (Silero VAD)“), z. B.:

```bash
mkdir -p models
curl -L -o models/silero_vad.onnx https://raw.githubusercontent.com/snakers4/silero-vad/57053ec6ef95ab4704d380e3ff5b98c2f093586c/src/silero_vad/data/silero_vad.onnx
python -m pip install pyinstaller
python -m PyInstaller --noconfirm --clean SileroVADAudioGate.spec
./dist/SileroVADAudioGate
```

Unter Linux entsteht eine ausführbare ELF-Datei `dist/SileroVADAudioGate` (ohne
`.exe`). Ein Windows-`.exe` kann nur unter Windows gebaut werden (PyInstaller
kreuzkompiliert nicht). Das Programmsymbol wird unter Windows aus
`assets/icon.ico` in die EXE eingebettet, unter Linux nutzt das Fenster
`assets/icon.png`.

### Virtuelles Mikrofon unter Linux (PipeWire/PulseAudio)

Linux braucht kein VB-CABLE; ein virtuelles Mikrofon lässt sich mit `pactl` anlegen
(PipeWire mit PulseAudio-Kompatibilität oder PulseAudio):

```bash
pactl load-module module-null-sink sink_name=vadgate sink_properties=device.description=VADGate
pactl load-module module-remap-source master=vadgate.monitor source_name=vadgate_mic source_properties=device.description="VAD-Gate Mikrofon"
```

Im Programm `VADGate` als Ausgang wählen; andere Programme wählen
`VAD-Gate Mikrofon` als Mikrofon. Die Module verschwinden nach einem Neustart und
können z. B. in die Autostart-Konfiguration aufgenommen werden.

## Benutzung mit VB-CABLE

1. Programm starten.
2. **Eingang (Aufnahmequelle):** Mikrofon, Line-In oder sonstige Aufnahmequelle
   wählen.
3. **Ausgang (für andere Programme):** `CABLE Input (VB-Audio Virtual Cable)`
   wählen. Das Programm erkennt VB-CABLE und wählt es automatisch bevorzugt aus.
4. **Start** klicken. Die Anzeige wechselt bei erkannter Sprache auf
   `● SPEECH` (grün), sonst `● SILENCE` (grau).
5. Im Zielprogramm als Mikrofon/Eingang
   `CABLE Output (VB-Audio Virtual Cable)` auswählen. Alternativ kann man in
   Windows unter *Einstellungen → System → Sound → Eingang* `CABLE Output` als
   Standardgerät festlegen.

Wichtig: Die beiden Enden des Kabels nicht verwechseln:

| Programm / Gerät | Verwendeter Anschluss |
|---|---|
| Dieses Programm | Ausgang = **CABLE Input** (Wiedergabe) |
| Andere Programme | Eingang = **CABLE Output** (Aufnahme) |

### Disable gate (Durchleitung)

Mit dem Button **Disable gate** lässt sich die VAD-Steuerung abschalten – auch im laufenden Betrieb:

- Der Eingang wird dann ohne Sprachprüfung durchgehend an den Ausgang weitergegeben
  (Bypass, inklusive Stille und ohne Vorlauf/Nachlauf).
- Die Zustandsanzeige wechselt auf `● PASSTHROUGH` (blau); Sprachwahrscheinlichkeit
  und Eingangspegel werden weiterhin angezeigt.
- Der Button heißt danach **Enable gate**; ein Klick schaltet das Gate wieder ein.
- Die Einstellung bleibt über Stopp/Start erhalten. Wird das Gate vor dem Start
  deaktiviert, startet das Programm direkt im Bypass.

### Minimieren in den Infobereich (Tray)

- Beim **Minimieren** verschwindet das Fenster in den Infobereich (Windows:
  Taskleisten-Infobereich/System Tray); das Gate läuft dabei weiter.
- Ein Klick auf das Symbol (oder im Tray-Menü **„Show window“**) holt das
  Fenster zurück.
- Das Tray-Menü bietet außerdem **„Disable gate“ / „Enable gate“** und
  **"Quit"**.
- Das Schließen über das **X** beendet das Programm vollständig (inklusive Stopp
  des Gates).
- Das Programmsymbol wird mit `tools/make_icon.py` erzeugt und liegt als
  `assets/icon.ico` (Windows) und `assets/icon.png` (Tray, Linux) bei.
- Die ICO-Datei enthält die Größen 16–256 px als BMP/DIB-Einträge (nicht
  PNG-komprimiert), weil Tk unter Windows PNG-Einträge in ICO-Dateien nicht
  korrekt lesen kann und sonst das kleinste Bild für die Taskleiste verwendet.
  Zusätzlich setzt das Programm unter Windows die Fenster-Icons selbst in
  DPI-gerechter Größe (z. B. 48 px bei 150 % Skalierung), damit Taskleiste,
  Titelleiste und Alt-Tab scharf dargestellt werden.
- Unter Linux hängt das Tray-Symbol von Desktop/Panel ab; ohne Tray-Unterstützung
  minimiert das Fenster ganz normal in die Taskleiste.

### Autostart und gespeicherte Einstellungen

Im Bereich **VAD settings** gibt es die Checkbox
**"Start automatically when the PC starts (in the notification area; the gate is activated automatically)"**.

- **Aktivieren:** Das Programm wird beim nächsten Anmelden automatisch gestartet –
  ohne Konsolenfenster, direkt im Infobereich (Tray). Das Gate startet dabei
  **automatisch** mit den zuletzt gespeicherten Einstellungen; die
  VAD-Steuerung ist dabei immer aktiv (also kein Bypass).
- **Deaktivieren:** Der Autostart-Eintrag wird wieder entfernt.
- **Windows:** Eintrag `SileroVADAudioGate` unter
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (kein Administrator nötig).
  Der Eintrag verweist auf die EXE (bzw. auf `pythonw.exe` + `vad_audio_gate.py`
  bei Start über Python) mit dem Argument `--autostart`. Wird die EXE bzw. der
  Ordner verschoben, den Autostart-Schalter einmal aus- und wieder einschalten,
  damit der Eintrag auf den neuen Pfad zeigt.
- **Linux:** Es wird `~/.config/autostart/silero-vad-audio-gate.desktop` angelegt
  bzw. entfernt.

**Gespeicherte Einstellungen:** Eingangsgerät, Ausgangsgerät, Sprachschwelle,
Vorlauf, Nachlauf und der Bypass-Zustand („Disable gate“) werden bei jeder
Änderung und beim Beenden gespeichert:

- Windows: `%LOCALAPPDATA%\SileroVADAudioGate\config.json`
- Linux: `~/.local/share/SileroVADAudioGate/config.json`

Beim normalen Start werden diese Werte wieder geladen (inklusive
Bypass-Zustand); beim Autostart wird das Gate zusätzlich automatisch gestartet.
Fehlt ein gespeichertes Gerät beim Autostart (z. B. USB-Mikrofon noch nicht
bereit), versucht das Programm den Start einige Sekunden lang erneut und zeigt
danach das Fenster mit einer Fehlermeldung an. Der Autostart lässt sich unter
Windows auch in der Task-Manager-Verwaltung „Start-Apps“ sehen/deaktivieren.
Für Tests/portable Nutzung lässt sich der Datenordner (Konfiguration und
Modell-Fallback) über die Umgebungsvariable `SILERO_VAD_AUDIO_GATE_DATA_DIR`
umlenken.

### Alternativen zu VB-CABLE

Das Programm funktioniert mit jedem virtuellen Audiokabel, das als
Wiedergabe-/Aufnahme-Paar in Windows erscheint. Die Ausgangsliste ist nicht auf
VB-CABLE festgelegt.

- **UnitraMic** (Open Source, MIT, Microsoft-attestation-signiert):
  <https://github.com/unitra-ai/Unitra.Mic.Driver/releases> – stellt
  `Unitra Speaker` (Wiedergabe) und `Unitra Microphone` (Aufnahme) bereit.
  Als Ausgang `Unitra Speaker` wählen; andere Programme nehmen
  `Unitra Microphone` als Mikrofon. Das signierte Treiberpaket
  (`UnitraMic-signed-x64.zip`, Windows 10 19041+ / Windows 11 x64) wird einmalig
  als Administrator installiert (z. B. Geräte-Manager → Aktion → Legacyhardware
  hinzufügen → „Have Disk“ und die `VirtualAudioDriver.inf` auswählen).
- **VoiceMeeter** (falls installiert): In VoiceMeeter muss der gewählte Eingang
  (z. B. `Voicemeeter Input` / `Voicemeeter AUX Input`) auf einen Bus
  (A1–A5 oder B1–B3) geroutet sein. Andere Programme wählen dann den
  entsprechenden `Voicemeeter Out …`-Eingang als Mikrofon. Das Programm wählt
  `Voicemeeter … Input` bevorzugt aus, wenn kein anderes virtuelles Kabel
  gefunden wird.

Ohne einen installierten virtuellen Audiotreiber kann Windows kein neues
Mikrofon für andere Programme bereitstellen; die Ausgabe kann dann nur an ein
normales Wiedergabegerät (z. B. Lautsprecher/Kopfhörer) erfolgen.

## Funktionsweise

```
Eingang ─► 10-ms-Blöcke ─► optionale DPDFNet-Rauschunterdrückung (Mono, Modellrate)
                               │
                               ├─► VAD-Zweig: Resampling auf 16 kHz Mono
                               │              └─► Silero VAD (512 Samples = 32 ms)
                               │                    └─► Hysterese + Nachlauf
                               └─► Gate: Sprache aktiv?  ja ─► Ausgang (inkl. Vorlauf-Puffer)
                                                         nein ─► nichts (Ausgang schreibt 0.0)
```

- Audio wird in 10-ms-Blöcken verarbeitet (Eingang und Ausgang). Das VAD läuft
  auf 16 kHz Mono und liefert alle 32 ms eine Sprachwahrscheinlichkeit.
- **Rauschunterdrückung (optional):** Wenn aktiviert, läuft DPDFNet **vor dem VAD**
  auf dem Mono-Signal. Das VAD sieht dadurch das entrauschte Audio, und das
  entrauschte Audio wird auch gegated und weitergegeben. Sie hat einen eigenen
  Schalter und bleibt unabhängig vom Gate aktiv (auch bei „Disable gate“ /
  Durchleitung). Der Denoiser fügt ca. 40 ms algorithmische Latenz hinzu;
  Stereo-Eingang wird auf Mono gemischt, das entrauschte Mono-Signal wird auf
  alle Ausgangskanäle gelegt.
- **Sprachschwelle** (Standard `0.50`): Ab diesem Wert beginnt „Sprache“.
  Zum Beenden gilt eine niedrigere Schwelle (`Schwelle − 0.15`), damit kurze
  Pausen die Erkennung nicht flackern lassen.
- **Nachlauf** (Standard `300 ms`): Nach der letzten Sprachframe wird noch so
  lange weitergegeben, damit Satzenden und kurze Pausen nicht abgeschnitten
  werden.
- **Pre-roll max.** (Standard `250 ms`): Es werden bis zu 250 ms Audio gepuffert,
  damit Wortanfänge nicht verloren gehen. Beim Öffnen des Gates wird **adaptiv**
  nur so weit zurückgespielt, wie seit dem ersten schwachen Sprachhinweis
  (Kandidaten-Schwelle = 40 % der Sprachschwelle, mind. 0,08) nötig ist –
  typischerweise 80–120 ms. Der eingestellte Vorlauf ist die Obergrenze.
  Mit `Pre-roll max. = 0` ist die Latenz am kleinsten (nur noch VAD-Erkennung +
  ca. 60 ms), dafür kann der Beginn von Wörtern abgeschnitten werden.
- Zwischen Sprachpassagen gibt das Programm Stille aus (der Ausgangsstream
  bleibt aktiv). Die Stille zwischen Sätzen wird also entfernt; das ist der
  Zweck des Gates.
- Bis auf die optionale Rauschunterdrückung wird das Audio im Gate-Bereich nicht
  verändert (keine Verstärkung, kein Noise-Gating, keine Filterung). Nur falls nötig:
  - **Kanalanzahl:** Mono-Eingang wird auf beide Ausgangskanäle gelegt;
    Stereo bleibt Stereo; bei Mono-Ausgang werden die Kanäle gemittelt. Mit
    aktivierter Rauschunterdrückung wird das mono-entrauschte Signal auf alle
    Ausgangskanäle gelegt.
  - **Abtastrate:** Haben Eingang und Ausgang unterschiedliche Raten (z. B.
    Webcam 16 kHz → Kabel 48 kHz), wird der Ausgang mit `soxr` in hoher Qualität
    umgerechnet. Bei gleicher Rate wird nichts umgerechnet.
- Alles läuft lokal und offline (nachdem die Modelle einmal vorhanden sind).
  Es werden keine Audiodaten gespeichert oder übertragen.

## Rauschunterdrückung (DPDFNet)

Mit der Checkbox **„Noise suppression (DPDFNet, before VAD)“** lässt sich eine
optionale Rauschunterdrückung auf Basis von **DPDFNet** (Ceva-IP) aktivieren. Das
Modell wird in der Combobox daneben gewählt. Der Denoiser läuft **vor VAD/Gate**:
Das Gate sieht dadurch entrauschtes Audio, und das entrauschte Signal gelangt an
den Ausgang. Es ist ein eigener Schalter: **„Disable gate“** schaltet die
Rauschunterdrückung nicht ab.

| Auswahl | Modell-ID | Native Rate | ONNX-Größe | Hinweise |
|---|---|---|---|---|
| `DPDFNet-2 (48 kHz)` *(Standard)* | `dpdfnet2_48khz_hr` | 48 kHz | ~10,5 MB | Fullband, gutes Qualität/CPU-Verhältnis |
| `DPDFNet-8 (48 kHz)` | `dpdfnet8_48khz_hr` | 48 kHz | ~14,9 MB | Fullband, höchste Qualität, mehr CPU-Last |
| `DPDFNet Baseline (16 kHz)` | `baseline` | 16 kHz | ~8,7 MB | Schnellstes 16-kHz-Modell |
| `DPDFNet-2 (16 kHz)` | `dpdfnet2` | 16 kHz | ~10,2 MB | Ausgewogenes 16-kHz-Modell |
| `DPDFNet-4 (16 kHz)` | `dpdfnet4` | 16 kHz | ~11,6 MB | Höherwertiges 16-kHz-Modell |
| `DPDFNet-8 (16 kHz)` | `dpdfnet8` | 16 kHz | ~14,5 MB | Bestes 16-kHz-Modell |

- **Download:** Die Modelle sind **nicht** im Repository (siehe `.gitignore`). Beim
  ersten Aktivieren der Rauschunterdrückung wird das gewählte Modell automatisch
  nach `%LOCALAPPDATA%\SileroVADAudioGate\models\dpdfnet\` (Linux:
  `~/.local/share/SileroVADAudioGate/models/dpdfnet/`) heruntergeladen und geprüft
  (Dateigröße und SHA-256). Manueller Download:
  `https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/<Datei>.onnx`
  (z. B. `dpdfnet2_48khz_hr.onnx`) in diesen Ordner.
- **Abtastraten:** Die 48-kHz-HR-Modelle verarbeiten Fullband-Audio direkt. Die
  16-kHz-Modelle rechnen den Eingang auf 16 kHz herunter und wieder hoch, dadurch
  fehlen Frequenzen über 8 kHz im Ausgang (für Sprachchat in Ordnung, kein Fullband).
- **Latenz:** Der Streaming-Frontend fügt ca. **40 ms** hinzu (20 ms Fenster + Hop).
  Das kommt bei aktivierter Rauschunterdrückung zur Gate-Latenz dazu.
- **CPU:** Auf diesem Rechner gemessen (ein Kern, 48 kHz, ein Stream): DPDFNet-2
  48 kHz ≈ 0,15× Echtzeit (≈ 15 % eines Kerns), DPDFNet-8 48 kHz ≈ 0,38×,
  DPDFNet-4 16 kHz ≈ 0,17×. Bei Aussetzern ein kleineres Modell wählen.
- **Mono:** DPDFNet verarbeitet einen Kanal; Stereo-Eingang wird auf Mono gemischt
  und das entrauschte Mono-Signal auf alle Ausgangskanäle geschrieben.
- Modell und Variante lassen sich nur im gestoppten Zustand ändern (wie die
  übrigen Einstellungen).

## Einstellungen

| Einstellung | Standard | Bedeutung |
|---|---|---|
| Sprachschwelle | 0,50 | 0,01–0,99. Niedriger = empfindlicher (mehr Fehlauslöser bei Rauschen), höher = strenger. |
| Pre-roll max. | 250 ms | 0–2000 ms. Obergrenze für den adaptiven Vorlauf-Puffer; schützt Wortanfänge. Kleiner = weniger Latenz (0 = maximale Latenzreduzierung, Wortanfänge können abgeschnitten werden). |
| Nachlauf | 300 ms | 0–2000 ms. Hält das Gate nach der letzten Sprache offen, schützt Satzenden; verlängert nicht die Laufzeit-Latenz. |
| Noise suppression | aus | Aktiviert die DPDFNet-Rauschunterdrückung vor VAD/Gate (unabhängig von „Disable gate“). |
| Noise suppression model | DPDFNet-2 (48 kHz) | DPDFNet-Variante (siehe Tabelle oben); wird bei Bedarf automatisch heruntergeladen. |

Die Einstellungen lassen sich nur im gestoppten Zustand ändern.

## Latenz verstehen und reduzieren

Die hörbare Verzögerung setzt sich aus mehreren Abschnitten zusammen. Gemessene
Anhaltswerte unter Windows 11, 48 kHz, VB-CABLE mit Standardeinstellungen:

| Abschnitt | Typische Latenz | Stellschraube |
|---|---|---|
| DPDFNet-Rauschunterdrückung (optional) | ca. 0,04 s (20 ms Fenster + Hop) | Rauschunterdrückung abschalten, falls nicht nötig |
| VAD-Gate inkl. adaptivem Vorlauf | ca. 0,08–0,12 s (bei Pre-roll max. 250 ms; ohne Vorlauf ca. 0,06 s) | „Pre-roll max.“ senken (z. B. 80–100 ms) |
| WASAPI-Ströme (Eingang + Ausgang, Shared Mode) | ca. 2 × 22 ms | kaum; `latency='low'` ist hier bereits das Minimum |
| VB-CABLE (Standard-Latency 7168 Samples) | ca. 0,10–0,15 s | im VB-CABLE Control Panel senken (bringt am meisten) |
| Zielprogramm (Aufnahmepuffer, Jitter-Buffer, Rauschunterdrückung/AGC) | je nach App ca. 0,02–0,3 s und mehr | in der Ziel-App kleinere Puffer nutzen, Effekte testweise aus |

Der **Nachlauf** verlängert nur das Ende einer Sprachpassage, nicht die Latenz.
Im Bypass („Disable gate“) entfällt der Vorlauf; übrig bleiben Streams und Kabel.

### VB-CABLE-Latenz senken

1. `C:\Program Files\VB\CABLE\VBCABLE_ControlPanel.exe` starten.
2. Die **Latency** (nicht mit „Max Latency“ verwechseln) auf einen kleineren Wert
   stellen, z. B. `3x 512 smp` (1536 Samples ≈ 32 ms bei 48 kHz) oder
   `3x 1024 smp` (3072 Samples ≈ 64 ms). Internen Sample-Rate auf `48000 Hz` lassen.
3. Die Statistik beobachten: Bleiben die Buffer-Zähler ohne rote Markierung und
   gibt es keine Aussetzer, passt der Wert. Bei Warnungen/Aussetzern die nächsthöhere
   Stufe wählen (z. B. `3x 2048` oder zurück auf `7168`).
4. „Max Latency“ zu ändern erfordert laut VB-Audio einen Neustart; die aktuelle
   Latency lässt sich im Control Panel direkt umstellen. Der interne Puffer muss
   mindestens `3 × größter Puffer der beteiligten Anwendungen` betragen – nutzt das
   Zielprogramm große Puffer, entsprechend höher stellen.

### Zielprogramm prüfen

Nicht selten kommt ein großer Teil der Verzögerung aus dem Programm, das
`CABLE Output` aufnimmt (z. B. Jitter-Buffer, Rauschunterdrückung, Echo-Cancellation
oder ein zusätzlicher Monitor-/Loopback-Weg). Testweise mit einem schlanken
Recorder (WASAPI, kleiner Puffer, keine Effekte) gegenprüfen. Ist der Eingangs-
Sample-Rate im Zielprogramm 48 kHz und der interne VB-CABLE-Sample-Rate ebenfalls
48 kHz, findet keine zusätzliche Umsetzung statt.

## Fehlersuche

- **„Abtastrate nicht unterstützt“ / „Invalid sample rate“:** Manche Geräte
  unterstützen im WASAPI-Shared-Modus nur bestimmte Raten (z. B. Webcam nur
  16 kHz). Das Programm wählt automatisch eine passende Rate; schlägt das fehl,
  in den Windows-Soundeinstellungen des Geräts ein unterstütztes Format setzen
  oder ein anderes Gerät wählen.
- **Kein Ausschlag beim Eingangspegel:** In *Windows-Einstellungen → Datenschutz
  → Mikrofon* den Zugriff für Desktop-Apps erlauben; Pegel prüfen; ggf.
  „Exklusiver Modus“ in den Geräteeigenschaften deaktivieren. Bei Headsets
  manchmal das richtige Mikrofon (Headset vs. Mikrofonarray) wählen.
- **Andere Programme hören nichts:** Prüfen, ob das Zielprogramm wirklich
  `CABLE Output` als Eingang nutzt und ob der Pegel dort ankommt. Windows-
  Lautstärkemixer für das Programm prüfen. In diesem Programm muss als Ausgang
  `CABLE Input` stehen.
- **Verzögerung (ca. 1 s):** Siehe „Latenz verstehen und reduzieren“. Die größten
  Hebel sind die VB-CABLE-Latency im Control Panel (Standard ≈ 0,15 s), der
  Pre-roll max. (Standard 250 ms; adaptiv werden meist 80–120 ms genutzt) und die
  Puffer/Effekte im Zielprogramm. Der Nachlauf erhöht die Latenz nicht.
- **Abgehackte Wortanfänge:** Pre-roll max. erhöhen (z. B. 300–350 ms) und/oder
  Nachlauf erhöhen.
- **Gate reagiert zu oft auf Rauschen:** Sprachschwelle erhöhen (z. B. 0,65).
- **Gate reagiert zu selten / leise Sprache:** Sprachschwelle senken (z. B.
  0,35) und Eingangspegel in Windows erhöhen.
- **Knacken oder Aussetzer:** Bluetooth-Headsets im „Freisprech“-Modus haben oft
  niedrige Qualität; USB-/Klinkengeräte oder 48-kHz-Geräte verwenden. Bei
  Voicemeeter prüfen, ob es läuft und der Bus geroutet ist.
- **Meldung „An audio stream ended unexpectedly“:** Gerät wurde getrennt oder
  von einem anderen Programm im exklusiven Modus übernommen. Erneut starten.
- **Kein virtuelles Kabel in der Ausgangsliste:** Das Programm funktioniert auch
  mit normalen Ausgängen (z. B. Lautsprecher). Für ein Mikrofon für andere
  Programme VB-CABLE installieren und danach „Refresh devices“ klicken.
- **Modell der Rauschunterdrückung lässt sich nicht herunterladen:** Internetverbindung
  prüfen oder die ONNX-Datei manuell von
  `https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/<Datei>.onnx` laden und
  nach `%LOCALAPPDATA%\SileroVADAudioGate\models\dpdfnet\` legen (der genaue Pfad
  steht in der Fehlermeldung).
- **Aussetzer / hohe CPU mit Rauschunterdrückung:** `DPDFNet-2 (48 kHz)` oder
  `DPDFNet Baseline (16 kHz)` statt `DPDFNet-8` wählen; DPDFNet-8 braucht bei
  48 kHz etwa 2,5× so viel CPU wie DPDFNet-2.
- **Rauschunterdrückung scheint nichts zu tun:** Sie ist unabhängig von „Disable
  gate“; Checkbox „Noise suppression (DPDFNet, before VAD)“ und Statuszeile prüfen
  (dort steht bei laufendem Betrieb das aktive Modell). Die 16-kHz-Modelle
  entfernen Frequenzen über 8 kHz – für Fullband ein 48-kHz-HR-Modell verwenden.

## Dateien

| Datei | Zweck |
|---|---|
| `dist\SileroVADAudioGate.exe` | Build-Ergebnis (nicht im Git, siehe `.gitignore`) – eigenständige Windows-EXE, wird mit `build_exe.bat` erzeugt |
| `vad_audio_gate.py` | Programm (GUI + Audio-Engine), auch Quelle für die EXE |
| `SileroVADAudioGate.spec` | PyInstaller-Spezifikation (Modell, Symbole, DLLs, Excludes) |
| `build_exe.bat` | Baut die Windows-EXE (`dist\SileroVADAudioGate.exe`); lädt fehlendes Modell automatisch herunter |
| `requirements.txt` | Python-Pakete: `sounddevice`, `numpy`, `onnxruntime`, `soxr`, `pystray`, `Pillow` (Linux: `python-xlib`) |
| `start.bat` | Startet die Quellcode-Version unter Windows; legt bei Bedarf eine Python-Umgebung an |
| `assets\icon.ico`, `assets\icon.png` | Programmsymbol für EXE/Fenster/Taskleiste und Tray/Linux |
| `tools\make_icon.py` | Erzeugt die Symboldateien neu (benötigt Pillow) |
| `models/silero_vad.onnx` | Silero-VAD-Modell (v6.3, ONNX) – **nicht im Git** (siehe `.gitignore`); vor dem Build herunterladen bzw. von der App automatisch laden lassen (siehe „Modell herunterladen“) |
| `third_party\dpdfnet\LICENSE` | Apache-2.0-Lizenz von DPDFNet / dpdfnet (Rauschunterdrückung) |
| `%LOCALAPPDATA%\SileroVADAudioGate\models\dpdfnet\*.onnx` | DPDFNet-Rauschunterdrückungsmodelle – **nicht im Git**; werden beim ersten Verwenden einer Variante automatisch heruntergeladen |
| `README.md`, `README_de.md` | Englische und deutsche Dokumentation |
| `LICENSE` | MIT-Lizenz für dieses Projekt |
| `.gitignore` | Ignoriert u. a. virtuelle Umgebungen, Caches und Build-Ausgaben (`dist/`, `build/`) |

## Herkunft und Lizenzen

- **Silero VAD** – <https://github.com/snakers4/silero-vad>, MIT-Lizenz.
  Das ONNX-Modell stammt aus diesem Repository
  (`src/silero_vad/data/silero_vad.onnx`, Commit `57053ec…`, v6.3) und ist nicht
  im Git (siehe Abschnitt „Modell herunterladen (Silero VAD)“). Fehlt die Datei,
  lädt das Programm sie beim Start von dort herunter; für einen Build muss sie
  vorher unter `models/silero_vad.onnx` liegen.
- **DPDFNet** (Rauschunterdrückung) – <https://github.com/ceva-ip/DPDFNet>,
  Modelle auf <https://huggingface.co/Ceva-IP/DPDFNet>, **Apache-2.0** (Ceva-IP).
  Die ONNX-Modelle sind nicht im Git; sie werden bei Bedarf heruntergeladen. Das
  Streaming-STFT-Frontend in `vad_audio_gate.py` (`DPDFNetDenoiser`) ist an das
  Python-Paket `dpdfnet` 0.6.0 (Apache-2.0) angelehnt; der Lizenztext liegt in
  [`third_party/dpdfnet/LICENSE`](third_party/dpdfnet/LICENSE).
- `sounddevice` (MIT), `numpy` (BSD-3-Clause), `onnxruntime` (MIT),
  `soxr` (LGPL-2.1-or-later), `pystray` (LGPL-3.0), `Pillow` (MIT-CMU),
  `python-xlib` (LGPL-2.1, nur Linux) – es gelten die jeweiligen Lizenzen.
- Das Programmsymbol wurde für dieses Projekt mit `tools/make_icon.py` erzeugt.

## Lizenz

Der eigene Quellcode, die Dokumentation und die Projekt-Assets (u. a.
`vad_audio_gate.py`, `tools/make_icon.py`, `assets/icon.*`, `README.md`,
`README_de.md`, `SileroVADAudioGate.spec`) stehen unter der **MIT-Lizenz** – siehe
[`LICENSE`](LICENSE).

Die verwendeten bzw. in einer mit `build_exe.bat` gebauten EXE gebündelten
Drittkomponenten (Silero-VAD-Modell, DPDFNet-Modelle und angelehntes
Streaming-Frontend, `sounddevice`, `numpy`, `onnxruntime`, `soxr`, `pystray`,
`Pillow`, `python-xlib`, PyInstaller-Laufzeit) unterliegen weiterhin ihren
eigenen Lizenzen (siehe oben). Die MIT-Lizenz dieses Projekts ersetzt diese
nicht; bei einer Weitergabe der EXE sind die Bedingungen der Drittkomponenten
zusätzlich zu beachten.

## Rechtlicher Hinweis

Das Programm verarbeitet und leitet Audioinhalte weiter. Werden Stimmen Dritter
aufgezeichnet oder weitergegeben, sind die anwendbaren Datenschutz- und
Medienrechte zu beachten (z. B. Einwilligung der Betroffenen).

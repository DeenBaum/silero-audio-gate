# Silero VAD Audio-Gate

<p align="center">
  <img src="assets/icon.png" alt="Programmsymbol: Mikrofon mit Schallwellen" width="160">
</p>

<p align="center">
  <a href="README_de.md">Deutsch</a> | <a href="README.md">English</a>
</p>

Ein Rust-Programm mit grafischer Oberfläche (egui/eframe), das einen wählbaren
Audio-Eingang erfasst und **nur dann** an einen Ausgang weitergibt, wenn **Silero
VAD** gerade Sprache erkennt. Bei Stille schreibt das Programm digitale Stille auf
den Ausgang.

Als Ausgang wird typischerweise ein **virtuelles Audiokabel** (z. B. VB-CABLE)
verwendet. Andere Programme (Zoom, Discord, OBS, Spiele, Aufnahmeprogramme, …)
können dann die Aufnahmeseite dieses Kabels als Mikrofon auswählen – sie hören
also nur die Sprache, nicht die Stille dazwischen.

Das Repository enthält den Rust-Quellcode. Die Audio-Ein-/Ausgabe nutzt `cpal`,
Silero VAD (und optionale DPDFNet-Rauschunterdrückung) laufen lokal über ONNX
Runtime (`ort`), und zum Resampling wird `rubato` verwendet.

![Silero VAD Audio-Gate Screenshot](assets/screenshot.png)

> **Hinweis:** Dieses Programm (Code und Dokumentation) wurde mit KI erstellt.
> Der Autor nutzt es hauptsächlich als Ergänzung zu TeamSpeak 6.
> Das Programm wurde ursprünglich nur unter Windows getestet; es lässt sich unter
> Linux bauen und besteht dort die Tests. Der Linux-Audiopfad wurde unter Linux
> Mint (X11/Cinnamon mit PipeWire/PulseAudio) verifiziert; ein ALSA-Fallback ist
> vorhanden. Die Benutzeroberfläche ist auf Englisch.

## Voraussetzungen

- Eine aktuelle stabile Rust-Toolchain mit Unterstützung für Edition 2024 (Rust
  1.85 oder neuer) und Cargo.
- Windows 10/11 (64 Bit) oder Linux.
- Für den virtuellen Mikrofon-Ausgang: ein virtuelles Audiokabel, z. B.
  **VB-CABLE** (<https://vb-audio.com/Cable/>) oder **VoiceMeeter**
  (<https://vb-audio.com/Voicemeeter/>). Die Installation eines Audio-Treibers
  erfordert in der Regel Administratorrechte und ggf. einen Neustart.
- Unter Linux die üblichen Build-Abhängigkeiten für `cpal`/ALSA und `eframe`
  (X11/Wayland/OpenGL), z. B. unter Debian/Ubuntu: `build-essential pkg-config
  libasound2-dev libgl1-mesa-dev libx11-dev libxkbcommon-dev libwayland-dev`.
  Die ONNX-Runtime-Binärdateien werden beim Cargo-Build automatisch durch das
  `ort`-Crate heruntergeladen.

> **Warum ein virtuelles Kabel?** Windows erlaubt normalen Programmen nicht,
> selbst einen neuen Audio-Eingang (ein „Mikrofon“) anzulegen – dafür ist ein
> Audio-Treiber nötig. Das Programm gibt daher an die Wiedergabeseite eines
> solchen Kabels aus; andere Programme nehmen die Aufnahmeseite als Mikrofon.

## Bauen und Starten (Rust)

```bash
cargo build --release
```

Binary starten:

```bash
# Linux
./target/release/silero-audio-gate

# Windows (PowerShell oder cmd)
target\release\silero-audio-gate.exe
```

Alternativ in einem Schritt bauen und starten:

```bash
cargo run --release
```

Kommandozeilen-Option:

- `--autostart`: startet versteckt im Infobereich (wird normalerweise vom
  Autostart-Eintrag verwendet).

VB-CABLE installieren (falls noch nicht vorhanden) und den PC ggf. neu starten,
bevor ein virtuelles Mikrofon als Ausgang genutzt wird.

### Virtuelles Mikrofon unter Linux (PipeWire/PulseAudio)

Linux braucht kein VB-CABLE. Beim Start legt das Programm automatisch ein
virtuelles Mikrofon per `pactl` (PipeWire mit PulseAudio-Kompatibilität oder
PulseAudio) an, wenn `pactl` und der Audio-Server verfügbar sind:

- `VADGate`: Ausgang/Wiedergabe-Senke
- `VAD-Gate Mikrofon`: Aufnahmequelle für andere Programme

Das Programm bevorzugt `VADGate` als Ausgang, sobald vorhanden; andere Programme
wählen `VAD-Gate Mikrofon` als Mikrofon. Beim Beenden werden die Module wieder
entladen. Fehlt `pactl` oder können die Module nicht angelegt werden, startet das
Programm trotzdem und zeigt einen Hinweis in der Karte **Audio devices**. Bereits
vorhandene Module mit diesen Namen werden übernommen und beim Beenden ebenfalls
entladen.

Manueller Fallback (z. B. falls das virtuelle Mikrofon nicht automatisch angelegt
wurde):

```bash
pactl load-module module-null-sink sink_name=vadgate sink_properties=device.description=VADGate
pactl load-module module-remap-source master=vadgate.monitor source_name=vadgate_mic "source_properties='device.description=\"VAD-Gate Mikrofon\"'"
```

Zum Entfernen übrig gebliebener Module nach einem Absturz oder manuell geladener
Module ohne Neustart die geladenen Module auflisten und `module-remap-source`
sowie `module-null-sink` anhand ihrer IDs entladen (zuerst die Remap-Quelle):

```bash
pactl list short modules | grep -E 'module-(null-sink|remap-source)'
pactl unload-module <ID von module-remap-source>
pactl unload-module <ID von module-null-sink>
```

Oder beide in einem Schritt entladen:

```bash
pactl list short modules | awk '$2 == "module-remap-source" || $2 == "module-null-sink" { print $1 }' | xargs -r -n1 pactl unload-module
```

Falls die manuellen `pactl`-Befehle in die Autostart-Konfiguration aufgenommen
wurden, sie dort ebenfalls entfernen; das Programm verwaltet die Module selbst.

## Modell herunterladen (Silero VAD)

Das ONNX-Modell (`models/silero_vad.onnx`, ca. 2,2 MB) ist wegen `.gitignore`
**nicht im Repository**. Die Rust-Binary sucht das Modell beim Start und lädt es
**automatisch herunter, falls es fehlt**. Sie sucht im Datenordner
(`<Datenordner>/models/silero_vad.onnx`), neben der ausführbaren Datei und im
aktuellen Arbeitsverzeichnis (`models/silero_vad.onnx`). Wird keine Datei gefunden,
lädt sie das Modell in den Ordner `models/` im Datenordner.

Der Datenordner ist standardmäßig das Verzeichnis der ausführbaren Datei (bei
`cargo run --release` also `target/release/`). Über die Umgebungsvariable
`SILERO_VAD_AUDIO_GATE_DATA_DIR` lässt er sich umlenken.

Die Datei kann auch vorab manuell im Projektordner abgelegt werden; die Suche im
Arbeitsverzeichnis findet sie:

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

## Benutzung mit VB-CABLE

1. Programm starten.
2. **Audio devices → Input (recording source):** Mikrofon, Line-In oder sonstige
   Aufnahmequelle wählen.
3. **Audio devices → Output (for other programs):**
   `CABLE Input (VB-Audio Virtual Cable)` wählen. Das Programm erkennt VB-CABLE
   und wählt es automatisch bevorzugt aus. Die Schaltfläche **Refresh** liest die
   verfügbaren Geräte neu ein.
4. **Start** klicken. Die Karte **Live monitor** zeigt die aktuelle
   Sprachwahrscheinlichkeit mit einem Balken sowie einen Eingangs- und einen
   Ausgangspegel-Balken. Die Schwellenmarkierung auf dem
   Sprachwahrscheinlichkeits-Balken lässt sich mit der Maus direkt verschieben
   (der Cursor wird über der Markierung zur zeigenden Hand), um die Sprachschwelle
   auch im laufenden Betrieb anzupassen.
5. Im Zielprogramm als Mikrofon/Eingang
   `CABLE Output (VB-Audio Virtual Cable)` auswählen. Alternativ kann man in
   Windows unter *Einstellungen → System → Sound → Eingang* `CABLE Output` als
   Standardgerät festlegen.

Wichtig: Die beiden Enden des Kabels nicht verwechseln:

| Programm / Gerät | Verwendeter Anschluss |
|---|---|
| Dieses Programm | Ausgang = **CABLE Input** (Wiedergabe) |
| Andere Programme | Eingang = **CABLE Output** (Aufnahme) |

### Voice Detection (Durchleitung)

Der Schalter **Voice Detection** oben im Fenster schaltet die VAD-Steuerung ein
oder aus – auch im laufenden Betrieb:

- Ist er aus, wird der Eingang ohne Sprachprüfung durchgehend an den Ausgang
  weitergegeben (Bypass, inklusive Stille und ohne Vorlauf/Nachlauf).
- Im Bypass wird der Eingang ohne Sprachprüfung durchgehend weitergegeben;
  Sprachwahrscheinlichkeit und Eingangspegel werden weiterhin angezeigt.
- Erneutes Einschalten aktiviert das Gate wieder.
- Die Einstellung bleibt über Stopp/Start und Neustarts erhalten. Ist die
  Sprachprüfung vor dem Start deaktiviert, startet das Programm direkt im Bypass.
  Im Autostart-Modus ist das Gate immer aktiv (Bypass wird ausgeschaltet).

### Infobereich (Tray)

- Das Programm legt ein Tray-Symbol an, wenn der Desktop dies unterstützt. Das
  Tray-Menü bietet **„Show window“**, **„Disable gate“ / „Enable gate“** und
  **„Quit“**.
- Ein Klick auf das Tray-Symbol holt das Fenster ebenfalls in den Vordergrund.
- Minimieren blendet das Fenster im Infobereich (Tray) aus, sofern ein Tray-Symbol
  verfügbar ist; das Gate läuft weiter. Über **Show window** oder Klick auf das
  Tray-Symbol lässt es sich wiederherstellen. Ohne Tray-Unterstützung bleibt das
  Fenster minimiert in der Taskleiste.
- Das Schließen über das **X** beendet das Programm vollständig (inklusive Stopp
  des Gates).
- Das Programmsymbol ist aus `assets/icon.png` eingebettet (Fenster und Tray).
- Unter Linux hängt das Tray-Symbol von Desktop/Panel ab; ohne Tray-Unterstützung
  läuft das Programm ohne Tray-Symbol.

### Autostart und gespeicherte Einstellungen

Oben rechts gibt es die Checkbox **Autostart** (Tooltip:
„Start automatically when the PC starts (in the notification area; the gate is
activated automatically)“).

- **Aktivieren:** Das Programm wird beim nächsten Anmelden automatisch gestartet –
  direkt im Infobereich (Tray). Das Gate startet dabei **automatisch** mit den
  zuletzt gespeicherten Einstellungen; die VAD-Steuerung ist dabei immer aktiv
  (also kein Bypass).
- **Deaktivieren:** Der Autostart-Eintrag wird wieder entfernt.
- **Windows:** Eintrag `SileroVADAudioGate` unter
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (kein Administrator nötig).
  Der Eintrag verweist auf die gebaute ausführbare Datei mit dem Argument
  `--autostart`. Wird die Datei bzw. der Ordner verschoben, den Autostart-Schalter
  einmal aus- und wieder einschalten, damit der Eintrag auf den neuen Pfad zeigt.
- **Linux:** Es wird `~/.config/autostart/silero-vad-audio-gate.desktop` angelegt
  bzw. entfernt, mit `Exec=<Pfad zur ausführbaren Datei> --autostart`.

**Gespeicherte Einstellungen:** Eingangsgerät, Ausgangsgerät, Sprachschwelle,
Vorlauf, Nachlauf, der Bypass-Zustand („Disable gate“) sowie die
Rauschunterdrückungs-Einstellungen werden bei jeder Änderung und beim Beenden in
`config.json` im Datenordner gespeichert:

- Standard: neben der ausführbaren Datei (bei `cargo run --release`:
  `target/release/config.json`).
- Umleitung: `SILERO_VAD_AUDIO_GATE_DATA_DIR` auf den gewünschten Ordner setzen
  (Konfiguration und heruntergeladene Modelle/Fallback liegen dort).

Beim normalen Start werden diese Werte wieder geladen (inklusive Bypass-Zustand);
beim Autostart wird das Gate zusätzlich automatisch gestartet. Ist das Modell noch
in Vorbereitung oder fehlt ein gespeichertes Gerät beim Autostart (z. B.
USB-Mikrofon noch nicht bereit), versucht das Programm den Start einige Sekunden
lang erneut. Der Autostart lässt sich unter Windows auch in der
Task-Manager-Verwaltung „Start-Apps“ sehen/deaktivieren.

### Alternativen zu VB-CABLE

Das Programm funktioniert mit jedem virtuellen Audiokabel, das als
Wiedergabe-/Aufnahme-Paar in Windows erscheint. Die Ausgangsliste ist nicht auf
VB-CABLE festgelegt; das Programm bevorzugt VB-CABLE, dann UnitraMic, dann
Voicemeeter-Eingänge.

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
  entsprechenden `Voicemeeter Out …`-Eingang als Mikrofon.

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
    Webcam 16 kHz → Kabel 48 kHz), wird der Ausgang mit `rubato` (hochwertiger
    Sinc-Interpolator) in hoher Qualität umgerechnet. Bei gleicher Rate wird
    nichts umgerechnet.
- Alles läuft lokal und offline (nachdem die Modelle einmal vorhanden sind).
  Es werden keine Audiodaten gespeichert oder übertragen.

## Rauschunterdrückung (DPDFNet)

Mit dem Schalter **Noise Suppression** oben im Fenster lässt sich eine optionale
Rauschunterdrückung auf Basis von **DPDFNet** (Ceva-IP) ein- und ausschalten –
auch im laufenden Betrieb. Das Modell wird in den **VAD settings** gewählt. Der
Denoiser läuft **vor VAD/Gate**: Das Gate sieht dadurch entrauschtes Audio, und
das entrauschte Signal gelangt an den Ausgang. Es ist ein eigener Schalter:
**Voice Detection** schaltet die Rauschunterdrückung nicht ab.

| Auswahl | Modell-ID | Native Rate | ONNX-Größe | Hinweise |
|---|---|---|---|---|
| `DPDFNet-2 (48 kHz)` | `dpdfnet2_48khz_hr` | 48 kHz | ~10,5 MB | Fullband, gutes Qualität/CPU-Verhältnis |
| `DPDFNet-8 (48 kHz)` *(Standard)* | `dpdfnet8_48khz_hr` | 48 kHz | ~14,9 MB | Fullband, höchste Qualität, mehr CPU-Last |
| `DPDFNet Baseline (16 kHz)` | `baseline` | 16 kHz | ~8,7 MB | Schnellstes 16-kHz-Modell |
| `DPDFNet-2 (16 kHz)` | `dpdfnet2` | 16 kHz | ~10,2 MB | Ausgewogenes 16-kHz-Modell |
| `DPDFNet-4 (16 kHz)` | `dpdfnet4` | 16 kHz | ~11,6 MB | Höherwertiges 16-kHz-Modell |
| `DPDFNet-8 (16 kHz)` | `dpdfnet8` | 16 kHz | ~14,5 MB | Bestes 16-kHz-Modell |

- **Download:** Die Modelle sind **nicht** im Repository (siehe `.gitignore`). Beim
  ersten Start der Rauschunterdrückung wird das gewählte Modell automatisch nach
  `<Datenordner>/models/dpdfnet/` (Standard: `models/dpdfnet/` neben der
  ausführbaren Datei) heruntergeladen und geprüft (Dateigröße und SHA-256), mit
  bis zu drei Versuchen. Manueller Download:
  `https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/<Datei>.onnx`
  (z. B. `dpdfnet2_48khz_hr.onnx`) in diesen Ordner (oder in `models/dpdfnet/` im
  Projektordner, der ebenfalls geprüft wird).
- **Abtastraten:** Die 48-kHz-HR-Modelle verarbeiten Fullband-Audio direkt. Die
  16-kHz-Modelle rechnen den Eingang auf 16 kHz herunter und wieder hoch, dadurch
  fehlen Frequenzen über 8 kHz im Ausgang (für Sprachchat in Ordnung, kein Fullband).
- **Latenz:** Der Streaming-Frontend fügt ca. **40 ms** hinzu (20 ms Fenster + Hop).
  Das kommt bei aktivierter Rauschunterdrückung zur Gate-Latenz dazu.
- **CPU:** Anhaltswerte für einen Kern bei 48 kHz und einem Stream: DPDFNet-2
  48 kHz ≈ 0,15× Echtzeit, DPDFNet-8 48 kHz ≈ 0,38×, DPDFNet-4 16 kHz ≈ 0,17×.
  Bei Aussetzern ein kleineres Modell wählen.
- **Mono:** DPDFNet verarbeitet einen Kanal; Stereo-Eingang wird auf Mono gemischt
  und das entrauschte Mono-Signal auf alle Ausgangskanäle geschrieben.
- Modell und Variante lassen sich nur im gestoppten Zustand ändern (wie die
  übrigen VAD-Einstellungen). Der Schalter **Noise Suppression** selbst
  funktioniert auch im laufenden Betrieb; fehlt das gewählte Modell, wird es bei
  Bedarf heruntergeladen.

## Einstellungen

| Einstellung | Standard | Bedeutung |
|---|---|---|
| Sprachschwelle | 0,50 | 0,01–0,99. Niedriger = empfindlicher (mehr Fehlauslöser bei Rauschen), höher = strenger. |
| Pre-roll max. | 250 ms | 0–2000 ms. Obergrenze für den adaptiven Vorlauf-Puffer; schützt Wortanfänge. Kleiner = weniger Latenz (0 = maximale Latenzreduzierung, Wortanfänge können abgeschnitten werden). |
| Nachlauf | 300 ms | 0–2000 ms. Hält das Gate nach der letzten Sprache offen, schützt Satzenden; verlängert nicht die Laufzeit-Latenz. |
| Noise suppression | an | Aktiviert die DPDFNet-Rauschunterdrückung vor VAD/Gate (unabhängig von „Disable gate“). |
| Noise suppression model | DPDFNet-8 (48 kHz) | DPDFNet-Variante (siehe Tabelle oben); wird bei Bedarf automatisch heruntergeladen. |

Geräteauswahl, Vorlauf, Nachlauf und das Rauschmodell lassen sich nur im
gestoppten Zustand ändern. Die Sprachschwelle kann auch im laufenden Betrieb durch
Ziehen der Markierung auf dem Sprachwahrscheinlichkeits-Balken geändert werden.
Die Schalter **Voice Detection** und **Noise Suppression** oben sowie die
Autostart-Checkbox können jederzeit geändert werden.

## Latenz verstehen und reduzieren

Die hörbare Verzögerung setzt sich aus mehreren Abschnitten zusammen. Gemessene
Anhaltswerte unter Windows 11, 48 kHz, VB-CABLE mit Standardeinstellungen:

| Abschnitt | Typische Latenz | Stellschraube |
|---|---|---|
| DPDFNet-Rauschunterdrückung (optional) | ca. 0,04 s (20 ms Fenster + Hop) | Rauschunterdrückung abschalten, falls nicht nötig |
| VAD-Gate inkl. adaptivem Vorlauf | ca. 0,08–0,12 s (bei Pre-roll max. 250 ms; ohne Vorlauf ca. 0,06 s) | „Pre-roll max.“ senken (z. B. 80–100 ms) |
| Shared-Mode-Audioströme (Eingang + Ausgang) | ca. 2 × 20–25 ms | kaum; Puffergröße wird automatisch gewählt |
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

- **„The device does not support 32-bit float audio streams in shared mode“ /
  „No supported sample rate was found“:** Manche Geräte unterstützen im
  Shared-Modus nur bestimmte Formate/Raten. Das Programm probiert automatisch
  passende Kanalzahlen und Raten; schlägt das fehl, in den Windows-Soundeinstellungen
  des Geräts ein unterstütztes Format setzen oder ein anderes Gerät wählen.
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
- **Audio-Stream-Fehler / „Stopped due to an audio error“:** Gerät wurde getrennt
  oder von einem anderen Programm im exklusiven Modus übernommen. Fehlermeldung
  prüfen und erneut starten.
- **Kein virtuelles Kabel in der Ausgangsliste:** Das Programm funktioniert auch
  mit normalen Ausgängen (z. B. Lautsprecher). Für ein Mikrofon für andere
  Programme VB-CABLE installieren und danach **Refresh** klicken.
- **Modell der Rauschunterdrückung lässt sich nicht herunterladen:** Internetverbindung
  prüfen oder die ONNX-Datei manuell von
  `https://huggingface.co/Ceva-IP/DPDFNet/resolve/main/onnx/<Datei>.onnx` laden und
  nach `<Datenordner>/models/dpdfnet/` legen (der genaue Pfad steht in der
  Fehlermeldung).
- **Aussetzer / hohe CPU mit Rauschunterdrückung:** `DPDFNet-2 (48 kHz)` oder
  `DPDFNet Baseline (16 kHz)` statt `DPDFNet-8` wählen; DPDFNet-8 braucht bei
  48 kHz etwa 2,5× so viel CPU wie DPDFNet-2.
- **Rauschunterdrückung scheint nichts zu tun:** Sie ist unabhängig von **Voice
  Detection**; den Schalter **Noise Suppression** oben und die Statuszeile prüfen
  (dort steht bei laufendem Betrieb das aktive Modell). Die 16-kHz-Modelle
  entfernen Frequenzen über 8 kHz – für Fullband ein 48-kHz-HR-Modell verwenden.

## Dateien

| Datei | Zweck |
|---|---|
| `Cargo.toml`, `Cargo.lock` | Rust-Paketmanifest und fixierte Abhängigkeitsversionen |
| `src/main.rs` | Einstiegspunkt, Fenstereinrichtung, Option `--autostart` |
| `src/app.rs` | egui-Benutzeroberfläche und Anwendungszustand |
| `src/audio.rs` | `cpal`-Geräteauflistung und Audioströme |
| `src/gate.rs` | Gate-Logik, Vorlauf/Nachlauf und Audio-Verarbeitungspipeline |
| `src/vad.rs`, `src/onnx.rs` | Silero-VAD-Inferenz über ONNX Runtime (`ort`) |
| `src/denoise.rs` | Optionaler DPDFNet-Rauschunterdrückungs-Frontend |
| `src/resample.rs` | Streaming-Resampler (`rubato`) |
| `src/model.rs` | Modellerkennung, -Download und -Prüfung |
| `src/config.rs` | Einstellungsspeicherung (`config.json`) |
| `src/tray.rs`, `src/autostart.rs` | Tray-Symbol und Autostart-Integration |
| `assets/icon.png`, `assets/icon.ico` | Programmsymbole (Rust bettet `icon.png` in Fenster und Tray ein) |
| `assets/screenshot.png` | Screenshot der Benutzeroberfläche (für diese README verwendet) |
| `models/silero_vad.onnx` | Silero-VAD-Modell (v6.3, ONNX) – **nicht im Git** (siehe `.gitignore`); wird von der Rust-Binary bei Bedarf automatisch heruntergeladen (siehe „Modell herunterladen“) |
| `<Datenordner>/models/dpdfnet/*.onnx` | DPDFNet-Rauschunterdrückungsmodelle – **nicht im Git**; werden beim ersten Verwenden einer Variante automatisch heruntergeladen |
| `README.md`, `README_de.md` | Englische und deutsche Dokumentation |
| `LICENSE` | MIT-Lizenz für dieses Projekt |
| `.gitignore` | Ignoriert Build-Ausgaben, Caches, Logs und Modelldateien |

## Herkunft und Lizenzen

- **Silero VAD** – <https://github.com/snakers4/silero-vad>, MIT-Lizenz.
  Das ONNX-Modell stammt aus diesem Repository
  (`src/silero_vad/data/silero_vad.onnx`, Commit `57053ec…`, v6.3) und ist nicht
  im Git (siehe Abschnitt „Modell herunterladen (Silero VAD)“). Fehlt die Datei,
  lädt die Rust-Binary sie beim Start herunter.
- **DPDFNet** (Rauschunterdrückung) – <https://github.com/ceva-ip/DPDFNet>,
  Modelle auf <https://huggingface.co/Ceva-IP/DPDFNet>, **Apache-2.0** (Ceva-IP).
  Die ONNX-Modelle sind nicht im Git; sie werden bei Bedarf heruntergeladen. Das
  Streaming-STFT-Frontend in `src/denoise.rs` folgt der
  `DPDFNetDenoiser`-Implementierung aus dem Upstream-Paket `dpdfnet` 0.6.0
  (Apache-2.0).
- Vom Projekt verwendete Rust-Crates (u. a. `eframe`/`egui`, `cpal`, `ort`, `rubato`,
  `rustfft`, `ureq`, `sha2`, `serde`/`serde_json`, `image`, `tray-icon`,
  `crossbeam-channel`/`crossbeam-queue`) unterliegen ihren jeweiligen Lizenzen;
  siehe `Cargo.lock` und die Lizenzangaben der Crates.
- Die Programmsymbol-Assets `assets/icon.png` und `assets/icon.ico` gehören zu
  diesem Projekt.

## Lizenz

Der eigene Quellcode, die Dokumentation und die Projekt-Assets (u. a. der
Rust-Quellcode unter `src/`, `assets/icon.*`, `README.md` und `README_de.md`)
stehen unter der **MIT-Lizenz** – siehe [`LICENSE`](LICENSE).

Die Drittkomponenten und Modelle (Silero-VAD-Modell, DPDFNet-Modelle und
angelehntes Streaming-Frontend, Rust-Crates, Rust-ONNX-Runtime-Binärdateien)
unterliegen weiterhin ihren eigenen Lizenzen (siehe oben). Die MIT-Lizenz dieses
Projekts ersetzt diese nicht; bei einer Weitergabe von Binärdateien oder Modellen
sind die Bedingungen der Drittkomponenten zusätzlich zu beachten.

## Rechtlicher Hinweis

Das Programm verarbeitet und leitet Audioinhalte weiter. Werden Stimmen Dritter
aufgezeichnet oder weitergegeben, sind die anwendbaren Datenschutz- und
Medienrechte zu beachten (z. B. Einwilligung der Betroffenen).

# Soundify

[English](README.md) · Deutsch

Soundify ist ein Wavetable-Synthesizer für alle, die Musik und Klänge machen: eine App, die sich selbst aktualisiert, und ein VST3- und CLAP-Plugin für Musikprogramme. Er läuft unter Windows 10/11 und Linux.

![Soundify spielt einen Akkord: drei Oszillatoren, Filter, Hüllkurven, LFOs und die Klaviatur](docs/images/synth.png)

## Herunterladen

**Am einfachsten: der [Creative Hub](https://github.com/spoerkfabian-oss/Creative-Hub).** Er installiert Soundify und die anderen Programme der Reihe und hält sie aktuell.

| System | Datei | Was drin ist |
|---|---|---|
| Windows 10/11 | [Soundify-setup.exe](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-setup.exe) | App und Plugins, installiert sich selbst |
| Windows 10/11 | [Soundify-plugins-windows-x64.zip](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-plugins-windows-x64.zip) | nur die Plugins, zum Kopieren |
| Zorin OS 17+, Ubuntu 22.04+, Debian 12+ | [Soundify-amd64.deb](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-amd64.deb) | App und Plugins |
| Fedora | [Soundify-x86_64.rpm](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-x86_64.rpm) | App und Plugins |
| Andere Linux-Systeme | [Soundify-linux-x86_64.tar.gz](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-linux-x86_64.tar.gz) | App und Plugins, zum Entpacken |
| Linux | [Soundify-plugins-linux-x86_64.zip](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-plugins-linux-x86_64.zip) | nur die Plugins, zum Kopieren |

**Windows 10/11:** [Soundify-setup.exe](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-setup.exe) herunterladen und öffnen, oder in der PowerShell:

```powershell
irm "https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-setup.exe" -OutFile "$env:TEMP\Soundify-setup.exe"; Start-Process "$env:TEMP\Soundify-setup.exe"
```

Das installiert die App und legt die Plugins nach `%LOCALAPPDATA%\Programs\Common\VST3` und `...\CLAP`.

> Die Windows-Dateien sind nicht signiert, deshalb warnt Windows vielleicht: „Weitere Informationen“, dann „Trotzdem ausführen“. Mach das nur bei Dateien von der [Releases-Seite](https://github.com/spoerkfabian-oss/Soundify/releases) dieses Projekts. GitHub Actions baut sie aus dem Quelltext hier; wenn du sicher sein willst, vergleiche die SHA-256 auf der Release-Seite.

**Zorin OS 17+, Ubuntu 22.04+, Debian 12+:** [Soundify-amd64.deb](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-amd64.deb) herunterladen und doppelklicken, oder im Terminal:

```bash
wget -O /tmp/Soundify-amd64.deb https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-amd64.deb && sudo apt-get install -y /tmp/Soundify-amd64.deb
```

**Fedora:** [Soundify-x86_64.rpm](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-x86_64.rpm) herunterladen und doppelklicken, oder im Terminal:

```bash
sudo dnf install -y https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-x86_64.rpm
```

Beide Pakete installieren die App mit Menüeintrag und die Plugins (`/usr/lib/vst3`, `/usr/lib/clap`). Bei einem Update fragt das System nach deinem Passwort. Lösche Kopien, die du früher von Hand installiert hast, sonst verdecken sie das Paket: `~/.local/bin/soundify`, `~/.local/share/applications/soundify.desktop`, `~/.vst3/Soundify.vst3`, `~/.clap/Soundify.clap`.

**Andere Linux-Systeme:** `Soundify-linux-x86_64.tar.gz` von den [Releases](https://github.com/spoerkfabian-oss/Soundify/releases/latest) entpacken. `soundify` starten; `Soundify.vst3` nach `~/.vst3` und `Soundify.clap` nach `~/.clap` kopieren.

Die App sucht bei jedem Start nach Updates, **Check for updates** sofort.

## Höhepunkte

**Fünf Arten von Oszillatoren.** Jeder der drei Hauptoszillatoren spielt Wavetables, Aufnahmen, Körner (Granular), ein Spektrum zum Dehnen und Einfrieren oder ganze Instrumente. Eigene Wavetables kannst du zeichnen, importieren oder als Formel schreiben.

![Der Wavetable-Editor mit Welle, Obertönen, Einzelbildern und einer Formel](docs/images/wavetables.png)

**Alles kann sich bewegen.** Zieh eine Hüllkurve, einen LFO oder ein Makro auf einen Regler. Die Matrix zeigt jede Verbindung, mit zweiter Quelle und Kurve.

![Die Modulationsmatrix](docs/images/matrix.png)

**Zwölf Effekte in drei Ketten.** Von Hall und Echo bis zum Convolver mit eigenen Räumen, in jeder Reihenfolge.

![Die Effekte eines Flächenklangs](docs/images/effects.png)

**Muster.** Ein Arpeggiator und eine Pianorolle mit zwölf Mustern, von einer Taste gestartet oder im Takt deines Songs.

![Der Sequencer spielt eine Basslinie](docs/images/sequencer.png)

**158 Presets für alle Musikrichtungen.** Suchen, Favoriten merken, zwei Klänge vergleichen oder einen neuen würfeln.

![Die Preset-Auswahl](docs/images/presets.png)

**Ein Lernbuch im Programm.** 13 kurze Kapitel auf Deutsch und Englisch, mit echten Reglern und Klängen zum Ausprobieren.

![Das Lernbuch](docs/images/book.png)

## Benutzen

1. Klick auf **▶ Self-test**, um den Klang zu hören.
2. Spielen: auf die Klaviatur klicken, die Tasten A S D F G H J K am Computer nehmen (nur in der App) oder ein MIDI-Keyboard anschließen. Gehaltene Tasten leuchten.
3. Klick oben auf den Namen (**Presets**) und such dir einen Klang aus.
4. Zieh einen Regler nach oben oder unten. Ein Doppelklick stellt ihn zurück.
5. Klick auf **?** für das Lernbuch.

**Im Musikprogramm:** nach der Installation nach neuen Plugins suchen lassen und Soundify wählen. Der Klang wird mit dem Projekt gespeichert.

**Zu [Musiton](https://github.com/spoerkfabian-oss/Musiton):** in der App übergibt **Send to Musiton** die zuletzt gespielte Taste als Aufnahme.

Alles Weitere, auch wie Claude Code mit dir Klänge baut, steht auf Englisch in [docs/GUIDE.md](docs/GUIDE.md).

## Selbst bauen

[Rust](https://rustup.rs) installieren (unter Windows mit den Visual-Studio-C++-Werkzeugen), dann die App starten:

```bash
cargo run --release -p soundify-app
```

Oder die Plugins bauen:

```bash
cargo xtask bundle soundify-plugin --release
```

Nach dem Ändern einer Bibliothek die Lizenzliste neu schreiben; die Prüfung verlangt es:

```bash
cargo xtask licences
```

Tests und die nötigen Linux-Pakete: [CLAUDE.md](CLAUDE.md). Wie es funktioniert: [ARCHITECTURE.md](ARCHITECTURE.md). Was als Nächstes kommt: [ROADMAP.md](ROADMAP.md).

## Timesaver

Wenn etwas ruckelt, zeigt [Timesaver](https://github.com/spoerkfabian-oss/Timesaver), warum. Starte beide Programme und klick in Timesaver auf **Live**. Ist es installiert, misst es auch im Hintergrund. Soundify behält die Messwerte auf diesem Computer; zum Abschalten klick auf **⚙**, **Files and updates** und **Let Timesaver watch**. Das Plugin enthält es nicht. Mehr dazu: [docs/GUIDE.md](docs/GUIDE.md#find-stutters-with-timesaver).

## Die Reihe

| Programm | Was es ist | Systeme |
|---|---|---|
| [Creative Hub](https://github.com/spoerkfabian-oss/Creative-Hub) | Installiert, aktualisiert und startet die Programme | Windows, Linux |
| [Ungine](https://github.com/spoerkfabian-oss/Ungine) | Spiele-Engine mit Editor | Windows, Linux |
| [Musiton](https://github.com/spoerkfabian-oss/Musiton) | Musikprogramm (DAW) | Windows, Linux |
| [Soundify](https://github.com/spoerkfabian-oss/Soundify) | Wavetable-Synthesizer, App und Plugin | Windows, Linux |
| [Ambiton](https://github.com/spoerkfabian-oss/Ambiton) | Synthesizer für Geräusche und Effekte | Windows, Linux |
| [Timesaver](https://github.com/spoerkfabian-oss/Timesaver) | Profiler für Code und Bilder | Windows, Linux |
| [Knowlify](https://github.com/spoerkfabian-oss/Knowlify) | Notizen und Leinwand | Windows, Linux |
| [SysMon](https://github.com/spoerkfabian-oss/SysMon) | Systemmonitor | Linux |
| [Vaultiton](https://github.com/spoerkfabian-oss/Vaultiton) | Archiv für Presets und Dateien | Windows, Linux |

## Lizenz

[GPL-3.0](LICENSE). Die Bibliotheken und Schriften darin haben eigene Lizenzen: [THIRD-PARTY.txt](THIRD-PARTY.txt), in der App unter **⚙**, **Licences**.

Die eingebauten und herunterladbaren Instrumente stammen aus der [Versilian Community Sample Library](https://github.com/sgossner/VCSL), die gemeinfrei ist (CC0).

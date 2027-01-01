# Soundify

English · [Deutsch](README.de.md)

Soundify is a wavetable synthesizer for everybody who makes music and sounds: a desktop app that updates itself, and a VST3 and CLAP plugin for music programs. It runs on Windows 10/11 and Linux.

![Soundify plays a chord: three oscillators, filter, envelopes, LFOs and the piano](docs/images/synth.png)

## Download

**Easiest: the [Creative Hub](https://github.com/spoerkfabian-oss/Creative-Hub).** It installs Soundify and the other apps of the suite and keeps them up to date.

| System | File | What is in it |
|---|---|---|
| Windows 10/11 | [Soundify-setup.exe](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-setup.exe) | app and plugins, installs itself |
| Windows 10/11 | [Soundify-plugins-windows-x64.zip](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-plugins-windows-x64.zip) | only the plugins, to copy by hand |
| Zorin OS 17+, Ubuntu 22.04+, Debian 12+ | [Soundify-amd64.deb](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-amd64.deb) | app and plugins |
| Fedora | [Soundify-x86_64.rpm](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-x86_64.rpm) | app and plugins |
| Other Linux | [Soundify-linux-x86_64.tar.gz](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-linux-x86_64.tar.gz) | app and plugins, to unpack |
| Linux | [Soundify-plugins-linux-x86_64.zip](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-plugins-linux-x86_64.zip) | only the plugins, to copy by hand |

**Windows 10/11:** download [Soundify-setup.exe](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-setup.exe) and open it, or in PowerShell:

```powershell
irm "https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-setup.exe" -OutFile "$env:TEMP\Soundify-setup.exe"; Start-Process "$env:TEMP\Soundify-setup.exe"
```

This installs the app and puts the plugins into `%LOCALAPPDATA%\Programs\Common\VST3` and `...\CLAP`.

> The Windows files are not signed, so Windows may warn you: "More info", then "Run anyway". Only do this with files from this repository's [Releases page](https://github.com/spoerkfabian-oss/Soundify/releases). GitHub Actions builds them from the source code here; compare the SHA-256 on the release page if you want to be sure.

**Zorin OS 17+, Ubuntu 22.04+, Debian 12+:** download [Soundify-amd64.deb](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-amd64.deb) and open it with a double-click, or in a terminal:

```bash
wget -O /tmp/Soundify-amd64.deb https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-amd64.deb && sudo apt-get install -y /tmp/Soundify-amd64.deb
```

**Fedora:** download [Soundify-x86_64.rpm](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-x86_64.rpm) and open it with a double-click, or in a terminal:

```bash
sudo dnf install -y https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-x86_64.rpm
```

Both packages install the app with its menu entry and the plugins (`/usr/lib/vst3`, `/usr/lib/clap`). For an update, the system asks for your password. Delete copies you installed by hand before, or they hide the package: `~/.local/bin/soundify`, `~/.local/share/applications/soundify.desktop`, `~/.vst3/Soundify.vst3`, `~/.clap/Soundify.clap`.

**Other Linux systems:** unpack `Soundify-linux-x86_64.tar.gz` from the [releases](https://github.com/spoerkfabian-oss/Soundify/releases/latest). Start `soundify`; copy `Soundify.vst3` to `~/.vst3` and `Soundify.clap` to `~/.clap`.

The app looks for updates at every start; **Check for updates** does it at once.

## Highlights

**Five kinds of oscillators.** Each of the three main oscillators plays wavetables, recordings, grains, a spectrum that you can stretch and freeze, or whole instruments. Draw your own wavetables, import them, or write a formula.

![The wavetable editor with wave, harmonics, frames and a formula](docs/images/wavetables.png)

**Everything can move.** Drag an envelope, an LFO or a macro onto a knob. The matrix lists every connection, with a second source and a curve.

![The modulation matrix](docs/images/matrix.png)

**Twelve effects in three chains.** From reverb and delay to a convolver with your own rooms, in any order.

![The effects of a pad sound](docs/images/effects.png)

**Patterns.** An arpeggiator and a piano roll with twelve patterns, started by a key or running with your song.

![The sequencer plays a bass line](docs/images/sequencer.png)

**158 presets for all kinds of music.** Search, mark favourites, compare two sounds, or roll the dice for a new one.

![The preset browser](docs/images/presets.png)

**A learning book inside.** 13 short chapters in English and German, with real knobs and sounds to try.

![The learning book](docs/images/book.png)

## Use

1. Click **▶ Self-test** to hear the current sound.
2. Play: click the piano, use the keys A S D F G H J K on your computer (app only), or connect a MIDI keyboard. Keys that are held light up.
3. Click the name at the top (**Presets**) and choose a sound.
4. Drag a knob up or down. Double-click brings back the default.
5. Click **?** for the learning book.

**In your music program:** scan for new plugins after the installation and choose Soundify. The sound is saved with your project.

**To [Musiton](https://github.com/spoerkfabian-oss/Musiton):** in the app, **Send to Musiton** hands over the last played key as a recording.

Everything else, also how Claude Code can build sounds with you: [docs/GUIDE.md](docs/GUIDE.md).

## Build from source

Install [Rust](https://rustup.rs) (on Windows with the Visual Studio C++ build tools), then start the app:

```bash
cargo run --release -p soundify-app
```

Or build the plugins:

```bash
cargo xtask bundle soundify-plugin --release
```

After changing a library, write the list of licences anew; the check asks for it:

```bash
cargo xtask licences
```

Tests and the Linux packages needed: [CLAUDE.md](CLAUDE.md). How it works: [ARCHITECTURE.md](ARCHITECTURE.md). What comes next: [ROADMAP.md](ROADMAP.md).

## Timesaver

If something stutters, [Timesaver](https://github.com/spoerkfabian-oss/Timesaver) shows why. Start both programs and click **Live** in Timesaver. If it is installed, it also measures in the background. Soundify keeps the measurements on this computer; to switch this off, click **⚙**, **Files and updates** and **Let Timesaver watch**. The plugin does not contain it. More: [docs/GUIDE.md](docs/GUIDE.md#find-stutters-with-timesaver).

## The suite

| App | What it is | Systems |
|---|---|---|
| [Creative Hub](https://github.com/spoerkfabian-oss/Creative-Hub) | Installs, updates and starts the suite | Windows, Linux |
| [Ungine](https://github.com/spoerkfabian-oss/Ungine) | Game engine with editor | Windows, Linux |
| [Musiton](https://github.com/spoerkfabian-oss/Musiton) | Digital audio workstation | Windows, Linux |
| [Soundify](https://github.com/spoerkfabian-oss/Soundify) | Wavetable synthesizer, app and plugin | Windows, Linux |
| [Ambiton](https://github.com/spoerkfabian-oss/Ambiton) | Foley and sound-effect synthesizer | Windows, Linux |
| [Timesaver](https://github.com/spoerkfabian-oss/Timesaver) | Profiler for code and frames | Windows, Linux |
| [Knowlify](https://github.com/spoerkfabian-oss/Knowlify) | Notes and canvas | Windows, Linux |
| [SysMon](https://github.com/spoerkfabian-oss/SysMon) | System monitor | Linux |
| [Vaultiton](https://github.com/spoerkfabian-oss/Vaultiton) | Archive for presets and assets | Windows, Linux |

## Licence

[GPL-3.0](LICENSE). The libraries and fonts inside have their own licences: [THIRD-PARTY.txt](THIRD-PARTY.txt), in the app under **⚙**, **Licences**.

The built-in and downloadable instruments come from the [Versilian Community Sample Library](https://github.com/sgossner/VCSL), which is in the public domain (CC0).

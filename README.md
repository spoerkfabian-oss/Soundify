# Soundify

A wavetable synthesizer for Windows 10/11 and Linux: a desktop app that updates itself, and a VST3/CLAP plugin.

Now: two wavetable oscillators with up to 16 unison voices, sub oscillator, noise, 16 notes, four built-in wavetables with 2D/3D display, amp envelope, on-screen piano. Coming: warp modes, filter, modulation, effects, presets — see [ROADMAP.md](ROADMAP.md).

## Install on Windows

In PowerShell:

```powershell
irm "https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-setup.exe" -OutFile "$env:TEMP\Soundify-setup.exe"; Start-Process "$env:TEMP\Soundify-setup.exe"
```

This installs the app and puts the plugins into `%LOCALAPPDATA%\Programs\Common\VST3` and `...\CLAP`. Scan for plugins in your DAW afterwards. The app looks for updates at every start; **Check for updates** does it at once.

## Install on Linux

Download `Soundify-linux-x86_64.tar.gz` from the [releases](https://github.com/spoerkfabian-oss/Soundify/releases/latest) and unpack it. Start `soundify`; copy `Soundify.vst3` to `~/.vst3` and `Soundify.clap` to `~/.clap`.

## Use

- **▶ Self-test** plays a phrase with the current sound.
- Keys (app only; in a DAW use its MIDI): A S D F G H J K L for white, W E T Y/Z U O P for black keys, arrow left/right for the octave. Or click the piano.
- Knobs: drag up/down, Shift for fine steps, mouse wheel, double-click for the default.
- Click a waveform to switch between 2D and 3D.

## Build

Install [Rust](https://rustup.rs) (on Windows with the Visual Studio C++ build tools), then:

```bash
cargo run --release -p soundify-app
```

```bash
cargo xtask bundle soundify-plugin --release
```

All steps, tests and the Linux packages needed: [CLAUDE.md](CLAUDE.md). How it works: [ARCHITECTURE.md](ARCHITECTURE.md).

## Licence

[GPL-3.0](LICENSE).

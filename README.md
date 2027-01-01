# Soundify

A wavetable synthesizer for Windows 10/11 and Linux: a desktop app that updates itself, and a VST3/CLAP plugin.

Now: three wavetable oscillators with up to 16 unison voices and two warps each from 19 (Bend, Sync, FM, Ring, Fold, Formant, ...), sub oscillator, noise, 16 notes or one with legato and glide, 40 built-in wavetables with a 3D landscape to drag in, own wavetables (import sound files, draw, set harmonics, formulas, morphing), recordings (WAV, MP3, FLAC, OGG, AIFF) played over the keys, in loops, as grains or as a bundle of tones (stretch, freeze, bend), instruments of many recordings (SFZ files, built in or to download), two filters (27 types: low, high, band, notch, peak, ladder, comb, vowel, phaser, pairs of cutoffs, types that morph, dirty ladders, formant, ring modulator) with drive, side by side or in series, four envelopes, ten LFOs with shapes you draw, random values or chaos, eight macros, a live view of waveform and frequencies, an arpeggiator, a clip sequencer (twelve patterns with piano roll, chance per note and MIDI import, started by keys or running with the song), on-screen piano, twelve effects in any order (Hyper/Dimension, twelve distortions, flanger, phaser, chorus, delay, compressor with multiband, reverb as hall, plate, vintage or shimmer, EQ, frequency shifter, utility, convolver with ten rooms or your own), three effect chains and a splitter. 158 presets for all kinds of music with a browser, favourites and your own sounds, undo, A/B to compare, and a dice for new ones. What comes next: [ROADMAP.md](ROADMAP.md).

## Install on Windows

In PowerShell:

```powershell
irm "https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-setup.exe" -OutFile "$env:TEMP\Soundify-setup.exe"; Start-Process "$env:TEMP\Soundify-setup.exe"
```

This installs the app and puts the plugins into `%LOCALAPPDATA%\Programs\Common\VST3` and `...\CLAP`. Scan for plugins in your DAW afterwards. The app looks for updates at every start; **Check for updates** does it at once.

## Install on Linux

**Zorin OS 17+, Ubuntu 22.04+, Debian 12+:** download [Soundify-amd64.deb](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-amd64.deb) and open it with a double-click, or in a terminal:

```bash
wget -O /tmp/Soundify-amd64.deb https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-amd64.deb && sudo apt-get install -y /tmp/Soundify-amd64.deb
```

This installs the app with its menu entry and the plugins (`/usr/lib/vst3`, `/usr/lib/clap`). The app updates itself; the system asks for your password. Delete copies you installed by hand before, or they hide the package: `~/.local/bin/soundify`, `~/.local/share/applications/soundify.desktop`, `~/.vst3/Soundify.vst3`, `~/.clap/Soundify.clap`.

**Fedora:** download [Soundify-x86_64.rpm](https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-x86_64.rpm) and open it with a double-click, or in a terminal:

```bash
sudo dnf install -y https://github.com/spoerkfabian-oss/Soundify/releases/latest/download/Soundify-x86_64.rpm
```

**Other systems:** unpack `Soundify-linux-x86_64.tar.gz` from the [releases](https://github.com/spoerkfabian-oss/Soundify/releases/latest). Start `soundify`; copy `Soundify.vst3` to `~/.vst3` and `Soundify.clap` to `~/.clap`.

## Use

- **Send to Musiton** in the title bar (app) renders the last played key, held for a bar, or one round of the pattern, and hands it to Musiton (build-213 or newer), which shows it as soon as it is open.
- **?** beside the self-test opens the learning book, in English or German: 13 short chapters from the first sound to troubleshooting, with real knobs and buttons that load a sound to try. **Back to my sound** ends the lesson.
- **▶ Self-test** plays a phrase with the current sound.
- **🎲** beside the preset name plays a new sound by chance. Right-click it to choose **how wild**: from almost the same as now to completely new. **⟲** goes back.
- **Edit** above a wavetable: Shift + click chooses several frames; **Formula** draws them, **Morph** fills in between, **Change** smooths, aligns, reverses.
- Presets: **⏴** and **⏵** beside the name step through them. Click the name for the page with all of them: categories, search, **☆** for favourites; one click loads a sound. To keep your own, type a name (and a category) there and click **Save**. A `*` behind the name means that you changed something. In the presets, macro 1 (and the mod wheel) opens the filter, macro 2 is the reverb, macro 3 the delay, macro 4 the distortion.
- **⟲** and **⟳** undo and redo up to 100 steps (app: also Ctrl+Z and Ctrl+Y). **A** / **B** keeps two sounds to compare: click to change over, right-click to copy this one to the other side.
- The app opens with the sound you had last. Your presets are files in `%APPDATA%\Soundify\presets` (Windows) or `~/.config/soundify/presets` (Linux), the same for app and plugin.
- The app's window: drag its top row to move it, double-click there for full size, drag an edge or corner to resize; everything in it grows with it. If that does not work on your system, click **⚙**, **Look** and **Title bar of the system**.
- **⚙** opens the settings of the app. **Sound**: which output plays, sample rate, block size (small answers faster, large stutters less; Windows decides about small ones itself) and how many notes sound at a time. **MIDI**: which keyboards, one channel or all, a light or heavy touch, vibrato of the mod wheel. **Look**: 3D or 2D waves, explanations, title bar. **Files and updates**: folders of your presets and downloaded instruments, updates at the start, Timesaver. They belong to the app, not to a sound, and the plugin has none of them.
- The plugin's window: choose its size with **🔍** beside the self-test, then close and open it.
- Live view: the waveform and the frequencies of what is playing stand beside the name. Click them for a large window; there the mouse shows frequency, key and loudness.
- MIDI keyboards (app): connect one and play. The **MIDI** button in the top row shows their names and switches them off, which other programs on Windows may need.
- Pitch wheel (range: **BEND** beside MASTER), mod wheel (vibrato) and sustain pedal work in the app and in a DAW.
- Keys (app only; in a DAW use its MIDI): A S D F G H J K L for white, W E T Y/Z U O P for black keys, arrow left/right for the octave. Or click the piano.
- Knobs: drag up/down, Shift for fine steps, mouse wheel, double-click for the default. While you turn one, its exact value is shown beside it.
- Modulation: drag **ENV**, **LFO**, a **MACRO** or **VELO / NOTE / WHEEL** onto a knob. The ring shows how far it moves, the dot where it is now. Point at a source, and everything it moves lights up, also the buttons that lead to knobs that are not on the screen. Right-click the knob to change or remove it; the page **MATRIX** lists everything; there, **via** chooses a second source that decides how much arrives, and **Curve** bends the way. **Aftertouch** and **Random** (one value per note) are in the menus.
- LFO shape: double-click adds or removes a point, drag points, drag a line up or down to bend it. The menu beside **SYNC** has ready-made shapes, random values and chaos. **SYNC** follows the tempo (app: the BPM field; plugin: the DAW).
- **DELAY** and **RISE** let an LFO begin later and slowly, **SMOOTH** rounds its jumps. Envelopes have **DELAY**, **HOLD** and **CURVE** (how the attack rises).
- Click a waveform to switch between 2D and 3D.
- **ARP** plays held keys one after the other: switch it on, hold a chord, paint the bars (loudness of every step, at the bottom a rest); the numbers below are semitones. **HOLD** goes on after you let go.
- **MIX** shows loudness, place and filters of all sources. In the filter section, **1** and **2** choose the filter; **1 ➡ 2** puts them in series. Types with two parts have a field **MORPH**.
- **MONO** plays one note at a time, as basses and leads often need it: the newest key counts, and when you let go, the one before is back. With **LEGATO**, a key pressed before you let go of the last one only changes the pitch. **GLIDE** is the time the pitch takes from note to note, also without MONO; **ALWAYS** glides even if the last key is up.
- Small number fields (OCT, SEMI, FINE, PITCH, UNISON) work like knobs: drag up/down. OCT and SEMI move in steps; PITCH glides, for example with an envelope for a kick drum.
- Effect chains: **Main**, **FX 1** and **FX 2** stand above the list of effects, each with all twelve effects, so an effect can be used up to three times. On the page **MIX**, the menu below a source or filter sends it to a chain. FX 1 and FX 2 end past the effects of Main, or with **INTO MAIN** go through them.
- Spectral: click the name of an oscillator, for example **OSC A**, choose **Spectral** and import a recording. SCAN is its speed; at 0 it stands still, and START (the line in the picture) chooses where. STRETCH and SHIFT bend the tones, from bells to metal; SMEAR lets them hang on; CLEAN keeps only the loud ones.
- Instruments: click the name of an oscillator and choose **Instrument**. The menu beside it holds three that are built in, 24 to download (⬇ with their size; one click, then they are there for app and plugin), and **Open SFZ file…** for your own. SFZ files need their recordings beside them, and a DAW project only remembers where they are.
- Splitter: **SPLIT** in the chain Main shares the sound: low and high, low, middle and high, or middle and sides. The first part stays in Main, the others go to FX 1 and FX 2, so that for example only the high tones are distorted.
- Rooms: switch **Convolver** on in **FX** and choose a room in its menu. **Import room…** takes an impulse response (WAV, AIFF, FLAC, MP3, OGG), of which the first 6 seconds count. It is saved with the DAW project.
- Effects: click **FX** below the name (**OSC** goes back). Click an effect to switch it on, drag it up or down to change the order. ENV, LFO and macros can be dragged onto its knobs too.

## With Claude Code or in a terminal

`soundify-cli` comes with the app. It changes the sound in the open window, sets modulation, plays notes, makes and loads wavetables, and calculates sounds as WAV files with measurements and a picture. Claude Code gets the same as tools:

```bash
claude mcp add --scope user soundify -- soundify-cli mcp
```

On Windows, give the full path of `soundify-cli.exe`; it lies beside `soundify.exe`. Then ask Claude, for example: "Open Soundify and make a deep, warm bass."

All commands: `soundify-cli help`. An example without the app:

```bash
soundify-cli render --notes '["C3", "E3", "G3"]' --parameters '{"osc_a_unison": 7}' --path chord.wav
```

This controls the app, not the plugin in a DAW. `soundify --no-remote` starts the app without this access.

## Build

Install [Rust](https://rustup.rs) (on Windows with the Visual Studio C++ build tools), then:

```bash
cargo run --release -p soundify-app
```

```bash
cargo xtask bundle soundify-plugin --release
cargo xtask licences   # after changing a library; the check asks for it
```

All steps, tests and the Linux packages needed: [CLAUDE.md](CLAUDE.md). How it works: [ARCHITECTURE.md](ARCHITECTURE.md).

## Find stutters with Timesaver

The app is ready for [Timesaver](https://github.com/spoerkfabian-oss/Timesaver), which shows live how long audio blocks and window pictures take:

1. Start Soundify and Timesaver, in any order.
2. Click **Live** in Timesaver. With several programs running, **Programs** chooses one.

If Timesaver is installed, Soundify also starts its measuring in the background. Stutters and crashes are then under **Recordings** in Timesaver, without doing anything. For crashes, Soundify keeps its last 30 to 60 seconds in small files and deletes them when it is closed normally. Soundify keeps the measurements on this computer; Timesaver can send reports if you connect that there. To switch all of this off, click **⚙**, **Files and updates** and **Let Timesaver watch**. The plugin does not contain it. Timesaver's own measuring of other programs goes on; that is switched off in Timesaver.

`soundify --profile my.trace` writes a file instead, which Timesaver opens later.

## Licence

[GPL-3.0](LICENSE). The libraries and fonts inside have their own licences: [THIRD-PARTY.txt](THIRD-PARTY.txt), in the app under **⚙**, **Licences**.

The built-in and downloadable instruments come from the [Versilian Community Sample Library](https://github.com/sgossner/VCSL), which is in the public domain (CC0).

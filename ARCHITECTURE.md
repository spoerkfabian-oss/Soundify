# Architecture

How Soundify is built today. Plans are in `ROADMAP.md`, reasons for decisions in `NOTES.md`.

## Crates

Dependencies point only upwards in this table.

| Layer | Crate | Holds |
|---|---|---|
| Core | `soundify-dsp` | wavetables, oscillators, noise, filter, envelope, modulation, effects, voices, engine, self-test phrase |
| Model | `soundify-model` | list of all parameters, conversion to engine settings, own wavetables, modulation matrix, state shared with the audio thread |
| Services | `soundify-files` | Instruments (SFZ, the list of downloads), sound files (WAV itself, MP3, FLAC, OGG and AIFF with `symphonia`), MIDI files (`midly`) and the system's windows to choose them; apart from the next one so that the plugin does not contain sound output and updates |
| Services | `soundify-services` | sound output (cpal), MIDI keyboards (midir), finding and downloading updates, saved settings (their folder comes from `soundify-files`) |
| Services | `soundify-remote` | control of the running app by other programs on the same computer |
| Interface | `soundify-ui` | the screen: knobs, waveform display, piano, meter (egui) |
| App | `soundify-app` | the desktop app `soundify` (eframe), its title row with window buttons, settings menu, update window, Windows installer |
| App | `soundify-cli` | the command line and the MCP server for AI assistants |
| App | `soundify-plugin` | the VST3 and CLAP plugin (nih-plug) |
| Tools | `soundify-profiling` | measuring points and names of work steps for the Timesaver profiler; part of the app, empty in the plugin |
| Tools | `xtask` | `cargo xtask check`, `cargo xtask bundle` and `cargo xtask licences` (writes `THIRD-PARTY.txt`, the libraries of both systems with their licences; the check fails if it is out of date) |

App and plugin differ only in where parameters live and who asks for samples. Both show `soundify_ui::Editor` and play `soundify_model::Instrument`.

```
interface ── ParamAccess ──▶ ParamStore (app) / DAW parameters (plugin)
    │                                   │ patch()
    └── SharedState (keys, MIDI, self-test, meter) ──▶ Instrument ──▶ Engine ──▶ samples
```

## Parameters

`soundify-model/src/params.rs` lists every parameter once: key, name, label, range (`Curve`), text (`Format`), default. The interface works only with knob positions from 0 to 1 through the trait `ParamAccess`. `patch()` turns all positions into a `Patch` with real values at the start of every block; this is also where broken values from a host are caught. The plugin builds its nih-plug parameters from the same list.

Effect parameters have one table row each in `effect_params.rs`: key, range, text, default, when it is shown, and the function that writes it into `EffectSettings`. The interface and `soundify-cli` build themselves from these rows. Effects and settings added after the first release stand in `LATER_ROWS` at the end of the parameter list. The order is one parameter per place that holds an effect number; doubles are dropped and missing effects added at the end.

## Sound engine

- **Control blocks.** Sound is made in stretches of at most 32 samples. Per block, settings move a step towards their target (5 ms lag) and gains and wavetable position are ramped in between.
- **Wavetables.** A table has up to 64 frames (built-in ones have 64). Each frame is stored in 21 versions with 1024 down to 1 harmonics, two per octave, made by FFT. A voice picks the richest version whose harmonics stay below half the sample rate. Between samples it reads with a cubic curve, between frames linearly. Measured on a saw over the whole keyboard, false tones are at least 79 dB below the loudest partial.
- **Unison.** Up to 16 copies per oscillator, spread evenly from -detune to +detune. Partners go to opposite sides; the power sum is constant, so the knobs do not change the loudness.
- **Warp.** Bend, Asym, PWM and Sync turn one cycle into another one. That cycle is computed once per oscillator, freed from harmonics that would alias like any wavetable, and shared by all notes; so it is as clean as an unwarped table and costs nothing per note. While a knob moves, a new cycle is made at most every 5 ms and blended in; the oscillators take turns. FM depends on the pitch of both oscillators, so it runs per note at the double sample rate: the wave of another oscillator (B for A, A for B and C; also if that one is off, without its unison) shifts the phase, both tables are picked by their fastest phase change, the depth is limited for high modulators so that no side tone folds back, a modulator above half the sample rate is silent, and a halfband filter returns to the normal rate. Measured, false tones below 20 kHz are at least 60 dB down for FM (59 dB at 44.1 kHz), at least 65 dB for PWM and Sync, 72 dB for the others.
- **Sub and noise.** The sub oscillator is a wavetable oscillator with one voice that reads the four shapes from the first built-in table. Every note has its own noise, different on both sides, so chords do not add up to one loud noise; pink noise is filtered white noise of the same loudness.
- **Lists that grow** (`soundify-model/src/choices.rs`). The range of a released parameter is fixed. Wavetables, warps and filter types that came later belong to a second parameter (`..._more_...`) whose first place means "as the older one" and which has room for more. Code asks `Choice`, never one of the two parameters.
- **Two warps** per oscillator, one after the other. Modes that read the cycle differently, bend its values or change its harmonics are computed together into one new cycle; changed harmonics come last. FM and Ring happen per note at the double rate, with that cycle.
- **Filter families** (`filter_kinds.rs`): ladder, comb, vowel, formant, phaser and ring modulator are built unlike the two stages of the other types. A change of family fades out and in; `filter_gain` calculates the curve of each one, and a test compares it with the sound. The types from Morph Band to Two Notches are two ordinary stages, each with its own `tune` against the cutoff; `morph` mixes their outputs or moves `tune`. `filter_morphs` says which types use it. The dirty ladders limit what enters the first pole, so they stay stable whatever the feedback does.
- **Arpeggiator** (`arpeggiator.rs`). It stands between keys and voices, for the DAW, MIDI keyboards and the window alike; the self-test goes past it. It always knows the keys that are down, so it can be switched on and off while they are held. Its time is counted in steps and comes from the song position while a song plays; blocks are split where notes begin and end, so they are exact to the sample. A key just before a step waits for it.
- **Spectral oscillator** (`partials.rs`, `spectral.rs`). When a recording is loaded, it is taken apart into up to 128 tones, 93 pictures per second (long window below 1.5 kHz, short one above). A tone keeps its place from picture to picture. Playing them needs one sine per tone and unison pair, 256 at most, so the cost has a fixed limit: with many unison voices each tone is played by one voice in the middle and one of the others. Time (SCAN, also standing still) and pitch are independent. STRETCH and SHIFT move the tones, CLEAN leaves out soft ones, SMEAR lets them hang on. Tones above half the sample rate are left out, so nothing folds back and no oversampling is needed. The state is large and lives on the heap, outside of `Oscillator`.
- **Instruments** (`multisample.rs`, `zone_player.rs`). A `Multisample` holds recordings and zones: which key, velocity, turn and chance plays which recording, how loud and at which root key. A note chooses its zones once, by its pitch with OCT and SEMI; up to 4 sound together, and up to 8 recordings with the unison voices. Recordings stay in 16 bit at their own rate and are read with 16 weighted samples around each place. What is played much faster than recorded runs at the double rate or from a version with half the samples, so nothing folds back. Loops are exact; the end fades in 2 ms.
- **Send to Musiton** (app only). `bounce.rs` copies the sound (`SharedState::copy_sound` shares the large parts) and plays it with an `Instrument` of its own on another thread; `outbox.rs` writes the file into the folder that Musiton looks into, complete or not at all.
- **Clip sequencer** (`sequencer.rs`). It stands in front of the arpeggiator: keys start its pattern (`takes_keys`) or, when it runs with the song, go past it; its notes then go the way of keys. A `Clip` is a sorted list of notes that never changes; every edit makes a new one, which reaches the audio thread like own wavetables (`clip_store.rs`: ready-made `Arc`s, freed outside). Notes start where `played` meets the time of the pattern, so small jumps of the song position repeat and lose nothing. Swing bends the time instead of moving notes, so their order stays.
- **Filters.** Every note has two, between the sources and the volume envelope. Buttons decide which sources go through which; a source in both is shared half and half. In series, what leaves the first one goes through the second one, and sources of the first one no longer enter the second one directly. A filter that is off changes nothing and costs nothing. Each runs at the double sample rate: a recursive halfband filter, which delays by only about one sample, doubles the rate, then come the drive (`x · √(1+s²) / √(1+s²x²)`, which keeps full scale where it is) and two state-variable stages with trapezoidal integration; a second one returns to the normal rate. Together they delay by under 0.1 ms, so sound and envelope stay together. The type is only a mix of the stages' outputs, so types, slopes and all knobs glide without clicks. The display draws `filter_gain`, the formula of the same stages; the measured curves agree within 0.3 dB. False tones of a fully driven saw are 70 dB down at C3, 58 dB at C5, 46 dB at C7.
- **Modulation.** Sources are four envelopes (the first also shapes the volume), ten LFOs, velocity, note, mod wheel, aftertouch, a random value per note and eight macros. An assignment can have a second source (`via`) whose value multiplies the way, and a curve. Up to 64 assignments add to knob positions, once per control block and for every note on its own. A part of a note (an oscillator, sub, noise, a filter, volume) that is modulated gets its own controls (`OwnControls`) until the note ends; all others share one set, so they cost nothing more. What exists only once follows the newest note: master volume, and for the computed warps their amount and the wavetable position. An LFO is a shape of up to 24 points with bendable lines. Free LFOs run on for all notes and follow the song position, Trigger starts with every note, Envelope runs once.
- **LFOs** (`lfo.rs`). Besides its drawn shape an LFO can give a random value per round, glide between random values, or follow the Lorenz attractor. Random values are computed from note, LFO and round, not drawn from a running generator: a free LFO in SYNC gives the same at the same place of a song. Delay and rise scale how far an LFO moves things, so that a knob stays exactly where it stands until then. Smoothing is a low-pass on the output, per note.
- **Effects.** After all voices comes the `Rack` (`effects/`), then the master volume. It holds one of each effect, all memory taken in `new`. An effect that is switched fades within a few milliseconds; a new order lowers the sound for a moment, swaps, and comes back. After the last note the rack goes on until it is silent, then costs nothing. Distortion runs at the double sample rate with antiderivative anti-aliasing. Effects exist once, not per note, so their modulation follows the newest note, also after it has ended. A result that is not finite clears the rack.
- **Types of the reverb and the shifter.** A reverb type is a row of `CHARACTERS`: length and movement of the delays, density, damping, and the share of an octave above that goes in (Shimmer; it is no loop, so it cannot build up). A new type is taken when the reverb has faded out. The shifter turns the sound by two chains of allpasses, at the double rate below 80 kHz; it leaves the tones of the other direction about 50 dB down.
- **Effect chains** (`buses.rs`). Three `Rack`s: Main, FX 1, FX 2. A voice adds every source and filter to the input of the chain that `Patch::outputs` names (`filter::send`, blended when it changes). The splitter then shares the input of Main; FX 1 and FX 2 come next and end in the input of Main or behind it. A side chain without sound is not computed. All convolvers share one room. In the parameter list a side chain is a copy of all effect rows (`side_start` in `params.rs`), so a row that comes after this release needs a table of its own at the end.
- **Convolver** (`room.rs`, `effects/convolver.rs`). A `Room` is the answer to a clap as spectra: 31 pieces of 128 samples, then pieces of 2048 up to 6 s. The short ones are computed every 128 samples; the work on a long one is spread over the 16 steps until it is heard, so no block is much slower than others. The sound comes 129 samples late. LENGTH makes the pieces softer one after the other, and straight within each (that is why a `Part` also holds every piece growing from 0); while it changes, a piece is computed with both lengths and blended. Built-in rooms are calculated for the rate of the engine, recorded ones are converted to it; both by `RoomStore` (`own_room.rs`) outside the audio thread, handed over like own wavetables, and taken when the old room has faded out.
- **Recordings** (`sample.rs`, `sampler.rs`). An oscillator can play a recording of up to 30 seconds instead of a wavetable: once, in a loop (with a blend of 10 ms, or none if both ends of the recording fit together), back and forth, backwards, or as a cloud of up to 16 grains per note. Like a wavetable it is stored in several versions with ever fewer harmonics, each with twice the samples it needs, so that a curve through six of them is clean. It plays at the double sample rate; false tones are at least 65 dB down on every key. Unison, pan and level work as usual, warps do not. As a modulator for FM, such an oscillator still gives its wavetable.
- **Phases** are `u32`, one full range per cycle: exact wrap-around, no drift.
- **Voices.** 16. A repeated note reuses its voice; otherwise a silent, then the quietest fading, then the oldest voice is taken over. It keeps phases and levels, so stealing does not click.
- **Switching tables** fades out and in over two control blocks.
- **Own wavetables.** Each oscillator can have one (`OwnTable`: up to 64 frames of 2048 samples); the parameter `own_table` chooses between it and the built-in one. Edits happen on a copy that is made playable outside the audio thread. The engine keeps the table before the newest one until every note has faded over.

**Mono and glide** (`voicing.rs`). `HeldKeys` remembers the held keys in their order while only one note may sound; `Engine::play_alone` keeps it in one slot, so nothing clicks. A `Glide` belongs to a voice and is an offset in semitones that runs to 0. Keys, sequencer, arpeggiator and self-test all go through `start_note` and `release`, so it works the same for all of them.

**MIDI controls.** `MidiKnobs` in `SharedState` knows which control turns which parameter, and which knob waits for the next one. `MidiSource::receive` returns the new position, and the app puts it into its `ParamStore`. It contains a lock, so the audio thread must not touch it. The app saves it in `settings.json` by the keys of the parameters.

**Settings of the app.** `SettingsWindow` owns the `Settings` and writes `settings.json` at every change. What concerns playing goes to `PlayerRules` in `SharedState`, a few atomics that MIDI keyboards and the audio thread read; the plugin leaves them at rest. `AudioOutput::open` takes an `OutputWish` and falls back step by step: the wanted device as wished, the same with its own settings, the one of the system.

**Learning book.** The chapters are text (`soundify-ui/book/en.md` and `de.md`, format in its `README.md`) and are built in. Knobs in it are the usual ones, and "try" buttons use the language of the factory sounds (`sound_from_text`). A test makes sure that both languages have the same chapters, sounds and knobs, and that every name in them exists.

## Watching with Timesaver

The app tells its name and build (`set_program`) and starts a live recording (`Monitor`): a background thread looks for Timesaver on `127.0.0.1:47800` once a second and, at the first attempt, starts the measuring of an installed one. The measuring points record all the time, because the last 30 to 60 seconds go into files for the case of a crash (`enable_crash_memory`); a normal end (`Monitor::finish`) deletes them. The window thread registers itself; for the sound, a `ThreadToken` with its buffer is made before the output opens and entered in every callback, so the audio thread never allocates. The token belongs to one recording, so switching Timesaver on again opens the sound output anew.

Long work is recorded too, so that a stutter or crash shows what the app was doing: each background job registers its thread ("Instrument", "Update", "Send to Musiton") and marks its steps with `zone!` ("Load instrument"); work on the window thread ("Load preset") needs only the zone. Names are fixed texts, never file or preset names, because Timesaver can send reports. The thread of the remote control runs as long as the app, so after Timesaver was switched off and on it is recorded again only from the next start.

## Threads

The audio thread never waits. Parameters are atomics. On-screen keys are shared as "these keys are down" and not as events, so a lost message cannot leave a note hanging. Meter and voice count go back the same way. Own wavetables are handed over through a triple buffer: the newest state wins, nobody waits, and `OwnStore` keeps every table and recording until the audio thread has let go of it, so memory is never freed there. Everything else (files, network) runs on ordinary threads that report through channels.

## Own wavetables in projects

The plugin saves them as the fields `osc_a_own_table_data`, `osc_b_own_table_data` and `osc_c_own_table_data` next to the parameters: JSON with format number, name, frame length and the samples as 16-bit numbers in Base64. A full table takes about 350 kB. A table that this version cannot read is kept and saved again until the user makes a new one. The app does not save its sound yet (phase 6); **Save as WAV** keeps a table.

Recordings are saved the same way as `osc_a_sample_data` and so on, with rate and number of channels (one if both sides are equal). 30 seconds in stereo take about 7.5 MB. The key they were made at is read from the file (`smpl` chunk) into the parameter `osc_?_root`.

**Instruments** are saved as `osc_a_instrument` and so on: only the name and where it comes from (`built_in`, `catalog` or `file`), never the sounds. `InstrumentStore` loads them on a thread of their own with a function that app and plugin put in (`soundify_files::load_instrument`), and hands them over like own wavetables; the one before plays until then. Offline rendering waits for them. The same instrument in several oscillators or plugins of one program is in memory once. `sfz.rs` reads the SFZ text, `catalog.rs` lists what can be downloaded, from one fixed commit of the Versilian Community Sample Library (CC0). `soundify-services::library` fetches it into `Instruments` in the data folder (`%LOCALAPPDATA%\Soundify`, `~/.local/share/soundify`); a folder gets its name only when it is complete. The built-in ones are OGG files in one `.pack` each, made by `crates/soundify-files/instruments/make_packs.py`.

**Live view.** `Scope` in the shared state is a ring of the last 4096 output samples, written by the audio thread as atomics. The interface reads it per picture and computes the frequencies itself (`scope_view.rs`), so the display costs the audio thread almost nothing.

**Size of the window.** The screen is made for `EDITOR_SIZE`. The app sets egui's zoom so that this just fits into its window and remembers the window's size. The framework of the plugin can neither zoom nor change the scale of an open window: `TidyEditor` tells it a finer screen when the window opens and gives the DAW the matching size (`size.rs`). The choice is saved for the computer, not in the project.

The window for choosing files runs on its own thread. The plugin therefore stays in memory once it was loaded (`stay_loaded.rs`), or that thread could lose its code when the DAW removes the plugin.

WAV files are cut into frames by the length noted in the file (`clm ` chunk), otherwise into 2048 samples if the length is a multiple of it, otherwise files up to 8192 samples are one cycle. Of more than 64 frames, evenly spread ones are kept.

## Presets, undo and the last sound
`soundify-model/src/preset.rs`: a `Preset` is JSON with `format`, `params` (knob position by key) and `fields` (everything else, by the names of a DAW project; the plugin uses the same `save_fields` and `load_fields`). What is missing gets its start value, so older files keep loading; `tests/golden/preset_1.soundify` guards that.

A `Snapshot` is the sound at one moment. It is quick to take because large parts are shared; every store counts its changes (`SharedState::revision`), so an unchanged sound is noticed without comparing. `History` holds the steps back; the panel calls `watch` in every picture in which nothing is being dragged. A DAW may set knobs later than asked, so for some pictures after a jump, movements do not count.

Files: `soundify-files/src/preset_folder.rs` (own presets, favourites, last sound; written beside and then renamed, so that no half file can remain). `soundify-app/src/last_sound.rs` saves in the background once the sound stays the same for two seconds, and when the app closes.

Factory presets: `soundify-model/presets/*.txt`, explained in the `README.md` there. `soundify-files/tests/factory_presets.rs` plays all of them and measures loudness and peaks.

Random sounds (`soundify-model/src/dice.rs`) are written in the same text, from choices that go together, played once unheard and brought to the same loudness. The number in the name always gives the same sound within one version. `vary` changes the current sound instead, as far as the chosen wildness says; it listens to the result, tries something tamer if hardly anything is left, and evens out the loudness with MASTER.

Formulas (`formula.rs`) and the tools for several frames (`table_tools.rs`) give a new `OwnTable` like every other edit; nothing of them is saved but the waveform.

## Command line and AI assistants

`soundify-cli` and its MCP server (`soundify-cli mcp`, JSON-RPC on standard input and output) share one list of commands: `soundify-cli/src/commands.rs`. Parameters come from the list in `soundify-model`, so new ones appear by themselves.

The app listens on a random port that only this computer can reach. Port and a random token stand in `remote.json` in the user's own folder (`~/.cache/soundify`, `%LOCALAPPDATA%\soundify`). A connection sends one line of JSON and gets one back. The app knows seven small commands (`get`, `set`, `set_table`, `set_modulation`, `set_clips`, `play`, `stop`); they use the same atomics, own wavetables and matrix as the interface, so the audio thread notices no difference. `play` acts like one more MIDI keyboard. Reading and writing files and rendering happen in `soundify-cli`, with the same engine.

Without the app, a single command can only render; the MCP server keeps a sound of its own and hands it over when it opens the app.

## Modulation in projects

The matrix and the LFO shapes are no parameters: `ModMatrix` keeps them and hands them to the audio thread like own wavetables. The plugin saves them as the field `modulation_data`: JSON with format number, sources and knobs by name. Entries that this version does not know are kept and saved again. `via` and `curve` are written only where they are used. Speeds, modes, envelopes and macros are normal parameters that a DAW can automate. The newest note reports its LFO phases and modulated knob positions back through atomics for the display. The tempo comes from the DAW, in the app from the BPM field.

## App and updates

The app opens the default output device with the device's own sample rate and reopens it after a failure. Builds from `main` carry a build number and are published as GitHub releases `build-<n>` by `.github/workflows/build.yml`. At its start the app compares its number with the newest release. A copy from the Windows installer or a Linux package downloads the new one, checks its SHA-256 and installs it; other copies open the download page. On Linux `pkexec` asks for the password and `apt-get` or `dnf` installs, and the download goes to the user's own cache folder, where no other user can swap it. Installer and package also contain the plugins, so they are updated together.

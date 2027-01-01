# Roadmap

Status: **phase 1 is built**; its last criterion needs the owner's ears on Windows. **Phase 2 is built**; an imported WAV still has to be played in the plugin by the owner. Phases 3 to 5 are built, 5b is in progress.

Each phase ends with something that can be heard or clicked, and with `cargo xtask check` green.

## Phase 1 — Wavetable engine and basic interface
- [x] Workspace, rules, checks, build workflow
- [x] Engine without allocations: 16 voices, band-limited wavetables
- [x] OSC A and B: wavetable position, unison (16) with detune, blend and width, octave, semi, fine, pan, level
- [x] Four built-in tables: Basic Shapes, Saw to Square, Vocal, Digital FM
- [x] 2D/3D waveform display that follows WT POS
- [x] Amp envelope, master volume, level meter
- [x] Computer keyboard and on-screen piano, self-test button
- [x] Desktop app with installer and self-update; VST3 and CLAP
- [ ] **Accepted when**: the app plays on the owner's Windows computer without dropouts, and the plugin plays in Musiton with its window open

## Phase 2 — Full sound sources
- [x] Warp modes Bend +/-, Asym +/-, PWM, Sync, FM from the other oscillator, shown in the waveform display
- [x] Sub oscillator: sine, triangle, saw, square
- [x] Noise oscillator: white, pink
- [x] Import of single-cycle WAVs and of files with several cycles; simple wavetable editor (draw, harmonics)
- [x] MIDI input in the app; pitch bend, mod wheel, sustain pedal
- [ ] **Accepted when**: aliasing tests cover every warp mode and an imported WAV plays in app and plugin

## Phase 3 — Filter
- [x] Lowpass, highpass, bandpass, notch with 12 and 24 dB/oct, cutoff, resonance, drive, keytracking. *Design:* zero-delay state-variable filter per voice, two in a row for 24 dB; everything at the double sample rate
- [x] Routing buttons A, B, Sub, Noise
- [x] Filter curve display
- [x] **Accepted when**: measured curves match the calculated ones and fast cutoff sweeps at full resonance stay stable

## Phase 4 — Modulation
- [x] ENV 1–3 and LFO 1–4 with drawable curves, BPM sync, modes Free, Trigger, Envelope
- [x] Drag an ENV or LFO onto a knob; ring shows depth, a moving dot the current value
- [x] Matrix window: change, invert, bypass, remove
- [x] Velocity, note, mod wheel and four macros as further sources. *Design:* a fixed table of 32 assignments (source, `ParamId`, depth), added to knob positions per voice and control block
- [x] **Accepted when**: 32 active assignments add less than a quarter to the CPU load

## Phase 5 — Effects
- [x] Rack with changeable order: Hyper/Dimension, Distortion, Flanger/Phaser, Delay, Reverb, EQ, Compressor with multiband mode
- [x] Effect parameters can be modulated
- [x] **Accepted when**: reordering while playing does not click

## Phase 5b — The range of Serum 2
The owner wants its range of functions with a similar way of working, in a look of our own.
- [x] Oscillator C; a second filter, side by side or in series; pages OSC, MIX, FX, MATRIX
- [x] Arpeggiator: eight orders, octaves, gate, swing, hold, pattern of 16 steps with loudness and semitones
- [x] 40 wavetables; filter types peak, ladder, comb, vowel, phaser; 12 more warps and a second warp for every oscillator
- [x] Oscillators that play samples, and grains of them

Chosen by the owner on 2026-12-27, in this order. Every finished part is released as soon as it is checked and green on Windows and Linux (standing approval of the owner).
1. [x] Modulation: 10 LFOs with random and chaos, delay, rise and smoothing; 4 envelopes with delay, hold and curve; 8 macros; 64 assignments
2. [x] See the sound: live waveform and frequencies; window of any size (app) or in seven sizes (plugin)
3. [x] Effects: convolution reverb with own rooms, frequency shifter, utility, more reverbs and distortions; two more effect chains (FX 1, FX 2), the same effect several times, splitters for bands and mid/side
4. [x] Clip sequencer: piano roll, 12 patterns, MIDI import, chance per note; a key starts a pattern in its pitch, or it runs by itself with start and stop
5. [x] Spectral oscillator: stretch and freeze; filter, shift and smear partials
6. [x] Instruments of many recordings: own SFZ files, three small ones built in, 24 to download (CC0)
- [ ] **Accepted when**: every new source and mode has an aliasing and a click test, and 16 notes with the usual settings stay below 50 % of a core

## Phase 5c — Closer to Serum 2
Chosen by the owner on 2026-12-31. The look stays as it is.
- [x] Matrix: second source and curve for every assignment; aftertouch and a random value per note as sources
- [x] 12 more filter types with a MORPH knob
- [x] Random sounds and small variations (🎲)
- [x] Wavetable editor: formulas, morphing, several frames at once
- [x] **Accepted when**: new filters follow their calculated curves and stay stable, and older sounds are unchanged

## Phase 5d — Wishes
Chosen by the owner on 2027-01-01, to be built only when the owner says so.
- [x] How far random sounds (🎲) go, from almost the same to completely new
- [x] Pointing at an LFO, envelope or macro lights up all knobs it moves
- [x] The exact value right beside a knob while it is turned
- [ ] Pressed keys of the on-screen keyboard light up more clearly
- [ ] README in the layout that all of the owner's apps share, with pictures (example data only) and a German version `README.de.md`
- [ ] Knobs show live, and more clearly than the ring and dot of today, how an LFO, envelope or macro moves them (ask the owner what is missing)
- [ ] OSC A, B, C, SUB and NOISE are visibly separated from each other (changes the look: show the owner first)
- [ ] More room in the top bar for playing, presets and modulation (changes the look: show the owner first)
- [ ] One sentence and fitting topics for the GitHub page; the owner sees them first and says yes before they are entered

## Phase 6 — Presets
Built by this session now (owner, 2026-12-27), after phase 5b.
- [x] JSON presets (parameters by key, tables, modulation, curves) with a version number
- [x] Browser with categories, search, favourites; A/B compare, undo
- [x] The app remembers its last sound
- [x] About 150 factory presets for all kinds of music (158)
- [x] **Accepted when**: a preset sounds the same in app and plugin and old versions still load
- [x] Glide and mono/legato for basses and leads (missing compared with Serum 2)

## Phase 7 — Polish
- [x] Settings window with pages (**⚙**): Sound, MIDI, Look, Files and updates
- [x] Learning book in app and plugin (**?**), in English and German, with real knobs and sounds to try
- [x] Package with self-update for Ubuntu, Zorin and Debian (.deb)
- [x] The same for Fedora (.rpm)
- [x] Performance: SIMD, skipping of silent parts
- [x] Licence list of all included libraries

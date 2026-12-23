# Roadmap

Status: **phase 1 is built**; its last criterion needs the owner's ears on Windows. **Phase 2 has begun.**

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
- [ ] Warp modes Bend +/-, Asym, PWM, Sync, FM from the other oscillator, shown in the waveform display. *Design:* warps change the phase before the table is read; the oscillator runs at 2x (Sync and FM 4x) and picks its table version by the steepest phase speed
- [x] Sub oscillator: sine, triangle, saw, square
- [x] Noise oscillator: white, pink
- [ ] Noise from samples, for attacks and textures
- [ ] Import of single-cycle WAVs and of files with several cycles; simple wavetable editor (draw, harmonics)
- [ ] MIDI input in the app; pitch bend, mod wheel, sustain pedal
- [ ] **Accepted when**: aliasing tests cover every warp mode and an imported WAV plays in app and plugin

## Phase 3 — Filter
- [ ] Lowpass, highpass, bandpass, notch with 12 and 24 dB/oct, cutoff, resonance, drive, keytracking. *Design:* zero-delay state-variable filter per voice, two in a row for 24 dB; drive with 2x oversampling
- [ ] Routing buttons A, B, Sub, Noise
- [ ] Filter curve display
- [ ] **Accepted when**: measured curves match the calculated ones and fast cutoff sweeps at full resonance stay stable

## Phase 4 — Modulation
- [ ] ENV 1–3 and LFO 1–4 with drawable curves, BPM sync, modes Free, Trigger, Envelope
- [ ] Drag an ENV or LFO onto a knob; ring shows depth, a moving dot the current value
- [ ] Matrix tab: change, invert, bypass, remove
- [ ] Velocity, note, mod wheel as further sources. *Design:* a fixed table of 32 assignments (source, `ParamId`, depth), added to knob positions per voice and control block
- [ ] **Accepted when**: 32 active assignments add less than a quarter to the CPU load

## Phase 5 — Effects
- [ ] Rack with changeable order: Hyper/Dimension, Distortion, Flanger/Phaser, Delay, Reverb, EQ, Compressor with multiband mode
- [ ] Effect parameters can be modulated
- [ ] **Accepted when**: reordering while playing does not click

## Phase 6 — Presets
- [ ] JSON presets (parameters by key, tables, modulation, curves) with a version number
- [ ] Browser with categories, search, favourites; A/B compare, undo
- [ ] The app remembers its last sound
- [ ] A set of factory presets
- [ ] **Accepted when**: a preset sounds the same in app and plugin and old versions still load

## Phase 7 — Polish
- [ ] Window scaling, for high-resolution screens
- [ ] Choice of audio device, buffer size and MIDI input
- [x] Package with self-update for Ubuntu, Zorin and Debian (.deb)
- [ ] The same for Fedora (.rpm)
- [ ] Performance: SIMD, skipping of silent parts
- [ ] Licence list of all included libraries

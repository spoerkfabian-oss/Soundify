# Roadmap

Status: **phase 1 is built**; its last criterion needs the owner's ears on Windows. **Phase 2 has begun.**

The goal is everything that **Serum 2** can do (owner, 2026-12-23), rebuilt with our own code, sounds and graphics: none of its presets, tables, samples or artwork. Items marked *(check)* come from memory and not from a source; look them up before building them.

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
- [ ] Noise from samples, for attacks and textures
- [x] Import of single-cycle WAVs and of files with several cycles; simple wavetable editor (draw, harmonics)
- [x] MIDI input in the app; pitch wheel, sustain pedal (the mod wheel follows as a source in phase 4)
- [ ] **Accepted when**: aliasing tests cover every warp mode and an imported WAV plays in app and plugin

## Phase T — Timesaver (before phase 3, owner's order)
- [ ] Send the times of audio blocks and pictures to the owner's profiler Timesaver, only in builds with the feature `profiling`; switched on with `--profile`
- [ ] **Accepted when**: normal builds contain none of it, and measuring neither allocates nor waits on the audio thread

## Phase 3 — Filters and a larger window
- [ ] Larger window that can be scaled, with tabs: Oscillators, Mixer, Effects, Matrix, Clips
- [ ] Two filters, in series or in parallel, with routing per sound source
- [ ] Lowpass, highpass, bandpass, notch with 12 and 24 dB/oct, cutoff, resonance, drive, keytracking. *Design:* zero-delay state-variable filter per voice, two in a row for 24 dB; drive with 2x oversampling
- [ ] More types: ladder, acid, Wasp style, comb, formant, phaser, diffuser, ring modulation, a freely drawn one from poles and zeros
- [ ] Filter curve display
- [ ] **Accepted when**: measured curves match the calculated ones and fast cutoff sweeps at full resonance stay stable

## Phase 4 — Modulation
- [ ] ENV 1–4 and LFO 1–10 with drawable curves, BPM sync, modes Free, Trigger, Envelope
- [ ] LFO kinds: path drawn on an XY plane, chaos, sample and hold *(check the kinds)*
- [ ] 8 macros, which can be targets themselves
- [ ] Drag an ENV or LFO onto a knob; ring shows depth, a moving dot the current value
- [ ] Matrix tab: change, invert, bypass, remove, reorder, curve per source, second source
- [ ] Velocity, note, mod wheel, aftertouch, random as further sources. *Design:* a fixed table of 64 assignments (source, `ParamId`, depth), added to knob positions per voice and control block
- [ ] **Accepted when**: 32 active assignments add less than a quarter to the CPU load

## Phase 5 — Effects and mixer
- [ ] Rack with changeable order: Hyper/Dimension, Distortion with overdrive, Flanger, Phaser, Chorus, Delay, Reverb (several kinds), EQ, Compressor with multiband mode, Filter, frequency shifter, utility
- [ ] Splitters: low/high, low/mid/high, mid/side
- [ ] Mixer tab; two effect buses and a direct way
- [ ] Convolution *(check)*
- [ ] Effect parameters can be modulated
- [ ] **Accepted when**: reordering while playing does not click

## Phase 6 — Presets
- [ ] JSON presets (parameters by key, tables, samples, modulation, curves) with a version number
- [ ] Browser with categories, search, favourites; A/B compare, undo
- [ ] The app remembers its last sound
- [ ] A set of factory presets
- [ ] **Accepted when**: a preset sounds the same in app and plugin and old versions still load

## Phase 7 — Oscillators like Serum 2
- [ ] Third oscillator
- [ ] Two warps per oscillator at once; more of them: phase distortion, ring and amplitude modulation, filter, distortion, wavefolding, quantize, mirror, remap curve, FM from sub, noise and filters
- [ ] Smooth blending between frames as a choice
- [ ] Further oscillator kinds: sample with loop and slices, multisample (SFZ), granular, spectral
- [ ] More unison: up to 16 voices with stacks (octaves, chords) and other spreads
- [ ] Wavetable editor: up to 256 frames, morphing between frames, formulas, import of long recordings with pitch detection, images *(check)*
- [ ] **Accepted when**: aliasing tests cover every new kind and warp

## Phase 8 — Playing
- [ ] Mono, legato, glide, number of voices, range of the pitch wheel
- [ ] MPE; microtuning with Scala files and MTS-ESP *(check)*
- [ ] **Accepted when**: glide and MPE slides neither click nor step

## Phase 9 — Arpeggiator and clips
- [ ] Arpeggiator with modes, patterns, swing, probability
- [ ] Clip sequencer with piano roll and automation, started by keys; scales and transposing
- [ ] **Accepted when**: both keep exactly in time with the DAW at every block size

## Phase 10 — Polish
- [ ] Choice of audio device, buffer size and MIDI input
- [x] Package with self-update for Ubuntu, Zorin and Debian (.deb)
- [ ] The same for Fedora (.rpm)
- [ ] Performance: SIMD, skipping of silent parts
- [ ] Licence list of all included libraries

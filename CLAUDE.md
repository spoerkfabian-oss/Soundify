# CLAUDE.md — Rules for this repo

Soundify is a wavetable synthesizer in Rust: a desktop app that updates itself, and a VST3/CLAP plugin (first of all for the owner's DAW, Musiton). The owner does not program; you write all the code. Read `ARCHITECTURE.md`, `ROADMAP.md` and `NOTES.md` before every session. **Follow `CODE_ORGANIZATION.md`.**

## Workflow
- Work phase by phase from `ROADMAP.md`. Do not start a phase while the acceptance criteria of the one before are unmet.
- Before every commit: `cargo xtask check` must end with `ALLGREEN`.
- Ask the owner only about decisions that are hard to reverse (saved formats, licence) or a matter of taste. Decide the rest and record it in `NOTES.md`.
- Agents (in `.claude/`): `planner` plans non-trivial tasks; one `code-reviewer` after each completed change; all three (`team-review`) only when the owner asks; `coder-a` + `coder-b` (`pair-coding`) only for very big and difficult tasks.
- Documentation, code and interface are in English. Answers to the owner are in German, short, and say what to click to hear or see the result.
- A merge to `main` publishes a release that installed copies offer as an update.

## Real-time audio rules (non-negotiable)
They apply to everything reachable from `Engine::process`, `Instrument` (except `new`), `Render::render`, and the plugin's `process` and `reset`. This code must NOT:
- **allocate or free memory**: no `Vec` growth, `Box`, `String`, `format!`, `collect`, cloning or dropping of heap data, dropping the last `Arc`;
- **lock or wait**: no `Mutex`, `RwLock`, blocking channels;
- **do I/O or system calls**: no files, printing, logging, clocks, threads;
- **panic**: no `unwrap`, `expect` or unchecked index that input could push out of range. Nonsense input gives silence, not a crash;
- **produce NaN or infinity**, or let hosts feed them in: values enter only through `soundify_model::patch`;
- **do unbounded work**: the cost of a block depends only on its length and the fixed maxima (16 voices, 16 unison).

Instead: atomics for values, states instead of events where a lost message would hurt (see `SharedState`), fixed-size arrays, everything allocated in `new`/`initialize`. Big data that changes while playing (own wavetables) is swapped in as a ready-made `Arc` and freed on another thread (see `OwnTables`).

No clicks: every value that can change while a note plays is ramped or smoothed. No aliasing: read waveforms only through `Wavetable::view`; anything that adds harmonics (warp, FM, distortion) needs oversampling and an aliasing test.

The rules are enforced by `crates/soundify-dsp/tests/no_allocation.rs`, by `assert_no_alloc` in debug builds of the app, and by nih-plug's `assert_process_allocs` in debug builds of the plugin. Extend the test for every new audio feature.

## Never change after a release
Parameter `key`s and `curve`s, the order of `FACTORY_NAMES`, `CLAP_ID`, `VST3_CLASS_ID`, the names and the format of saved own wavetables: DAW projects would lose their sound. Add instead of changing.

## Code
- Layers and crates as in `ARCHITECTURE.md`. `unsafe` only in `soundify-plugin` with a `// SAFETY:` comment.
- New parameters go into `soundify-model/src/params.rs` and nowhere else; app, plugin and interface pick them up from there.
- `thiserror` in libraries, `anyhow` only in programs and examples.
- egui, eframe and nih_plug_egui must use the same egui version.

## Build and test checklist
1. **Check**: `cargo xtask check` → `ALLGREEN`.
2. **Hear it**: `cargo run -p soundify-app` → click **▶ Self-test** (bass, arpeggio, very high notes, chord with the current sound). Listen for clicks, whistling at the high notes and distortion in the chord. Click again to stop.
3. **Without a sound device**: `cargo run --release -p soundify-services --example render -- out.wav` writes the same phrase to a file and prints the CPU load at full polyphony. Keep that below 50 % of a core on a current computer.
4. **Look at it**: does the waveform follow WT POS, does every new control react to drag, Shift-drag, wheel and double-click? Is all text inside the window?
5. **Changed the start sound on purpose?** `SOUNDIFY_BLESS=1 cargo test -p soundify-model --test start_sound`, and say so in the commit.
6. **Plugin**: `cargo xtask bundle soundify-plugin --release` → `target/bundled/Soundify.vst3` and `.clap`. Copy them to a plugin folder (see `README.md`), scan in Musiton, play, save and reopen the project.
7. **Optional**: `clap-validator validate target/bundled/Soundify.clap`; known failures are listed in `NOTES.md`.

Linux needs: `sudo apt-get install libasound2-dev libgl-dev libwayland-dev libx11-xcb-dev libxcb1-dev libxcb-dri2-0-dev libxcb-icccm4-dev libxcursor-dev libxkbcommon-dev libxkbcommon-x11-dev`

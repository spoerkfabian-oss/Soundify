# Notes

## Decisions

| Date | Decision | Reason |
|---|---|---|
| 2026-12-23 | Licence GPL-3.0-only (owner) | nih-plug's VST3 bindings are GPLv3, so a VST3 build has to be GPLv3 anyway |
| 2026-12-23 | egui for the interface (owner) | free drawing makes waveforms, modulation rings and drag and drop easy |
| 2026-12-23 | VST3 and CLAP, tested equally (owner) | Musiton loads both |
| 2026-12-23 | Everything in English (owner) | usual for synths |
| 2026-12-23 | A real app that updates itself like Musiton (owner) | installs and updates without a terminal |
| 2026-12-23 | The app uses eframe and cpal, not nih-plug's standalone wrapper | that wrapper has fixed sample rate and block size, is set up on the command line, and falls back to silence when they do not fit |
| 2026-12-23 | nih-plug pinned to a commit | it has no releases; an update must be a decision |
| 2026-12-23 | Own parameter list instead of nih-plug's derive macro | app, plugin, and later presets and modulation share one definition |
| 2026-12-23 | Start sound: five-voice saw unison from OSC A | the self-test is musical right after the start |
| 2026-12-23 | 8 stored samples per harmonic | with 4, false tones were only 54 dB down |
| 2026-12-23 | The installer puts plugins into the per-user folders under `%LOCALAPPDATA%\Programs\Common` | no administrator rights; Musiton searches there |
| 2026-12-23 | Phase 2 begins before the listening test of phase 1 | the owner asked to go on; the test needs their Windows computer |
| 2026-12-23 | Sub and noise have no pan knob | keeps the window size; a sub belongs in the centre. Can be added later |
| 2026-12-23 | Sub and noise are off in the start sound | the start sound stays as it was |
| 2026-12-23 | Linux package before its phase (owner) | the owner uses Zorin OS |
| 2026-12-23 | The Linux package installs plugins for all users under `/usr/lib` | a package must not write into home folders; DAWs search there |
| 2026-12-23 | Bend, Asym, PWM and Sync are computed as finished cycles, not by oversampling | cleaner and far cheaper with unison; the roadmap had planned 2x and 4x oversampling |
| 2026-12-23 | FM uses the other oscillator's wave even if that one is off | a modulator often should not be heard itself |
| 2026-12-23 | Every release has `Soundify-plugins-windows-x64.zip`, `Soundify-plugins-linux-x86_64.zip` (VST3, CLAP, licence) and `SHA256SUMS`; the names never change | owner approved: Musiton offers Soundify as an optional download |
| 2026-12-23 | Parameter keys stay as they are, new ones are only added | owner approved: Musiton's presets and its AI tools address them by name |
| 2026-12-23 | Setup and `.tar.gz` contain a `build.txt` with the build number | the owner's hub shows the installed build; the `.deb` has the number in its version |
| 2026-12-23 | An own wavetable is switched on by a new parameter `osc_?_own_table` | the ranges of released parameters must not change, or old projects would sound different |
| 2026-12-23 | Measuring for Timesaver is a feature of the app (`profiling`), not part of released builds or the plugin. `trace-client` is fixed to one commit | normal builds stay exactly as fast; a change in Timesaver cannot break ours. Its repository must stay public |
| 2026-12-23 | With `profiling`, the audio thread allocates its buffer once, at its first block | the system starts that thread, so nobody else can do it; owner agreed |
| 2026-12-23 | The filter always runs at the double sample rate, not only with drive | no difference with and without drive, so the knob does not click; about 3 % of a core for 16 notes |
| 2026-12-23 | Halfband filters are recursive (allpass chains) instead of linear-phase | the old one came 16 to 32 samples late: the envelope was already open, which clicked at every note, and filtered sources cancelled unfiltered ones |
| 2026-12-23 | `filter_type` has exactly 8 types. Other kinds (comb, ladder, formant) get a new parameter | the range of a released parameter must not change |
| 2026-12-23 | The filter is off in the start sound | old projects sound the same |
| 2026-12-23 | The window is 1180 wide instead of 920, the filter stands beside the oscillators | still fits on 1366 x 768 |
| 2026-12-23 | No noises from samples. Twelve computed ones were built (`acec395`) and taken out again before a release | the owner prefers more useful features |
| 2026-12-23 | MIDI keyboards pass on a state (how often a note was pressed, how many keyboards hold it), not events | no queue can overflow and no note can hang; unplugging one keyboard releases only its own keys |
| 2026-12-23 | The app opens all MIDI keyboards by itself and looks for new ones every second; a button switches them off | nothing to set up; on Windows often only one program at a time can use a keyboard |
| 2026-12-23 | The mod wheel makes a vibrato: 5.5 waves per second, up to 50 cents | it should do something useful at once. Phase 4 must keep this as the default modulation, or saved songs change |
| 2026-12-23 | The pedal counts as down from 64 of 127, not from exactly the middle | hidden VST3 parameters report 0.5 when they were never touched |
| 2026-12-23 | Own wavetables are stored inside the DAW project, in 16 bit | owner decided: a song sounds the same on every computer and after the WAV was moved; the rounding noise is 98 dB down |
| 2026-12-23 | At most 64 frames; longer files are thinned out evenly | 256 frames would take over 30 MB per oscillator; frames are blended anyway |
| 2026-12-23 | Drawing is heard when the mouse button is released | every exchange fades for a moment; while drawing that would crackle |
| 2026-12-23 | `soundify-cli` controls the app over a port of this computer with a token; on by default, off with `--no-remote` | Works at once after installing. Only programs of the same user can read the token, and those could change the user's files anyway |
| 2026-12-23 | The noises from samples built on one branch are left out | The project's note says the owner prefers other features; they stay in commit 7f4b9e7 |
| 2026-12-24 | Assignments and LFO shapes are saved beside the parameters, not as parameters | 32 rows as DAW parameters would be unreadable, and their ranges could never change |
| 2026-12-24 | Modulation adds to the knob position, not to the real value | the same depth sounds equally strong at every cutoff and time |
| 2026-12-24 | Master, and with Bend, Asym, PWM or Sync also WARP amount and WT POS, follow the newest note; the menu of the knob says so | they exist once for all notes; a cycle per note would be too expensive |
| 2026-12-24 | The vibrato of the mod wheel stays when the wheel is also assigned | saved songs would change otherwise |
| 2026-12-24 | All effects are off at the start | old projects sound the same |
| 2026-12-24 | Every effect exists once; the order is saved as nine parameters | DAWs can save and automate them; a second instance of an effect would get new parameters |
| 2026-12-24 | Types of effects have places for 16 names | names can be added without changing a released range |
| 2026-12-24 | Folding distortion ends at 30 dB of drive, the others at 40 dB | above that its false tones become audible |
| 2026-12-24 | Echo times that do not fit into 4 seconds are halved | they stay on the beat |
| 2026-12-24 | The effects have their own page, sub, noise, envelopes and LFOs stay visible | modulation can be dragged onto effect knobs |
| 2026-12-24 | The keys of effect parameters are written out in `EFFECT_KEYS`, apart from the names on screen | an effect can be renamed without losing saved sounds |
| 2026-12-24 | Timesaver is part of every release of the app and on by default; **⚙** switches it off. Replaces the decision of 2026-12-23 | owner's wish, for finding bugs. While Timesaver is closed no slowdown of the sound was measurable, and the waiting thread takes about 0.2 % of a core |
| 2026-12-24 | The plugin stays without Timesaver | owner agreed: every instance in a DAW would connect on its own |
| 2026-12-24 | The audio thread no longer allocates its buffer for Timesaver itself | the client can prepare it now; replaces the exception of 2026-12-23 |
| 2026-12-24 | Buffers for Timesaver take 0.5 MB per thread instead of 2 MB | enough for a second of sound; it is emptied every 10 ms |
| 2026-12-24 | Settings of the app are in `settings.json` in the user's folder for settings (`%APPDATA%\soundify`, `~/.config/soundify`) | first setting that has to survive a restart |
| 2026-12-26 | Oscillator C and the second filter stand at the end of the parameter list | the released order stays as it is |
| 2026-12-26 | The first filter keeps the name "Filter" for DAWs, only our window calls it 1 | Musiton addresses parameters by name |
| 2026-12-26 | Oscillator C takes its start phases from the number of the note | A and B sound exactly as before |
| 2026-12-26 | Octave, semitones, fine and unison are number fields instead of knobs; the matrix is a page instead of a window | room for three oscillators in the same window |
| 2026-12-26 | Owner: the range of functions of Serum 2, a similar layout, but our own look and names | its design belongs to its maker |
| 2026-12-26 | The arpeggiator's settings are not part of `Patch` and cannot be modulated | every modulated note copies the patch |
| 2026-12-26 | Later built-in wavetables have 17 frames instead of 64 | all 40 take about 100 MB and 70 ms (4 cores); neighbours are blended anyway |
| 2026-12-26 | Recordings are saved inside the DAW project in 16 bit, at most 30 seconds | as the owner decided for own wavetables; longer ones would make projects and memory large |
| 2026-12-26 | A recording begins again when its key is repeated, a wavetable goes on | otherwise a recording that has ended would stay silent |
| 2026-12-26 | Kind and loop mode have room for 16 names | names can be added without changing a released range |
| 2026-12-26 | The wavetable display is the largest part of an oscillator; detune, blend, width and pan became number fields | owner: an oscillator view like Serum's; the colours and drawing are our own |
| 2026-12-26 | A loop over a whole recording whose ends fit joins without a blend; otherwise it goes back to 10 ms at the earliest | a blend needs the sound in front of the loop |
| 2026-12-26 | The app draws its own title row and window buttons, taken over from Musiton (`window_bar.rs`); **⚙** → "Title bar of the system" brings back the system's. The app's own settings moved from the editor's header into that row, so the editor is the same in app and plugin | owner's wish for all their apps |
| 2026-12-26 | MP3, FLAC, OGG and AIFF are read with `symphonia` (MPL-2.0, fits GPL-3.0); WAV stays with `hound` and our own reading of the notes in it. Its crashes on damaged files are caught and become a message | pure Rust, nothing to install; WAV files have to sound as before |

| 2026-12-27 | Later envelopes, LFOs, macros and their new settings stand at the end of the parameter list | released parameters keep their places; the DAW's list is therefore not sorted by number |
| 2026-12-27 | Which kind an LFO is (shape, random, smooth random, chaos) is a parameter with room for 16 names; the shape itself stays in the matrix data | names can be added, and old projects get "Shape" |
| 2026-12-27 | Random LFOs differ between notes; free ones are the same for all and depend on the place in the song | a bounce must sound like the song did |
| 2026-12-27 | The curve of an attack is taken when the attack begins | turning the knob during it would jump |
| 2026-12-27 | The plugin's window offers seven sizes that apply when it opens | nih-plug's egui window cannot change its scale while it is open |
| 2026-12-27 | Shimmer sends an octave above into the reverb once instead of feeding the reverb back an octave higher | no loop that could grow louder; it sounds softer than the known one |
| 2026-12-27 | Bass Mono also turns the phase of the sides a little above its frequency | a filter without that would come late |
| 2026-12-27 | The splitter shares the sound between the three chains instead of being an effect with chains inside | two or three bands with own effects without a second kind of list; it works once per sound |
| 2026-12-27 | All chains share one room | a second room would need a second menu and up to 1.5 MB more in every project |
| 2026-12-27 | The built-in rooms are calculated, not recorded | no foreign recordings with a licence of their own, and no larger download |
| 2026-12-27 | The room is saved as an own field (`room_data`), a sound without it has Concert Hall | a recording does not fit into a parameter; a DAW therefore cannot automate the room |
| 2026-12-27 | The patterns of the sequencer are saved as an own field (`clip_data`); which one plays is a parameter | up to 6144 notes do not fit into parameters, and a DAW can still switch between patterns |
| 2026-12-27 | C4 plays a pattern as it is drawn. A second key changes the pitch, not the time; a pattern without notes leaves the keys alone | one can play chord changes without losing the beat, and nothing is silent by surprise |
| 2026-12-27 | PLAY of the sequencer is not saved | a project must not begin to sound when it is opened |
| 2026-12-27 | The spectral oscillator adds up sines instead of transforming back | fixed cost per block, no delay, tones can go anywhere without false ones |
| 2026-12-30 | A DAW project keeps only the place of an instrument, not its recordings | a piano has over 100 MB; the owner's rule for own wavetables would make every project that large |
| 2026-12-30 | Downloads come directly from the library's repository at a fixed commit; only the app downloads | nothing to host, never changes; a plugin should not use the network inside a DAW |
| 2026-12-30 | From SFZ files the zones are taken, not envelopes, filters, pedals or release sounds | Soundify has its own envelopes and filters, and they must do what they show |
| 2026-12-30 | An instrument plays at most 8 recordings per note and oscillator | with 16 the load of layered instruments doubled |
| 2026-12-27 | "Send to Musiton" sends the last played key held for four beats, or one round of the pattern, as 32-bit float WAV at 48 kHz (`outbox.rs`, `bounce.rs`; contract in the owner's Knowledge vault). Only in the app; shown since 2026-12-31, as Musiton takes the files in from its build-213 on | the plugin runs inside a music program already; whole bars fit onto a track |
| 2026-12-27 | MIDI files are read with `midly` (Unlicense) | small, without dependencies, made for damaged files too |
| 2026-12-30 | A preset holds the same parts by the same names as a DAW project (`SharedState::save_fields`) and all parameters by key | one format to keep readable; what a later version adds is missing and gets its default |
| 2026-12-30 | Own presets are files in folders: the folder is the category, the file name the name | can be sorted, shared and backed up without Soundify |
| 2026-12-30 | Factory presets are text with names and values as shown, not saved JSON | can be read, compared and written by hand; a test checks every setting |
| 2026-12-30 | Steps back are taken by comparing the whole sound when the mouse is up, not by recording single changes | nothing can be forgotten, whatever changes the sound; automation by a DAW only moves the start of the next step |
| 2026-12-30 | Steps back remember an instrument, but not its recordings; A and B keep them | a hundred steps could hold many GB |
| 2026-12-30 | New parameter PITCH per oscillator (±48 semitones, without steps) | OCT and SEMI can only be modulated in steps; kicks, lasers and risers need a glide |
| 2026-12-30 | MONO, LEGATO, GLIDE and ALWAYS are switches of their own, as in Serum; a glide takes the same time whatever the distance and moves evenly in semitones | familiar, and in time with the music |
| 2026-12-30 | Keys pressed together do not glide from each other | a chord would smear into itself |
| 2026-12-31 | The settings window has no quality of oversampling and no folder for recordings, unlike the first plan | the best quality is always on and affordable, and recordings live inside of the sounds; there would be nothing to choose |
| 2026-12-31 | Number of notes, MIDI channel, touch and vibrato are rules of the app (`PlayerRules`), not parameters | a DAW project must sound the same on every computer |
| 2026-12-31 | A missing output is replaced by the one of the system; "Try again" goes back | sound matters more than the right box, and looking for it all the time can disturb the sound |
| 2026-12-31 | The learning book shows the real knobs instead of pictures, and lives in the interface crate, so the plugin has it too | pictures get old with every change; its language is kept in a small file that app and plugin share |
| 2026-12-31 | The `.rpm` is made with `rpmbuild` from a spec file (`soundify-app/rpm`) and tried in a Fedora container by the workflow; plugins go to `/usr/lib` as in the `.deb` | cargo-packager makes no `.rpm`; VST3 and CLAP name that folder for all systems |
| 2026-12-31 | Waves are read four samples at a time, written so that the compiler uses SIMD on every 64-bit processor | twice as fast without `unsafe` and without a second version for newer processors |
| 2026-12-31 | Speed is measured as the fastest of eight short parts | other programs on the computer made single measurements useless |
| 2026-12-31 | The licence list is made by our own `xtask` from `cargo metadata`, not by `cargo-about` | nothing to install, and the check notices a changed library. A library without a text of its own gets the usual text with its authors; where MIT and Apache are offered, the MIT text stands there |
| 2026-12-31 | `via` multiplies with the second source from 0 to 1, also if that one is an LFO | easy to understand: at 0 nothing arrives |
| 2026-12-31 | Aftertouch is the one of the whole keyboard; single keys (polyphonic) are not read yet | few keyboards send it, and it needs a value per note |
| 2026-12-31 | New sources are in the menus and the matrix, not as chips in the header | the owner wants the look to stay |
| 2026-12-31 | The ring modulator shows the loudness of all its tones together as its curve | it moves tones, so no curve per frequency is right |
| 2026-12-31 | Random sounds come from rules, not from knobs by chance | knobs by chance mostly give noise or silence |
| 2027-01-01 | The app starts the measuring of an installed Timesaver and keeps its last seconds for crashes, both under the switch that exists already | owner's wish, for stutters and crashes that nobody waits for. Recording all the time costs 0.1 % of a core with the start sound and 16 notes |
| 2027-01-01 | Work steps are recorded under fixed names; searching for MIDI keyboards is left out | owner's wish, so a crash shows what the app was doing; the search repeats every moment and would hide the rest |
| 2027-01-01 | Live recordings take 2 MB per thread again, also for a background job while it runs | the client starts Timesaver only with its own settings; replaces the decision of 2026-12-24 |
| 2027-01-01 | Right click on 🎲 opens the slider for its wildness instead of changing the sound at once. From 30 % on, whole parts come from a random sound; below 100 % the assignments, patterns and macros stay (the settings of ENV 2, LFO 1 and LFO 2 can change) | one place for everything between "the same" and "new"; whole parts fit together better than single knobs far away |
| 2027-01-01 | The piano lights every note that the engine holds, also from MIDI, a DAW or a pattern, in its own stronger blue with the note's name | owner's wish for clearer keys; before, only keys played on the screen were lit |
| 2027-01-01 | README in the shared layout, in English and German; the long manual is `docs/GUIDE.md`, in English only | owner's wish; the learning book inside the program is there in both languages. Pictures: the window at 2360 x 1450 with a fresh settings folder, made 1600 wide |
| 2027-01-01 | Each sound source has a panel in its own colour, grey while it is off; on a knob, a coloured arc leads from its place to the value that sounds | owner's wish, after seeing a picture of it |
| 2027-01-01 | The top bar has two rows: pages, presets and help above; macros, sources, live view and output below. BEND and MASTER are fields instead of knobs | owner's wish for more room, after seeing a picture; the height stays the same |
| 2027-01-02 | The depth limit of FM stays as it is | an audit suspected radians mixed up with cycles; the steepness of the wave converts them, and a test now measures it |
| 2027-01-02 | Update downloads end at 400 MB, GitHub Actions are pinned to commits | findings of the same audit |
| 2027-01-02 | SFZ files may use recordings in their folder and one step outside (`../a.wav`, `../Samples/a.wav`), nothing further away | owner's answer; many libraries use `../Samples`. Links that the user made in these folders are followed |
| 2027-01-02 | Favourites are changed under a file lock; files are read through `read_within`; at most two threads load instruments for an oscillator | audit: app and plugin may be open together, files may be anything |
| 2027-01-02 | Not changed after the audit: `outbox.rs` may replace a file that another program creates under the same name while a sound is being written | only Soundify uses these names, and it reserves them; a rename that never replaces is not available everywhere |
| 2027-01-02 | The right mouse button offers a field for the exact value at every knob; a comma counts as a point | double-click is the default already; the owner's language writes commas |
| 2027-01-02 | Controls of MIDI keyboards turn knobs (**Learn MIDI control**); saved in the settings of the app, not in sounds | the same keyboard fits every sound; a DAW connects knobs itself, so the plugin does not offer it. A knob jumps to the control's position (the engine smooths it). The MIDI thread writes the value, never the audio thread |
| 2027-01-02 | Limits found by attacking the app with hostile files: entries of saved texts (`read_json`), comments and `#define` in SFZ files, the rate a WAV file claims, tracks of a MIDI file | files of a few MB took hours or gigabytes |
| 2027-01-02 | Windows: SFZ files on `\\\\server\\...` are refused, a drive letter works | a preset from a stranger could name a server of theirs, and Windows would log in there by itself |
| 2027-01-02 | More limits found by attacking: a velocity that is no number is silence; the window never reads pipes or endless files and waits for a busy favourites file 2 s at most; updates are never stored in the common temporary folder on Linux | such a note put out values that are no numbers, a pipe froze the window, and another user of the computer could have exchanged the package |
| 2027-01-02 | Up to 20 damaged files of the last sound are kept (`.unreadable`, `.unreadable-2`, ...) | the next one replaced the first, which could have held a sound worth saving |

## Open issues
- **Load of recordings:** 16 notes on two oscillators take about 25 % of a core with 5 unison voices, and 50 to 60 % with 16 or with a dense cloud (16 grains at once), a little over the goal of 50 %. At the start settings only two grains sound at once. Spectral with 128 tones (noise): about 40 % without and 55 % with unison. 10 seconds of recording are ready in about 0.15 s.
- **Load of instruments:** 16 notes on two oscillators, two stereo layers each: about 25 % of a core, 60 to 80 % with unison. `cargo run --release -p soundify-services --example fetch` downloads every instrument of the list and shows size, zones, missing recordings and level.
- `soundify-cli render` refuses sounds with recordings: they are too large for the connection to the app.
- The key and the loop noted in a file are read from WAV and AIFF, not from FLAC, MP3 and OGG. OGG means Vorbis; Opus is not read.
- **Load:** 16 notes with 16 unison and FM on all three oscillators, two filters: about 31 % of a core (79 % before 2026-12-31). The start sound: 3 %. The build server fluctuates by up to half, so compare only programs that run right after each other.
- The app's own window buttons were tried on Linux (X11, openbox) only; on Windows and Wayland, moving, resizing and snapping to screen edges are untested.
- Distortion makes the sound about 9 dB louder at its default drive. Turn its MIX or MASTER down; whether it should compensate by itself is a matter of taste.
- The vibrato of the mod wheel can be switched off in the app, not in the plugin.
- The factory presets were made and balanced by measurement; nobody has listened to them yet. Their loudness is about -17 dB for the notes in `factory_presets.rs`, softer where peaks would clip.
- An own wavetable whose highest harmonics are as loud as the lowest (an extremely narrow pulse) has false tones only 44 dB down, hidden between its equally loud harmonics. A saw reaches 79 dB. Twice as many stored samples would help, for twice the memory.
- The window for choosing files has no owner window. If a DAW puts it behind its own window, it has to be brought to the front by hand. Not tested on Windows yet.
- Switching a table or warp mode fades over a fixed number of samples, not a fixed time. At 192 kHz that is short (0.17 ms); no click was measured at 44.1 and 48 kHz.
- Musiton opens plugin windows only on Windows (`window::SUPPORTED` in its `musiton-plugin-host`). On Linux it shows sliders instead of Soundify's window. To be solved in Musiton.
- The installer is not signed: Windows may show a SmartScreen warning.
- Musiton sends every note to CLAP plugins twice, as a CLAP and as a MIDI event. Soundify copes (there is a test); other synths may play notes double.
- Computer keys play notes only in the app. The plugin window is never told when it loses the keyboard focus (baseview does not report it), so notes would hang; there the DAW's notes and the mouse play.
- Linux: if a host destroys its window in the same moment as it closes the plugin's, the framework's window thread (baseview) ends with an error message in the log. The host goes on; seen with a small test host only.
- A new size of the plugin window applies only when it is closed and opened. Tried with a small CLAP host of our own on Linux, not in Musiton and not on Windows.
- The minimum size of the app's window is half the usual one; its text is then hardly readable.
- `clap-validator` reports four failures: `state-invalid-random` and the three `state-reproducibility` tests. nih-plug's own example `gain` fails the same four, so they come from the framework. Saving and loading works in Musiton's host.
- The Linux plugin window needs an OpenGL setup with sRGB support, which virtual displays lack.
- If a DAW sends blocks of only a few samples, a moving pitch changes the mip level there without a blend, and a stolen low voice reads its old level for up to 32 samples. Whether that can be heard is not known.
- **Import sound…** needs a desktop portal or `zenity` on Linux. Without either, nothing visible happens.
- To be checked in Musiton: does it notice a drawing as a change of the project if the own wavetable was already on?
- A Windows setup that is cancelled because Soundify runs has already written the new `build.txt`; the next complete setup corrects it.
- Screen, computer keys, MIDI keyboards and the DAW share one voice per note: releasing a note on one of them ends it for all.
- To be checked in Musiton: a held note must stay steady right after a project was loaded. A host that sends the values of hidden MIDI parameters nobody touched (0.5) would cause a permanent vibrato.
- `soundify-cli` controls the app only, not the plugin in a DAW. The app's sound cannot be undone; `soundify-cli` returns the values before every change and keeps replaced own wavetables as files. With several windows open it controls the newest.

## Phase log
- **Phase 5c (2026-12-31).** Built. Checked: curves and stability of all filters, false tones of the dirty ladders, loudness of 40 random sounds, mouse operation on a virtual screen. Not checked: by ear, aftertouch with a real keyboard, in Musiton.
- **Phase 5b, parts 1 and 2 (2026-12-27).** Built: more modulation, live view, window of any size. Checked: tests, the app in several sizes and the plugin's window at 100 and 125 % on a virtual screen, also at a screen scale of 1.5; load: 16 notes 25 % of a core without assignments, 29 to 31 % with 64 on ten smoothed chaos LFOs (best of several runs, the build server fluctuates). Not checked: by ear, on Windows, in Musiton.
- **Phase 5 (2026-12-24).** Built. Checked: measurements of every effect (loudness, echo times, decay time, compression, false tones, clicks), mouse operation on a virtual screen, both formats in Musiton's plugin host, load: all effects together add about 3 % of a core. Not checked: by ear, on Windows.
- **Phase 4 (2026-12-24).** Built. Checked: tests, dragging, menus and displays on a virtual screen, load. With everything on at 16 unison, 32 assignments raise the load from 25 % to 28 % of a core. Not checked: tempo and song position in a real DAW.
- **Phase 2 (in progress).** Sub oscillator, noise, warp modes, own wavetables (import, drawing) and MIDI (keyboards, pitch bend, mod wheel, pedal) are built. MIDI was not tried with a real keyboard. The owner has loaded the plugin in Musiton on Zorin OS; its window cannot be tested there.
- **Phase 1 (2026-12-23).** Built as listed in the roadmap. Checked: tests, app and plugin window on a virtual Linux screen, both formats in Musiton's plugin host (sound, parameters, saving). Not checked: real sound hardware, the plugin window inside Musiton on Windows. Full load (16 notes, both oscillators, 16 unison) takes about 25 % of one core on the build server.

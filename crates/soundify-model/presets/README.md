# Sounds that come with Soundify

One line for every sound that is started with `- Name`, below its category `# Category`. The
lines after it are settings, separated by `;` or line ends:

- `name value`: any parameter with the text that the interface shows. Setting a value of a
  section switches it on. Short names: `a_ b_ c_` oscillators, `f_ g_` filters, `e_` the second
  envelope, `hyp_ dist_ fla_ pha_ cho_ del_ comp_ rev_ eq_` effects.
- `a_table`, `a_warp`, `f_type`, `a_instrument`, `room`: a name from the list.
- `source > name depth %`: modulation. LFOs move to both sides unless `one way` follows.
- `lfo_1_shape Square`, `lfo_1_steps 0 50 100`: shape of an LFO, or equal steps.
- `clip 1 2: 0 2 0 100, 4 2 12 80`: pattern 1 with 2 bars; for each note start and length in
  sixteenths, semitones from the key, velocity in percent.

Added by itself where it makes sense: macro 1 and the mod wheel open the filter, macro 2 is the
reverb, macro 3 the delay, macro 4 the distortion. `loudness.txt` is measured, not written:
`SOUNDIFY_BLESS=1 cargo test -p soundify-files --test factory_presets`.

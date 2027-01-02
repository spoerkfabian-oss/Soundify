# First sound
Soundify makes sound out of small waves that repeat very fast. You choose the waves, shape them, and let them move.
- Press the button below. It loads a sound.
- Click the piano at the bottom, or play a MIDI keyboard. In the app the keys **A S D F G H J** of your computer play too.
- Turn the knob: hold the left mouse button on it and move the mouse up or down.
> A plain, bright wave | a_position 67 %; f_cutoff 20 kHz; f_type Low 24; amp_release 200 ms
= filter_cutoff
**CUTOFF** takes the bright part of the sound away. That is the most important knob of all.
## Ready-made sounds
Click the name at the top, in the middle. There are about 150 sounds in groups, with a search. One click loads one.
- **MACRO 1** opens the filter in most of them. **MACRO 2**, **3** and **4** change reverb, echo and distortion where a sound has them.
- To keep a sound of your own, type a name on that page and click **Save**.
- **🎲** rolls a new sound. The right mouse button opens a slider for how wild it gets: on the left this sound changes only a little, on the right everything is new.
- The arrow **⟲** at the top undoes everything, also what this book loads.

# Oscillators and waves
An oscillator is a source of sound. There are three big ones, **OSC A**, **OSC B** and **OSC C**, and two small helpers: **SUB** for depth and **NOISE** for air.
Each big one holds a wavetable: a row of waves from the first to the last. **WT POS** chooses the place in that row.
> A wave that changes | a_table Harmonic Sweep; a_position 0 %; amp_release 300 ms
= osc_a_position osc_a_level
Turn **WT POS** while you hold a key. The picture of the wave follows. With **⏴ ⏵** above the picture you step through the tables.
## Thick sounds
**UNISON** plays the same wave several times, and **DETUNE** puts the copies a little out of tune. That makes a sound wide and strong.
> Thin | a_position 67 %; a_unison 1
> Thick | a_position 67 %; a_unison 7; a_detune 25
= osc_a_unison osc_a_detune osc_a_blend osc_a_width
## Two at once
Switch **OSC B** on with the little box beside its name. Another octave or a few cents of **FINE** make the sound richer.
> Two oscillators | a_position 67 %; b_position 67 %; b_octave -1; b_fine 7; sub_level -6 dB
## Waves of your own
**Edit** above the picture opens the workshop: draw with the mouse, load a file or write a **Formula**. At the bottom are all pictures of the row; Shift + click chooses several.
- **Examples** has ready-made formulas. **Choose all**, then **Draw**: the whole row is drawn.
- **Morph** fills the row up with pictures in between, **Change** smooths, turns around and makes louder.

# Warps
A warp bends the wave itself. Each oscillator has two of them: the two menus below the picture, and the knobs **WARP 1** and **WARP 2**.
- **Sync** starts the wave over and over. It sounds sharp and singing.
- **Bend** and **PWM** press the wave to one side. That sounds hollow and alive.
- **FM** shakes the wave with another oscillator. That gives bells, metal and growling basses.
> Sync, turn the knob | a_position 67 %; a_warp Sync; a_warp_amount 30 %
= osc_a_warp_amount
> Bend, moved by itself | a_position 100 %; a_warp Bend +; a_warp_amount 30 %; lfo_1_sync Off; lfo_1_rate 0.4 Hz; lfo_1 > a_warp_amount 40 %
A warp that never moves is only half the fun. Drag an LFO onto its knob, as in the chapter about modulation.

# Recordings and grains
Click the name of an oscillator, for example **OSC A**. There you choose what it plays:
- **Wavetable**: waves, as in the chapters before.
- **Sample**: a recording of your own. Click the picture and choose a file (WAV, MP3, FLAC, OGG, AIFF).
- **Grains**: plays many tiny pieces of the recording at once. Good for clouds and pads.
- **Spectral**: takes the recording apart into its tones, so that you can freeze and stretch it.
- **Instrument**: many recordings for the different keys. Three are built in, more can be downloaded in the app with one click, and your own SFZ files work too.
> A xylophone | a_instrument Xylophone; rev_mix 20 %
> Five strokes of a drum | a_instrument Darbuka
The drum sits on five keys, from **C4** to **E4** on the piano. With the computer keys, press the **right arrow** once: then **A W S E D** play it, and all keys play the xylophone.
Recordings are saved inside your sound and your DAW project. Instruments are not: another computer needs the same download or SFZ file.

# Filters
A filter takes a part of the sound away. **Low** lets the deep part through, **High** the bright one, **Band** the middle.
- **CUTOFF** is the place where it starts.
- **RES** makes the sound whistle a little at that place.
- **DRIVE** makes it dirty and warm.
- **KEYS** opens the filter for higher keys.
> Dark and round | a_position 67 %; f_type Low 24; f_cutoff 400 Hz; f_resonance 20 %
> Thin and airy | a_position 67 %; f_type High 24; f_cutoff 1.5 kHz
> A filter that speaks | a_position 67 %; f_type Vowel; f_cutoff 600 Hz; f_resonance 60 %
Load one of them, then turn:
= filter_cutoff filter_resonance filter_drive
Some types have one more knob, **MORPH**. With **Morph Band** it goes from low over band to high, with **Two Peaks** it moves the second peak away.
> Two peaks on a walk | a_position 67 %; a_unison 5; f_type Two Peaks; f_cutoff 500 Hz; f_resonance 90 %; lfo_1_sync_rate 1 bar; lfo_1 > f_morph 80 % one way
The coloured buttons **A B C SUB NOISE** choose what goes through the filter. With **2** you reach the second filter.

# Envelopes
An envelope is what happens after you press a key. **ENV 1** is the volume of every note:
- **ATTACK**: how long the note takes to become loud.
- **DECAY**: how long it takes to fall to the height of **SUSTAIN**.
- **SUSTAIN**: how loud it stays while you hold the key.
- **RELEASE**: how long it rings after you let go.
> Short and plucked | a_position 67 %; f_type Low 24; f_cutoff 2 kHz; amp_attack 1 ms; amp_decay 250 ms; amp_sustain -inf dB; amp_release 200 ms
> Slow and soft | a_position 67 %; a_unison 5; f_type Low 24; f_cutoff 1.2 kHz; amp_attack 900 ms; amp_sustain -3 dB; amp_release 1.5 s
= amp_attack amp_decay amp_sustain amp_release
**ENV 2**, **3** and **4** are free. Drag one onto a knob, for example onto **CUTOFF**: then every note opens the filter.
> An envelope on the filter | a_position 67 %; f_type Low 24; f_cutoff 200 Hz; f_resonance 25 %; e_attack 1 ms; e_decay 300 ms; env_2 > f_cutoff 50 %

# Modulation
Modulation means: a knob moves by itself. That is what brings a sound to life.
- Take **LFO 1** with the mouse and drop it onto a knob. The ring around the knob shows how far it moves, the coloured arc where it is right now.
- Click the knob with the right mouse button to change or remove that.
- Point at a source with the mouse: every knob it moves lights up. If a button like **FX** or **ENV 1** lights up too, there are more behind it.
- The page **MATRIX** lists all of them. There, **via** lets a second source decide how much arrives: for example the **WHEEL** that brings an LFO in. **Curve** bends the way.
> A wobbling bass | a_position 67 %; a_octave -1; f_type Low 24; f_cutoff 300 Hz; f_resonance 25 %; lfo_1_sync_rate 1/8; lfo_1 > f_cutoff 40 %
= lfo_1_sync_rate filter_cutoff
## What can move a knob
- An **LFO** goes up and down, in time with the music (**SYNC**) or freely. Draw its shape: a double click adds a point.
- An **ENV** runs once for every note.
- A **MACRO** is a knob for your hand. Drop it onto several knobs, and one turn moves them all.
- **VELO** is how hard you press a key, **NOTE** which key it is, **WHEEL** the wheel of a MIDI keyboard.
- **Aftertouch** is how hard you go on pressing, **Random** one value by chance for every note. Both are in the menu of the right mouse button on a knob and in the **MATRIX**.
> A slow, breathing pad | a_position 30 %; a_table Harmonic Sweep; a_unison 5; amp_attack 600 ms; amp_release 1.2 s; f_type Low 12; f_cutoff 1.5 kHz; lfo_1_sync Off; lfo_1_rate 0.15 Hz; lfo_1 > a_position 25 %; rev_mix 30 %

# Effects
Effects change the whole sound at the end. Click **FX** at the top left. A click on a name in the list switches it on; drag it up or down to change the order.
- **Reverb** puts the sound into a room, **Delay** repeats it as an echo.
- **Chorus**, **Phaser** and **Flanger** make it swim.
- **Distortion** makes it rough, **Compressor** dense and loud.
- **EQ** makes deep, middle or high parts louder or softer.
> Dry | a_position 67 %; amp_decay 300 ms; amp_sustain -inf dB; amp_release 200 ms; rev_type Hall; rev_mix 0 %; del_mix 0 %
> The same in a hall, with echo | a_position 67 %; amp_decay 300 ms; amp_sustain -inf dB; amp_release 200 ms; rev_type Hall; rev_mix 35 %; del_mix 30 %
Load one of them, then turn: the left knob is the reverb, the right one the echo.
= fx_reverb_mix fx_delay_mix
With a bass, use little reverb: deep tones in a big room become mud.

# Arpeggiator and patterns
The arpeggiator plays the keys that you hold one after the other. Click **ARP**, switch it on and hold three keys.
> Up and up | a_position 67 %; amp_decay 200 ms; amp_sustain -inf dB; amp_release 150 ms; arp_mode Up; arp_rate 1/16; arp_octaves 2; arp_gate 60 %; del_mix 25 %
= arp_octaves arp_gate arp_swing
- Paint the bars on the page: high is loud, all the way down is a rest.
- **HOLD** goes on after you let go.
## Patterns
Click **SEQ** to write melodies: one key then plays a whole pattern. **IDEAS** has some to begin with.
> A pattern on one key | a_position 67 %; f_type Low 24; f_cutoff 900 Hz; amp_decay 200 ms; amp_sustain -inf dB; clip 1 1: 0 1 0 100, 2 1 0 70, 4 1 12 90, 6 1 7 80, 8 1 0 100, 10 1 3 80, 12 1 12 90, 14 1 10 70

# Basses and leads that glide
Many basses and leads play only one note at a time. The buttons for that are below **SUB**.
- **MONO**: only the newest key sounds.
- **LEGATO**: play the next key before you let go of the last one, and the note goes on without starting again.
- **GLIDE**: how long the pitch slides from note to note.
> A gliding bass | a_position 67 %; a_octave -1; sub_level -4 dB; f_type Ladder 24; f_cutoff 500 Hz; f_resonance 40 %; voice_mono On; voice_legato On; voice_glide 90 ms
= voice_glide filter_cutoff
Hold one key and press another one.

# In a DAW
Soundify is also a plugin (VST3 and CLAP) for programs like Musiton.
- The installer puts it in the right place. If your DAW does not show it, let it scan for plugins again.
- Put **Soundify** on an instrument track. It gets its notes from the track.
- The sound is saved in the project, with your own waves and recordings.
- Your presets are the same in the app and in the plugin.
- Tempo comes from the DAW: everything with **SYNC**, the arpeggiator and the patterns follow it.
- Every knob can be automated. The macros are the best ones for that, as they move several things at once.
- No plugin needed for a single sound: **Send to Musiton** at the top of the app hands over the last played key, or a round of the pattern, as a recording.
- **🔍** at the top changes the size of the window.

# Keys and mouse
- **A S D F G H J K L**: white keys. **W E T Y U O P**: black keys (on German keyboards Z instead of Y). Only in the app.
- **Left** and **right** arrow: an octave down or up. Only in the app.
- **Ctrl+Z** and **Ctrl+Y**: undo and redo. Only in the app.
- Knob: drag up or down. Hold **Shift** for small steps. The mouse wheel works too. The exact value is shown beside it meanwhile.
- Double click on a knob: back to where it was at the start.
- Right click on a knob: its modulation.
- Click a wave: 2D or 3D. Drag it up or down: **WT POS**.
- **A** beside the name: a click changes to a second sound, **B**, and back, so that you can compare them.

# When something does not work
## I hear nothing
- Does the number at **Voices** go up when you play? Then look at **MASTER** and at the volume of your computer.
- Does it stay at 0? App: click into the window once, so that it gets your keys. If you have typed into a field, press **Esc**.
- App: click **⚙** and **Sound**. There you see which output plays, and can choose another one.
- Is an oscillator switched on? The little box beside its name must have a tick.
## It crackles
- App: click **⚙**, **Sound** and choose a larger **Block size**. In a DAW, do the same in its settings.
- Less **UNISON** and a shorter **RELEASE** help a slow computer.
## Turn knobs with a MIDI keyboard
- App: right-click a knob, choose **Learn MIDI control** and move a knob or slider of your keyboard. In a DAW, connect it there.
## The MIDI keyboard does not play
- App: click **⚙** and **MIDI**. On Windows, often only one program at a time can use a keyboard. Close the other one.
## I have lost my sound
- **⟲** at the top goes back up to 100 steps.
- The app opens with the sound you had last.
> Start again from the beginning | 

# Der erste Klang
Soundify macht Klang aus kleinen Wellen, die sich sehr schnell wiederholen. Du suchst die Wellen aus, formst sie und bringst sie in Bewegung.
- Klick auf den Knopf hier unten. Er lädt einen Klang.
- Klick unten auf das Klavier oder spiel auf einem MIDI-Keyboard. In der App spielen auch die Tasten **A S D F G H J** deines Computers.
- Dreh am Regler: linke Maustaste darauf gedrückt halten und die Maus hoch oder runter bewegen.
> Eine einfache, helle Welle | a_position 67 %; f_cutoff 20 kHz; f_type Low 24; amp_release 200 ms
= filter_cutoff
**CUTOFF** nimmt dem Klang das Helle weg. Das ist der wichtigste Regler überhaupt.
## Fertige Klänge
Klick oben in der Mitte auf den Namen. Dort gibt es etwa 150 Klänge in Gruppen und eine Suche. Ein Klick lädt einen davon.
- **MACRO 1** öffnet bei den meisten den Filter. **MACRO 2**, **3** und **4** ändern Hall, Echo und Verzerrung, wo ein Klang sie hat.
- Einen eigenen Klang behältst du so: auf dieser Seite einen Namen eintippen und auf **Save** klicken.
- **🎲** würfelt einen neuen Klang. Die rechte Maustaste öffnet einen Regler dafür, wie wild es wird: Links ändert sich der jetzige Klang nur ein wenig, rechts ist alles neu.
- Der Pfeil **⟲** oben macht alles rückgängig, auch das, was dieses Buch lädt.

# Oszillatoren und Wellen
Ein Oszillator ist eine Klangquelle. Es gibt drei große, **OSC A**, **OSC B** und **OSC C**, und zwei kleine Helfer: **SUB** für die Tiefe und **NOISE** für Luft und Rauschen.
In jedem großen steckt eine Wavetable: eine Reihe von Wellen, von der ersten bis zur letzten. **WT POS** wählt die Stelle in dieser Reihe.
> Eine Welle, die sich ändert | a_table Harmonic Sweep; a_position 0 %; amp_release 300 ms
= osc_a_position osc_a_level
Dreh an **WT POS**, während du eine Taste hältst. Das Bild der Welle geht mit. Mit **⏴ ⏵** über dem Bild blätterst du durch die Wavetables.
## Fette Klänge
**UNISON** spielt dieselbe Welle mehrmals, und **DETUNE** verstimmt die Kopien ein wenig. Das macht den Klang breit und kräftig.
> Dünn | a_position 67 %; a_unison 1
> Fett | a_position 67 %; a_unison 7; a_detune 25
= osc_a_unison osc_a_detune osc_a_blend osc_a_width
## Zwei auf einmal
Schalte **OSC B** mit dem kleinen Kästchen neben dem Namen ein. Eine andere Oktave oder ein paar Cent bei **FINE** machen den Klang voller.
> Zwei Oszillatoren | a_position 67 %; b_position 67 %; b_octave -1; b_fine 7; sub_level -6 dB
## Eigene Wellen
**Edit** über dem Bild öffnet die Werkstatt: Zeichne mit der Maus, lade eine Datei oder schreib eine **Formula**. Unten stehen alle Bilder der Reihe; mit Umschalt + Klick wählst du mehrere.
- **Examples** hat fertige Formeln. **Choose all**, dann **Draw**: schon ist die ganze Reihe gezeichnet.
- **Morph** füllt die Reihe mit Zwischenbildern auf, **Change** glättet, dreht um und macht lauter.

# Warps
Ein Warp verbiegt die Welle selbst. Jeder Oszillator hat zwei davon: die beiden Menüs unter dem Bild und die Regler **WARP 1** und **WARP 2**.
- **Sync** startet die Welle immer wieder neu. Das klingt scharf und singend.
- **Bend** und **PWM** drücken die Welle zur Seite. Das klingt hohl und lebendig.
- **FM** rüttelt mit einem anderen Oszillator an der Welle. Das gibt Glocken, Metall und knurrende Bässe.
> Sync, dreh am Regler | a_position 67 %; a_warp Sync; a_warp_amount 30 %
= osc_a_warp_amount
> Bend, bewegt sich von selbst | a_position 100 %; a_warp Bend +; a_warp_amount 30 %; lfo_1_sync Off; lfo_1_rate 0.4 Hz; lfo_1 > a_warp_amount 40 %
Ein Warp, der still steht, ist nur der halbe Spaß. Zieh einen LFO auf seinen Regler, wie im Kapitel über Modulation.

# Aufnahmen und Körner
Klick auf den Namen eines Oszillators, zum Beispiel **OSC A**. Dort wählst du, was er spielt:
- **Wavetable**: Wellen, wie in den Kapiteln davor.
- **Sample**: eine eigene Aufnahme. Klick auf das Bild und wähle eine Datei (WAV, MP3, FLAC, OGG, AIFF).
- **Grains**: spielt viele winzige Stücke der Aufnahme zugleich. Gut für Wolken und Flächen.
- **Spectral**: zerlegt die Aufnahme in ihre Töne, damit du sie einfrieren und dehnen kannst.
- **Instrument**: viele Aufnahmen für die verschiedenen Tasten. Drei sind eingebaut, weitere lädst du in der App mit einem Klick herunter, und eigene SFZ-Dateien gehen auch.
> Ein Xylophon | a_instrument Xylophone; rev_mix 20 %
> Fünf Schläge auf einer Trommel | a_instrument Darbuka
Die Trommel liegt auf fünf Tasten, auf dem Klavier von **C4** bis **E4**. Mit den Computertasten drückst du einmal den **Pfeil nach rechts**: Dann spielen **A W S E D** die Trommel, und beim Xylophon klingen alle Tasten.
Aufnahmen werden in deinem Klang und in deinem DAW-Projekt mitgespeichert. Instrumente nicht: Ein anderer Computer braucht denselben Download oder dieselbe SFZ-Datei.

# Filter
Ein Filter nimmt einen Teil des Klangs weg. **Low** lässt das Tiefe durch, **High** das Helle, **Band** die Mitte.
- **CUTOFF** ist die Stelle, an der er anfängt.
- **RES** lässt den Klang an dieser Stelle ein wenig pfeifen.
- **DRIVE** macht ihn schmutzig und warm.
- **KEYS** öffnet den Filter bei höheren Tasten.
> Dunkel und rund | a_position 67 %; f_type Low 24; f_cutoff 400 Hz; f_resonance 20 %
> Dünn und luftig | a_position 67 %; f_type High 24; f_cutoff 1.5 kHz
> Ein Filter, der spricht | a_position 67 %; f_type Vowel; f_cutoff 600 Hz; f_resonance 60 %
Lade einen davon, dann dreh:
= filter_cutoff filter_resonance filter_drive
Manche Typen haben noch einen Regler **MORPH**. Bei **Morph Band** geht er von Low über Band nach High, bei **Two Peaks** schiebt er die zweite Spitze weg.
> Zwei Spitzen auf Wanderschaft | a_position 67 %; a_unison 5; f_type Two Peaks; f_cutoff 500 Hz; f_resonance 90 %; lfo_1_sync_rate 1 bar; lfo_1 > f_morph 80 % one way
Die bunten Knöpfe **A B C SUB NOISE** wählen, was durch den Filter geht. Mit **2** kommst du zum zweiten Filter.

# Hüllkurven
Eine Hüllkurve ist das, was nach dem Tastendruck passiert. **ENV 1** ist die Lautstärke jeder Note:
- **ATTACK**: wie lange die Note braucht, bis sie laut ist.
- **DECAY**: wie lange sie braucht, um auf die Höhe von **SUSTAIN** zu fallen.
- **SUSTAIN**: wie laut sie bleibt, solange du die Taste hältst.
- **RELEASE**: wie lange sie nach dem Loslassen ausklingt.
> Kurz und gezupft | a_position 67 %; f_type Low 24; f_cutoff 2 kHz; amp_attack 1 ms; amp_decay 250 ms; amp_sustain -inf dB; amp_release 200 ms
> Langsam und weich | a_position 67 %; a_unison 5; f_type Low 24; f_cutoff 1.2 kHz; amp_attack 900 ms; amp_sustain -3 dB; amp_release 1.5 s
= amp_attack amp_decay amp_sustain amp_release
**ENV 2**, **3** und **4** sind frei. Zieh eine davon auf einen Regler, zum Beispiel auf **CUTOFF**: Dann öffnet jede Note den Filter.
> Eine Hüllkurve am Filter | a_position 67 %; f_type Low 24; f_cutoff 200 Hz; f_resonance 25 %; e_attack 1 ms; e_decay 300 ms; env_2 > f_cutoff 50 %

# Modulation
Modulation heißt: Ein Regler bewegt sich von selbst. Das macht einen Klang lebendig.
- Nimm **LFO 1** mit der Maus und lass ihn auf einem Regler los. Der Ring um den Regler zeigt, wie weit er sich bewegt, der farbige Bogen, wo er gerade ist.
- Mit der rechten Maustaste auf dem Regler änderst oder entfernst du das wieder.
- Zeig mit der Maus auf eine Quelle: Alle Regler, die sie bewegt, leuchten auf. Leuchtet auch ein Knopf wie **FX** oder **ENV 1**, sind dahinter noch welche.
- Die Seite **MATRIX** zeigt alle zusammen. Mit **via** bestimmt dort eine zweite Quelle, wie viel ankommt: zum Beispiel das **WHEEL**, das einen LFO erst hereinholt. **Curve** biegt den Weg.
> Ein wackelnder Bass | a_position 67 %; a_octave -1; f_type Low 24; f_cutoff 300 Hz; f_resonance 25 %; lfo_1_sync_rate 1/8; lfo_1 > f_cutoff 40 %
= lfo_1_sync_rate filter_cutoff
## Was einen Regler bewegen kann
- Ein **LFO** geht auf und ab, im Takt der Musik (**SYNC**) oder frei. Zeichne seine Form: Ein Doppelklick setzt einen Punkt.
- Eine **ENV** läuft bei jeder Note einmal ab.
- Ein **MACRO** ist ein Regler für deine Hand. Zieh ihn auf mehrere Regler, dann bewegt ein Dreh sie alle.
- **VELO** ist, wie fest du eine Taste drückst, **NOTE** welche Taste es ist, **WHEEL** das Rad am MIDI-Keyboard.
- **Aftertouch** ist, wie fest du nach dem Anschlag weiterdrückst, **Random** ein Zufallswert für jede Note. Beide findest du mit der rechten Maustaste auf einem Regler und in der **MATRIX**.
> Eine Fläche, die langsam atmet | a_position 30 %; a_table Harmonic Sweep; a_unison 5; amp_attack 600 ms; amp_release 1.2 s; f_type Low 12; f_cutoff 1.5 kHz; lfo_1_sync Off; lfo_1_rate 0.15 Hz; lfo_1 > a_position 25 %; rev_mix 30 %

# Effekte
Effekte verändern am Ende den ganzen Klang. Klick oben links auf **FX**. Ein Klick auf einen Namen in der Liste schaltet ihn ein; zieh ihn hoch oder runter, um die Reihenfolge zu ändern.
- **Reverb** stellt den Klang in einen Raum, **Delay** wiederholt ihn als Echo.
- **Chorus**, **Phaser** und **Flanger** lassen ihn schwimmen.
- **Distortion** macht ihn rau, **Compressor** dicht und laut.
- **EQ** macht tiefe, mittlere oder hohe Teile lauter oder leiser.
> Trocken | a_position 67 %; amp_decay 300 ms; amp_sustain -inf dB; amp_release 200 ms; rev_type Hall; rev_mix 0 %; del_mix 0 %
> Dasselbe in einem Saal, mit Echo | a_position 67 %; amp_decay 300 ms; amp_sustain -inf dB; amp_release 200 ms; rev_type Hall; rev_mix 35 %; del_mix 30 %
Lade einen davon, dann dreh: Der linke Regler ist der Hall, der rechte das Echo.
= fx_reverb_mix fx_delay_mix
Bei einem Bass nimm wenig Hall: Tiefe Töne in einem großen Raum werden matschig.

# Arpeggiator und Muster
Der Arpeggiator spielt die Tasten, die du hältst, nacheinander. Klick auf **ARP**, schalte ihn ein und halte drei Tasten.
> Immer aufwärts | a_position 67 %; amp_decay 200 ms; amp_sustain -inf dB; amp_release 150 ms; arp_mode Up; arp_rate 1/16; arp_octaves 2; arp_gate 60 %; del_mix 25 %
= arp_octaves arp_gate arp_swing
- Mal die Balken auf der Seite: hoch ist laut, ganz unten ist eine Pause.
- **HOLD** spielt weiter, wenn du loslässt.
## Muster
Klick auf **SEQ**, um Melodien zu schreiben: Eine Taste spielt dann ein ganzes Muster. Unter **IDEAS** gibt es welche für den Anfang.
> Ein Muster auf einer Taste | a_position 67 %; f_type Low 24; f_cutoff 900 Hz; amp_decay 200 ms; amp_sustain -inf dB; clip 1 1: 0 1 0 100, 2 1 0 70, 4 1 12 90, 6 1 7 80, 8 1 0 100, 10 1 3 80, 12 1 12 90, 14 1 10 70

# Gleitende Bässe und Leads
Viele Bässe und Leads spielen immer nur einen Ton. Die Knöpfe dafür sind unter **SUB**.
- **MONO**: Nur die neueste Taste klingt.
- **LEGATO**: Drück die nächste Taste, bevor du die letzte loslässt, und der Ton geht weiter, ohne neu anzufangen.
- **GLIDE**: wie lange die Tonhöhe von Note zu Note gleitet.
> Ein gleitender Bass | a_position 67 %; a_octave -1; sub_level -4 dB; f_type Ladder 24; f_cutoff 500 Hz; f_resonance 40 %; voice_mono On; voice_legato On; voice_glide 90 ms
= voice_glide filter_cutoff
Halte eine Taste und drück eine andere dazu.

# In einer DAW
Soundify ist auch ein Plugin (VST3 und CLAP) für Programme wie Musiton.
- Die Installation legt es an die richtige Stelle. Wenn deine DAW es nicht zeigt, lass sie noch einmal nach Plugins suchen.
- Leg **Soundify** auf eine Instrumentenspur. Es bekommt seine Noten von der Spur.
- Der Klang wird im Projekt gespeichert, mit deinen eigenen Wellen und Aufnahmen.
- Deine Presets sind in der App und im Plugin dieselben.
- Das Tempo kommt von der DAW: Alles mit **SYNC**, der Arpeggiator und die Muster folgen ihm.
- Jeder Regler lässt sich automatisieren. Am besten eignen sich die Macros, weil sie mehreres zugleich bewegen.
- Für einen einzelnen Klang geht es ohne Plugin: **Send to Musiton** oben in der App übergibt die zuletzt gespielte Taste oder eine Runde des Musters als Aufnahme.
- **🔍** oben ändert die Größe des Fensters.

# Tasten und Maus
- **A S D F G H J K L**: weiße Tasten. **W E T Z U O P**: schwarze Tasten (auf englischen Tastaturen Y statt Z). Nur in der App.
- Pfeil **links** und **rechts**: eine Oktave tiefer oder höher. Nur in der App.
- **Strg+Z** und **Strg+Y**: rückgängig und wiederholen. Nur in der App.
- Regler: hoch oder runter ziehen. Mit **Umschalt** geht es in kleinen Schritten. Das Mausrad geht auch. Daneben steht dabei der genaue Wert.
- Doppelklick auf einen Regler: zurück zum Anfangswert.
- Rechtsklick auf einen Regler: seine Modulation.
- Klick auf eine Welle: 2D oder 3D. Hoch oder runter ziehen: **WT POS**.
- **A** neben dem Namen: Ein Klick wechselt zu einem zweiten Klang, **B**, und wieder zurück, damit du sie vergleichen kannst.

# Wenn etwas nicht geht
## Ich höre nichts
- Steigt die Zahl bei **Voices**, wenn du spielst? Dann schau auf **MASTER** und auf die Lautstärke deines Computers.
- Bleibt sie bei 0? App: Klick einmal ins Fenster, damit es deine Tasten bekommt. Wenn du in ein Feld getippt hast, drück **Esc**.
- App: Klick auf **⚙** und **Sound**. Dort siehst du, welcher Ausgang spielt, und kannst einen anderen wählen.
- Ist ein Oszillator an? Im kleinen Kästchen neben seinem Namen muss ein Häkchen sein.
## Es knackt
- App: Klick auf **⚙**, **Sound** und wähle eine größere **Block size**. In einer DAW machst du dasselbe in ihren Einstellungen.
- Weniger **UNISON** und ein kürzeres **RELEASE** helfen einem langsamen Computer.
## Regler mit dem MIDI-Keyboard drehen
- App: Rechtsklick auf einen Regler, **Learn MIDI control** wählen und am Keyboard einen Regler bewegen. In einer DAW verbindest du ihn dort.
## Das MIDI-Keyboard spielt nicht
- App: Klick auf **⚙** und **MIDI**. Unter Windows kann oft nur ein Programm zugleich ein Keyboard benutzen. Schließ das andere.
## Mein Klang ist weg
- **⟲** oben geht bis zu 100 Schritte zurück.
- Die App öffnet mit dem Klang, den du zuletzt hattest.
> Ganz von vorn anfangen | 

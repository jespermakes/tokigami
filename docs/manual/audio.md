---
title: Sound
description: Fix the sound in one card (voice even, loud camera down, talking head, music ducked), fit music to the film, and set levels by keyboard.
order: 40
---

Sound is half the film and most of what people complain about. Tokigami gives you two big buttons
and a handful of keys. The big buttons do in one step what used to take an evening.

## Fix sound

**Fix sound…** sits in the timeline's toolbar (also **Clip ▸ Fix the Sound…**). It opens a card
that says what is in the film ("166 voice-over clips, 367 camera clips and 1 music clip") and asks
what to do before it touches anything:

![The Fix the sound card: what the film holds, then five choices with tick boxes, and the Fix the sound button](img/fix-sound-card.png)

- **Bring every voice-over clip to one even level** (-17.5 LUFS), up or down.
- **Then make the voice-over as loud as it goes without clipping.** Off unless you tick it.
- **Turn loud camera sound down** (the saw, the planer). Only a clip whose loudest moment is loud
  enough to fight the voice goes down. Quiet camera sound (footsteps, birds) keeps its level, and
  a level you set lower stays.
- **Keep the camera sound as the main sound (talking head).** For a film where you talk to the
  camera: the camera sound is levelled like a voice and never turned down as noise. A film with
  camera sound and no voice-over gets this one ticked for you.
- **Duck the music under speech.** The music goes 12 dB down while someone talks, and back up
  in between.

Music, sound effects and room tone are otherwise left alone, and clips under 0.4 seconds (a
breath, a click) are skipped. The card remembers what you picked for each film, so the next
time it offers the same.

Press **Fix the sound** and the card shows the steps while it works: which clip it is on, how
many minutes of sound are left and about how long it will take. You can keep cutting meanwhile,
or press **Stop** and nothing changes.

When it is done the card closes and a line says what changed. The whole fix is one undo step:
<kbd>Ctrl</kbd>+<kbd>Z</kbd> and it is gone.

![The line it leaves: 165 voice-over clips levelled, 272 loud camera clips turned down, the music ducked, and how long it took](img/fix-sound-done.png)

How it knows which clip is voice: a sound file on a track named VO, or from a folder with vo in
its name. The same rule sorts media into bins ([Media panel](/manual/project-panel)). It works on
clip gain, so the volume you set by hand on top of it stays yours.

## Duck one music clip

To duck only some music, select the music clips and press **Generate Keyframes** in the
**Sound by Role** panel (the clip's Ducking settings say against which sounds, how far down and how
fast). It measures on the same kind of card, so the editor does not freeze on a long film. If a
clip already has volume keyframes you set by hand, it asks first: **Keep my own volume
keyframes** leaves those clips as they are.

![The Duck the music card: one clip carries two volume keyframes set by hand, and a tick box keeps them](img/duck-the-music-card.png)

## Fit music

A music track is almost never the length of your film. Fit music cuts it on the beat so it ends
when the film ends, without a jump you can hear.

Right-click a music clip on the timeline and open **Fit Music**:

- **To film end** fits it to the end of the picture.
- **To range** fits it to the In and Out marks.
- **Fill gap** fits it to the empty space it sits in.
- **Length…** asks for a length in seconds.
- **Open fit mode** opens the clip tall on the timeline, with the cuts shown, so you can move them.
- **Undo Fit** puts the original back.

Each row shows the length it will make before you pick it. The same commands are in
**Clip ▸ Fit Music**.

The fast way is the mouse: hold <kbd>Shift</kbd>+<kbd>Alt</kbd> and drag the music clip's right edge.
While you drag, the clip shows the fit it will make at that length; let go and it is done. The
**Fit Music Tool** in the Tools panel does the same without the keys held.

It cuts at whole bars, works shorter and longer, and keeps the track's own ending where it can.
In fit mode you get three versions to pick from (keys <kbd>1</kbd> to <kbd>3</kbd>), and you can drag
a joint to another bar. It leans toward the bar that matches best; hold <kbd>Alt</kbd> to put it
exactly where you drop it.

Limits, said plainly: music over 10 minutes is refused, and the first fit of a track waits for the
music to be read (a second or so; the clip says "sketch, reading the music…" until then).

## Levels by keyboard

Select one or more clips, then:

| Key | What it does |
|---|---|
| <kbd>]</kbd> | clip a little louder |
| <kbd>[</kbd> | clip a little quieter |
| <kbd>Shift</kbd>+<kbd>]</kbd> | a lot louder |
| <kbd>Shift</kbd>+<kbd>[</kbd> | a lot quieter |
| <kbd>G</kbd> | type an exact gain (Clip ▸ Audio Options ▸ Audio Gain) |
| <kbd>Shift</kbd>+<kbd>G</kbd> | audio channels (Clip ▸ Modify ▸ Audio Channels) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> | the default sound transition on the cut nearest the playhead |
| <kbd>Shift</kbd>+<kbd>S</kbd> | sound on or off while you scrub |

## Mixers and meters

- <kbd>Shift</kbd>+<kbd>6</kbd> opens the track mixer: one fader per track, with meters.
- <kbd>Shift</kbd>+<kbd>9</kbd> opens the clip mixer: the same, for the clips under the playhead.
- **Window ▸ Workspaces ▸ Audio** (<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>5</kbd>) lays the screen out
  for sound work.

## Words from the sound

The Text panel turns speech into text you can read and cut by. It needs a speech model the first
time: press **Transcribe** in the Text panel and it offers to download it. Until a film has a
transcript, the tools that work on it (like removing pauses) stay greyed out.

Recording your voice inside Tokigami has its own page: [Record](/manual/record). Cutting the
takes into a clean voice track: [VO cut](/vo-cut).

---
title: Other editors
description: Bring a film in from Premiere Pro, DaVinci Resolve, Final Cut Pro, Avid or Kdenlive, and send one back out.
order: 14
---

You can bring a cut in from the editor you used before, and send one back out if someone on your
team still cuts there.

## Bring a film in

File ▸ Import from Another Editor… opens a file picker. Pick the file the other editor wrote, and
Tokigami works out what it is from the file itself.

| Coming from | Pick this file |
|---|---|
| Premiere Pro | the project itself (`.prproj`), or File ▸ Export ▸ Final Cut Pro XML from Premiere (`.xml`) |
| DaVinci Resolve | File ▸ Export ▸ Timeline in Resolve, as FCPXML (`.fcpxml`) or AAF |
| Final Cut Pro | File ▸ Export XML in Final Cut (`.fcpxml`, or the `.fcpxmld` bundle) |
| Avid Media Composer | an AAF export (`.aaf`) |
| Kdenlive | the project itself (`.kdenlive`) |
| Anything else | OpenTimelineIO (`.otio`), an EDL (`.edl`) or OMF (`.omf`) |

DaVinci Resolve's own project and timeline files (`.drp`, `.drt`) only open in Resolve. Tokigami
says so and tells you what to export from Resolve instead.

While Tokigami reads the file, a card in the middle of the window shows how far it has got. It also
looks for the footage, the same way it does for a Premiere project: where the file says it is,
next to the project, and in the usual places on your drives. Anything it can't find stays offline,
and the footage panel lists it with Find… to look in a folder.

An EDL doesn't say what frame rate it was cut at, so Tokigami reads it at the frame rate of the
sequence you have open.

## Send a film out

File ▸ Export for Another Editor… asks which editor the film is for, then where to save it.

| For | You get | Open it with |
|---|---|---|
| Premiere Pro | Final Cut Pro XML (`.xml`) | File ▸ Import in Premiere |
| DaVinci Resolve | FCPXML (`.fcpxml`) | File ▸ Import ▸ Timeline in Resolve |
| Final Cut Pro | FCPXML (`.fcpxml`), or tick the box for a `.fcpxmld` bundle | File ▸ Import ▸ XML in Final Cut |
| Avid Media Composer | AAF (`.aaf`), with the footage linked where it is | File ▸ Import in Media Composer |
| Kdenlive | OpenTimelineIO (`.otio`) | Kdenlive's OpenTimelineIO import |
| OpenTimelineIO | `.otio` | any tool that reads it |
| EDL | CMX 3600 (`.edl`) | any editor; an EDL holds one video track |

The file points at your footage where it is. Copy the footage along with the file if the other
editor runs on another machine.

## What did not come across

Every editor keeps a cut a bit differently, and some things have nowhere to go. After an import or
an export, a card lists what did not come across, or came across changed. A title, for example,
or a speed ramp, a transition between two tracks, or a second video track in an EDL. Nothing is
dropped without a line on that card.

Clips, their order, their in and out points and the tracks they sit on always come across, both
ways. That's the cut. Titles and most effects have to be redone on the other side.

## From an agent or the command line

Both are commands, so an agent can do them too:

    hyprcut.interchange.import  {"path": "/data/films/cut.fcpxml"}
    hyprcut.interchange.export  {"editor": "resolve", "path": "/data/films/cut.fcpxml"}
    hyprcut.interchange.editors {}

The editors are `premiere`, `resolve`, `finalcut`, `avid`, `kdenlive`, `otio` and `edl`. Both
answers have a `notCarried` list, the same lines the card shows.

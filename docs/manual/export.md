---
title: Export
description: Turn the sequence into a video file, from the Export page, the quick export button or the command line.
order: 60
---

<kbd>Ctrl</kbd>+<kbd>M</kbd> (File ▸ Export ▸ Export) opens the **Export** page for the sequence you
are in. The **Export** tab in the top bar goes there too.

![The Export page: settings on the left, the picture in the middle, the summary and the Export button on the right](img/export-page.jpg)

## The four things to check

1. **File Name** and **Location**. The name starts as the sequence's; the folder as the film's.
2. **Preset**. **Match Source – Adaptive High Bitrate** makes an H.264 `.mp4` the size and
   frame rate of your sequence. **More presets…** has the rest: YouTube 1080p and 4K, Vimeo,
   portrait for phones, high quality masters, sound only.
3. **Range**. **Entire Source** is the whole sequence. If you set In and Out marks, the range
   starts on **Source In/Out**, which exports only the part between them. That is the one that
   catches people: if your export is four seconds long, look here. **Work Area** and **Custom**
   are the other two.
4. **Captions**, if the sequence has any: burned in, or a sidecar file. See
   [Titles and captions](/manual/titles#captions-in-the-export).

The right side shows a **Summary** and an **Estimated size**. Then press **Export**.

## While it runs

The page is not a waiting room. The export runs in the background and the status bar shows how far
it is and how long is left ("Exporting… 27% 0:09 left"). Keep cutting. The Export button turns
into **Cancel** while it runs.

![The status bar during an export: percent done and time left](img/export-progress.png)

Click that line for a small window with the details: what file it is making and where, which
stage it is in, frames done, speed against real time. When it ends it says how (size on disk,
warnings, if any) and offers **Show in Folder**.

## The queue

**Send to Queue** instead of Export adds the job to a list and keeps the page open, so you can set
up a second version (a 4K master and a small preview, say) and run them one after the other.

## Quick export

The export button in the header, top right, opens a small window: file name, folder and a short
list of presets (Match Source, YouTube 1080p and 4K, Vimeo, high quality). Pick one, press
**Export**, and you never left the Edit page.

![The quick export window: file name, folder, a preset list and an Export button](img/quick-export.png)

## Other ways out

**File ▸ Export** also has:

- **Captions…** for the caption file on its own.
- **Export Transcript…** for the words, from the Text panel's transcript.
- **Selection as Tokigami Project…** for a piece of the film as a film of its own.
- Timeline files for other editors and finishing tools: **EDL…**, **FCPXML…**, **Final Cut Pro
  XML…**, **OpenTimelineIO…**, **AAF…**, **OMF…**, **Avid Log Exchange…**.

The camera button under the Preview saves the frame under the playhead as a still. Markers go out
as a spreadsheet from **Markers ▸ Export Markers as CSV…**.

## From the command line

The same export works without a window. Handy on a second machine, or for a batch:

```bash
tokigami-cli --project my-film.tokigami export my-film.mp4 --range entire
tokigami-cli --project my-film.tokigami export my-film-yt.mp4 --preset "YouTube 1080p Full HD"
tokigami-cli export --list-presets youtube
```

It waits until the file is written and says how long it took. Missing media renders as
placeholder frames and the command says so and fails, unless you pass `--allow-offline`. More on
the [Automation](/manual/automation) page.

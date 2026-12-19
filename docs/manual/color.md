---
title: Colour
description: The Color page, fixing a whole film's colours in one go, and grading a single shot by hand.
order: 45
---

Colour has a page of its own: the **Color** tab in the top bar. No timeline there. The picture,
a scope, a strip of your shots and the tools, all on one screen, nothing folded away.

![The Color page: picture top left, scope top right, the shot strip across the middle, and the balance sliders, wheels and curve along the bottom](img/color-page.jpg)

## Fix the whole film first

Most footage needs the same two things: the white made white, and the light lifted. Then you want
one look over all of it, so a dark shed shot and a sunny field shot feel like one film.

**fix the colours** (top right, over the scope, or **Clip ▸ Fix the Colours…** on the Edit page)
opens a card for every camera clip of the sequence at once. It starts measuring the clips while
you choose, and the line at the bottom counts them ("409 of 410 camera clips measured, ready").

![The Fix the colours card: the fix clip by clip, a strip of looks drawn on the shot, the strength and four dials, a name field to save your own look, and Apply to all clips](img/fix-colours-card.png)

**The fix, clip by clip.** Each clip is fixed on its own first:

- **Take the colour cast off each shot** (the yellow of indoor light).
- **Lift dark shots**, one stop at most. A night shot stays a night shot.
- **Also the clips I graded by hand.** Off by default, so a shot you graded yourself keeps its
  grade. The line says how many there are.

**The look on top.** Then one look goes over all of them, so a dark shed and a sunny field end
up one film: **Fixed only**, **Bright and clear**, **Warm workshop**, **Faded film**, **Cool and
quiet** or **Black and white**. The tiles are drawn on your own shot, the one under the
playhead.

**Make it your own.** **Strength of the look** sets how much of it, and four dials go on top:
**Warmth**, **Brightness**, **Contrast** and **Colour**. **Reset the dials** puts them back to the
middle. The chosen tile redraws when you let go of a slider.

Made a look you like? Type a name in the field and press **Save as my own look**. It shows as a
starred tile in this card in every film after that, and **Delete this look** takes it away.

**Apply to all clips** grades them, one undo step for the lot. Run it again with another look
and it replaces only its own grades; a hand grade stays. The card keeps the choices of each film.

What it does not do yet: match shots of the same scene to each other, and touch stills or
graphics. It works on camera footage only.

## One shot by hand

The strip shows every shot of the sequence. Click one, or step with <kbd>Up</kbd> and
<kbd>Down</kbd> (the previous and next cut). A dot marks a shot that has a grade.

Along the bottom:

- **balance and light**: Temperature, Tint, Saturation, Exposure, Contrast, Highlights, Shadows,
  Whites, Blacks. The first change adds a grade to the shot; no add button.
- **auto balance** finds something white or grey in the shot and balances on it, and lifts the
  exposure if the shot is dark (one stop at most). With nothing white or grey in the shot it leaves
  the colour alone and says so in the status bar. Grass and blown-out skies do not fool it into a
  pink picture; it skips greens on purpose.
- **wheels**: Shadows, Midtones and Highlights, each with a level under it.
- **curve**: light, red, green and blue.

Every drag is one undo step.

Beside the strip: **copy grade**, **paste grade** (onto the shot you are on) and **reset shot**.
Copy from a shot you like, step to the next, paste.

## Before and after

**before / after** in the top left corner of the picture puts a line across it: the shot without
its grade on one side, with it on the other. Drag the line, double-click it for the middle, or use
<kbd>Left</kbd> and <kbd>Right</kbd> when it has focus. It shows while playback is stopped, with
the picture at **Fit**, on a shot that has a grade. Otherwise it tells you why not ("no grade on
this shot yet", "set the picture to Fit to compare").

## The scope and more tools

The top right shows a scope, the RGB parade in the picture above.
**more tools** swaps it for the rest of the grading tools: looks and LUTs, a vignette and the
one-colour tools. Some tools (input LUT, hue curves, shot match) are not on this page yet. The
full panel still has them on the Edit page: **Window ▸ Color Grading**, with **Window ▸ Video
Scopes** beside it.

If you come from Premiere: that panel is where your grading habits live. The Color page is the
quick way.

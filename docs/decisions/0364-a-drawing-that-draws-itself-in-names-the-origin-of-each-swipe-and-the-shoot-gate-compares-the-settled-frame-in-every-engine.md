---
number: "0364"
title: "A drawing that draws itself in names the origin of each swipe, and the shoot gate compares the settled frame in every engine"
status: built
date: 2026-11-28
area: theme
supersedes: []
---

## 0364 A drawing that draws itself in names the origin of each swipe, and the shoot gate compares the settled frame in every engine

Built (2026-11-28). The owner sent a screenshot of the landing scene in their browser after it had loaded: the note
square the figure holds and the sparkles had no fill, the green fill of the file icon began about 20 px in from its
left edge, and the pink bar of the browser window began 60 percent of the way along. The outlines were whole.

The cause is the fill swipe of decision 0290. Each fill of the scene is shown through a mask whose white rectangle
scales from 0 to 1.25 in five steps (`transform: scaleX`) from its own left edge, which the file asked for with
`transform-box: fill-box; transform-origin: 0 50%`. Firefox ignores `transform-box` on an element inside a `<mask>`
and scales about the origin of the drawing instead. A rectangle at x scaled by 1.25 sits at 1.25 x: every fill
ends a quarter of its distance from the left edge too far right, and a fill past four fifths of the width ends
outside its own shape and shows nothing. Chromium takes `transform-box`, so every shot we made, all in Chromium,
showed the whole drawing. Reproduced with Playwright's Firefox 1572 on petal: mint 5167 and pink 2887 pixels
settled against 5537 and 4568 with the motion off, and no sky or yellow at all.

Each fill now names its origin in user units, `transform-origin: <x>px <y>px` at the left edge and the middle of its
own rectangle, with no `transform-box`: the origin is then the same point in every engine. The drawing in Firefox
settles to the same pixels as the drawing with motion off.

The shoot gate (`cargo xtask shoot`, `tools/shoot/shoot.mjs`) now loads each page that draws itself in twice, with
and without `prefers-reduced-motion`, waits seven seconds, and counts the pixels of each paint-box colour over the
whole page: a colour may differ by 3 percent, or the shot fails and says which colour and by how much. It does so
in Chromium and, when Playwright's Firefox is installed on the host (`docs/workflow.md` says how), in Firefox. A host without it says so and checks Chromium only. The widths are the plan's.

A browser whose first paint of a masked image is late shows a partial frame for a second or more (Firefox did, at
1.5 s). The gate waits for the settled state, which is the state a reader keeps.

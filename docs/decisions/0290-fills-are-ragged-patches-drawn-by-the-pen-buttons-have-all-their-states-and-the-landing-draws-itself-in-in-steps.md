---
number: "0290"
title: "Fills are ragged patches drawn by the pen, buttons have all their states, and the landing draws itself in, in steps"
status: built
date: 2026-11-28
area: theme
supersedes: []
---

## 0290 Fills are ragged patches drawn by the pen, buttons have all their states, and the landing draws itself in, in steps

Amended by 0360: the theme's patches and marks live in `crates/runtime/plugin/theme/doodle/assets/marks/`.

Built (2026-11-28). The owner looked at the shipped dashboard, landing and docs and said buttons, background fills and
animations looked wrong. They were, in three ways, found by taking the pages in a browser beside the mock
(`.impeccable/mocks/doodle`, git-ignored): a fill was a plain rectangle offset by 5 px and 4 px where the mock's is a
hand-painted patch; the landing's yellow button and its code and note boxes had their fill painted over their own
frame, and the frame sat 12 px inside the box where the mock's lines run along the box's edge; and nothing moved
(0190 and 0180 left the pen's motion to a script). This decision amends 0180, 0182 and 0190 on those points and
leaves the rest of them as built.

- **A fill is a patch of paint.** `freehand::mark::Swatch` is a 320 px square holding one bucket fill: the
  highlighter's pass round a rectangle whose edge runs through the middle of a 16 px band, with corners that miss by up
  to 2 px and an edge jitter of 3 px. A stylesheet lays it as a nine-slice under a box, on `::before`:
  `border-image: <patch> 16 fill / 16px / 8px stretch`, moved 5 px right and 4 px down as before. The 8 px outset puts
  the painted edge exactly on the box, the 16 px slice keeps its thickness at any size, and the sides stretch along
  their length, so a long box gets one slow wobble where a repeated tile would show a seam. Nothing is drawn in the
  browser and nothing needs a script. The dashboard draws its patches when asked, like its frames
  (`/patch-<colour>-<n>.svg`, five colours of the paint box in three hands, `Asset::Patch`); the theme's are written by
  `cargo xtask brand` beside the marks (`/marks/patch-<colour>-<n>.svg`, four colours in two hands) so that the pen's
  numbers (`Swatch::SIDE`, `BAND`, `marker`) are in one place. An SVG file cannot read a custom property, so a colour is
  a file; each colour comes from `token::Colour` and no stylesheet holds a second copy. The old `mint.svg` is gone; the
  stretched strip behind the docs site's name (`highlight.svg`) stays, since the mock draws that one as a strip. Pills
  stay plain rounded boxes, as in the mock, and an inline highlight stays the mock's flat gradient that grows.
- **Frames on the edge, above the fill.** A box with its own `border-image` paints its frame as its border, which
  a `::before` with a negative `z-index` covers. A framed box with a fill now wears its frame on `::after` (the
  dashboard already did), and every frame is `border-image: frame 18 / 18px / 10px`, which draws the lines on the
  box's edge at their own width, not scaled down by a quarter as `18 stretch` into a 14 px border did. Paddings are the
  mock's: the hero's `56px 64px 48px`, the yellow button's `0 30px` at 62 px, the sticky note's `20px 26px 18px`.
- **Buttons.** A link styled as a button and a real `<button>` share one rule on the dashboard: a drawn frame, the
  mock's padding and type size, a fill only where the mock has one (the main button yellow, a danger button pink, the
  tabs and the open link their own colours; a ghost button takes its fill on hover). Pointed at, a button lifts
  1 px. Pressed, its frame and words move by the fill's own offset (5 px, 4 px) and the fill stays, so the lines land
  on the paint; the move is a `translate` in two steps over 0.12 s and only where motion is allowed. Focus is the
  dashed red ring of the mock at 4 px, outside the frame. A disabled button loses its fill, draws its frame at 40 %
  and reads in pencil, and a disabled field is cloud grey. The landing's `publish it` keeps the mock's own
  hover (`translate(-1px, -2px) rotate(-1.2deg)`) and press (`translate(1px, 2px)`), with its fill and frame moving
  together. A link on the dashboard is the red pen underline with the highlighter growing in four steps on hover or
  focus; the docs header, the sidebar and the outline underline the same way. The pager's boxes take a patch on hover
  and focus, and the hint reads in ink on it, since red on yellow is under 4.5:1.
- **Motion, only where the reader allows it.** The tab's two-step nudge (0.12 s) stays. A link's highlighter grows
  over 0.24 s in four steps. On the landing, the scene (`landing/scene.svg`) draws itself: each stroke is revealed along
  its centreline through a mask (a dash that runs 1.4 line lengths, four steps over 0.3 s, started 65 ms after the
  stroke before it, after 250 ms), then each fill is swiped in from the left (five steps over 0.32 s, 140 ms apart).
  The pen's strokes are filled outlines, so a dash on them would do nothing; the mask holds the centreline, which
  `cargo xtask brand` already has. The red arrows and the four ticks wipe in by `clip-path` in steps, one after the
  other. All of it is inside `prefers-reduced-motion: no-preference`: with the preference set there is no animation and
  every mark is at its end, and where no style loads the masks show the whole drawing. The last step before the end of
  each animation already shows everything (a dash longer than the line, a scale past the box), so a browser that does
  not deliver the final frame of an animation in an image still shows the finished picture. The animation lives inside
  the SVG file because the scene is an `<img>`, so no script and no inline style is added to a page: the page's policy
  (`style-src 'self'`, no script) is as it was. Verified in Chromium: a file's own `<style>` runs in an image under
  that policy.
- **Seen, not guessed.** `cargo xtask shoot` takes close pictures of named elements in the states hover, press and
  focus, with motion on, after a wait (`tools/xtask/src/shoot/plan.rs`), and the landing at fixed moments after its
  load. A selector that matches nothing is an error that names it. The moments come from the browser's screencast, since
  a screenshot of a page that is drawing itself takes seconds; each moment takes the last frame at or before it and the
  log says which frame that was. The rest picture of the landing waits for the scene to finish.

**What still differs from the mock:**

- **The scene's strokes are a little thinner** than the mock's, which draws at the element's measured size with
  anti-aliasing off; a file shown as an image is scaled by the browser.
- **No pencil boil, no frame loops, no scribble on the note.** They redraw or swap frames and need a script, which
  the pages do not run.
- **Drawn in at load, not on sight.** The mock starts a draw-in when its scene scrolls into view; a page with no
  script starts at load, so a scene below the fold is finished by the time it is reached. The arrows and ticks are the
  same.
- **The mock's "3 px grid" is not in the code.** `pen.js` and the pen it loads draw an edge that is jittered and
  smoothed through curves; measured on the mock's pictures at 8x, an edge wanders by about 2 px and a corner is rounded.
  The patches match that, not a grid.
- **Every patch of a colour and hand is one drawing**, stretched to the box, so two boxes of one colour in one hand wobble
  alike. Tabs and neighbouring boxes use different hands.
- **The landing's nav is a links-only paragraph** before the first rule, which the panels layout turns into
  `nav.hand-nav` (`Opening::links`); it lists how it reads, sources and self-host, where the mock also has sign in
  (no such page) and the footer has roadmap where the mock has status.
- **The reactive note under the field is its static first state.** The mock changes it with a script; the page's
  policy allows none.
- **The reader card's body face is Literata**; the mock's Georgia fell back to a sans.
- **Copy is the shipped copy** where the mock's claims are not true yet (sources text, `exclude = ["wip/**"]`, three
  ticks).

The landing was measured against the mock at 1440 and 390 with `shoot`'s `boxes` probe, which logs each element's
position and size; sections, headings and cards agree to within about 10 px, buttons and the field to 3 px. Captions
inside the scene and the keep drawing are real text in an embedded subset of Gaegu (`brand/fonts`), since a drawing
shown as an image cannot reach the page's fonts; a letter outside the subset is a `Problem::Glyph` error.

**Reversal:** if a fill must differ per box, the pen goes to the browser as 0034 describes and draws a patch at the
box's size, behind these as the fallback. If the patches look too alike, add hands; each is two lines of a list.

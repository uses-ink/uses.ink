---
number: "0310"
title: "The landing is measured against the mock at both widths, and the dashboard's hello is a flag-waving figure"
status: built
date: 2026-11-28
area: theme
supersedes: []
---

## 0310 The landing is measured against the mock at both widths, and the dashboard's hello is a flag-waving figure

Amended by 0360: the landing and docs it measures are built by `ink:theme-doodle`.

Built (2026-11-28). This closes the list of what still differed in 0290. `cargo xtask shoot mock` now also takes the
four dashboard screens of the mock (`dashboard/*.html`), so the dashboard and the landing are measured against the
mock from the same engine, in the same browser, at 1440 and 390. The landing's `boxes` probe was read for both.

- **The landing at 1440 agrees to the pixel** on every section (y 98, 791, 1774, 2453, 3018, 3598 in both), the headings,
  the cards, the buttons and the footer. What the numbers still show is copy: the mock's readers panel has a fourth
  tick, which makes its list 45 px taller and puts its heading 23 px higher than ours (3 ticks, since the fourth is a
  claim that is not true), the sources have other sentences, the toml sample is `drafts` where ours is `exclude`, and
  the footer says status where ours says roadmap.
- **Small fixes.** The hero's paragraph is 420 px wide as in the mock (409 made it wrap one word early); the field's
  input fills its frame (404 by 62, was 398 by 56); the toml sample's first line is ink, not the comment grey; the
  tick labels wrap as plain text, not balanced; the inline code of a source card (`ink push`) is the browser's
  monospace at .78em, which is what the mock renders (its `code` there never gets the mock's own face; Radon is only
  used where the mock names it), 90 px wide as in the mock.
- **The 390 landing** was measured for the first time. The hero agrees exactly (y 144, h 931, h1 155, form 138). The
  panels were 4 px late each, since the phone layout's grid had a 4 px row gap that the mock does not have; the gap
  moved into the header and the nav, and the second and third panels now start on the mock's y (1075, 2853). The
  footer links were 23 px where the mock sets every `nav` to 20 px at this width, and are 20 px now. The remaining
  differences are copy: the sources panel is 53 px shorter (one line less in two of its cards) and the sticky note wraps
  one word earlier.
- **The reader card's face stays Literata.** The mock's card says `Georgia, "Iowan Old Style", serif`, which is
  whatever the machine has: Times-like on the owner's Fedora, a font with Greek letters for Latin ones on a farm host.
  The mock's own reader (`reader.css`) sets Literata, and the card is a miniature of that page, so Literata is what
  the mock means to show.
- **The dashboard's hello is the flag-waving figure.** The mock draws a stick figure with a mint flag on a pole where
  the dashboard had the brand mark. It is `flag` in `brand/figure.toml`, drawn by `cargo xtask brand` into
  `brand/flag.svg`, served as `/flag.svg` (`Asset::Flag`) and shown at 110 by 138 px, 80 px wide on a phone. Only the
  mock's first frame is drawn.
- **Dashboard and docs.** Every dashboard screen was set beside the mock's at both widths. Fills, frames, tab and
  button faces, rules and type agree; the screens differ in content only (this build's data, the "all, main, previews"
  filter of the deploys screen, the sources table and radio rows of settings, which this server does not have).
  The mock's phone layout of the dashboard overflows by 34 px (its tab row does not wrap), ours wraps the tabs into two
  rows. The docs theme matches the mock's reader in nav, headings, lists, links, inline code, tables and framed code.

**What still differs from the mock:**

- **No pencil boil and no frame loops.** The boil redraws each drawing three times while pointed at, and the frame loops
  swap authored frames (the walker's three, the server's four, the flag's two); both need a script, or several drawn
  variants of every figure with a stepped animation, which is more drawing than the effect is worth. Not done.
- **The reader card's text column** wraps at 480 px where the mock's wraps at 419 px, since a 419 px column in Literata
  makes the card 30 px taller than the mock's.
- **The mock's copy is not ours** where it claims what is not true yet (the fourth tick, `drafts`, status, sign in).

**Reversal:** if the flag must wave, draw its second frame as `flag-2` and swap the two inside one SVG with a stepped
animation, as the scene's strokes are.

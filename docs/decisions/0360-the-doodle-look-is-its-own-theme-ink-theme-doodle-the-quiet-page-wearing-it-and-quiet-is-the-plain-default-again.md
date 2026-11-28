---
number: "0360"
title: "The doodle look is its own theme, `ink:theme-doodle`: the quiet page wearing it, and `quiet` is the plain default again"
status: built
date: 2026-11-28
area: theme
supersedes: []
---

## 0360 The doodle look is its own theme, `ink:theme-doodle`: the quiet page wearing it, and `quiet` is the plain default again

Built (2026-11-28). The owner looked at the result of 0180, 0181 and 0290 and said that the landing should use a
separate theme, since the quiet theme was meant as a basic theme. They were right. `ink:theme-quiet` had grown
a `look = "uses-ink"` token, a `layout = "panels"` token, five faces (about 360 KB), twenty drawn marks and a
350-line stylesheet, and a site that asked for the default theme with `look = "uses-ink"` got a different product.
0016 had said the hand-drawn theme is opt-in and named it as a second theme; 0180 built it as a token of the
first. This decision builds the second theme and amends 0016, 0120, 0141, 0171, 0180, 0181, 0290 and 0310, which
name `theme-quiet` as the theme of the docs and the landing.

- **`ink:theme-quiet` is basic again.** Plain semantic HTML, one small stylesheet (`/style.css`) and the code
  stylesheet (`/code.css`), system faces, a readable measure, light and dark from the reader's setting, no
  drawn mark, no face to download, no script. One token, `navigation` (`header` or `docs`): the sidebar, the
  outline and the previous and next links stay quiet's, since 0141 made them features of any docs site. A site
  that names no theme gets it, so `ink new` and an `ink.toml` without `[theme]` build the plain theme. The
  `look` and `layout` tokens are gone from it: `look = "uses-ink"` is now `theme.token.unknown`, naming the
  tokens quiet has.
- **`ink:theme-doodle` is the quiet page, dressed.** A new crate `crates/runtime/plugin/theme/doodle`
  (`uses-ink-theme-doodle`, with a `guest/` that exports it as the component `theme-doodle.wasm`). It owns the
  pen-drawn marks and frames, the painted patches, the buttons and their states, the stepped motion, the faces
  (Gaegu, Literata, Monaspace Radon, named in `token.toml` `[face]`), the palette (`look.doodle`, formerly
  `look.uses-ink`), the `panels` layout and the paragraphs it speaks with (the pen's note and the one action).
  It declares two tokens: `navigation` and `layout` (`page` or `panels`).
- **The share is a trait, not a copy.** `theme-quiet` exports `Dress`: a theme's tokens and what it changes of
  the page. `Quiet<H, D = Tokens>` is generic over it, and `Tokens` (quiet's one token) is the plain dress that
  changes nothing. The doodle theme is `Quiet<H, doodle::Tokens>`: its `Dress` lists the extra files and the two
  stylesheets every page links after `/style.css` and `/code.css` (`/look.css`, `/notebook.css`), the `<body>`
  class and the mark before the site's name on a panels page, the signature footer, the arrangement of
  panels and the voice of a paragraph, and nothing else. The page, the navigation, the document writer, code,
  math and the base stylesheet are quiet's, written once. The doodle stylesheet selects quiet's classes
  (`.quiet-callout`, `.quiet-pager`) and quiet's class names do not change, so the two are one design system.
  A common crate would have carried the same hooks and added a crate; a copy would have let two stylesheets
  drift, which the owner ruled out.
- **A site chooses with `[theme] use`.** Until now `use` was parsed and ignored: the pipeline, the CLI and
  the component check each built `Quiet` by name. `host-native` now holds `Selected`, the theme `use` names
  among `Plugin::ALL` (`ink:theme-quiet`, `ink:theme-doodle`), with the tokens the site wrote read by that
  theme's own declaration (a refusal names the theme). A theme this ink does not hold is `theme.plugin.unknown`
  at the place `use` is written, listing the themes it holds, never another theme in silence. The build
  pipeline, `ink build`, `ink check` and `ink build --check` all go through it, and `ink build --check` asks the
  component that matches (`ink:theme-doodle` for a site that uses it), so both of a site's builds still agree.
  `ink` carries both components (0054).
- **The sites move.** `landing/ink.toml` and `docs/ink.toml` say `use = "ink:theme-doodle"`; `look` is gone from
  both. Their built files are byte for byte what they were (the stylesheets, marks, routes and markup did not
  move): `ink build` of each gave the same deploy id before and after the split, `bb3fb338` for the landing and
  `666eba8e` for the docs, which is the check that nothing changed on the page.
- **The dashboard is not a theme.** `crates/surface/web` has its own faces, marks and stylesheet and reads
  `token.toml` through `token.css`; it shares no CSS with the quiet crate and depends on no theme, so nothing
  moved there.
- **Choosing a theme is documented.** `docs/site.md` says how (`[theme] use`) and lists both themes, what each
  is for and what each costs in bytes.

**What this costs:** `Writer` and `Source` of the quiet crate are public, since a dress writes blocks through
them, and `Quiet::new` is for the plain theme only (`Quiet::dressed` takes a dress). `host-native` gained two
dependencies and the layout rule for it says why. A third theme is a new `Dress` and a row in `Plugin`.

**Reversal:** if a theme ever needs to change more of the page than the hooks of `Dress` name, extract the page
into its own crate and make quiet and doodle two users of it; the hooks are the list of what that crate would
parametrize.

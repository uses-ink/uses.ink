---
number: "0261"
title: "A guess is worth a look when it changed what a visitor sees and the owner can pin it"
status: built
date: 2026-11-28
area: web
supersedes: []
---

## 0261 A guess is worth a look when it changed what a visitor sees and the owner can pin it

Built (2026-11-28). The what-we-understood page listed every assumed default, about forty rows, where the
doodle mock flags two. `Worth` is the typed rule for the few that matter.

- **The rule.** A decision is worth a look when all three hold: its basis is `Assumed` (nothing said the value),
  its `Impact` is one a visitor can see (`Reach`, `Address`, `Wording`, `Order`), and `config::pins_into` can
  write it (an error there means the owner cannot pin it). An empty summary, or a file that stays in, is
  not an impact.
- **Order and cap.** Ranked by impact, most serious first, then in the order the build decided them. The Site
  screen shows three, the Understood screen five. Both link `Show all N guesses`, which is `?only=check`; N is
  the number of assumed decisions and the page lists exactly that many (a test holds them equal).
- **Each item** carries the red-pen reason (what the default decides), the exact `ink.toml` text that pins the
  value it has now, and a link to replay the ladder.
- **The full list** stays on the understood page, grouped by kind, each group a `<details>` with its counts,
  open when only guesses are shown.

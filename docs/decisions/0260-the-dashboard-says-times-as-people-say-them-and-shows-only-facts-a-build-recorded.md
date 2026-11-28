---
number: "0260"
title: "The dashboard says times as people say them and shows only facts a build recorded"
status: built
date: 2026-11-28
area: web
supersedes: []
---

## 0260 The dashboard says times as people say them and shows only facts a build recorded

Built (2026-11-28). The signed-in screens now show relative times, where a deploy came from, how big it is and
what it changed, each from the place that records it. A fact nobody recorded is absent, never filled in.

- **Times.** `Ago { at, now }` says `just now`, `12 min ago`, `3 h ago`, `yesterday`, `5 days ago`, and from
  fourteen days on the date (`3 Dec`, with the year when it differs). `now` is read from the edge's clock by the
  `Browser` and passed into the view, so a test fixes it and the words are stable. The exact time is in
  `<time datetime title>`. A time ahead of now is dated, not said as ago.
- **Origin.** `Event::Started` gained `reference: Option<Revision>`, the revision a git source named, written
  by the process builder. The log reader treats a log without it as no branch. With the commit of
  `source-fetched` this gives `main at c3d4e5f`; an upload says `an upload`, and an old log says nothing.
- **Pages and changes.** The page count is the HTML entries of the deploy's manifest. `added x, edited y` is
  a route diff of that manifest against the next older deploy's, by blob hash. They are pages, not source
  files: an upload has no commit to diff. Nothing new is stored, so there is no migration.
- **Was live.** `Control::once_live` reads the distinct deploys the publication history ever moved the pointer
  to. A deploy that is not live now but was shows `was live`; one recorded while publishing was paused does not.
- **Failure.** A refused build shows the code and file of its `refused` entry, and says nothing was published.
- **Rollback.** The button reads `Put this one back live` and names the target deploy. The page says that it
  pauses new builds going live until the owner resumes.

This retires the paragraph of 0190 that said these facts were not shown.

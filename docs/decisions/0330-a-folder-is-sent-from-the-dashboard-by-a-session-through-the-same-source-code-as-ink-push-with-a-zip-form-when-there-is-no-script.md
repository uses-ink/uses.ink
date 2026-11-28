---
number: "0330"
title: "A folder is sent from the dashboard by a session, through the same source code as `ink push`, with a zip form when there is no script"
status: accepted
date: 2026-11-28
area: web
supersedes: []
---

## 0330 A folder is sent from the dashboard by a session, through the same source code as `ink push`, with a zip form when there is no script

Accepted (2026-11-28). Roadmap M5 owes "browser upload". 0077 made `ink push` two calls on
`/v1/sites/{site}/source` that only a signed request may make, and `docs/auth.md` keeps cookies and signatures apart:
the API host reads `Authorization: Ink-Sig-1` and ignores cookies. A browser holds a session cookie and no key, so it
cannot make those calls, and it must not be given a key to make them: a page that signs would need a key in script
memory, which is a deploy key anyone with the session could copy out.

- **The dashboard has its own routes, not the API's.** The dashboard host reads the session cookie and checks
  `Origin` on every request that is not a GET (`auth.origin.refused`, 0083), on the API host in a self-host (0092), and it answers three `POST` routes under a
  site: `/{handle}/upload/tree`, `/{handle}/upload/blobs` and `/{handle}/upload`. Nothing is added to the API host, and
  the signed routes are as they were. The routes are `edge_api::Posted`, which also gives the body budget of each
  (`Limits::budget`), so the server reads no more than a tree, a part, or a part and its envelope before it refuses.
- **One implementation of the upload.** `edge_api::Sources` is what `Api::probe`, `Api::parts` and `Api::bundle` did,
  taken out of `Api`: the site must take uploads (`source.not-upload`), a tree is admitted by `Limits::admit`, a blob is
  checked against its name, a missing hash is answered with the part size, and a complete tree queues a build. The
  signed API and the session routes call it, so the budgets, the names and the errors are the same, and a test holds
  them to the same bytes.
- **No step-up.** 0084 asks a passkey within five minutes to add or widen a credential. An upload adds none and widens
  none, so it asks nothing more than the session. This has a price that is written here, not hidden: a stolen session
  can now publish content to the owner's sites, where before it could only ask for a build of what was already there.
  A session already could rename, pause and delete a site; publishing is within that. The owner's remedy is the
  same, signing out everywhere.
- **The script is a file the server serves.** `/upload.js` and `/blake3.js` are modules, served with the CSP the
  dashboard already sends (`script-src 'self'`, `connect-src 'self'`), so there is no inline script and no new origin.
  The script reads the chosen folder, skips `.git`, `.jj` and `.uses`, sorts paths by their UTF-8 bytes, hashes each file
  with BLAKE3, posts the tree, sends the blobs the server lacks as ustar batches no larger than the part it announced,
  and posts the tree again, up to three rounds, as `ink push` does. `blake3.js` is the reference algorithm in 140
  lines; the Obsidian plugin (0331) bundles the same file, and the test vectors of 0331 hold it to the Rust crate.
- **No script, a zip.** The page holds a plain form that posts one multipart field, `archive`, to `/{handle}/upload`.
  The server reads the zip itself (`edge_api::archive::Zip`, over `miniz_oxide`, which was in the lock): stored or
  deflate entries only, a central directory it trusts and checks, a name through `ContentPath`, the CRC and the size of
  each file against the header, and the budgets of the tree (`Limits`) as inflate limits, so a zip bomb stops at the limit
  and not after it. It refuses encryption, unix symlinks, a second disk, a name twice and a name that is not a content
  path; it drops `.git`, `.jj` and `.uses` and folder entries; one folder shared by every file is removed, since a
  folder zipped from a file manager holds its own name. The answer is a redirect to the site's deploys, or a page
  with the error.
- **Errors are typed and say what they are.** `Sourced::Zip` and `Sourced::Form` carry the reader's error as their
  source, with `source.zip.unreadable` and `source.form.unreadable`; a limit that is passed is 413 and the rest is 400. A
  script's error is a problem document with the code, the message and the causes, which the page prints as it got it;
  the zip form's error is a dashboard page (`Failure::Sent`, `site.upload.refused`).
- **Tests.** `crates/surface/cli/tests/upload.rs` runs the real binary and raw HTTP as a browser makes it: the script's
  tree and blobs to a served site, the zip form, the page and its CSP, the session and origin refusals, a foreign site,
  and every budget. The script itself is not run in a browser by a test; that is left.
- **Left.** The hosted dashboard is mounted by the edge Worker, which is another change; the self-host dashboard
  (0092) has the routes.

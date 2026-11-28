---
number: "0301"
title: "A lost first-run link is made again by `ink serve --admin-link`, and a session does not stop it"
status: built
date: 2026-11-28
area: selfhost
supersedes: []
---

## 0301 A lost first-run link is made again by `ink serve --admin-link`, and a session does not stop it

Built (2026-11-28). The first-run link is made once and shown once. An operator who closed the terminal first had
no way in except deleting the database. `ink serve --data <folder> --admin-link` opens the data folder's
database, makes a fresh single-use link for the owner, prints it, and exits. Nothing is bound, so a server that
runs on the same folder keeps running and accepts the link.

- **An owner who has an address** gets a sign-in link for it, which works as long as any login link
  (`--login-ttl`).
- **An owner who never used the first-run link** gets a new first-run link in its place. The old one is deleted,
  so only the newest works (`--admin-ttl`).
- The link points where `--origin` (or `--addr`) says, so give the flags the server runs with. `--json` prints
  `uses.admin-link/v1` with the link, the seconds it works and its kind. The link is also shown on stderr in the
  block the start shows.
- It needs `--data`, cannot be combined with `--print-config`, and refuses a folder with no `ink.db` as
  `serve.data.unusable` with the path, since there is no owner to sign in.

**Sessions do not block it.** A refusal while a session exists would only protect a person who is already
signed in, and it would lock out the one who lost their session and their link. The person who can read the data
folder can already sign in as its owner (they hold the database), so the flag adds no right. The cost is that a
link can be made while a session exists, which is why the link is single-use, expires, and is shown once.

The start report says how: a start that made no link prints a second line, `lost it? ink serve --data <FOLDER>
--admin-link prints a fresh one`, and the block of a link made now ends with the short form.

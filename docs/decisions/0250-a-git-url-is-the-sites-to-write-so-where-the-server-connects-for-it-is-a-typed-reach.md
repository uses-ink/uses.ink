---
number: "0250"
title: "A git url is the site's to write, so where the server connects for it is a typed reach"
status: built
date: 2026-11-28
area: security
supersedes: []
---

## 0250 A git url is the site's to write, so where the server connects for it is a typed reach

Built (2026-11-28). A review of the https client (0072) found that the first request of a git remote followed its
redirects to any https host, and that a url naming a loopback or private address was connected to as readily as a
public one. The url is written by whoever owns the site, so both steered the server at its own network.

- **What is refused.** `https::Reach` has the hosts a redirect may lead to besides the host the url names
  (`--git-host`, repeat) and whether a loopback, private, link-local, carrier-space (100.64.0.0/10), broadcast,
  unique-local or v4-mapped reserved address may be connected to (`--git-private`, off). Off is the default for every
  https git read: the poll, the listing and the clone.
- **Redirects are followed by us, not by `gix`.** `gix` installs its own redirect policy after ours and it cannot
  be hooked, and a redirect to an address literal never reaches a DNS resolver. So `Https::settle` sends the first
  request of the connection (`/info/refs?service=git-upload-pack`, no credential, no body read) with redirects off,
  judges each `Location` (https, the same host or an allowed one, the same request path, the address) and gives git the
  url the chain ends at. The connection git makes then follows no redirect (`Follow::Never` inside `Https::options`).
  `--git-redirects never` skips the probe and refuses a redirect at the connection; `first` and `always` both settle
  the first request, since the later requests of a connection go to the url it ended at.
- **Names are checked twice.** `settle` resolves a name and refuses it when any address is reserved, and the
  connection's resolver (`Reach::resolver`) refuses again when it resolves, so a name that changes its answer
  between the two is caught. An address literal is judged as written.
- **A refusal is typed.** `https::Barred` says which rule (`Scheme`, `Host`, `Address`, `Tail`, `Hops`, `Lookup`),
  and `Barred::fix` is the line that says which flag allows it. `watch-git` carries it as `Unlisted::Barred`, logged
  as a `warn` with outcome `barred`.
- **Limits, kept on purpose.** The probe carries no credential, so a forge that redirects only an authenticated
  request is probed unredirected and git then fails on the redirect it may no longer follow: the fix is to give the
  url the redirect leads to. A probe that gets no answer is not a refusal; the connection git makes fails the same way
  and says why. A redirect is followed up to 8 hops here, not `gix`'s 50. The cost is one more request per poll of an
  https remote.
- **Not covered here.** The forge API client (`https::Fetch`, 0162) never follows a redirect, and its host is the claim's
  own, so it is out of this rule. The reserved ranges are the common ones, not a registry: an operator whose network
  uses a public range for private hosts allows nothing by name and must not rely on this alone.

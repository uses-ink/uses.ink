---
number: "0304"
title: "A member leaves an organization by a route, and the last owner cannot"
status: built
date: 2026-11-28
area: control
supersedes: []
---

## 0304 A member leaves an organization by a route, and the last owner cannot

Built (2026-11-28). A member could be removed by an owner (`ink org member remove`) and could not remove
themself, because removing needs the right to manage members and a reader has none.

- `DELETE /v1/orgs/{org}/membership` removes the caller from the organization. It needs no right beyond being a
  member, and answers `{org, account}` of the seat that went. A person who is not a member is `404
  org.member.unknown`. The last owner is `409 org.owner.last`: make another member an owner first. Nothing else
  can strand an organization, since every other role can leave.
- `ink org leave <ORG>` calls it and prints `uses.org-left/v1` with `--json`. Exit code 5 (conflict) is the last
  owner.
- The Account screen has a `Leave <name>` form per organization (`POST /account/leaves`). It asks for the
  session's step-up like the other changes of who is in an organization, and answers by redirect.
- A key the person approved for the organization keeps working: it belongs to the organization (decision 0095).

The control plane does the work in one place, `Control::leave`, which is the existing removal with the member as
both the one who asks and the one who goes, so the last-owner rule has one implementation.

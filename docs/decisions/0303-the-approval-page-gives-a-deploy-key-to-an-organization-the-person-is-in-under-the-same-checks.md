---
number: "0303"
title: "The approval page gives a deploy key to an organization the person is in, under the same checks"
status: built
date: 2026-11-28
area: dashboard
supersedes: []
---

## 0303 The approval page gives a deploy key to an organization the person is in, under the same checks

Built (2026-11-28). Decision 0095 let the API give a key to an organization (`{"fingerprint", "org"}` on
`POST /v1/approve/{code}`), and `ink` could not reach it from a browser: the dashboard's approval page (decision
0262) gave every key to the person. A member who asks for a deploy key for an organization's site hands the code to
an owner, and the owner opens the page.

- When the request is a deploy key and the person is in at least one organization, the page offers `Give the key
  to`: `me`, or one of their organizations. The choice posts as the field `org`; an empty choice is the person.
- The fingerprint check is the same box as for a device key. It is typed from the terminal, compared by the API,
  and a wrong one is `409` and gives nothing away. Denying is the same form as before.
- The page decides nothing. The API checks that the person is a member (`404 org.member.unknown` if not, whatever
  the form says), that the site is the organization's, and gives the key no more than the person's role holds. So
  an owner can give every right the request asked for, and a writer cannot give a right a writer lacks. The key
  belongs to the organization and outlives the person who approved it.
- A device key has no choice, since it is a person's machine. An `org` that is not an account id is `400`.

`Verdict::Give(fingerprint, org)` is a separate variant from `Verdict::Allow(fingerprint)`, so a page that does not
offer the choice cannot send one by accident, and a test that matches the verdicts sees the new one.

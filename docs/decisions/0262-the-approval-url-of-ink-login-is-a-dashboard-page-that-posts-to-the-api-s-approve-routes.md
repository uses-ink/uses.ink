---
number: "0262"
title: "The approval URL of `ink login` is a dashboard page that posts to the API's approve routes"
status: built
date: 2026-11-28
area: web
supersedes: []
---

## 0262 The approval URL of `ink login` is a dashboard page that posts to the API's approve routes

Built (2026-11-28). `ink login` printed `/v1/approve/<code>`, which answers JSON. It now prints `/approve/<code>`,
a page for a signed-in person.

- **GET** shows the device label, when it asked, its reach (kind, site, rights, lifetime) and the fingerprint.
  **POST** `/approve/<code>` carries the typed fingerprint the person read off their terminal; **POST**
  `/approve/<code>/deny` denies. Both are plain forms with the Origin check of every dashboard post.
- **No new logic.** The `Browser` calls the API's own routes with the browser's session, so the step-up window,
  the fingerprint comparison, the gate on codes that name nothing and the 409 on a wrong fingerprint are the API's.
- **Answers are pages.** A decision is answered with a result page, never a redirect: a spent code is
  `NotFound`, and every miss on a code counts toward the closure of the endpoint.
- **The word.** `approve` is a reserved handle (26 names), since the page lives at the top level.
- **The 404 rail.** A site that does not exist or is not the person's shows no site tabs, only their own.

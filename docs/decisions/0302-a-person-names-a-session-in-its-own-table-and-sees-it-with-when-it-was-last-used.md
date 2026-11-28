---
number: "0302"
title: "A person names a session in its own table and sees it with when it was last used"
status: built
date: 2026-11-28
area: auth
supersedes: []
---

## 0302 A person names a session in its own table and sees it with when it was last used

Built (2026-11-28). The Account screen listed sessions as "Began, last used" with a button to end the others, so
two laptops looked alike. A person can now name a session, such as `work laptop`.

- `PUT /v1/sessions/{id}` with `{"label": "work laptop"}` names one of the caller's live sessions, and
  `{"label": null}` takes the name away. The name is one printable line of at most 64 characters; anything else is
  `400 auth.session.label`. An id that is another person's, ended or never made is `404 auth.session.missing`, the
  same answer as a revoke. `GET /v1/sessions` carries `label` and the `seen` time of each session.
- The names are in `session_label(session_id, label)`, migration 330. It has no foreign key to `session`: the
  sweep that deletes ended sessions deletes their names first, in the same batch. The migration builder has no
  ALTER, which is the other reason for a table (decision 0263 did the same).
- The dashboard shows the name above "Began ..., last used ...", with a one-field form that posts to
  `/account/labels/<id>`. An empty name takes it away. The form is an ordinary post with the origin check of the
  other forms, and the name is escaped.
- Each session is already ended by its own form (decision 0082); naming does not change that.

The name is the person's note, never a fact about the device: the server records no user agent and no address, so
the name is the only way a list says which device is which.

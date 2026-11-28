---
number: "0271"
title: "A signed-in person approves a device key on the Worker, and the gate of codes is set by variables"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

# A signed-in person approves a device key on the Worker, and the gate of codes is set by variables

## Decision

`/v1/enrol` and `/v1/approve/<code>` answer on the Worker over D1, through the same `Enrol` and `Door` the self-host runs. A person signed in by 0270 looks at a code (`GET`), approves it with the fingerprint the machine printed (`POST`, a wrong fingerprint is 409), or declines it (`DELETE`). The operator's keys from `OPERATORS` and a device key are two accounts: the operator's key signs, it has no session and cannot approve (401), and the key a person approves belongs to that person's own account.

The dashboard page `/approve/<code>` is not here: it is the dashboard's (decision 0274). The Worker answers the JSON API only.

`Keying` reads the settings of keys from variables, each over the self-host default: `KEY_DEVICE`, `KEY_DEPLOY`, `KEY_CEILING`, `ENROL_TTL`, `ENROL_GUESSES`, `ENROL_WAITING`, `ENROL_CLOSED`, `ENROL_LIMIT` and `ABUSE_LIMIT`.

## Test

The workerd end-to-end test runs the real `ink login` as a child process, reads its fingerprint and code lines, and has a signed-in browser approve it. It then lists keys, adds a deploy key for one site (the key file is written with no group or world bits), shows that a deploy key signs but cannot make a key, revokes it and sees its next call refused, closes the gate with three wrong codes (429 `auth.enrolment.limited`) and sees it open again, and logs out.

Enrolment of a device key took 5104 ms in the run, almost all of it the CLI's one-second poll.

## Not done

- The gate's counters of wrong codes are D1 rows, but the per-source rate of asks (`ENROL_LIMIT`) is in memory of one isolate, as in 0270.

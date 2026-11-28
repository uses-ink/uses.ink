---
number: "0263"
title: "A member of an organization has a label the owner typed, kept in its own table"
status: built
date: 2026-11-28
area: control
supersedes: []
---

## 0263 A member of an organization has a label the owner typed, kept in its own table

Built (2026-11-28). The members list showed account ids only. `ink org member add --label` and the dashboard
form take an optional `Label` (1 to 64 characters, no control characters), stored in `member_label(org_id,
account_id, label)` by migration 312 (the migration builder has no ALTER). The label is deleted with the member.
The dashboard shows what the owner typed and the id, never an address looked up: showing an address would tell
anyone who can add a member whether an address has an account.

---
number: "0275"
title: "Custom domains are proved on the Worker by a TXT record read over DNS-over-HTTPS"
status: built
date: 2026-11-28
area: hosting
supersedes: []
---

# Custom domains are proved on the Worker by a TXT record read over DNS-over-HTTPS

## Decision

A Worker has no sockets, so the `Resolver` port of the DNS authority (0093) is filled by a lookup over HTTPS. The new crate `uses-ink-authority-dns-doh` holds `Doh<A: Asker>`: one `GET` of `<server>?name=_uses-ink.<name>&type=TXT` with `Accept: application/dns-json`, the JSON form that Cloudflare and Google serve. `Asker` is the port that does the `GET`. The Worker fills it with `fetch` (`Fetched`), and tests fill it with `Fake`, a table of JSON answers that also keeps what it was asked.

Every way a lookup fails is typed with its cause: `Undone::Asked` (the call), `Undone::Unread` (the body is no reply) and `Undone::Refused { rcode }` (the server answered SERVFAIL or REFUSED). A name with no TXT record and a name that does not exist (NXDOMAIN) are both an empty list, as the port says, so the proof reports "publish the TXT record" and not a fault. The character strings of one record are joined, so a long token split in pieces reads as one.

`RESOLVER_URL` names the server and is Cloudflare's `https://cloudflare-dns.com/dns-query` when it is not set. `Hosting::wire` takes the resolver and `Wired` is generic over it, so the API on a Worker proves domains and a native test can pass `Offline`.

The serve path already looks a custom host up in the control plane's rows, so a proved name serves the site with no new code on that side.

## Test

The Rust tests of the crate run the resolver over `Fake` for a record, joined pieces, an escaped quote, a name with no record, NXDOMAIN, a failing server, a body that is not JSON and the exact question. The workerd end-to-end test runs `ink domain add`, `prove` and `remove` against a DNS-over-HTTPS server of its own: a claim serves nothing, an early proof and a record of another token are refused, the right record proves the name, the questions all carry the JSON `Accept`, the name serves the site, and a removed name serves nothing.

## Not done

- A single server: there is no fallback to a second one, and a lookup is not cached. The proof is asked for by a person, so the rate is theirs.
- The answer is not checked for DNSSEC (the `AD` flag is read by no one). The proof record is a token only the site's owner is given, as it was on the self-host's resolver.

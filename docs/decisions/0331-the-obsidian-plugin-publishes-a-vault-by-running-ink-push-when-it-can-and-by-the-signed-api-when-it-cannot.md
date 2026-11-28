---
number: "0331"
title: "The Obsidian plugin publishes a vault by running `ink push` when it can and by the signed API when it cannot"
status: accepted
date: 2026-11-28
area: plugins
supersedes: []
---

## 0331 The Obsidian plugin publishes a vault by running `ink push` when it can and by the signed API when it cannot

Accepted (2026-11-28). Roadmap M5 owes the Obsidian plugin (Q18, answered: both at launch, the plugin is the everyday
loop). It lives in `plugins/obsidian` and is TypeScript, as Obsidian requires; the plugin crates of `crates/` are WASM
guests of the engine and are another thing (0035).

- **One command, "Publish to uses.ink".** It says in a notice what step it is on, and ends with the build or the
  error. Errors are values with a code, a fix and the cause beneath (`PluginError.describe`): the server's problem
  code and message come through as they are, with advice for 401 and 403 (the key) and 413 (the limit).
- **Two ways, one protocol.** `cli` runs `ink push --json --wait 120` in the vault's folder, with no shell, and reads
  its document and its exit codes as 0077 gives them (1 to 5, each its own error). It uses the link file `ink init`
  wrote and the key `ink login` keeps, so a person who already publishes this vault from a terminal sets nothing. `api`
  makes the push itself: the tree, the blobs the server lacks in tar batches of at most the part it announces, the tree
  again, up to three rounds, every request signed `Ink-Sig-1` with a deploy key. `auto`, the default, runs `ink` for a
  vault that has a link file and a folder on disk, and uploads itself otherwise, and only when `ink` is not installed
  (`plugin.cli.missing`): any other failure of `ink` is shown, not retried the other way.
- **The key is a deploy key.** Settings hold the server address, the site's id, the key's text and the program; an empty
  address or site is read from `.uses/site`. Obsidian saves settings in `.obsidian/plugins/uses-ink/data.json`, inside
  the vault, so the plugin never sends `.obsidian/plugins` (a test holds this), and the README tells the person to make
  a key for this site only (`ink key add --site <id> --right deploy`), which reaches no other site, and to revoke it
  (`ink key revoke`) if the vault is shared.
  `.obsidian/` otherwise is sent, because the build reads `app.json` (0077).
- **The signature is pinned to the server's.** `Ink-Sig-1` (`docs/auth.md`) is Ed25519 over eight labelled lines, with a
  BLAKE3 digest of the body and a key id derived from the public key; node's `crypto` does the first and
  `crates/surface/web/src/blake3.js`, the file the dashboard's upload page uses (0330), the rest, key derivation
  included. `crates/surface/cli/tests/vectors.rs` makes `plugins/obsidian/test/vectors.json` with the Rust `sig` crate
  (BLAKE3 at every length that crosses a block, chunk or subtree, key ids, and three whole headers) and fails when
  the file is stale; `test/vectors.test.ts` makes the TypeScript produce every byte. The plugin sends through Obsidian's
  `requestUrl`, because the API sends no CORS headers; the push is tested against an in-memory server through the
  same transport interface.
- **Layout.** Only `src/main.ts` and `src/panel.ts` import `obsidian`; everything with logic does not, so `node --test`
  runs it (node 26 runs `.ts` without a build). `src/shim.d.ts` declares the part of Obsidian's API used, so the plugin
  type-checks with no package for it. The bundle is esbuild's, `main.js` beside `manifest.json`.
- **Release is documented, not run.** `docs/release.md` says how a release is made: a GitHub release tagged with the
  manifest's version (no `v`) that holds `main.js` and `manifest.json`, which is what Obsidian's community list reads.
  No workflow file is added. Left: the submission to the community list **(owner)**, a phone (the API way
  needs the vault's files through the adapter, which it has; it has not been run on one), and a settings screen for
  creating a key.

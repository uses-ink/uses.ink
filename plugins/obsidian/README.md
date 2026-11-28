# uses.ink for Obsidian

One command, **Publish to uses.ink**, sends the vault to a site on uses.ink (or a self-hosted server) and queues a build.
It does what `ink push` does (decision 0077): it sends a tree of file hashes, then only the files the server lacks.

## Set up

1. Make a site that takes uploads, and link the vault to it, from the vault's folder:

   ```sh
   ink init --handle garden
   ```

   This writes `.uses/site`, which names the server and the site. The plugin reads it, so the settings below can stay empty.

2. Choose how to publish, in **Settings, uses.ink**:

   | Mode | What it does |
   | --- | --- |
   | `auto` (default) | Runs `ink push` when the vault is linked and `ink` is installed, and uploads from the plugin otherwise. |
   | `cli` | Always runs `ink push --json --wait 120` in the vault's folder. It uses the key `ink login` keeps. |
   | `api` | The plugin uploads by itself, signing with a deploy key. This is the only mode that works on a phone. |

3. For `api` mode, make a deploy key for this one site and paste its text into **Deploy key**:

   ```sh
   ink key add --site <site id> --right deploy --label obsidian --out obsidian.key
   ```

   `ink init --json` prints the site id. A person approves the key in the dashboard.

## The key is stored in the vault

Obsidian saves a plugin's settings in `.obsidian/plugins/uses-ink/data.json`, inside the vault. Anything that copies the
vault (a sync service, a backup, a git repository) copies the key. The plugin never publishes `.obsidian/plugins`, but
nothing else stops a copy. So:

- make a deploy key for this site only, with the `deploy` right and no other;
- keep `.obsidian/plugins/` out of a git repository and out of a shared sync;
- revoke the key with `ink key revoke <fingerprint>` if the vault is shared or lost.

With `cli` mode no key is stored in the vault at all.

## What is sent

Every file of the vault except the folders `.git`, `.jj` and `.uses`, and `.obsidian/plugins`. The rest of `.obsidian/`
is sent, because the build reads `app.json`. The server refuses a vault over its limits and says which limit.

## Errors

A failure shows in a notice with a code, what happened, and what to do, and below it each cause. The codes that start
with `plugin.` are the plugin's; the server's (`source.files.over`, `auth.signature.invalid`) come through unchanged.
In `cli` mode the exit code of `ink push` is mapped as in decision 0077: 1 build refused, 2 no link, 3 key refused,
4 network or failed build, 5 deploy recorded but publishing paused.

## Build and test

Needs node 26 and npm.

```sh
cd plugins/obsidian
npm ci
npm run check   # tsc --noEmit
npm run build   # esbuild: writes main.js
npm test        # node --test, against an in-memory server
```

`cargo xtask check plugin` runs the same (decision 0332). `test/vectors.json` is written by
`crates/surface/cli/tests/vectors.rs` from the Rust signing code, and the tests hold the TypeScript to it byte for byte.
After changing the signing code, run `WRITE_VECTORS=1 cargo test -p uses-ink-cli --test vectors`.

To try it in a vault, build, then copy `main.js` and `manifest.json` to `<vault>/.obsidian/plugins/uses-ink/`.

## Release

The steps are in `docs/release.md`, under "The Obsidian plugin".

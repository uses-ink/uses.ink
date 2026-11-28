---
number: "0332"
title: "The Obsidian plugin has a gate stage that installs from its lockfile, checks types, bundles and runs its tests"
status: accepted
date: 2026-11-28
area: farm
supersedes: []
---

## 0332 The Obsidian plugin has a gate stage that installs from its lockfile, checks types, bundles and runs its tests

Accepted (2026-11-28). Nothing gated TypeScript before; the one node use is the `worker` stage (0096). The plugin
(0331) is TypeScript, so it gets a stage of the same kind and the same limits.

- **Stage `plugin`.** `cargo xtask check plugin` runs, in `plugins/obsidian`, `npm ci`, then the package's scripts
  `check` (`tsc --noEmit`), `build` (esbuild) and `test` (`node --test`), with the node and npm the `worker` stage
  finds. The whole gate runs it last. The commands are one `Plugin` step; its failure is `Error::Plugin` with the
  fault beneath.
- **Pinned.** `package.json` lists exact versions only, and `package-lock.json` is committed; the stage refuses to run
  without one, as the worker stage does, so a registry cannot change a gate with no change here.
- **Where it runs.** The farm job `plugin` is `golden` and needs node 26, which only the `x86_64` build hosts have; a host
  without it is left out with `--host`, as for `worker`. CI does not run it: its matrix runs the stages that need no
  node, and a node setup step has to be pinned to a commit like every action (`docs/release.md`). Left: that step.

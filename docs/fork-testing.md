# Testing the webxdc fork

This fork (`experintellia/gridcraft`, branch `webxdc`) carries its own fixes on top of upstream
`storytold/gridcraft`. Each of them must survive every rebase onto upstream, so each is pinned by an
automated test, and CI runs those tests on every pull request, on every push to `webxdc` and weekly
against upstream's latest `main`.

## What runs where

| Check | What it proves | Where it runs |
|---|---|---|
| **Quality gate** (`cargo xtask ci`) | upstream's full gate: fmt, clippy, every test, layers, assets, wasm | `.github/workflows/ci.yml`: every PR and push to `webxdc` |
| **Fork regressions** (`packaging/webxdc/fork-tests.sh`) | every test listed in `packaging/webxdc/fork-tests.txt` still exists and passes; a test lost or renamed in a rebase fails the run | `.github/workflows/fork-regressions.yml`: every PR, every push to `webxdc`, Mondays |
| **Upstream canary** | the fork merges cleanly into upstream's current `main` and its regression tests pass there; otherwise the run summary lists the conflicting files | `fork-regressions.yml`, job `upstream-canary`: Mondays and by hand (never pushes anything) |
| **Package check** (`packaging/webxdc/check-xdc.sh`) | the built `.xdc` has what a messenger needs and what the fork's packaging fixes promise: `index.html`, `manifest.toml` pointing at the fork, the icon, the messenger's `webxdc.js` not shipped, no service worker, the wasm gzipped and stored, `touch-action: manipulation`, the keyboard-resizing viewport, nothing loaded from the network, licences | `webxdc-preview.yml` (every PR, before the preview `.xdc` is offered) and `release-webxdc.yml` (before publishing) |

Run them locally:

```sh
packaging/webxdc/fork-tests.sh               # build, check every listed test exists, run them
packaging/webxdc/fork-tests.sh --list-only   # only check that every listed test still exists
packaging/webxdc/package.sh && . packaging/env.sh && \
  packaging/webxdc/check-xdc.sh "$DIST/gridcraft-$VERSION.xdc" gridcraft
```

## The ledger

- `docs/fork-patches.md` lists every fork-only commit with the fix it makes and the test that
  pins it (or why it is a packaging check or manual only).
- `packaging/webxdc/fork-tests.txt` is the machine-readable list `fork-tests.sh` runs: one line
  per test, `cargo <package> <exact test name as cargo test -- --list prints it>` or
  `node <path to a node:test file>`, `#` comments naming the commit and fix.

**Every fork-only fix lands with its test and its line in both files, in the same pull request.**

## Rebasing onto upstream

1. Make sure every fork-only fix has a test listed in `fork-tests.txt`
   (`packaging/webxdc/fork-tests.sh` green on `webxdc`).
2. Rebase (or merge upstream `main`) on a branch, resolve conflicts, then run the full suite
   (`cargo xtask ci`) and `packaging/webxdc/fork-tests.sh`. A test that vanished in a conflict
   shows up as `MISSING`: restore it, never delete the line.
3. Open the pull request against `webxdc` (link the rebase issue, e.g. #26). CI runs the gate, the fork regressions and builds
   the preview `.xdc`, checked by `check-xdc.sh`.
4. Before merging, send the preview `.xdc` to the maintainer with concrete manual test
   instructions: what changed upstream that matters on the web, what to check, and which fork
   fixes to verify by hand (the touch and on-screen keyboard behaviour in `docs/fork-patches.md`
   that only a real phone shows). Merge only after the maintainer has tested and approved.

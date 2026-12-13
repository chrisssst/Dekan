---
title: "Update Dekan 2.4 to 2.5 with Bullet 1.20 and repair native party acceptance"
labels: [enhancement, fix]
branch: codex/dekan-2-5
status: open
---

## What and why

Integrate the supplied Bullet 1.20 source and native payloads as Dekan 2.5. Use Dekan artwork in every launcher icon group. Fix the race where closing the native party invite undid acceptance, and remember current-room acceptance across reconnects. Display Explore thumbnails with a safe artwork fallback and keep search within the panel. Ship complete MIT notices in the consolidated notice file and remove legacy separate license paths on upgrade. Preserve themes, Turkish/English, party encryption/relay and Discord/release identities.

## How it was verified

- [x] Final cargo xtask check --local after the 1.20 native refresh, including three party regressions, package cleanup and native payload integrity coverage.
- [x] Native DOM fixture and Turkish/English headless Edge rendering with two live RuneForge previews.
- [x] Launcher icon resources match Dekan artwork; original executable/data sections and relocation payload preserved.
- [x] UI labels use the existing dictionaries; release documentation and native provenance updated.
- [ ] Real League client/match and end-to-end installed upgrade have not been exercised.

## Evidence

See docs/releases/2.5-verification.md, docs/releases/2.5-preservation.json, vendor/native/manifest.json and ADR-035. Final GitHub checks and published artifact verification are separate release evidence.

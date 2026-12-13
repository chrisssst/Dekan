---
title: "Format the consolidated release notice list"
labels: [fix]
branch: codex/dekan-2-4
status: open
---

## What and why

After removing the separate licenses directory, rustfmt requires the shorter
notice filename list on one line. The push and PR quality jobs both stopped
at this formatting difference. Apply the formatter without changing behavior.

## How it was verified

Run cargo fmt --all and cargo fmt --all --check before uploading the fix.
The existing package tests passed after the notice consolidation.

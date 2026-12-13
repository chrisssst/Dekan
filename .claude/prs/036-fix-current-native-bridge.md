---
title: "Refresh the native bridge and Dekan client panel"
labels: [fix]
branch: codex/dekan-2-4
status: open
---

## What and why

Replace the earlier bridge and launcher with the exact updated files supplied by
the maintainer on 2026-12-13. Update all release hash pins and installer checks.
Match the supplied native-panel layout using Dekan artwork and Turkish/English
labels, retaining the existing Discord destination and party implementation.
Keep the panel connected outside champion selection and route its mod-category
and Explore controls through the application's typed dispatcher.

## How it was verified

See docs/releases/2.4-verification.md for current local verification and limits.
No GitHub push or publication is part of this refresh.

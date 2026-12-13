---
title: "Use Dekan branding throughout the repository homepage"
labels: [documentation]
branch: codex/readme-dekan-naming
status: open
---

## What and why

Remove the remaining upstream product name from the README release introduction. Keep the centered layout, badges, screenshots, destinations and sections intact.

## How it was verified

Check the complete README case-insensitively for the removed name and inspect the one-line Markdown change. Git diff whitespace checks pass. Application tests are unnecessary for this wording-only change.

## Evidence

README.md retains its existing structure and links; only the release introduction changes.

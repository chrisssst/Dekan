---
title: "Restore the Dekan repository homepage layout"
labels: [documentation]
branch: codex/restore-readme-layout
status: open
---

## What and why

Restore the centered artwork/title, status badges, download/community links, paired screenshots and Overview, Installation, Features, FAQ, Build and License sections from the original Dekan README and supplied Bullet layout. Retain Dekan branding, repository URLs, Discord destination, Windows platform, Turkish/English and themes. Update version and elevation information for 2.5. Replace release-maintainer instructions on the homepage with application information and links to existing technical documentation.

## How it was verified

Local image/document targets, the Build Guide anchor and section order passed inspection. GitHub's Markdown API rendered the README successfully; headless Edge decoded every image, including badges and the paired screenshots, and confirmed no horizontal overflow. Git diff whitespace checks passed. No application code or packaging changes; Rust tests were not rerun for this documentation correction.

## Evidence

Compare README.md with the pre-integration Dekan homepage and the supplied Bullet 1.20 README. The published homepage must retain the existing Dekan artwork and destinations.

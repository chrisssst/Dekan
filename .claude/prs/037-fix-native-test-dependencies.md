---
title: "Update native client test dependencies after CI review"
labels: [security, fix]
branch: codex/dekan-2-4
status: open
---

## What and why

GitHub dependency review identified three moderate css-what advisories in the
older linkedom test dependency graph. Upgrade the existing test-only dependency
to linkedom 0.18.15, resolving css-what to a patched version without bypassing
dependency review. No production dependency or application behavior changes.

The integration PR targets dev, as required by the repository's source-branch
check; dev was created at the unchanged main revision.

## How it was verified

The native client DOM regression fixture passes after the upgrade. pnpm audit
reports no known vulnerabilities. The lockfile records the resolved graph.

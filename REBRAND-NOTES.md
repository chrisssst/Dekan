# Dekan 2.5 integration

The supplied Bullet 1.20 source is integrated into Dekan 2.4. Its UI layout,
mod explorer, archive handling, language preference store and recovery code are retained.
Dekan 2.3 supplies the product artwork, Classic/Crimson/Obsidian themes, encrypted
party implementation and relay worker, Discord Rich Presence, GitHub OAuth identity,
release verification key, release/promote/star notification workflows, and native client UI.
The only selectable UI and installer languages are Turkish and English.

The native bridge and launcher come from the supplied Bullet 1.20 installer. The bridge is unchanged; the launcher icon resources use the existing Dekan artwork, with executable code/data and relocation payload bytes preserved. Both outputs have matching release hash pins and recorded input provenance.
Its required compatibility filenames remain internal; they are not product branding.
The public Bullet source does not include the private LTF implementation; the supplied
Dekan bridge implementation is integrated instead. Automated checks do not establish real game and client compatibility; see docs/releases/2.5-verification.md for the verification limits.

The main license identifies Dekan; the original upstream copyright and license remain
in THIRD-PARTY-NOTICES.md and are included in both portable and installer packages.

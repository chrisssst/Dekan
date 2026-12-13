# Dekan 2.4 integration

The supplied Bullet 1.19 source is the application baseline. Its new UI layout,
mod explorer, archive handling, language preference store and recovery code are retained.
Dekan 2.3 supplies the product artwork, Classic/Crimson/Obsidian themes, encrypted
party implementation and relay worker, Discord Rich Presence, GitHub OAuth identity,
release verification key, release/promote/star notification workflows, and native client UI.
The only selectable UI and installer languages are Turkish and English.

The maintainer supplied an updated native bridge and launcher on 2026-12-13; those exact bytes replace the Dekan 2.3 bundle, with matching release hash pins.
Its required compatibility filenames remain internal; they are not product branding.
The public Bullet source does not include the private LTF implementation; the supplied
Dekan bridge implementation is integrated instead. Real game and client compatibility
must be verified against an installed League client before promotion.

The main license identifies Dekan; the original upstream copyright and license remain
in THIRD-PARTY-NOTICES.md and are included in both portable and installer packages.

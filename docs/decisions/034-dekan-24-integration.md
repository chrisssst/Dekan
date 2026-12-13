# ADR-034: Dekan 2.4 integration

Use the supplied Bullet 1.19 source as the baseline, with Dekan 2.3 branding,
themes, party service, Discord presence and release identity. The existing
discord-rich-presence dependency is retained because Rich Presence must remain
compatible with the existing Discord application and image asset identifiers.
The bridge and launcher were updated to the exact files supplied on 2026-12-13,
with matching hash pins, installer verification and internal compatibility aliases.
No private bridge source is assumed to exist in the archive. The native client
panel keeps the 1.19-style category sidebar and navigation with Dekan artwork,
version, destinations and Turkish/English labels. Its mod and Explore controls
use the application's existing typed command dispatcher.

The newer UI's persistent user-selected language overrides the installer language;
only Turkish and English are exposed. The new upstream elevation manifest and
provider selection are retained to match its Windows behavior. Older asInvoker
and provider-order descriptions in CLAUDE.md refer to Dekan 2.3.

Local tooling uses linkedom only for isolated native-client DOM tests. It is not
a runtime dependency or shipped executable component.

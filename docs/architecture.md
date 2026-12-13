# Architecture

The `dekan-app` binary composes the LCU observer, state watch channels, selection
session, provider pipeline, party manager, desktop UI and update verification.
`dekan-platform` owns Windows integration, Slint views, preferences and i18n.
`dekan-core` owns domain models and named state transitions. WAD and custom-mod
handling remain in `dekan-wad`, `dekan-classic` and `dekan-inject`.

The window layout and provider selection follow the supplied 1.19 baseline.
The original Dekan theme palette is layered onto those views without replacing
the new controls or actions. Theme modes retain their original numeric IDs and
`theme.json` format. The new language store exposes Turkish and English only;
a saved selection takes precedence over the installer language.

Native client UI is the Dekan 2.3 integration under
`dekan-app/src/selection/native_client`. It uses the supplied verified helper;
the original helper's required internal compatibility filenames are preserved.
Its skin and mod commands are converted to the newer typed UI commands.

The `dekan-party` crate, relay worker and app party manager retain the 2.3 room,
encryption, anti-spoof and reconnect behavior. Old announcements contain no
display-name field, so the newer `PartyPeer` model initializes that optional
presentation value to an empty string. This preserves the existing wire format.
After a successful TLS handshake, the default relay address is retained in memory
for five minutes to tolerate changing DNS answers. The original hostname, room
path and certificate verification are used for every connection. Custom relay
origins, private addresses and non-TLS ports are excluded from that cache.

Discord Rich Presence retains the previous application ID, artwork key and
destinations. Updates retain the previous verification key and GitHub identity.

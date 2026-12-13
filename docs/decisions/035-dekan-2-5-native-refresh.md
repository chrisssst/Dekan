# ADR-035: Dekan 2.5 native refresh and party acceptance

Status: accepted

Dekan 2.5 imports the two source changes in the supplied Bullet 1.20 archive: expanded installed-client data discovery and lockfile discovery. Existing Dekan behavior remains the integration baseline.

The 1.20 installer contains updated native binaries even though its source archive contains no native implementation. Extract the two PE files without running the installer. Keep the bridge bytes intact and replace every launcher icon group with assets/dekan.ico. Preserve executable section addresses and bytes, data sections and relocation payload; update the moved relocation directory and PE checksum. Pin the resulting files and record original hashes in vendor/native/manifest.json and the release preservation manifest. Internal filename aliases remain required by the opaque launcher.

The party manager owns invitation dismissal. A native join sets sharing on the current room; closing that invitation cannot subsequently become a decline for that room. Remember acceptance before dismissal so reconnects do not prompt again. Explicit declines and stale-room replies retain their existing behavior. Regression tests exercise these transitions without spawning a native dialog or using a public relay.

Portable and installed packages retain complete Dekan and upstream MIT notices in THIRD-PARTY-NOTICES.md. The installer removes legacy LICENSE.txt, LICENSE and licenses paths only inside its application directory; source LICENSE and installer license acceptance remain.

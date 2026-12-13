# Application flows

The LCU observer publishes client phase and selection data through the core
state channel. The selection session builds catalogs, handles typed UI commands
and publishes a validated overlay target. The provider pipeline and recovery
logic follow the supplied 1.19 implementation.

The in-client integration observes its enable preference and client phase.
When it cannot initialize, the Slint selection window remains available.
Disabling it is observed by the selection session, which cleans up its client
script and helper registration. Process shutdown drains that session as well.

Party room creation, joining, leaving and lobby following use the retained
Dekan 2.3 manager and relay. The package seeds `party.json` only when it does
not already exist. Custom relay settings and existing user content survive setup.
No fallback to a different public party service is introduced.

The release workflow builds a prerelease. The existing promotion workflow is a
separate maintainer step after a real client and match check. Webhook operations
and their repository-secret references are unchanged from Dekan 2.3.

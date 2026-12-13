# Security boundaries

The supplied native bridge is unchanged and hash-pinned. Packaging fails on a
different native component. Compatibility aliases exist because the supplied
compiled helper requires those basenames; they are not independent executables.

The party service retains the existing encrypted-room protocol and real-roster
anti-spoof checks. This integration does not introduce another default relay.
Discord presence, GitHub OAuth identity and the release verification key retain
their Dekan 2.3 configuration. Repository webhook secrets remain in GitHub settings.

The original upstream MIT notice is retained in `THIRD-PARTY-NOTICES.md` and
included with the Dekan license in installer and portable distributions.

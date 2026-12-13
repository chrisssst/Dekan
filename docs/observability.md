# Observability

Use `DEKAN_LOG=debug` for detailed application logs. Application paths are
resolved through `dekan-platform::paths`; Windows user data remains under Dekan.
Do not attach private tokens, local client credentials or complete personal paths
to a public issue. The existing diagnostic exporter applies its redaction rules.

Build logs establish compilation and automated-test results. They do not establish
that an installed League client or a live party room works. Record the client/game
version, chosen provider, selection, phase transitions and outcome for a match check.

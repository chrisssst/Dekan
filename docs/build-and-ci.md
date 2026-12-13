# Build and CI

Use Windows x64 with stable Rust, rustfmt, clippy, Microsoft C++ Build Tools,
a Windows SDK and Inno Setup 6. A Developer PowerShell supplies the linker and SDK.

```powershell
cargo xtask check
cargo deny check
node tests/release-contract.cjs
cargo xtask package
cargo xtask installer --prebuilt
```

For machines with limited disk space, the equivalent local build may use
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` and `CARGO_INCREMENTAL=0`.
These affect build artifacts, not application behavior.

For restricted or unreliable network environments, `cargo xtask check --local`
excludes only the external live relay probe and explicitly reports that exclusion.
The default `cargo xtask check` used by GitHub and releases still includes that
probe. Run it separately with `cargo test -p dekan-party --lib live_relay`.

Run native-client DOM checks from `tests/native-client`:

```powershell
npm exec --yes --package=pnpm@11.25.0 -- pnpm install --frozen-lockfile --ignore-scripts
node ui.mjs
```

The supplied native bundle lives in `vendor/native`; packaging verifies its hashes
and includes required compatibility aliases. No private bridge repository is fetched.
The portable directory includes all license notices and SHA-256 sums.
The installer output is `dist/installer/Dekan-Setup-2.4-x64.exe`.

CI includes Rust checks, the preservation contract, client DOM checks, license
checks, relay checks and workflow linting. Existing release, promotion and star
notification workflows retain the previous repository variables and secrets.
No commit, push, workflow dispatch or release upload is performed by local packaging.

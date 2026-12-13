<p align="center"><img src="assets/dekan.png" width="96" alt="Dekan"></p>

# Dekan 2.5

Dekan is a Windows x64 League of Legends skin selector and custom mod manager.
Version 2.4 integrates the maintainer-supplied Bullet 1.20 source while keeping
Dekan branding, Turkish and English, the three Dekan themes, Dekan party service
and the existing Discord Rich Presence integration.

[Releases](https://github.com/chrisssst/Dekan/releases) ·
[Discord](https://discord.gg/dekan) ·
[Issues](https://github.com/chrisssst/Dekan/issues)

## Interface

The window layout follows the 1.19 baseline. App, client integration, mod pages,
tray, executable metadata and setup use Dekan artwork and names.
Choose Turkish or English from the language picker. Select Classic, Crimson or
Obsidian in Options. Language and theme preferences persist between launches.
Existing Dekan party settings and user content are preserved by setup.

## Build

Install stable Rust with rustfmt/clippy, Visual Studio C++ Build Tools with a
Windows SDK, and Inno Setup 6. From a Developer PowerShell:

```powershell
cargo xtask check
cargo deny check
cargo xtask package
cargo xtask installer --prebuilt
```

The installer is produced at `dist/installer/Dekan-Setup-2.5-x64.exe`.
Set `ISCC` to the compiler path when Inno Setup is installed elsewhere.
The native bridge is supplied under `vendor/native` and verified by SHA-256
during packaging. No private repository is needed for that bundle.

## GitHub release

Upload this source tree to `chrisssst/Dekan`; do not upload `target`, local tools,
or credentials. The existing release workflow stamps the next version with a
2.4 floor, runs the quality gate, builds setup and publishes a prerelease.
Existing repository secrets and variables, including `RELEASE_SIGNING_KEY`,
`DEKAN_GITHUB_CLIENT_ID` and webhook secrets, stay in GitHub settings.
The promote and star-notification workflows are preserved from Dekan 2.3.
Promote only after a real-client and match check; compilation alone does not
establish compatibility with the installed game.

## License

Dekan is distributed under the [MIT License](LICENSE). Upstream Bullet attribution
is preserved in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md), with component
terms in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Made with [Slint](https://slint.dev).

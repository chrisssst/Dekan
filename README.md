<p align="center">
  <img src="assets/dekan.png" width="96" alt="Dekan">
</p>

<h1 align="center">Dekan</h1>

<p align="center">
  Open-source League of Legends skin changer and custom mod manager (<code>.fantome</code> / <code>.modpkg</code>) for Windows, written in Rust.
</p>

<p align="center">
  <a href="https://github.com/chrisssst/Dekan/actions/workflows/ci.yml"><img src="https://github.com/chrisssst/Dekan/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/chrisssst/Dekan/releases/latest"><img src="https://img.shields.io/github/v/release/chrisssst/Dekan?sort=semver" alt="Release"></a>
  <a href="https://github.com/chrisssst/Dekan/releases/latest"><img src="https://img.shields.io/github/downloads/chrisssst/Dekan/total?label=downloads&color=brightgreen" alt="Downloads"></a>
  <a href="https://github.com/chrisssst/Dekan/stargazers"><img src="https://img.shields.io/github/stars/chrisssst/Dekan?style=flat&color=c8aa6e" alt="GitHub Stars"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20x64-0078D4" alt="Platform">
  <img src="https://img.shields.io/badge/license-MIT-green" alt="License">
  <a href="https://discord.gg/dekan"><img src="https://img.shields.io/badge/Discord-Installation%20Guide%20%26%20Community-5865F2?logo=discord&logoColor=white" alt="Discord"></a>
</p>

<p align="center">
  <a href="https://github.com/chrisssst/Dekan/releases/latest"><b>Download</b></a> ·
  <a href="https://discord.gg/dekan"><b>Installation Guide (Discord)</b></a> ·
  <a href="docs/architecture.md"><b>Technical Documentation</b></a> ·
  <a href="https://github.com/chrisssst/Dekan/issues"><b>Issues</b></a>
</p>

> [!NOTE]
> **Dekan 2.5** integrates the Bullet 1.20 baseline with Dekan artwork, Classic/Crimson/Obsidian themes, Turkish/English, encrypted Party Mode and Discord Rich Presence. See the [release notes](https://github.com/chrisssst/Dekan/releases/tag/v2.5) for changes and verification details.

> [!WARNING]
> **Educational Project & Disclaimer:** Dekan is developed strictly for **educational and research purposes**. It is provided as is, without warranty of any kind. The author takes **no responsibility** for any account penalties, bans, damages, or consequences resulting from using or misusing this software. You use it at your own risk.

---

## Overview

Dekan reads your installed League of Legends archives (`DATA/FINAL/Champions/*.wad.client`) to generate skins, chromas, Exalted forms (`Ctrl+5`), TFT cosmetics and custom mod overlays for local use at match start.

<p align="center">
  <img src="assets/urgot-select.png" alt="Dekan in Champion Select" width="49%">
  <img src="assets/urgot-ingame.png" alt="Dekan In-Game Preview" width="49%">
</p>

## Installation

> **Step-by-step installation tutorial:** Full setup instructions and support are inside our **[Discord server](https://discord.gg/dekan)**.

### Windows (10 / 11 x64)

Download the [latest released Windows installer](https://github.com/chrisssst/Dekan/releases/latest), install it and start Dekan. The installer includes the native bridge and launcher. Alternatively, run in **PowerShell**:

```powershell
irm https://raw.githubusercontent.com/chrisssst/Dekan/main/install.ps1 | iex
```

## Features

- **Skins, Chromas & Forms (`Ctrl+5`):** Generate skin and chroma assets from the installed game, including Exalted, Ultimate and Hall of Legends forms.
- **Window & In-Client Modes:** Use the themed Dekan desktop window or the native in-client carousel and Dekan menu without Pengu Loader.
- **Customize Identity & TFT:** Summoner icons, borders, banners, titles, tokens and TFT cosmetic generation.
- **Custom Mods (`.fantome`, `.modpkg`, `.zip`):** Import custom skins, maps, HUDs, fonts and announcers; browse RuneForge previews and import Celestial mods.
- **Party Mode:** End-to-end encrypted (`XChaCha20-Poly1305`) skin and identity sharing through the Dekan relay.
- **Turkish & English:** Both the application and installer support **Türkçe** and **English**.
- **Themes:** Classic, Crimson and Obsidian, with the saved selection retained across launches.
- **Discord Rich Presence:** The existing Dekan presence integration and community links.

## FAQ

**Where is the full installation tutorial?**

Inside our Discord server: **[discord.gg/dekan](https://discord.gg/dekan)**.

**Does Dekan modify my League of Legends installation?**

Dekan generates separate overlay archives from the installed game data. See the [technical documentation](docs/architecture.md) for the archive and injection flow.

**Does it require Administrator privileges or Pengu Loader?**

On Windows, Dekan requests Administrator permission on launch. It does not use Pengu Loader.

**Can other players see my skin?**

Visual changes are local. Friends using Dekan can enable **Party Mode** to share their selections.

**Can I use the native client interface?**

Choose **Native in client** in the **Skin picker mode** card on Home to use the League client carousel and Dekan menu. Choose **Dekan interface** to return to the standalone picker.

**Where can I read how Dekan works internally?**

Check the **[technical documentation](docs/architecture.md)** and **[Build Guide](#build-from-source)**.

## Build from Source

Install the pinned Rust toolchain, Visual Studio C++ Build Tools with a Windows SDK, and Inno Setup 6. From a Developer PowerShell:

```powershell
cargo xtask check
cargo deny check
cargo xtask package
cargo xtask installer --prebuilt
```

The installer is produced at `dist/installer/Dekan-Setup-2.5-x64.exe`. Set `ISCC` if Inno Setup is installed elsewhere. See [Build and CI](docs/build-and-ci.md) for details.

## License

[MIT License](LICENSE) · [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)

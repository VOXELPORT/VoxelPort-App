<div align="center">

<img src="docs/banner.png" alt="VoxelPort" width="100%" />

# VoxelPort

**Host a Minecraft server from your computer. Friends join with plain Minecraft. No port forwarding.**

[![Website](https://img.shields.io/badge/Website-voxelport.in-5FAE3B?style=flat-square)](https://voxelport.in)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?style=flat-square)](https://discord.gg/JAUfmey2fP)
[![License: MIT](https://img.shields.io/badge/License-MIT-5FAE3B?style=flat-square)](https://github.com/VOXELPORT/VoxelPort-App/blob/main/LICENSE)
[![Release](https://img.shields.io/github/v/release/VOXELPORT/VoxelPort-App?style=flat-square&color=5FAE3B)](https://github.com/VOXELPORT/VoxelPort-App/releases/latest)
<a href="https://github.com/VOXELPORT/VoxelPort-App/releases/latest/download/VoxelPort-Setup.exe"><img src="https://img.shields.io/badge/Download-Windows-0078D4?style=for-the-badge&logo=windows&logoColor=white&labelColor=15120F" alt="Download for Windows" height="36" /></a>



<a href="https://voxelport.in/download">Download</a> · <a href="https://voxelport.in/guides">Guides</a> · <a href="https://voxelport.in/features">Features</a> · <a href="https://voxelport.in/changelog">Changelog</a> · <a href="https://discord.gg/JAUfmey2fP">Discord</a>

</div>

The desktop app for **Windows**, built with Tauri and Rust. Create or import a server, press **Make public**, and share the address. Free and open source.

## What you get

- **A public address in one click.** Something like `play.voxelport.in:26137`. No router settings, and it works behind Jio, Airtel, Starlink and other CGNAT connections.
- **Java and Bedrock together.** Vanilla, Paper, Fabric, Forge and NeoForge servers, plus Bedrock. Java and Bedrock players can join the same world.
- **Java set up for you.** The app installs the Java a server needs.
- **Mods, plugins and modpacks.** Search and install from Modrinth with the libraries they need, import `.mrpack` modpacks, and see when newer versions are out. Updating takes a backup first.
- **Backups you can undo.** Automatic backups on a schedule, restore with a "before restore" copy, and a version-change helper.
- **Cloud backups in your own Google Drive.** Optional copies of each server's backups in your Drive, restored with a size and SHA-256 check, so a dead disk or a new PC doesn't cost you the world. VoxelPort asks only for the `drive.file` permission (the files it makes) and never sees your Drive; nothing passes through VoxelPort's servers.
- **Know who is online.** A Players screen with kick, ban, unban, op and deop, and a friends-only whitelist.
- **Friendlier running.** Auto-sleep and wake-on-join, plain-language crash explanations, a CPU, memory and TPS panel, and a file editor for settings files.
- **Easy invites.** Copy an invite message or show a QR code for the Java and Bedrock addresses.
- **Relays in India, Europe and Los Angeles.** The app picks the closest one.
- **Many languages**, including English and Hinglish. The app updates itself when no servers are running.

The core is free. Supporter plans add extras such as custom addresses and voice chat.

## Download

| Platform | Get it |
|---|---|
| Windows 10 and 11 (64-bit) | the [Microsoft Store](https://apps.microsoft.com/detail/9NGRX9CFNBD6) (recommended: signed by Microsoft, updated by the Store) |
| Linux, and servers you run yourself | the [VoxelPort agent](https://cli.voxelport.in/agent/) |

Without the Store there is also [VoxelPort-Setup.exe](https://github.com/VOXELPORT/VoxelPort-App/releases/latest/download/VoxelPort-Setup.exe). It is not code-signed yet, so Windows may warn the first time: click **More info › Run anyway**. See the [releases](https://github.com/VOXELPORT/VoxelPort-App/releases).

**No Mac app for now.** The Mac app that was released (2.0.3) gets no more updates or fixes. The macOS build code stays in this repository ([docs/MACOS.md](docs/MACOS.md)) in case Mac support comes back.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). VoxelPort has applied to the SignPath Foundation program; until it is accepted, the Windows installer is not code-signed.

Windows installers are built from this repository's source by [GitHub Actions](.github/workflows/build-windows.yml), and each release is approved for signing by hand.

- Committers and reviewers: [VOXELPORT organization members](https://github.com/orgs/VOXELPORT/people)
- Approvers: [VOXELPORT owners](https://github.com/orgs/VOXELPORT/people?query=role%3Aowner)

Privacy: what the app sends and where is described in the [privacy notice](https://voxelport.in/legal#privacy-notice). It talks to VoxelPort's relay and accounts service to host your server, to GitHub to check for updates, to voxelport.in for news, and to Google Drive only if you turn on cloud backups.

## For developers

```bash
npm install
cargo test --workspace      # the Rust tests
cargo build -p voxelport-tauri
```

| Folder | What it is |
|---|---|
| `crates/voxelport-core` | servers, backups, add-ons, accounts, the relay tunnel (shared with the agent) |
| `src-tauri` | the Tauri shell: windows, commands and the updater |
| `ui` | the app's screens (HTML, CSS and plain JavaScript) |
| `tools` | release build, end-to-end and smoke tests |
| `docs` | build, architecture and platform notes |

Prerequisites, the generated parts, the development switches and the release build: **[docs/BUILD_INSTRUCTIONS.md](docs/BUILD_INSTRUCTIONS.md)**. Building for macOS (paused): **[docs/MACOS.md](docs/MACOS.md)**. Code layout: **[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)**. Security model: [SECURITY.md of the previous app](https://github.com/VOXELPORT/VoxelPort-App/blob/v1.18.0/SECURITY.md).

Related: [relay](https://github.com/VOXELPORT/relay) · [voxelport-agent](https://github.com/VOXELPORT/voxelport-agent) · [Voxelport-cli](https://github.com/VOXELPORT/Voxelport-cli) · [website](https://github.com/VOXELPORT/website)

---

<div align="center">
<sub>Not affiliated with Mojang or Microsoft. Minecraft is a trademark of Mojang AB.<br />Made by <a href="https://github.com/trazhub">trazhub</a> · <a href="https://voxelport.in">voxelport.in</a></sub>
</div>

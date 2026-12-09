<p align="center">
  <img src="docs/banner.png" alt="VoxelPort" width="100%" />
</p>

<h3 align="center">Host a Minecraft server from your computer. Friends join with plain Minecraft. No port forwarding.</h3>

<p align="center">
  <a href="https://github.com/VOXELPORT/VoxelPort-App/releases/latest/download/VoxelPort-Setup.exe"><b>Download for Windows</b></a> ·
  <a href="https://github.com/VOXELPORT/VoxelPort-App/releases/latest/download/VoxelPort-macOS.dmg"><b>Download for macOS</b></a> (Apple silicon and Intel, macOS 11+)
</p>

The apps are not code-signed yet. On Windows click **More info › Run anyway**; on a Mac, the first launch needs **Open Anyway** in System Settings › Privacy & Security ([details](docs/MACOS.md)).

Help: [Discord](https://discord.gg/JAUfmey2fP) · [voxelport.in](https://voxelport.in)

## 🛠️ For developers

```bash
npm install
cargo test --workspace      # the Rust tests
cargo build -p voxelport-tauri
```

Prerequisites, the generated parts, the development switches and the release build: **[docs/BUILD_INSTRUCTIONS.md](docs/BUILD_INSTRUCTIONS.md)**. Building for macOS: **[docs/MACOS.md](docs/MACOS.md)**. Code layout: **[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)**. How the move from the previous app was planned: **[docs/MIGRATION_PLAN.md](docs/MIGRATION_PLAN.md)**. Test results: **[docs/TEST_RESULTS.md](docs/TEST_RESULTS.md)**. Security model: [SECURITY.md of the previous app](https://github.com/VOXELPORT/VoxelPort-App/blob/v1.18.0/SECURITY.md).

---

<p align="center">
  <sub>Not affiliated with Mojang or Microsoft. Minecraft is a trademark of Mojang AB.<br />Made by <a href="https://github.com/trazhub">trazhub</a> · <a href="https://voxelport.in">voxelport.in</a></sub>
</p>

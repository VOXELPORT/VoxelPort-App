<p align="center">
  <img src="docs/banner.png" alt="VoxelPort" width="100%" />
</p>

> [!IMPORTANT]
> **The VoxelPort desktop app is closed.** If you already have it, it keeps working, but it gets no more updates or fixes.
>
> New setups use the **[VoxelPort agent](https://cli.voxelport.in/agent/)**: it gives a server you already run a public address, and you manage its tunnels on [web.voxelport.in](https://web.voxelport.in/agent.html). It does not install or manage Minecraft servers.
>
> Help: [Discord](https://discord.gg/JAUfmey2fP) · [voxelport.in](https://voxelport.in)

This repository stays public: the agent and the terminal app are built on its `voxelport-core` code.

## 🛠️ For developers

```bash
npm install
cargo test --workspace      # the Rust tests
cargo build -p voxelport-tauri
```

Prerequisites, the generated parts, the development switches and the release build: **[docs/BUILD_INSTRUCTIONS.md](docs/BUILD_INSTRUCTIONS.md)**. Code layout: **[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)**. How the move from the previous app was planned: **[docs/MIGRATION_PLAN.md](docs/MIGRATION_PLAN.md)**. Test results: **[docs/TEST_RESULTS.md](docs/TEST_RESULTS.md)**. Security model: [SECURITY.md of the previous app](https://github.com/VOXELPORT/VoxelPort-App/blob/main/SECURITY.md).

---

<p align="center">
  <sub>Not affiliated with Mojang or Microsoft. Minecraft is a trademark of Mojang AB.<br />Made by <a href="https://github.com/trazhub">trazhub</a> · <a href="https://voxelport.in">voxelport.in</a></sub>
</p>

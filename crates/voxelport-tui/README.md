# voxelport-tui

VoxelPort as a full-screen terminal app. Development preview, not released.

    cargo run -p voxelport-tui                          open it
    cargo run -p voxelport-tui -- add <server folder>   add a server you already have

| Key | Does |
|---|---|
| ↑ ↓ | choose a server |
| s | start; on a running server, press twice to stop |
| n | new server (type, version, name, memory, EULA) |
| m | change the selected server's memory (while it is stopped) |
| enter, tab or / | type a console command (tab or esc to leave) |
| p | make public, or private again |
| d | continue with Discord (needed to make a server public) |
| o | options: players and whitelist, settings, backups, plugins/mods, files, custom address, Bedrock players, memory, delete |
| x | delete the selected server (files go to the `trash` folder in the data folder) |
| q, Ctrl+C | quit, once the server is stopped |

Signing in on a server with no screen: press d, open the shown address on any device, approve, then copy the
`http://127.0.0.1…` address the browser ends on into the box in the app and press Enter.

On Linux it keeps running when the terminal closes: Ctrl+D leaves, `vp` comes back, `q` ends it.

Web control (Supporter+): `o` > Web control turns it on for a server; then web.voxelport.in can start, stop, restart,
kick and read its console, and friends can be invited.

It keeps its own data (`%APPDATA%\voxelport-tui` or `~/.local/share/voxelport-tui`); `--data <folder>` overrides.

## Linux
Build: `cargo build --release -p voxelport-tui --target x86_64-unknown-linux-musl` (needs `musl-tools`). Java is downloaded
when needed.

## Not tried yet
- Any interactive session in a real terminal (the screen is tested by drawing into memory).
- Linux, including building there.
- A real Discord sign-in. It needs a browser on the same computer.
- A real server install or Java download, and a real Minecraft server.

## Not built yet
Automatic backups and backups while running, voice chat through the tunnel, public listing,
auto-sleep, modpacks, changing a server's version.

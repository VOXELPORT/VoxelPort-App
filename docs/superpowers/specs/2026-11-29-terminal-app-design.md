# VoxelPort in the terminal

**Intent.** A fully interactive, full-screen terminal app beside the window app, for servers and Raspberry Pis as well as PCs. The owner chose "beside", and left the other choices to the builder.

**Approach (chosen).** Move logic the window app keeps in `src-tauri` into `voxelport-core`, a piece at a time with tests passing, and build `voxelport-tui` (ratatui) on it. Rejected: a second copy of the logic (drifts), running the window app headless (needs desktop libraries).

**Stages.**
1. Server list, start/stop, live console and commands, add an existing folder, Discord sign-in and make public. (Done 2026-11-29.)
2. New-server setup and Java install. (Done 2026-11-29, install not yet tried for real.)
3. Plugins, files, backups, settings.

**Rules.**
- Linux first (x86-64, ARM64), also Windows.
- Name `voxelport-tui`.
- Its own data folder until it can safely share the window app's; `--data` overrides.
- Making a server public follows the same Discord membership rule as the window app. Not released until tried by the owner.

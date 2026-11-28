# VoxelPort in the terminal

**Intent.** A fully interactive, full-screen terminal app beside the window app, for servers and Raspberry Pis as well as PCs. The owner chose "beside", and left the other choices to the builder.

**Approach (chosen).** Move logic the window app keeps in `src-tauri` into `voxelport-core`, a piece at a time with tests passing, and build `voxelport-tui` (ratatui) on it. Rejected: a second copy of the logic (drifts), running the window app headless (needs desktop libraries).

**Stages.**
1. Server list, start/stop, live console and commands, add an existing server folder. Then: make public (moves tunnel setup into the core).
2. New-server setup, Java install, Discord sign-in.
3. Plugins, files, backups, settings.

**Rules.**
- Linux first (x86-64, ARM64), also Windows.
- Name `voxelport-tui`.
- Its own data folder until it can safely share the window app's; `--data` overrides.
- Not released until it enforces the same Discord membership rule as the window app (stage 2).

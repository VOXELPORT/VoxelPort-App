# Web control for the terminal app

**Intent.** Run a server from somewhere other than the terminal: the owner (or invited friends) press Start, Stop,
Restart and Kick on web.voxelport.in and read the console. Approved 2026-11-29. Only the terminal app for now.

**Rules (as deployed in the accounts service).** Supporter+ perk. Four actions only; no typed commands, files or IPs.
Friends need an invite link, a Discord sign-in and membership of the VoxelPort Discord.

**Approach.** Reuse `voxelport_core::webcontrol` (long poll, console cleaning). The terminal app supplies the account
link and the four actions, run by its main loop so they behave like the keys. Menu: `o` > Web control (on/off, invite
links). Saved in `preferences.json` as the window app does.

**Rollout.** Test against the fake accounts service; then open website sign-in (`VPN_WEB_ACCOUNTS=1`); owner tries it
from a phone; then website text and release.

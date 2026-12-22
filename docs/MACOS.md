# VoxelPort on macOS

> **Paused (19 December 2026):** The VoxelPort desktop app is Windows only for now; on Linux there is the VoxelPort agent. There are no new Mac builds, and the Mac app that was released (2.0.3) gets no more updates or fixes. This page is kept for anyone who still has 2.0.3 and for building a Mac version again later.

One download works on every Mac from macOS 11 (Big Sur) on, Apple silicon (M1 and later) and Intel alike.

## Install

1. Download **[VoxelPort-macOS.dmg](https://github.com/VOXELPORT/VoxelPort-App/releases/download/v2.0.3/VoxelPort-macOS.dmg)** (2.0.3, the last Mac build).
2. Open it and drag **VoxelPort** into **Applications**.
3. Open VoxelPort from Applications. The first time, macOS says it "cannot verify the developer" because the app is not
   signed with a paid Apple Developer ID yet:
   - **macOS 15 (Sequoia) and later:** press **Done**, then open **System Settings › Privacy & Security**, scroll down to
     *"VoxelPort" was blocked* and press **Open Anyway**, then **Open Anyway** again and enter your password.
   - **macOS 14 and earlier:** right-click (or Control-click) VoxelPort in Applications, choose **Open**, then **Open**.

   This is needed once. After that VoxelPort opens normally.

Keep the app in **Applications**: it updates itself there, and an app run straight from the disk image or the Downloads
folder cannot.

## What is different from Windows

| | |
|---|---|
| **Bedrock Server type** | Not offered: Mojang publishes no macOS build of the Bedrock Dedicated Server. Bedrock players can still join a Java server through the one-click Geyser add-on. |
| **Java** | Automatic Java install works as on Windows (Eclipse Temurin for your Mac's chip). A Java you installed yourself is found through `/usr/libexec/java_home`. |
| **Your VoxelPort ID** | Kept encrypted with a key in your login Keychain. After an update macOS may ask once whether VoxelPort may use it: choose **Always Allow**. If you choose Deny, that run uses a temporary address and your real one is untouched for the next run. |
| **Deleting a server's files** | They go to the Trash, so they can be put back. |
| **Your data** | `~/Library/Application Support/in.voxelport.app` |
| **Moving from the old app** | There was never an Electron app for macOS, so there is nothing to bring across. |

## Building it

On a Mac with the Xcode command line tools (`xcode-select --install`), Rust with both Mac targets
(`rustup target add aarch64-apple-darwin x86_64-apple-darwin`) and Node 18 or newer:

```
npm install
cargo test --workspace
node tools/build-release-mac.mjs
```

`tools/build-release-mac.mjs` writes the disk image, the update bundle and a merged `latest.json` to `release-out-mac/`.
It signs the update bundle with the macOS update key, which is separate from the Windows one: `~/.voxelport-update-signing-mac`
(made 2026-12-10, minisign id 0F1FF3CF01C7B14C; its public half is `UPDATE_PUBLIC_KEY_MACOS` in `src-tauri/src/updatesetup.rs`).
Back that folder up; losing it means every installed Mac copy has to be reinstalled by hand. The macOS 2.0.2 app was built with the
Windows key, so it cannot take an update signed with the Mac key: people on 2.0.2 download 2.0.3 by hand once, and update themselves after that. **Build Windows first**, attach its files to the release, then run the Mac script: it takes the
Windows entry from that release's `latest.json` and adds the two macOS entries, so one manifest serves every platform. Upload the
merged `latest.json` in place of the Windows-only one.

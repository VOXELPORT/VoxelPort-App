//! Small facts about this computer, read without extra dependencies.

use std::path::PathBuf;

/// True when the app runs as a packaged Microsoft Store (MSIX) app. The Store delivers its updates.
pub fn is_store_build() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
        const APPMODEL_ERROR_NO_PACKAGE: u32 = 15700;
        let mut len = 0u32;
        // SAFETY: asks only for the length of the package name (a null buffer of length 0); nothing is written.
        let rc = unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) };
        rc != APPMODEL_ERROR_NO_PACKAGE
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// What the Microsoft Store copy does differently on screen: it asks for Discord only when a server goes public, and does
/// not offer cracked play. Kept apart from `is_store_build`, which also decides where data is kept.
pub fn store_rules() -> bool {
    // A development build can try the Store behaviour without being packaged. Compiled out of release builds.
    #[cfg(debug_assertions)]
    if std::env::var_os("VOXELPORT_TEST_STORE_RULES").is_some() {
        return true;
    }
    is_store_build()
}

/// Where this copy keeps everything (settings, servers, backups, Java). The Microsoft Store copy uses `%USERPROFILE%\VoxelPort`:
/// files a Store app creates under AppData are deleted when it is uninstalled, and that must never take someone's worlds with it.
/// The old Store app kept its servers in the same place (`VoxelPort\servers`).
pub fn data_dir(store: bool, app_data: PathBuf, home: Option<PathBuf>) -> PathBuf {
    match home {
        Some(home) if store => home.join("VoxelPort"),
        _ => app_data,
    }
}

/// The name this copy gives the relays. They refuse a direct-download app (`desktop/…`) older than the newest release at once.
/// A Store copy cannot update until Microsoft has approved the new version, so it goes by its own name.
pub fn relay_client_name(store: bool, version: &str) -> String {
    format!("{}/{version}", if store { "store" } else { "desktop" })
}

/// Installed memory in MB, or None when this platform can't say.
pub fn total_memory_mb() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: `status` is a properly sized, zeroed MEMORYSTATUSEX with dwLength set, as the API requires.
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok != 0 { Some(status.ullTotalPhys / (1024 * 1024)) } else { None }
    }
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kb: u64 = text.lines().find(|l| l.starts_with("MemTotal:"))?.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb / 1024)
    }
    #[cfg(target_os = "macos")]
    {
        let mut bytes: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        // SAFETY: hw.memsize is a 64-bit integer; `bytes` and `len` describe a buffer of exactly that size.
        let rc = unsafe { libc::sysctlbyname(c"hw.memsize".as_ptr(), (&mut bytes as *mut u64).cast(), &mut len, std::ptr::null_mut(), 0) };
        (rc == 0 && bytes > 0).then(|| bytes / (1024 * 1024))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// How much RAM to suggest for a server (same steps as the Electron app's recommendedRamMb).
pub fn recommended_ram_mb(total_mb: u64) -> u64 {
    match total_mb {
        0..=4096 => 1024,
        4097..=8192 => 3072,
        8193..=16384 => 6144,
        _ => 8192,
    }
}

/// Puts text on the clipboard. A development build can write it to a file instead (`VOXELPORT_TEST_CLIPBOARD_FILE=<path>`) so the
/// copy buttons can be tested without touching what the person has copied.
pub fn set_clipboard(text: &str) -> bool {
    #[cfg(debug_assertions)]
    if let Ok(path) = std::env::var("VOXELPORT_TEST_CLIPBOARD_FILE") {
        return std::fs::write(path, text).is_ok();
    }
    set_clipboard_native(text)
}

#[cfg(windows)]
fn set_clipboard_native(text: &str) -> bool {
    use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    // SAFETY: the memory block is sized for the whole NUL-terminated string and filled before it is handed to the clipboard, which
    // then owns it (it is freed here only if the clipboard did not take it); the clipboard is closed on every path after it is opened.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let mut ok = false;
        if EmptyClipboard() != 0 {
            let mem: HANDLE = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if !mem.is_null() {
                let dst = GlobalLock(mem) as *mut u16;
                if dst.is_null() {
                    GlobalFree(mem);
                } else {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                    GlobalUnlock(mem);
                    if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
                        GlobalFree(mem);
                    } else {
                        ok = true;
                    }
                }
            }
        }
        CloseClipboard();
        ok
    }
}

/// macOS: `pbcopy`, fed on stdin (never a shell). UTF-8 is asked for explicitly: an app opened from the Finder has no LANG, and pbcopy
/// would then read the bytes as Mac Roman.
#[cfg(target_os = "macos")]
fn set_clipboard_native(text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new("/usr/bin/pbcopy").env("LANG", "en_US.UTF-8").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let wrote = child.stdin.take().map(|mut s| s.write_all(text.as_bytes()).is_ok()).unwrap_or(false);
    child.wait().map(|s| s.success()).unwrap_or(false) && wrote
}

#[cfg(not(any(windows, target_os = "macos")))]
fn set_clipboard_native(_text: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommendation_steps_match_the_electron_app() {
        assert_eq!(recommended_ram_mb(4096), 1024);
        assert_eq!(recommended_ram_mb(4097), 3072);
        assert_eq!(recommended_ram_mb(8192), 3072);
        assert_eq!(recommended_ram_mb(16384), 6144);
        assert_eq!(recommended_ram_mb(32768), 8192);
    }

    #[test]
    fn this_computer_reports_some_memory() {
        assert!(total_memory_mb().unwrap_or(0) > 256);
    }

    #[test]
    fn the_store_copy_keeps_its_files_in_the_persons_own_folder() {
        let (app_data, home) = (PathBuf::from("appdata"), PathBuf::from("home"));
        assert_eq!(data_dir(true, app_data.clone(), Some(home.clone())), home.join("VoxelPort"));
        assert_eq!(data_dir(false, app_data.clone(), Some(home)), app_data);
        assert_eq!(data_dir(true, app_data.clone(), None), app_data);
    }

    #[test]
    fn the_store_copy_has_its_own_name_at_the_relay() {
        assert_eq!(relay_client_name(true, "2.0.11"), "store/2.0.11");
        assert_eq!(relay_client_name(false, "2.0.11"), "desktop/2.0.11");
    }

    #[test]
    fn a_test_run_is_not_a_store_copy() {
        assert!(!is_store_build());
    }

    /// Writes to the real clipboard, so it is not run with the others: `cargo test -p voxelport-tauri clipboard -- --ignored`, then look
    /// at what is on the clipboard (it should read `vp clipboard test ✓ héllo`).
    #[test]
    #[ignore = "writes to the real clipboard"]
    fn the_clipboard_gets_the_text() {
        assert!(set_clipboard("vp clipboard test ✓ héllo"));
    }
}

/// Turns real time into the computer's local wall clock and back, with its time zone and daylight saving rules (backup names
/// carry local time, as in the Electron app).
pub struct WindowsLocalTime;

#[cfg(windows)]
mod local_time {
    use super::WindowsLocalTime;
    use voxelport_core::backups::{LocalTime, Parts};
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime};

    /// 100-nanosecond ticks from 1601-01-01 to 1970-01-01, in milliseconds.
    const EPOCH_DIFF_MS: i64 = 11_644_473_600_000;

    fn to_filetime(ms: i64) -> FILETIME {
        let ticks = ((ms + EPOCH_DIFF_MS).max(0) as u64) * 10_000;
        FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 }
    }
    fn from_filetime(f: &FILETIME) -> i64 {
        (((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)) / 10_000) as i64 - EPOCH_DIFF_MS
    }

    impl LocalTime for WindowsLocalTime {
        fn parts_of(&self, ms: i64) -> Parts {
            let (ft, mut utc, mut local) = (to_filetime(ms), unsafe { std::mem::zeroed::<SYSTEMTIME>() }, unsafe { std::mem::zeroed::<SYSTEMTIME>() });
            // SAFETY: all pointers are to live, correctly typed locals; a null time zone means the current one.
            let ok = unsafe { FileTimeToSystemTime(&ft, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0 };
            let t = if ok { local } else { utc };
            Parts { y: i32::from(t.wYear), mo: u32::from(t.wMonth), d: u32::from(t.wDay), h: u32::from(t.wHour), mi: u32::from(t.wMinute), s: u32::from(t.wSecond) }
        }
        fn epoch_ms_of(&self, p: Parts) -> i64 {
            let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
            (local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute, local.wSecond) = (p.y as u16, p.mo as u16, p.d as u16, p.h as u16, p.mi as u16, p.s as u16);
            let (mut utc, mut ft) = (unsafe { std::mem::zeroed::<SYSTEMTIME>() }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 });
            // SAFETY: as above.
            let ok = unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) != 0 && SystemTimeToFileTime(&utc, &mut ft) != 0 };
            if ok { from_filetime(&ft) } else { voxelport_core::backups::Utc.epoch_ms_of(p) }
        }
    }
}

/// macOS: the C library's own time zone rules (`localtime_r` and `mktime`), so backup names carry the Mac's local time.
#[cfg(target_os = "macos")]
impl voxelport_core::backups::LocalTime for WindowsLocalTime {
    fn parts_of(&self, ms: i64) -> voxelport_core::backups::Parts {
        let secs = ms.div_euclid(1000) as libc::time_t;
        // SAFETY: `tm` is a zeroed local that localtime_r fills; `secs` lives for the call.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&secs, &mut tm) }.is_null() {
            return voxelport_core::backups::Utc.parts_of(ms);
        }
        voxelport_core::backups::Parts { y: tm.tm_year + 1900, mo: (tm.tm_mon + 1) as u32, d: tm.tm_mday as u32, h: tm.tm_hour as u32, mi: tm.tm_min as u32, s: tm.tm_sec as u32 }
    }
    fn epoch_ms_of(&self, p: voxelport_core::backups::Parts) -> i64 {
        // SAFETY: as above; tm_isdst = -1 lets mktime work out whether daylight saving applied at that moment.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_isdst) = (p.y - 1900, p.mo as i32 - 1, p.d as i32, p.h as i32, p.mi as i32, p.s as i32, -1);
        let t = unsafe { libc::mktime(&mut tm) };
        if t == -1 { voxelport_core::backups::Utc.epoch_ms_of(p) } else { i64::from(t) * 1000 }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
impl voxelport_core::backups::LocalTime for WindowsLocalTime {
    fn parts_of(&self, ms: i64) -> voxelport_core::backups::Parts {
        voxelport_core::backups::Utc.parts_of(ms)
    }
    fn epoch_ms_of(&self, p: voxelport_core::backups::Parts) -> i64 {
        voxelport_core::backups::Utc.epoch_ms_of(p)
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod local_time_tests {
    use super::*;
    use voxelport_core::backups::{LocalTime, Parts};

    #[test]
    fn local_time_round_trips_through_the_windows_time_zone() {
        let c = WindowsLocalTime;
        for ms in [1_793_491_200_000_i64, 1_781_000_000_000, 1_700_000_000_000, 1_000_000_000_000] {
            let p: Parts = c.parts_of(ms);
            assert_eq!(c.epoch_ms_of(p), ms / 1000 * 1000, "{p:?}");
        }
        let p = c.parts_of(1_793_491_200_000);
        assert!((2026..=2026).contains(&p.y) && (1..=12).contains(&p.mo) && p.d >= 1 && p.h < 24);
    }
}

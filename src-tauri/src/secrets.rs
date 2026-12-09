//! OS-backed secret storage and opening the default browser.
//!
//! Secrets (the device token and the Discord session) are encrypted with Windows DPAPI, bound to the signed-in
//! Windows user. NOTE: this is **not** the format Electron's `safeStorage` writes (that is Chromium's `os_crypt`: an
//! AES key kept in `Local State`, itself DPAPI-protected). This build keeps its own separate files; the one-way reader that brings the old
//! app's data across once, on the person's say-so, is `voxelport_core::legacy_import`, with [`ChromiumKeyUnprotect`] below as its DPAPI half.

use voxelport_core::identity::SecretBox;

#[cfg(windows)]
mod imp {
    use super::SecretBox;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

    /// Extra bytes mixed into the key so another program running as the same user does not decrypt these by default.
    const ENTROPY: &[u8] = b"VoxelPort device secret v1";

    pub struct Dpapi;

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 }
    }

    /// For the test that makes a blob the way Chromium does.
    #[cfg(test)]
    pub fn take_for_test(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        take(out)
    }

    /// Copies the system-allocated output out and frees it.
    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: on success DPAPI returns `cbData` readable bytes at `pbData`, allocated with LocalAlloc.
        let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        unsafe { LocalFree(out.pbData as _) };
        v
    }

    impl SecretBox for Dpapi {
        fn available(&self) -> bool {
            true
        }
        fn encrypt(&self, plain: &str) -> Option<Vec<u8>> {
            let (input, entropy) = (blob(plain.as_bytes()), blob(ENTROPY));
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
            // SAFETY: both blobs point at live byte slices for the call; `out` is filled by the API.
            let ok = unsafe { CryptProtectData(&input, null(), &entropy, null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
            (ok != 0).then(|| take(out))
        }
        fn decrypt(&self, cipher: &[u8]) -> Option<String> {
            let (input, entropy) = (blob(cipher), blob(ENTROPY));
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
            // SAFETY: as above.
            let ok = unsafe { CryptUnprotectData(&input, null_mut(), &entropy, null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
            (ok != 0).then(|| String::from_utf8(take(out)).ok()).flatten()
        }
    }

    /// Opens a DPAPI blob that Chromium (and so Electron's `safeStorage`) made for the signed-in Windows user: no extra entropy, which is how it
    /// protects its `os_crypt` key. It only ever opens: this build writes nothing in that format.
    pub struct ChromiumKeyUnprotect;

    impl voxelport_core::legacy_import::KeyUnprotect for ChromiumKeyUnprotect {
        fn unprotect(&self, bytes: &[u8]) -> Option<Vec<u8>> {
            let input = blob(bytes);
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
            // SAFETY: `input` points at a live byte slice for the call; no entropy or prompt is given (null, and the UI-forbidden flag); `out` is filled by the API.
            let ok = unsafe { CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
            (ok != 0).then(|| take(out))
        }
    }

    /// Opens `url` in the default browser. The URL is passed to the shell as one argument, never through `cmd`.
    pub fn open_url(url: &str) -> bool {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (verb, target) = (wide("open"), wide(url));
        // SAFETY: both strings are NUL-terminated and live for the call.
        let result = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) };
        result as usize > 32
    }
}

#[cfg(windows)]
pub use imp::{open_url, ChromiumKeyUnprotect, Dpapi};

/// Nothing can be opened where there is no DPAPI, so an import finds the old token unreadable there.
#[cfg(not(windows))]
pub struct ChromiumKeyUnprotect;
#[cfg(not(windows))]
impl voxelport_core::legacy_import::KeyUnprotect for ChromiumKeyUnprotect {
    fn unprotect(&self, _: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

/// macOS: secrets are sealed with AES-256-GCM under a random key that lives in the person's login Keychain (the same
/// arrangement Electron's `safeStorage` uses on a Mac). The key is made on first use and never leaves the Keychain except
/// into this process's memory. If the Keychain says no (the person pressed "Deny"), `decrypt` gives None and the core keeps
/// the token file untouched for the next run, exactly as with a DPAPI failure on Windows.
#[cfg(target_os = "macos")]
mod mac {
    use super::SecretBox;
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes256Gcm, Key, Nonce};
    use std::sync::Mutex;

    const SERVICE: &str = "VoxelPort";
    const ACCOUNT: &str = "device secret key v1";
    /// What a sealed value starts with, so a blob from another scheme is never mistaken for one of these.
    const MAGIC: &[u8] = b"vpk1";
    const ERR_ITEM_NOT_FOUND: i32 = -25300;

    #[derive(Default)]
    pub struct Keychain {
        key: Mutex<Option<[u8; 32]>>,
    }

    impl Keychain {
        /// The key, read from (or on the very first run, made and put in) the Keychain. None when the Keychain refuses.
        fn key(&self) -> Option<[u8; 32]> {
            let mut cached = self.key.lock().unwrap();
            if let Some(k) = *cached {
                return Some(k);
            }
            let key = match security_framework::passwords::get_generic_password(SERVICE, ACCOUNT) {
                Ok(bytes) => <[u8; 32]>::try_from(bytes.as_slice()).ok()?,
                Err(e) if e.code() == ERR_ITEM_NOT_FOUND => {
                    let mut k = [0u8; 32];
                    getrandom::getrandom(&mut k).ok()?;
                    security_framework::passwords::set_generic_password(SERVICE, ACCOUNT, &k).ok()?;
                    k
                }
                Err(_) => return None,
            };
            *cached = Some(key);
            Some(key)
        }
    }

    impl SecretBox for Keychain {
        fn available(&self) -> bool {
            true
        }
        fn encrypt(&self, plain: &str) -> Option<Vec<u8>> {
            let key = self.key()?;
            let mut nonce = [0u8; 12];
            getrandom::getrandom(&mut nonce).ok()?;
            let sealed = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key)).encrypt(Nonce::from_slice(&nonce), plain.as_bytes()).ok()?;
            Some([MAGIC, &nonce, &sealed].concat())
        }
        fn decrypt(&self, cipher: &[u8]) -> Option<String> {
            let rest = cipher.strip_prefix(MAGIC)?;
            if rest.len() < 12 + 16 {
                return None;
            }
            let (nonce, sealed) = rest.split_at(12);
            let key = self.key()?;
            let plain = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key)).decrypt(Nonce::from_slice(nonce), sealed).ok()?;
            String::from_utf8(plain).ok()
        }
    }

    /// Opens `url` (a web address or a folder) with `/usr/bin/open`, passed as one argument and never through a shell.
    pub fn open_url(url: &str) -> bool {
        std::process::Command::new("/usr/bin/open").arg(url).stdin(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    }
}

#[cfg(target_os = "macos")]
pub use mac::open_url;

#[cfg(not(any(windows, target_os = "macos")))]
pub fn open_url(_url: &str) -> bool {
    false
}

/// The secret store for this platform.
pub fn platform_secrets() -> std::sync::Arc<dyn SecretBox> {
    #[cfg(windows)]
    {
        std::sync::Arc::new(Dpapi)
    }
    #[cfg(target_os = "macos")]
    {
        std::sync::Arc::new(mac::Keychain::default())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::sync::Arc::new(voxelport_core::identity::NoSecretBox)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;

    /// Touches the real login Keychain (it makes the key item if there is none), so it is not run with the others:
    /// `cargo test -p voxelport-tauri keychain -- --ignored`.
    #[test]
    #[ignore = "uses the real login Keychain"]
    fn keychain_round_trips_and_does_not_store_plain_text() {
        let k = mac::Keychain::default();
        let enc = k.encrypt("vp_secret_value_12345").unwrap();
        assert!(!String::from_utf8_lossy(&enc).contains("secret_value"));
        assert_eq!(k.decrypt(&enc).as_deref(), Some("vp_secret_value_12345"));
        assert_eq!(k.decrypt(b"vpk1 not a sealed blob at all......"), None);
        assert_eq!(k.decrypt(b"not ours"), None);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trips_and_does_not_store_plain_text() {
        let d = Dpapi;
        let enc = d.encrypt("vp_secret_value_12345").unwrap();
        assert!(!String::from_utf8_lossy(&enc).contains("secret_value"));
        assert_eq!(d.decrypt(&enc).as_deref(), Some("vp_secret_value_12345"));
        assert_eq!(d.decrypt(b"not a dpapi blob"), None);
    }

    /// Protects bytes the way Chromium does (no extra entropy), then opens them with the reader the import uses.
    #[test]
    fn the_chromium_key_reader_opens_what_chromium_style_protection_makes_and_refuses_the_rest() {
        use voxelport_core::legacy_import::KeyUnprotect;
        use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
        let key = [42u8; 32];
        let input = CRYPT_INTEGER_BLOB { cbData: key.len() as u32, pbData: key.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: `input` is a live slice for the call, `out` is filled by the API and freed by `take`.
        let ok = unsafe { CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) };
        assert_ne!(ok, 0);
        let protected = imp::take_for_test(out);
        assert_eq!(ChromiumKeyUnprotect.unprotect(&protected).as_deref(), Some(&key[..]));
        assert_eq!(ChromiumKeyUnprotect.unprotect(b"not a dpapi blob"), None);
        // This build's own secrets (made with its entropy) are not Chromium's: the reader does not open them.
        let ours = Dpapi.encrypt("vp_secret_value_12345").unwrap();
        assert_eq!(ChromiumKeyUnprotect.unprotect(&ours), None);
    }
}

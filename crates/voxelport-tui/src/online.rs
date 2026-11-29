//! The online side: this install's identity, the Discord account, and the public tunnel. The rules and the protocol are
//! the same code the window app uses (`voxelport-core`).

use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use voxelport_core::account::{system_clock, AccountOptions, AppAccount, OpenExternal, DEFAULT_SIGN_IN_TIMEOUT};
use voxelport_core::gate::{gate_for, record_install, Banner, Gate, InstallRecord};
use voxelport_core::identity::load_or_create_token;
use voxelport_core::regions::{self, http_get_ok, measure_region, pick_region, Region, REGIONS};
use voxelport_core::secrets;

use crate::public::Route;

pub struct Online {
    pub account: AppAccount,
    pub token: String,
    install: InstallRecord,
}

/// A development build may point somewhere else for testing; a release build cannot.
fn dev_override(var: &str) -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var(var).ok().filter(|v| !v.is_empty())
    } else {
        None
    }
}

impl Online {
    /// `on_sign_in_url` is told the address to open, so it can be shown where no browser opens by itself.
    pub fn new(data: &Path, on_sign_in_url: impl Fn(String) + Send + Sync + 'static) -> Self {
        // Before the token exists: an install that already has one is an older install.
        let install = record_install(data, (system_clock())());
        let secrets = secrets::platform_secrets();
        let token = load_or_create_token(data, secrets.as_ref()).token;
        let open: OpenExternal = Arc::new(move |url: &str| {
            open_browser(url);
            on_sign_in_url(url.to_string());
            true
        });
        let account = AppAccount::new(AccountOptions {
            base_url: dev_override("VOXELPORT_ACCOUNTS_URL").unwrap_or_else(|| "https://accounts.voxelport.in".into()),
            user_data_dir: data.to_path_buf(),
            secrets,
            open_external: open,
            device_token: token.clone(),
            now: system_clock(),
            sign_in_timeout: DEFAULT_SIGN_IN_TIMEOUT,
        });
        Self { account, token, install }
    }

    pub fn gate(&self) -> Gate {
        gate_for(&self.account.snapshot(), self.install.existing_install, (system_clock())())
    }

    /// Web control wants a signed-in account in good standing, with nothing pending.
    pub fn web_allowed(&self) -> bool {
        let gate = self.gate();
        self.account.snapshot().session && gate.allowed && !gate.must_sign_in && gate.banner == Banner::None
    }

    /// A few words for the header.
    pub fn label(&self) -> String {
        let snap = self.account.snapshot();
        match (snap.session, snap.discord_name) {
            (true, Some(name)) => format!("Discord: {name}"),
            (true, None) => "Discord: signed in".into(),
            (false, _) => "Discord: not signed in".into(),
        }
    }
}

/// Windows opens the browser itself; elsewhere `xdg-open` is tried, and the address is shown on screen either way.
fn open_browser(url: &str) {
    if !secrets::open_url(url) && cfg!(unix) {
        let _ = std::process::Command::new("xdg-open")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_address_reaches_the_waiting_sign_in() {
        let data = tempfile::tempdir().unwrap();
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (tx, rx) = std::sync::mpsc::channel::<String>();
            // An accounts service that is not there: the code must still arrive, and then the exchange fails.
            let account = AppAccount::new(AccountOptions {
                base_url: "http://127.0.0.1:9".into(),
                user_data_dir: data.path().to_path_buf(),
                secrets: Arc::new(voxelport_core::identity::NoSecretBox),
                open_external: Arc::new(move |url: &str| tx.send(url.to_string()).is_ok()),
                device_token: "vp_test".into(),
                now: system_clock(),
                sign_in_timeout: Duration::from_secs(20),
            });
            let waiting = account.clone();
            let flow = tokio::spawn(async move { waiting.sign_in().await });
            let url = tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10)).unwrap()).await.unwrap();
            let port: u16 = url.rsplit_once("port=").unwrap().1.parse().unwrap();
            let path = format!("/?code={}", "a".repeat(43));
            tokio::task::spawn_blocking(move || deliver(port, &path)).await.unwrap().unwrap();
            let result = tokio::time::timeout(Duration::from_secs(20), flow).await.unwrap().unwrap();
            assert_eq!(result["ok"], false);
            assert_ne!(result["error"], "timeout", "{result}");
        });
    }
}

/// Opens the pasted sign-in address here, on the machine that is waiting for it. Blocking.
pub fn deliver(port: u16, path: &str) -> Result<(), String> {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let fail = |_: std::io::Error| "The sign-in is no longer waiting. Press esc, then d, and use the new link.".to_string();
    let mut stream = std::net::TcpStream::connect_timeout(&address, Duration::from_secs(5)).map_err(fail)?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(fail)?;
    stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes()).map_err(fail)?;
    let mut reply = [0u8; 12];
    stream.read_exact(&mut reply).map_err(fail)?;
    if !reply.ends_with(b"200") {
        return Err("The sign-in did not accept that address.".into());
    }
    Ok(())
}

/// The relay to use: the fastest region, or the one that owns the person's custom address (it only exists there).
pub async fn route(address_region: String) -> Route {
    let region: &'static Region = tokio::task::spawn_blocking(move || {
        pick_region("auto", &address_region, REGIONS, &|r| measure_region(r, 3, &|u| http_get_ok(u, Duration::from_secs(4)))).region
    })
    .await
    .unwrap_or(&regions::REGIONS[0]);
    let urls = match dev_override("VOXELPORT_RELAY_URL") {
        Some(local) => vec![local],
        None => region.relay_urls.iter().map(|u| u.to_string()).collect(),
    };
    Route { urls, host: region.public_host.to_string(), region: region.id.to_string() }
}

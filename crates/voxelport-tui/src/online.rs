//! The online side: this install's identity, the Discord account, and the public tunnel. The rules and the protocol are
//! the same code the window app uses (`voxelport-core`).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use voxelport_core::account::{system_clock, AccountOptions, AppAccount, OpenExternal, DEFAULT_SIGN_IN_TIMEOUT};
use voxelport_core::gate::{gate_for, record_install, Gate, InstallRecord};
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

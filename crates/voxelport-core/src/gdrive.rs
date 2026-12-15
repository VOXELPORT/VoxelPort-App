//! Cloud copies of world backups, kept in the person's own Google Drive.
//!
//! Nothing here involves a VoxelPort server: the app signs in to Google directly, and the files go straight from this PC to
//! the person's Drive. The safety rules:
//!
//! - The only permission asked for is `drive.file`: VoxelPort can see and change the files it made, never the rest of the Drive.
//! - Sign-in is Google's "installed app" flow: the browser comes back to a loopback port on this machine with a one-time code,
//!   checked against a random `state`, and the code is only useful with the PKCE verifier, which never leaves this process.
//! - The long-lived refresh token is kept only when the OS can encrypt it (DPAPI on Windows, the keychain on macOS). Without
//!   that it lives in memory for this run and is never written to disk in plain text.
//! - Every request goes to an allow-listed Google host over HTTPS, redirects are never followed, and an upload session URL
//!   Google hands back is checked the same way before anything is sent to it.
//! - Each upload records the SHA-256 of the zip. A download must have exactly the recorded size and hash, or it is thrown
//!   away before anything else sees it. File names coming back from Drive are only used when they are VoxelPort backup names.
//!
//! The calls that talk to Drive block: run them on a worker thread.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64};
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Notify};

use crate::account::{Clock, OpenExternal};
use crate::backups::parse_backup_name;
use crate::fsutil::atomic_write;
use crate::identity::SecretBox;
use crate::net::HostPolicy;

pub const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
pub const DEFAULT_SIGN_IN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Upload pieces must be a multiple of 256 KiB.
const CHUNK: usize = 8 * 1024 * 1024;
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const ROOT_NAME: &str = "VoxelPort Backups";
const RETRIES: u32 = 5;
const FILE_NAME: &str = "google-drive.json";
const RETURN_PAGE: &str = "<!doctype html><meta charset=\"utf-8\"><title>VoxelPort</title><body style=\"font-family:system-ui;text-align:center;margin-top:20vh\"><h2>Google Drive is connected. You can return to VoxelPort now.</h2><p>You may close this tab.</p>";
const DENIED_PAGE: &str = "<!doctype html><meta charset=\"utf-8\"><title>VoxelPort</title><body style=\"font-family:system-ui;text-align:center;margin-top:20vh\"><h2>Google Drive was not connected.</h2><p>You can close this tab and try again from VoxelPort.</p>";

/// Where Google lives. Tests point all of it at one local server.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub auth: String,
    pub token: String,
    pub revoke: String,
    pub api: String,
    pub upload: String,
    pub policy: HostPolicy,
}

impl Endpoints {
    pub fn google() -> Self {
        Self {
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            api: "https://www.googleapis.com/drive/v3".into(),
            upload: "https://www.googleapis.com/upload/drive/v3".into(),
            policy: HostPolicy::exact(&["oauth2.googleapis.com", "www.googleapis.com"]),
        }
    }

    /// Everything on one plain-HTTP server on this machine: only for tests.
    pub fn local(base: &str) -> Self {
        let mut policy = HostPolicy::exact(&["127.0.0.1"]);
        policy.https_only = false;
        Self {
            auth: format!("{base}/auth"),
            token: format!("{base}/token"),
            revoke: format!("{base}/revoke"),
            api: format!("{base}/drive/v3"),
            upload: format!("{base}/upload/drive/v3"),
            policy,
        }
    }

    fn check(&self, url: &str) -> Result<(), DriveError> {
        let u = url::Url::parse(url).map_err(|_| fail("failed", "Google sent back an address VoxelPort does not use."))?;
        let scheme_ok = u.scheme() == "https" || (!self.policy.https_only && u.scheme() == "http");
        if scheme_ok && u.host_str().is_some_and(|h| self.policy.host_allowed(h)) {
            Ok(())
        } else {
            Err(fail("failed", "Google sent back an address VoxelPort does not use."))
        }
    }
}

/// The app's Google OAuth client ("Desktop app" type). Google documents that an installed app cannot keep its client secret
/// secret; what protects the person is PKCE, the loopback redirect and the narrow scope.
#[derive(Clone, Debug)]
pub struct ClientId {
    pub id: String,
    pub secret: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DriveError {
    /// not-connected, unavailable, busy, cancelled, denied, permission, auth, network, quota, not-found, bad-data, failed
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for DriveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn fail(code: &'static str, message: impl Into<String>) -> DriveError {
    DriveError { code, message: message.into() }
}

fn network() -> DriveError {
    fail("network", "Could not reach Google Drive. Check your internet connection.")
}

/// One server's folder in the Drive.
#[derive(Clone, Debug, PartialEq)]
pub struct CloudServer {
    pub folder_id: String,
    pub profile_id: String,
    pub name: String,
    /// "java" or "bedrock": a backup only goes back into the same kind of server.
    pub kind: String,
}

impl CloudServer {
    pub fn to_json(&self) -> Value {
        json!({ "folderId": self.folder_id, "profileId": self.profile_id, "name": self.name, "kind": self.kind })
    }
}

/// One backup in the Drive.
#[derive(Clone, Debug, PartialEq)]
pub struct CloudBackup {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub created_at: i64,
    pub reason: &'static str,
    pub sha256: String,
}

impl CloudBackup {
    pub fn to_json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "size": self.size, "createdAt": self.created_at, "reason": self.reason })
    }
}

pub struct DriveOptions {
    pub endpoints: Endpoints,
    /// None when this build has no Google client: cloud backups are then switched off.
    pub client: Option<ClientId>,
    pub user_data_dir: PathBuf,
    pub secrets: Arc<dyn SecretBox>,
    pub open_external: OpenExternal,
    pub now: Clock,
    pub sign_in_timeout: Duration,
    pub user_agent: String,
}

#[derive(Default)]
struct State {
    refresh: Option<String>,
    access: Option<(String, i64)>,
    email: Option<String>,
    root: Option<String>,
    /// True when the refresh token is only in memory (no OS encryption here).
    memory_only: bool,
}

struct Inner {
    endpoints: Endpoints,
    client: Option<ClientId>,
    file: PathBuf,
    secrets: Arc<dyn SecretBox>,
    open_external: OpenExternal,
    now: Clock,
    sign_in_timeout: Duration,
    user_agent: String,
    state: Mutex<State>,
    flow: Mutex<Option<Arc<Notify>>>,
    /// The Google page of the sign-in that is open, so a second click can bring it back.
    auth_page: Mutex<Option<String>>,
    /// One token refresh at a time.
    token_lock: Mutex<()>,
}

#[derive(Clone)]
pub struct Drive {
    inner: Arc<Inner>,
}

/// Drive file ids are URL-safe base64-like strings. Anything else is never put in a URL or a query.
pub fn is_drive_id(s: &str) -> bool {
    (10..=200).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_profile_id(s: &str) -> bool {
    s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// What Drive said went wrong, in words for the person.
fn error_of(status: u16, j: &Value) -> DriveError {
    let reason = j["error"]["errors"][0]["reason"].as_str().unwrap_or("");
    match (status, reason) {
        (403, "storageQuotaExceeded") | (403, "quotaExceeded") => fail("quota", "Your Google Drive is full. Free up space in Drive, or keep fewer cloud backups."),
        (403, "insufficientFilePermissions") | (403, "insufficientPermissions") => fail("permission", "VoxelPort is not allowed to change that file in your Drive."),
        (404, _) => fail("not-found", "That file is no longer in your Google Drive."),
        (429, _) | (403, "userRateLimitExceeded") | (403, "rateLimitExceeded") => fail("network", "Google Drive is busy. Try again in a minute."),
        _ => {
            let msg = j["error"]["message"].as_str().filter(|m| !m.is_empty() && m.len() < 300).unwrap_or("Google Drive refused the request.");
            fail("failed", format!("{msg} ({status})"))
        }
    }
}

fn read_json(resp: ureq::Response) -> Value {
    resp.into_string().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| json!({}))
}

/// Turns ureq's answer into (status, response), so a 4xx/5xx is a response like any other; only a broken connection is an error.
fn answer(r: Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, DriveError> {
    match r {
        Ok(resp) => Ok(resp),
        Err(ureq::Error::Status(_, resp)) => Ok(resp),
        Err(_) => Err(network()),
    }
}

impl Drive {
    pub fn new(o: DriveOptions) -> Self {
        let inner = Arc::new(Inner {
            endpoints: o.endpoints,
            client: o.client.filter(|c| !c.id.trim().is_empty()),
            file: o.user_data_dir.join(FILE_NAME),
            secrets: o.secrets,
            open_external: o.open_external,
            now: o.now,
            sign_in_timeout: o.sign_in_timeout,
            user_agent: o.user_agent,
            state: Mutex::new(State::default()),
            flow: Mutex::new(None),
            auth_page: Mutex::new(None),
            token_lock: Mutex::new(()),
        });
        inner.load();
        Self { inner }
    }

    /// This build can connect to Google Drive at all.
    pub fn available(&self) -> bool {
        self.inner.client.is_some()
    }

    pub fn connected(&self) -> bool {
        self.inner.state.lock().unwrap().refresh.is_some()
    }

    pub fn status(&self) -> Value {
        let s = self.inner.state.lock().unwrap();
        json!({
            "available": self.inner.client.is_some(),
            "connected": s.refresh.is_some(),
            "email": s.email,
            "remembered": s.refresh.is_some() && !s.memory_only,
            "signingIn": self.inner.flow.lock().unwrap().is_some(),
        })
    }

    /// Opens Google's sign-in in the browser and waits for it. Returns the connected account's email (when Google shares it).
    pub async fn connect(&self) -> Result<Option<String>, DriveError> {
        let client = self.inner.client.clone().ok_or_else(|| fail("unavailable", "This build of VoxelPort cannot connect to Google Drive."))?;
        let cancel = Arc::new(Notify::new());
        {
            let mut f = self.inner.flow.lock().unwrap();
            if f.is_some() {
                // A sign-in is already open: show its page again (it may have opened in a browser window nobody is looking at).
                let page = self.inner.auth_page.lock().unwrap().clone();
                if let Some(p) = page {
                    (self.inner.open_external)(&p);
                }
                return Err(fail("busy", "Finish signing in to Google in your browser. The page was opened again."));
            }
            *f = Some(cancel.clone());
        }
        let r = self.inner.clone().run_flow(client, cancel).await;
        *self.inner.flow.lock().unwrap() = None;
        *self.inner.auth_page.lock().unwrap() = None;
        r
    }

    pub fn cancel_connect(&self) {
        if let Some(c) = self.inner.flow.lock().unwrap().as_ref() {
            c.notify_one();
        }
    }

    /// Forgets the Google account on this PC and asks Google to revoke VoxelPort's access. The backups stay in the Drive.
    pub fn disconnect(&self) {
        let refresh = self.inner.forget();
        if let Some(token) = refresh {
            let url = self.inner.endpoints.revoke.clone();
            if self.inner.endpoints.check(&url).is_ok() {
                let agent = self.inner.agent(Duration::from_secs(15));
                let _ = agent.post(&url).send_form(&[("token", token.as_str())]);
            }
        }
    }

    // ─── Folders ────────────────────────────────────────────────────────────

    /// The "VoxelPort Backups" folder, made the first time.
    fn root(&self) -> Result<String, DriveError> {
        if let Some(r) = self.inner.state.lock().unwrap().root.clone() {
            return Ok(r);
        }
        let q = format!("mimeType='{FOLDER_MIME}' and appProperties has {{ key='vpKind' and value='root' }} and trashed=false");
        let found = self.find(&q, "files(id)")?;
        let id = match found.first().and_then(|f| f["id"].as_str()).filter(|i| is_drive_id(i)) {
            Some(id) => id.to_string(),
            None => {
                let meta = json!({ "name": ROOT_NAME, "mimeType": FOLDER_MIME, "appProperties": { "vpKind": "root" } });
                let j = self.inner.call("POST", &format!("{}/files?fields=id", self.inner.endpoints.api), Some(&meta))?;
                j["id"].as_str().filter(|i| is_drive_id(i)).ok_or_else(|| fail("failed", "Google Drive did not make the folder."))?.to_string()
            }
        };
        self.inner.state.lock().unwrap().root = Some(id.clone());
        Ok(id)
    }

    fn find(&self, q: &str, fields: &str) -> Result<Vec<Value>, DriveError> {
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        for _ in 0..20 {
            let mut u = url::Url::parse(&format!("{}/files", self.inner.endpoints.api)).map_err(|_| fail("failed", "Bad Drive address."))?;
            {
                let mut qp = u.query_pairs_mut();
                qp.append_pair("q", q).append_pair("fields", &format!("nextPageToken,{fields}")).append_pair("pageSize", "1000").append_pair("spaces", "drive");
                if let Some(p) = &page {
                    qp.append_pair("pageToken", p);
                }
            }
            let j = self.inner.call("GET", u.as_str(), None)?;
            if let Some(files) = j["files"].as_array() {
                out.extend(files.iter().cloned());
            }
            match j["nextPageToken"].as_str() {
                Some(p) if !p.is_empty() && p.len() < 2000 => page = Some(p.to_string()),
                _ => break,
            }
        }
        Ok(out)
    }

    fn server_of(f: &Value) -> Option<CloudServer> {
        let id = f["id"].as_str().filter(|i| is_drive_id(i))?;
        let profile = f["appProperties"]["vpProfile"].as_str().filter(|p| is_profile_id(p))?;
        let kind = match f["appProperties"]["vpType"].as_str() {
            Some("bedrock") => "bedrock",
            _ => "java",
        };
        let name: String = f["name"].as_str().unwrap_or("Server").chars().filter(|c| !c.is_control()).take(100).collect();
        Some(CloudServer { folder_id: id.to_string(), profile_id: profile.to_string(), name, kind: kind.to_string() })
    }

    /// Every server that has a folder in the Drive (this PC's and other PCs').
    pub fn servers(&self) -> Result<Vec<CloudServer>, DriveError> {
        let q = format!("mimeType='{FOLDER_MIME}' and appProperties has {{ key='vpKind' and value='server' }} and trashed=false");
        let mut out: Vec<CloudServer> = self.find(&q, "files(id,name,appProperties)")?.iter().filter_map(Self::server_of).collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(out)
    }

    /// The folder for one server, made when `create` is set. Its name follows the server's name.
    pub fn server_folder(&self, profile_id: &str, name: &str, kind: &str, create: bool) -> Result<Option<String>, DriveError> {
        if !is_profile_id(profile_id) {
            return Err(fail("failed", "Invalid server id."));
        }
        let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
        let name = if name.trim().is_empty() { "Server".to_string() } else { name };
        let q = format!("mimeType='{FOLDER_MIME}' and appProperties has {{ key='vpProfile' and value='{profile_id}' }} and trashed=false");
        let found: Vec<(CloudServer, Value)> = self.find(&q, "files(id,name,appProperties)")?.into_iter().filter_map(|f| Self::server_of(&f).map(|s| (s, f))).collect();
        if let Some((s, _)) = found.first() {
            if s.name != name {
                let _ = self.inner.call("PATCH", &format!("{}/files/{}?fields=id", self.inner.endpoints.api, s.folder_id), Some(&json!({ "name": name })));
            }
            return Ok(Some(s.folder_id.clone()));
        }
        if !create {
            return Ok(None);
        }
        let root = self.root()?;
        let meta = json!({
            "name": name,
            "mimeType": FOLDER_MIME,
            "parents": [root],
            "appProperties": { "vpKind": "server", "vpProfile": profile_id, "vpType": if kind == "bedrock" { "bedrock" } else { "java" } },
        });
        let j = self.inner.call("POST", &format!("{}/files?fields=id", self.inner.endpoints.api), Some(&meta))?;
        Ok(Some(j["id"].as_str().filter(|i| is_drive_id(i)).ok_or_else(|| fail("failed", "Google Drive did not make the folder."))?.to_string()))
    }

    /// The backups in one server folder, newest first.
    pub fn backups(&self, folder_id: &str) -> Result<Vec<CloudBackup>, DriveError> {
        if !is_drive_id(folder_id) {
            return Err(fail("failed", "Invalid folder."));
        }
        let q = format!("'{folder_id}' in parents and trashed=false and appProperties has {{ key='vpKind' and value='backup' }}");
        let mut out: Vec<CloudBackup> = self
            .find(&q, "files(id,name,size,appProperties)")?
            .iter()
            .filter_map(|f| {
                let id = f["id"].as_str().filter(|i| is_drive_id(i))?;
                let name = f["name"].as_str()?;
                let (created_at, reason) = parse_backup_name(name)?;
                let size = f["size"].as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| f["size"].as_u64())?;
                let sha256 = f["appProperties"]["vpSha256"].as_str().filter(|h| is_sha256_hex(h))?;
                Some(CloudBackup { id: id.to_string(), name: name.to_string(), size, created_at, reason, sha256: sha256.to_string() })
            })
            .collect();
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.name.cmp(&a.name)));
        Ok(out)
    }

    pub fn delete(&self, file_id: &str) -> Result<(), DriveError> {
        if !is_drive_id(file_id) {
            return Err(fail("failed", "Invalid file."));
        }
        match self.inner.call("DELETE", &format!("{}/files/{file_id}", self.inner.endpoints.api), None) {
            Ok(_) => Ok(()),
            Err(e) if e.code == "not-found" => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Keeps the newest `keep` backups in a folder and deletes the rest. Returns the names removed.
    pub fn prune(&self, folder_id: &str, keep: usize) -> Result<Vec<String>, DriveError> {
        let all = self.backups(folder_id)?;
        let mut removed = Vec::new();
        for b in all.iter().skip(keep.max(1)) {
            self.delete(&b.id)?;
            removed.push(b.name.clone());
        }
        Ok(removed)
    }

    // ─── Upload ─────────────────────────────────────────────────────────────

    /// Uploads one backup zip into a server folder, in pieces that survive a dropped connection.
    /// `progress(done, total)`; `cancel` is checked between pieces.
    pub fn upload(&self, folder_id: &str, file: &Path, profile_id: &str, progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<CloudBackup, DriveError> {
        if !is_drive_id(folder_id) || !is_profile_id(profile_id) {
            return Err(fail("failed", "Invalid folder."));
        }
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let Some((created_at, reason)) = parse_backup_name(&name) else { return Err(fail("bad-data", "That is not one of VoxelPort's backups.")) };
        let mut f = File::open(file).map_err(|e| fail("failed", format!("Could not read the backup: {e}")))?;
        let size = f.metadata().map_err(|e| fail("failed", e.to_string()))?.len();
        if size == 0 {
            return Err(fail("bad-data", "The backup file is empty."));
        }
        let sha256 = {
            let mut h = Sha256::new();
            let mut buf = vec![0u8; 1024 * 1024];
            loop {
                let n = f.read(&mut buf).map_err(|e| fail("failed", format!("Could not read the backup: {e}")))?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            hex(&h.finalize())
        };

        // Start a resumable session.
        let meta = json!({
            "name": name,
            "parents": [folder_id],
            "mimeType": "application/zip",
            "appProperties": { "vpKind": "backup", "vpProfile": profile_id, "vpSha256": sha256 },
        });
        let start_url = format!("{}/files?uploadType=resumable&fields=id,name,size", self.inner.endpoints.upload);
        self.inner.endpoints.check(&start_url)?;
        let session = {
            let mut attempt = 0;
            loop {
                let token = self.inner.access_token()?;
                let r = answer(
                    self.inner
                        .agent(Duration::from_secs(60))
                        .post(&start_url)
                        .set("authorization", &format!("Bearer {token}"))
                        .set("content-type", "application/json; charset=UTF-8")
                        .set("x-upload-content-type", "application/zip")
                        .set("x-upload-content-length", &size.to_string())
                        .send_string(&meta.to_string()),
                );
                match r {
                    Ok(resp) if resp.status() == 200 => {
                        let loc = resp.header("location").unwrap_or("").to_string();
                        self.inner.endpoints.check(&loc)?;
                        break loc;
                    }
                    Ok(resp) if resp.status() == 401 && attempt == 0 => self.inner.expire_access(),
                    Ok(resp) if resp.status() >= 500 && attempt < RETRIES => {}
                    Ok(resp) => {
                        let status = resp.status();
                        return Err(error_of(status, &read_json(resp)));
                    }
                    Err(e) if attempt >= RETRIES => return Err(e),
                    Err(_) => {}
                }
                attempt += 1;
                std::thread::sleep(backoff(attempt));
            }
        };

        let mut offset: u64 = 0;
        let mut failures = 0u32;
        let mut buf = vec![0u8; CHUNK];
        progress(0, size);
        loop {
            if cancel.load(Ordering::SeqCst) {
                let _ = self.inner.agent(Duration::from_secs(15)).delete(&session).call();
                return Err(fail("cancelled", "The upload was stopped."));
            }
            let step: Result<Step, DriveError> = (|| {
                f.seek(SeekFrom::Start(offset)).map_err(|e| fail("failed", e.to_string()))?;
                let want = ((size - offset) as usize).min(CHUNK);
                f.read_exact(&mut buf[..want]).map_err(|e| fail("failed", format!("The backup changed while uploading: {e}")))?;
                let range = format!("bytes {}-{}/{}", offset, offset + want as u64 - 1, size);
                let resp = answer(self.inner.agent(Duration::from_secs(300)).put(&session).set("content-range", &range).send_bytes(&buf[..want]))?;
                Ok(step_of(resp))
            })();
            match step {
                Ok(Step::Done(j)) => {
                    progress(size, size);
                    let id = j["id"].as_str().filter(|i| is_drive_id(i)).ok_or_else(|| fail("failed", "Google Drive did not confirm the upload."))?;
                    return Ok(CloudBackup { id: id.to_string(), name, size, created_at, reason, sha256 });
                }
                Ok(Step::More(next)) => {
                    if next <= offset && next != 0 {
                        failures += 1;
                    } else {
                        failures = 0;
                    }
                    offset = next.min(size);
                    progress(offset, size);
                }
                Ok(Step::Gone) => return Err(fail("failed", "The upload session expired. It will be tried again with the next backup.")),
                Ok(Step::Refused(status, j)) => return Err(error_of(status, &j)),
                Ok(Step::Retry) | Err(DriveError { code: "network", .. }) => {
                    failures += 1;
                    if failures > RETRIES {
                        return Err(network());
                    }
                    std::thread::sleep(backoff(failures));
                    // Ask Google how much it has, and carry on from there.
                    let probe = answer(self.inner.agent(Duration::from_secs(60)).put(&session).set("content-range", &format!("bytes */{size}")).send_bytes(&[]));
                    match probe.map(step_of) {
                        Ok(Step::Done(j)) => {
                            progress(size, size);
                            let id = j["id"].as_str().filter(|i| is_drive_id(i)).ok_or_else(|| fail("failed", "Google Drive did not confirm the upload."))?;
                            return Ok(CloudBackup { id: id.to_string(), name, size, created_at, reason, sha256 });
                        }
                        Ok(Step::More(next)) => offset = next.min(size),
                        Ok(Step::Gone) => return Err(fail("failed", "The upload session expired. It will be tried again with the next backup.")),
                        _ => {}
                    }
                }
                Err(e) => return Err(e),
            }
            if failures > RETRIES {
                return Err(network());
            }
        }
    }

    // ─── Download ───────────────────────────────────────────────────────────

    /// Downloads a backup into `dir` under its own name. The file only appears there once its size and SHA-256 match what
    /// was recorded when it was uploaded. Refuses to replace a file that is already there.
    pub fn download(&self, backup: &CloudBackup, dir: &Path, progress: &dyn Fn(u64, u64), cancel: &AtomicBool) -> Result<PathBuf, DriveError> {
        if !is_drive_id(&backup.id) || parse_backup_name(&backup.name).is_none() || !is_sha256_hex(&backup.sha256) {
            return Err(fail("bad-data", "That is not one of VoxelPort's backups."));
        }
        let dest = dir.join(&backup.name);
        if dest.exists() {
            return Err(fail("failed", "A backup with that name is already on this PC."));
        }
        fs::create_dir_all(dir).map_err(|e| fail("failed", e.to_string()))?;
        let part = dir.join(format!(".{}.download", backup.name));
        let url = format!("{}/files/{}?alt=media", self.inner.endpoints.api, backup.id);
        self.inner.endpoints.check(&url)?;
        let mut attempt = 0;
        let resp = loop {
            let token = self.inner.access_token()?;
            let resp = answer(self.inner.agent(Duration::from_secs(60)).get(&url).set("authorization", &format!("Bearer {token}")).call())?;
            match resp.status() {
                200 => break resp,
                401 if attempt == 0 => self.inner.expire_access(),
                s => return Err(error_of(s, &read_json(resp))),
            }
            attempt += 1;
        };
        let result = (|| {
            let mut out = File::create(&part).map_err(|e| fail("failed", format!("Could not save the download: {e}")))?;
            let mut reader = resp.into_reader().take(backup.size + 1);
            let mut h = Sha256::new();
            let mut buf = vec![0u8; 1024 * 1024];
            let mut done: u64 = 0;
            progress(0, backup.size);
            loop {
                if cancel.load(Ordering::SeqCst) {
                    return Err(fail("cancelled", "The download was stopped."));
                }
                let n = reader.read(&mut buf).map_err(|_| network())?;
                if n == 0 {
                    break;
                }
                done += n as u64;
                if done > backup.size {
                    return Err(fail("bad-data", "The download is bigger than the backup that was uploaded, so it was not used."));
                }
                h.update(&buf[..n]);
                out.write_all(&buf[..n]).map_err(|e| fail("failed", format!("Could not save the download: {e}")))?;
                progress(done, backup.size);
            }
            out.sync_all().map_err(|e| fail("failed", e.to_string()))?;
            if done != backup.size || hex(&h.finalize()) != backup.sha256 {
                return Err(fail("bad-data", "The download does not match the backup that was uploaded, so it was not used."));
            }
            Ok(())
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
        if let Err(e) = fs::rename(&part, &dest) {
            let _ = fs::remove_file(&part);
            return Err(fail("failed", format!("Could not save the download: {e}")));
        }
        Ok(dest)
    }
}

enum Step {
    Done(Value),
    More(u64),
    Retry,
    Gone,
    Refused(u16, Value),
}

/// What one upload request's answer means.
fn step_of(resp: ureq::Response) -> Step {
    match resp.status() {
        200 | 201 => Step::Done(read_json(resp)),
        308 => {
            // "Range: bytes=0-1234" is what Google has so far; no header means nothing yet.
            let next = resp.header("range").and_then(|r| r.rsplit('-').next()).and_then(|n| n.trim().parse::<u64>().ok()).map(|last| last + 1).unwrap_or(0);
            Step::More(next)
        }
        404 | 410 => Step::Gone,
        s if s >= 500 || s == 429 => Step::Retry,
        s => Step::Refused(s, read_json(resp)),
    }
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(if cfg!(test) { 10 } else { 1000 * 2u64.pow(attempt.min(5)) })
}

impl Inner {
    fn agent(&self, read_timeout: Duration) -> ureq::Agent {
        ureq::AgentBuilder::new()
            .redirects(0)
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(read_timeout)
            .timeout_write(Duration::from_secs(300))
            .user_agent(&self.user_agent)
            .build()
    }

    fn load(&self) {
        let Ok(text) = fs::read_to_string(&self.file) else { return };
        let Ok(record) = serde_json::from_str::<Value>(&text) else { return };
        if !self.secrets.available() {
            return;
        }
        let refresh = record["enc"].as_str().and_then(|e| B64_STD.decode(e).ok()).and_then(|c| self.secrets.decrypt(&c));
        let mut s = self.state.lock().unwrap();
        if let Some(r) = refresh {
            s.refresh = Some(r);
            s.email = record["email"].as_str().filter(|e| e.len() < 320).map(str::to_string);
        }
    }

    /// Writes the refresh token only when the OS can encrypt it; otherwise it stays in memory for this run.
    fn save(&self) {
        let mut s = self.state.lock().unwrap();
        let Some(refresh) = s.refresh.clone() else { return };
        let enc = self.secrets.available().then(|| self.secrets.encrypt(&refresh)).flatten();
        let Some(enc) = enc else {
            s.memory_only = true;
            let _ = fs::remove_file(&self.file);
            return;
        };
        s.memory_only = false;
        let record = json!({ "enc": B64_STD.encode(enc), "email": s.email });
        drop(s);
        if let Some(dir) = self.file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = atomic_write(&self.file, record.to_string().as_bytes());
    }

    /// Clears the account here. Returns the refresh token so it can be revoked.
    fn forget(&self) -> Option<String> {
        let refresh = {
            let mut s = self.state.lock().unwrap();
            let r = s.refresh.take();
            *s = State::default();
            r
        };
        let _ = fs::remove_file(&self.file);
        refresh
    }

    fn expire_access(&self) {
        self.state.lock().unwrap().access = None;
    }

    fn access_token(&self) -> Result<String, DriveError> {
        let _one = self.token_lock.lock().unwrap();
        let now = (self.now)();
        let refresh = {
            let s = self.state.lock().unwrap();
            if let Some((t, exp)) = &s.access {
                if *exp - 60_000 > now {
                    return Ok(t.clone());
                }
            }
            s.refresh.clone().ok_or_else(|| fail("not-connected", "Connect Google Drive first."))?
        };
        let client = self.client.clone().ok_or_else(|| fail("unavailable", "This build of VoxelPort cannot connect to Google Drive."))?;
        self.endpoints.check(&self.endpoints.token)?;
        let resp = answer(self.agent(Duration::from_secs(30)).post(&self.endpoints.token).send_form(&[
            ("client_id", client.id.as_str()),
            ("client_secret", client.secret.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ]))?;
        let status = resp.status();
        let j = read_json(resp);
        if status == 400 || status == 401 {
            if j["error"].as_str() == Some("invalid_grant") {
                // The person removed VoxelPort's access in their Google account (or it expired): start over.
                self.forget();
                return Err(fail("auth", "Google Drive access was removed. Connect Google Drive again."));
            }
            return Err(fail("failed", format!("Google refused the sign-in ({status}).")));
        }
        if !(200..300).contains(&status) {
            return Err(network());
        }
        let token = j["access_token"].as_str().filter(|t| !t.is_empty() && t.len() < 4096).ok_or_else(network)?.to_string();
        let expires = j["expires_in"].as_i64().unwrap_or(3600).clamp(60, 86_400);
        self.state.lock().unwrap().access = Some((token.clone(), now + expires * 1000));
        Ok(token)
    }

    /// One JSON call to the Drive API, signed in. A rejected access token is refreshed once.
    fn call(&self, method: &str, url: &str, body: Option<&Value>) -> Result<Value, DriveError> {
        self.endpoints.check(url)?;
        for attempt in 0..=RETRIES {
            let token = self.access_token()?;
            let req = self.agent(Duration::from_secs(60)).request(method, url).set("authorization", &format!("Bearer {token}"));
            let r = match body {
                Some(b) => req.set("content-type", "application/json; charset=UTF-8").send_string(&b.to_string()),
                None => req.call(),
            };
            let resp = match answer(r) {
                Ok(resp) => resp,
                Err(e) if attempt >= 2 => return Err(e),
                Err(_) => {
                    std::thread::sleep(backoff(attempt + 1));
                    continue;
                }
            };
            let status = resp.status();
            match status {
                200..=299 => return Ok(read_json(resp)),
                401 if attempt == 0 => self.expire_access(),
                s if (s >= 500 || s == 429) && attempt < 2 => std::thread::sleep(backoff(attempt + 1)),
                s => return Err(error_of(s, &read_json(resp))),
            }
        }
        Err(network())
    }

    async fn run_flow(self: Arc<Self>, client: ClientId, cancel: Arc<Notify>) -> Result<Option<String>, DriveError> {
        let mut raw = [0u8; 32];
        getrandom::getrandom(&mut raw).map_err(|_| fail("failed", "No random source."))?;
        let verifier = B64.encode(raw);
        let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
        let mut st = [0u8; 16];
        getrandom::getrandom(&mut st).map_err(|_| fail("failed", "No random source."))?;
        let state = B64.encode(st);

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|_| fail("failed", "Could not open the browser sign-in."))?;
        let port = listener.local_addr().map_err(|_| fail("failed", "Could not open the browser sign-in."))?.port();
        let redirect = format!("http://127.0.0.1:{port}/");
        let auth = url::Url::parse_with_params(
            &self.auth_url(),
            &[
                ("client_id", client.id.as_str()),
                ("redirect_uri", redirect.as_str()),
                ("response_type", "code"),
                ("scope", SCOPE),
                ("code_challenge", challenge.as_str()),
                ("code_challenge_method", "S256"),
                ("state", state.as_str()),
                ("access_type", "offline"),
                ("prompt", "consent"),
            ],
        )
        .map_err(|_| fail("failed", "Could not open the browser sign-in."))?;
        *self.auth_page.lock().unwrap() = Some(auth.as_str().to_string());
        if !(self.open_external)(auth.as_str()) {
            return Err(fail("failed", "Could not open the browser."));
        }

        let (tx, mut rx) = mpsc::unbounded_channel::<Result<String, DriveError>>();
        let deadline = tokio::time::Instant::now() + self.sign_in_timeout;
        let outcome = loop {
            tokio::select! {
                accepted = listener.accept() => {
                    if let Ok((stream, _)) = accepted {
                        tokio::spawn(handle_connection(stream, state.clone(), tx.clone()));
                    }
                }
                Some(o) = rx.recv() => break o,
                _ = cancel.notified() => break Err(fail("cancelled", "Connecting Google Drive was cancelled.")),
                _ = tokio::time::sleep_until(deadline) => break Err(fail("cancelled", "Connecting Google Drive took too long. Try again.")),
            }
        };
        drop(listener);
        let code = outcome?;

        let me = self.clone();
        tokio::task::spawn_blocking(move || me.finish_sign_in(&client, &code, &verifier, &redirect)).await.map_err(|_| fail("failed", "Sign-in stopped."))?
    }

    fn auth_url(&self) -> String {
        self.endpoints.auth.clone()
    }

    fn finish_sign_in(&self, client: &ClientId, code: &str, verifier: &str, redirect: &str) -> Result<Option<String>, DriveError> {
        self.endpoints.check(&self.endpoints.token)?;
        let resp = answer(self.agent(Duration::from_secs(30)).post(&self.endpoints.token).send_form(&[
            ("code", code),
            ("client_id", client.id.as_str()),
            ("client_secret", client.secret.as_str()),
            ("redirect_uri", redirect),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier),
        ]))?;
        let status = resp.status();
        let j = read_json(resp);
        if !(200..300).contains(&status) {
            return Err(fail("failed", format!("Google refused the sign-in ({status}). Try again.")));
        }
        let granted = j["scope"].as_str().unwrap_or("").split(' ').any(|s| s == SCOPE);
        if !granted {
            return Err(fail("permission", "VoxelPort needs permission to keep its own files in your Drive. Try again and leave that box ticked."));
        }
        let refresh = j["refresh_token"].as_str().filter(|t| !t.is_empty() && t.len() < 4096).ok_or_else(|| fail("failed", "Google did not let VoxelPort stay connected. Try again."))?;
        let access = j["access_token"].as_str().filter(|t| !t.is_empty() && t.len() < 4096).ok_or_else(|| fail("failed", "Google refused the sign-in. Try again."))?;
        let expires = j["expires_in"].as_i64().unwrap_or(3600).clamp(60, 86_400);
        // Replacing a previous connection: revoke nothing here (it may be the same grant), just forget the old token.
        {
            let mut s = self.state.lock().unwrap();
            *s = State { refresh: Some(refresh.to_string()), access: Some((access.to_string(), (self.now)() + expires * 1000)), ..State::default() };
        }
        // Which account, so the screens can say where the backups go. Optional.
        let email = self
            .call("GET", &format!("{}/about?fields=user(emailAddress)", self.endpoints.api), None)
            .ok()
            .and_then(|a| a["user"]["emailAddress"].as_str().filter(|e| e.len() < 320 && e.contains('@')).map(str::to_string));
        self.state.lock().unwrap().email = email.clone();
        self.save();
        Ok(email)
    }
}

/// Answers one request on the loopback port. Only `GET /` with the right `state` is taken; anything else gets a 404.
async fn handle_connection(mut stream: TcpStream, expected_state: String, tx: mpsc::UnboundedSender<Result<String, DriveError>>) {
    let mut buf = Vec::with_capacity(2048);
    let read = async {
        let mut chunk = [0u8; 1024];
        while buf.len() < 16 * 1024 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
    };
    if tokio::time::timeout(Duration::from_secs(2), read).await.is_err() {
        return;
    }
    let head = String::from_utf8_lossy(&buf);
    let mut parts = head.lines().next().unwrap_or("").split(' ');
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let mut outcome: Option<Result<String, DriveError>> = None;
    if method == "GET" && path == "/" {
        let mut code = None;
        let mut error = None;
        let mut state_ok = false;
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            match k.as_ref() {
                "code" if v.len() <= 1024 => code = Some(v.into_owned()),
                "error" if v.len() <= 100 => error = Some(v.into_owned()),
                "state" => state_ok = v == expected_state.as_str(),
                _ => {}
            }
        }
        if state_ok {
            outcome = match (code, error) {
                (Some(c), None) if !c.is_empty() => Some(Ok(c)),
                (_, Some(e)) if e == "access_denied" => Some(Err(fail("denied", "Google Drive was not connected."))),
                (_, Some(_)) => Some(Err(fail("failed", "Google did not finish the sign-in. Try again."))),
                _ => None,
            };
        }
    }
    let response = match &outcome {
        Some(r) => {
            let page = if r.is_ok() { RETURN_PAGE } else { DENIED_PAGE };
            format!("HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{page}", page.len())
        }
        None => "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string(),
    };
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
    if let Some(o) = outcome {
        let _ = tx.send(o);
    }
}

#[cfg(test)]
mod tests;

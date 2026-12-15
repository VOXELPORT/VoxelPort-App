//! Cloud backups: copies of each server's world backups in the person's own Google Drive. The Drive work itself is in
//! `voxelport-core::gdrive`; this keeps the per-server setting, uploads new backups one at a time in the background, and
//! brings a cloud backup back down so the normal restore (which asks first and saves the current world) can put it back.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use tauri::{Emitter, Manager};
use voxelport_core::gdrive::{self, ClientId, CloudBackup, Drive, DriveError, DriveOptions, Endpoints};
use voxelport_core::{backups, bds, profiles};

use crate::{backupservice, discord, serverconfig, AppState};

const NOT_FOUND: &str = "Server profile not found.";
const KEEP_RANGE: (i64, i64) = (1, 10);
const DEFAULT_KEEP: i64 = 3;
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

pub struct Cloud {
    pub drive: Drive,
    /// (server id, backup name) waiting to be uploaded, oldest first.
    queue: Mutex<VecDeque<(String, String)>>,
    worker: AtomicBool,
    /// What is moving right now: (server id, "upload" | "download").
    active: Mutex<Option<(String, &'static str)>>,
    cancel: Arc<AtomicBool>,
    /// Server id -> why its last upload failed (cleared by the next good one).
    last_error: Mutex<std::collections::HashMap<String, String>>,
}

/// The Google OAuth client this build was made with (`VOXELPORT_GOOGLE_CLIENT_ID` / `_SECRET` at build time). A build without
/// one simply has no cloud backups. A development build may point everything at a local fake with `VOXELPORT_GDRIVE_API`.
pub fn new(data_dir: &std::path::Path, secrets: Arc<dyn voxelport_core::identity::SecretBox>) -> Cloud {
    let mut endpoints = Endpoints::google();
    let mut client = option_env!("VOXELPORT_GOOGLE_CLIENT_ID").map(|id| ClientId { id: id.to_string(), secret: option_env!("VOXELPORT_GOOGLE_CLIENT_SECRET").unwrap_or("").to_string() });
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("VOXELPORT_GDRIVE_API") {
        endpoints = Endpoints::local(base.trim_end_matches('/'));
        client = Some(ClientId { id: std::env::var("VOXELPORT_GOOGLE_CLIENT_ID").unwrap_or_else(|_| "cid".into()), secret: std::env::var("VOXELPORT_GOOGLE_CLIENT_SECRET").unwrap_or_else(|_| "csecret".into()) });
    }
    let drive = Drive::new(DriveOptions {
        endpoints,
        client,
        user_data_dir: data_dir.to_path_buf(),
        secrets,
        open_external: discord::opener(),
        now: voxelport_core::account::system_clock(),
        sign_in_timeout: gdrive::DEFAULT_SIGN_IN_TIMEOUT,
        user_agent: concat!("VoxelPort-Desktop/", env!("CARGO_PKG_VERSION")).to_string(),
    });
    Cloud { drive, queue: Mutex::new(VecDeque::new()), worker: AtomicBool::new(false), active: Mutex::new(None), cancel: Arc::new(AtomicBool::new(false)), last_error: Mutex::new(Default::default()) }
}

/// An upload or download is running or waiting: an automatic app update waits for it.
pub fn busy(state: &AppState) -> bool {
    state.cloud.active.lock().unwrap().is_some() || !state.cloud.queue.lock().unwrap().is_empty()
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn err(e: DriveError) -> Value {
    json!({ "ok": false, "error": e.message, "code": e.code })
}

fn kind_of(profile: &Value) -> &'static str {
    if bds::is_bedrock_server(profile["type"].as_str().unwrap_or_default()) { "bedrock" } else { "java" }
}

#[derive(Clone, Copy)]
struct Settings {
    enabled: bool,
    keep: i64,
}

fn settings_of(profile: &Value) -> Settings {
    let c = &profile["cloud"];
    Settings { enabled: c["enabled"].as_bool().unwrap_or(false), keep: c["keep"].as_i64().unwrap_or(DEFAULT_KEEP).clamp(KEEP_RANGE.0, KEEP_RANGE.1) }
}

fn settings_json(s: Settings) -> Value {
    json!({ "enabled": s.enabled, "keep": s.keep })
}

fn emit_state(state: &AppState) {
    let _ = state.app.emit("cloud:state", status(state));
}

fn emit(state: &AppState, payload: Value) {
    let _ = state.app.emit("cloud:progress", payload);
}

/// Blocking Drive work on a worker thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, DriveError> + Send + 'static) -> Result<T, DriveError> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|_| Err(DriveError { code: "failed", message: "Stopped unexpectedly.".into() }))
}

// ─── The account ────────────────────────────────────────────────────────────

pub fn status(state: &AppState) -> Value {
    let mut s = state.cloud.drive.status();
    s["busy"] = json!(busy(state));
    s
}

pub async fn connect(state: &AppState) -> Value {
    let out = match state.cloud.drive.connect().await {
        Ok(email) => json!({ "ok": true, "email": email }),
        Err(e) => err(e),
    };
    emit_state(state);
    out
}

pub fn cancel_connect(state: &AppState) -> Value {
    state.cloud.drive.cancel_connect();
    json!({ "ok": true })
}

/// Stops anything moving, forgets the account here and revokes VoxelPort's access. The backups stay in the person's Drive.
pub async fn disconnect(state: &AppState) -> Value {
    state.cloud.queue.lock().unwrap().clear();
    state.cloud.cancel.store(true, Ordering::SeqCst);
    let drive = state.cloud.drive.clone();
    let _ = tokio::task::spawn_blocking(move || drive.disconnect()).await;
    emit_state(state);
    json!({ "ok": true })
}

// ─── One server ─────────────────────────────────────────────────────────────

/// The Backups screen's cloud part: the setting, and the backups in this server's folder (or, with `from`, in another
/// server's folder of the same kind, to bring a world over from another PC).
pub async fn info(state: &AppState, args: &Value) -> Value {
    let id = str_arg(args, "id").unwrap_or_default().to_string();
    let Some(profile) = profiles::get(&state.data_dir, &id) else { return json!({ "ok": false, "error": NOT_FOUND }) };
    let settings = settings_of(&profile);
    let mut out = json!({
        "ok": true,
        "settings": settings_json(settings),
        "drive": state.cloud.drive.status(),
        "backups": [],
        "servers": [],
        "busy": busy(state),
        "active": state.cloud.active.lock().unwrap().as_ref().filter(|(p, _)| *p == id).map(|(_, what)| *what),
        "lastError": state.cloud.last_error.lock().unwrap().get(&id).cloned(),
        "running": serverconfig::is_running(state, &id),
    });
    if !state.cloud.drive.connected() {
        return out;
    }
    let (drive, kind, from) = (state.cloud.drive.clone(), kind_of(&profile), str_arg(args, "from").map(str::to_string));
    let listed = blocking(move || {
        let servers = drive.servers()?;
        let folder = match &from {
            Some(f) => servers.iter().find(|s| &s.folder_id == f && s.kind == kind).map(|s| s.folder_id.clone()),
            None => servers.iter().find(|s| s.profile_id == id).map(|s| s.folder_id.clone()),
        };
        let list = match folder {
            Some(f) => drive.backups(&f)?,
            None => Vec::new(),
        };
        Ok((servers, list))
    })
    .await;
    match listed {
        Ok((servers, list)) => {
            let pid = profile["id"].as_str().unwrap_or_default();
            out["servers"] = json!(servers.iter().filter(|s| s.kind == kind && s.profile_id != pid).map(|s| s.to_json()).collect::<Vec<_>>());
            out["backups"] = json!(list.iter().map(CloudBackup::to_json).collect::<Vec<_>>());
        }
        Err(e) => {
            out["error"] = json!(e.message);
            out["code"] = json!(e.code);
            if e.code == "auth" {
                out["drive"] = state.cloud.drive.status();
            }
        }
    }
    out
}

pub fn set_settings(state: &AppState, args: &Value) -> Value {
    let id = str_arg(args, "id").unwrap_or_default();
    let Some(profile) = profiles::get(&state.data_dir, id) else { return json!({ "ok": false, "error": NOT_FOUND }) };
    let mut s = settings_of(&profile);
    let was = s.enabled;
    let input = &args["settings"];
    if let Some(e) = input.get("enabled") {
        let Some(e) = e.as_bool() else { return json!({ "ok": false, "error": "Invalid setting." }) };
        s.enabled = e;
    }
    if let Some(k) = input.get("keep") {
        match k.as_i64() {
            Some(k) if (KEEP_RANGE.0..=KEEP_RANGE.1).contains(&k) => s.keep = k,
            _ => return json!({ "ok": false, "error": "Cloud backups to keep must be between 1 and 10." }),
        }
    }
    if s.enabled && !state.cloud.drive.connected() {
        return json!({ "ok": false, "error": "Connect Google Drive first.", "code": "not-connected" });
    }
    let mut c = Map::new();
    c.insert("cloud".into(), settings_json(s));
    if let Err(e) = profiles::update(&state.data_dir, id, &c) {
        return json!({ "ok": false, "error": e });
    }
    // Turning it on sends the newest backup straight away, so there is a cloud copy without waiting for the next one.
    if s.enabled && !was {
        upload_newest(state, id);
    }
    json!({ "ok": true, "settings": settings_json(s) })
}

fn upload_newest(state: &AppState, id: &str) -> bool {
    let Ok(dir) = backupservice::dir_for(state, id) else { return false };
    match backups::list_backups(&dir).first() {
        Some(newest) => {
            enqueue(state, id, &newest.name);
            true
        }
        None => false,
    }
}

pub fn upload_now(state: &AppState, args: &Value) -> Value {
    let id = str_arg(args, "id").unwrap_or_default();
    if profiles::get(&state.data_dir, id).is_none() {
        return json!({ "ok": false, "error": NOT_FOUND });
    }
    if !state.cloud.drive.connected() {
        return json!({ "ok": false, "error": "Connect Google Drive first.", "code": "not-connected" });
    }
    if !upload_newest(state, id) {
        return json!({ "ok": false, "error": "There is no backup on this PC yet. Press \"Back up now\" first." });
    }
    json!({ "ok": true })
}

/// A local backup was just made: copy it up if this server has cloud backups on.
pub fn after_backup(state: &AppState, id: &str, name: &str) {
    let Some(profile) = profiles::get(&state.data_dir, id) else { return };
    if settings_of(&profile).enabled && state.cloud.drive.connected() {
        enqueue(state, id, name);
    }
}

fn enqueue(state: &AppState, id: &str, name: &str) {
    {
        let mut q = state.cloud.queue.lock().unwrap();
        // Only the newest backup of a server matters: an older one still waiting is dropped.
        q.retain(|(p, _)| p != id);
        q.push_back((id.to_string(), name.to_string()));
    }
    if !state.cloud.worker.swap(true, Ordering::SeqCst) {
        let app = state.app.clone();
        tauri::async_runtime::spawn(async move { work(app).await });
    }
    emit_state(state);
}

async fn work(app: tauri::AppHandle) {
    let state = app.state::<AppState>();
    loop {
        let next = state.cloud.queue.lock().unwrap().pop_front();
        let Some((id, name)) = next else {
            state.cloud.worker.store(false, Ordering::SeqCst);
            // Something may have been queued between the last look and clearing the flag.
            if state.cloud.queue.lock().unwrap().is_empty() || state.cloud.worker.swap(true, Ordering::SeqCst) {
                break;
            }
            continue;
        };
        state.cloud.cancel.store(false, Ordering::SeqCst);
        *state.cloud.active.lock().unwrap() = Some((id.clone(), "upload"));
        emit_state(&state);
        let result = upload_one(&state, &id, &name).await;
        *state.cloud.active.lock().unwrap() = None;
        match result {
            Ok(Some(b)) => {
                state.cloud.last_error.lock().unwrap().remove(&id);
                emit(&state, json!({ "profileId": id, "phase": "uploaded", "backup": b.to_json() }));
            }
            Ok(None) => emit(&state, json!({ "profileId": id, "phase": "uploaded" })),
            Err(e) if e.code == "cancelled" => emit(&state, json!({ "profileId": id, "phase": "cancelled" })),
            Err(e) => {
                state.cloud.last_error.lock().unwrap().insert(id.clone(), e.message.clone());
                emit(&state, json!({ "profileId": id, "phase": "failed", "error": e.message, "code": e.code }));
            }
        }
    }
    emit_state(&state);
}

async fn upload_one(state: &AppState, id: &str, name: &str) -> Result<Option<CloudBackup>, DriveError> {
    let profile = profiles::get(&state.data_dir, id).ok_or(DriveError { code: "failed", message: NOT_FOUND.into() })?;
    let settings = settings_of(&profile);
    if !settings.enabled {
        return Ok(None);
    }
    let dir = backupservice::dir_for(state, id).map_err(|e| DriveError { code: "failed", message: e })?;
    let file: PathBuf = dir.join(name);
    if !file.is_file() {
        return Ok(None); // removed by the tidy-up before its turn came
    }
    let (drive, kind, pname, id2, app, cancel) = (state.cloud.drive.clone(), kind_of(&profile), profile["name"].as_str().unwrap_or("").to_string(), id.to_string(), state.app.clone(), state.cloud.cancel.clone());
    let name2 = name.to_string();
    blocking(move || {
        let folder = drive.server_folder(&id2, &pname, kind, true)?.ok_or(DriveError { code: "failed", message: "Could not make the folder in Google Drive.".into() })?;
        if drive.backups(&folder)?.iter().any(|b| b.name == name2) {
            drive.prune(&folder, settings.keep as usize)?;
            return Ok(None);
        }
        let last = Mutex::new(Instant::now() - PROGRESS_EVERY);
        let report = |done: u64, total: u64| {
            let mut l = last.lock().unwrap();
            if done != total && l.elapsed() < PROGRESS_EVERY {
                return;
            }
            *l = Instant::now();
            let _ = app.emit("cloud:progress", json!({ "profileId": id2, "phase": "uploading", "done": done, "total": total }));
        };
        let up = drive.upload(&folder, &file, &id2, &report, &cancel)?;
        drive.prune(&folder, settings.keep as usize)?;
        Ok(Some(up))
    })
    .await
}

/// Brings a cloud backup down into this server's backups and hands it to the normal restore, which asks first and saves the
/// current world before replacing it. `from` picks another server's folder (same kind), to move a world from another PC.
pub async fn restore(state: &AppState, args: &Value) -> Value {
    let id = str_arg(args, "id").unwrap_or_default().to_string();
    let file_id = str_arg(args, "fileId").unwrap_or_default().to_string();
    let from = str_arg(args, "from").map(str::to_string);
    let Some(profile) = profiles::get(&state.data_dir, &id) else { return json!({ "ok": false, "error": NOT_FOUND }) };
    if !state.cloud.drive.connected() {
        return json!({ "ok": false, "error": "Connect Google Drive first.", "code": "not-connected" });
    }
    if serverconfig::is_running(state, &id) {
        return json!({ "ok": false, "error": "Stop the server first. A running server would write over the restored world.", "code": "running" });
    }
    if backupservice::is_busy(state, &id) {
        return json!({ "ok": false, "error": "A backup or restore is already running for this server.", "code": "busy" });
    }
    {
        let mut a = state.cloud.active.lock().unwrap();
        if a.is_some() {
            return json!({ "ok": false, "error": "A cloud upload or download is running. Try again when it finishes.", "code": "busy" });
        }
        *a = Some((id.clone(), "download"));
    }
    state.cloud.cancel.store(false, Ordering::SeqCst);
    emit_state(state);
    let Ok(dir) = backupservice::dir_for(state, &id) else {
        *state.cloud.active.lock().unwrap() = None;
        return json!({ "ok": false, "error": "Invalid server id." });
    };
    let (drive, kind, id2, app, cancel, dir2) = (state.cloud.drive.clone(), kind_of(&profile), id.clone(), state.app.clone(), state.cloud.cancel.clone(), dir.clone());
    // The size and hash always come from the Drive listing of a folder this server may use, never from the page.
    let fetched = blocking(move || {
        let servers = drive.servers()?;
        let folder = match &from {
            Some(f) => servers.iter().find(|s| &s.folder_id == f && s.kind == kind),
            None => servers.iter().find(|s| s.profile_id == id2),
        }
        .ok_or(DriveError { code: "not-found", message: "That backup is not in your Google Drive any more.".into() })?;
        let b = drive.backups(&folder.folder_id)?.into_iter().find(|b| b.id == file_id).ok_or(DriveError { code: "not-found", message: "That backup is not in your Google Drive any more.".into() })?;
        // Already on this PC (the same backup, same size): use that copy.
        if backups::list_backups(&dir2).iter().any(|l| l.name == b.name && l.size == b.size) {
            return Ok(b.name);
        }
        if dir2.join(&b.name).exists() {
            return Err(DriveError { code: "failed", message: "A different backup with the same name is already on this PC.".into() });
        }
        let last = Mutex::new(Instant::now() - PROGRESS_EVERY);
        let report = |done: u64, total: u64| {
            let mut l = last.lock().unwrap();
            if done != total && l.elapsed() < PROGRESS_EVERY {
                return;
            }
            *l = Instant::now();
            let _ = app.emit("cloud:progress", json!({ "profileId": id2, "phase": "downloading", "done": done, "total": total }));
        };
        drive.download(&b, &dir2, &report, &cancel)?;
        Ok(b.name)
    })
    .await;
    *state.cloud.active.lock().unwrap() = None;
    emit_state(state);
    let name = match fetched {
        Ok(n) => n,
        Err(e) => {
            emit(state, json!({ "profileId": id, "phase": "failed", "error": e.message, "code": e.code }));
            return err(e);
        }
    };
    emit(state, json!({ "profileId": id, "phase": "downloaded", "name": name }));
    let mut out = backupservice::restore(state, &json!({ "id": id, "name": name })).await;
    out["name"] = json!(name);
    out
}

pub async fn delete(state: &AppState, args: &Value) -> Value {
    let id = str_arg(args, "id").unwrap_or_default().to_string();
    let file_id = str_arg(args, "fileId").unwrap_or_default().to_string();
    if profiles::get(&state.data_dir, &id).is_none() {
        return json!({ "ok": false, "error": NOT_FOUND });
    }
    let drive = state.cloud.drive.clone();
    // Only a backup in this server's own folder can be deleted from here.
    let r = blocking(move || {
        let servers = drive.servers()?;
        let folder = servers.iter().find(|s| s.profile_id == id).ok_or(DriveError { code: "not-found", message: "That backup is not in your Google Drive any more.".into() })?;
        if !drive.backups(&folder.folder_id)?.iter().any(|b| b.id == file_id) {
            return Err(DriveError { code: "not-found", message: "That backup is not in your Google Drive any more.".into() });
        }
        drive.delete(&file_id)
    })
    .await;
    match r {
        Ok(()) => json!({ "ok": true }),
        Err(e) => err(e),
    }
}

pub fn cancel(state: &AppState) -> Value {
    state.cloud.queue.lock().unwrap().clear();
    state.cloud.cancel.store(true, Ordering::SeqCst);
    json!({ "ok": true })
}

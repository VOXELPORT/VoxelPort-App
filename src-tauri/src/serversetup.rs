//! Creating, importing, listing, editing and removing servers: the shell's side of the `server:*` channels that are not
//! about a running process. The rules (downloads, checksums, folder checks, the profile store) are in `voxelport-core`
//! and are tested there; this file only connects them to the screens and the native dialogs.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use tauri::{Emitter, Manager};
use voxelport_core::bds::{self, InstallRequest};
use voxelport_core::mc_versions::{self, Endpoints};
use voxelport_core::net::Fetcher;
use voxelport_core::removal::{check_deletable, Refusal};
use voxelport_core::server_install::{self, InstallFiles, Phase};
use voxelport_core::profiles;

use crate::dialogs::{self, RemoveChoice};
use crate::discord::say;
use crate::{catalog, secrets, AppState};

// Mojang's Bedrock Dedicated Server is fetched as the Windows build, so that type exists only there (there is no macOS build at all).
#[cfg(windows)]
const KNOWN_TYPES: &[&str] = &["vanilla", "paper", "fabric", "forge", "neoforge", "bedrock-server"];
#[cfg(not(windows))]
const KNOWN_TYPES: &[&str] = &["vanilla", "paper", "fabric", "forge", "neoforge"];

/// The version services and the download client. A development build can point at a local test server
/// (`VOXELPORT_MC_API=http://127.0.0.1:<port>`); a release build always uses the real ones.
pub(crate) fn services() -> (Fetcher, Endpoints) {
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("VOXELPORT_MC_API") {
        let mut policy = voxelport_core::net::HostPolicy::exact(&["127.0.0.1"]);
        policy.https_only = false;
        let ep = Endpoints { vanilla_manifest: format!("{base}/mojang/version_manifest_v2.json"), paper_api: format!("{base}/paper"), fabric_meta: format!("{base}/fabric"), forge: format!("{base}/forge"), neoforge: format!("{base}/neoforge") };
        return (Fetcher::new(policy, "Server", mc_versions::USER_AGENT), ep);
    }
    (mc_versions::server_fetcher(), Endpoints::production())
}

/// Where the Bedrock Dedicated Server comes from. A development build can point at a local test server
/// (`VOXELPORT_BDS_API=http://127.0.0.1:<port>`, which serves `/api/links`); a release build always uses Mojang's.
pub(crate) fn bds_services() -> (Fetcher, bds::Endpoints) {
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("VOXELPORT_BDS_API") {
        let mut policy = voxelport_core::net::HostPolicy::exact(&["127.0.0.1"]);
        policy.https_only = false;
        return (Fetcher::new(policy, "Bedrock server", bds::USER_AGENT), bds::Endpoints { links_api: format!("{base}/api/links") });
    }
    (bds::fetcher(), bds::Endpoints::production())
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn int(v: &Value) -> Option<i64> {
    number(v).filter(|f| f.fract() == 0.0 && f.is_finite()).map(|f| f as i64)
}

pub async fn versions(ty: &str) -> Result<Value, String> {
    let ty = ty.to_string();
    let list = tokio::task::spawn_blocking(move || {
        if bds::is_bedrock_server(&ty) {
            let (f, ep) = bds_services();
            return bds::list_versions(&f, &ep);
        }
        let (f, ep) = services();
        mc_versions::list_versions(&f, &ep, &ty)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(json!(list))
}

fn servers_root(state: &AppState) -> PathBuf {
    state.data_dir.join("servers")
}

/// A new folder under the servers folder named for the time, for an install that was not given one.
pub fn fresh_server_dir(state: &AppState) -> PathBuf {
    servers_root(state).join(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0).to_string())
}

/// A fresh suggested folder per install, so two servers never collide unless the person chooses the same folder.
pub fn default_dir(state: &AppState) -> Value {
    let mut nonce = [0u8; 4];
    let _ = getrandom::getrandom(&mut nonce);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    json!(servers_root(state).join(format!("server-{ms}-{}", nonce.iter().map(|b| format!("{b:02x}")).collect::<String>())).to_string_lossy())
}

pub async fn choose_folder(state: &AppState) -> Value {
    let title = say(state, "Choose a folder for the server files", "Server files ke liye ek folder chuno");
    match dialogs::pick_folder(&state.app, title).await {
        Some(p) => json!(p.to_string_lossy()),
        None => Value::Null,
    }
}

pub fn detect_existing(args: &Value) -> Result<Value, String> {
    match str_arg(args, "dir") {
        Some(d) if Path::new(d).is_absolute() => Ok(server_install::detect_existing_server(Path::new(d))),
        _ => Err("Invalid folder.".into()),
    }
}

/// Adopts a folder that already holds a server. Nothing is installed, downloaded or overwritten: only a profile is
/// recorded that points at the folder as it is.
pub fn import(state: &AppState, args: &Value) -> Result<Value, String> {
    let dir = str_arg(args, "serverDir").filter(|d| Path::new(d).is_absolute() && Path::new(d).exists()).ok_or("Choose a valid existing server folder.")?;
    let port = int(&args["port"]).filter(|p| (1..=65535).contains(p)).ok_or("Enter a valid server port (1–65535).")?;
    let min_ram = int(&args["minRamMb"]).filter(|n| *n != 0).unwrap_or(1024);
    let max_ram = int(&args["maxRamMb"]).filter(|n| *n != 0).unwrap_or(min_ram);
    let ty = str_arg(args, "type").filter(|t| KNOWN_TYPES.contains(t)).ok_or("Unknown server type.")?;
    let version = str_arg(args, "version").filter(|v| !v.is_empty()).unwrap_or("unknown");
    let profile = profiles::create(&state.data_dir, &json!({ "name": args["name"], "type": ty, "version": version, "serverDir": dir, "port": port, "minRamMb": min_ram, "maxRamMb": max_ram }))?;
    Ok(json!({ "ok": true, "profile": profile }))
}

fn progress(app: &tauri::AppHandle, payload: Value) {
    let _ = app.emit("install:progress", payload);
}

/// Installs a Bedrock Dedicated Server: Mojang's archive is downloaded and unpacked, the port and name are set, and the profile is
/// recorded. There is no Java, no RAM setting and no template for it.
async fn install_bedrock_server(state: &AppState, args: &Value) -> Result<Value, String> {
    let port = match args.get("port") {
        None | Some(Value::Null) => bds::DEFAULT_PORT,
        Some(p) => int(p).filter(|p| (1..=65535).contains(p)).ok_or("Enter a valid server port (1–65535).")?,
    };
    let dir: PathBuf = match args.get("serverDir") {
        None | Some(Value::Null) => fresh_server_dir(state),
        Some(Value::String(s)) if Path::new(s).is_absolute() => PathBuf::from(s),
        Some(_) => return Err("Invalid server folder.".into()),
    };
    let name = str_arg(args, "name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Bedrock server").chars().take(60).collect::<String>();
    let (app, dir2, name2) = (state.app.clone(), dir.clone(), name.clone());
    let release = tokio::task::spawn_blocking(move || {
        let (f, ep) = bds_services();
        bds::install_server_files(&InstallRequest { dir: &dir2, port, server_name: &name2 }, &f, &ep, &|p| {
            progress(&app, match p {
                Phase::Resolving => json!({ "phase": "resolving" }),
                Phase::Downloading { received, total } => json!({ "phase": "downloading", "received": received, "total": total }),
                Phase::Verifying => json!({ "phase": "verifying" }),
            })
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    // A Bedrock server uses no Java memory setting; the profile still stores one (the store requires it), and nothing reads it.
    let profile = profiles::create(&state.data_dir, &json!({ "name": name, "type": bds::TYPE_ID, "version": release.version, "serverDir": dir.to_string_lossy(), "port": port, "minRamMb": 1024, "maxRamMb": 1024 }))?;
    progress(&state.app, json!({ "phase": "done" }));
    Ok(json!({ "ok": true, "profile": profile, "warning": Value::Null }))
}

/// Installs a new server: the jar is downloaded and checked, the files are written, and the profile is recorded.
pub async fn install(state: &AppState, args: &Value) -> Result<Value, String> {
    if str_arg(args, "type") == Some(bds::TYPE_ID) {
        return install_bedrock_server(state, args).await;
    }
    let template_id = str_arg(args, "templateId").filter(|t| !t.is_empty());
    let template = match template_id {
        Some(id) => Some((id, catalog::template_properties(id).ok_or("Unknown template.")?)),
        None => None,
    };
    let template_meta = template_id.and_then(|id| catalog::templates().as_array().and_then(|a| a.iter().find(|t| t["id"] == id).cloned()));
    let cracked = template_meta.as_ref().is_some_and(|t| t["cracked"] == true);
    let bedrock = template_meta.as_ref().is_some_and(|t| t["bedrock"] == true);
    // A cracked server turns off Minecraft's account check, so it only happens after the person has seen the risks and said
    // yes (the backend insists, not just the dialog).
    if cracked && args["crackedConfirmed"] != true {
        return Err("Confirm that you want to allow cracked players first.".into());
    }
    let port = int(&args["port"]).filter(|p| (1..=65535).contains(p)).ok_or("Enter a valid server port (1–65535).")?;
    let (min_ram, max_ram) = (int(&args["minRamMb"]), int(&args["maxRamMb"]));
    let (Some(min_ram), Some(max_ram)) = (min_ram, max_ram) else { return Err("Invalid RAM allocation.".into()) };
    if min_ram < 256 || max_ram < min_ram || max_ram > 131_072 {
        return Err("Invalid RAM allocation.".into());
    }
    let dir: PathBuf = match args.get("serverDir") {
        None | Some(Value::Null) => fresh_server_dir(state),
        Some(Value::String(s)) if Path::new(s).is_absolute() => PathBuf::from(s),
        Some(_) => return Err("Invalid server folder.".into()),
    };
    let ty = str_arg(args, "type").filter(|t| KNOWN_TYPES.contains(t)).ok_or("Unknown server type.")?.to_string();
    let version = str_arg(args, "version").unwrap_or_default().to_string();

    let app = state.app.clone();
    let java = crate::javasetup::installer_java(state, &ty, &version).await?;
    let (dir2, ty2, version2) = (dir.clone(), ty.clone(), version.clone());
    let props = template.as_ref().map(|(_, p)| p.clone()).unwrap_or_default();
    let resolved = tokio::task::spawn_blocking(move || {
        let (f, ep) = services();
        let req = InstallFiles { dir: &dir2, server_type: &ty2, version: &version2, port, properties: &props };
        server_install::install_with_java(&req, &f, &ep, &java, None, &|p| {
            progress(&app, match p {
                Phase::Resolving => json!({ "phase": "resolving" }),
                Phase::Downloading { received, total } => json!({ "phase": "downloading", "received": received, "total": total }),
                Phase::Verifying => json!({ "phase": "verifying" }),
            })
        })
    })
    .await
    .map_err(|e| e.to_string())??;

    let label = template_meta.as_ref().and_then(|t| t["label"].as_str().map(str::to_string));
    let default_name = label.unwrap_or_else(|| format!("{}{} server", ty[..1].to_uppercase(), &ty[1..]));
    let name = str_arg(args, "name").filter(|n| !n.is_empty()).map(str::to_string).unwrap_or(default_name);
    let profile = profiles::create(
        &state.data_dir,
        &json!({ "name": name, "type": ty, "version": version, "serverDir": dir.to_string_lossy(), "port": port, "minRamMb": min_ram, "maxRamMb": max_ram, "build": resolved.build, "template": template_id }),
    )?;

    // A Bedrock template adds Geyser and Floodgate once the server itself is in place. If that cannot be done (offline, no Geyser
    // build for this Minecraft version) the server is still complete and works for Java players; it says so, and Bedrock can be turned
    // on later in Settings.
    let mut warnings: Vec<String> = Vec::new();
    let mut profile = profile;
    if bedrock && crate::addonsetup::bedrock_supported(&ty) {
        progress(&state.app, json!({ "phase": "bedrock" }));
        let (bdir, bty, bver) = (dir.clone(), ty.clone(), version.clone());
        let done = tokio::task::spawn_blocking(move || crate::addonsetup::install_bedrock_files(&bdir, &bty, &bver)).await.map_err(|e| e.to_string())?;
        match done {
            Ok(()) => {
                let mut change = Map::new();
                change.insert("bedrock".into(), json!(true));
                if let Some(id) = profile["id"].as_str() {
                    if let Ok(updated) = profiles::update(&state.data_dir, id, &change) {
                        profile = updated;
                    }
                }
            }
            Err(e) => warnings.push(format!("Bedrock support couldn't be added ({e}). You can turn it on later in Settings.")),
        }
    }
    // A cracked template: login plugin first, then offline mode (only if the plugin is really there), then skins. A download
    // problem is a warning and leaves the server on normal Minecraft accounts.
    let mut cracked_warnings: Vec<String> = Vec::new();
    if cracked {
        progress(&state.app, json!({ "phase": "cracked" }));
        let (cdir, cty, cver) = (dir.clone(), ty.clone(), version.clone());
        let setup = tokio::task::spawn_blocking(move || {
            let (f, api) = crate::serverconfig::modrinth();
            voxelport_core::cracked::set_up_cracked_server(&voxelport_core::cracked::Modrinth { fetcher: &f, api: &api }, &cdir, &cty, &cver, &|_, _| {})
        })
        .await
        .map_err(|e| e.to_string())?;
        cracked_warnings = setup.warnings;
    }
    progress(&state.app, json!({ "phase": "done" }));
    let all: Vec<String> = warnings.into_iter().chain(cracked_warnings).collect();
    Ok(json!({ "ok": true, "profile": profile, "warning": if all.is_empty() { Value::Null } else { json!(all.join(" ")) } }))
}

/// Name, port and RAM are the only things the screens may change here. A new port is also written into the server's
/// own `server.properties` (only that line), best effort: an imported folder may not have one yet.
pub fn update_profile(state: &AppState, args: &Value) -> Result<Value, String> {
    let id = str_arg(args, "id").unwrap_or_default();
    let changes = args.get("changes").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut safe = Map::new();
    if let Some(n) = changes.get("name").filter(|n| n.is_string()) {
        safe.insert("name".into(), n.clone());
    }
    for k in ["port", "minRamMb", "maxRamMb"] {
        if let Some(v) = changes.get(k).filter(|v| !v.is_null()) {
            safe.insert(k.into(), v.clone());
        }
    }
    let updated = profiles::update(&state.data_dir, id, &safe)?;
    if safe.contains_key("port") {
        if let (Some(dir), Some(port)) = (updated["serverDir"].as_str(), updated["port"].as_i64()) {
            let mut lines = vec![("server-port".to_string(), port.to_string())];
            if bds::is_bedrock_server(updated["type"].as_str().unwrap_or_default()) {
                lines.push(("server-portv6".to_string(), bds::port_v6_for(port).to_string()));
            }
            let _ = server_install::update_server_properties_safely(Path::new(dir), &lines);
        }
    }
    Ok(updated)
}

/// "Delete server": asks first, then (if the person says so and the folder is clearly the server's own) moves the whole
/// folder to the Recycle Bin, and forgets the server. A folder that is not clearly a server's own (home, Desktop, a folder
/// shared with another saved server...) is never deleted: the server is then only taken off the list.
pub async fn delete_profile(state: &AppState, args: &Value) -> Value {
    let id = str_arg(args, "id").unwrap_or_default();
    if state.active_profile.lock().unwrap().as_deref() == Some(id) || state.tunnels.public_profile().as_deref() == Some(id) {
        return json!({ "ok": false, "error": "Stop and un-publish this server before removing it." });
    }
    let Some(profile) = profiles::get(&state.data_dir, id) else { return json!({ "ok": false, "error": "Server profile not found." }) };
    let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());

    let p = state.app.path();
    let keep: Vec<PathBuf> = [p.home_dir(), p.desktop_dir(), p.document_dir(), p.download_dir(), p.data_dir(), p.app_data_dir(), p.temp_dir()].into_iter().flatten().chain([state.data_dir.clone()]).collect();
    let others: Vec<PathBuf> = profiles::list(&state.data_dir).iter().filter(|o| o["id"] != id).filter_map(|o| o["serverDir"].as_str().map(PathBuf::from)).collect();
    let check = check_deletable(&dir, &keep, &others);
    let folder_gone = check == Err(Refusal::Missing);
    let can_delete = check.is_ok();

    let name = profile["name"].as_str().unwrap_or("").to_string();
    let dir_text = dir.to_string_lossy().into_owned();
    let why = match check {
        Ok(()) => String::new(),
        Err(Refusal::TooBroad) => say(state, "This folder is too broad to delete safely.", "Ye folder itna bada hai ki safely delete nahi ho sakta."),
        Err(Refusal::Protected) => say(state, "This folder holds your personal or VoxelPort folders, so it will not be deleted.", "Is folder mein tumhare personal ya VoxelPort ke folders hain, isliye ye delete nahi hoga."),
        Err(Refusal::Shared) => say(state, "Another saved server uses this folder, so it will not be deleted.", "Koi aur saved server ye folder use karta hai, isliye ye delete nahi hoga."),
        Err(Refusal::NotAServer) => say(state, "This does not look like a Minecraft server folder, so it will not be deleted.", "Ye Minecraft server ka folder nahi lagta, isliye delete nahi hoga."),
        Err(Refusal::Missing) => say(state, "The folder is already gone.", "Folder pehle se nahi hai."),
        Err(Refusal::NotAFolder) => say(state, "The saved location is not a folder.", "Saved location folder nahi hai."),
    };
    let detail = if can_delete {
        say(
            state,
            &format!("Delete server and files moves this whole folder to the Recycle Bin: the world, plugins, mods and settings.\n\n{dir_text}\n\nYou can restore it from the Recycle Bin until you empty it. Backups made by VoxelPort are kept."),
            &format!("Server aur files delete karo se ye poora folder Recycle Bin mein chala jayega: world, plugins, mods aur settings.\n\n{dir_text}\n\nRecycle Bin khaali karne tak tum ise wapas la sakte ho. VoxelPort ke banaye backups bache rahenge."),
        )
    } else {
        say(state, &format!("{why}\n\nOnly the entry in VoxelPort is removed; no files are touched."), &format!("{why}\n\nSirf VoxelPort ki entry hatayi jayegi; koi file nahi chhuyi jayegi."))
    };
    let labels = if can_delete {
        [say(state, "Cancel", "Cancel"), say(state, "Only remove from the list", "Sirf list se hatao"), say(state, "Delete server and files", "Server aur files delete karo")]
    } else {
        [say(state, "Cancel", "Cancel"), say(state, "Remove from the list", "List se hatao"), String::new()]
    };
    let title = say(state, &format!("Delete \"{name}\"?"), &format!("\"{name}\" delete karna hai?"));

    let choice = dialogs::confirm_removal(&state.app, title, detail, can_delete, labels).await;
    if choice == RemoveChoice::Cancel {
        return json!({ "ok": false, "cancelled": true });
    }
    let delete_files = can_delete && choice == RemoveChoice::DeleteFiles;
    if delete_files && !dialogs::move_to_recycle_bin(&dir) {
        return json!({ "ok": false, "error": "Could not move the server folder to the Recycle Bin. Nothing was removed." });
    }
    let removed = profiles::delete(&state.data_dir, id);
    json!({ "ok": removed, "deletedFiles": delete_files, "folderGone": folder_gone })
}

/// Opens a saved server's folder in the file manager. The folder comes from the saved profile, never from the page.
pub fn open_folder(state: &AppState, args: &Value) -> Value {
    if let Some(profile) = str_arg(args, "id").and_then(|id| profiles::get(&state.data_dir, id)) {
        if let Some(dir) = profile["serverDir"].as_str().filter(|d| Path::new(d).is_dir()) {
            secrets::open_url(dir);
        }
    }
    json!({ "ok": true })
}

/// Changes an existing server's Minecraft version: backs the server up first, downloads and verifies the new jar, swaps it in,
/// updates the stored version and build, and warns about things that may now be incompatible. The server must be stopped. The
/// world and configs are left untouched; only `server.jar` is replaced, and only after the new jar is confirmed to be the
/// requested version.
pub async fn change_version(state: &AppState, args: &Value) -> Value {
    let fail = |e: String| json!({ "ok": false, "error": e });
    let id = str_arg(args, "id").unwrap_or_default().to_string();
    let Some(profile) = profiles::get(&state.data_dir, &id) else { return fail("Server profile not found.".into()) };
    if bds::is_bedrock_server(profile["type"].as_str().unwrap_or_default()) {
        return update_bedrock(state, &id, &profile, str_arg(args, "version")).await;
    }
    let version = match str_arg(args, "version").map(str::trim) {
        Some(v) if !v.is_empty() => v.to_string(),
        _ => return fail("Choose a Minecraft version.".into()),
    };
    if profile["version"] == version.as_str() {
        return fail(format!("This server is already on Minecraft {version}."));
    }
    if crate::serverconfig::is_running(state, &id) {
        return fail("Stop the server before changing its Minecraft version.".into());
    }
    if crate::backupservice::is_busy(state, &id) {
        return fail("A backup or restore is running for this server. Try again in a moment.".into());
    }
    let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());
    let ty = profile["type"].as_str().unwrap_or("").to_string();

    if matches!(ty.as_str(), "forge" | "neoforge") {
        return fail("To change Forge or NeoForge versions, create a new server and copy your world after checking mod compatibility.".into());
    }
    // 1. Back up first, so nothing is lost if the switch goes wrong (never skipped).
    progress(&state.app, json!({ "phase": "backing-up" }));
    let backup = crate::backupservice::create(state, &id, "manual").await;
    if backup["ok"] == false {
        return fail(format!("Couldn't back the server up first, so nothing was changed ({}).", backup["error"].as_str().unwrap_or("backup failed")));
    }

    // 2. Resolve and download the new version to a side path, then verify it before swapping.
    progress(&state.app, json!({ "phase": "resolving" }));
    let (ty2, version2) = (ty.clone(), version.clone());
    let resolved = tokio::task::spawn_blocking(move || {
        let (f, ep) = services();
        mc_versions::resolve_download(&f, &ep, &ty2, &version2)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let resolved = match resolved {
        Ok(r) => r,
        Err(e) => return fail(format!("Minecraft {version} isn't available for {ty}: {e}. The server is unchanged.")),
    };
    let staged = dir.join(".server.jar.new");
    progress(&state.app, json!({ "phase": "downloading", "received": 0, "total": 0 }));
    let (url, checksum, app, staged2) = (resolved.url.clone(), resolved.checksum.clone(), state.app.clone(), staged.clone());
    let downloaded = tokio::task::spawn_blocking(move || {
        let (f, _) = services();
        f.download(&url, &staged2, server_install::MAX_SERVER_JAR_BYTES, checksum.as_ref(), 0, &|received, total| progress(&app, json!({ "phase": "downloading", "received": received, "total": total })))
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    if let Err(e) = downloaded {
        let _ = std::fs::remove_file(&staged);
        return fail(format!("Download failed: {e}. The server is unchanged."));
    }

    progress(&state.app, json!({ "phase": "verifying" }));
    let in_jar = server_install::read_jar_minecraft_version(&staged).ok().flatten();
    if in_jar.as_deref().is_some_and(|v| v != version) || (in_jar.is_none() && ty != "fabric") {
        let _ = std::fs::remove_file(&staged);
        let got = match &in_jar {
            Some(v) => format!("Minecraft {v}"),
            None => format!("an unverifiable {ty} jar"),
        };
        return fail(format!("Downloaded {got}, not the {version} you selected. The server is unchanged."));
    }

    // 3. Swap the verified jar in and record the new version and build (a build that no longer applies is removed).
    if let Err(e) = std::fs::rename(&staged, dir.join("server.jar")) {
        let _ = std::fs::remove_file(&staged);
        return fail(format!("Could not put the new server jar in place: {e}. The server is unchanged."));
    }
    let mut changes = Map::new();
    changes.insert("version".into(), json!(version));
    changes.insert("build".into(), resolved.build.map(Value::from).unwrap_or(Value::Null));
    let updated = match profiles::update(&state.data_dir, &id, &changes) {
        Ok(u) => u,
        Err(e) => return fail(e),
    };

    // 4. Warn about things that may need attention after a version change.
    let mut warnings: Vec<String> = Vec::new();
    if profile["bedrock"] == true {
        warnings.push("This server has Bedrock support (Geyser): re-enable it in Settings so Geyser matches the new version.".into());
    }
    warnings.push(if ty == "fabric" { format!("Check that your mods support Minecraft {version}.") } else { format!("Check that your plugins support Minecraft {version}.") });
    progress(&state.app, json!({ "phase": "done" }));
    json!({ "ok": true, "profile": updated, "warning": warnings.join(" ") })
}

/// "Update" for a Bedrock Dedicated Server: only the current release exists, so this moves the server to it. A backup comes first and is never
/// skipped; the world, settings, allow-list and permissions stay (see `bds::update_server_files`).
async fn update_bedrock(state: &AppState, id: &str, profile: &Value, wanted: Option<&str>) -> Value {
    let fail = |e: String| json!({ "ok": false, "error": e });
    if crate::serverconfig::is_running(state, id) {
        return fail("Stop the server before updating it.".into());
    }
    if crate::backupservice::is_busy(state, id) {
        return fail("A backup or restore is running for this server. Try again in a moment.".into());
    }
    let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());
    // The current release, so the screen can say what it would do and a stale choice is caught.
    progress(&state.app, json!({ "phase": "resolving" }));
    let latest = tokio::task::spawn_blocking(|| {
        let (f, ep) = bds_services();
        bds::latest_release(&f, &ep)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let latest = match latest {
        Ok(r) => r,
        Err(e) => return fail(format!("Could not find the current Bedrock server: {e}. The server is unchanged.")),
    };
    if let Some(w) = wanted.map(str::trim).filter(|w| !w.is_empty() && *w != latest.version) {
        return fail(format!("Only the current Bedrock server ({}) can be installed, not {w}.", latest.version));
    }
    if profile["version"] == latest.version.as_str() {
        return fail(format!("This server is already on the current Bedrock server ({}).", latest.version));
    }

    // 1. Back up first, so nothing is lost if the update goes wrong (never skipped).
    progress(&state.app, json!({ "phase": "backing-up" }));
    let backup = crate::backupservice::create(state, id, "manual").await;
    if backup["ok"] == false {
        return fail(format!("Couldn't back the server up first, so nothing was changed ({}).", backup["error"].as_str().unwrap_or("backup failed")));
    }

    // 2. Download, check and copy it in.
    let app = state.app.clone();
    let updated = tokio::task::spawn_blocking(move || {
        let (f, ep) = bds_services();
        bds::update_server_files(&dir, &f, &ep, &|p| match p {
            Phase::Resolving => progress(&app, json!({ "phase": "resolving" })),
            Phase::Downloading { received, total } => progress(&app, json!({ "phase": "downloading", "received": received, "total": total })),
            Phase::Verifying => progress(&app, json!({ "phase": "verifying" })),
        })
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let release = match updated {
        Ok(r) => r,
        Err(e) => return fail(format!("{e} If the server no longer starts, restore the backup that was just made on the Backups screen.")),
    };

    // 3. Record the new version.
    let mut changes = Map::new();
    changes.insert("version".into(), json!(release.version));
    let profile = match profiles::update(&state.data_dir, id, &changes) {
        Ok(u) => u,
        Err(e) => return fail(e),
    };
    progress(&state.app, json!({ "phase": "done" }));
    json!({ "ok": true, "profile": profile, "warning": "Bedrock players need the same version as the server: anyone who cannot join should update Minecraft on their device." })
}

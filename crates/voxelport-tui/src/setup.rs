//! Installing a new server and getting a server ready to start, using the same code as the window app.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use voxelport_core::java::{self, Progress, Source};
use voxelport_core::mc_versions::{self, Endpoints};
use voxelport_core::server_install::{self, InstallFiles, Phase};
use voxelport_core::server_process::StartConfig;
use voxelport_core::{bds, profiles};

const FIRST_PORT: u64 = 25565;

/// Changes the memory a server starts with.
pub fn set_ram(data: &Path, id: &str, ram_mb: u32) -> Result<(), String> {
    let mut change = serde_json::Map::new();
    change.insert("minRamMb".into(), ram_mb.min(1024).into());
    change.insert("maxRamMb".into(), ram_mb.into());
    profiles::update(data, id, &change).map(|_| ())
}

pub enum Launch {
    Java(StartConfig),
    Bedrock(PathBuf),
}

pub fn versions(kind: &str) -> Result<Vec<String>, String> {
    mc_versions::list_versions(&mc_versions::server_fetcher(), &Endpoints::production(), kind)
}

/// The first port from 25565 that no other server on the list uses.
fn free_port(data: &Path) -> u64 {
    let used: Vec<u64> = profiles::list(data).iter().filter_map(|p| p["port"].as_u64()).collect();
    (FIRST_PORT..65535).find(|p| !used.contains(p)).unwrap_or(FIRST_PORT)
}

/// Downloads and sets up a server. The caller has had the person accept the EULA. Blocking.
pub fn install(data: &Path, kind: &str, version: &str, name: &str, ram_mb: u32, say: &dyn Fn(String)) -> Result<String, String> {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = data.join("servers").join(ms.to_string());
    let port = free_port(data);
    let request = InstallFiles { dir: &dir, server_type: kind, version, port: port as i64, properties: &[] };
    let shown = AtomicU64::new(u64::MAX);
    let resolved = server_install::install_server_files(&request, &mc_versions::server_fetcher(), &Endpoints::production(), &|phase| match phase {
        Phase::Resolving => say("Finding the download…".into()),
        Phase::Downloading { received, total } => {
            // One line per megabyte is plenty.
            let mb = received >> 20;
            if shown.swap(mb, Ordering::Relaxed) != mb {
                say(format!("Downloading the server: {mb} of {} MB", total >> 20));
            }
        }
        Phase::Verifying => say("Checking the download…".into()),
    })?;
    let profile = profiles::create(
        data,
        &serde_json::json!({ "name": name, "type": kind, "version": version, "serverDir": dir.to_string_lossy(), "port": port, "minRamMb": ram_mb.min(1024), "maxRamMb": ram_mb, "build": resolved.build }),
    )?;
    Ok(profile["name"].as_str().unwrap_or(name).to_string())
}

/// Everything a start needs, installing the right Java first when none is new enough.
pub async fn prepare(data: &Path, id: &str, say: impl Fn(String) + Send + Sync + 'static) -> Result<Launch, String> {
    let profile = profiles::get(data, id).ok_or("Server profile not found.")?;
    let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());
    if bds::is_bedrock_server(profile["type"].as_str().unwrap_or_default()) {
        return Ok(Launch::Bedrock(dir));
    }
    let version = profile["version"].as_str().filter(|v| *v != "unknown");
    let min = profile["javaMajor"].as_u64().unwrap_or(0) as u32;
    let mut found = java::resolve(data, version, min).await;
    if !found.satisfied {
        let (major, owned) = (found.required, data.to_path_buf());
        say(format!("This server needs Java {major}. Downloading it…"));
        tokio::task::spawn_blocking(move || {
            let shown = AtomicU64::new(u64::MAX);
            java::install_java(&owned, major, &Source::adoptium(), &|p| {
                if let Progress::Download { received, total } = p {
                    let tenth = u64::from(received) * 10 / u64::from(total).max(1);
                    if shown.swap(tenth, Ordering::Relaxed) != tenth {
                        say(format!("Java {major}: {}0%", tenth.min(10)));
                    }
                }
            })
            .map(|_| ())
        })
        .await
        .map_err(|e| e.to_string())??;
        found = java::resolve(data, version, min).await;
        if !found.satisfied {
            return Err(format!("Java {} was downloaded but did not start.", found.required));
        }
    }
    let ram = |k: &str, or: u32| profile[k].as_u64().map_or(or, |v| v as u32);
    let mut cfg = StartConfig::new(dir, ram("minRamMb", 1024), ram("maxRamMb", 2048));
    cfg.java_path = found.java_path;
    Ok(Launch::Java(cfg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_memory_is_saved() {
        let data = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let p = profiles::create(data.path(), &serde_json::json!({ "name": "a", "type": "paper", "version": "26.3", "serverDir": dir.path().to_string_lossy(), "port": 25565, "minRamMb": 1024, "maxRamMb": 2048 })).unwrap();
        let id = p["id"].as_str().unwrap();
        set_ram(data.path(), id, 6144).unwrap();
        let saved = profiles::get(data.path(), id).unwrap();
        assert_eq!((saved["minRamMb"].as_u64(), saved["maxRamMb"].as_u64()), (Some(1024), Some(6144)));
    }

    #[test]
    fn a_new_server_gets_a_port_no_other_server_uses() {
        let data = tempfile::tempdir().unwrap();
        assert_eq!(free_port(data.path()), 25565);
        let dir = tempfile::tempdir().unwrap();
        profiles::create(data.path(), &serde_json::json!({ "name": "a", "type": "paper", "version": "26.3", "serverDir": dir.path().to_string_lossy(), "port": 25565, "minRamMb": 1024, "maxRamMb": 2048 })).unwrap();
        assert_eq!(free_port(data.path()), 25566);
    }
}

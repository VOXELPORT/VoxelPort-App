//! Installing a new server and getting a server ready to start, using the same code as the window app.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use voxelport_core::bedrock::{bedrock_port, BedrockOptions};
use voxelport_core::bedrock_endpoint::{read_bedrock_endpoint, FullEndpoint};
use voxelport_core::bedrock_install::{self, Sources, GEYSER_API, MODRINTH_API};
use voxelport_core::java::{self, Progress, Source};
use voxelport_core::mc_versions::{self, Endpoints};
use voxelport_core::server_install::{self, InstallFiles, Phase};
use voxelport_core::server_process::StartConfig;
use voxelport_core::{bds, profiles};

use crate::public::Ports;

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

/// The local ports a public tunnel forwards, exactly as the window app picks them.
pub fn public_ports(profile: &serde_json::Value) -> Ports {
    let java = profile["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(FIRST_PORT as u16);
    if bds::is_bedrock_server(profile["type"].as_str().unwrap_or_default()) {
        return Ports { java, udp: Some(java), separate_bedrock: false };
    }
    let udp = (profile["bedrock"] == true).then(|| {
        let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());
        let voice = profile["voice"]["port"].as_u64().map(|p| p as u16);
        bedrock_port(&dir, Some(java), None, voice)
    });
    Ports { java, udp, separate_bedrock: true }
}

/// What this start tells Geyser: where to listen, and the public address the relay gave last time (if it has).
pub fn bedrock_for_start(data: &Path, profile: &serde_json::Value, token: &str) -> (Option<BedrockOptions>, Option<FullEndpoint>) {
    if profile["bedrock"] != true {
        return (None, None);
    }
    let Some(local_port) = public_ports(profile).udp else { return (None, None) };
    let known = read_bedrock_endpoint(data, profile["id"].as_str().unwrap_or_default(), token);
    let advertised = known.as_ref().map(|e| FullEndpoint { local_port, public_host: e.public_host.clone(), public_port: e.public_port });
    (Some(BedrockOptions { local_port, public: known.map(|e| (e.public_host, e.public_port)) }), advertised)
}

/// Adds or removes Geyser and Floodgate and remembers the choice. Blocking.
pub fn set_bedrock(data: &Path, id: &str, on: bool) -> Result<String, String> {
    let profile = profiles::get(data, id).ok_or("Server profile not found.")?;
    let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());
    let kind = profile["type"].as_str().unwrap_or_default();
    if on {
        if !bedrock_install::supported(kind) {
            return Err("Bedrock players need a Paper or Fabric server.".into());
        }
        let version = profile["version"].as_str().filter(|v| *v != "unknown").ok_or("The Minecraft version of this folder is not known, so no matching Geyser can be picked.")?;
        let fetcher = mc_versions::server_fetcher();
        bedrock_install::install(&Sources { fetcher: &fetcher, modrinth_api: MODRINTH_API, geyser_api: GEYSER_API }, &dir, kind, version, &|_| {})?;
    } else {
        bedrock_install::remove(&dir);
    }
    let mut change = serde_json::Map::new();
    change.insert("bedrock".into(), on.into());
    profiles::update(data, id, &change)?;
    Ok(if on { "Bedrock players are on. Restart the server, then make it public.".into() } else { "Bedrock players are off.".into() })
}

/// Everything a start needs, installing the right Java first when none is new enough.
pub async fn prepare(data: &Path, id: &str, token: &str, say: impl Fn(String) + Send + Sync + 'static) -> Result<(Launch, Option<FullEndpoint>), String> {
    let profile = profiles::get(data, id).ok_or("Server profile not found.")?;
    let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());
    if bds::is_bedrock_server(profile["type"].as_str().unwrap_or_default()) {
        return Ok((Launch::Bedrock(dir), None));
    }
    let version = profile["version"].as_str().filter(|v| *v != "unknown");
    let min = profile["javaMajor"].as_u64().unwrap_or(0) as u32;
    let mut found = java::resolve(data, version, min).await;
    if !found.satisfied {
        let (major, owned) = (found.required, data.to_path_buf());
        say(format!("This server needs Java {major}. Downloading it…"));
        tokio::task::spawn_blocking(move || {
            let shown = AtomicU64::new(u64::MAX);
            let progress = |p| {
                if let Progress::Download { received, total } = p {
                    let tenth = received * 10 / total.max(1);
                    if shown.swap(tenth, Ordering::Relaxed) != tenth {
                        say(format!("Java {major}: {}0%", tenth.min(10)));
                    }
                }
            };
            // A stalled connection is common enough that one failure should not stop the server from starting.
            let mut result = java::install_java(&owned, major, &Source::adoptium(), &progress);
            for _ in 0..2 {
                let Err(why) = &result else { break };
                say(format!("The download failed, trying again. ({})", why.rsplit(": ").next().unwrap_or("network error")));
                result = java::install_java(&owned, major, &Source::adoptium(), &progress);
            }
            result.map(|_| ())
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
    let (bedrock, advertised) = bedrock_for_start(data, &profile, token);
    cfg.bedrock = bedrock;
    Ok((Launch::Java(cfg), advertised))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geyser_is_told_the_address_the_relay_gave_last_time() {
        let data = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut p = serde_json::json!({ "id": "x", "type": "paper", "port": 25565, "serverDir": dir.path().to_string_lossy() });
        assert!(bedrock_for_start(data.path(), &p, "vp_t").0.is_none(), "only for a server with Bedrock on");
        assert_eq!(public_ports(&p).udp, None);
        p["bedrock"] = true.into();
        let local = public_ports(&p).udp.expect("a Bedrock server forwards UDP");
        let (first, advertised) = bedrock_for_start(data.path(), &p, "vp_t");
        assert!(first.unwrap().public.is_none() && advertised.is_none());
        let endpoint = voxelport_core::bedrock_endpoint::Endpoint { public_host: "play.voxelport.in".into(), public_port: 26002 };
        voxelport_core::bedrock_endpoint::remember_bedrock_endpoint(data.path(), "x", "vp_t", &endpoint).unwrap();
        let (next, advertised) = bedrock_for_start(data.path(), &p, "vp_t");
        assert_eq!(next.unwrap().public, Some(("play.voxelport.in".to_string(), 26002)));
        assert_eq!(advertised.unwrap().local_port, local);
    }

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

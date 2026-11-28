//! The slow parts of the options menu: backups and plugins/mods. All blocking.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use voxelport_core::addons::{self, InstallRequest};
use voxelport_core::backups::{self, BackupInfo, CreateOptions, RestoreOptions};
use voxelport_core::cracked::{Modrinth, MODRINTH_API};
use voxelport_core::{account::system_clock, mc_versions, profiles, server_install};

use crate::menu::{backup_dir, can_back_up, Hit};

struct Server {
    profile: Value,
    dir: PathBuf,
}

impl Server {
    fn load(data: &Path, id: &str) -> Result<Self, String> {
        let profile = profiles::get(data, id).ok_or("Server profile not found.")?;
        let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());
        Ok(Self { profile, dir })
    }

    fn text(&self, key: &str) -> &str {
        self.profile[key].as_str().unwrap_or_default()
    }

    /// "unknown" is a folder the person added: its Minecraft version is not known.
    fn version(&self) -> &str {
        match self.text("version") {
            "unknown" => "",
            v => v,
        }
    }

    fn info(&self) -> BackupInfo {
        BackupInfo { server_type: Some(self.text("type").into()), version: Some(self.version().into()), app_version: Some(env!("CARGO_PKG_VERSION").into()) }
    }
}

fn now_ms() -> i64 {
    (system_clock())()
}

pub fn backup(data: &Path, id: &str) -> Result<String, String> {
    let s = Server::load(data, id)?;
    if !can_back_up(s.text("type")) {
        return Err("Backups of Bedrock servers are not in the terminal app yet.".into());
    }
    let dir = backup_dir(data, id);
    let options = CreateOptions { backup_dir: &dir, server_dir: &s.dir, reason: "manual", info: s.info(), now_ms: now_ms(), worlds: None, level_names: None };
    let made = backups::create_backup(&options, &|_| {}).map_err(|e| e.to_string())?;
    Ok(format!("Backed up to {}.", made.name))
}

pub fn restore(data: &Path, id: &str, name: &str) -> Result<String, String> {
    let s = Server::load(data, id)?;
    if !can_back_up(s.text("type")) {
        return Err("Backups of Bedrock servers are not in the terminal app yet.".into());
    }
    let dir = backup_dir(data, id);
    let options = RestoreOptions { backup_dir: &dir, server_dir: &s.dir, name, info: s.info(), now_ms: now_ms(), max_entries: backups::MAX_ENTRIES };
    let done = backups::restore_backup(&options, &|_| {}).map_err(|e| e.to_string())?;
    // The same follow-up as the window app: the server must load the restored world, and match a restored server.jar.
    if done.level_name != done.previous_level_name {
        server_install::update_server_properties_safely(&s.dir, &[("level-name".into(), done.level_name.clone())]).map_err(|e| e.to_string())?;
    }
    if let Some((kind, version)) = &done.restored_server {
        let mut change = Map::new();
        change.insert("type".into(), kind.clone().into());
        change.insert("version".into(), version.clone().into());
        change.insert("javaMajor".into(), Value::Null);
        profiles::update(data, id, &change)?;
    }
    Ok("World restored.".into())
}

pub fn search(data: &Path, id: &str, query: &str) -> Result<Vec<Hit>, String> {
    let s = Server::load(data, id)?;
    let fetcher = mc_versions::server_fetcher();
    let found = addons::search(&Modrinth { fetcher: &fetcher, api: MODRINTH_API }, s.text("type"), s.version(), query, s.version().is_empty(), 0)?;
    let text = |h: &Value, k: &str| h[k].as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).collect::<String>();
    Ok(found["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|h| Hit { id: text(h, "id"), title: text(h, "title"), icon: text(h, "icon"), downloads: h["downloads"].as_u64().unwrap_or(0) })
        .collect())
}

pub fn install_addon(data: &Path, id: &str, hit: &Hit, running: bool) -> Result<String, String> {
    let s = Server::load(data, id)?;
    let fetcher = mc_versions::server_fetcher();
    let request = InstallRequest { server_dir: &s.dir, server_type: s.text("type"), version: s.version(), project_id: &hit.id, title: &hit.title, icon: &hit.icon, running };
    let done = addons::install(&Modrinth { fetcher: &fetcher, api: MODRINTH_API }, &request, &|_| {}).map_err(|e| e.message)?;
    Ok(format!("Installed {}. It loads at the next start.", done.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_backed_up_can_be_restored() {
        let data = tempfile::tempdir().unwrap();
        let server = tempfile::tempdir().unwrap();
        let world = server.path().join("world");
        std::fs::create_dir(&world).unwrap();
        std::fs::write(world.join("level.dat"), "before").unwrap();
        let p = profiles::create(data.path(), &serde_json::json!({ "name": "a", "type": "paper", "version": "26.3", "serverDir": server.path().to_string_lossy(), "port": 25565, "minRamMb": 1024, "maxRamMb": 2048 })).unwrap();
        let id = p["id"].as_str().unwrap();
        backup(data.path(), id).unwrap();
        let name = backups::list_backups(&backup_dir(data.path(), id))[0].name.clone();
        std::fs::write(world.join("level.dat"), "after").unwrap();
        restore(data.path(), id, &name).unwrap();
        assert_eq!(std::fs::read_to_string(world.join("level.dat")).unwrap(), "before");
    }
}

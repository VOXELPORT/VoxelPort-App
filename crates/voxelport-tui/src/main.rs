//! VoxelPort in the terminal: make and run a Minecraft server, and make it public with the same account rules as the
//! window app. Beta, published at https://cli.voxelport.in (tools/publish-cli.sh).

mod app;
#[cfg(target_os = "linux")]
mod background;
mod jobs;
mod menu;
mod online;
mod public;
mod run;
mod setup;
mod ui;
mod web;
mod wizard;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use voxelport_core::profiles;

use crate::app::{App, Server};

const USAGE: &str = "usage: voxelport-tui [--data <folder>]                              open the app
       voxelport-tui [--data <folder>] --foreground                 Linux: stop everything when the terminal closes
       voxelport-tui [--data <folder>] add <server folder> [name]   add a server you already have";

/// Its own folder, not the window app's, until the two can safely share one.
fn default_data_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) { var("APPDATA") } else { var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share"))) };
    base.map(|b| b.join("voxelport-tui"))
}

fn add(data: &Path, folder: &str, name: Option<&str>) -> Result<String, String> {
    let dir = std::path::absolute(folder).map_err(|e| e.to_string())?;
    if !dir.join("server.jar").is_file() {
        return Err(format!("There is no server.jar in {}.", dir.display()));
    }
    let port = std::fs::read_to_string(dir.join("server.properties"))
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("server-port=").and_then(|p| p.trim().parse::<u16>().ok())))
        .unwrap_or(25565);
    let name = name.map(str::to_string).or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    let profile = profiles::create(
        data,
        &serde_json::json!({ "name": name, "type": "paper", "version": "unknown", "serverDir": dir.to_string_lossy(), "port": port, "minRamMb": 1024, "maxRamMb": 2048 }),
    )?;
    Ok(format!("Added {}.", profile["name"].as_str().unwrap_or_default()))
}

fn servers(data: &Path) -> Vec<Server> {
    profiles::list(data)
        .iter()
        .map(|p| {
            let text = |k: &str| p[k].as_str().unwrap_or_default().to_string();
            Server { id: text("id"), name: text("name"), kind: text("type"), ram_mb: p["maxRamMb"].as_u64().unwrap_or(2048) as u32 }
        })
        .collect()
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Answered before anything is created on disk.
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("voxelport-tui {} (beta)", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let mut data = None;
    if args.first().map(String::as_str) == Some("--data") && args.len() >= 2 {
        data = Some(PathBuf::from(args.remove(1)));
        args.remove(0);
    }
    let foreground = args.first().map(String::as_str) == Some("--foreground");
    if foreground {
        args.remove(0);
    }
    let Some(data) = data.or_else(default_data_dir) else {
        eprintln!("No home folder found. Use --data <folder>.");
        return ExitCode::FAILURE;
    };
    if let Err(e) = std::fs::create_dir_all(&data) {
        eprintln!("Cannot use {}: {e}", data.display());
        return ExitCode::FAILURE;
    }
    // On Linux the app keeps running when the terminal closes (see `background`).
    #[cfg(target_os = "linux")]
    {
        use std::io::IsTerminal;
        let background_result = match args.first().map(String::as_str) {
            Some("--keeper") => Some(background::keeper(&data)),
            None if !foreground && std::io::stdin().is_terminal() && std::io::stdout().is_terminal() => Some(background::window(&data)),
            _ => None,
        };
        if let Some(result) = background_result {
            return match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            };
        }
    }
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => tokio::runtime::Runtime::new().map_err(|e| e.to_string()).and_then(|rt| rt.block_on(run::run(data.clone(), App::new(servers(&data))))),
        ["add", folder] => add(&data, folder, None).map(|m| println!("{m}")),
        ["add", folder, name] => add(&data, folder, Some(name)).map(|m| println!("{m}")),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_a_folder_lists_it_with_its_own_port() {
        let data = tempfile::tempdir().unwrap();
        let server = tempfile::tempdir().unwrap();
        assert!(add(data.path(), &server.path().to_string_lossy(), None).is_err(), "no server.jar, nothing added");
        std::fs::write(server.path().join("server.jar"), b"x").unwrap();
        std::fs::write(server.path().join("server.properties"), "motd=hi\nserver-port=25570\n").unwrap();
        add(data.path(), &server.path().to_string_lossy(), Some("survival")).unwrap();
        assert_eq!(servers(data.path()).iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["survival"]);
        assert_eq!(profiles::list(data.path())[0]["port"], 25570);
    }
}

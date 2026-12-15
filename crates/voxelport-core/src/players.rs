//! Java player management. Never interpolate an action or a free-form console argument.
use crate::{atomic_write, whitelist::is_valid_username};
use serde_json::{json, Value};
use std::{fs, path::Path};

pub fn command(action: &str, name: &str) -> Result<String, String> {
    if !is_valid_username(name) {
        return Err("Use a Minecraft name with 3-16 letters, digits or underscores.".into());
    }
    let verb = match action {
        "kick" => "kick",
        "ban" => "ban",
        "unban" => "pardon",
        "op" => "op",
        "deop" => "deop",
        _ => return Err("Unknown player action.".into()),
    };
    Ok(format!("{verb} {name}"))
}

fn records(dir: &Path, file: &str) -> Result<Vec<Value>, String> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("Invalid server folder.".into());
    }
    let path = dir.join(file);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Ok(m) if m.is_file() && m.len() <= 8 * 1024 * 1024 => {}
        _ => return Err(format!("Cannot safely read {file}.")),
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|_| format!("Invalid {file}."))
}

pub fn stopped(dir: &Path, action: &str, name: &str) -> Result<(), String> {
    command(action, name)?;
    let file = match action {
        "unban" => "banned-players.json",
        "deop" => "ops.json",
        _ => return Err("Start the server to use this player action.".into()),
    };
    let mut entries = records(dir, file)?;
    let matches: Vec<_> = entries.iter().enumerate().filter(|(_, v)| {
        v["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))
    }).map(|(i, _)| i).collect();
    let [index] = matches.as_slice() else {
        return Err(format!("Expected one matching player in {file}."));
    };
    entries.remove(*index);
    let data = serde_json::to_vec_pretty(&entries).map_err(|e| e.to_string())?;
    atomic_write(&dir.join(file), &data).map_err(|e| e.to_string())
}

fn names(values: &[Value]) -> Vec<String> {
    values.iter().filter_map(|v| v["name"].as_str().filter(|n| is_valid_username(n)).map(str::to_owned)).collect()
}

pub fn list(dir: &Path, running: bool, logs: &[String], status: Option<&Value>) -> Result<Value, String> {
    let count = status.and_then(|v| v["online"].as_u64());
    let mut online = Vec::new();
    if running {
        if let Some(sample) = status.and_then(|v| v["sample"].as_array()) {
            online = names(sample);
        }
        if count.is_none_or(|n| n > online.len() as u64) {
            online.extend(logs.iter().filter(|n| is_valid_username(n)).cloned());
        }
        online.sort_by_key(|s| s.to_ascii_lowercase());
        online.dedup_by(|a,b| a.eq_ignore_ascii_case(b));
        if count == Some(0) { online.clear(); }
    }
    let count = if running { count } else { Some(0) };
    Ok(json!({"ok":true, "running":running, "online":online, "count":count,
        "partial":count != Some(online.len() as u64),
        "banned":names(&records(dir,"banned-players.json")?),
        "ops":names(&records(dir,"ops.json")?)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn console_whitelist() {
        for (action, verb) in [("unban","pardon"),("kick","kick"),("ban","ban"),("op","op"),("deop","deop")] {
            assert_eq!(command(action,"User_9").unwrap(),format!("{verb} User_9"));
            for bad in ["a","@a","abc def","abc\nstop","abcdefghijklmnopq","/op","abc\r"] {
                assert!(command(action,bad).is_err());
            }
        }
        assert!(command("stop","User").is_err());
    }
    #[test]
    fn offline_removal_and_sample() {
        let tmp=tempfile::tempdir().unwrap();
        let dir=tmp.path();
        for (action,file) in [("deop","ops.json"),("unban","banned-players.json")] {
            let p=dir.join(file);
            fs::write(&p,"invalid").unwrap();
            assert!(stopped(dir,action,"Alex").is_err());
            assert_eq!(fs::read(&p).unwrap(),b"invalid");
            fs::write(&p,br#"[{"name":"Alex"},{"name":"Bob","extra":2}]"#).unwrap();
            stopped(dir,action,"alex").unwrap();
            assert_eq!(records(dir,file).unwrap(),vec![json!({"name":"Bob","extra":2})]);
        }
        for a in ["op","ban","kick"] {assert!(stopped(dir,a,"Alex").is_err());}
        let status=json!({"online":3,"sample":[{"name":"Alex"},{"name":"@a"}]});
        let v=list(dir,true,&["Bob".into(),"Alex".into()],Some(&status)).unwrap();
        assert_eq!(v["online"],json!(["Alex","Bob"]));
        assert_eq!(v["partial"],true);
        assert_eq!(list(dir,false,&[],None).unwrap()["count"],0);
    }
}

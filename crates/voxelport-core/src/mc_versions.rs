//! Which Minecraft versions each server type offers, and where its jar comes from. Ported from `mcVersions.js`.
//! Forge and NeoForge resolve to installers.

use serde_json::Value;

use crate::net::{Algo, Checksum, Fetcher, HostPolicy};

/// Official first-party hosts (and their subdomains) a server jar may come from. `geysermc.org` and `modrinth.com`
/// serve the Geyser, Floodgate and Fabric API jars for one-click Bedrock support, always checksum-verified.
pub const ALLOWED_DOWNLOAD_DOMAINS: &[&str] = &["mojang.com", "minecraft.net", "papermc.io", "fabricmc.net", "maven.minecraftforge.net", "maven.neoforged.net", "geysermc.org", "modrinth.com"];

const MAX_JSON_BYTES: u64 = 8 * 1024 * 1024;
pub const USER_AGENT: &str = "VoxelPort-App (+https://voxelport.in)";

/// The version services. Production values are the real ones; tests point them at a local server.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub vanilla_manifest: String,
    /// PaperMC retired api.papermc.io/v2 (now HTTP 410) for their "Fill" service, which needs a real User-Agent.
    pub paper_api: String,
    pub fabric_meta: String,
    pub forge: String,
    pub neoforge: String,
}

impl Endpoints {
    pub fn production() -> Self {
        Self {
            vanilla_manifest: "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json".into(),
            paper_api: "https://fill.papermc.io/v3/projects/paper".into(),
            forge: "https://maven.minecraftforge.net/net/minecraftforge/forge".into(),
            neoforge: "https://maven.neoforged.net/releases/net/neoforged/neoforge".into(),
            fabric_meta: "https://meta.fabricmc.net/v2".into(),
        }
    }
}

/// The client for version lookups and jar downloads: HTTPS to the official domains only.
pub fn server_fetcher() -> Fetcher {
    Fetcher::new(HostPolicy::domains(ALLOWED_DOWNLOAD_DOMAINS), "Server", USER_AGENT)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub url: String,
    pub file_name: &'static str,
    pub minecraft_version: String,
    /// The exact build the version resolved to (Paper build id, Fabric loader/installer pair); Vanilla has none.
    pub build: Option<String>,
    pub checksum: Option<Checksum>,
}

pub const TYPES: &[(&str, &str)] = &[("vanilla", "Vanilla"), ("paper", "Paper"), ("fabric", "Fabric"), ("forge", "Forge"), ("neoforge", "NeoForge")];

fn get_json(f: &Fetcher, url: &str) -> Result<Value, String> {
    f.fetch_json(url, MAX_JSON_BYTES).map_err(|e| format!("{url} → {e}"))
}

fn vanilla_versions(f: &Fetcher, ep: &Endpoints) -> Result<Vec<String>, String> {
    let manifest = get_json(f, &ep.vanilla_manifest)?;
    let list = manifest["versions"].as_array().ok_or("The Mojang version list was not in the expected shape.")?;
    Ok(list.iter().filter(|v| v["type"] == "release").filter_map(|v| v["id"].as_str().map(str::to_string)).collect())
}

/// Versions grouped by minor release ("1.21": ["1.21.4", "1.21.3", ...]), newest group first and newest patch first
/// within each group; flattened in that order.
fn paper_versions(f: &Fetcher, ep: &Endpoints) -> Result<Vec<String>, String> {
    let project = get_json(f, &ep.paper_api)?;
    let groups = project["versions"].as_object().ok_or("The Paper version list was not in the expected shape.")?;
    Ok(groups.values().filter_map(Value::as_array).flatten().filter_map(|v| v.as_str().map(str::to_string)).collect())
}

fn fabric_versions(f: &Fetcher, ep: &Endpoints) -> Result<Vec<String>, String> {
    let games = get_json(f, &format!("{}/versions/game", ep.fabric_meta))?;
    Ok(games.as_array().map(|a| a.iter().filter(|g| g["stable"] == true).filter_map(|g| g["version"].as_str().map(str::to_string)).collect()).unwrap_or_default())
}

pub fn list_versions(f: &Fetcher, ep: &Endpoints, ty: &str) -> Result<Vec<String>, String> {
    match ty {
        "vanilla" => vanilla_versions(f, ep),
        "paper" => paper_versions(f, ep),
        "fabric" => fabric_versions(f, ep),
        "forge" | "neoforge" => {
            let mut versions: Vec<_> = metadata(f, ep, ty)?.into_iter().map(|b| b.0).collect();
            versions.sort_by_cached_key(|v| std::cmp::Reverse(numbers(v)));
            versions.dedup();
            Ok(versions)
        }
        _ => Err(format!("Unknown server type: {ty}")),
    }
}

fn resolve_vanilla(f: &Fetcher, ep: &Endpoints, version: &str) -> Result<Resolved, String> {
    let manifest = get_json(f, &ep.vanilla_manifest)?;
    let entry = manifest["versions"].as_array().and_then(|a| a.iter().find(|v| v["id"] == version)).ok_or_else(|| format!("Unknown vanilla version: {version}"))?;
    let detail = get_json(f, entry["url"].as_str().ok_or("The Mojang version entry has no address.")?)?;
    let server = &detail["downloads"]["server"];
    let url = server["url"].as_str().ok_or_else(|| format!("{version} has no server download (too old?)"))?;
    // Vanilla has no separate build number; the version id is the whole identity.
    Ok(Resolved { url: url.into(), file_name: "server.jar", minecraft_version: version.into(), build: None, checksum: server["sha1"].as_str().map(|s| Checksum { algo: Algo::Sha1, expected: s.into() }) })
}

fn resolve_paper(f: &Fetcher, ep: &Endpoints, version: &str) -> Result<Resolved, String> {
    if !paper_versions(f, ep)?.iter().any(|v| v == version) {
        return Err(format!("Unknown Paper version: {version}"));
    }
    let builds = get_json(f, &format!("{}/versions/{version}/builds", ep.paper_api))?;
    let all: Vec<&Value> = builds.as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let stable: Vec<&Value> = all.iter().copied().filter(|b| b["channel"] == "STABLE").collect();
    let pool = if stable.is_empty() { &all } else { &stable };
    let build = pool.iter().copied().max_by_key(|b| b["id"].as_i64().unwrap_or(i64::MIN)).ok_or_else(|| format!("Paper {version} has no builds"))?;
    let id = build["id"].as_i64().ok_or("A Paper build has no id.")?;
    let download = &build["downloads"]["server:default"];
    let url = download["url"].as_str().ok_or_else(|| format!("Paper {version} build {id} has no server download"))?;
    let checksum = download["checksums"]["sha256"].as_str().map(|s| Checksum { algo: Algo::Sha256, expected: s.into() });
    Ok(Resolved { url: url.into(), file_name: "server.jar", minecraft_version: version.into(), build: Some(id.to_string()), checksum })
}

pub(crate) fn resolve_fabric(f: &Fetcher, ep: &Endpoints, version: &str, pinned: Option<&str>) -> Result<Resolved, String> {
    if !fabric_versions(f, ep)?.iter().any(|v| v == version) {
        return Err(format!("Unknown Fabric version: {version}"));
    }
    let loaders = get_json(f, &format!("{}/versions/loader/{version}", ep.fabric_meta))?;
    let installers = get_json(f, &format!("{}/versions/installer", ep.fabric_meta))?;
    let loader = loaders.as_array().and_then(|a| match pinned {
        Some(v) => a.iter().find(|l| l["loader"]["version"] == v),
        None => a.iter().find(|l| l["loader"]["stable"] == true).or_else(|| a.first()),
    });
    if let (None, Some(v)) = (loader, pinned) {
        return Err(format!("Fabric loader {v} is unavailable for Minecraft {version}. Check the pack version."));
    }
    let installer = installers.as_array().and_then(|a| a.iter().find(|i| i["stable"] == true).or_else(|| a.first()));
    let (Some(loader), Some(installer)) = (loader, installer) else { return Err(format!("No Fabric loader/installer available for {version}")) };
    let (lv, iv) = (loader["loader"]["version"].as_str().ok_or("A Fabric loader has no version.")?, installer["version"].as_str().ok_or("A Fabric installer has no version.")?);
    Ok(Resolved {
        url: format!("{}/versions/loader/{version}/{lv}/{iv}/server/jar", ep.fabric_meta),
        file_name: "server.jar",
        minecraft_version: version.into(),
        build: Some(format!("loader {lv} / installer {iv}")),
        // Fabric's server/jar endpoint assembles the jar on request: no published hash to verify against.
        checksum: None,
    })
}

pub fn resolve_download(f: &Fetcher, ep: &Endpoints, ty: &str, version: &str) -> Result<Resolved, String> {
    match ty {
        "vanilla" => resolve_vanilla(f, ep, version),
        "paper" => resolve_paper(f, ep, version),
        "fabric" => resolve_fabric(f, ep, version, None),
        "forge" | "neoforge" => resolve_installer(f, ep, ty, version, None),
        _ => Err(format!("Unknown server type: {ty}")),
    }
}


fn numbers(v: &str) -> Vec<u32> {
    v.split('.').filter_map(|n| n.parse().ok()).collect()
}

fn repository<'a>(ep: &'a Endpoints, ty: &str) -> &'a str {
    if ty == "forge" { &ep.forge } else { &ep.neoforge }
}

// Minecraft release, full Maven artifact version. Ignore snapshots and legacy jar-only Forge.
fn builds(xml: &str, ty: &str) -> Vec<(String, String)> {
    let pattern = if ty == "forge" {
        r"<version>([0-9]+\.[0-9]+(?:\.[0-9]+)?)-[0-9]+(?:\.[0-9]+){2,3}</version>"
    } else {
        r"<version>([0-9]+)\.([0-9]+)\.([0-9]+)(?:\.([0-9]+))?(?:-beta)?</version>"
    };
    regex::Regex::new(pattern).unwrap().captures_iter(xml).filter_map(|cap| {
        let mc = if ty == "forge" {
            if numbers(&cap[1]) < vec![1, 17] { return None; }
            cap[1].to_string()
        } else if cap.get(4).is_some() {
            if &cap[3] == "0" { format!("{}.{}", &cap[1], &cap[2]) }
            else { format!("{}.{}.{}", &cap[1], &cap[2], &cap[3]) }
        } else if &cap[2] == "0" {
            format!("1.{}", &cap[1])
        } else {
            format!("1.{}.{}", &cap[1], &cap[2])
        };
        Some((mc, cap[0].trim_start_matches("<version>").trim_end_matches("</version>").to_string()))
    }).collect()
}

fn metadata(f: &Fetcher, ep: &Endpoints, ty: &str) -> Result<Vec<(String, String)>, String> {
    let (_, bytes) = f.fetch_bytes(&format!("{}/maven-metadata.xml", repository(ep, ty)), MAX_JSON_BYTES)?;
    let rows = builds(&String::from_utf8_lossy(&bytes), ty);
    if rows.is_empty() { return Err(format!("No supported {ty} releases found.")); }
    Ok(rows)
}

fn select_build(rows: Vec<(String, String)>, mc: &str, pin: Option<&str>) -> Option<String> {
    rows.into_iter().filter(|(v, b)| v == mc && pin.is_none_or(|p| p == b || b == &format!("{mc}-{p}")))
        .map(|(_, b)| b).max_by_key(|b| {
            let n = b.strip_suffix("-beta").unwrap_or(b);
            (n == b, numbers(n.split('-').next_back().unwrap()))
        })
}

pub(crate) fn resolve_installer(f: &Fetcher, ep: &Endpoints, ty: &str, mc: &str, pin: Option<&str>) -> Result<Resolved, String> {
    if ty == "forge" && numbers(mc) < vec![1,17] {
        return Err("Legacy Forge servers are unsupported. Choose Minecraft 1.17 or newer.".into());
    }
    let build = select_build(metadata(f, ep, ty)?, mc, pin)
        .ok_or_else(|| format!("No matching {ty} installer for Minecraft {mc} ({}).", pin.unwrap_or("latest")))?;
    let url = format!("{}/{build}/{ty}-{build}-installer.jar", repository(ep, ty));
    let (_, digest) = f.fetch_bytes(&format!("{url}.sha1"), 1024)?;
    let checksum = Some(Checksum { algo: Algo::Sha1, expected: String::from_utf8_lossy(&digest).trim().into() });
    Ok(Resolved { url, file_name: "installer.jar", minecraft_version: mc.into(), build: Some(build), checksum })
}

#[test]
fn selects_numeric_builds_and_respects_pack_pins() {
    let forge = builds("<version>1.20.1-47.9.0</version><version>1.20.1-47.10.0</version><version>1.12.2-14.23.5.1</version>", "forge");
    assert_eq!(forge.len(), 2);
    assert_eq!(select_build(forge.clone(), "1.20.1", None).unwrap(), "1.20.1-47.10.0");
    assert_eq!(select_build(forge, "1.20.1", Some("47.9.0")).unwrap(), "1.20.1-47.9.0");
    assert_eq!(builds("<version>26.4.0.32-beta</version><version>26.1.2.3</version>", "neoforge"),
        [("26.4".into(), "26.4.0.32-beta".into()), ("26.1.2".into(), "26.1.2.3".into())]);
    let neo = builds("<version>21.1.3</version><version>21.1.4-beta</version><version>21.0.2-beta</version>", "neoforge");
    assert_eq!(select_build(neo.clone(), "1.21.1", None).unwrap(), "21.1.3");
    assert_eq!(select_build(neo, "1.21", None).unwrap(), "21.0.2-beta");
}

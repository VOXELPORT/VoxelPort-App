//! The options menu of one server: settings, players, backups, plugins/mods, files, memory and delete. Quick file
//! changes happen here; anything slow or that needs the running server comes out as an [`Effect`].

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use voxelport_core::settings::{self, Kind};
use voxelport_core::{addon_registry, addons, backups, bds, bedrock_install, profiles, removal, server_files, server_install, whitelist};

use crate::app::Key;

/// What typing this word confirms.
const DELETE_WORD: &str = "delete";

/// The server the menu is about, as it is right now.
pub struct Ctx {
    pub data: PathBuf,
    pub id: String,
    pub running: bool,
    pub online: Vec<String>,
    /// This server is public and the relay has answered.
    pub public: bool,
    pub web: WebState,
}

/// What the Web control page needs to know.
#[derive(Debug, Clone, Default)]
pub struct WebState {
    /// Signed in and in the Discord server.
    pub allowed: bool,
    /// Web control is switched on for the server of this menu.
    pub on: bool,
    /// False once the service has said the account is not Supporter+.
    pub perk: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub downloads: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Memory,
    /// A whole console command.
    Command(String),
    PlayerAction { action: &'static str, name: String },
    Backup,
    Restore(String),
    Search(String),
    InstallAddon(Hit),
    Edit(PathBuf),
    Deleted(String),
    Bedrock(bool),
    ClaimAddress(String),
    ReleaseAddress,
    WebSet(bool),
    WebInvite,
    WebInvites,
    WebRemove(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Close,
    Do(Effect),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Page {
    Root,
    Settings,
    Choose(&'static str),
    Value(&'static str),
    Players,
    Player(String),
    AddName,
    Backups,
    Restore(String),
    Addons,
    RemoveAddon { id: String, title: String },
    Search,
    Results(Vec<Hit>),
    Files(String),
    Delete,
    ConfirmDelete { files: bool },
    Address,
    NewAddress,
    Web,
    Invites(Vec<(i64, String)>),
    Working,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Go(Page),
    Do(Effect),
    Set(&'static str, String),
    RemoveAddon(String),
    Info,
}

#[derive(Debug)]
pub struct Menu {
    page: Page,
    pub title: String,
    rows: Vec<(String, Item)>,
    pub selected: usize,
    /// Some on pages that ask for text.
    pub input: Option<String>,
    pub note: String,
}

fn profile(ctx: &Ctx) -> Value {
    profiles::get(&ctx.data, &ctx.id).unwrap_or(Value::Null)
}

fn text(p: &Value, key: &str) -> String {
    p[key].as_str().unwrap_or_default().to_string()
}

fn server_dir(p: &Value) -> PathBuf {
    PathBuf::from(text(p, "serverDir"))
}

fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

pub fn backup_dir(data: &Path, id: &str) -> PathBuf {
    data.join("backups").join(id)
}

fn on_off(v: &Value) -> String {
    match v {
        Value::Bool(true) => "on".into(),
        Value::Bool(false) => "off".into(),
        Value::String(s) if s.is_empty() => "(empty)".into(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn size(bytes: u64) -> String {
    if bytes >= 1 << 20 { format!("{} MB", bytes >> 20) } else { format!("{} KB", (bytes >> 10).max(1)) }
}

/// Moves a server off the list and, if asked, its folder into `<data>/trash`, from where it can be put back by hand.
/// A folder that is not clearly one server's own is never moved.
fn delete(ctx: &Ctx, files: bool) -> Result<String, String> {
    let p = profile(ctx);
    let name = text(&p, "name");
    let mut said = format!("Removed {name} from the list.");
    if files {
        let dir = server_dir(&p);
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        let keep: Vec<PathBuf> = home.into_iter().chain([ctx.data.clone(), std::env::temp_dir()]).collect();
        let others: Vec<PathBuf> = profiles::list(&ctx.data).iter().filter(|o| o["id"] != ctx.id.as_str()).map(server_dir).collect();
        removal::check_deletable(&dir, &keep, &others).map_err(|why| format!("The files were left alone ({}). Nothing was removed.", why.as_str()))?;
        let safe: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let trash = ctx.data.join("trash");
        std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
        let folder = format!("{}-{safe}", now_ms());
        let mut to = trash.join(&folder);
        if std::fs::rename(&dir, &to).is_err() {
            // A folder cannot be moved to another drive in one step: keep a trash folder next to the server instead.
            let beside = dir.parent().ok_or("This folder cannot be moved. Nothing was removed.")?.join("voxelport-trash");
            std::fs::create_dir_all(&beside).map_err(|e| e.to_string())?;
            to = beside.join(&folder);
            std::fs::rename(&dir, &to).map_err(|e| format!("Could not move the folder to the trash ({e}). Nothing was removed."))?;
        }
        said = format!("{name} deleted. Its files are in {}", to.display());
    }
    profiles::delete(&ctx.data, &ctx.id);
    Ok(said)
}

impl Menu {
    pub fn open(ctx: &Ctx) -> Self {
        let mut m = Menu { page: Page::Root, title: String::new(), rows: Vec::new(), selected: 0, input: None, note: String::new() };
        m.go(Page::Root, ctx);
        m
    }

    pub fn open_delete(ctx: &Ctx) -> Self {
        let mut m = Self::open(ctx);
        m.go(Page::Delete, ctx);
        m
    }

    pub fn labels(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r.0.as_str()).collect()
    }

    fn go(&mut self, page: Page, ctx: &Ctx) {
        let same = page == self.page;
        let p = profile(ctx);
        let dir = server_dir(&p);
        let kind = text(&p, "type");
        let name = text(&p, "name");
        let mut rows: Vec<(String, Item)> = Vec::new();
        let mut input = None;
        let info = |s: &str| (s.to_string(), Item::Info);
        let title = match &page {
            Page::Root => {
                rows.push(("Players and whitelist".into(), Item::Go(Page::Players)));
                rows.push(("Settings".into(), Item::Go(Page::Settings)));
                rows.push(("Backups".into(), Item::Go(Page::Backups)));
                if addons::supported(&kind) {
                    rows.push((if addons::folder_for(&kind) == "mods" { "Mods" } else { "Plugins" }.into(), Item::Go(Page::Addons)));
                }
                rows.push(("Files".into(), Item::Go(Page::Files(String::new()))));
                rows.push(("Custom address".into(), Item::Go(Page::Address)));
                rows.push(("Web control".into(), Item::Go(Page::Web)));
                if bedrock_install::supported(&kind) {
                    let on = p["bedrock"] == true;
                    rows.push((format!("Bedrock players: {}", if on { "on" } else { "off" }), Item::Do(Effect::Bedrock(!on))));
                }
                rows.push(("Memory".into(), Item::Do(Effect::Memory)));
                rows.push(("Delete server".into(), Item::Go(Page::Delete)));
                name
            }
            Page::Settings => {
                let now = settings::read_settings_for(&kind, &dir);
                for s in settings::settings_for(&kind) {
                    let next = match s.kind {
                        Kind::Bool { .. } => Item::Set(s.key, (!now[s.key].as_bool().unwrap_or(false)).to_string()),
                        Kind::Enum { .. } => Item::Go(Page::Choose(s.key)),
                        _ => Item::Go(Page::Value(s.key)),
                    };
                    rows.push((format!("{}: {}", s.label, on_off(&now[s.key])), next));
                }
                if ctx.running { "Settings (apply after a restart)".into() } else { "Settings".into() }
            }
            Page::Choose(key) => {
                let mut title = key.to_string();
                if let Some(s) = settings::settings_for(&kind).iter().find(|s| s.key == *key) {
                    title = s.label.to_string();
                    if let Kind::Enum { options, .. } = s.kind {
                        rows.extend(options.iter().map(|o| (o.to_string(), Item::Set(s.key, o.to_string()))));
                    }
                }
                title
            }
            Page::Value(key) => {
                let now = settings::read_settings_for(&kind, &dir);
                input = Some(match &now[*key] {
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                });
                settings::settings_for(&kind).iter().find(|s| s.key == *key).map_or(key.to_string(), |s| s.label.to_string())
            }
            Page::Players => {
                rows.extend(ctx.online.iter().map(|n| (format!("● {n}  (online)"), Item::Go(Page::Player(n.clone())))));
                for (n, _) in whitelist::read_whitelist(&dir).unwrap_or_default() {
                    if !ctx.online.contains(&n) {
                        rows.push((format!("  {n}  (on the whitelist)"), Item::Go(Page::Player(n))));
                    }
                }
                rows.push(("+ Add a name to the whitelist".into(), Item::Go(Page::AddName)));
                format!("Players (whitelist is {})", if whitelist::is_whitelist_on(&dir) { "on" } else { "off" })
            }
            Page::Player(player) => {
                if ctx.running {
                    for (label, action) in [("Make operator", "op"), ("Remove operator", "deop"), ("Kick", "kick"), ("Ban", "ban"), ("Unban", "pardon")] {
                        rows.push((label.into(), Item::Do(Effect::PlayerAction { action, name: player.clone() })));
                    }
                    rows.push(("Add to whitelist".into(), Item::Do(Effect::Command(format!("whitelist add {player}")))));
                    rows.push(("Remove from whitelist".into(), Item::Do(Effect::Command(format!("whitelist remove {player}")))));
                } else {
                    rows.push(info("Start the server to kick, ban or make operator."));
                }
                player.clone()
            }
            Page::AddName => {
                input = Some(String::new());
                "Player name to whitelist".into()
            }
            Page::Backups => {
                if ctx.running {
                    rows.push(info("Stop the server to back up or restore."));
                } else {
                    rows.push(("+ Back up the world now".into(), Item::Do(Effect::Backup)));
                }
                for b in backups::list_backups(&backup_dir(&ctx.data, &ctx.id)) {
                    let next = if ctx.running { Item::Info } else { Item::Go(Page::Restore(b.name.clone())) };
                    rows.push((format!("{}  ({}, {})", b.name, b.reason, size(b.size)), next));
                }
                "Backups (enter on one to restore it)".into()
            }
            Page::Restore(backup) => {
                rows.push(("No, keep the world as it is".into(), Item::Go(Page::Backups)));
                rows.push(("Yes, restore it (the current world is backed up first)".into(), Item::Do(Effect::Restore(backup.clone()))));
                format!("Restore {backup}?")
            }
            Page::Addons => {
                rows.push(("+ Search and install".into(), Item::Go(Page::Search)));
                for a in addon_registry::installed_addons(&dir).unwrap_or_default() {
                    let (id, title) = (text(&a, "id"), text(&a, "title"));
                    rows.push((format!("{title}  (enter to remove)"), Item::Go(Page::RemoveAddon { id, title })));
                }
                "Installed".into()
            }
            Page::RemoveAddon { id, title } => {
                rows.push(("No, keep it".into(), Item::Go(Page::Addons)));
                rows.push(("Yes, remove it".into(), Item::RemoveAddon(id.clone())));
                format!("Remove {title}?")
            }
            Page::Search => {
                input = Some(String::new());
                "Search Modrinth (empty shows the most popular)".into()
            }
            Page::Results(hits) => {
                rows.extend(hits.iter().map(|h| (format!("{}  ({} downloads)", h.title, h.downloads), Item::Do(Effect::InstallAddon(h.clone())))));
                if rows.is_empty() {
                    rows.push(info("Nothing found for this server's version."));
                }
                "Results (enter installs)".into()
            }
            Page::Files(rel) => {
                match server_files::list_dir(&dir, rel) {
                    Ok(listing) => {
                        for e in listing["entries"].as_array().into_iter().flatten() {
                            let entry = text(e, "name");
                            let path = if rel.is_empty() { entry.clone() } else { format!("{rel}/{entry}") };
                            let item = if e["dir"] == true {
                                Item::Go(Page::Files(path))
                            } else if e["editable"] == true {
                                server_files::resolve_inside(&dir, &path).map_or(Item::Info, |f| Item::Do(Effect::Edit(f)))
                            } else {
                                Item::Info
                            };
                            let label = if e["dir"] == true { format!("{entry}/") } else { format!("{entry}  ({})", size(e["size"].as_u64().unwrap_or(0))) };
                            rows.push((label, item));
                        }
                    }
                    Err(e) => rows.push(info(&e)),
                }
                if rows.is_empty() {
                    rows.push(info("Empty folder."));
                }
                format!("Files: server/{rel} (enter edits a text file)")
            }
            Page::Delete => {
                if ctx.running {
                    rows.push(info("Stop the server before deleting it."));
                } else {
                    rows.push(("Cancel".into(), Item::Go(Page::Root)));
                    rows.push(("Only remove it from this list (files stay)".into(), Item::Go(Page::ConfirmDelete { files: false })));
                    rows.push(("Delete the server and its files".into(), Item::Go(Page::ConfirmDelete { files: true })));
                }
                format!("Delete {name}?")
            }
            Page::ConfirmDelete { files } => {
                input = Some(String::new());
                format!("Type {DELETE_WORD} to {} {name}", if *files { "delete" } else { "remove" })
            }
            Page::Address => {
                let mine = crate::public::load_address(&ctx.data);
                if !mine.name.is_empty() {
                    rows.push(info(&format!("Your address: {}", mine.address)));
                }
                if ctx.public {
                    rows.push(("+ Choose a name".into(), Item::Go(Page::NewAddress)));
                    if !mine.name.is_empty() {
                        rows.push(("Remove my address".into(), Item::Do(Effect::ReleaseAddress)));
                    }
                } else {
                    rows.push(info("Make this server public (p) to choose or remove an address."));
                }
                "Custom address (for supporters)".into()
            }
            Page::NewAddress => {
                input = Some(String::new());
                "The name before .voxelport.in".into()
            }
            Page::Web => {
                if !ctx.web.allowed {
                    rows.push(info("Press d to sign in with Discord first."));
                } else if !ctx.web.on {
                    rows.push(("Turn on for this server".into(), Item::Do(Effect::WebSet(true))));
                } else {
                    if ctx.web.perk == Some(false) {
                        rows.push(info("Web control needs Supporter+ on this account."));
                    }
                    rows.push(("Make an invite link for a friend (7 days)".into(), Item::Do(Effect::WebInvite)));
                    rows.push(("Invite links".into(), Item::Do(Effect::WebInvites)));
                    rows.push(("Turn off".into(), Item::Do(Effect::WebSet(false))));
                    rows.push(info("Panel: web.voxelport.in - tick \"Let friends control this server\" there"));
                }
                "Web control (Supporter+): start, stop, restart, kick".into()
            }
            Page::Invites(links) => {
                rows.extend(links.iter().map(|(id, what)| (format!("{what}  (enter removes it)"), Item::Do(Effect::WebRemove(*id)))));
                if rows.is_empty() {
                    rows.push(info("No invite links."));
                }
                "Invite links".into()
            }
            Page::Working => "Please wait".into(),
        };
        if !same {
            self.selected = 0;
        }
        self.selected = self.selected.min(rows.len().saturating_sub(1));
        (self.page, self.title, self.rows, self.input) = (page, title, rows, input);
    }

    /// Where Esc goes. None closes the menu.
    fn parent(&self) -> Option<Page> {
        Some(match &self.page {
            Page::Root | Page::Working => return None,
            Page::Choose(_) | Page::Value(_) => Page::Settings,
            Page::Player(_) | Page::AddName => Page::Players,
            Page::Restore(_) => Page::Backups,
            Page::RemoveAddon { .. } | Page::Search | Page::Results(_) => Page::Addons,
            Page::Files(rel) if !rel.is_empty() => Page::Files(rel.rsplit_once('/').map_or(String::new(), |(up, _)| up.to_string())),
            Page::ConfirmDelete { .. } => Page::Delete,
            Page::NewAddress => Page::Address,
            Page::Invites(_) => Page::Web,
            _ => Page::Root,
        })
    }

    pub fn key(&mut self, key: Key, ctx: &Ctx) -> Outcome {
        if key == Key::Esc {
            self.note.clear();
            return match self.parent() {
                Some(up) => {
                    self.go(up, ctx);
                    Outcome::Stay
                }
                None => Outcome::Close,
            };
        }
        if let Some(input) = &mut self.input {
            match key {
                Key::Backspace => {
                    input.pop();
                }
                Key::Char(c) if input.chars().count() < 100 => input.push(c),
                Key::Enter => return self.submit(ctx),
                _ => {}
            }
            return Outcome::Stay;
        }
        match key {
            Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::Down => self.selected = (self.selected + 1).min(self.rows.len().saturating_sub(1)),
            Key::Enter => {
                self.note.clear();
                let Some((_, item)) = self.rows.get(self.selected).cloned() else { return Outcome::Stay };
                match item {
                    Item::Go(page) => self.go(page, ctx),
                    Item::Set(k, v) => self.set(k, &v, ctx),
                    Item::RemoveAddon(id) => {
                        let dir = server_dir(&profile(ctx));
                        self.note = match addons::remove(&dir, &id, ctx.running) {
                            Ok(()) => "Removed. It is gone after the next start.".into(),
                            Err(e) => e,
                        };
                        self.go(Page::Addons, ctx);
                    }
                    Item::Do(effect) => {
                        // Slow jobs get a waiting page; their answer comes back through `finished` or `results`.
                        if matches!(effect, Effect::Backup | Effect::Restore(_) | Effect::InstallAddon(_) | Effect::Bedrock(_) | Effect::WebInvite | Effect::WebInvites | Effect::WebRemove(_)) {
                            self.note = "Working…".into();
                            self.go(Page::Working, ctx);
                        }
                        return Outcome::Do(effect);
                    }
                    Item::Info => {}
                }
            }
            _ => {}
        }
        Outcome::Stay
    }

    fn set(&mut self, key: &'static str, value: &str, ctx: &Ctx) {
        let p = profile(ctx);
        let kind = text(&p, "type");
        let is_bool = settings::settings_for(&kind).iter().any(|s| s.key == key && matches!(s.kind, Kind::Bool { .. }));
        let value = if is_bool { json!(value == "true") } else { json!(value) };
        let mut change = serde_json::Map::new();
        change.insert(key.to_string(), value);
        let result = settings::validate_settings_for(&kind, &Value::Object(change))
            .and_then(|lines| server_install::update_server_properties_safely(&server_dir(&p), &lines).map_err(|e| e.to_string()));
        match result {
            Ok(()) => {
                self.note = if ctx.running { "Saved. Restart the server to apply it.".into() } else { "Saved.".into() };
                let at = settings::settings_for(&kind).iter().position(|s| s.key == key).unwrap_or(0);
                self.go(Page::Settings, ctx);
                self.selected = at;
            }
            Err(e) => self.note = e,
        }
    }

    fn submit(&mut self, ctx: &Ctx) -> Outcome {
        let typed = self.input.clone().unwrap_or_default();
        match self.page.clone() {
            Page::Value(key) => self.set(key, &typed, ctx),
            Page::AddName => {
                let name = typed.trim().to_string();
                if !whitelist::is_valid_username(&name) {
                    self.note = "That is not a Minecraft name.".into();
                    return Outcome::Stay;
                }
                if ctx.running {
                    self.go(Page::Players, ctx);
                    self.note = format!("Asked the server to whitelist {name}.");
                    return Outcome::Do(Effect::Command(format!("whitelist add {name}")));
                }
                self.note = match whitelist::add_friends(&server_dir(&profile(ctx)), &name, false, None) {
                    Ok(_) => format!("{name} is on the whitelist, and the whitelist is on."),
                    Err(e) => e,
                };
                self.go(Page::Players, ctx);
            }
            Page::Search => {
                self.note = "Searching…".into();
                self.go(Page::Working, ctx);
                return Outcome::Do(Effect::Search(typed.trim().to_string()));
            }
            Page::NewAddress => {
                let name = typed.trim().to_lowercase();
                if name.is_empty() || name.len() > 32 || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
                    self.note = "Use letters, digits and - only (up to 32).".into();
                    return Outcome::Stay;
                }
                self.go(Page::Address, ctx);
                self.note = "Asked the relay. The answer appears in the console.".into();
                return Outcome::Do(Effect::ClaimAddress(name));
            }
            Page::ConfirmDelete { files } => {
                if typed.trim() != DELETE_WORD {
                    self.note = format!("Type {DELETE_WORD} exactly, or press esc.");
                } else if ctx.running {
                    self.note = "Stop the server first.".into();
                } else {
                    match delete(ctx, files) {
                        Ok(said) => return Outcome::Do(Effect::Deleted(said)),
                        Err(e) => self.note = e,
                    }
                }
            }
            _ => {}
        }
        Outcome::Stay
    }

    /// A search came back.
    pub fn results(&mut self, hits: Vec<Hit>, ctx: &Ctx) {
        self.note.clear();
        self.go(Page::Results(hits), ctx);
    }

    /// The list of invite links arrived.
    pub fn invites(&mut self, links: Vec<(i64, String)>, ctx: &Ctx) {
        self.note.clear();
        self.go(Page::Invites(links), ctx);
    }

    /// A slow job ended: say how, and show where it happened.
    pub fn finished(&mut self, effect: &Effect, note: String, ctx: &Ctx) {
        let page = match effect {
            Effect::Backup | Effect::Restore(_) => Page::Backups,
            Effect::Search(_) | Effect::InstallAddon(_) => Page::Addons,
            Effect::ClaimAddress(_) | Effect::ReleaseAddress => Page::Address,
            Effect::WebSet(_) | Effect::WebInvite | Effect::WebInvites | Effect::WebRemove(_) => Page::Web,
            _ => Page::Root,
        };
        self.go(page, ctx);
        self.note = note;
    }
}

/// True for a server whose world backups this app can make.
pub fn can_back_up(server_type: &str) -> bool {
    !bds::is_bedrock_server(server_type)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _data: tempfile::TempDir,
        server: tempfile::TempDir,
        ctx: Ctx,
    }

    fn fixture() -> Fixture {
        let data = tempfile::tempdir().unwrap();
        let server = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        std::fs::write(server.path().join("server.properties"), "motd=hi\npvp=true\nmax-players=20\nserver-port=25565\n").unwrap();
        std::fs::write(server.path().join("server.jar"), "x").unwrap();
        let p = profiles::create(data.path(), &json!({ "name": "alpha", "type": "paper", "version": "26.3", "serverDir": server.path().to_string_lossy(), "port": 25565, "minRamMb": 1024, "maxRamMb": 2048 })).unwrap();
        let ctx = Ctx { data: data.path().to_path_buf(), id: p["id"].as_str().unwrap().to_string(), running: false, online: Vec::new(), public: false, web: WebState::default() };
        Fixture { _data: data, server, ctx }
    }

    fn pick(m: &mut Menu, ctx: &Ctx, starts_with: &str) -> Outcome {
        let at = m.labels().iter().position(|l| l.starts_with(starts_with)).unwrap_or_else(|| panic!("no row {starts_with:?} in {:?}", m.labels()));
        m.selected = at;
        m.key(Key::Enter, ctx)
    }

    fn type_in(m: &mut Menu, ctx: &Ctx, text: &str) -> Outcome {
        while m.input.as_deref().is_some_and(|i| !i.is_empty()) {
            m.key(Key::Backspace, ctx);
        }
        for c in text.chars() {
            m.key(Key::Char(c), ctx);
        }
        m.key(Key::Enter, ctx)
    }

    fn properties(f: &Fixture) -> String {
        std::fs::read_to_string(f.server.path().join("server.properties")).unwrap()
    }

    #[test]
    fn settings_are_changed_in_server_properties() {
        let f = fixture();
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Settings");
        pick(&mut m, &f.ctx, "PvP");
        assert!(properties(&f).contains("pvp=false"));
        pick(&mut m, &f.ctx, "Max players");
        type_in(&mut m, &f.ctx, "5000");
        assert!(m.note.contains("between"), "{}", m.note);
        type_in(&mut m, &f.ctx, "8");
        assert!(properties(&f).contains("max-players=8") && properties(&f).contains("server-port=25565"));
        pick(&mut m, &f.ctx, "Game mode");
        pick(&mut m, &f.ctx, "creative");
        assert!(properties(&f).contains("gamemode=creative"));
    }

    #[test]
    fn a_name_can_be_whitelisted_while_stopped_and_bad_names_are_refused() {
        let f = fixture();
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Players");
        pick(&mut m, &f.ctx, "+ Add");
        type_in(&mut m, &f.ctx, "not a name!");
        assert!(m.note.contains("not a Minecraft name"));
        type_in(&mut m, &f.ctx, "Alex");
        assert!(m.labels().iter().any(|l| l.contains("Alex")));
        assert!(properties(&f).contains("white-list=true"));
    }

    #[test]
    fn an_online_player_gets_actions_only_while_the_server_runs() {
        let mut f = fixture();
        f.ctx.running = true;
        f.ctx.online = vec!["Alex".into()];
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Players");
        pick(&mut m, &f.ctx, "● Alex");
        assert_eq!(pick(&mut m, &f.ctx, "Kick"), Outcome::Do(Effect::PlayerAction { action: "kick", name: "Alex".into() }));
    }

    #[test]
    fn removing_from_the_list_keeps_the_files() {
        let f = fixture();
        let mut m = Menu::open_delete(&f.ctx);
        pick(&mut m, &f.ctx, "Only remove");
        assert_eq!(type_in(&mut m, &f.ctx, "yes"), Outcome::Stay);
        assert_eq!(profiles::list(&f.ctx.data).len(), 1, "only the exact word removes anything");
        assert!(matches!(type_in(&mut m, &f.ctx, "delete"), Outcome::Do(Effect::Deleted(_))));
        assert!(profiles::list(&f.ctx.data).is_empty());
        assert!(f.server.path().join("server.jar").is_file());
    }

    #[test]
    fn deleting_the_files_moves_them_to_the_trash() {
        let f = fixture();
        let mut m = Menu::open_delete(&f.ctx);
        pick(&mut m, &f.ctx, "Delete the server and its files");
        let out = type_in(&mut m, &f.ctx, "delete");
        assert!(matches!(out, Outcome::Do(Effect::Deleted(_))), "{out:?} {}", m.note);
        assert!(!f.server.path().join("server.jar").exists());
        // In the data folder, or beside the server when that is on another drive.
        let beside = f.server.path().parent().unwrap().join("voxelport-trash");
        let moved = [f.ctx.data.join("trash"), beside.clone()]
            .iter()
            .filter_map(|t| std::fs::read_dir(t).ok())
            .flatten()
            .map(|e| e.unwrap().path())
            .find(|p| p.join("server.jar").is_file())
            .expect("the files can be put back");
        std::fs::remove_dir_all(moved).unwrap();
        let _ = std::fs::remove_dir(beside);
    }

    #[test]
    fn a_running_server_cannot_be_deleted() {
        let mut f = fixture();
        f.ctx.running = true;
        let m = Menu::open_delete(&f.ctx);
        assert_eq!(m.labels(), ["Stop the server before deleting it."]);
    }

    #[test]
    fn files_can_be_browsed_and_a_text_file_opened_for_editing() {
        let f = fixture();
        std::fs::create_dir(f.server.path().join("plugins")).unwrap();
        std::fs::write(f.server.path().join("plugins").join("a.yml"), "x: 1").unwrap();
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Files");
        pick(&mut m, &f.ctx, "plugins/");
        assert!(matches!(pick(&mut m, &f.ctx, "a.yml"), Outcome::Do(Effect::Edit(p)) if p.ends_with("a.yml")));
        m.key(Key::Esc, &f.ctx);
        assert!(m.labels().contains(&"plugins/"), "esc goes up one folder");
        assert_eq!(pick(&mut m, &f.ctx, "server.jar"), Outcome::Stay, "a jar is not opened");
    }

    #[test]
    fn an_address_needs_a_public_server_and_a_sensible_name() {
        let mut f = fixture();
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Custom address");
        assert!(m.labels()[0].starts_with("Make this server public"));
        f.ctx.public = true;
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Custom address");
        pick(&mut m, &f.ctx, "+ Choose");
        assert_eq!(type_in(&mut m, &f.ctx, "my server!"), Outcome::Stay);
        assert_eq!(type_in(&mut m, &f.ctx, "Traz-SMP"), Outcome::Do(Effect::ClaimAddress("traz-smp".into())));
    }

    #[test]
    fn bedrock_can_be_switched_on_for_paper() {
        let f = fixture();
        let mut m = Menu::open(&f.ctx);
        assert_eq!(pick(&mut m, &f.ctx, "Bedrock players: off"), Outcome::Do(Effect::Bedrock(true)));
    }

    #[test]
    fn web_control_needs_a_sign_in_and_offers_links_only_when_on() {
        let mut f = fixture();
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Web control");
        assert!(m.labels()[0].starts_with("Press d"));
        f.ctx.web.allowed = true;
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Web control");
        assert_eq!(pick(&mut m, &f.ctx, "Turn on"), Outcome::Do(Effect::WebSet(true)));
        f.ctx.web.on = true;
        m.finished(&Effect::WebSet(true), "On.".into(), &f.ctx);
        assert_eq!(pick(&mut m, &f.ctx, "Make an invite"), Outcome::Do(Effect::WebInvite));
        m.invites(vec![(4, "terminal (used 0 times)".into())], &f.ctx);
        assert_eq!(pick(&mut m, &f.ctx, "terminal"), Outcome::Do(Effect::WebRemove(4)));
    }

    #[test]
    fn esc_walks_back_and_then_closes() {
        let f = fixture();
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Settings");
        pick(&mut m, &f.ctx, "Game mode");
        assert_eq!(m.key(Key::Esc, &f.ctx), Outcome::Stay);
        assert_eq!(m.key(Key::Esc, &f.ctx), Outcome::Stay);
        assert_eq!(m.key(Key::Esc, &f.ctx), Outcome::Close);
    }

    #[test]
    fn backups_and_plugins_are_offered_where_they_make_sense() {
        let mut f = fixture();
        let mut m = Menu::open(&f.ctx);
        assert!(m.labels().contains(&"Plugins"));
        pick(&mut m, &f.ctx, "Backups");
        assert_eq!(pick(&mut m, &f.ctx, "+ Back up"), Outcome::Do(Effect::Backup));
        m.finished(&Effect::Backup, "Backed up.".into(), &f.ctx);
        assert_eq!(m.note, "Backed up.");
        f.ctx.running = true;
        let mut m = Menu::open(&f.ctx);
        pick(&mut m, &f.ctx, "Backups");
        assert!(m.labels()[0].starts_with("Stop the server"));
    }
}

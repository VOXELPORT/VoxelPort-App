//! Web control: buttons on web.voxelport.in that this app carries out. The long poll, the four allowed actions and the
//! console cleaning are `voxelport_core::webcontrol`; this file connects them to the app. The server lives in the main
//! loop, so an action is handed to it as a [`Request`] and answered from there.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use voxelport_core::account::{ApiReply, AppAccount};
use voxelport_core::identity::short_id;
use voxelport_core::webcontrol::{Actions, BoxFut, Link, Outcome, RemoteControl, Report};

const CALL: Duration = Duration::from_secs(15);

/// `(on, which server)` as saved, in the same place and shape as the window app. Anything unexpected reads as off.
pub fn saved(data: &Path) -> (bool, Option<String>) {
    let doc: Value = std::fs::read_to_string(data.join("preferences.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let id = doc["webControl"]["profileId"].as_str().filter(|s| !s.is_empty() && s.len() <= 80).map(String::from);
    (doc["webControl"]["enabled"] == true && id.is_some(), id)
}

pub fn save(data: &Path, on: bool, id: Option<&str>) -> std::io::Result<()> {
    let file = data.join("preferences.json");
    // Other preferences live in the same file: only this one changes.
    let mut doc = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    doc["webControl"] = json!({ "enabled": on, "profileId": id });
    std::fs::write(file, doc.to_string())
}

/// The word the web page understands for what the app is doing with the chosen server.
pub fn status_word(this_one_is_active: bool, app_status: &str) -> &'static str {
    if !this_one_is_active {
        return "stopped";
    }
    match app_status {
        "online" => "online",
        "stopping" => "stopping",
        "crashed" => "crashed",
        "stopped" => "stopped",
        _ => "starting", // preparing, starting, restarting
    }
}

/// A button pressed on the web, waiting for the main loop to carry it out.
pub struct Request {
    pub action: String,
    pub player: Option<String>,
    pub reply: oneshot::Sender<Outcome>,
}

#[derive(Default)]
struct Shared {
    status: &'static str,
    players: Vec<String>,
    lines: Vec<String>,
}

struct Bridge {
    account: AppAccount,
    vp_id: String,
    allowed: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
    requests: mpsc::UnboundedSender<Request>,
}

impl Link for Bridge {
    fn request(&self, method: &'static str, path: String, body: Option<Value>, timeout: Duration) -> BoxFut<'_, ApiReply> {
        Box::pin(async move { self.account.request(method, &path, body, timeout).await })
    }
}

impl Actions for Bridge {
    fn run<'a>(&'a self, action: &'a str, arg: Option<&'a str>) -> BoxFut<'a, Outcome> {
        Box::pin(async move {
            let (reply, answer) = oneshot::channel();
            let sent = self.requests.send(Request { action: action.into(), player: arg.map(str::to_string), reply });
            match (sent, answer.await) {
                (Ok(()), Ok(outcome)) => outcome,
                _ => Outcome::err("The app is closing."),
            }
        })
    }

    fn report(&self) -> Report {
        let s = self.shared.lock().unwrap();
        let status = if s.status.is_empty() { "stopped" } else { s.status };
        Report { status: status.into(), players: s.players.clone(), lines: s.lines.clone() }
    }

    fn is_allowed(&self) -> bool {
        self.allowed.load(Ordering::SeqCst)
    }

    fn vp_id(&self) -> String {
        self.vp_id.clone()
    }

    fn on_event(&self, _: &str, _: Option<&str>, _: bool) {}
}

pub struct Web {
    account: AppAccount,
    vp_id: String,
    allowed: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
    requests: mpsc::UnboundedSender<Request>,
    running: Option<Arc<RemoteControl>>,
}

impl Web {
    pub fn new(account: AppAccount, device_token: &str) -> (Self, mpsc::UnboundedReceiver<Request>) {
        let (requests, incoming) = mpsc::unbounded_channel();
        let web = Self { account, vp_id: short_id(device_token), allowed: Arc::default(), shared: Arc::default(), requests, running: None };
        (web, incoming)
    }

    /// Starts or stops listening to match the saved choice and the account.
    pub fn sync(&mut self, on: bool, allowed: bool) {
        self.allowed.store(allowed, Ordering::SeqCst);
        let finished = self.running.as_ref().is_some_and(|r| !r.snapshot().running);
        if !on || !allowed || finished {
            if let Some(r) = self.running.take() {
                r.stop();
            }
        }
        if on && allowed && self.running.is_none() {
            let bridge = Arc::new(Bridge {
                account: self.account.clone(),
                vp_id: self.vp_id.clone(),
                allowed: self.allowed.clone(),
                shared: self.shared.clone(),
                requests: self.requests.clone(),
            });
            let control = RemoteControl::new(bridge.clone(), bridge);
            self.running = Some(control.clone());
            tokio::spawn(control.run());
        }
    }

    pub fn is_listening(&self) -> bool {
        self.running.is_some()
    }

    /// False once the service has said the owner is not Supporter+.
    pub fn perk(&self) -> Option<bool> {
        self.running.as_ref().and_then(|r| r.snapshot().perk)
    }

    /// What the page may be shown; the core removes addresses and secrets before any of it leaves.
    pub fn publish(&self, status: &'static str, players: Vec<String>, lines: Vec<String>) {
        let skip = lines.len().saturating_sub(100);
        *self.shared.lock().unwrap() = Shared { status, players, lines: lines[skip..].to_vec() };
    }

    /// The calls for invite links, made with this app's own session.
    pub fn invites(&self) -> Invites {
        Invites { account: self.account.clone(), vp_id: self.vp_id.clone() }
    }
}

pub struct Invites {
    account: AppAccount,
    vp_id: String,
}

fn problem(r: &ApiReply) -> String {
    match r.status {
        0 => "The accounts service could not be reached.".into(),
        401 => "Sign in with Discord again (press d).".into(),
        _ => r.json["error"].as_str().unwrap_or("Could not do that.").chars().filter(|c| !c.is_control()).collect(),
    }
}

impl Invites {
    /// A new link that lasts 7 days.
    pub async fn create(&self) -> Result<String, String> {
        let r = self.account.request("POST", "/api/app/control/invites", Some(json!({ "vp": self.vp_id, "label": "terminal", "days": 7 })), CALL).await;
        let url = r.json["url"].as_str().filter(|u| u.starts_with("http") && u.chars().all(|c| !c.is_control() && c != ' '));
        match url {
            Some(url) if r.ok => Ok(url.to_string()),
            _ => Err(problem(&r)),
        }
    }

    /// `(id, what to show)` for each link that still works.
    pub async fn list(&self) -> Result<Vec<(i64, String)>, String> {
        let r = self.account.request("GET", &format!("/api/app/control/invites?vp={}", self.vp_id), None, CALL).await;
        if !r.ok {
            return Err(problem(&r));
        }
        Ok(r.json["invites"].as_array().into_iter().flatten().filter_map(|i| Some((i["id"].as_i64()?, describe(i)))).collect())
    }

    pub async fn remove(&self, id: i64) -> Result<(), String> {
        let r = self.account.request("DELETE", &format!("/api/app/control/invites/{id}?vp={}", self.vp_id), None, CALL).await;
        if r.ok { Ok(()) } else { Err(problem(&r)) }
    }
}

/// What to tell the person after switching web control on, given what the service answered when asked about this server.
pub fn after_turning_on(check: &Result<Vec<(i64, String)>, String>) -> String {
    match check {
        // The website has its own switch, needed even by the owner.
        Ok(_) => "On. Now open web.voxelport.in, and on this server's card tick \"Let friends control this server\".".into(),
        Err(e) if e.contains("not on your account") => "This computer is not linked to your account, usually because it already has 10 devices. At accounts.voxelport.in/dashboard.html press Unlink on an old one, then press d here to sign in again.".into(),
        Err(e) => format!("On, but: {e}"),
    }
}

fn describe(invite: &Value) -> String {
    let label: String = invite["label"].as_str().unwrap_or("link").chars().filter(|c| !c.is_control()).take(30).collect();
    let uses = invite["uses"].as_i64().unwrap_or(0);
    format!("{} (used {uses} times)", if label.is_empty() { "link".to_string() } else { label })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_saved_without_losing_other_preferences() {
        let data = tempfile::tempdir().unwrap();
        assert_eq!(saved(data.path()), (false, None));
        std::fs::write(data.path().join("preferences.json"), r#"{"region":"eu"}"#).unwrap();
        save(data.path(), true, Some("abc")).unwrap();
        assert_eq!(saved(data.path()), (true, Some("abc".into())));
        assert!(std::fs::read_to_string(data.path().join("preferences.json")).unwrap().contains("\"region\":\"eu\""));
        save(data.path(), true, None).unwrap();
        assert_eq!(saved(data.path()).0, false, "on needs a server");
    }

    #[test]
    fn turning_it_on_says_what_to_do_next() {
        let linked = after_turning_on(&Ok(Vec::new()));
        assert!(linked.contains("Let friends control this server"), "{linked}");
        let full = after_turning_on(&Err("This server is not on your account.".into()));
        assert!(full.contains("Unlink") && full.contains("press d"), "{full}");
        assert_eq!(after_turning_on(&Err("The accounts service could not be reached.".into())), "On, but: The accounts service could not be reached.");
    }

    #[test]
    fn the_page_hears_only_words_it_knows() {
        for (app, word) in [("preparing", "starting"), ("starting", "starting"), ("restarting", "starting"), ("online", "online"), ("stopping", "stopping"), ("crashed", "crashed")] {
            assert_eq!(status_word(true, app), word, "{app}");
        }
        assert_eq!(status_word(false, "online"), "stopped", "another server running is not this one");
    }
}

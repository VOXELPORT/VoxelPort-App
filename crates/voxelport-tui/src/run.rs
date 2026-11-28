//! The live loop: keys in, server events in, screen out.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use ratatui::crossterm::event::{self, Event as Term, KeyCode, KeyEventKind, KeyModifiers};
use voxelport_core::server_process::{Event, ServerProcess, StopPolicy};
use voxelport_core::tunnel::{StartParams, Tunnel, TunnelEvent};
use voxelport_core::profiles;

use crate::app::{Action, App, Key};
use crate::jobs;
use crate::menu::{Ctx, Effect, Menu, Outcome};
use crate::online::{self, Online};
use crate::setup::{self, Launch};
use crate::ui;
use crate::wizard::Wizard;

async fn launch(server: &ServerProcess, launch: Launch) -> Result<(), String> {
    match launch {
        Launch::Java(cfg) => server.start(&cfg).await,
        Launch::Bedrock(dir) => server.start_bedrock(&dir).await,
    }
    .map_err(|e| e.to_string())
}

fn key_of(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Tab => Key::Tab,
        KeyCode::Char(c) => Key::Char(c),
        _ => return None,
    })
}

/// Ask again as often as the window app does.
const RECHECK: Duration = Duration::from_secs(15 * 60);
/// How long quitting waits for the relay to hear the goodbye.
const GOODBYE: Duration = Duration::from_secs(3);

enum Note {
    SignInUrl(String),
    SignedIn(Result<(), String>),
    Checked,
    Route(u64, Vec<String>, &'static str),
    /// A line about something being prepared, for the console.
    Preparing(String),
    Launch(u64, Result<Launch, String>),
    Versions(&'static str, Result<Vec<String>, String>),
    Installing(String),
    Installed(Result<String, String>),
    Job(String, Effect, Result<String, String>),
    Found(String, Effect, Result<Vec<crate::menu::Hit>, String>),
}

fn context(data: &Path, id: &str, app: &App, server: &ServerProcess) -> Ctx {
    let mine = app.running.as_deref() == Some(id);
    Ctx { data: data.to_path_buf(), id: id.to_string(), running: mine, online: if mine { server.online_names() } else { Vec::new() } }
}

/// Opens a text file in the person's editor and waits. The app's own key reading stops meanwhile, so a terminal editor
/// gets every key.
fn edit(path: &Path, paused: &AtomicBool) -> Result<(), String> {
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_else(|_| if cfg!(windows) { "notepad".into() } else { "nano".into() });
    paused.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(150));
    ratatui::restore();
    println!("Editing {} - close the editor to come back.", path.display());
    let result = std::process::Command::new(&editor).arg(path).status();
    let _ = ratatui::try_init();
    paused.store(false, Ordering::SeqCst);
    result.map(|_| ()).map_err(|e| format!("Couldn't open {editor}: {e}"))
}

/// The public side of the running server. `attempt` marks which "make public" an answer belongs to, so one that
/// arrives after the server stopped is ignored.
#[derive(Default)]
struct Public {
    attempt: u64,
    tunnel: Option<Tunnel>,
    events: Option<tokio::sync::mpsc::UnboundedReceiver<TunnelEvent>>,
    host: &'static str,
}

impl Public {
    fn close(&mut self, app: &mut App) {
        self.attempt += 1;
        if let Some(t) = &self.tunnel {
            t.stop();
        }
        app.public = None;
    }

    fn open(&mut self, urls: Vec<String>, host: &'static str, token: String, port: u16) {
        let (tunnel, events) = Tunnel::new();
        tunnel.start(StartParams {
            relay_urls: urls,
            token,
            local_port: port,
            client: Some(format!("terminal/{}", env!("CARGO_PKG_VERSION"))),
            ..Default::default()
        });
        self.tunnel = Some(tunnel);
        self.events = Some(events);
        self.host = host;
    }

    async fn event(&mut self) -> Option<TunnelEvent> {
        match &mut self.events {
            Some(rx) => rx.recv().await,
            None => std::future::pending().await,
        }
    }

    fn show(&mut self, ev: Option<TunnelEvent>, app: &mut App) {
        match ev {
            Some(TunnelEvent::Assigned { port, .. }) if app.public.is_some() => {
                let address = format!("{}:{port}", self.host);
                app.log(format!("[VoxelPort] Public address: {address}"));
                app.public = Some(address);
            }
            Some(TunnelEvent::Log(line)) => app.log(format!("[VoxelPort] {line}")),
            Some(TunnelEvent::Error(e)) => {
                app.log(format!("[VoxelPort] {e}"));
                app.message = e;
            }
            Some(TunnelEvent::Notice { message, .. }) => app.log(format!("[VoxelPort] {message}")),
            Some(TunnelEvent::Stopped) | None => {
                self.events = None;
                self.tunnel = None;
                app.public = None;
            }
            _ => {}
        }
    }
}

fn account_state(online: &Online, app: &mut App) {
    app.allowed = online.gate().allowed;
    app.account = online.label();
}

fn stopped(app: &mut App) {
    app.running = None;
    app.input = None;
    app.players = 0;
}

pub async fn run(data: PathBuf, mut app: App) -> Result<(), String> {
    let (server, mut events) = ServerProcess::new(StopPolicy { grace: Duration::from_secs(30) });
    // The terminal library reads keys by blocking, so it gets a thread of its own.
    let (tx, mut keys) = tokio::sync::mpsc::unbounded_channel();
    let paused = Arc::new(AtomicBool::new(false));
    let reader_paused = paused.clone();
    std::thread::spawn(move || loop {
        if reader_paused.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        match event::poll(Duration::from_millis(100)) {
            Ok(false) => {}
            Ok(true) => {
                if !event::read().is_ok_and(|e| tx.send(e).is_ok()) {
                    break;
                }
            }
            Err(_) => break,
        }
    });
    // Which server the open options menu is about.
    let mut menu_for = String::new();
    let (notes_tx, mut notes) = tokio::sync::mpsc::unbounded_channel();
    let url_tx = notes_tx.clone();
    let online = Online::new(&data, move |url| {
        let _ = url_tx.send(Note::SignInUrl(url));
    });
    let account = online.account.clone();
    let checked = notes_tx.clone();
    tokio::spawn(async move {
        loop {
            account.refresh_config().await;
            account.refresh_status().await;
            if checked.send(Note::Checked).is_err() {
                break;
            }
            tokio::time::sleep(RECHECK).await;
        }
    });
    let mut public = Public::default();
    // Which start is being prepared; stopping moves it on, so a late answer starts nothing.
    let mut starting: u64 = 0;
    let mut port: u16 = 25565;
    account_state(&online, &mut app);
    // init() also restores the terminal if the program panics.
    let mut terminal = ratatui::try_init().map_err(|e| format!("This needs an interactive terminal ({e})."))?;
    let result = loop {
        if let Err(e) = terminal.draw(|f| ui::draw(f, &app)) {
            break Err(e.to_string());
        }
        // A server that is no longer running has nothing to be public.
        if app.running.is_none() && app.public.is_some() {
            public.close(&mut app);
        }
        tokio::select! {
            ev = public.event() => public.show(ev, &mut app),
            Some(note) = notes.recv() => match note {
                Note::SignInUrl(url) => app.sign_in_url = Some(url),
                Note::SignedIn(result) => {
                    app.sign_in_url = None;
                    account_state(&online, &mut app);
                    app.message = match result {
                        Ok(()) => "Signed in.".into(),
                        Err(e) => format!("Sign-in did not finish ({e}). Press d to try again."),
                    };
                }
                Note::Checked => account_state(&online, &mut app),
                Note::Preparing(line) => app.log(format!("[VoxelPort] {line}")),
                Note::Launch(attempt, ready) => {
                    if attempt == starting && app.running.is_some() {
                        let result = match ready {
                            Ok(ready) => launch(&server, ready).await,
                            Err(e) => Err(e),
                        };
                        if let Err(e) = result {
                            stopped(&mut app);
                            app.log(format!("[VoxelPort] {e}"));
                            app.message = e;
                        }
                    }
                }
                Note::Versions(kind, list) => match list {
                    Ok(list) => {
                        if let Some(w) = &mut app.wizard {
                            w.versions(kind, list);
                        }
                    }
                    Err(e) => {
                        app.wizard = None;
                        app.message = format!("Couldn't get the versions: {e}");
                    }
                },
                Note::Installing(progress) => {
                    if let Some(Wizard::Installing { progress: shown }) = &mut app.wizard {
                        *shown = progress;
                    }
                }
                Note::Job(id, effect, result) => {
                    let said = result.unwrap_or_else(|e| e);
                    let ctx = context(&data, &id, &app, &server);
                    match &mut app.menu {
                        Some(menu) if menu_for == id => menu.finished(&effect, said, &ctx),
                        _ => app.message = said,
                    }
                }
                Note::Found(id, effect, result) => {
                    let ctx = context(&data, &id, &app, &server);
                    if let Some(menu) = app.menu.as_mut().filter(|_| menu_for == id) {
                        match result {
                            Ok(hits) => menu.results(hits, &ctx),
                            Err(e) => menu.finished(&effect, e, &ctx),
                        }
                    }
                }
                Note::Installed(result) => {
                    app.wizard = None;
                    match result {
                        Ok(name) => {
                            app.servers = crate::servers(&data);
                            app.selected = app.servers.len().saturating_sub(1);
                            app.message = format!("{name} is ready. Press s to start it.");
                        }
                        Err(e) => app.message = format!("Install failed: {e}"),
                    }
                }
                Note::Route(attempt, urls, host) => {
                    if attempt == public.attempt && app.public.is_some() {
                        public.open(urls, host, online.token.clone(), port);
                    }
                }
            },
            Some(ev) = events.recv() => match ev {
                Event::Log(line) => app.log(line),
                Event::Players(n) => app.players = n,
                Event::Status(s) => {
                    app.status = s.as_str().to_string();
                    if !server.is_running() {
                        stopped(&mut app);
                    }
                }
                Event::Exit(_) => stopped(&mut app),
                Event::Names(_) => {}
            },
            Some(term) = keys.recv() => {
                let Term::Key(k) = term else { continue };
                if k.kind != KeyEventKind::Press {
                    continue;
                }
                // An open options menu takes every key (Ctrl+C closes it).
                if app.menu.is_some() && !k.modifiers.contains(KeyModifiers::CONTROL) {
                    let Some(key) = key_of(k.code) else { continue };
                    let ctx = context(&data, &menu_for, &app, &server);
                    let outcome = app.menu.as_mut().map(|m| m.key(key, &ctx)).unwrap_or(Outcome::Stay);
                    match outcome {
                        Outcome::Stay => app.servers = crate::servers(&data),
                        Outcome::Close => app.menu = None,
                        Outcome::Do(effect) => match effect {
                            Effect::Memory => {
                                app.menu = None;
                                match app.servers.iter().find(|s| s.id == menu_for) {
                                    Some(s) if app.running.as_deref() != Some(&s.id) => app.wizard = Some(Wizard::change_ram(s.id.clone(), s.ram_mb)),
                                    _ => app.message = "Stop the server before changing its memory.".into(),
                                }
                            }
                            Effect::Deleted(said) => {
                                app.menu = None;
                                app.servers = crate::servers(&data);
                                app.selected = app.selected.min(app.servers.len().saturating_sub(1));
                                app.console.clear();
                                app.message = said;
                            }
                            Effect::Command(line) => {
                                if !server.send_command(&line).await {
                                    app.message = "The server did not take that command.".into();
                                }
                            }
                            Effect::PlayerAction { action, name } => {
                                let sent = server.player_action(action, &name).await;
                                if let Some(menu) = &mut app.menu {
                                    menu.note = if sent { format!("Sent: {action} {name}") } else { "The server did not take that.".into() };
                                }
                            }
                            Effect::Edit(path) => {
                                let result = edit(&path, &paused);
                                let _ = terminal.clear();
                                if let Some(menu) = &mut app.menu {
                                    menu.note = match result {
                                        Ok(()) if ctx.running => "Restart the server to apply changes.".into(),
                                        Ok(()) => String::new(),
                                        Err(e) => e,
                                    };
                                }
                            }
                            slow => {
                                let (tx, data, id) = (notes_tx.clone(), data.clone(), menu_for.clone());
                                let running = ctx.running;
                                tokio::task::spawn_blocking(move || {
                                    let note = match &slow {
                                        Effect::Search(query) => Note::Found(id.clone(), slow.clone(), jobs::search(&data, &id, query)),
                                        Effect::Backup => Note::Job(id.clone(), slow.clone(), jobs::backup(&data, &id)),
                                        Effect::Restore(name) => Note::Job(id.clone(), slow.clone(), jobs::restore(&data, &id, name)),
                                        Effect::InstallAddon(hit) => Note::Job(id.clone(), slow.clone(), jobs::install_addon(&data, &id, hit, running)),
                                        _ => return,
                                    };
                                    let _ = tx.send(note);
                                });
                            }
                        },
                    }
                    continue;
                }
                let action = if k.modifiers.contains(KeyModifiers::CONTROL) {
                    if k.code != KeyCode::Char('c') {
                        continue;
                    }
                    app.interrupt()
                } else {
                    key_of(k.code).and_then(|key| app.key(key))
                };
                match action {
                    Some(Action::Quit) => break Ok(()),
                    Some(Action::Start(id)) => {
                        app.console.clear();
                        app.running = Some(id.clone());
                        app.status = "preparing".into();
                        port = profiles::get(&data, &id).and_then(|p| p["port"].as_u64()).and_then(|p| u16::try_from(p).ok()).unwrap_or(25565);
                        // Java may have to be downloaded first, which must not freeze the screen.
                        starting += 1;
                        let (attempt, tx, data) = (starting, notes_tx.clone(), data.clone());
                        tokio::spawn(async move {
                            let say = tx.clone();
                            let ready = setup::prepare(&data, &id, move |line| {
                                let _ = say.send(Note::Preparing(line));
                            })
                            .await;
                            let _ = tx.send(Note::Launch(attempt, ready));
                        });
                    }
                    Some(Action::Stop) => {
                        starting += 1;
                        if server.is_running() {
                            let server = server.clone();
                            tokio::spawn(async move { server.stop().await });
                        } else {
                            stopped(&mut app); // still preparing: nothing to stop
                        }
                    }
                    Some(Action::LoadVersions(kind)) => {
                        let tx = notes_tx.clone();
                        tokio::task::spawn_blocking(move || {
                            let _ = tx.send(Note::Versions(kind, setup::versions(kind)));
                        });
                    }
                    Some(Action::Options(id)) => {
                        app.menu = Some(Menu::open(&context(&data, &id, &app, &server)));
                        menu_for = id;
                    }
                    Some(Action::Delete(id)) => {
                        app.menu = Some(Menu::open_delete(&context(&data, &id, &app, &server)));
                        menu_for = id;
                    }
                    Some(Action::SetRam { id, ram_mb }) => match setup::set_ram(&data, &id, ram_mb) {
                        Ok(()) => {
                            app.servers = crate::servers(&data);
                            app.message = "Memory saved. It applies the next time the server starts.".into();
                        }
                        Err(e) => app.message = format!("Couldn't save: {e}"),
                    },
                    Some(Action::Install { kind, version, name, ram_mb }) => {
                        let (tx, data) = (notes_tx.clone(), data.clone());
                        tokio::task::spawn_blocking(move || {
                            let say = tx.clone();
                            let result = setup::install(&data, kind, &version, &name, ram_mb, &move |line| {
                                let _ = say.send(Note::Installing(line));
                            });
                            let _ = tx.send(Note::Installed(result));
                        });
                    }
                    Some(Action::Command(line)) => {
                        if !server.send_command(&line).await {
                            app.message = "The server did not take that command.".into();
                        }
                    }
                    Some(Action::GoPublic) => {
                        // A tunnel still saying goodbye would fight the new one for this install's address.
                        if public.tunnel.as_ref().is_some_and(Tunnel::is_live) {
                            app.message = "Still disconnecting. Press p again in a moment.".into();
                            continue;
                        }
                        app.public = Some("connecting".into());
                        public.attempt += 1;
                        let (attempt, tx) = (public.attempt, notes_tx.clone());
                        tokio::spawn(async move {
                            let (urls, host) = online::route().await;
                            let _ = tx.send(Note::Route(attempt, urls, host));
                        });
                    }
                    Some(Action::GoPrivate) => public.close(&mut app),
                    Some(Action::SignIn) => {
                        let (account, tx) = (online.account.clone(), notes_tx.clone());
                        tokio::spawn(async move {
                            let r = account.sign_in().await;
                            let result = if r["ok"] == true { Ok(()) } else { Err(r["error"].as_str().unwrap_or("unknown").to_string()) };
                            account.refresh_config().await;
                            account.refresh_status().await;
                            let _ = tx.send(Note::SignedIn(result));
                        });
                    }
                    Some(Action::CancelSignIn) => online.account.cancel_sign_in(),
                    None => {}
                }
            }
        }
    };
    ratatui::restore();
    // Say goodbye to the relay, so the address is not held by a connection that no longer exists.
    if let Some(tunnel) = public.tunnel.take() {
        tunnel.stop();
        let deadline = tokio::time::Instant::now() + GOODBYE;
        while tunnel.is_live() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    result
}

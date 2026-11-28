//! The live loop: keys in, server events in, screen out.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ratatui::crossterm::event::{self, Event as Term, KeyCode, KeyEventKind, KeyModifiers};
use voxelport_core::server_process::{Event, ServerProcess, StartConfig, StopPolicy};
use voxelport_core::{bds, java, profiles};

use crate::app::{Action, App, Key};
use crate::ui;

async fn start(server: &ServerProcess, data: &Path, id: &str) -> Result<(), String> {
    let profile = profiles::get(data, id).ok_or("Server profile not found.")?;
    let dir = PathBuf::from(profile["serverDir"].as_str().unwrap_or_default());
    if bds::is_bedrock_server(profile["type"].as_str().unwrap_or_default()) {
        return server.start_bedrock(&dir).await.map_err(|e| e.to_string());
    }
    let version = profile["version"].as_str().filter(|v| *v != "unknown");
    let found = java::resolve(data, version, profile["javaMajor"].as_u64().unwrap_or(0) as u32).await;
    if !found.satisfied {
        return Err(format!("This server needs Java {}. Install it and try again.", found.required));
    }
    let ram = |k: &str, or: u32| profile[k].as_u64().map_or(or, |v| v as u32);
    let mut cfg = StartConfig::new(dir, ram("minRamMb", 1024), ram("maxRamMb", 2048));
    cfg.java_path = found.java_path;
    server.start(&cfg).await.map_err(|e| e.to_string())
}

fn key_of(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Char(c) => Key::Char(c),
        _ => return None,
    })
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
    std::thread::spawn(move || {
        while let Ok(e) = event::read() {
            if tx.send(e).is_err() {
                break;
            }
        }
    });
    // init() also restores the terminal if the program panics.
    let mut terminal = ratatui::init();
    let result = loop {
        if let Err(e) = terminal.draw(|f| ui::draw(f, &app)) {
            break Err(e.to_string());
        }
        tokio::select! {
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
                // Ctrl+C is the same as asking to quit: a running server is never abandoned.
                let key = if k.modifiers.contains(KeyModifiers::CONTROL) {
                    if k.code != KeyCode::Char('c') {
                        continue;
                    }
                    app.input = None;
                    Some(Key::Char('q'))
                } else {
                    key_of(k.code)
                };
                match key.and_then(|key| app.key(key)) {
                    Some(Action::Quit) => break Ok(()),
                    Some(Action::Start(id)) => {
                        app.console.clear();
                        app.running = Some(id.clone());
                        app.status = "starting".into();
                        if let Err(e) = start(&server, &data, &id).await {
                            stopped(&mut app);
                            app.message = e;
                        }
                    }
                    Some(Action::Stop) => {
                        let server = server.clone();
                        tokio::spawn(async move { server.stop().await });
                    }
                    Some(Action::Command(line)) => {
                        if !server.send_command(&line).await {
                            app.message = "The server did not take that command.".into();
                        }
                    }
                    None => {}
                }
            }
        }
    };
    ratatui::restore();
    result
}

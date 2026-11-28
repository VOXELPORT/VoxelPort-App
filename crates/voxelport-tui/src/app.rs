//! What the screen shows and what each key does. No terminal and no processes here, so all of it is testable.

use std::collections::VecDeque;

use crate::wizard::{Step, Wizard};

pub const CONSOLE_LINES: usize = 500;

#[derive(Debug, Clone)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Enter,
    Esc,
    Backspace,
    Char(char),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Start(String),
    Stop,
    Command(String),
    GoPublic,
    GoPrivate,
    SignIn,
    CancelSignIn,
    LoadVersions(&'static str),
    Install { kind: &'static str, version: String, name: String },
    Quit,
}

#[derive(Debug)]
pub struct App {
    pub servers: Vec<Server>,
    pub selected: usize,
    /// The id of the server that is running (or starting, or stopping).
    pub running: Option<String>,
    pub status: String,
    pub players: usize,
    pub console: VecDeque<String>,
    /// Some while a command is being typed.
    pub input: Option<String>,
    pub message: String,
    /// Whether the Discord rule lets this install host publicly right now.
    pub allowed: bool,
    /// What the header says about the Discord account.
    pub account: String,
    /// Some from the moment a server is being made public: "connecting" or the address players use.
    pub public: Option<String>,
    /// Some while a Discord sign-in waits for the browser.
    pub sign_in_url: Option<String>,
    /// Some while a new server is being set up.
    pub wizard: Option<Wizard>,
}

impl App {
    pub fn new(servers: Vec<Server>) -> Self {
        Self { servers, selected: 0, running: None, status: "stopped".into(), players: 0, console: VecDeque::new(), input: None, message: String::new(), allowed: false, account: String::new(), public: None, sign_in_url: None, wizard: None }
    }

    /// Control characters are dropped, so nothing a server (or a player in chat) prints can drive the terminal.
    pub fn log(&mut self, line: String) {
        let clean: String = line.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        self.console.push_back(clean);
        while self.console.len() > CONSOLE_LINES {
            self.console.pop_front();
        }
    }

    /// Ctrl+C: closes whatever is open; with nothing open it asks to quit, so a running server is never abandoned.
    pub fn interrupt(&mut self) -> Option<Action> {
        if self.sign_in_url.is_some() || self.wizard.is_some() {
            return self.key(Key::Esc);
        }
        self.input = None;
        self.key(Key::Char('q'))
    }

    pub fn key(&mut self, key: Key) -> Option<Action> {
        self.message.clear();
        if self.sign_in_url.is_some() {
            if key == Key::Esc {
                self.sign_in_url = None;
                return Some(Action::CancelSignIn);
            }
            return None;
        }
        if let Some(wizard) = &mut self.wizard {
            return match wizard.key(key) {
                Step::Stay => None,
                Step::Close => {
                    self.wizard = None;
                    None
                }
                Step::LoadVersions(kind) => Some(Action::LoadVersions(kind)),
                Step::Install { kind, version, name } => Some(Action::Install { kind, version, name }),
            };
        }
        if let Some(input) = &mut self.input {
            match key {
                Key::Esc => self.input = None,
                Key::Backspace => {
                    input.pop();
                }
                Key::Char(c) => input.push(c),
                Key::Enter if !input.trim().is_empty() => return Some(Action::Command(std::mem::take(input))),
                _ => {}
            }
            return None;
        }
        match key {
            Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::Down => self.selected = (self.selected + 1).min(self.servers.len().saturating_sub(1)),
            Key::Char('s') => {
                return match &self.running {
                    Some(_) => Some(Action::Stop),
                    None => self.servers.get(self.selected).map(|s| Action::Start(s.id.clone())),
                }
            }
            Key::Enter if self.running.is_some() => self.input = Some(String::new()),
            // Going private is always allowed, whatever happened to the membership.
            Key::Char('p') if self.public.is_some() => return Some(Action::GoPrivate),
            Key::Char('p') if self.running.is_none() => self.message = "Start the server first (press s), then make it public.".into(),
            Key::Char('p') if !self.allowed => self.message = "Join the VoxelPort Discord first: press d to continue with Discord.".into(),
            Key::Char('p') => return Some(Action::GoPublic),
            Key::Char('d') => return Some(Action::SignIn),
            Key::Char('n') => self.wizard = Some(Wizard::start()),
            Key::Char('q') => {
                if self.running.is_none() {
                    return Some(Action::Quit);
                }
                self.message = "Stop the server first (press s), then quit.".into();
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::new(vec![server("a", "survival"), server("b", "creative")])
    }
    fn server(id: &str, name: &str) -> Server {
        Server { id: id.into(), name: name.into(), kind: "paper".into() }
    }
    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            app.key(Key::Char(c));
        }
    }

    #[test]
    fn arrows_move_through_servers_and_stop_at_the_ends() {
        let mut a = app();
        a.key(Key::Up);
        assert_eq!(a.selected, 0);
        a.key(Key::Down);
        a.key(Key::Down);
        assert_eq!(a.selected, 1);
    }

    #[test]
    fn s_starts_the_selected_server_when_nothing_runs() {
        let mut a = app();
        a.key(Key::Down);
        assert_eq!(a.key(Key::Char('s')), Some(Action::Start("b".into())));
    }

    #[test]
    fn s_stops_the_running_server_even_if_another_is_selected() {
        let mut a = app();
        a.running = Some("a".into());
        a.key(Key::Down);
        assert_eq!(a.key(Key::Char('s')), Some(Action::Stop));
    }

    #[test]
    fn enter_opens_the_command_line_only_while_a_server_runs() {
        let mut a = app();
        a.key(Key::Enter);
        assert!(a.input.is_none());
        a.running = Some("a".into());
        a.key(Key::Enter);
        assert_eq!(a.input.as_deref(), Some(""));
    }

    #[test]
    fn typed_letters_are_text_not_shortcuts_and_enter_sends_them() {
        let mut a = app();
        a.running = Some("a".into());
        a.key(Key::Enter);
        typed(&mut a, "say sq");
        a.key(Key::Backspace);
        assert_eq!(a.key(Key::Enter), Some(Action::Command("say s".into())));
        assert_eq!(a.input.as_deref(), Some(""), "ready for the next command");
        assert_eq!(a.key(Key::Enter), None, "an empty line sends nothing");
        a.key(Key::Esc);
        assert!(a.input.is_none());
    }

    #[test]
    fn q_quits_when_nothing_runs_and_asks_for_a_stop_first_when_it_does() {
        let mut a = app();
        assert_eq!(a.key(Key::Char('q')), Some(Action::Quit));
        a.running = Some("a".into());
        assert_eq!(a.key(Key::Char('q')), None);
        assert!(a.message.contains("Stop the server"));
    }

    #[test]
    fn the_console_keeps_only_the_newest_lines_without_control_characters() {
        let mut a = app();
        for i in 0..(CONSOLE_LINES + 5) {
            a.log(format!("line {i}"));
        }
        assert_eq!(a.console.len(), CONSOLE_LINES);
        assert_eq!(a.console.front().unwrap(), "line 5");
        a.log("\u{1b}[31mred\u{7}\there".into());
        assert_eq!(a.console.back().unwrap(), "[31mred here", "nothing a server prints can drive the terminal");
    }

    #[test]
    fn with_no_servers_nothing_can_be_started() {
        let mut a = App::new(Vec::new());
        assert_eq!(a.key(Key::Char('s')), None);
        a.key(Key::Down);
        assert_eq!(a.selected, 0);
    }

    fn running_member() -> App {
        let mut a = app();
        a.running = Some("a".into());
        a.allowed = true;
        a
    }

    #[test]
    fn p_makes_a_running_server_public_and_private_again() {
        let mut a = running_member();
        assert_eq!(a.key(Key::Char('p')), Some(Action::GoPublic));
        a.public = Some("connecting".into());
        assert_eq!(a.key(Key::Char('p')), Some(Action::GoPrivate));
    }

    #[test]
    fn p_needs_a_running_server_and_discord_membership() {
        let mut a = app();
        a.allowed = true;
        assert_eq!(a.key(Key::Char('p')), None);
        assert!(a.message.contains("Start the server first"));
        let mut a = running_member();
        a.allowed = false;
        assert_eq!(a.key(Key::Char('p')), None);
        assert!(a.message.contains("Discord"), "{}", a.message);
    }

    #[test]
    fn losing_membership_never_traps_a_public_server_online() {
        let mut a = running_member();
        a.public = Some("play.voxelport.in:26001".into());
        a.allowed = false;
        assert_eq!(a.key(Key::Char('p')), Some(Action::GoPrivate));
    }

    #[test]
    fn n_opens_the_new_server_steps_and_they_take_the_keys() {
        let mut a = app();
        a.key(Key::Char('n'));
        assert!(a.wizard.is_some());
        assert_eq!(a.key(Key::Char('s')), None, "no server starts while the steps are open");
        a.key(Key::Esc);
        assert!(a.wizard.is_none());
    }

    #[test]
    fn ctrl_c_closes_what_is_open_and_never_types_into_it() {
        let mut a = app();
        a.wizard = Some(Wizard::Name { kind: "paper", version: "26.3".into(), name: "s".into() });
        assert_eq!(a.interrupt(), None);
        assert!(a.wizard.is_none());
        a.sign_in_url = Some("https://example.test".into());
        assert_eq!(a.interrupt(), Some(Action::CancelSignIn));
        a.running = Some("a".into());
        a.input = Some("say".into());
        assert_eq!(a.interrupt(), None);
        assert!(a.input.is_none() && a.message.contains("Stop the server"));
        a.running = None;
        assert_eq!(a.interrupt(), Some(Action::Quit));
    }

    #[test]
    fn d_signs_in_and_esc_closes_the_sign_in_box() {
        let mut a = app();
        assert_eq!(a.key(Key::Char('d')), Some(Action::SignIn));
        a.sign_in_url = Some("https://example.test/x".into());
        assert_eq!(a.key(Key::Char('s')), None, "the box takes the keys");
        assert_eq!(a.key(Key::Esc), Some(Action::CancelSignIn));
        assert!(a.sign_in_url.is_none());
    }
}

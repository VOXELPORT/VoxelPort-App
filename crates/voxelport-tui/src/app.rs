//! What the screen shows and what each key does. No terminal and no processes here, so all of it is testable.

use std::collections::VecDeque;

use crate::menu::Menu;
use crate::wizard::{Step, Wizard};

pub const CONSOLE_LINES: usize = 500;

const PASTE_MAX: usize = 600;

/// Checks a pasted address against the sign-in that is waiting (its port is in `start`) and returns what to ask it for.
/// Anything else is refused, so this can never be used to make the app call some other address.
fn callback(start: &str, pasted: &str) -> Result<(u16, String), &'static str> {
    const NOT_IT: &str = "Paste the whole address that starts http://127.0.0.1";
    const NO_CODE: &str = "That address has no sign-in code. Copy the whole of it.";
    let text = pasted.trim().trim_matches(['"', '\'']);
    let rest = text.strip_prefix("http://127.0.0.1:").or_else(|| text.strip_prefix("http://localhost:")).ok_or(NOT_IT)?;
    let (port, path) = rest.split_at(rest.find('/').ok_or(NO_CODE)?);
    let port: u16 = port.parse().map_err(|_| NOT_IT)?;
    let waiting: u16 = start.split(['?', '&']).find_map(|p| p.strip_prefix("port=")).and_then(|p| p.parse().ok()).ok_or(NOT_IT)?;
    if port != waiting {
        return Err("That address is from an older attempt. Use the one from the link shown now.");
    }
    let safe = path.chars().all(|c| c.is_ascii_alphanumeric() || "/?=&_-.%".contains(c));
    if !safe || !(path.starts_with("/?code=") || path.starts_with("/?error=")) {
        return Err(NO_CODE);
    }
    Ok((port, path.to_string()))
}

#[derive(Debug, Clone)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub ram_mb: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Enter,
    Esc,
    Backspace,
    Tab,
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
    /// The address a browser elsewhere ended on, to be opened on this machine.
    PasteSignIn { port: u16, path: String },
    LoadVersions(&'static str),
    Install { kind: &'static str, version: String, name: String, ram_mb: u32 },
    SetRam { id: String, ram_mb: u32 },
    Options(String),
    Delete(String),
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
    /// The address Bedrock players use, once the relay has given a port.
    pub bedrock: Option<String>,
    /// Some while a Discord sign-in waits for the browser.
    pub sign_in_url: Option<String>,
    /// What has been pasted into the sign-in screen.
    pub pasted: String,
    /// Some while a new server is being set up.
    pub wizard: Option<Wizard>,
    /// Some while a server's options menu is open. It takes the keys.
    pub menu: Option<Menu>,
    /// Some while a link to copy fills the screen.
    pub link: Option<String>,
    /// The app is kept running in the background, so Ctrl+D leaves it.
    pub detachable: bool,
    /// s was pressed once on a running server; a second s stops it.
    stop_asked: bool,
}

impl App {
    pub fn new(servers: Vec<Server>) -> Self {
        Self { servers, selected: 0, running: None, status: "stopped".into(), players: 0, console: VecDeque::new(), input: None, message: String::new(), allowed: false, account: String::new(), public: None, bedrock: None, sign_in_url: None, pasted: String::new(), wizard: None, menu: None, link: None, detachable: false, stop_asked: false }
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
        if self.sign_in_url.is_some() || self.wizard.is_some() || self.link.is_some() {
            return self.key(Key::Esc);
        }
        if self.menu.take().is_some() {
            return None;
        }
        self.input = None;
        self.key(Key::Char('q'))
    }

    pub fn key(&mut self, key: Key) -> Option<Action> {
        self.message.clear();
        // Only the very next key can confirm a stop.
        let confirming = std::mem::take(&mut self.stop_asked);
        if self.link.is_some() {
            if matches!(key, Key::Esc | Key::Enter) {
                self.link = None;
            }
            return None;
        }
        if let Some(url) = &self.sign_in_url {
            match key {
                Key::Esc => {
                    self.sign_in_url = None;
                    self.pasted.clear();
                    return Some(Action::CancelSignIn);
                }
                Key::Backspace => {
                    self.pasted.pop();
                }
                Key::Char(c) if self.pasted.len() < PASTE_MAX => self.pasted.push(c),
                Key::Enter if !self.pasted.trim().is_empty() => match callback(url, &self.pasted) {
                    Ok((port, path)) => {
                        self.pasted.clear();
                        return Some(Action::PasteSignIn { port, path });
                    }
                    Err(why) => {
                        self.message = why.into();
                        self.pasted.clear();
                    }
                },
                _ => {}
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
                Step::Install { kind, version, name, ram_mb } => Some(Action::Install { kind, version, name, ram_mb }),
                Step::SetRam { id, ram_mb } => {
                    self.wizard = None;
                    Some(Action::SetRam { id, ram_mb })
                }
            };
        }
        if let Some(input) = &mut self.input {
            match key {
                Key::Esc | Key::Tab => self.input = None,
                Key::Backspace => {
                    input.pop();
                }
                Key::Char(c) => input.push(c),
                Key::Enter => {
                    let line = std::mem::take(input);
                    let command = line.trim().trim_start_matches('/');
                    if !command.is_empty() {
                        return Some(Action::Command(command.to_string()));
                    }
                }
                _ => {}
            }
            return None;
        }
        match key {
            Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::Down => self.selected = (self.selected + 1).min(self.servers.len().saturating_sub(1)),
            Key::Char('s') if self.running.is_some() => {
                if confirming {
                    return Some(Action::Stop);
                }
                self.stop_asked = true;
                self.message = "Press s again to stop the server. To type a command, press Enter.".into();
            }
            Key::Char('s') => return self.servers.get(self.selected).map(|s| Action::Start(s.id.clone())),
            Key::Enter | Key::Tab | Key::Char('/') if self.running.is_some() => self.input = Some(String::new()),
            Key::Enter | Key::Tab | Key::Char('/') => self.message = "Start the server first (press s), then you can type commands.".into(),
            // Going private is always allowed, whatever happened to the membership.
            Key::Char('p') if self.public.is_some() => return Some(Action::GoPrivate),
            Key::Char('p') if self.running.is_none() => self.message = "Start the server first (press s), then make it public.".into(),
            Key::Char('p') if !self.allowed => self.message = "Join the VoxelPort Discord first: press d to continue with Discord.".into(),
            Key::Char('p') => return Some(Action::GoPublic),
            Key::Char('d') => return Some(Action::SignIn),
            Key::Char('n') => self.wizard = Some(Wizard::start()),
            Key::Char('o') => return self.servers.get(self.selected).map(|s| Action::Options(s.id.clone())),
            Key::Char('x') => return self.servers.get(self.selected).map(|s| Action::Delete(s.id.clone())),
            Key::Char('m') => match self.servers.get(self.selected) {
                Some(s) if self.running.as_deref() == Some(&s.id) => self.message = "Stop the server before changing its memory.".into(),
                Some(s) => self.wizard = Some(Wizard::change_ram(s.id.clone(), s.ram_mb)),
                None => {}
            },
            Key::Char('q') => {
                if self.running.is_none() {
                    return Some(Action::Quit);
                }
                self.message = if self.detachable { "Press Ctrl+D to leave it running, or s twice to stop the server first." } else { "Stop the server first (press s), then quit." }.into();
            }
            Key::Char(_) if self.running.is_some() => self.message = "To type a command, press Enter first.".into(),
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
        Server { id: id.into(), name: name.into(), kind: "paper".into(), ram_mb: 2048 }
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
    fn s_stops_the_running_server_only_when_pressed_twice() {
        let mut a = app();
        a.running = Some("a".into());
        a.key(Key::Down);
        assert_eq!(a.key(Key::Char('s')), None);
        assert!(a.message.contains("s again"), "{}", a.message);
        assert_eq!(a.key(Key::Char('s')), Some(Action::Stop));
    }

    #[test]
    fn any_other_key_calls_off_the_stop() {
        let mut a = app();
        a.running = Some("a".into());
        a.key(Key::Char('s'));
        a.key(Key::Char('a'));
        assert_eq!(a.key(Key::Char('s')), None, "asks again");
    }

    #[test]
    fn tab_and_slash_open_the_command_line_and_tab_leaves_it() {
        for open in [Key::Enter, Key::Tab, Key::Char('/')] {
            let mut a = app();
            a.running = Some("a".into());
            a.key(open);
            assert_eq!(a.input.as_deref(), Some(""), "{open:?}");
            a.key(Key::Tab);
            assert!(a.input.is_none());
        }
    }

    #[test]
    fn a_leading_slash_is_dropped_as_the_server_console_does_not_want_it() {
        let mut a = app();
        a.running = Some("a".into());
        a.key(Key::Enter);
        typed(&mut a, "/op Alex");
        assert_eq!(a.key(Key::Enter), Some(Action::Command("op Alex".into())));
    }

    #[test]
    fn keys_that_do_nothing_say_how_to_type_a_command() {
        let mut a = app();
        a.running = Some("a".into());
        a.key(Key::Char('w'));
        assert!(a.message.contains("Enter"), "{}", a.message);
        a.running = None;
        a.key(Key::Enter);
        assert!(a.message.contains("Start the server"), "{}", a.message);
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
    fn m_changes_the_memory_of_the_selected_server_but_not_while_it_runs() {
        let mut a = app();
        a.key(Key::Down);
        a.key(Key::Char('m'));
        a.key(Key::Down);
        assert_eq!(a.key(Key::Enter), Some(Action::SetRam { id: "b".into(), ram_mb: 3072 }));
        assert!(a.wizard.is_none());
        a.running = Some("b".into());
        a.key(Key::Char('m'));
        assert!(a.wizard.is_none() && a.message.contains("Stop"), "{}", a.message);
    }

    #[test]
    fn o_opens_options_and_x_asks_to_delete_the_selected_server() {
        let mut a = app();
        a.key(Key::Down);
        assert_eq!(a.key(Key::Char('o')), Some(Action::Options("b".into())));
        assert_eq!(a.key(Key::Char('x')), Some(Action::Delete("b".into())));
        assert_eq!(App::new(Vec::new()).key(Key::Char('x')), None);
    }

    const START: &str = "https://accounts.voxelport.in/api/auth/discord/start?app=1&challenge=abc&port=44709";

    fn signing_in() -> App {
        let mut a = app();
        a.sign_in_url = Some(START.into());
        a
    }

    #[test]
    fn the_address_the_browser_ended_on_can_be_pasted_in() {
        let mut a = signing_in();
        typed(&mut a, "\"http://127.0.0.1:44709/?code=Ab-c_1\" ");
        assert_eq!(a.key(Key::Enter), Some(Action::PasteSignIn { port: 44709, path: "/?code=Ab-c_1".into() }));
        assert!(a.sign_in_url.is_some(), "the box stays until the sign-in finishes");
        assert_eq!(a.pasted, "");
    }

    #[test]
    fn only_this_sign_ins_own_address_is_accepted() {
        for (pasted, why) in [
            ("http://127.0.0.1:1234/?code=x", "older"),
            ("http://example.com:44709/?code=x", "127.0.0.1"),
            ("http://127.0.0.1:44709/admin", "code"),
            ("http://127.0.0.1:44709/?code=x HTTP/1.1", "code"),
            (START, "127.0.0.1"),
        ] {
            let mut a = signing_in();
            typed(&mut a, pasted);
            assert_eq!(a.key(Key::Enter), None, "{pasted}");
            assert!(a.message.contains(why), "{pasted}: {}", a.message);
        }
    }

    #[test]
    fn backspace_edits_the_pasted_text_and_esc_forgets_it() {
        let mut a = signing_in();
        typed(&mut a, "abc");
        a.key(Key::Backspace);
        assert_eq!(a.pasted, "ab");
        a.key(Key::Esc);
        assert!(a.pasted.is_empty() && a.sign_in_url.is_none());
    }

    #[test]
    fn quitting_with_a_running_server_says_how_to_leave_it_running() {
        let mut a = app();
        a.detachable = true;
        a.running = Some("a".into());
        assert_eq!(a.key(Key::Char('q')), None);
        assert!(a.message.contains("Ctrl+D"), "{}", a.message);
    }

    #[test]
    fn a_link_on_screen_takes_the_keys_until_it_is_closed() {
        let mut a = app();
        a.link = Some("https://web.voxelport.in/j/x".into());
        assert_eq!(a.key(Key::Char('s')), None);
        assert!(a.link.is_some());
        a.key(Key::Esc);
        assert!(a.link.is_none());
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

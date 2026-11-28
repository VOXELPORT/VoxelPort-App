//! What the screen shows and what each key does. No terminal and no processes here, so all of it is testable.

use std::collections::VecDeque;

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
}

impl App {
    pub fn new(servers: Vec<Server>) -> Self {
        Self { servers, selected: 0, running: None, status: "stopped".into(), players: 0, console: VecDeque::new(), input: None, message: String::new() }
    }

    /// Control characters are dropped, so nothing a server (or a player in chat) prints can drive the terminal.
    pub fn log(&mut self, line: String) {
        let clean: String = line.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        self.console.push_back(clean);
        while self.console.len() > CONSOLE_LINES {
            self.console.pop_front();
        }
    }

    pub fn key(&mut self, key: Key) -> Option<Action> {
        self.message.clear();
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
}

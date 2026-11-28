//! Drawing. Everything shown comes from [`App`]; nothing is decided here.

use ratatui::layout::{Constraint, Layout, Position};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, List, ListItem, ListState, Paragraph};
use ratatui::Frame;

use crate::app::App;

pub fn draw(f: &mut Frame, app: &App) {
    let [body, footer] = Layout::vertical([Constraint::Min(5), Constraint::Length(2)]).areas(f.area());
    let [list, right] = Layout::horizontal([Constraint::Length(24), Constraint::Min(20)]).areas(body);
    let [head, console, command] = Layout::vertical([Constraint::Length(3), Constraint::Min(3), Constraint::Length(3)]).areas(right);

    let items: Vec<ListItem> = app
        .servers
        .iter()
        .map(|s| ListItem::new(format!("{} {}", if app.running.as_deref() == Some(&s.id) { "●" } else { "○" }, s.name)))
        .collect();
    let mut state = ListState::default().with_selected((!app.servers.is_empty()).then_some(app.selected));
    f.render_stateful_widget(
        List::new(items).block(Block::bordered().title(" Servers ")).highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        list,
        &mut state,
    );

    let summary = match app.servers.get(app.selected) {
        Some(s) if app.running.as_deref() == Some(&s.id) => format!("{}  ·  {}  ·  {}  ·  {} online", s.name, s.kind, app.status, app.players),
        Some(s) => format!("{}  ·  {}  ·  stopped", s.name, s.kind),
        None => "No servers yet. Quit, then:  voxelport-tui add <server folder>".to_string(),
    };
    f.render_widget(Paragraph::new(summary).block(Block::bordered().title(" VoxelPort ")), head);

    let shown = console.height.saturating_sub(2) as usize;
    let lines: Vec<Line> = app.console.iter().skip(app.console.len().saturating_sub(shown)).map(|l| Line::raw(l.as_str())).collect();
    f.render_widget(Paragraph::new(lines).block(Block::bordered().title(" Console ")), console);

    let text = app.input.as_deref().unwrap_or_default();
    // The end of a long command stays visible.
    let room = command.width.saturating_sub(5) as usize;
    let tail: String = text.chars().skip(text.chars().count().saturating_sub(room)).collect();
    let style = if app.input.is_some() { Style::new() } else { Style::new().fg(Color::DarkGray) };
    f.render_widget(Paragraph::new(format!("> {tail}")).block(Block::bordered().title(" Command ")).style(style), command);
    if app.input.is_some() {
        f.set_cursor_position(Position::new(command.x + 3 + tail.chars().count() as u16, command.y + 1));
    }

    let keys = if app.input.is_some() { "enter send   esc back to the list" } else { "↑↓ choose   s start/stop   enter type a command   q quit" };
    f.render_widget(Paragraph::new(vec![Line::styled(app.message.as_str(), Style::new().fg(Color::Yellow)), Line::raw(keys)]), footer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Server;
    use ratatui::{backend::TestBackend, Terminal};

    fn screen(app: &App) -> String {
        let mut t = Terminal::new(TestBackend::new(80, 20)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        t.backend().buffer().content().chunks(80).map(|row| row.iter().map(|c| c.symbol()).collect::<String>() + "\n").collect()
    }

    #[test]
    fn the_screen_shows_the_servers_the_console_and_the_keys() {
        let mut app = App::new(vec![Server { id: "a".into(), name: "survival".into(), kind: "paper".into() }]);
        app.running = Some("a".into());
        app.status = "online".into();
        app.players = 3;
        app.log("[12:01] Alex joined the game".into());
        let s = screen(&app);
        for part in ["● survival", "paper  ·  online  ·  3 online", "Alex joined the game", "s start/stop"] {
            assert!(s.contains(part), "missing {part:?} in:\n{s}");
        }
        println!("{s}");
    }

    #[test]
    fn an_empty_list_says_how_to_add_a_server() {
        assert!(screen(&App::new(Vec::new())).contains("voxelport-tui add"));
    }
}

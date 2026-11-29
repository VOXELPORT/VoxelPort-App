//! Drawing. Everything shown comes from [`App`]; nothing is decided here.

use ratatui::layout::{Constraint, Layout, Position};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::App;
use crate::menu::Menu;
use crate::wizard::{Wizard, RAM_CHOICES, TYPES};

pub fn draw(f: &mut Frame, app: &App) {
    let [body, footer] = Layout::vertical([Constraint::Min(5), Constraint::Length(2)]).areas(f.area());
    let [list, right] = Layout::horizontal([Constraint::Length(24), Constraint::Min(20)]).areas(body);
    let [head, console, command] = Layout::vertical([Constraint::Length(3 + u16::from(app.public.is_some()) + u16::from(app.bedrock.is_some())), Constraint::Min(3), Constraint::Length(3)]).areas(right);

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
        Some(s) if app.running.as_deref() == Some(&s.id) => format!("{}  ·  {}  ·  {}  ·  {}  ·  {} online", s.name, s.kind, gb(s.ram_mb), app.status, app.players),
        Some(s) => format!("{}  ·  {}  ·  {}  ·  stopped", s.name, s.kind, gb(s.ram_mb)),
        None => "No servers yet. Press n to make one.".to_string(),
    };
    let title = if app.account.is_empty() { " VoxelPort ".to_string() } else { format!(" VoxelPort  ·  {} ", app.account) };
    // The address gets a line of its own, so it is never cut off.
    let mut about = vec![Line::raw(summary)];
    if let Some(address) = &app.public {
        about.push(Line::styled(format!("Public: {address}"), Style::new().add_modifier(Modifier::BOLD)));
    }
    if let Some(address) = &app.bedrock {
        about.push(Line::styled(format!("Bedrock: {address}"), Style::new().add_modifier(Modifier::BOLD)));
    }
    f.render_widget(Paragraph::new(about).block(Block::bordered().title(title)), head);

    let shown = console.height.saturating_sub(2) as usize;
    let lines: Vec<Line> = app.console.iter().skip(app.console.len().saturating_sub(shown)).map(|l| Line::raw(l.as_str())).collect();
    f.render_widget(Paragraph::new(lines).block(Block::bordered().title(" Console ")), console);

    let text = app.input.as_deref().unwrap_or_default();
    let (box_title, border) = match (&app.input, &app.running) {
        (Some(_), _) => (" Command: typing ", Style::new().fg(Color::Green)),
        (None, Some(_)) => (" Command ", Style::new()),
        (None, None) => (" Command ", Style::new().fg(Color::DarkGray)),
    };
    // The end of a long command stays visible.
    let room = command.width.saturating_sub(5) as usize;
    let tail: String = text.chars().skip(text.chars().count().saturating_sub(room)).collect();
    let prompt = match (&app.input, &app.running) {
        (Some(_), _) => Line::raw(format!("> {tail}")),
        (None, Some(_)) => Line::styled("Press Enter to type a command", Style::new().fg(Color::Yellow)),
        (None, None) => Line::styled("Start the server to type commands", Style::new().fg(Color::DarkGray)),
    };
    f.render_widget(Paragraph::new(prompt).block(Block::bordered().title(box_title).border_style(border)), command);
    if app.input.is_some() {
        f.set_cursor_position(Position::new(command.x + 3 + tail.chars().count() as u16, command.y + 1));
    }

    let keys = if app.input.is_some() { "enter send   tab or esc back to the menu keys" } else { "↑↓ s start/stop n new o options x delete enter command p public d Discord q quit" };
    f.render_widget(Paragraph::new(vec![Line::styled(app.message.as_str(), Style::new().fg(Color::Yellow)), Line::raw(keys)]), footer);

    if let Some(menu) = &app.menu {
        draw_menu(f, menu);
    }

    if let Some(wizard) = &app.wizard {
        draw_wizard(f, wizard);
    }

    if let Some(link) = &app.link {
        let area = f.area();
        f.render_widget(Clear, area);
        // No border beside it, so it copies cleanly.
        let text = format!("Send this invite link to your friend. It works for 7 days, and they must be in the VoxelPort Discord.\n\n{link}\n\nPress esc when you have copied it.");
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), area);
    }

    if let Some(url) = &app.sign_in_url {
        draw_sign_in(f, url, &app.pasted, &app.message);
    }
}

/// Covers the whole screen with no side borders, so the address can be copied cleanly.
fn draw_sign_in(f: &mut Frame, url: &str, pasted: &str, message: &str) {
    let area = f.area();
    f.render_widget(Clear, area);
    let [about, link, how, entry, note] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length((url.len() as u16).div_ceil(area.width.max(1)) + 1),
        Constraint::Min(4),
        Constraint::Length(3),
        Constraint::Length(2),
    ])
    .areas(area);
    f.render_widget(Paragraph::new("Sign in: open this address in a browser, on this computer or any other:"), about);
    f.render_widget(Paragraph::new(url).wrap(Wrap { trim: false }), link);
    f.render_widget(
        Paragraph::new("On this computer it finishes by itself.\n\nOn another device (a server with no screen): after you approve, the browser shows a page that cannot load, at an address starting http://127.0.0.1 - copy that whole address, paste it below and press Enter.")
            .wrap(Wrap { trim: false }),
        how,
    );
    // The end of a long paste stays visible.
    let room = entry.width.saturating_sub(5) as usize;
    let tail: String = pasted.chars().skip(pasted.chars().count().saturating_sub(room)).collect();
    f.render_widget(Paragraph::new(format!("> {tail}")).block(Block::bordered().title(" paste the address here (enter sends, esc cancels) ")), entry);
    f.render_widget(Paragraph::new(message).style(Style::new().fg(Color::Yellow)).wrap(Wrap { trim: true }), note);
}

fn draw_menu(f: &mut Frame, menu: &Menu) {
    let [_, middle, _] = Layout::vertical([Constraint::Percentage(5), Constraint::Percentage(90), Constraint::Percentage(5)]).areas(f.area());
    let [_, area, _] = Layout::horizontal([Constraint::Percentage(6), Constraint::Percentage(88), Constraint::Percentage(6)]).areas(middle);
    f.render_widget(Clear, area);
    let block = Block::bordered().title(format!(" {} ", menu.title)).title_bottom(" enter choose · esc back ");
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [body, note] = Layout::vertical([Constraint::Min(1), Constraint::Length(4)]).areas(inner);
    match &menu.input {
        Some(input) => f.render_widget(Paragraph::new(format!("> {input}_")).wrap(Wrap { trim: false }), body),
        None => {
            let items: Vec<ListItem> = menu.labels().into_iter().map(|l| ListItem::new(l.to_string())).collect();
            let mut state = ListState::default().with_selected((!items.is_empty()).then_some(menu.selected));
            f.render_stateful_widget(List::new(items).highlight_style(Style::new().add_modifier(Modifier::REVERSED)), body, &mut state);
        }
    }
    f.render_widget(Paragraph::new(menu.note.as_str()).wrap(Wrap { trim: true }).style(Style::new().fg(Color::Yellow)), note);
}

fn gb(mb: u32) -> String {
    if mb % 1024 == 0 { format!("{} GB", mb / 1024) } else { format!("{mb} MB") }
}

fn draw_wizard(f: &mut Frame, wizard: &Wizard) {
    let [_, middle, _] = Layout::vertical([Constraint::Percentage(10), Constraint::Percentage(80), Constraint::Percentage(10)]).areas(f.area());
    let [_, area, _] = Layout::horizontal([Constraint::Percentage(10), Constraint::Percentage(80), Constraint::Percentage(10)]).areas(middle);
    f.render_widget(Clear, area);
    let list = |f: &mut Frame, title: String, items: Vec<String>, selected: usize| {
        let mut state = ListState::default().with_selected(Some(selected));
        let widget = List::new(items.into_iter().map(ListItem::new).collect::<Vec<_>>())
            .block(Block::bordered().title(format!(" {title} (enter next, esc cancel) ")))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
        f.render_stateful_widget(widget, area, &mut state);
    };
    let text = |f: &mut Frame, title: &str, body: String| {
        f.render_widget(Paragraph::new(body).wrap(Wrap { trim: false }).block(Block::bordered().title(format!(" New server: {title} "))), area);
    };
    match wizard {
        Wizard::Type { selected } => list(f, "New server: type".into(), TYPES.iter().map(|t| t.1.to_string()).collect(), *selected),
        Wizard::LoadingVersions { .. } => text(f, "version", "Getting the list of versions… (esc cancels)".into()),
        Wizard::Version { versions, selected, .. } => list(f, "New server: version".into(), versions.clone(), *selected),
        Wizard::Ram { selected, .. } => list(f, "New server: memory (leave some for the computer)".into(), RAM_CHOICES.iter().map(|&mb| gb(mb)).collect(), *selected),
        Wizard::ChangeRam { selected, .. } => list(f, "Memory (leave some for the computer)".into(), RAM_CHOICES.iter().map(|&mb| gb(mb)).collect(), *selected),
        Wizard::Name { name, .. } => text(f, "name", format!("> {name}_\n\nenter next, esc cancel")),
        Wizard::Eula { kind, version, name, ram_mb } => text(f, "Minecraft EULA", format!("{name}: {kind} {version}, {}\n\nRunning a Minecraft server means accepting Mojang's End User Licence Agreement:\nhttps://aka.ms/MinecraftEULA\n\nPress y to accept it and install. Press esc to cancel.", gb(*ram_mb))),
        Wizard::Installing { progress } => text(f, "installing", format!("{progress}\n\nPlease wait.")),
    }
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
        let mut app = App::new(vec![Server { id: "a".into(), name: "survival".into(), kind: "paper".into(), ram_mb: 2048 }]);
        app.running = Some("a".into());
        app.status = "online".into();
        app.players = 3;
        app.log("[12:01] Alex joined the game".into());
        let s = screen(&app);
        for part in ["● survival", "paper  ·  2 GB  ·  online  ·  3 online", "Alex joined the game", "s start/stop"] {
            assert!(s.contains(part), "missing {part:?} in:\n{s}");
        }
        println!("{s}");
    }

    #[test]
    fn the_public_address_and_the_sign_in_address_are_shown_in_full() {
        let mut app = App::new(vec![Server { id: "a".into(), name: "s".into(), kind: "paper".into(), ram_mb: 2048 }]);
        app.running = Some("a".into());
        app.public = Some("play.voxelport.in:26001".into());
        assert!(screen(&app).contains("play.voxelport.in:26001"));
        app.bedrock = Some("play.voxelport.in  port 26002".into());
        assert!(screen(&app).contains("port 26002") && screen(&app).contains(":26001"));
        app.sign_in_url = Some(format!("https://accounts.example.test/start?x={}END", "a".repeat(120)));
        assert!(screen(&app).lines().collect::<String>().contains("END"), "a long address wraps, so it can be copied");
    }

    #[test]
    fn the_sign_in_screen_explains_the_screenless_way_and_shows_what_was_pasted() {
        let mut app = App::new(Vec::new());
        app.sign_in_url = Some("https://accounts.example.test/start?port=1".into());
        app.pasted = format!("http://127.0.0.1:1/?code={}TAIL", "z".repeat(90));
        app.message = "That link is from an older attempt.".into();
        let s = screen(&app);
        for part in ["another device", "paste", "TAIL", "older attempt"] {
            assert!(s.contains(part), "missing {part:?} in:\n{s}");
        }
        assert!(s.lines().any(|l| l.starts_with("https://accounts.example.test")), "no border beside the address, so it copies cleanly:\n{s}");
    }

    #[test]
    fn the_command_box_says_how_to_start_typing() {
        let mut app = App::new(vec![Server { id: "a".into(), name: "s".into(), kind: "paper".into(), ram_mb: 2048 }]);
        assert!(screen(&app).contains("Start the server to type commands"));
        app.running = Some("a".into());
        assert!(screen(&app).contains("Press Enter to type a command"));
    }

    #[test]
    fn an_empty_list_says_how_to_make_a_server() {
        assert!(screen(&App::new(Vec::new())).contains("Press n"));
    }

    #[test]
    fn the_eula_step_shows_the_link_and_how_to_accept() {
        let mut app = App::new(Vec::new());
        app.wizard = Some(Wizard::Eula { kind: "paper", version: "26.3".into(), name: "s".into(), ram_mb: 2048 });
        let s = screen(&app);
        assert!(s.contains("aka.ms/MinecraftEULA") && s.contains("Press y"), "{s}");
    }
}

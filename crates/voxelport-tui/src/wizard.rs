//! The "new server" steps: type, version, name, EULA. Like [`crate::app`], only state and keys; the downloading is done
//! by whoever receives the [`Step`].

use crate::app::Key;

pub const TYPES: &[(&str, &str)] = &[("paper", "Paper (plugins)"), ("fabric", "Fabric (mods)"), ("vanilla", "Vanilla (plain Minecraft)")];
/// The amounts of memory on offer, in MB.
pub const RAM_CHOICES: &[u32] = &[1024, 2048, 3072, 4096, 6144, 8192, 12288, 16384];
const NAME_MAX: usize = 40;

/// The listed amount at or just below `mb`.
fn ram_index(mb: u32) -> usize {
    RAM_CHOICES.iter().rposition(|&c| c <= mb).unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wizard {
    Type { selected: usize },
    LoadingVersions { kind: &'static str },
    Version { kind: &'static str, versions: Vec<String>, selected: usize },
    Name { kind: &'static str, version: String, name: String },
    Ram { kind: &'static str, version: String, name: String, selected: usize },
    Eula { kind: &'static str, version: String, name: String, ram_mb: u32 },
    /// Changing the memory of a server that already exists.
    ChangeRam { id: String, selected: usize },
    Installing { progress: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Stay,
    Close,
    LoadVersions(&'static str),
    Install { kind: &'static str, version: String, name: String, ram_mb: u32 },
    SetRam { id: String, ram_mb: u32 },
}

impl Wizard {
    pub fn start() -> Self {
        Wizard::Type { selected: 0 }
    }

    pub fn change_ram(id: String, current_mb: u32) -> Self {
        Wizard::ChangeRam { id, selected: ram_index(current_mb) }
    }

    /// The version list arrived. An answer for a type that is no longer being asked about is ignored.
    pub fn versions(&mut self, for_kind: &str, versions: Vec<String>) {
        if let Wizard::LoadingVersions { kind } = self {
            if *kind == for_kind && !versions.is_empty() {
                *self = Wizard::Version { kind, versions, selected: 0 };
            }
        }
    }

    pub fn key(&mut self, key: Key) -> Step {
        // A download in progress is left to finish, so a half-installed server is never left behind.
        if matches!(self, Wizard::Installing { .. }) {
            return Step::Stay;
        }
        if key == Key::Esc {
            return Step::Close;
        }
        match self {
            Wizard::Type { selected } => match key {
                Key::Up => *selected = selected.saturating_sub(1),
                Key::Down => *selected = (*selected + 1).min(TYPES.len() - 1),
                Key::Enter => {
                    let kind = TYPES[*selected].0;
                    *self = Wizard::LoadingVersions { kind };
                    return Step::LoadVersions(kind);
                }
                _ => {}
            },
            Wizard::Version { kind, versions, selected } => match key {
                Key::Up => *selected = selected.saturating_sub(1),
                Key::Down => *selected = (*selected + 1).min(versions.len() - 1),
                Key::Enter => *self = Wizard::Name { kind, version: versions[*selected].clone(), name: "My Server".into() },
                _ => {}
            },
            Wizard::Name { kind, version, name } => match key {
                Key::Backspace => {
                    name.pop();
                }
                Key::Char(c) if name.chars().count() < NAME_MAX => name.push(c),
                Key::Enter if !name.trim().is_empty() => {
                    *self = Wizard::Ram { kind, version: std::mem::take(version), name: name.trim().to_string(), selected: ram_index(2048) };
                }
                _ => {}
            },
            Wizard::Ram { kind, version, name, selected } => match key {
                Key::Up => *selected = selected.saturating_sub(1),
                Key::Down => *selected = (*selected + 1).min(RAM_CHOICES.len() - 1),
                Key::Enter => *self = Wizard::Eula { kind, version: std::mem::take(version), name: std::mem::take(name), ram_mb: RAM_CHOICES[*selected] },
                _ => {}
            },
            Wizard::ChangeRam { id, selected } => match key {
                Key::Up => *selected = selected.saturating_sub(1),
                Key::Down => *selected = (*selected + 1).min(RAM_CHOICES.len() - 1),
                Key::Enter => return Step::SetRam { id: id.clone(), ram_mb: RAM_CHOICES[*selected] },
                _ => {}
            },
            // Only an explicit yes accepts the EULA: Enter alone does not.
            Wizard::Eula { kind, version, name, ram_mb } => {
                if matches!(key, Key::Char('y' | 'Y')) {
                    let step = Step::Install { kind, version: version.clone(), name: name.clone(), ram_mb: *ram_mb };
                    *self = Wizard::Installing { progress: "Starting the download…".into() };
                    return step;
                }
            }
            Wizard::LoadingVersions { .. } | Wizard::Installing { .. } => {}
        }
        Step::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_eula() -> Wizard {
        let mut w = Wizard::start();
        assert_eq!(w.key(Key::Enter), Step::LoadVersions("paper"));
        w.versions("paper", vec!["26.3".into(), "26.2".into()]);
        w.key(Key::Down);
        w.key(Key::Enter);
        w.key(Key::Enter); // name
        w.key(Key::Down); // memory: one up from the usual 2 GB
        w.key(Key::Enter);
        w
    }

    #[test]
    fn the_steps_collect_type_version_and_name() {
        let w = at_eula();
        assert_eq!(w, Wizard::Eula { kind: "paper", version: "26.2".into(), name: "My Server".into(), ram_mb: 3072 });
    }

    #[test]
    fn nothing_installs_without_an_explicit_yes_to_the_eula() {
        let mut w = at_eula();
        for key in [Key::Enter, Key::Down, Key::Char('x'), Key::Char('n')] {
            assert_eq!(w.key(key), Step::Stay);
        }
        assert_eq!(w.key(Key::Char('y')), Step::Install { kind: "paper", version: "26.2".into(), name: "My Server".into(), ram_mb: 3072 });
        assert!(matches!(w, Wizard::Installing { .. }));
    }

    #[test]
    fn esc_cancels_except_during_a_download() {
        assert_eq!(Wizard::start().key(Key::Esc), Step::Close);
        assert_eq!(at_eula().key(Key::Esc), Step::Close);
        assert_eq!(Wizard::Installing { progress: String::new() }.key(Key::Esc), Step::Stay);
    }

    #[test]
    fn a_late_version_list_for_another_type_is_ignored() {
        let mut w = Wizard::LoadingVersions { kind: "fabric" };
        w.versions("paper", vec!["26.3".into()]);
        assert_eq!(w, Wizard::LoadingVersions { kind: "fabric" });
    }

    #[test]
    fn memory_starts_at_the_current_amount_and_can_be_changed() {
        let mut w = Wizard::change_ram("a".into(), 4096);
        assert_eq!(w.key(Key::Enter), Step::SetRam { id: "a".into(), ram_mb: 4096 });
        let mut w = Wizard::change_ram("a".into(), 4096);
        w.key(Key::Up);
        assert_eq!(w.key(Key::Enter), Step::SetRam { id: "a".into(), ram_mb: 3072 });
        let mut w = Wizard::change_ram("a".into(), 5000);
        assert_eq!(w.key(Key::Enter), Step::SetRam { id: "a".into(), ram_mb: 4096 }, "an unlisted amount starts at the one below");
    }

    #[test]
    fn a_blank_name_does_not_continue() {
        let mut w = Wizard::Name { kind: "paper", version: "26.3".into(), name: String::new() };
        w.key(Key::Char(' '));
        w.key(Key::Enter);
        assert!(matches!(w, Wizard::Name { .. }));
    }
}

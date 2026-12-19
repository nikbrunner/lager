use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::infrastructure::config::InventoryKeyOverrides;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Mode {
    #[default]
    Normal,
    Search,
    Input,
    Confirmation,
    Inspection,
    Worktrees,
    Filter,
    Palette,
    Popup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Action {
    Up,
    Down,
    PageUp,
    PageDown,
    Accept,
    Cancel,
    Help,
    Quit,
    Refresh,
    Search,
    ClearSearch,
    Inspect,
    Add,
    Remove,
    Mark,
    Clone,
    CloneRegister,
    RemoveUnregister,
    Copy,
    Open,
    Remote,
    Retry,
    Archives,
    Worktrees,
    Branches,
    Rename,
    Archive,
    Visibility,
    DeleteRemote,
    CreateRepository,
    Session,
    Lazygit,
    Filter,
    Toggle,
    ClearFilter,
    OpenSessions,
    Dirty,
    PreviousTab,
    NextTab,
    Fetch,
    Palette,
    Clear,
    Problems,
    ToggleDisplay,
    ToggleRegistration,
    Delete,
    Checkout,
    SessionMenu,
}

impl Action {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::PageUp => "page_up",
            Self::PageDown => "page_down",
            Self::Accept => "accept",
            Self::Cancel => "cancel",
            Self::Help => "help",
            Self::Quit => "quit",
            Self::Refresh => "refresh",
            Self::Search => "search",
            Self::ClearSearch => "clear_search",
            Self::Inspect => "inspect",
            Self::Add => "add",
            Self::Remove => "remove",
            Self::Mark => "mark",
            Self::Clone => "clone",
            Self::CloneRegister => "clone_register",
            Self::RemoveUnregister => "remove_unregister",
            Self::Copy => "copy",
            Self::Open => "open",
            Self::Remote => "remote",
            Self::Retry => "retry",
            Self::Archives => "archives",
            Self::Worktrees => "worktrees",
            Self::Branches => "branches",
            Self::Rename => "rename",
            Self::Archive => "archive",
            Self::Visibility => "visibility",
            Self::DeleteRemote => "delete_remote",
            Self::CreateRepository => "create_repository",
            Self::Session => "session",
            Self::Lazygit => "lazygit",
            Self::Filter => "filter",
            Self::Toggle => "toggle",
            Self::ClearFilter => "clear_filter",
            Self::OpenSessions => "open_sessions",
            Self::Dirty => "dirty",
            Self::PreviousTab => "previous_tab",
            Self::NextTab => "next_tab",
            Self::Fetch => "fetch",
            Self::Palette => "palette",
            Self::Clear => "clear",
            Self::Problems => "problems",
            Self::ToggleDisplay => "toggle_display",
            Self::ToggleRegistration => "toggle_registration",
            Self::Delete => "delete",
            Self::Checkout => "checkout",
            Self::SessionMenu => "session_menu",
        }
    }

    pub(super) fn available(self, mode: Mode) -> bool {
        match mode {
            Mode::Normal => matches!(
                self,
                Self::Up
                    | Self::Down
                    | Self::Refresh
                    | Self::Help
                    | Self::Quit
                    | Self::Search
                    | Self::ClearSearch
                    | Self::Inspect
                    | Self::Mark
                    | Self::Add
                    | Self::Remove
                    | Self::Clone
                    | Self::CloneRegister
                    | Self::RemoveUnregister
                    | Self::Copy
                    | Self::Open
                    | Self::Remote
                    | Self::Retry
                    | Self::Archives
                    | Self::Worktrees
                    | Self::Branches
                    | Self::Rename
                    | Self::Archive
                    | Self::Visibility
                    | Self::DeleteRemote
                    | Self::CreateRepository
                    | Self::Session
                    | Self::Lazygit
                    | Self::Filter
                    | Self::OpenSessions
                    | Self::Dirty
                    | Self::Palette
                    | Self::Clear
                    | Self::Problems
                    | Self::ToggleDisplay
                    | Self::ToggleRegistration
                    | Self::Delete
                    | Self::SessionMenu
            ),
            Mode::Filter => matches!(
                self,
                Self::Up
                    | Self::Down
                    | Self::PageUp
                    | Self::PageDown
                    | Self::Accept
                    | Self::Cancel
                    | Self::Help
                    | Self::Quit
                    | Self::Toggle
                    | Self::ClearFilter
            ),
            Mode::Popup => matches!(
                self,
                Self::Up
                    | Self::Down
                    | Self::PageUp
                    | Self::PageDown
                    | Self::Accept
                    | Self::Cancel
                    | Self::Help
                    | Self::Quit
                    | Self::Toggle
            ),
            Mode::Search | Mode::Input => {
                matches!(self, Self::Accept | Self::Cancel | Self::Help | Self::Quit)
            }
            Mode::Palette => matches!(
                self,
                Self::Up | Self::Down | Self::Accept | Self::Cancel | Self::Help | Self::Quit
            ),
            Mode::Confirmation => matches!(
                self,
                Self::Up
                    | Self::Down
                    | Self::PageUp
                    | Self::PageDown
                    | Self::Accept
                    | Self::Cancel
                    | Self::Help
                    | Self::Quit
                    | Self::Session
            ),
            Mode::Inspection => matches!(
                self,
                Self::Up
                    | Self::Down
                    | Self::PageUp
                    | Self::PageDown
                    | Self::Copy
                    | Self::Accept
                    | Self::Cancel
                    | Self::Help
                    | Self::Quit
            ),
            Mode::Worktrees => matches!(
                self,
                Self::Up
                    | Self::Down
                    | Self::PageUp
                    | Self::PageDown
                    | Self::Add
                    | Self::Delete
                    | Self::Checkout
                    | Self::Copy
                    | Self::Worktrees
                    | Self::PreviousTab
                    | Self::NextTab
                    | Self::Filter
                    | Self::Fetch
                    | Self::Accept
                    | Self::Cancel
                    | Self::Help
                    | Self::Quit
            ),
        }
    }
}

/// The effective keys per mode and action, and the lists the configuration set explicitly.
pub(super) struct Bindings(
    BTreeMap<Mode, BTreeMap<Action, Vec<(KeyEvent, String)>>>,
    BTreeMap<Mode, BTreeMap<Action, Vec<String>>>,
);

impl Bindings {
    pub(super) fn load(overrides: InventoryKeyOverrides) -> Result<Self, String> {
        use Action::*;
        let modes = [
            ("normal", Mode::Normal),
            ("search", Mode::Search),
            ("input", Mode::Input),
            ("confirmation", Mode::Confirmation),
            ("inspection", Mode::Inspection),
            ("worktrees", Mode::Worktrees),
            ("filter", Mode::Filter),
            ("palette", Mode::Palette),
            ("popup", Mode::Popup),
        ];
        for mode in overrides.keys() {
            if !modes.iter().any(|(name, _)| name == mode) {
                return Err(format!("unknown inventory key mode `{mode}`"));
            }
        }
        let mut maps: BTreeMap<Mode, BTreeMap<Action, Vec<(KeyEvent, String)>>> = BTreeMap::new();
        let mut config = BTreeMap::new();
        let fixed = super::popup_letters();
        for (name, mode) in modes {
            let typing = matches!(mode, Mode::Search | Mode::Input | Mode::Palette);
            let popup = matches!(
                mode,
                Mode::Inspection
                    | Mode::Confirmation
                    | Mode::Worktrees
                    | Mode::Filter
                    | Mode::Popup
            );
            let mut defaults: Vec<(Action, Vec<&str>)> = vec![
                (
                    Help,
                    match mode {
                        _ if typing => vec!["F1"],
                        Mode::Normal => vec!["?", "F1"],
                        _ => vec!["?"],
                    },
                ),
                (Quit, vec![if typing || popup { "Ctrl+q" } else { "q" }]),
            ];
            if mode == Mode::Normal {
                defaults.extend([
                    (Up, vec!["k", "Up"]),
                    (Down, vec!["j", "Down"]),
                    (Clear, vec!["Esc"]),
                    (Refresh, vec!["Ctrl+r"]),
                    (Search, vec!["/"]),
                    (ClearSearch, vec!["Backspace"]),
                    (Inspect, vec!["i"]),
                    (Add, vec!["a"]),
                    (Remove, vec![]),
                    (Mark, vec!["Space"]),
                    (Clone, vec![]),
                    (CloneRegister, vec![]),
                    (RemoveUnregister, vec![]),
                    (Copy, vec!["y"]),
                    (Open, vec![]),
                    (Remote, vec!["r"]),
                    (Retry, vec![]),
                    (Archives, vec![]),
                    (Worktrees, vec!["w"]),
                    (Branches, vec!["b"]),
                    (Rename, vec![]),
                    (Archive, vec![]),
                    (Visibility, vec![]),
                    (DeleteRemote, vec![]),
                    (CreateRepository, vec!["c"]),
                    (Session, vec!["Enter"]),
                    (Lazygit, vec!["g"]),
                    (Filter, vec!["f"]),
                    (OpenSessions, vec!["Ctrl+s"]),
                    (Dirty, vec!["Ctrl+d"]),
                    (Palette, vec!["Ctrl+p"]),
                    (Problems, vec!["p"]),
                    (ToggleDisplay, vec!["t"]),
                    (ToggleRegistration, vec!["R"]),
                    (Delete, vec!["d"]),
                    (SessionMenu, vec!["s"]),
                ]);
            } else {
                defaults.extend([
                    (Accept, vec!["Enter"]),
                    (Cancel, if popup { vec!["Esc", "q"] } else { vec!["Esc"] }),
                ]);
                if !typing {
                    defaults.extend([
                        (Up, vec!["k", "Up", "Shift+Tab"]),
                        (Down, vec!["j", "Down", "Tab"]),
                        (PageUp, vec!["PageUp"]),
                        (PageDown, vec!["PageDown"]),
                    ]);
                }
                if mode == Mode::Palette {
                    defaults.extend([(Up, vec!["Up", "Ctrl+p"]), (Down, vec!["Down", "Ctrl+n"])]);
                }
                if mode == Mode::Inspection {
                    defaults.push((Copy, vec!["y"]));
                }
                if mode == Mode::Confirmation {
                    defaults.push((Session, vec!["s"]));
                }
                if mode == Mode::Worktrees {
                    defaults.extend([
                        (Add, vec!["c"]),
                        (Delete, vec!["d"]),
                        (Checkout, vec!["Space"]),
                        (Copy, vec!["y"]),
                        (Worktrees, vec!["w"]),
                        (PreviousTab, vec!["["]),
                        (NextTab, vec!["]"]),
                        (Filter, vec!["/"]),
                        (Fetch, vec!["Ctrl+r"]),
                    ]);
                }
                if mode == Mode::Filter {
                    defaults.extend([(Toggle, vec!["Space"]), (ClearFilter, vec!["c"])]);
                }
                if mode == Mode::Popup {
                    defaults.push((Toggle, vec!["Space"]));
                }
            }
            let mut map: BTreeMap<_, _> = defaults
                .into_iter()
                .map(|(action, keys)| {
                    (
                        action,
                        keys.into_iter().map(str::to_owned).collect::<Vec<_>>(),
                    )
                })
                .collect();
            let mut explicit = BTreeMap::new();
            if let Some(custom) = overrides.get(name) {
                for (action_name, keys) in custom {
                    let Some(action) = map
                        .keys()
                        .copied()
                        .find(|action| action.name() == action_name)
                    else {
                        return Err(format!("unknown inventory action `{name}.{action_name}`"));
                    };
                    map.insert(action, keys.clone());
                    explicit.insert(action, keys.clone());
                }
            }
            for required in if mode == Mode::Normal {
                &[Help, Quit][..]
            } else {
                &[Accept, Cancel, Help, Quit][..]
            } {
                if map[required].is_empty() {
                    return Err(format!(
                        "inventory {name}.{} must remain reachable",
                        required.name()
                    ));
                }
            }
            let mut parsed = BTreeMap::new();
            let mut used: Vec<(KeyEvent, Action, String)> = Vec::new();
            for (action, keys) in map {
                let mut bindings = Vec::new();
                for key in keys {
                    let event = parse_key(&key)?;
                    if typing
                        && (matches!(event.code, KeyCode::Char(_))
                            && !event.modifiers.contains(KeyModifiers::CONTROL)
                            || matches!(
                                event.code,
                                KeyCode::Backspace
                                    | KeyCode::Delete
                                    | KeyCode::Left
                                    | KeyCode::Right
                                    | KeyCode::Home
                                    | KeyCode::End
                            ))
                    {
                        return Err(format!(
                            "inventory {name} binding `{key}` must preserve ordinary input"
                        ));
                    }
                    // A popup matches its bindings before its fixed letters, so a binding on a
                    // letter would hide that line's key.
                    if mode == Mode::Popup
                        && event.modifiers.is_empty()
                        && let KeyCode::Char(letter) = event.code
                        && fixed.contains(&letter)
                    {
                        return Err(format!(
                            "[inventory.keys.{name}] binds {key} to {} and to a fixed popup letter",
                            action.name()
                        ));
                    }
                    if let Some((_, other, spelling)) =
                        used.iter().find(|(used, ..)| *used == event)
                    {
                        // Name the key as the configuration spells it.
                        let key = if explicit.contains_key(&action) {
                            &key
                        } else {
                            spelling
                        };
                        return Err(format!(
                            "[inventory.keys.{name}] binds {key} to {} and to {}",
                            other.name(),
                            action.name()
                        ));
                    }
                    used.push((event, action, key.clone()));
                    bindings.push((event, key));
                }
                parsed.insert(action, bindings);
            }
            maps.insert(mode, parsed);
            config.insert(mode, explicit);
        }
        Ok(Self(maps, config))
    }

    pub(super) fn action(&self, mode: Mode, key: KeyEvent) -> Option<Action> {
        let key = normalized(key);
        self.0[&mode].iter().find_map(|(action, keys)| {
            (action.available(mode) && keys.iter().any(|(event, _)| *event == key))
                .then_some(*action)
        })
    }

    pub(super) fn hint(&self, mode: Mode, action: Action) -> String {
        self.0[&mode]
            .get(&action)
            .map(|keys| {
                keys.iter()
                    .map(|(_, label)| label.as_str())
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .unwrap_or_default()
    }

    /// Actions of `mode` that no key reaches.
    pub(super) fn unbound(&self, mode: Mode) -> Vec<Action> {
        self.0[&mode]
            .iter()
            .filter(|(action, keys)| action.available(mode) && keys.is_empty())
            .map(|(action, _)| *action)
            .collect()
    }

    /// The explicit configuration of `action` in `mode`, as written under `[inventory.keys]`.
    pub(super) fn configured(&self, mode: Mode, action: Action) -> Option<&[String]> {
        self.1.get(&mode)?.get(&action).map(Vec::as_slice)
    }

    pub(super) fn keys(&self, mode: Mode, action: Action) -> Vec<&str> {
        self.0[&mode]
            .get(&action)
            .map(|keys| keys.iter().map(|(_, label)| label.as_str()).collect())
            .unwrap_or_default()
    }
}

fn normalized(mut key: KeyEvent) -> KeyEvent {
    if let KeyCode::Char(character) = key.code
        && key.modifiers.contains(KeyModifiers::SHIFT)
    {
        key.code = KeyCode::Char(character.to_ascii_uppercase());
        key.modifiers.remove(KeyModifiers::SHIFT);
    }
    if let KeyCode::Char(character) = key.code
        && key.modifiers == KeyModifiers::CONTROL
    {
        let character = character.to_ascii_lowercase();
        let equivalent = match character {
            'i' => Some(KeyCode::Tab),
            'm' => Some(KeyCode::Enter),
            '[' | '3' => Some(KeyCode::Esc),
            '?' | '8' => Some(KeyCode::Backspace),
            _ => None,
        };
        if let Some(code) = equivalent {
            return KeyEvent::new(code, KeyModifiers::NONE);
        }
        key.code = KeyCode::Char(match character {
            '@' | '2' => ' ',
            '\\' => '4',
            ']' => '5',
            '^' => '6',
            '_' | '/' => '7',
            _ => character,
        });
    }
    KeyEvent::new(key.code, key.modifiers)
}

fn parse_key(value: &str) -> Result<KeyEvent, String> {
    let (value, modifiers) = if let Some(key) = value.strip_prefix("Ctrl+") {
        (key, KeyModifiers::CONTROL)
    } else {
        (value, KeyModifiers::NONE)
    };
    let code = match value {
        "Enter" => KeyCode::Enter,
        "Esc" => KeyCode::Esc,
        "Up" => KeyCode::Up,
        "Down" => KeyCode::Down,
        "Left" => KeyCode::Left,
        "Right" => KeyCode::Right,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        "PageUp" => KeyCode::PageUp,
        "PageDown" => KeyCode::PageDown,
        "Tab" => KeyCode::Tab,
        "Shift+Tab" if modifiers.is_empty() => {
            return Ok(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        }
        "Backspace" => KeyCode::Backspace,
        "Delete" => KeyCode::Delete,
        "Space" => KeyCode::Char(' '),
        "F1" => KeyCode::F(1),
        value if value.chars().count() == 1 && !value.chars().any(char::is_control) => {
            KeyCode::Char(value.chars().next().unwrap())
        }
        _ => return Err(format!("invalid inventory key `{value}`")),
    };
    if modifiers.contains(KeyModifiers::CONTROL)
        && matches!(code, KeyCode::Char('c' | 'z' | 'C' | 'Z'))
    {
        return Err("native terminal controls cannot be rebound".to_owned());
    }
    let event = normalized(KeyEvent::new(code, modifiers));
    if event.modifiers == KeyModifiers::CONTROL
        && !matches!(event.code,
            KeyCode::Char('a'..='z' | '4'..='7' | ' ')
                | KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right
                | KeyCode::Home | KeyCode::End | KeyCode::PageUp | KeyCode::PageDown
                | KeyCode::Delete | KeyCode::F(1))
    {
        return Err(format!("unsupported Ctrl binding `{value}`"));
    }
    Ok(event)
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::{Action, Bindings, Mode, parse_key};

    /// Loads `settings` written as `[inventory.keys.<mode>]` tables.
    fn load(settings: &str) -> Result<Bindings, String> {
        Bindings::load(toml_edit::de::from_str(&settings.replace("[inventory.keys.", "[")).unwrap())
    }

    fn refused(settings: &str) -> String {
        load(settings)
            .err()
            .unwrap_or_else(|| panic!("{settings} loaded"))
    }

    #[test]
    fn every_binding_mode_is_validated() {
        for (settings, expected) in [
            (
                "[inventory.keys.typo]\nquit = [\"x\"]",
                "unknown inventory key mode",
            ),
            (
                "[inventory.keys.normal]\ntypo = [\"x\"]",
                "unknown inventory action",
            ),
            (
                "[inventory.keys.normal]\nrefresh = [\"j\"]",
                "[inventory.keys.normal] binds j to down and to refresh",
            ),
            (
                "[inventory.keys.normal]\nquit = []",
                "must remain reachable",
            ),
            (
                "[inventory.keys.normal]\nhelp = []",
                "must remain reachable",
            ),
            (
                "[inventory.keys.popup]\naccept = []",
                "must remain reachable",
            ),
            (
                "[inventory.keys.popup]\naccept = [\"y\"]",
                "[inventory.keys.popup] binds y to accept and to a fixed popup letter",
            ),
            (
                "[inventory.keys.popup]\naccept = [\"g\"]",
                "[inventory.keys.popup] binds g to accept and to a fixed popup letter",
            ),
            (
                "[inventory.keys.menu]\naccept = [\"Enter\"]",
                "unknown inventory key mode `menu`",
            ),
            (
                "[inventory.keys.normal]\nmenu = [\"m\"]",
                "unknown inventory action `normal.menu`",
            ),
            (
                "[inventory.keys.inspection]\ncancel = []",
                "must remain reachable",
            ),
            (
                "[inventory.keys.confirmation]\nquit = []",
                "must remain reachable",
            ),
            (
                "[inventory.keys.confirmation]\ndown = [\"Ctrl+q\"]\nhelp = [\"q\"]",
                "[inventory.keys.confirmation] binds q to cancel and to help",
            ),
            (
                "[inventory.keys.normal]\nrefresh = [\"f\"]",
                "[inventory.keys.normal] binds f to refresh and to filter",
            ),
            (
                "[inventory.keys.search]\nhelp = [\"q\"]",
                "preserve ordinary input",
            ),
            (
                "[inventory.keys.input]\naccept = [\"Backspace\"]",
                "preserve ordinary input",
            ),
            (
                "[inventory.keys.normal]\nrefresh = [\"Ctrl+c\"]",
                "native terminal controls",
            ),
            (
                "[inventory.keys.normal]\nrefresh = [\"Banana\"]",
                "invalid inventory key",
            ),
        ] {
            let error = refused(settings);
            assert!(error.contains(expected), "{settings}: {error}");
        }
    }

    /// Each binding with the key event the terminal sends for it: a byte such as 0x09 arrives
    /// as Tab, and a Ctrl+symbol as the Ctrl+character the terminal's byte maps to.
    #[test]
    fn terminal_equivalent_keys_share_reachability_and_collision_checks() {
        let control = |character| KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL);
        for (binding, event) in [
            ("Ctrl+i", KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
            ("Ctrl+M", KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            ("Ctrl+A", control('a')),
            ("Ctrl+]", control('5')),
            ("Ctrl+@", control(' ')),
        ] {
            let bindings = load(&format!(
                "[inventory.keys.search]\naccept = [\"{binding}\"]"
            ))
            .unwrap_or_else(|error| panic!("{binding}: {error}"));
            assert_eq!(
                bindings.action(Mode::Search, event),
                Some(Action::Accept),
                "{binding}"
            );
            assert!(
                bindings
                    .hint(Mode::Search, Action::Accept)
                    .contains(binding),
                "{binding}"
            );
        }
        for (settings, expected) in [
            (
                "[inventory.keys.normal]\nquit = [\"Ctrl+m\"]",
                "[inventory.keys.normal] binds Ctrl+m to quit and to session",
            ),
            (
                "[inventory.keys.search]\naccept = [\"Ctrl+0\"]",
                "unsupported Ctrl binding",
            ),
            (
                "[inventory.keys.search]\naccept = [\"Ctrl+Enter\"]",
                "unsupported Ctrl binding",
            ),
            (
                "[inventory.keys.search]\naccept = [\"Ctrl+[\"]",
                "[inventory.keys.search] binds Ctrl+[ to accept and to cancel",
            ),
            (
                "[inventory.keys.search]\naccept = [\"Ctrl+?\"]",
                "preserve ordinary input",
            ),
        ] {
            let error = refused(settings);
            assert!(error.contains(expected), "{settings}: {error}");
        }
    }

    #[test]
    fn confirmation_help_takes_q_once_cancel_gives_it_up() {
        let bindings = load("[inventory.keys.confirmation]\nhelp = [\"q\"]\ncancel = [\"Esc\"]")
            .expect("the map loads");
        assert_eq!(
            bindings.action(Mode::Confirmation, parse_key("q").unwrap()),
            Some(Action::Help)
        );
        assert_eq!(bindings.keys(Mode::Confirmation, Action::Cancel), ["Esc"]);
    }

    #[test]
    fn an_explicit_key_that_takes_another_actions_default_is_a_collision() {
        let overrides = |keys: &[(&str, &str)]| {
            [(
                "worktrees".to_owned(),
                keys.iter()
                    .map(|(action, key)| ((*action).to_owned(), vec![(*key).to_owned()]))
                    .collect(),
            )]
            .into()
        };
        let error = Bindings::load(overrides(&[("fetch", "/")]))
            .err()
            .expect("the default of filter stays");
        assert_eq!(
            error,
            "[inventory.keys.worktrees] binds / to filter and to fetch"
        );
        let bindings = Bindings::load(overrides(&[("fetch", "/"), ("filter", "n")]))
            .expect("filter moved off the key");
        let slash = parse_key("/").unwrap();
        assert_eq!(bindings.action(Mode::Worktrees, slash), Some(Action::Fetch));
        assert_eq!(bindings.keys(Mode::Worktrees, Action::Filter), ["n"]);
        let error = Bindings::load(
            [(
                "normal".to_owned(),
                [("search".to_owned(), vec!["s".to_owned()])].into(),
            )]
            .into(),
        )
        .err()
        .expect("the default of session_menu stays");
        assert_eq!(
            error,
            "[inventory.keys.normal] binds s to search and to session_menu"
        );
    }

    #[test]
    fn help_defaults_to_question_mark_and_f1_in_normal_mode() {
        let bindings = Bindings::load(Default::default()).unwrap();
        assert_eq!(bindings.keys(Mode::Normal, Action::Help), ["?", "F1"]);
        let error = Bindings::load(
            [(
                "normal".to_owned(),
                [("refresh".to_owned(), vec!["F1".to_owned()])].into(),
            )]
            .into(),
        )
        .err()
        .expect("F1 stays on help");
        assert_eq!(
            error,
            "[inventory.keys.normal] binds F1 to help and to refresh"
        );
    }

    #[test]
    fn the_menu_mode_and_the_menu_register_and_unregister_actions_are_unknown() {
        let error = |mode: &str, action: &str| {
            Bindings::load(
                [(
                    mode.to_owned(),
                    [(action.to_owned(), vec!["x".to_owned()])].into(),
                )]
                .into(),
            )
            .err()
            .expect("the name is unknown")
        };
        assert_eq!(error("menu", "accept"), "unknown inventory key mode `menu`");
        for action in ["menu", "register", "unregister"] {
            assert_eq!(
                error("normal", action),
                format!("unknown inventory action `normal.{action}`")
            );
        }
    }
}

//! The Remote popup on `r` and its dialogs: open in the browser, rename, archive, visibility,
//! create and publish, and the GitHub delete the Delete popup confirms. Every rule and check
//! comes from the remote service the CLI verbs use; a dialog only stands in for the CLI's prompt.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use super::keys::{Action, Mode};
use super::text::TextInput;
use super::{
    Available, Entry, InventorySession, POPUP, Selection, View, WIDE_POPUP, choice_line, cursor,
    dim, exact_field_lines, faint, field_lines, first_key_hint, focus, home_relative, model,
    popup_body_width, refresh, rows_hint, start_batch, tint,
};
use crate::application::batch::{self, AddChoice, Batch, BatchAction, Eligibility};
use crate::application::ports::{
    CreateOptions, Desktop, Interaction, InteractionError, Owner, OwnerKind, RemovalFilesystem,
    Visibility,
};
use crate::application::remote::{self, ActionError, Done};
use crate::application::warehouse;
use crate::domain::config::{Config, RemoteAction};
use crate::domain::repository::RepositoryRef;
use crate::infrastructure::config::CommandConfigStore;
use crate::infrastructure::desktop::NativeDesktop;
use crate::infrastructure::filesystem::Filesystem;
use crate::infrastructure::git::NativeGit;
use crate::infrastructure::inventory::LocalInventoryFilesystem;
use crate::infrastructure::providers::ConfiguredProviders;
use crate::infrastructure::shell::Shell;
use crate::presentation::escape;

/// What a Remote line, "Delete everywhere…" or "Create repository…" does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    Rename,
    Archive(bool),
    Visibility(Visibility),
    Delete,
    Create,
    Publish,
}

/// A line of the Remote popup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    Open,
    Visibility,
    Archive,
    Move,
    Publish,
}

impl Item {
    pub(super) const ALL: [Self; 5] = [
        Self::Open,
        Self::Visibility,
        Self::Archive,
        Self::Move,
        Self::Publish,
    ];

    /// The fixed letter shown next to the line.
    pub(super) fn letter(self) -> char {
        match self {
            Self::Open => 'o',
            Self::Visibility => 'v',
            Self::Archive => 'a',
            Self::Move => 'm',
            Self::Publish => 'p',
        }
    }
}

/// One line of the Remote popup: the row's value on the right, or the reason it is refused.
pub(super) struct RemoteLine {
    pub(super) item: Item,
    pub(super) label: String,
    /// What a refusal names.
    name: &'static str,
    value: String,
    pub(super) reason: Option<String>,
}

/// The open Remote popup: its row, the selected line, the row's remotes as Git named them when
/// it opened, and the line that asks which remote or which visibility.
pub(super) struct Popup {
    key: model::RowKey,
    cursor: usize,
    remotes: Vec<(String, String)>,
    choosing: Option<Item>,
}

impl Popup {
    pub(super) fn is(&self, row: &model::InventoryRow) -> bool {
        row.key == self.key
    }
}

/// The running action and what earlier actions taught about each repository.
#[derive(Default)]
pub(super) struct Remote {
    job: Option<Job>,
    /// Archive and visibility as the last action left them, by identity.
    known: HashMap<String, (Option<bool>, Option<Visibility>)>,
}

struct Job {
    identity: String,
    status: String,
    handle: JoinHandle<Result<Done, ActionError>>,
    /// The form that started the action, reopened when the action is refused.
    dialog: Option<Dialog>,
    /// A publish, which reports `published` and clones nothing.
    publish: bool,
    /// A create that clones what it created.
    clone: bool,
    /// The session record of the checkout a delete removes, closed once it is removed.
    close: Option<PathBuf>,
}

enum Op {
    Archive(bool),
    Visibility(Visibility),
    Rename(String),
    Delete,
    Create {
        visibility: Visibility,
        options: CreateOptions,
        clone: bool,
        register: bool,
    },
    Publish {
        source: PathBuf,
        visibility: Visibility,
        description: Option<String>,
        register: bool,
    },
}

/// The Create repository popup is wide enough for a long `host/owner/name`.
const CREATE_POPUP: u16 = 104;

/// The owners the provider lists for the create host, asked once when the form opens.
enum Owners {
    Loading(JoinHandle<Result<Vec<Owner>, String>>),
    Ready(Vec<Owner>),
    /// Owner is a plain field: the provider could not list owners, with gh's reason, or no
    /// provider allows create.
    Failed(Option<String>),
}

/// The Create repository form on `c`.
pub(super) struct Form {
    owner: TextInput,
    name: TextInput,
    description: TextInput,
    /// Create on the first host whose github provider allows create; else `git init` locally.
    remote: bool,
    private: bool,
    readme: bool,
    gitignore: TextInput,
    license: TextInput,
    template: TextInput,
    clone: bool,
    register: bool,
    /// Owner, Name, Description, Remote, Visibility, README, .gitignore, License, Template,
    /// Clone, Register.
    focus: usize,
    rejected: Option<String>,
    /// What Owner offers while Remote is on.
    owners: Owners,
    /// What Owner offers while Remote is off: the owner folders under root.
    folders: Vec<String>,
    /// The highlighted owner among those matching the typed text.
    pick: usize,
}

/// What Owner offers while it has focus: owners still loading, or those matching the typed text
/// with their label.
enum Picker {
    Loading,
    Owners(Vec<(String, &'static str)>),
}

impl Form {
    const OWNER: usize = 0;
    const NAME: usize = 1;
    const DESCRIPTION: usize = 2;
    const REMOTE: usize = 3;
    const VISIBILITY: usize = 4;
    const README: usize = 5;
    const GITIGNORE: usize = 6;
    const LICENSE: usize = 7;
    const TEMPLATE: usize = 8;
    const CLONE: usize = 9;
    const REGISTER: usize = 10;
    const LINES: usize = 11;
    /// Lines the form keeps but neither draws nor focuses. They are free text until the popup
    /// offers GitHub's lists, and GitHub matches .gitignore names case-sensitively. An empty
    /// list shows them again.
    const HIDDEN: &[usize] = &[Self::GITIGNORE, Self::LICENSE, Self::TEMPLATE];

    fn hidden(index: usize) -> bool {
        Self::HIDDEN.contains(&index)
    }

    /// The owner picker while Owner has focus. `None` leaves Owner a plain field: the provider
    /// failed to list owners, or there are none to offer. An exact match comes first.
    fn picker(&self) -> Option<Picker> {
        if self.focus != Self::OWNER {
            return None;
        }
        let owners: Vec<(String, &'static str)> = if self.remote {
            match &self.owners {
                Owners::Loading(_) => return Some(Picker::Loading),
                Owners::Failed(_) => return None,
                Owners::Ready(owners) => owners
                    .iter()
                    .map(|owner| {
                        let label = if owner.kind == OwnerKind::User {
                            "you"
                        } else {
                            "org"
                        };
                        (owner.login.clone(), label)
                    })
                    .collect(),
            }
        } else {
            self.folders
                .iter()
                .map(|folder| (folder.clone(), ""))
                .collect()
        };
        if owners.is_empty() {
            return None;
        }
        let typed = self.owner.trim().to_lowercase();
        let mut matching: Vec<_> = owners
            .into_iter()
            .filter(|(login, _)| login.to_lowercase().contains(&typed))
            .collect();
        matching.sort_by_key(|(login, _)| login.to_lowercase() != typed);
        Some(Picker::Owners(matching))
    }

    /// Why line `index` takes no input: every GitHub line needs Remote, and a template
    /// replaces README, .gitignore and License, as gh refuses the mix.
    fn waits(&self, index: usize) -> Option<&'static str> {
        match index {
            Self::OWNER | Self::NAME | Self::REMOTE => None,
            _ if !self.remote => Some("needs Remote"),
            Self::README | Self::GITIGNORE | Self::LICENSE if self.templated() => {
                Some("not with Template")
            }
            _ => None,
        }
    }

    fn templated(&self) -> bool {
        !self.template.trim().is_empty()
    }

    /// Moves focus to the next line that takes input, Remote only with a provider that allows
    /// create.
    fn step(&mut self, provider: bool, forward: bool) {
        self.pick = 0;
        let step = if forward { 1 } else { Self::LINES - 1 };
        loop {
            self.focus = (self.focus + step) % Self::LINES;
            if !Self::hidden(self.focus)
                && (self.focus != Self::REMOTE || provider)
                && self.waits(self.focus).is_none()
            {
                return;
            }
        }
    }

    /// The options gh gets: empty fields are left out, and so are the lines a template
    /// disables.
    fn options(&self) -> CreateOptions {
        let value = |text: &TextInput| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
        let template = value(&self.template);
        let plain = template.is_none();
        CreateOptions {
            description: value(&self.description),
            readme: plain && self.readme,
            gitignore: value(&self.gitignore).filter(|_| plain),
            license: value(&self.license).filter(|_| plain),
            template,
        }
    }
}

pub(super) enum Dialog {
    Repository(Form),
    Publish {
        repository: TextInput,
        description: TextInput,
        private: bool,
        register: bool,
        /// Repository, description, Private, Register.
        focus: usize,
        rejected: Option<String>,
        /// The local repository the publish pushes, which moves to the checkout path.
        source: PathBuf,
    },
    Rename {
        reference: RepositoryRef,
        checkout: Option<PathBuf>,
        registration: model::RegistrationState,
        text: TextInput,
        rejected: Option<String>,
    },
    Visibility {
        reference: RepositoryRef,
        target: Visibility,
        confirm: bool,
    },
}

impl Dialog {
    pub(super) fn view(&self) -> View {
        match self {
            Self::Repository(_) => View::CreateInput,
            Self::Publish { .. } => View::PublishInput,
            Self::Rename { .. } => View::RemoteRenameInput,
            Self::Visibility { .. } => View::RemoteVisibilityConfirm,
        }
    }
}

/// The dialogs confirm before an action starts, so the service never prompts.
struct Unattended;

impl Interaction for Unattended {
    fn confirm(&mut self, _message: &str, _default: bool) -> Result<bool, InteractionError> {
        Err(InteractionError::Failed(
            "the inventory confirms before an action starts".to_owned(),
        ))
    }

    fn input(
        &mut self,
        _message: &str,
        _placeholder: &str,
        _default: Option<&str>,
    ) -> Result<String, InteractionError> {
        Err(InteractionError::Failed(
            "the inventory confirms before an action starts".to_owned(),
        ))
    }
}

/// The one GitHub repository a row stands for, when its host has a github provider.
pub(super) fn target(row: &model::InventoryRow, config: &Config) -> Option<RepositoryRef> {
    let reference = RepositoryRef::parse(super::identity(row)?).ok()?;
    let github = config
        .providers
        .get(&reference.host.to_ascii_lowercase())
        .is_some_and(|provider| provider.preset == "github");
    (github && !reference.is_wildcard()).then_some(reference)
}

/// Hosts whose github provider allows creating repositories.
fn create_hosts(config: &Config) -> Vec<&str> {
    config
        .providers
        .iter()
        .filter(|(_, provider)| {
            provider.preset == "github" && provider.remote_actions.contains(&RemoteAction::Create)
        })
        .map(|(host, _)| host.as_str())
        .collect()
}

impl Remote {
    pub(super) fn running(&self) -> bool {
        self.job.is_some()
    }
}

/// Why no GitHub action can start right now.
fn busy(session: &InventorySession) -> Option<String> {
    if session.github.job.is_some() {
        Some("a GitHub action is running".to_owned())
    } else if session.running() {
        Some("a batch is running".to_owned())
    } else {
        None
    }
}

/// Why `action` is unavailable on `reference`; a GitHub action targets one row, never the marks.
fn blocked(
    session: &InventorySession,
    reference: &RepositoryRef,
    action: RemoteAction,
) -> Option<String> {
    let marked = session.marks.len();
    (marked > 0)
        .then(|| format!("one row only · {marked} marked"))
        .or_else(|| busy(session))
        .or_else(|| {
            remote::allowed(&session.config, reference, action)
                .err()
                .map(|_| format!("not in remote_actions (add \"{}\")", action.as_str()))
        })
}

pub(super) fn visibility_of(
    session: &InventorySession,
    reference: &RepositoryRef,
) -> Option<Visibility> {
    session
        .github
        .known
        .get(&reference.identity())
        .and_then(|(_, visibility)| *visibility)
}

/// The visibility the last action left, else the one the provider reported for the row.
pub(super) fn shown_visibility(
    session: &InventorySession,
    row: &model::InventoryRow,
    reference: &RepositoryRef,
) -> Option<Visibility> {
    visibility_of(session, reference).or(match row.remote_status {
        Some(model::RemoteStatus::Public) => Some(Visibility::Public),
        Some(model::RemoteStatus::Private) => Some(Visibility::Private),
        _ => None,
    })
}

/// Whether the row's repository is archived, as the last action left it or the provider said.
fn archived(
    session: &InventorySession,
    row: &model::InventoryRow,
    reference: &RepositoryRef,
) -> bool {
    session
        .github
        .known
        .get(&reference.identity())
        .and_then(|(archived, _)| *archived)
        .or(row.archived)
        == Some(true)
}

/// The Remote popup's lines for `row`. `o` lists the remote names in `remotes`; without them it
/// stands for the row's own address.
pub(super) fn lines(
    session: &InventorySession,
    row: &model::InventoryRow,
    remotes: Option<&[(String, String)]>,
) -> Vec<RemoteLine> {
    let line = |item, label: &str, name, value: String, reason: Option<String>| RemoteLine {
        item,
        label: label.to_owned(),
        name,
        value,
        reason,
    };
    if row.worktree_of().is_some() {
        let refused = |item, label: &str, name| {
            line(
                item,
                label,
                name,
                String::new(),
                Some(model::WORKTREE_ROW.to_owned()),
            )
        };
        return vec![
            refused(Item::Open, "Open in browser", "Open in browser"),
            refused(Item::Visibility, "Visibility", "Visibility"),
            refused(Item::Archive, "Archive", "Archive"),
            refused(Item::Move, "Move: owner / name", "Move"),
            refused(Item::Publish, "Publish to GitHub", "Publish to GitHub"),
        ];
    }
    let reference = target(row, &session.config);
    let gate = |action| match &reference {
        Some(reference) => blocked(session, reference, action),
        None => Some("no GitHub repository".to_owned()),
    };
    let open = match (remotes, model::web_url(row, &session.config)) {
        (Some(remotes), _) if remotes.len() > 1 => Ok(remotes
            .iter()
            .map(|(name, _)| escape(name))
            .collect::<Vec<_>>()
            .join(", ")),
        (_, Ok(_)) => Ok(remotes
            .and_then(<[_]>::first)
            .map(|(name, _)| escape(name))
            .unwrap_or_default()),
        (_, Err(reason)) => Err(reason.to_owned()),
    };
    let visibility = reference
        .as_ref()
        .and_then(|reference| shown_visibility(session, row, reference))
        .map_or("unknown", Visibility::as_str);
    let archive = if reference
        .as_ref()
        .is_some_and(|reference| archived(session, row, reference))
    {
        "Unarchive"
    } else {
        "Archive"
    };
    vec![
        match open {
            Ok(value) => line(
                Item::Open,
                "Open in browser",
                "Open in browser",
                value,
                None,
            ),
            Err(reason) => line(
                Item::Open,
                "Open in browser",
                "Open in browser",
                String::new(),
                Some(reason),
            ),
        },
        line(
            Item::Visibility,
            "Visibility",
            "Visibility",
            visibility.to_owned(),
            gate(RemoteAction::Visibility),
        ),
        line(
            Item::Archive,
            archive,
            archive,
            String::new(),
            gate(RemoteAction::Archive),
        ),
        line(
            Item::Move,
            "Move: owner / name",
            "Move",
            reference
                .as_ref()
                .map(|reference| escape(reference.path.replace('/', " / ")))
                .unwrap_or_default(),
            gate(RemoteAction::Rename),
        ),
        line(
            Item::Publish,
            "Publish to GitHub",
            "Publish to GitHub",
            String::new(),
            publish_refused(session, row),
        ),
    ]
}

/// Why `row` cannot be published to GitHub; only a local repository without a remote can.
fn publish_refused(session: &InventorySession, row: &model::InventoryRow) -> Option<String> {
    if !matches!(row.key, model::RowKey::Path(_)) {
        return Some(match super::identity(row) {
            _ if target(row, &session.config).is_some() => "already on GitHub".to_owned(),
            Some(identity)
                if !matches!(row.key, model::RowKey::Pattern(_))
                    && !identity.starts_with("file://") =>
            {
                format!(
                    "already on {}",
                    escape(identity.split('/').next().unwrap_or_default())
                )
            }
            _ => "not a local repository".to_owned(),
        });
    }
    let marked = session.marks.len();
    if marked > 0 {
        return Some(format!("one row only · {marked} marked"));
    }
    busy(session).or_else(|| create_refused(&session.config))
}

/// Why no repository can be created on GitHub: no github provider allows it.
fn create_refused(config: &Config) -> Option<String> {
    if !create_hosts(config).is_empty() {
        return None;
    }
    Some(
        if config
            .providers
            .values()
            .any(|provider| provider.preset == "github")
        {
            format!(
                "not in remote_actions (add \"{}\")",
                RemoteAction::Create.as_str()
            )
        } else {
            "no GitHub provider".to_owned()
        },
    )
}

/// Opens the Remote popup on `row`; a worktree row answers with its reason instead.
pub(super) fn open(
    session: &mut InventorySession,
    selection: &mut Selection,
    row: Option<&model::InventoryRow>,
) -> bool {
    let Some(row) = row else {
        return false;
    };
    if row.worktree_of().is_some() {
        session.message = Some(format!("Remote unavailable: {}", model::WORKTREE_ROW));
        return false;
    }
    selection.remote = Some(Popup {
        key: row.key.clone(),
        cursor: 0,
        remotes: super::row_remotes(row),
        choosing: None,
    });
    true
}

/// Runs `item` on `row` as its letter in the Remote popup does.
pub(super) fn run(
    session: &mut InventorySession,
    selection: &mut Selection,
    row: Option<&model::InventoryRow>,
    item: Item,
) {
    if let Some(row) = row
        && open(session, selection, Some(row))
    {
        choose(session, selection, row, item);
        if selection
            .remote
            .as_ref()
            .is_some_and(|popup| popup.choosing.is_none())
        {
            selection.remote = None;
        }
    }
}

/// Runs a line: a refused one says why and the popup stays; `o` with several remotes and `v`
/// with an unknown visibility ask which first.
fn choose(
    session: &mut InventorySession,
    selection: &mut Selection,
    row: &model::InventoryRow,
    item: Item,
) {
    let Some(popup) = selection.remote.as_mut() else {
        return;
    };
    let Some(line) = lines(session, row, Some(&popup.remotes))
        .into_iter()
        .find(|line| line.item == item)
    else {
        return;
    };
    if let Some(reason) = line.reason {
        session.message = Some(format!("{} unavailable: {reason}", line.name));
        return;
    }
    let reference = target(row, &session.config);
    let visibility = reference
        .as_ref()
        .and_then(|reference| shown_visibility(session, row, reference));
    if (item == Item::Open && popup.remotes.len() > 1)
        || (item == Item::Visibility && visibility.is_none())
    {
        popup.choosing = Some(item);
        popup.cursor = 0;
        return;
    }
    selection.remote = None;
    let act = match item {
        Item::Open => {
            session.message = Some(browse(model::web_url(row, &session.config)));
            return;
        }
        Item::Visibility if visibility == Some(Visibility::Public) => {
            Act::Visibility(Visibility::Private)
        }
        Item::Visibility => Act::Visibility(Visibility::Public),
        Item::Archive => Act::Archive(line.name == "Archive"),
        Item::Move => Act::Rename,
        Item::Publish => Act::Publish,
    };
    activate(session, selection, act, Some(row));
}

/// Opens `url` in the browser and says so, or why not.
fn browse(url: Result<String, &'static str>) -> String {
    match url
        .map_err(str::to_owned)
        .and_then(|url| NativeDesktop.open(&url).map(|()| url))
    {
        Ok(url) => format!("Opening {} in the browser", escape(url)),
        Err(reason) => format!("Open in browser unavailable: {}", escape(reason)),
    }
}

/// The choices `o` or `v` asks between.
fn choices(popup: &Popup, config: &Config) -> Vec<(String, Result<String, &'static str>)> {
    match popup.choosing {
        Some(Item::Open) => popup
            .remotes
            .iter()
            .map(|(name, url)| (escape(name), model::remote_web_url(url, config)))
            .collect(),
        Some(_) => vec![
            ("Make public…".to_owned(), Ok(String::new())),
            ("Make private…".to_owned(), Ok(String::new())),
        ],
        None => Vec::new(),
    }
}

/// Applies one key to the open Remote popup. Its letters are fixed; navigation, accept and
/// cancel come from the popup bindings.
pub(super) fn popup_key(
    session: &mut InventorySession,
    selection: &mut Selection,
    rows: &[model::InventoryRow],
    action: Option<Action>,
    key: KeyEvent,
) {
    let Some(popup) = selection.remote.as_mut() else {
        return;
    };
    let Some(row) = rows.iter().find(|row| popup.is(row)) else {
        selection.remote = None;
        return;
    };
    let count = match popup.choosing {
        Some(_) => choices(popup, &session.config).len(),
        None => Item::ALL.len(),
    };
    let (cursor, choosing) = (popup.cursor, popup.choosing);
    match action {
        Some(Action::Cancel) => selection.remote = None,
        Some(Action::Up) => popup.cursor = cursor.saturating_sub(1),
        Some(Action::Down) => popup.cursor = (cursor + 1).min(count.saturating_sub(1)),
        Some(Action::Accept) => match choosing {
            None => choose(session, selection, row, Item::ALL[cursor]),
            Some(Item::Open) => {
                let url = popup
                    .remotes
                    .get(cursor)
                    .map(|(_, url)| model::remote_web_url(url, &session.config));
                selection.remote = None;
                if let Some(url) = url {
                    session.message = Some(browse(url));
                }
            }
            Some(_) => {
                selection.remote = None;
                let target = if cursor == 0 {
                    Visibility::Public
                } else {
                    Visibility::Private
                };
                activate(session, selection, Act::Visibility(target), Some(row));
            }
        },
        None if choosing.is_none() => {
            if let KeyCode::Char(letter) = key.code
                && key.modifiers.is_empty()
                && let Some(item) = Item::ALL.into_iter().find(|item| item.letter() == letter)
            {
                choose(session, selection, row, item);
            }
        }
        _ => {}
    }
}

/// Draws the Remote popup inside `area`: `Remote · <name>` with the host on the right.
pub(super) fn draw_popup(
    frame: &mut ratatui::Frame<'_>,
    popup: &Popup,
    session: &InventorySession,
    row: Option<&model::InventoryRow>,
    name: &str,
    area: Rect,
) {
    let bindings = &session.bindings;
    let width = usize::from(popup_body_width(area, POPUP));
    let body = match row {
        None => Paragraph::new("The row is unavailable or stale.").wrap(Wrap { trim: false }),
        Some(_) if popup.choosing.is_some() => Paragraph::new(
            choices(popup, &session.config)
                .into_iter()
                .enumerate()
                .map(|(index, (label, url))| {
                    let hint = match &url {
                        Ok(url) => escape(url),
                        Err(reason) => (*reason).to_owned(),
                    };
                    choice_line(&label, &hint, url.is_ok(), index == popup.cursor, width)
                })
                .collect::<Vec<_>>(),
        ),
        Some(row) => Paragraph::new(
            lines(session, row, Some(&popup.remotes))
                .into_iter()
                .enumerate()
                .map(|(index, line)| {
                    choice_line(
                        &format!("{} {}", line.item.letter(), line.label),
                        line.reason.as_deref().unwrap_or(&line.value),
                        line.reason.is_none(),
                        index == popup.cursor,
                        width,
                    )
                })
                .collect::<Vec<_>>(),
        ),
    };
    let host = row
        .and_then(super::identity)
        .filter(|identity| !identity.starts_with("file://"))
        .and_then(|identity| identity.split_once('/'))
        .map(|(host, _)| escape(host))
        .unwrap_or_default();
    let select = rows_hint(bindings, Mode::Popup);
    super::draw_titled_popup(
        frame,
        area,
        POPUP,
        [&format!("Remote · {name}"), &host],
        body,
        [
            if select.is_empty() {
                select
            } else {
                format!("{select} select")
            },
            first_key_hint(bindings, Mode::Popup, Action::Accept, "choose"),
            first_key_hint(bindings, Mode::Popup, Action::Cancel, "close"),
        ]
        .into_iter()
        .filter(|hint| !hint.is_empty())
        .collect::<Vec<_>>()
        .join(" · "),
    );
}

/// "Delete everywhere…" for a row with one GitHub repository.
pub(super) fn group(
    session: &InventorySession,
    row: Option<&model::InventoryRow>,
) -> Option<Available> {
    let reference = target(row?, &session.config)?;
    Some(Available::new(
        &session.bindings,
        Entry::Github(Act::Delete),
        "Delete everywhere…",
        blocked(session, &reference, RemoteAction::Delete),
    ))
}

/// "Create repository…", which needs no row and no provider.
pub(super) fn create_line(session: &InventorySession) -> Available {
    Available::new(
        &session.bindings,
        Entry::Github(Act::Create),
        "Create repository…",
        busy(session),
    )
}

/// Runs a chosen GitHub entry: opens its dialog or starts it right away.
pub(super) fn activate(
    session: &mut InventorySession,
    selection: &mut Selection,
    act: Act,
    row: Option<&model::InventoryRow>,
) {
    let host = create_hosts(&session.config)
        .first()
        .map(|host| format!("{host}/"))
        .unwrap_or_default();
    if act == Act::Create {
        let owner = row
            .and_then(|row| super::owner(row, &session.root))
            .unwrap_or_default();
        let remote = create_refused(&session.config).is_none();
        let owners = if remote {
            let config = session.config.clone();
            let host = host.trim_end_matches('/').to_owned();
            Owners::Loading(std::thread::spawn(move || {
                remote::owners(&ConfiguredProviders::from_config(&config)?, &host)
            }))
        } else {
            Owners::Failed(None)
        };
        selection.github = Some(Dialog::Repository(Form {
            focus: usize::from(!owner.is_empty()),
            owner: owner.into(),
            name: TextInput::default(),
            description: TextInput::default(),
            remote,
            owners,
            folders: remote::local_owners(&Filesystem, &session.root).unwrap_or_default(),
            pick: 0,
            private: true,
            readme: false,
            gitignore: TextInput::default(),
            license: TextInput::default(),
            template: TextInput::default(),
            clone: true,
            register: true,
            rejected: None,
        }));
        return;
    }
    if act == Act::Publish {
        if let Some((row, source)) = row.and_then(|row| Some((row, row.observed_path.clone()?))) {
            let name = source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let repository = match super::owner(row, &session.root) {
                Some(owner) => format!("{host}{owner}/{name}"),
                None => host,
            };
            selection.github = Some(Dialog::Publish {
                repository: repository.into(),
                description: TextInput::default(),
                private: true,
                register: true,
                focus: 0,
                rejected: None,
                source,
            });
        }
        return;
    }
    let Some((row, reference)) = row.and_then(|row| Some((row, target(row, &session.config)?)))
    else {
        return;
    };
    match act {
        Act::Archive(archived) => {
            start(session, reference, Op::Archive(archived), None);
        }
        Act::Visibility(target) => {
            selection.preview_fresh = true;
            selection.github = Some(Dialog::Visibility {
                reference,
                target,
                confirm: false,
            });
        }
        Act::Rename => {
            let checkout = warehouse::destination(&session.config, &reference, &session.home)
                .ok()
                .filter(|path| std::fs::symlink_metadata(path).is_ok());
            let name = reference
                .path
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned();
            selection.github = Some(Dialog::Rename {
                reference,
                checkout,
                registration: row.registration.clone(),
                text: name.into(),
                rejected: None,
            });
        }
        // The Delete popup takes the delete entry.
        Act::Delete | Act::Create | Act::Publish => {}
    }
}

/// The checkout at the configured destination of `reference` and its losses, or why it cannot
/// be checked; `None` without one. The same guards the service runs; it runs them again before
/// GitHub is touched.
pub(super) fn checkout(
    session: &InventorySession,
    reference: &RepositoryRef,
) -> Option<(PathBuf, Result<Vec<String>, String>)> {
    match warehouse::destination(&session.config, reference, &session.home) {
        Err(error) => Some((PathBuf::new(), Err(error))),
        Ok(path) => match Filesystem.metadata_exists(&path) {
            Ok(false) => None,
            Ok(true) => {
                let inspected = warehouse::inspect_exact_removal(
                    &NativeGit,
                    &Filesystem,
                    &session.root,
                    &path,
                    &reference.clone_url,
                )
                .map(|checkout| checkout.losses);
                Some((path, inspected))
            }
            Err(error) => Some((path, Err(error.to_string()))),
        },
    }
}

/// Deletes `reference` on GitHub, then its checkout and declaration, never forced. With
/// `close`, the session recorded there closes once the checkout is removed.
pub(super) fn delete(
    session: &mut InventorySession,
    reference: RepositoryRef,
    close: Option<PathBuf>,
) {
    if start(session, reference, Op::Delete, None)
        && let Some(job) = session.github.job.as_mut()
    {
        job.close = close;
    }
}

fn verb(op: &Op) -> &'static str {
    match op {
        Op::Archive(true) => "Archiving",
        Op::Archive(false) => "Unarchiving",
        Op::Visibility(Visibility::Public) => "Making public",
        Op::Visibility(_) => "Making private",
        Op::Rename(_) => "Renaming",
        Op::Delete => "Deleting",
        Op::Create { .. } => "Creating",
        Op::Publish { .. } => "Publishing",
    }
}

/// Runs `op` off the UI loop; the status line shows it until `poll` reports the outcome.
/// Returns whether it started.
fn start(
    session: &mut InventorySession,
    reference: RepositoryRef,
    op: Op,
    dialog: Option<Dialog>,
) -> bool {
    if let Some(reason) = busy(session) {
        session.message = Some(format!("GitHub action unavailable: {reason}"));
        return false;
    }
    let identity = reference.identity();
    let status = format!(
        "{} {} on {}… · quitting waits for it",
        verb(&op),
        escape(&reference.path),
        escape(&reference.host)
    );
    let publish = matches!(op, Op::Publish { .. });
    let clone = matches!(op, Op::Create { clone: true, .. });
    let config = session.config.clone();
    let config_path = session.config_path.clone();
    let home = session.home.clone();
    let handle = std::thread::spawn(move || {
        let providers = ConfiguredProviders::from_config(&config)?;
        let store = CommandConfigStore::quiet();
        let mut unattended = Unattended;
        match op {
            Op::Archive(archived) => remote::archive(&config, &providers, &reference, archived)
                .map(|mutation| Done::Archived(archived, mutation)),
            Op::Visibility(visibility) => remote::visibility(
                &config,
                &providers,
                &mut unattended,
                &reference,
                visibility,
                true,
            )
            .map(|mutation| Done::Visibility(visibility, mutation)),
            Op::Rename(name) => remote::rename(
                &config,
                &providers,
                &store,
                &NativeGit,
                &Filesystem,
                &mut unattended,
                &config_path,
                &reference,
                &name,
                true,
                &home,
            )
            .map(Done::Renamed),
            // Never forced: local losses refuse before GitHub is touched.
            Op::Delete => remote::delete(
                &config,
                &providers,
                &store,
                &NativeGit,
                &Filesystem,
                &mut unattended,
                &config_path,
                &reference,
                true,
                false,
                &home,
            )
            .map(Done::Deleted),
            Op::Create {
                visibility,
                options,
                register,
                ..
            } => remote::create_with(
                &config, &providers, &NativeGit, &reference, visibility, &options, &home,
            )
            .map(|_| Done::Created { register }),
            Op::Publish {
                source,
                visibility,
                description,
                register,
            } => remote::publish_into_root(
                &config,
                &providers,
                &NativeGit,
                &Filesystem,
                &reference,
                visibility,
                description.as_deref(),
                &source,
                &home,
            )
            .and_then(|destination| {
                remote::settle_published(
                    &store,
                    &Shell,
                    &config_path,
                    &reference.identity(),
                    register,
                    None,
                    &source,
                    &destination,
                )
            })
            .map(|()| Done::Created { register }),
        }
    });
    session.github.job = Some(Job {
        identity,
        status,
        handle,
        dialog,
        publish,
        clone,
        close: None,
    });
    true
}

/// The status line of the running action.
pub(super) fn status(session: &InventorySession) -> Option<String> {
    session.github.job.as_ref().map(|job| job.status.clone())
}

fn report(identity: &str, result: &Result<Done, ActionError>, publish: bool) -> String {
    match result {
        Ok(_) if publish => format!("{}: published", escape(identity)),
        Ok(done) => format!("{}: {}", escape(identity), done.outcome()),
        Err(ActionError::Declined | ActionError::Cancelled) => {
            format!("{}: cancelled", escape(identity))
        }
        Err(ActionError::Failed(error)) => format!("{}: {}", escape(identity), escape(error)),
    }
}

/// Reports a finished action and refreshes what it changed. A created repository goes on to
/// the clone batch Add uses.
pub(super) fn poll(session: &mut InventorySession, selection: &mut Selection) {
    poll_owners(session, selection);
    if !session
        .github
        .job
        .as_ref()
        .is_some_and(|job| job.handle.is_finished())
    {
        return;
    }
    let job = session.github.job.take().expect("a finished job");
    let result = job
        .handle
        .join()
        .unwrap_or_else(|_| Err(ActionError::Failed("the action panicked".to_owned())));
    let known = session
        .github
        .known
        .entry(job.identity.clone())
        .or_default();
    match &result {
        Ok(Done::Archived(archived, _)) => known.0 = Some(*archived),
        Ok(Done::Visibility(visibility, _)) => known.1 = Some(*visibility),
        _ => {}
    }
    let mut message = match (&result, job.dialog) {
        // A refused form comes back with what was typed and the whole reason.
        (Err(ActionError::Failed(error)), Some(mut dialog)) if selection.github.is_none() => {
            if let Dialog::Repository(Form { rejected, .. })
            | Dialog::Publish { rejected, .. }
            | Dialog::Rename { rejected, .. } = &mut dialog
            {
                *rejected = Some(error.clone());
            }
            selection.github = Some(dialog);
            session.problems.record("github", escape(error));
            format!("{}: failed, the form shows why", escape(&job.identity))
        }
        // The status line cuts long text; the problems popup wraps the whole message.
        (Err(ActionError::Failed(error)), _) => {
            session.problems.record("github", escape(error));
            format!(
                "{}: failed, see Problems · {}",
                escape(&job.identity),
                escape(error)
            )
        }
        _ => report(&job.identity, &result, job.publish),
    };
    if let Some(checkout) = removed(&job.close, &result) {
        message = session.close_removed(message, checkout);
    }
    session.message = Some(message);
    // A failure can follow a change on GitHub, so the rows are read again either way.
    refresh(session);
    if session.remote.enabled() {
        session.remote.refresh();
    }
    if let Ok(Done::Created { register }) = result
        && !job.publish
    {
        clone_created(session, selection, &job.identity, job.clone, register);
    }
}

/// Takes the owners the provider listed into the open Create repository form; a failure leaves
/// Owner a plain field and says why on the status line.
fn poll_owners(session: &mut InventorySession, selection: &mut Selection) {
    let Some(Dialog::Repository(form)) = selection.github.as_mut() else {
        return;
    };
    if !matches!(&form.owners, Owners::Loading(handle) if handle.is_finished()) {
        return;
    }
    let Owners::Loading(handle) = std::mem::replace(&mut form.owners, Owners::Failed(None)) else {
        return;
    };
    form.owners = match handle
        .join()
        .unwrap_or_else(|_| Err("the lookup panicked".to_owned()))
    {
        Ok(owners) => Owners::Ready(owners),
        Err(error) => {
            session.message = None;
            Owners::Failed(Some(error))
        }
    };
    keep_owners_reason(session, selection);
}

/// Every key clears the status line, so the reason gh listed no owners comes back while the
/// Create repository form stays open.
fn keep_owners_reason(session: &mut InventorySession, selection: &Selection) {
    if session.message.is_none()
        && let Some(Dialog::Repository(form)) = &selection.github
        && let Owners::Failed(Some(reason)) = &form.owners
    {
        session.message = Some(format!("Owners unavailable: {}", escape(reason)));
    }
}

/// Runs the batch Add uses on a created repository: clone, register, or both.
fn clone_created(
    session: &mut InventorySession,
    selection: &mut Selection,
    identity: &str,
    clone: bool,
    register: bool,
) {
    let (action, choice, verb, command) = match (clone, register) {
        (true, true) => (
            BatchAction::CloneRegister,
            AddChoice::CloneRegister,
            "clone",
            "add",
        ),
        (true, false) => (BatchAction::Clone, AddChoice::Clone, "clone", "add"),
        (false, true) => (
            BatchAction::Register,
            AddChoice::Register,
            "register",
            "register",
        ),
        (false, false) => return,
    };
    let rows = session
        .report()
        .map(|report| report.rows)
        .unwrap_or_default();
    let preview = batch::add_preview(
        identity,
        &session.config,
        &session.root,
        &rows,
        session.complete,
        &LocalInventoryFilesystem,
    )
    .and_then(|preview| match preview.eligibility(choice) {
        Eligibility::Unavailable(reason) => Err(reason.to_owned()),
        _ if session.running() => Err("a batch is running".to_owned()),
        _ => Ok(preview),
    });
    match preview {
        Ok(preview) => {
            let target = if clone {
                preview.clone_target(action, escape(identity))
            } else {
                preview.target(escape(identity))
            };
            selection.close_popups(session);
            start_batch(
                session,
                selection,
                Batch {
                    previewed: true,
                    ..Batch::new(action, vec![target])
                },
            );
        }
        Err(reason) => {
            session.message = Some(format!(
                "created {}; {verb} unavailable: {}; rerun `lager {command} {}`",
                escape(identity),
                escape(reason),
                escape(identity)
            ));
        }
    }
}

/// A confirmed action always finishes: quitting waits for the running one and prints its
/// outcome, so a rename or delete is never cut between GitHub and the checkout.
pub(super) fn finish(session: &mut InventorySession) {
    let Some(job) = session.github.job.take() else {
        return;
    };
    if !job.handle.is_finished() {
        eprintln!(
            "lager: waiting for the GitHub action on {} to finish…",
            escape(&job.identity)
        );
    }
    let result = job
        .handle
        .join()
        .unwrap_or_else(|_| Err(ActionError::Failed("the action panicked".to_owned())));
    let mut message = report(&job.identity, &result, job.publish);
    if let Some(checkout) = removed(&job.close, &result) {
        message = session.close_removed(message, checkout);
    }
    // The status line marks a failure with `!`; on stderr the `lager:` prefix stands alone.
    let message = message.strip_prefix("! ").unwrap_or(&message);
    eprintln!("lager: {message}");
}

/// The session record to close once a delete has removed its checkout.
fn removed<'a>(close: &'a Option<PathBuf>, result: &Result<Done, ActionError>) -> Option<&'a Path> {
    close
        .as_deref()
        .filter(|_| matches!(result, Ok(Done::Deleted(deleted)) if deleted.removed))
}

/// Applies one key to the open dialog.
pub(super) fn key(
    session: &mut InventorySession,
    selection: &mut Selection,
    action: Option<Action>,
    key: KeyEvent,
) {
    let Some(dialog) = selection.github.as_mut() else {
        return;
    };
    let cancelled = |what: &str| Some(format!("{what} cancelled · nothing changed"));
    let forward = matches!(key.code, KeyCode::Tab | KeyCode::Down);
    let backward = matches!(key.code, KeyCode::BackTab | KeyCode::Up);
    match dialog {
        Dialog::Repository(form) => {
            // Tab walks only the lines that apply: GitHub lines need Remote, and Remote a provider.
            let provider = create_refused(&session.config).is_none();
            // While the owner picker shows, ↑/↓ move its highlight and Tab takes it.
            let picker = form
                .picker()
                .filter(|_| matches!(key.code, KeyCode::Up | KeyCode::Down | KeyCode::Tab));
            match action {
                Some(Action::Cancel) => {
                    selection.github = None;
                    session.message = cancelled("Create repository");
                }
                Some(Action::Accept) => {
                    let (owner, name) = (form.owner.trim().to_owned(), form.name.trim().to_owned());
                    if let Err(reason) = remote::check_owner_and_name(&owner, &name) {
                        form.rejected = Some(reason);
                    } else if !form.remote {
                        match remote::create_local(
                            &NativeGit,
                            &session.home,
                            &session.root,
                            &owner,
                            &name,
                        ) {
                            Ok(path) => {
                                selection.github = None;
                                session.message = Some(format!(
                                    "Created {}/{} at {}",
                                    escape(&owner),
                                    escape(&name),
                                    shown(&path, &session.home)
                                ));
                                refresh(session);
                            }
                            Err(reason) => form.rejected = Some(reason),
                        }
                    } else {
                        let host = create_hosts(&session.config)
                            .first()
                            .copied()
                            .unwrap_or_default()
                            .to_owned();
                        match RepositoryRef::parse(&format!("{host}/{owner}/{name}")) {
                            Ok(reference) => {
                                let op = Op::Create {
                                    visibility: if form.private {
                                        Visibility::Private
                                    } else {
                                        Visibility::Public
                                    },
                                    options: form.options(),
                                    clone: form.clone,
                                    register: form.register,
                                };
                                form.rejected = None;
                                let dialog = selection.github.take();
                                start(session, reference, op, dialog);
                            }
                            Err(error) => form.rejected = Some(error.to_string()),
                        }
                    }
                }
                None if picker.is_some() => {
                    let owners = match picker {
                        Some(Picker::Owners(owners)) => owners,
                        _ => Vec::new(),
                    };
                    let last = owners.len().saturating_sub(1);
                    form.rejected = None;
                    match key.code {
                        KeyCode::Up => form.pick = form.pick.min(last).saturating_sub(1),
                        KeyCode::Down => form.pick = (form.pick + 1).min(last),
                        _ => {
                            // A typed name that matches no owner is taken as typed.
                            if let Some((login, _)) = owners.into_iter().nth(form.pick.min(last)) {
                                form.owner = login.into();
                            }
                            form.step(provider, true);
                        }
                    }
                }
                None if forward => form.step(provider, true),
                None if backward => form.step(provider, false),
                None => {
                    match (form.focus, key.code) {
                        (Form::OWNER, _) => {
                            form.owner.edit(key);
                            form.pick = 0;
                        }
                        (Form::NAME, _) => form.name.edit(key),
                        (Form::DESCRIPTION, _) => form.description.edit(key),
                        (Form::REMOTE, KeyCode::Char(' ')) => {
                            form.remote = !form.remote;
                            form.pick = 0;
                        }
                        (Form::VISIBILITY, KeyCode::Char(' ')) => form.private = !form.private,
                        (Form::VISIBILITY, KeyCode::Left) => form.private = true,
                        (Form::VISIBILITY, KeyCode::Right) => form.private = false,
                        (Form::README, KeyCode::Char(' ')) => form.readme = !form.readme,
                        (Form::GITIGNORE, _) => form.gitignore.edit(key),
                        (Form::LICENSE, _) => form.license.edit(key),
                        (Form::TEMPLATE, _) => form.template.edit(key),
                        (Form::CLONE, KeyCode::Char(' ')) => form.clone = !form.clone,
                        (Form::REGISTER, KeyCode::Char(' ')) => form.register = !form.register,
                        _ => {}
                    }
                    form.rejected = None;
                }
                _ => {}
            }
        }
        Dialog::Publish {
            repository,
            description,
            private,
            register,
            focus,
            rejected,
            source,
        } => match action {
            Some(Action::Cancel) => {
                selection.github = None;
                session.message = cancelled("Publish");
            }
            Some(Action::Accept) if *focus == 2 => *private = !*private,
            Some(Action::Accept) if *focus == 3 => *register = !*register,
            Some(Action::Accept) => {
                let text = repository.trim();
                match RepositoryRef::parse(text) {
                    Ok(reference) if !reference.is_wildcard() && !text.contains('*') => {
                        let visibility = if *private {
                            Visibility::Private
                        } else {
                            Visibility::Public
                        };
                        let description = Some(description.trim().to_owned())
                            .filter(|description| !description.is_empty());
                        let op = Op::Publish {
                            source: source.clone(),
                            visibility,
                            description,
                            register: *register,
                        };
                        *rejected = None;
                        let dialog = selection.github.take();
                        start(session, reference, op, dialog);
                    }
                    Ok(_) => *rejected = Some("one repository, no wildcards".to_owned()),
                    Err(error) => *rejected = Some(error.to_string()),
                }
            }
            None if forward => *focus = (*focus + 1) % 4,
            None if backward => *focus = (*focus + 3) % 4,
            None => {
                match *focus {
                    0 => repository.edit(key),
                    1 => description.edit(key),
                    2 if key.code == KeyCode::Char(' ') => *private = !*private,
                    3 if key.code == KeyCode::Char(' ') => *register = !*register,
                    _ => {}
                }
                *rejected = None;
            }
            _ => {}
        },
        Dialog::Rename {
            reference,
            text,
            rejected,
            ..
        } => match action {
            Some(Action::Cancel) => {
                selection.github = None;
                session.message = cancelled("Rename");
            }
            Some(Action::Accept) if !remote::valid_name(text) => {
                *rejected = Some("use letters, digits, -, _ and . without a leading -".to_owned());
            }
            Some(Action::Accept) => {
                let (reference, name) = (reference.clone(), text.as_str().to_owned());
                *rejected = None;
                let dialog = selection.github.take();
                start(session, reference, Op::Rename(name), dialog);
            }
            None => {
                text.edit(key);
                *rejected = None;
            }
            _ => {}
        },
        Dialog::Visibility {
            reference,
            target,
            confirm,
        } => match action {
            Some(Action::Up | Action::Down) => *confirm = action == Some(Action::Down),
            Some(Action::Accept) if *confirm => {
                let (reference, target) = (reference.clone(), *target);
                selection.github = None;
                start(session, reference, Op::Visibility(target), None);
            }
            Some(Action::Accept | Action::Cancel) => {
                let what = visibility_label(*target);
                selection.github = None;
                session.message = cancelled(what);
            }
            _ => {}
        },
    }
    keep_owners_reason(session, selection);
}

fn visibility_label(target: Visibility) -> &'static str {
    if target == Visibility::Public {
        "Make public"
    } else {
        "Make private"
    }
}

pub(super) fn text_line(text: &TextInput, focused: bool, placeholder: &str) -> Line<'static> {
    if focused {
        Line::from(text.spans(cursor())).style(focus())
    } else if text.is_empty() {
        Line::styled(placeholder.to_owned(), dim())
    } else {
        Line::raw(escape(text.as_str()))
    }
}

pub(super) fn rejected_line(rejected: &Option<String>) -> Option<Line<'static>> {
    rejected
        .as_ref()
        .map(|reason| Line::styled(format!("Rejected: {}", escape(reason)), tint(Color::Red)))
}

fn shown(path: &Path, home: &Path) -> String {
    home_relative(path, home)
}

/// Draws the open dialog inside `area`, which leaves the status line readable.
pub(super) fn draw(
    frame: &mut ratatui::Frame<'_>,
    dialog: &Dialog,
    session: &InventorySession,
    area: Rect,
) {
    let bindings = &session.bindings;
    let home = session.home.as_path();
    let hint = |mode, action, label| first_key_hint(bindings, mode, action, label);
    let (cap, title, lines, footer) = match dialog {
        Dialog::Repository(form) => return draw_form(frame, form, session, area),
        Dialog::Publish {
            repository,
            description,
            private,
            register,
            focus: focused,
            rejected,
            source,
        } => {
            let cap = WIDE_POPUP;
            let width = popup_body_width(area, cap);
            let toggle = |on: bool, label: &str, index: usize| {
                let line = choice_line(
                    &format!("[{}] {label}", if on { "x" } else { " " }),
                    "",
                    true,
                    false,
                    usize::from(width),
                );
                if *focused == index {
                    line.style(Style::default().add_modifier(Modifier::BOLD))
                } else {
                    line
                }
            };
            let destination = RepositoryRef::parse(repository.trim())
                .ok()
                .filter(|reference| !reference.is_wildcard())
                .and_then(|reference| {
                    warehouse::destination(&session.config, &reference, home).ok()
                });
            let canonical = |path: &Path| std::fs::canonicalize(path).unwrap_or(path.to_owned());
            let destination = match destination {
                Some(path) if canonical(source) == canonical(&path) => {
                    format!("stays at {}", shown(&path, home))
                }
                path => format!(
                    "{} → {}",
                    shown(source, home),
                    path.map_or("…".to_owned(), |path| shown(&path, home))
                ),
            };
            let (label, title, choice) = ("checkout", "Publish to GitHub", "Publish");
            let mut lines = vec![
                Line::styled("repository", dim()),
                text_line(repository, *focused == 0, "github.com/owner/name"),
                Line::styled("description", dim()),
                text_line(description, *focused == 1, "none"),
                toggle(*private, "Private", 2),
                toggle(*register, "Register", 3),
            ];
            lines.extend(rejected_line(rejected));
            lines.push(Line::default());
            lines.extend(exact_field_lines(
                label,
                &destination,
                Style::default(),
                width,
            ));
            lines.extend([
                Line::default(),
                choice_line(choice, "", true, false, usize::from(width)),
            ]);
            (
                cap,
                title.to_owned(),
                lines,
                format!(
                    "Tab focus · Space toggle · {} · {}",
                    hint(Mode::Input, Action::Accept, "choose"),
                    hint(Mode::Input, Action::Cancel, "back")
                ),
            )
        }
        Dialog::Rename {
            reference,
            checkout,
            registration,
            text,
            rejected,
        } => {
            let width = popup_body_width(area, WIDE_POPUP);
            let (owner, _) = reference
                .path
                .split_once('/')
                .unwrap_or((&reference.path, ""));
            let new_path = format!("{owner}/{}", if text.is_empty() { "…" } else { text });
            let destination = RepositoryRef::parse(&format!("{}/{new_path}", reference.host))
                .ok()
                .filter(|_| remote::valid_name(text))
                .and_then(|renamed| warehouse::destination(&session.config, &renamed, home).ok());
            let mut lines = vec![Line::styled("name", dim()), text_line(text, true, "")];
            lines.extend(rejected_line(rejected));
            lines.push(Line::default());
            lines.extend(exact_field_lines(
                "GitHub",
                &escape(format!("{} → {new_path}", reference.path)),
                Style::default(),
                width,
            ));
            match checkout {
                Some(source) => {
                    let target = destination
                        .as_deref()
                        .map_or("…".to_owned(), |path| shown(path, home));
                    lines.extend(exact_field_lines(
                        "checkout",
                        &format!("{} → {target}", shown(source, home)),
                        Style::default(),
                        width,
                    ));
                    lines.extend(exact_field_lines(
                        "origin",
                        &escape(format!("repointed to {}/{new_path}", reference.host)),
                        Style::default(),
                        width,
                    ));
                }
                None => lines.extend(field_lines(
                    "checkout",
                    "none · nothing moves",
                    Style::default(),
                    width,
                )),
            }
            lines.extend(field_lines(
                "config",
                &match registration {
                    model::RegistrationState::Explicit => format!(
                        "registration rewritten in {}",
                        shown(&session.config_path, home)
                    ),
                    model::RegistrationState::Wildcard { pattern } => {
                        format!("covered by {} · unchanged", escape(pattern))
                    }
                    _ => "not registered · unchanged".to_owned(),
                },
                Style::default(),
                width,
            ));
            lines.extend([
                Line::default(),
                choice_line("Rename", "", true, false, usize::from(width)),
            ]);
            (
                WIDE_POPUP,
                format!("Rename on {}", escape(&reference.host)),
                lines,
                format!(
                    "{} · {}",
                    hint(Mode::Input, Action::Accept, "choose"),
                    hint(Mode::Input, Action::Cancel, "back")
                ),
            )
        }
        Dialog::Visibility {
            reference,
            target,
            confirm,
        } => {
            let width = usize::from(popup_body_width(area, POPUP));
            let label = visibility_label(*target);
            (
                POPUP,
                format!("{label} / {}", escape(&reference.path)),
                vec![
                    Line::raw(escape(remote::visibility_question(reference, *target))),
                    Line::default(),
                    choice_line("Cancel", "", true, !confirm, width),
                    choice_line(label, "", true, *confirm, width),
                ],
                format!(
                    "{} focus · {} · {}",
                    super::rows_hint(bindings, Mode::Confirmation),
                    hint(Mode::Confirmation, Action::Accept, "choose"),
                    hint(Mode::Confirmation, Action::Cancel, "cancel")
                ),
            )
        }
    };
    super::draw_popup_in(
        frame,
        area,
        cap,
        &title,
        Paragraph::new(lines).wrap(Wrap { trim: false }),
        footer,
    );
}

/// Where the Create repository lines sit in the popup body, in rows from its top. Three groups
/// of lines, a blank row between them; a text field is a 3-row box, the rest one row. A wide
/// body puts each label in a column left of its control, a narrow one stacks the label above.
struct Grid {
    stacked: bool,
    margin_x: u16,
    margin_y: u16,
    width: u16,
    control_x: u16,
    control_width: u16,
    /// The first row of each line's control.
    tops: [u16; Form::LINES],
    /// The first row below the last line.
    end: u16,
}

impl Grid {
    const GROUPS: [&[usize]; 3] = [
        &[Form::OWNER, Form::NAME, Form::DESCRIPTION],
        &[
            Form::REMOTE,
            Form::VISIBILITY,
            Form::README,
            Form::GITIGNORE,
            Form::LICENSE,
            Form::TEMPLATE,
        ],
        &[Form::CLONE, Form::REGISTER],
    ];
    const LABELS: [&str; Form::LINES] = [
        "Owner",
        "Name",
        "Description",
        "Remote",
        "Visibility",
        "README",
        ".gitignore",
        "License",
        "Template",
        "Clone",
        "Register",
    ];
    const LABEL: u16 = 12;
    const GAP: u16 = 2;
    /// A body whose wide layout leaves a narrower control stacks its labels.
    const MIN_CONTROL: u16 = 40;

    fn new(body: u16) -> Self {
        let wide = body.saturating_sub(10);
        let stacked = wide.saturating_sub(Self::LABEL + Self::GAP) < Self::MIN_CONTROL;
        let (margin_x, margin_y) = if stacked { (3, 1) } else { (5, 2) };
        let width = body.saturating_sub(2 * margin_x);
        let control_x = if stacked { 0 } else { Self::LABEL + Self::GAP };
        let mut tops = [0; Form::LINES];
        // The popup frame already leaves one blank row under the title bar.
        let mut row = margin_y - 1;
        for (group, lines) in Self::GROUPS.iter().enumerate() {
            if group > 0 {
                row += 1;
            }
            for &index in lines.iter().filter(|&&index| !Form::hidden(index)) {
                row += u16::from(stacked);
                tops[index] = row;
                row += Self::height(index);
            }
        }
        Self {
            stacked,
            margin_x,
            margin_y,
            width,
            control_x,
            control_width: width.saturating_sub(control_x),
            tops,
            end: row,
        }
    }

    fn boxed(index: usize) -> bool {
        matches!(
            index,
            Form::OWNER
                | Form::NAME
                | Form::DESCRIPTION
                | Form::GITIGNORE
                | Form::LICENSE
                | Form::TEMPLATE
        )
    }

    fn height(index: usize) -> u16 {
        if Self::boxed(index) { 3 } else { 1 }
    }

    /// The row holding the label: above the control when stacked, else beside its text.
    fn label_row(&self, index: usize) -> u16 {
        match (self.stacked, Self::boxed(index)) {
            (true, _) => self.tops[index] - 1,
            (false, true) => self.tops[index] + 1,
            (false, false) => self.tops[index],
        }
    }

    /// The rows a line takes, label included.
    fn rows(&self, index: usize) -> (u16, u16) {
        let top = self.tops[index] - u16::from(self.stacked);
        (top, self.tops[index] + Self::height(index))
    }
}

/// Draws Create repository: `on GitHub` while Remote is ticked, else `local only` with the path
/// `git init` runs at. While Owner has focus, the owners it offers replace the lines below it.
/// A body taller than the popup scrolls to end with the focused line, or with the rejection
/// while the focused line stays in view.
fn draw_form(frame: &mut ratatui::Frame<'_>, form: &Form, session: &InventorySession, area: Rect) {
    let home = session.home.as_path();
    let grid = Grid::new(popup_body_width(area, CREATE_POPUP));
    let rejected = rejected_line(&form.rejected);
    let rejected_rows = rejected.as_ref().map_or(0, |line| {
        Paragraph::new(line.clone())
            .wrap(Wrap { trim: false })
            .line_count(grid.width) as u16
    });
    let after = grid.end + rejected_rows;
    let end = after + if form.remote { 0 } else { 2 };
    let hint = |action, label| first_key_hint(&session.bindings, Mode::Input, action, label);
    // A rejection shows in the picker's place until the next key.
    let picker = form.picker().filter(|_| form.rejected.is_none());
    let content = super::draw_popup_frame(
        frame,
        area,
        CREATE_POPUP,
        [
            "Create repository",
            if form.remote {
                "on GitHub"
            } else {
                "local only"
            },
        ],
        end + grid.margin_y,
        if picker.is_some() {
            format!("↑↓ choose · Tab take · {}", hint(Action::Cancel, "cancel"))
        } else {
            format!(
                "Tab next · Space tick · {} · {}",
                hint(Action::Accept, "create"),
                hint(Action::Cancel, "cancel")
            )
        },
    );
    let reach = if form.focus == Form::REGISTER {
        end
    } else if form.rejected.is_some() {
        after
    } else {
        grid.rows(form.focus).1
    };
    let scroll = reach
        .saturating_sub(content.height)
        .min(grid.rows(form.focus).0);
    let fits = |top: u16, bottom: u16| top >= scroll && bottom <= scroll + content.height;
    // A row that does not fit whole stays undrawn.
    let place = |x: u16, top: u16, width: u16, height: u16| {
        fits(top, top + height).then(|| {
            Rect::new(
                content.x + grid.margin_x + x,
                content.y + top - scroll,
                width.min(grid.width.saturating_sub(x)),
                height,
            )
        })
    };
    let (owner, name) = (form.owner.trim(), form.name.trim());
    let valid = remote::check_owner_and_name(owner, name).is_ok();
    let host = create_hosts(&session.config)
        .first()
        .copied()
        .unwrap_or("github.com");
    let destination = RepositoryRef::parse(&format!("{host}/{owner}/{name}"))
        .ok()
        .filter(|_| valid)
        .and_then(|reference| warehouse::destination(&session.config, &reference, home).ok())
        .map_or("…".to_owned(), |path| shown(&path, home));
    // Inside a box: its border and a space on each side. A tick's `[x] ` takes as much.
    let room = usize::from(grid.control_width.saturating_sub(4));
    // The picker takes the place of every line below Owner.
    let shown_lines = if picker.is_some() { 1 } else { Form::LINES };
    for index in (0..shown_lines).filter(|&index| !Form::hidden(index)) {
        let (top, bottom) = grid.rows(index);
        if !fits(top, bottom) {
            continue;
        }
        let focused = form.focus == index;
        let waits = form.waits(index);
        let label_style = if focused {
            focus().add_modifier(Modifier::BOLD)
        } else {
            dim()
        };
        if let Some(area) = place(0, grid.label_row(index), Grid::LABEL, 1) {
            frame.render_widget(Paragraph::new(Grid::LABELS[index]).style(label_style), area);
        }
        let Some(control) = place(
            grid.control_x,
            grid.tops[index],
            grid.control_width,
            Grid::height(index),
        ) else {
            continue;
        };
        if Grid::boxed(index) {
            let (text, placeholder) = match index {
                Form::OWNER => (&form.owner, "owner"),
                Form::NAME => (&form.name, "name"),
                Form::DESCRIPTION => (&form.description, "description"),
                Form::GITIGNORE => (&form.gitignore, ".gitignore"),
                Form::LICENSE => (&form.license, "license"),
                _ => (&form.template, "owner/repository"),
            };
            // A field stays on one line, so long text never shifts the lines below it.
            let line = match waits {
                Some(reason) => Line::styled(reason, dim()),
                None if focused => Line::from(text.spans_within(cursor(), room)).style(focus()),
                None if text.is_empty() => Line::styled(placeholder.to_owned(), dim()),
                None => Line::raw(super::abbreviate(&escape(text.as_str()), room, false)),
            };
            let border = match (focused, waits) {
                (true, _) => focus(),
                (false, Some(_)) => faint(),
                (false, None) => dim(),
            };
            frame.render_widget(Block::bordered().border_style(border), control);
            frame.render_widget(
                Paragraph::new(line),
                Rect::new(
                    control.x + 2,
                    control.y + 1,
                    control.width.saturating_sub(4),
                    1,
                ),
            );
            continue;
        }
        let refused = (index == Form::REMOTE)
            .then(|| create_refused(&session.config))
            .flatten();
        let on = match index {
            Form::REMOTE => form.remote,
            Form::README => form.readme,
            Form::CLONE => form.clone,
            _ => form.register,
        };
        let tick = |hint: &str, style: Style| {
            Line::from(vec![
                Span::raw(format!("[{}] ", if on { "x" } else { " " })),
                Span::styled(super::abbreviate(hint, room, false), style),
            ])
        };
        let line = if let Some(reason) = refused.as_deref().or(waits) {
            if index == Form::VISIBILITY {
                Line::raw(reason.to_owned())
            } else {
                tick(reason, dim())
            }
            .style(dim())
        } else {
            match index {
                Form::VISIBILITY => {
                    let choice = |on: bool| if on { "(•)" } else { "( )" };
                    Line::raw(format!(
                        "{} private   {} public",
                        choice(form.private),
                        choice(!form.private)
                    ))
                }
                // The address the repository gets, dim while Remote is off.
                Form::REMOTE => {
                    let part = |text: &str, placeholder: &str| {
                        if text.is_empty() {
                            placeholder.to_owned()
                        } else {
                            escape(text)
                        }
                    };
                    let address = format!(
                        "{}/{}/{}",
                        escape(host),
                        part(owner, "owner"),
                        part(name, "name")
                    );
                    tick(&address, if form.remote { Style::default() } else { dim() })
                }
                Form::CLONE => tick(&destination, dim()),
                _ => tick("", dim()),
            }
        };
        let selection = if focused {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default()
        };
        frame.render_widget(Paragraph::new(line).style(selection), control);
    }
    if let Some(picker) = &picker {
        let top = grid.tops[Form::OWNER] + Grid::height(Form::OWNER);
        let rows = usize::from(end.min(scroll + content.height).saturating_sub(top));
        let entries: Vec<Line<'static>> = match picker {
            Picker::Loading => vec![Line::styled("loading owners…", dim())],
            Picker::Owners(owners) if owners.is_empty() => vec![Line::styled("no match", dim())],
            Picker::Owners(owners) => {
                let pick = form.pick.min(owners.len() - 1);
                let first = (pick + 1).saturating_sub(rows);
                owners
                    .iter()
                    .enumerate()
                    .skip(first)
                    .take(rows)
                    .map(|(index, (login, label))| {
                        choice_line(
                            &escape(login),
                            label,
                            true,
                            index == pick,
                            usize::from(grid.control_width),
                        )
                    })
                    .collect()
            }
        };
        for (offset, line) in entries.into_iter().enumerate() {
            if let Some(area) = place(grid.control_x, top + offset as u16, grid.control_width, 1) {
                frame.render_widget(Paragraph::new(line), area);
            }
        }
        return;
    }
    if let (Some(line), Some(area)) = (rejected, place(0, grid.end, grid.width, rejected_rows)) {
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
    }
    if !form.remote {
        let path = if valid {
            shown(&session.root.join(owner).join(name), home)
        } else {
            "…".to_owned()
        };
        let footer = [
            Line::styled("─".repeat(usize::from(grid.width)), dim()),
            Line::styled(format!("git init at {path}"), dim()),
        ];
        for (offset, line) in footer.into_iter().enumerate() {
            if let Some(area) = place(0, after + offset as u16, grid.width, 1) {
                frame.render_widget(Paragraph::new(line), area);
            }
        }
    }
}

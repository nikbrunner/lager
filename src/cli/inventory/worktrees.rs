//! The Worktrees & branches popup of one repository: the Worktrees, Local and Remote tabs, a
//! new worktree through a name or a picked branch and its plan, the blockers of a removal, and
//! checking out, creating and deleting branches; removals and branch deletes are confirmed in
//! the Delete popup. Every worktree rule comes from the worktree service.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Instant;

use crossterm::event::KeyEvent;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use super::keys::{Action, Bindings, Mode};
use super::text::TextInput;
use super::{
    InventorySession, Selection, TerminalSession, View, WIDE_POPUP, abbreviate, bar, choice_line,
    clock, cursor, dim, discard_input, exact_field_lines, field_lines, first_key_hint, focus,
    handoff_line, home_relative, model, popup_body_width, popup_regions, popup_scroll_limit,
    rows_hint, tint, wait_for_enter, warn,
};
use crate::application::ports::{Desktop, WorktreeGit};
use crate::application::sessions;
use crate::application::worktrees::{
    self, AddPlan, AddRequest, Blocker, Branch, BranchChoice, BranchState, Placement,
    RemovalInspection, RemoveError, Repository, WorktreeRecord, short_id,
};
use crate::cli::worktree::{
    age, branch_label, created_line, distance, kept_label, seconds_now, upstream_clause,
};
use crate::domain::config::WorktreeTemplate;
use crate::infrastructure::config::load_worktrees;
use crate::infrastructure::desktop::NativeDesktop;
use crate::infrastructure::filesystem::Filesystem;
use crate::infrastructure::git::NativeGit;
use crate::infrastructure::rex::Rex;
use crate::infrastructure::session_record::SessionFile;
use crate::presentation::escape;

const GIT: NativeGit = NativeGit;
const FILES: Filesystem = Filesystem;

pub(super) struct Popup {
    /// The short name of the repository the popup was opened on.
    name: String,
    /// Git reports real paths, so `~` stands for the real HOME here.
    home: PathBuf,
    repository: Repository,
    /// The working tree of the row the popup was opened on, where branches are checked out
    /// and created.
    checkout: PathBuf,
    /// Git's list as of the last change, each working tree with its state label and the key
    /// of its session record.
    rows: Vec<(WorktreeRecord, String, PathBuf)>,
    faults: Vec<String>,
    /// The cursor among the shown worktrees.
    cursor: usize,
    stage: Stage,
    tab: Tab,
    filter: TextInput,
    /// Typed keys go to the filter.
    filtering: bool,
    /// The cursor among the shown branches of Local or Remote.
    branch_cursor: usize,
    /// The branches, read once a branch tab is first shown or fetched.
    branches: Option<BranchState>,
    /// The last fetch of this repository left a remote unfetched.
    fetch_failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Worktrees,
    Local,
    Remote,
}

const TABS: [(Tab, &str); 3] = [
    (Tab::Worktrees, "Worktrees"),
    (Tab::Local, "Local"),
    (Tab::Remote, "Remote"),
];

impl Popup {
    /// The indices of the worktrees the filter keeps, by path or branch.
    fn listed(&self) -> Vec<usize> {
        let filter = self.filter.to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, (record, ..))| {
                self.shown(&record.path).to_lowercase().contains(&filter)
                    || record
                        .branch
                        .as_deref()
                        .is_some_and(|branch| branch.to_lowercase().contains(&filter))
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn selected(&self) -> Option<&(WorktreeRecord, String, PathBuf)> {
        self.listed()
            .get(self.cursor)
            .map(|index| &self.rows[*index])
    }

    /// The branches of the Local or Remote tab the filter keeps.
    fn branch_rows(&self) -> Vec<&Branch> {
        let Some(Ok(listing)) = self.branches.as_ref().map(|branches| &branches.listing) else {
            return Vec::new();
        };
        let rows = match self.tab {
            Tab::Worktrees => return Vec::new(),
            Tab::Local => &listing.local,
            Tab::Remote => &listing.remote,
        };
        let filter = self.filter.to_lowercase();
        rows.iter()
            .filter(|branch| branch.name.to_lowercase().contains(&filter))
            .collect()
    }

    fn load_branches(&mut self) {
        if self.branches.is_none() {
            self.branches = Some(worktrees::branch_state(&GIT, &self.repository));
        }
    }

    /// Takes the branches read after a fetch. A part that could not be read keeps what the
    /// tabs showed and comes back as a problem. The cursor stays on the branch it was on.
    fn take(&mut self, branches: BranchState) -> Vec<String> {
        let selected = self
            .branch_rows()
            .get(self.branch_cursor)
            .map(|branch| branch.name.clone());
        let Some(current) = self.branches.as_mut() else {
            self.branches = Some(branches);
            return Vec::new();
        };
        let mut problems = Vec::new();
        match branches.listing {
            Ok(listing) => current.listing = Ok(listing),
            Err(reason) => problems.push(format!(
                "the branches were not read again: {}",
                escape(reason)
            )),
        }
        match branches.remotes {
            Ok(remotes) => current.remotes = Ok(remotes),
            Err(reason) => problems.push(format!(
                "the remotes were not read again: {}",
                escape(reason)
            )),
        }
        current.last_fetch = branches.last_fetch;
        let rows = self.branch_rows();
        self.branch_cursor = selected
            .and_then(|name| rows.iter().position(|branch| branch.name == name))
            .unwrap_or(self.branch_cursor.min(rows.len().saturating_sub(1)));
        problems
    }

    fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.branch_cursor = 0;
        if tab != Tab::Worktrees {
            self.load_branches();
        }
    }

    fn switch(&mut self, action: Action) {
        let index = TABS
            .iter()
            .position(|(tab, _)| *tab == self.tab)
            .unwrap_or(0);
        let next = if action == Action::NextTab {
            (index + 1) % TABS.len()
        } else {
            (index + TABS.len() - 1) % TABS.len()
        };
        self.show(TABS[next].0);
    }

    /// The local branch a pick checks out, and the worktree that has it.
    fn checked_out<'a>(&'a self, branch: &'a Branch) -> Option<(&'a str, &'a Path)> {
        let listing = self.branches.as_ref()?.listing.as_ref().ok()?;
        let path = listing.checked_out(branch)?;
        let name = branch
            .local
            .as_ref()
            .map_or(branch.name.as_str(), |local| local.name.as_str());
        Some((name, path))
    }
}

/// A fetch of every remote of one repository on its own thread. It outlives the popup, so a
/// reopened popup sees it.
pub(super) struct Fetch {
    repository: Repository,
    /// The short name of the row the popup was opened on.
    name: String,
    remotes: Vec<String>,
    started: Instant,
    /// The remotes that failed with Git's reasons, and the branches read after the fetch.
    handle: JoinHandle<(Failures, BranchState)>,
}

type Failures = Result<Vec<(String, String)>, String>;

/// A branch picked on Local or Remote.
#[derive(Clone)]
struct Picked {
    branch: String,
    /// Picked on Remote, so it names a remote-tracking branch.
    remote: bool,
}

enum Stage {
    List,
    /// The name of a worktree on a new branch.
    Name {
        text: TextInput,
        rejected: Option<String>,
    },
    /// The name of a new branch.
    Branch {
        text: TextInput,
        rejected: Option<String>,
    },
    /// The name of a worktree on a picked branch.
    Rename {
        picked: Picked,
        text: TextInput,
        rejected: Option<String>,
    },
    Plan {
        plan: AddPlan,
        /// The branch picked on Local or Remote; `None` for a new branch.
        picked: Option<Picked>,
        /// The focused choice, an index into `plan_choices`.
        choice: usize,
        /// Whether the session opens after the add; `None` when sessions are off.
        open: Option<bool>,
    },
    Blocked {
        path: PathBuf,
        blockers: Vec<Blocker>,
        scroll: u16,
        /// The label of the worktree's live session.
        session: Option<String>,
    },
}

/// A confirmed native Git operation; it runs with the terminal handed to Git. Each carries
/// the session choice of its sheet: open after an add, or the live session's label and
/// whether it closes after a removal.
pub(super) enum Native {
    Add(AddPlan, bool),
    Remove(RemovalInspection, Option<(String, bool)>),
}

/// The last component of a worktree path, as the popup names the worktree.
fn dir_name(path: &Path) -> String {
    escape(
        path.file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy(),
    )
}

fn reason(label: &str, reason: &Option<String>) -> String {
    match reason {
        Some(reason) if !reason.is_empty() => format!("{label}: {}", escape(reason)),
        _ => label.to_owned(),
    }
}

impl Popup {
    pub(super) fn view(&self) -> View {
        match self.stage {
            Stage::List if self.filtering => View::WorktreeInput,
            Stage::List => View::Worktrees,
            Stage::Name { .. } | Stage::Branch { .. } | Stage::Rename { .. } => View::WorktreeInput,
            Stage::Plan { .. } => View::WorktreePlan,
            Stage::Blocked { .. } => View::WorktreeBlocked,
        }
    }

    /// Reads Git's list and every working tree's local changes once, and the branches once
    /// they were read; frames draw this snapshot.
    fn reload(&mut self) {
        if self.branches.is_some() {
            self.branches = Some(worktrees::branch_state(&GIT, &self.repository));
        }
        let listing = worktrees::list(&GIT, &FILES, &self.repository);
        self.faults = listing
            .errors
            .iter()
            .map(|fault| match &fault.path {
                Some(path) => format!(
                    "{}: {}",
                    home_relative(path, &self.home),
                    escape(&fault.error)
                ),
                None => escape(&fault.error),
            })
            .collect();
        self.rows = listing
            .worktrees
            .into_iter()
            .map(|record| {
                let mut states = Vec::new();
                if record.is_primary {
                    states.push("primary".to_owned());
                }
                if record.locked {
                    states.push(reason("locked", &record.lock_reason));
                }
                if record.prunable {
                    states.push(reason("prunable", &record.prune_reason));
                }
                match worktrees::local_changes(&GIT, &record) {
                    Some(Ok(losses)) if losses.modified + losses.untracked == 0 => {
                        if !record.locked {
                            states.push("clean".to_owned());
                        }
                    }
                    Some(Ok(losses)) => states.push(
                        [
                            (losses.modified, "modified"),
                            (losses.untracked, "untracked"),
                        ]
                        .into_iter()
                        .filter(|(count, _)| *count > 0)
                        .map(|(count, noun)| format!("{count} {noun}"))
                        .collect::<Vec<_>>()
                        .join(", "),
                    ),
                    Some(Err(_)) => states.push("changes unknown".to_owned()),
                    None => {}
                }
                // Named Git state is a loss too, so such a row is never called clean.
                match worktrees::named_state_of(&GIT, &FILES, &record) {
                    Some(Ok(named)) if !named.is_empty() => {
                        states.retain(|state| state != "clean");
                        states.push(format!(
                            "{} Git state{}",
                            named.len(),
                            if named.len() == 1 { "" } else { "s" }
                        ));
                    }
                    Some(Err(_)) => {
                        states.retain(|state| state != "clean");
                        states.push("Git state unknown".to_owned());
                    }
                    _ => {}
                }
                let state = states.join(" · ");
                let key = crate::cli::session::key(&record.path);
                (record, state, key)
            })
            .collect();
        self.cursor = self.cursor.min(self.listed().len().saturating_sub(1));
        self.branch_cursor = self
            .branch_cursor
            .min(self.branch_rows().len().saturating_sub(1));
    }

    fn shown(&self, path: &Path) -> String {
        home_relative(path, &self.home)
    }

    /// A checkout path relative to the folder that holds the primary checkout.
    fn beside(&self, path: &Path) -> String {
        match self
            .repository
            .primary
            .parent()
            .and_then(|parent| path.strip_prefix(parent).ok())
        {
            Some(relative) => escape(relative.to_string_lossy()),
            None => self.shown(path),
        }
    }
}

/// The session label of the working tree at `path`, a linked worktree unless it is the
/// primary checkout Git lists.
fn session_label(popup: &Popup, path: &Path) -> String {
    let primary = popup
        .rows
        .iter()
        .find(|(record, ..)| record.is_primary)
        .map_or(popup.repository.primary.as_path(), |(record, ..)| {
            record.path.as_path()
        });
    crate::cli::session::label(primary, path)
}

/// Opens the popup of the row's repository on `tab`, or reports why the row has none. A
/// worktree row opens the popup of its repository with the cursor on that worktree.
pub(super) fn open(
    session: &mut InventorySession,
    selection: &mut Selection,
    row: Option<&model::InventoryRow>,
    name: String,
    tab: Tab,
) {
    let Some(row) = row else {
        return;
    };
    let opened = if session.running() {
        Err("a batch is running".to_owned())
    } else if session.github.running() {
        Err("a GitHub action is running".to_owned())
    } else {
        model::working_tree(row)
            .map_err(str::to_owned)
            .and_then(|path| {
                worktrees::resolve_repository(&GIT, &FILES, path, true)
                    .map(|repository| (repository, path))
            })
    };
    match opened {
        Ok((repository, path)) => {
            let checkout = std::fs::canonicalize(path).unwrap_or(path.to_owned());
            let mut popup = Popup {
                name,
                home: std::fs::canonicalize(&session.home).unwrap_or(session.home.clone()),
                repository,
                checkout: checkout.clone(),
                rows: Vec::new(),
                faults: Vec::new(),
                cursor: 0,
                stage: Stage::List,
                tab: Tab::Worktrees,
                filter: TextInput::default(),
                filtering: false,
                branch_cursor: 0,
                branches: None,
                fetch_failed: false,
            };
            popup.reload();
            // Rows sort by path; the cursor starts on the row's worktree, or on the primary
            // wherever it sorts.
            let worktree = row.worktree_of().map(|_| checkout);
            popup.cursor = popup
                .rows
                .iter()
                .position(|(record, ..)| match &worktree {
                    Some(path) => record.path == *path,
                    None => record.is_primary,
                })
                .unwrap_or(0);
            popup.show(tab);
            selection.worktrees = Some(popup);
            // A session made outside this inventory gets its mark and its close line.
            session.list_sessions();
        }
        Err(reason) => {
            session.message = Some(format!("Worktrees unavailable: {}", escape(reason)));
        }
    }
}

/// Where the configuration places new worktrees, read when a plan is asked for.
fn worktree_template(config_path: &Path) -> Result<Option<WorktreeTemplate>, String> {
    if std::fs::symlink_metadata(config_path).is_err() {
        return Ok(None);
    }
    let (_, template, _) = load_worktrees(config_path).map_err(|error| error.to_string())?;
    Ok(template)
}

fn plan(
    popup: &Popup,
    session: &InventorySession,
    request: &AddRequest<'_>,
) -> Result<AddPlan, String> {
    let template = worktree_template(&session.config_path)?;
    worktrees::plan_add(
        &GIT,
        &FILES,
        &popup.repository,
        request,
        &Placement {
            home: &popup.home,
            root: Some(&session.root),
            template: template.as_ref(),
        },
    )
    .map_err(|error| match error {
        worktrees::AddError::Usage(message) | worktrees::AddError::Refused(message) => message,
        worktrees::AddError::BranchExists(branch) => {
            format!("branch {branch} exists; pick it on Local")
        }
    })
}

/// The plan of a new name: always a new branch named after the worktree.
fn plan_new(popup: &Popup, session: &InventorySession, name: &str) -> Result<AddPlan, String> {
    plan(
        popup,
        session,
        &AddRequest {
            name: Some(name),
            branch: BranchChoice::Named,
            start: None,
            path: None,
        },
    )
}

/// The plan of a picked branch, named `name` or after the branch.
fn plan_picked(
    popup: &Popup,
    session: &InventorySession,
    picked: &Picked,
    name: Option<&str>,
) -> Result<AddPlan, String> {
    plan(
        popup,
        session,
        &AddRequest {
            name,
            branch: if picked.remote {
                BranchChoice::Remote(&picked.branch)
            } else {
                BranchChoice::Existing(&picked.branch)
            },
            start: None,
            path: None,
        },
    )
}

/// `fresh` marks the plan as drawn for the first time, so keys typed before it never answer it.
fn plan_stage(
    session: &InventorySession,
    fresh: &mut bool,
    plan: AddPlan,
    picked: Option<Picked>,
) -> Stage {
    *fresh = true;
    Stage::Plan {
        plan,
        picked,
        choice: 0,
        open: (session.session_layout.is_some() && !matches!(session.hosted, Some(Err(_))))
            .then_some(true),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlanChoice {
    Create,
    Rename,
    Back,
}

fn plan_choices(picked: bool) -> &'static [PlanChoice] {
    if picked {
        &[PlanChoice::Create, PlanChoice::Rename, PlanChoice::Back]
    } else {
        &[PlanChoice::Create, PlanChoice::Back]
    }
}

/// Starts a fetch of every remote, or says why none starts.
fn start_fetch(session: &mut InventorySession, popup: &mut Popup, running: &mut Option<Fetch>) {
    if running.is_some() {
        session.message = Some("! a fetch is already running".to_owned());
        return;
    }
    popup.load_branches();
    let Some(branches) = &popup.branches else {
        return;
    };
    let remotes = match &branches.remotes {
        Err(reason) => {
            session.message = Some(format!("! the remotes are unknown · {}", escape(reason)));
            return;
        }
        Ok(remotes) if remotes.is_empty() => {
            session.message = Some(format!("! {} has no remote to fetch", escape(&popup.name)));
            return;
        }
        Ok(remotes) => remotes.clone(),
    };
    let repository = popup.repository.clone();
    let fetched = repository.clone();
    *running = Some(Fetch {
        repository,
        name: popup.name.clone(),
        remotes,
        started: Instant::now(),
        handle: std::thread::spawn(move || {
            let failures = worktrees::fetch_remotes(&GIT, &fetched, true);
            (failures, worktrees::branch_state(&GIT, &fetched))
        }),
    });
}

/// The status line of a running fetch.
pub(super) fn status(selection: &Selection) -> Option<String> {
    let fetch = selection.worktree_fetch.as_ref()?;
    Some(format!(
        "Fetching {}: {}… {} s",
        escape(&fetch.name),
        escape(fetch.remotes.join(", ")),
        fetch.started.elapsed().as_secs()
    ))
}

/// Reports a finished fetch, and hands the branches it read to a popup open on the same
/// repository; the tabs stay as they were.
pub(super) fn poll(session: &mut InventorySession, selection: &mut Selection) {
    if !selection
        .worktree_fetch
        .as_ref()
        .is_some_and(|fetch| fetch.handle.is_finished())
    {
        return;
    }
    let fetch = selection.worktree_fetch.take().expect("a finished fetch");
    let (result, branches) = match fetch.handle.join() {
        Ok(joined) => (joined.0, Some(joined.1)),
        Err(_) => (Err("the fetch panicked".to_owned()), None),
    };
    let mut problems = match &result {
        Ok(failures) => failures
            .iter()
            .map(|(remote, reason)| format!("fetch {} failed: {}", escape(remote), escape(reason)))
            .collect::<Vec<_>>(),
        Err(reason) => vec![format!("fetch failed: {}", escape(reason))],
    };
    if let Some(popup) = selection
        .worktrees
        .as_mut()
        .filter(|popup| popup.repository == fetch.repository)
    {
        popup.fetch_failed = !problems.is_empty();
        if let Some(branches) = branches {
            problems.extend(popup.take(branches));
        }
    }
    session.message = Some(if problems.is_empty() {
        format!("Fetched {}", escape(fetch.remotes.join(", ")))
    } else {
        format!("! {}", problems.join(" · "))
    });
}

/// Opens the session of the working tree at `path`, or says why it does not open.
fn open_session(session: &mut InventorySession, popup: &Popup, path: &Path) {
    let refused = match &session.hosted {
        _ if session.session_layout.is_none() => {
            Some("no [session] section in the configuration".to_owned())
        }
        Some(Err(reason)) => Some(reason.clone()),
        _ if session.opening.is_some() => Some("a session is opening".to_owned()),
        _ if !path.is_dir() => Some("no checkout at the destination".to_owned()),
        _ => None,
    };
    match refused {
        Some(reason) => session.message = Some(format!("Open session unavailable: {reason}")),
        None => {
            let label = session_label(popup, path);
            let checkout = (crate::cli::session::key(path), label.clone());
            session.open_checkout(label, None, move || Ok(checkout));
        }
    }
}

/// The changes in the popup's checkout as the status line names them; `None` when it has none.
/// Ignored files are no changes.
fn changes(popup: &Popup) -> Result<Option<String>, String> {
    let here = dir_name(&popup.checkout);
    let record = popup
        .rows
        .iter()
        .map(|(record, ..)| record)
        .find(|record| record.path == popup.checkout)
        .ok_or_else(|| format!("{here} is not in Git's worktree list"))?;
    let losses = match worktrees::local_changes(&GIT, record) {
        Some(Ok(losses)) => losses,
        Some(Err(reason)) => {
            return Err(format!(
                "the changes of {here} are unknown · {}",
                escape(reason)
            ));
        }
        None => return Ok(None),
    };
    let counts = [
        (losses.modified, "modified"),
        (losses.untracked, "untracked"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, kind)| format!("{count} {kind} file{}", if count == 1 { "" } else { "s" }))
    .collect::<Vec<_>>();
    Ok((!counts.is_empty()).then(|| format!("{here} has {}", counts.join(", "))))
}

/// Checks the selected branch out in the popup's checkout, or says why not. A remote-tracking
/// branch checks out its local branch, or a new local branch that tracks it.
fn check_out(session: &mut InventorySession, popup: &mut Popup) {
    let rows = popup.branch_rows();
    let Some(branch) = rows.get(popup.branch_cursor) else {
        return;
    };
    let here = dir_name(&popup.checkout);
    let refused = match popup.checked_out(branch) {
        Some((name, path)) if path == popup.checkout => {
            Some(format!("{} is already checked out in {here}", escape(name)))
        }
        elsewhere => match changes(popup) {
            Err(reason) => Some(reason),
            Ok(Some(changes)) => Some(format!("{changes} · commit or stash first")),
            Ok(None) => elsewhere.map(|(name, path)| {
                format!("{} is checked out in {}", escape(name), popup.beside(path))
            }),
        },
    };
    if let Some(reason) = refused {
        session.message = Some(format!("! Check out: {reason}"));
        return;
    }
    let (result, done) = match (&branch.remote, &branch.local) {
        (Some(remote), None) => {
            let local = branch
                .name
                .strip_prefix(&format!("{remote}/"))
                .unwrap_or(&branch.name);
            (
                GIT.switch_tracking(&popup.checkout, &branch.name),
                format!(
                    "Checked out {} in {here}, tracking {}",
                    escape(local),
                    escape(&branch.name)
                ),
            )
        }
        (_, local) => {
            let local = local.as_ref().map_or(&branch.name, |local| &local.name);
            (
                GIT.switch(&popup.checkout, local),
                format!("Checked out {} in {here}", escape(local)),
            )
        }
    };
    session.message = Some(match result {
        Ok(()) => done,
        Err(reason) => format!("! Check out failed: {}", escape(reason)),
    });
    popup.reload();
    super::refresh(session);
}

/// A branch the Delete popup confirms: a local branch, or a branch at a remote.
pub(super) struct BranchTarget {
    /// The working tree Git runs in.
    checkout: PathBuf,
    /// The local branch, or the branch's name at the remote.
    pub(super) name: String,
    pub(super) remote: Option<String>,
    /// The commit the branch points at as the popup counted it. A local branch must still
    /// point there, and the remote must still have a remote branch there.
    commit: String,
    /// How many commits only this branch holds.
    pub(super) count: usize,
    /// The newest of those commits, at most `SHOWN_COMMITS`, each as its short id and subject.
    pub(super) commits: Vec<String>,
}

/// The most unmerged commits the Delete popup lists; the count covers them all.
const SHOWN_COMMITS: usize = 200;

impl BranchTarget {
    /// The branch as the tabs list it, such as `feat/x` or `origin/feat/x`.
    pub(super) fn shown(&self) -> String {
        match &self.remote {
            Some(remote) => escape(format!("{remote}/{}", self.name)),
            None => escape(&self.name),
        }
    }
}

/// The selected branch as the Delete popup confirms it, or why it cannot be deleted.
fn branch_target(popup: &Popup) -> Option<Result<BranchTarget, String>> {
    let rows = popup.branch_rows();
    let branch = rows.get(popup.branch_cursor)?;
    if let Some(path) = &branch.checked_out {
        return Some(Err(format!(
            "! Delete: {} is checked out in {}",
            escape(&branch.name),
            popup.beside(path)
        )));
    }
    let name = match &branch.remote {
        Some(remote) => branch
            .name
            .strip_prefix(&format!("{remote}/"))
            .unwrap_or(&branch.name),
        None => &branch.name,
    };
    let counted = match &branch.remote {
        Some(remote) => GIT
            .remote_only_commits(&popup.checkout, remote, name, &branch.commit)
            .map(|commits| (branch.commit.clone(), commits)),
        None => local_tip(&popup.checkout, name).and_then(|commit| {
            GIT.unmerged_commits(&popup.checkout, name)
                .map(|commits| (commit, commits))
        }),
    };
    Some(
        counted
            .map(|(commit, mut commits)| {
                let count = commits.len();
                commits.truncate(SHOWN_COMMITS);
                BranchTarget {
                    checkout: popup.checkout.clone(),
                    name: name.to_owned(),
                    remote: branch.remote.clone(),
                    commit,
                    count,
                    commits,
                }
            })
            .map_err(|reason| format!("Delete unavailable: {}", escape(reason))),
    )
}

/// The commit the local branch `name` points at now.
fn local_tip(checkout: &Path, name: &str) -> Result<String, String> {
    GIT.commit(checkout, &format!("refs/heads/{name}"))
        .ok_or_else(|| format!("{name} has no commit"))
}

/// Deletes the confirmed branch and reads the tabs again. A local branch goes with `-D`, since
/// its losses were counted and accepted; it stays when it moved or gained commits since.
pub(super) fn delete_branch(
    session: &mut InventorySession,
    selection: &mut Selection,
    target: BranchTarget,
) {
    let result = match &target.remote {
        Some(remote) => {
            GIT.delete_remote_branch(&target.checkout, remote, &target.name, &target.commit)
        }
        None => match local_tip(&target.checkout, &target.name).and_then(|tip| {
            GIT.unmerged_commits(&target.checkout, &target.name)
                .map(|now| (tip, now))
        }) {
            Ok((tip, now)) if tip != target.commit || now.len() > target.count => {
                session.message = Some(format!(
                    "! Delete: {} changed since the popup opened · nothing deleted",
                    target.shown()
                ));
                return;
            }
            Ok(_) => GIT.delete_branch(&target.checkout, &target.name, true),
            Err(reason) => Err(reason),
        },
    };
    session.message = Some(match result {
        Ok(()) if target.remote.is_some() => {
            format!("Deleted remote branch {}", target.shown())
        }
        Ok(()) => format!("Deleted branch {}", target.shown()),
        Err(reason) => format!("! Delete failed: {}", escape(reason)),
    });
    if let Some(popup) = selection.worktrees.as_mut() {
        popup.reload();
    }
}

/// Applies one key to the tabs. Returns the native operation it released.
fn list_key(
    session: &mut InventorySession,
    selection: &mut Selection,
    action: Option<Action>,
    key: KeyEvent,
) -> Option<Native> {
    let popup = selection.worktrees.as_mut()?;
    if popup.filtering {
        match action {
            Some(Action::Accept) => popup.filtering = false,
            Some(Action::Cancel) => {
                popup.filtering = false;
                popup.filter.clear();
                popup.cursor = 0;
                popup.branch_cursor = 0;
            }
            None => {
                popup.filter.edit(key);
                popup.cursor = 0;
                popup.branch_cursor = 0;
            }
            _ => {}
        }
        return None;
    }
    let branches = popup.tab != Tab::Worktrees;
    let (cursor, last) = if branches {
        (popup.branch_cursor, popup.branch_rows().len())
    } else {
        (popup.cursor, popup.listed().len())
    };
    let last = last.saturating_sub(1);
    let moved = match action? {
        Action::Up => Some(cursor.saturating_sub(1)),
        Action::Down => Some((cursor + 1).min(last)),
        Action::PageUp => Some(cursor.saturating_sub(10)),
        Action::PageDown => Some((cursor + 10).min(last)),
        _ => None,
    };
    match (moved, branches) {
        (Some(moved), true) => popup.branch_cursor = moved,
        (Some(moved), false) => popup.cursor = moved,
        _ => {}
    }
    match action? {
        tab @ (Action::PreviousTab | Action::NextTab) => popup.switch(tab),
        Action::Filter => popup.filtering = true,
        Action::Fetch => start_fetch(session, popup, &mut selection.worktree_fetch),
        Action::Cancel => selection.worktrees = None,
        Action::Accept if branches => {
            let rows = popup.branch_rows();
            let branch = rows.get(popup.branch_cursor)?;
            match popup.checked_out(branch) {
                Some((_, path)) => {
                    let path = path.to_owned();
                    open_session(session, popup, &path);
                }
                None => {
                    let create = first_key_hint(
                        &session.bindings,
                        Mode::Worktrees,
                        Action::Worktrees,
                        "creates one",
                    );
                    session.message = Some(format!(
                        "Open session unavailable: {} has no worktree{}",
                        escape(&branch.name),
                        if create.is_empty() {
                            String::new()
                        } else {
                            format!(" · {create}")
                        }
                    ));
                }
            }
        }
        Action::Accept => {
            if let Some((record, ..)) = popup.selected() {
                let path = record.path.clone();
                open_session(session, popup, &path);
            }
        }
        Action::Copy if branches => {
            if let Some(branch) = popup.branch_rows().get(popup.branch_cursor) {
                session.message = Some(match NativeDesktop.copy(OsStr::new(&branch.name)) {
                    Ok(()) => format!("Copied branch {}", escape(&branch.name)),
                    Err(reason) => format!("Copy unavailable: {}", escape(reason)),
                });
            }
        }
        Action::Copy => {
            if let Some((record, ..)) = popup.selected() {
                session.message = Some(match NativeDesktop.copy(record.path.as_os_str()) {
                    Ok(()) => format!("Copied path of {}", dir_name(&record.path)),
                    Err(reason) => format!("Copy unavailable: {}", escape(reason)),
                });
            }
        }
        Action::Add if !branches => {
            popup.stage = Stage::Name {
                text: TextInput::default(),
                rejected: None,
            };
        }
        Action::Delete if !branches => {
            let (record, ..) = popup.selected()?;
            if record.is_primary {
                session.message = Some(
                    "Delete unavailable: the primary checkout is removed from the table, not here"
                        .to_owned(),
                );
                return None;
            }
            // Every guard runs here; nothing is deleted before the Delete popup is answered.
            let inspection = worktrees::inspect_removal(
                &GIT,
                &FILES,
                &record.path,
                Some(&popup.repository.primary),
                Some("in the worktree: git"),
            );
            if inspection.blockers.is_empty() {
                let title = dir_name(&record.path);
                super::delete::open_worktree(session, selection, title, inspection);
            } else {
                popup.stage = Stage::Blocked {
                    session: session
                        .hosted
                        .as_ref()
                        .and_then(|hosted| hosted.as_ref().ok())
                        .and_then(|hosted| hosted.get(&inspection.path))
                        .cloned(),
                    path: inspection.path,
                    blockers: inspection.blockers,
                    scroll: 0,
                };
            }
        }
        Action::Checkout if branches => check_out(session, popup),
        Action::Add if popup.tab == Tab::Local => {
            popup.stage = Stage::Branch {
                text: TextInput::default(),
                rejected: None,
            };
        }
        Action::Add if branches => {
            session.message =
                Some("Create branch unavailable: branches are created on Local".to_owned());
        }
        Action::Delete if branches => match branch_target(popup)? {
            Ok(target) => {
                let title = popup.name.clone();
                super::delete::open_branch(session, selection, title, target);
            }
            Err(reason) => session.message = Some(reason),
        },
        Action::Worktrees if branches => {
            let rows = popup.branch_rows();
            let row = rows.get(popup.branch_cursor)?;
            if let Some((branch, path)) = popup.checked_out(row) {
                session.message = Some(format!(
                    "! {} is checked out in {}",
                    escape(branch),
                    popup.beside(path)
                ));
                return None;
            }
            let picked = Picked {
                branch: row.name.clone(),
                remote: popup.tab == Tab::Remote,
            };
            let stage = match plan_picked(popup, session, &picked, None) {
                Ok(plan) => plan_stage(session, &mut selection.preview_fresh, plan, Some(picked)),
                // A name the branch gives that cannot be used leads to the name field.
                Err(reason) => Stage::Rename {
                    text: worktrees::name_of_branch(&picked.branch).to_owned().into(),
                    picked,
                    rejected: Some(reason),
                },
            };
            popup.stage = stage;
        }
        Action::Worktrees => {
            session.message = Some(
                "Worktree from branch unavailable: pick a branch on Local or Remote".to_owned(),
            );
        }
        _ => {}
    }
    None
}

/// Applies one key to the open popup. Returns the native operation a confirmation released.
pub(super) fn key(
    session: &mut InventorySession,
    selection: &mut Selection,
    action: Option<Action>,
    key: KeyEvent,
    area: Rect,
) -> Option<Native> {
    let popup = selection.worktrees.as_mut()?;
    let cancelled = |what: &str| Some(format!("{what} cancelled · nothing changed"));
    // A choice that changes something acts only while what it confirms is on screen.
    let readable = sheet(popup, &session.bindings, area).is_none_or(|sheet| sheet.regions(area).3);
    let scroll_limit = match &popup.stage {
        Stage::Blocked {
            path,
            blockers,
            session,
            ..
        } => popup_scroll_limit(
            area,
            WIDE_POPUP,
            &blocked_body(
                popup,
                path,
                session.as_deref(),
                blockers,
                popup_body_width(area, WIDE_POPUP),
            ),
        ),
        _ => 0,
    };
    let stage = std::mem::replace(&mut popup.stage, Stage::List);
    popup.stage = match (stage, action) {
        (Stage::List, action) => return list_key(session, selection, action, key),
        (Stage::Name { text, .. }, Some(Action::Accept)) => match plan_new(popup, session, &text) {
            Ok(plan) => plan_stage(session, &mut selection.preview_fresh, plan, None),
            Err(reason) => Stage::Name {
                text,
                rejected: Some(reason),
            },
        },
        (Stage::Name { .. }, Some(Action::Cancel)) => {
            session.message = cancelled("Add worktree");
            Stage::List
        }
        (Stage::Name { mut text, .. }, None) => {
            text.edit(key);
            Stage::Name {
                text,
                rejected: None,
            }
        }
        (Stage::Branch { text, .. }, Some(Action::Accept)) => {
            match GIT.create_branch(&popup.checkout, &text) {
                Ok(()) => {
                    session.message = Some(format!("Created branch {}", escape(&*text)));
                    popup.reload();
                    Stage::List
                }
                Err(reason) => Stage::Branch {
                    text,
                    rejected: Some(reason),
                },
            }
        }
        (Stage::Branch { .. }, Some(Action::Cancel)) => {
            session.message = cancelled("Create branch");
            Stage::List
        }
        (Stage::Branch { mut text, .. }, None) => {
            text.edit(key);
            Stage::Branch {
                text,
                rejected: None,
            }
        }
        (Stage::Rename { picked, text, .. }, Some(Action::Accept)) => {
            match plan_picked(popup, session, &picked, Some(&text)) {
                Ok(plan) => plan_stage(session, &mut selection.preview_fresh, plan, Some(picked)),
                Err(reason) => Stage::Rename {
                    picked,
                    text,
                    rejected: Some(reason),
                },
            }
        }
        (Stage::Rename { .. }, Some(Action::Cancel)) => Stage::List,
        (
            Stage::Rename {
                picked, mut text, ..
            },
            None,
        ) => {
            text.edit(key);
            Stage::Rename {
                picked,
                text,
                rejected: None,
            }
        }
        (
            Stage::Plan {
                plan,
                picked,
                choice,
                open,
            },
            Some(action @ (Action::Up | Action::Down)),
        ) => {
            let last = plan_choices(picked.is_some()).len() - 1;
            Stage::Plan {
                plan,
                choice: if action == Action::Up {
                    choice.saturating_sub(1)
                } else {
                    (choice + 1).min(last)
                },
                picked,
                open,
            }
        }
        (
            Stage::Plan {
                plan,
                picked,
                choice,
                open: Some(open),
            },
            Some(Action::Session),
        ) => Stage::Plan {
            plan,
            picked,
            choice,
            open: Some(!open),
        },
        (
            Stage::Plan {
                plan,
                picked,
                choice,
                open,
            },
            Some(Action::Accept),
        ) => match (plan_choices(picked.is_some())[choice], picked) {
            (PlanChoice::Create, picked) if !readable => {
                session.message =
                    Some("Add unavailable: enlarge the terminal to show the whole plan".to_owned());
                Stage::Plan {
                    plan,
                    picked,
                    choice,
                    open,
                }
            }
            (PlanChoice::Create, picked) => {
                popup.stage = Stage::Plan {
                    plan: plan.clone(),
                    picked,
                    choice,
                    open,
                };
                return Some(Native::Add(plan, open == Some(true)));
            }
            (PlanChoice::Rename, Some(picked)) => Stage::Rename {
                picked,
                text: plan.name.into(),
                rejected: None,
            },
            (PlanChoice::Rename | PlanChoice::Back, None) => Stage::Name {
                text: plan.name.into(),
                rejected: None,
            },
            (PlanChoice::Back, Some(_)) => Stage::List,
        },
        (
            Stage::Plan {
                plan, picked: None, ..
            },
            Some(Action::Cancel),
        ) => Stage::Name {
            text: plan.name.into(),
            rejected: None,
        },
        (Stage::Plan { .. }, Some(Action::Cancel)) => Stage::List,
        (Stage::Blocked { .. }, Some(Action::Accept | Action::Cancel)) => Stage::List,
        (
            Stage::Blocked {
                path,
                blockers,
                scroll,
                session,
            },
            Some(action @ (Action::Up | Action::Down | Action::PageUp | Action::PageDown)),
        ) => Stage::Blocked {
            path,
            blockers,
            session,
            scroll: match action {
                Action::Up => scroll.saturating_sub(1),
                Action::Down => scroll.saturating_add(1),
                Action::PageUp => scroll.saturating_sub(10),
                _ => scroll.saturating_add(10),
            }
            .min(scroll_limit),
        },
        (stage, _) => stage,
    };
    None
}

/// Runs a confirmed operation with the terminal handed to Git, then returns to the list. A
/// removal from the Delete popup runs without the Worktrees popup. Returns the exit code when
/// the operation was interrupted.
pub(super) fn run(
    terminal: &mut TerminalSession,
    session: &mut InventorySession,
    selection: &mut Selection,
    native: Native,
    interrupted: &dyn Fn() -> Option<i32>,
) -> Option<i32> {
    let mut popup = selection.worktrees.as_mut();
    if let Some(popup) = popup.as_deref_mut() {
        popup.stage = Stage::List;
        if matches!(native, Native::Add(..)) {
            popup.tab = Tab::Worktrees;
            popup.filter.clear();
        }
    } else if matches!(native, Native::Add(..)) {
        return None;
    }
    let home = std::fs::canonicalize(&session.home).unwrap_or(session.home.clone());
    terminal.suspend();
    // Git ran, or a line was awaited: what was typed there is not for the inventory.
    let mut handed_over = true;
    let failed = match native {
        Native::Add(plan, open) => {
            let popup = popup.as_deref()?;
            let destination = popup.shown(&plan.destination);
            // Keys typed before Git starts must not answer it or its hooks.
            discard_input();
            eprintln!();
            handoff_line(&format!("worktree add · {} → {destination}", popup.name));
            handoff_line(
                "Git owns this terminal until it returns. Ctrl-C interrupts it and exits 130.",
            );
            eprintln!();
            match worktrees::add(&GIT, &FILES, &plan) {
                Ok(()) => {
                    let created = created_line(&destination, &plan);
                    if !open {
                        session.message = Some(created);
                    } else if session.opening.is_some() {
                        session.message = Some(format!(
                            "{created} · Open session unavailable: a session is opening"
                        ));
                    } else {
                        let label = session_label(popup, &plan.destination);
                        let opened = label.clone();
                        session.open_checkout(label, Some(created), move || {
                            Ok((crate::cli::session::key(&plan.destination), opened))
                        });
                    }
                    None
                }
                Err(failure) => {
                    let remaining = if failure.remaining.is_empty() {
                        vec!["remaining: nothing".to_owned()]
                    } else {
                        failure
                            .remaining
                            .iter()
                            .map(|left| format!("remaining: {}", escape(left)))
                            .collect()
                    };
                    Some((
                        "Worktree was not created",
                        failure.message,
                        failure.cancelled,
                        remaining,
                    ))
                }
            }
        }
        Native::Remove(inspection, close) => {
            let shown = home_relative(&inspection.path, &home);
            let primary = popup
                .as_deref()
                .map(|popup| popup.repository.primary.clone())
                .or_else(|| inspection.primary.clone());
            // Yes on a summary with losses accepts exactly the losses it listed.
            let result = worktrees::remove(
                &GIT,
                &FILES,
                &inspection,
                inspection.lossy(),
                primary.as_deref(),
            );
            handed_over = matches!(result, Ok(()) | Err(RemoveError::Failed(_)));
            let kept_open = if matches!(close, Some((_, true))) {
                " · the session stays open"
            } else {
                ""
            };
            match result {
                Ok(()) => {
                    let kept = match &inspection.branch {
                        Some(branch) => format!("branch {} kept", branch_label(Some(branch), None)),
                        None => kept_label(&inspection),
                    };
                    let removed = format!("Removed worktree {shown} · {}", escape(kept));
                    session.message = Some(match close {
                        // The record is keyed by the canonical path read before the removal.
                        Some((_, true)) => {
                            match sessions::close(&Rex, &SessionFile, &inspection.path) {
                                Ok(Some(recorded)) => {
                                    format!(
                                        "{removed} · Closed session {}",
                                        escape(&recorded.label)
                                    )
                                }
                                Ok(None) => removed,
                                Err(error) => match session.host_error(error) {
                                    Ok(reason) => {
                                        format!("{removed} · Close session unavailable: {reason}")
                                    }
                                    Err(reason) => {
                                        let failed = format!("Close session failed: {reason}");
                                        session.problems.record("session", failed.clone());
                                        format!("! {removed} · {failed}")
                                    }
                                },
                            }
                        }
                        _ => removed,
                    });
                    None
                }
                Err(RemoveError::Stale) => {
                    session.message = Some(format!(
                        "the worktree changed after it was inspected; nothing removed{kept_open}"
                    ));
                    None
                }
                Err(RemoveError::Losses) => {
                    session.message = Some(format!(
                        "{} would be lost; nothing removed{kept_open}",
                        if inspection.git_state.is_empty() {
                            "local changes"
                        } else {
                            "the listed state"
                        }
                    ));
                    None
                }
                Err(RemoveError::Blocked(blockers)) => {
                    session.message = Some("Worktree removal blocked · nothing removed".to_owned());
                    if let Some(popup) = popup.as_deref_mut() {
                        popup.stage = Stage::Blocked {
                            path: inspection.path.clone(),
                            blockers,
                            scroll: 0,
                            session: close.map(|(label, _)| label),
                        };
                    }
                    None
                }
                // Git may have deleted files before it failed; say what is left, not what was meant.
                Err(RemoveError::Failed(failure)) => {
                    let left = worktrees::removal_remains(&GIT, &FILES, &inspection);
                    Some((
                        "Worktree removal failed",
                        format!("git worktree remove failed: {}", failure.message),
                        failure.cancelled,
                        if left.is_empty() {
                            vec!["remaining: nothing".to_owned()]
                        } else {
                            left.iter()
                                .map(|left| format!("remaining: {}", escape(left)))
                                .collect()
                        },
                    ))
                }
            }
        }
    };
    if let Some((what, message, cancelled, remaining)) = failed {
        let message = escape(message);
        eprintln!();
        handoff_line(&format!("failed · {}: {message}", what.to_lowercase()));
        remaining.iter().for_each(|line| handoff_line(line));
        // The terminal stays with the shell: an interrupted child ends the session.
        if cancelled || interrupted().is_some() {
            session.worker.cancel();
            return Some(interrupted().unwrap_or(130));
        }
        discard_input();
        handoff_line("Enter returns to the inventory. Ctrl-C exits 130.");
        if let Some(code) = wait_for_enter(interrupted) {
            session.worker.cancel();
            return Some(code);
        }
        session.message = Some(format!("{what}: {message} · {}", remaining.join(" · ")));
    }
    if let Some(popup) = popup {
        popup.reload();
    }
    if let Err(error) = terminal.resume(handed_over) {
        eprintln!(
            "lager: could not restore inventory terminal: {}",
            escape(error)
        );
        return Some(1);
    }
    super::refresh(session);
    None
}

fn pad(text: String, width: usize) -> String {
    let gap = width.saturating_sub(Line::raw(text.as_str()).width());
    text + &" ".repeat(gap)
}

/// The heading and one line per working tree, cut to `width`, with the cursor row reversed.
/// With `hosted`, a slot before the path marks each worktree with a live session.
fn list_lines(
    popup: &Popup,
    hosted: Option<&BTreeMap<PathBuf, String>>,
    width: usize,
) -> Vec<Line<'static>> {
    let slot = if hosted.is_some() { 2 } else { 0 };
    let listed = popup.listed();
    let cells = listed
        .iter()
        .map(|index| {
            let (record, state, _) = &popup.rows[*index];
            [
                popup.shown(&record.path),
                escape(branch_label(
                    record.branch.as_deref(),
                    record.head.as_deref(),
                )),
                state.clone(),
            ]
        })
        .collect::<Vec<_>>();
    let widest = |column: usize, heading: &str| {
        cells
            .iter()
            .map(|row| Line::raw(row[column].as_str()).width())
            .chain([heading.len()])
            .max()
            .unwrap_or(0)
    };
    let branch = widest(1, "branch").min(18);
    // The path keeps its tail and leaves the state room for a change summary.
    let state = widest(2, "state").min(24);
    let path = widest(0, "path").min(width.saturating_sub(branch + state + 4 + slot));
    let state = width.saturating_sub(path + branch + 4 + slot);
    let row = |cells: [String; 3]| {
        let [first, second, third] = cells;
        [
            pad(abbreviate(&first, path, true), path + 2),
            pad(abbreviate(&second, branch, false), branch + 2),
            pad(abbreviate(&third, state, false), state),
        ]
    };
    let mut lines = vec![Line::styled(
        " ".repeat(slot) + &row(["path", "branch", "state"].map(str::to_owned)).concat(),
        dim(),
    )];
    lines.extend(cells.into_iter().enumerate().map(|(index, cells)| {
        let (record, state, key) = &popup.rows[listed[index]];
        let mark = match hosted {
            Some(hosted) if hosted.contains_key(key) => "● ",
            Some(_) => "  ",
            None => "",
        };
        if index == popup.cursor {
            return Line::styled(
                mark.to_owned() + &row(cells).concat(),
                Style::default().add_modifier(Modifier::REVERSED),
            );
        }
        let style = if record.locked || record.prunable {
            warn()
        } else if state.ends_with("clean") {
            focus()
        } else {
            Style::default()
        };
        let [path, branch, state] = row(cells);
        Line::from(vec![
            Span::styled(mark, focus()),
            Span::raw(path),
            Span::raw(branch),
            Span::styled(state, style),
        ])
    }));
    lines
}

/// The hints of the shown tab that fit in `width`; the hints that do not fit drop off the end.
/// The fetch hint hides while a fetch runs.
fn list_footer(
    bindings: &Bindings,
    popup: &Popup,
    sessions: bool,
    fetching: bool,
    width: usize,
) -> String {
    let hint = |action, label| first_key_hint(bindings, Mode::Worktrees, action, label);
    let input = |action, label| first_key_hint(bindings, Mode::Input, action, label);
    let session = if sessions {
        hint(Action::Accept, "session")
    } else {
        String::new()
    };
    let fetch = if fetching {
        String::new()
    } else {
        hint(Action::Fetch, "fetch")
    };
    let hints = if popup.filtering {
        vec![
            input(Action::Accept, "keep filter"),
            input(Action::Cancel, "clear"),
        ]
    } else if popup.tab == Tab::Worktrees {
        vec![
            session,
            hint(Action::Add, "create"),
            hint(Action::Delete, "delete"),
            hint(Action::Copy, "yank"),
            hint(Action::Filter, "filter"),
            fetch,
            hint(Action::Cancel, "close"),
        ]
    } else if popup.tab == Tab::Local {
        vec![
            hint(Action::Checkout, "check out"),
            session,
            hint(Action::Add, "create"),
            hint(Action::Delete, "delete"),
            hint(Action::Worktrees, "worktree"),
            hint(Action::Copy, "yank"),
            hint(Action::Filter, "filter"),
            fetch,
        ]
    } else {
        vec![
            hint(Action::Checkout, "check out"),
            session,
            hint(Action::Worktrees, "worktree"),
            hint(Action::Delete, "delete"),
            hint(Action::Copy, "yank"),
            hint(Action::Filter, "filter"),
            fetch,
        ]
    };
    let mut hints = hints
        .into_iter()
        .filter(|hint| !hint.is_empty())
        .collect::<Vec<_>>();
    while hints.len() > 1 && Line::raw(hints.join(" · ")).width() > width {
        hints.pop();
    }
    hints.join(" · ")
}

/// What the shown tab knows, on the right of the title: its count, or the last fetch.
fn tab_info(popup: &Popup, fetching: bool) -> String {
    let count = |count: usize, noun: &str, plural: &str| {
        format!("{count} {}", if count == 1 { noun } else { plural })
    };
    let Some(branches) = popup
        .branches
        .as_ref()
        .filter(|_| popup.tab != Tab::Worktrees)
    else {
        return count(popup.rows.len(), "worktree", "worktrees");
    };
    match (popup.tab, &branches.listing, &branches.remotes) {
        (Tab::Local, Ok(listing), _) => {
            count(listing.local.len(), "local branch", "local branches")
        }
        (Tab::Remote, _, Err(_)) => "remotes unknown".to_owned(),
        (Tab::Remote, _, Ok(remotes)) if remotes.is_empty() => "no remotes".to_owned(),
        (Tab::Remote, ..) => {
            let mut info = match branches.last_fetch {
                Some(at) => format!("last fetch {}", clock(at).get(..5).unwrap_or_default()),
                None => "never fetched".to_owned(),
            };
            if fetching {
                info.push_str(" · fetching…");
            } else if popup.fetch_failed {
                info.push_str(" · fetch failed");
            }
            info
        }
        _ => String::new(),
    }
}

/// The tabs: the tab row, the filter while it is used, and the list of the shown tab.
fn draw_list(
    frame: &mut ratatui::Frame<'_>,
    popup: &Popup,
    bindings: &Bindings,
    hosted: Option<&BTreeMap<PathBuf, String>>,
    fetch: Option<&Fetch>,
    area: Rect,
) {
    let width = usize::from(popup_body_width(area, WIDE_POPUP));
    let here = fetch.is_some_and(|fetch| fetch.repository == popup.repository);
    let mut intro = vec![tab_line(bindings, popup, width), Line::default()];
    if popup.tab == Tab::Worktrees && !popup.faults.is_empty() {
        intro.extend(
            popup
                .faults
                .iter()
                .map(|fault| Line::styled(format!("! the list is incomplete · {fault}"), warn())),
        );
        intro.push(Line::default());
    }
    match (popup.filtering, popup.filter.is_empty()) {
        (true, _) => {
            let mut spans = vec![Span::raw("/ ")];
            spans.extend(popup.filter.spans(cursor()));
            intro.push(Line::from(spans).style(focus()));
        }
        (false, false) => intro.push(Line::raw(format!("/ {}", escape(popup.filter.as_str())))),
        (false, true) => {}
    }
    let (empty, selected) = if popup.tab == Tab::Worktrees {
        (
            popup
                .listed()
                .is_empty()
                .then(|| "No worktree matches the filter".to_owned()),
            popup.cursor,
        )
    } else {
        let branches = popup.branches.as_ref();
        let empty = match branches.map(|branches| (&branches.listing, &branches.remotes)) {
            None => Some(String::new()),
            Some((Err(reason), _)) => {
                Some(format!("! the branches are unknown · {}", escape(reason)))
            }
            Some((_, Err(reason))) if popup.tab == Tab::Remote => {
                Some(format!("! the remotes are unknown · {}", escape(reason)))
            }
            Some((Ok(listing), _)) => {
                let all = if popup.tab == Tab::Local {
                    &listing.local
                } else {
                    &listing.remote
                };
                if all.is_empty() {
                    Some(
                        if popup.tab == Tab::Local {
                            "No local branches"
                        } else {
                            "No remote branches"
                        }
                        .to_owned(),
                    )
                } else if popup.branch_rows().is_empty() {
                    Some("No branch matches the filter".to_owned())
                } else {
                    None
                }
            }
        };
        (empty, popup.branch_cursor)
    };
    let mut list = Vec::new();
    match empty {
        Some(line) => intro.push(Line::raw(line)),
        None if popup.tab == Tab::Worktrees => list = list_lines(popup, hosted, width),
        None => list = branch_lines(popup, width),
    }
    let sizing = [intro.clone(), list.clone()].concat();
    let [frame_area, title, content, footer] = popup_regions(
        area,
        WIDE_POPUP,
        &Paragraph::new(sizing).wrap(Wrap { trim: false }),
    );
    let intro = Paragraph::new(intro).wrap(Wrap { trim: false });
    let [intro_area, list_area] = Layout::vertical([
        Constraint::Length(intro.line_count(content.width) as u16),
        Constraint::Min(0),
    ])
    .areas(content);
    // The heading stays; the rows scroll so the cursor row is the last one in view at most.
    if !list.is_empty() {
        let room = usize::from(list_area.height.saturating_sub(1)).max(1);
        let skipped = (selected + 1).saturating_sub(room);
        list.drain(1..1 + skipped.min(list.len() - 1));
    }
    frame.render_widget(Clear, frame_area);
    frame.render_widget(Block::bordered().border_style(focus()), frame_area);
    frame.render_widget(
        bar(
            &format!("Worktrees / {}", popup.name),
            &tab_info(popup, here),
            title.width,
        ),
        title,
    );
    frame.render_widget(intro, intro_area);
    frame.render_widget(Paragraph::new(list), list_area);
    frame.render_widget(
        Paragraph::new(list_footer(
            bindings,
            popup,
            hosted.is_some(),
            fetch.is_some(),
            usize::from(footer.width),
        ))
        .style(dim()),
        footer,
    );
}

/// Draws the popup's current stage inside `area`, which leaves the status line readable.
/// `hosted` holds the live sessions once the host answered; `fetch` is the running fetch.
pub(super) fn draw(
    frame: &mut ratatui::Frame<'_>,
    popup: &Popup,
    bindings: &Bindings,
    hosted: Option<&BTreeMap<PathBuf, String>>,
    fetch: Option<&Fetch>,
    area: Rect,
) {
    let (cap, title, lines, footer) = match &popup.stage {
        Stage::List => return draw_list(frame, popup, bindings, hosted, fetch, area),
        Stage::Name { text, rejected } | Stage::Rename { text, rejected, .. } => (
            WIDE_POPUP,
            format!("Add worktree / {}", popup.name),
            name_lines(text, rejected.as_deref()),
            format!(
                "{} · {}",
                first_key_hint(bindings, Mode::Input, Action::Accept, "preview"),
                first_key_hint(bindings, Mode::Input, Action::Cancel, "back")
            ),
        ),
        Stage::Branch { text, rejected } => (
            WIDE_POPUP,
            format!("Create branch / {}", popup.name),
            name_lines(text, rejected.as_deref()),
            format!(
                "{} · {}",
                first_key_hint(bindings, Mode::Input, Action::Accept, "create"),
                first_key_hint(bindings, Mode::Input, Action::Cancel, "back")
            ),
        ),
        Stage::Blocked {
            path,
            blockers,
            scroll,
            session,
        } => {
            let body = blocked_body(
                popup,
                path,
                session.as_deref(),
                blockers,
                popup_body_width(area, WIDE_POPUP),
            );
            let scroll = (*scroll).min(popup_scroll_limit(area, WIDE_POPUP, &body));
            return super::draw_popup_in(
                frame,
                area,
                WIDE_POPUP,
                "Remove worktree / blocked",
                body.scroll((scroll, 0)),
                format!(
                    "{} scroll · {}",
                    rows_hint(bindings, Mode::Inspection),
                    first_key_hint(bindings, Mode::Inspection, Action::Cancel, "back")
                ),
            );
        }
        Stage::Plan { .. } => {
            let Some(sheet) = sheet(popup, bindings, area) else {
                return;
            };
            let ([popup_area, title, _, footer], fields, choices, readable) = sheet.regions(area);
            frame.render_widget(Clear, popup_area);
            frame.render_widget(Block::bordered().border_style(focus()), popup_area);
            frame.render_widget(bar(&sheet.title, "lager", title.width), title);
            frame.render_widget(
                Paragraph::new([sheet.required, sheet.optional].concat())
                    .wrap(Wrap { trim: false }),
                fields,
            );
            frame.render_widget(Paragraph::new(sheet.choices), choices);
            let cancel = first_key_hint(bindings, Mode::Confirmation, Action::Cancel, "cancel");
            frame.render_widget(
                if readable {
                    Paragraph::new(sheet.footer).style(dim())
                } else {
                    Paragraph::new(format!(
                        "Too small to choose here · enlarge the terminal · {cancel}"
                    ))
                    .style(warn())
                },
                footer,
            );
            return;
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

/// The `name` field with its cursor, and why the last name was refused.
fn name_lines(text: &TextInput, rejected: Option<&str>) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::styled("name", dim()),
        Line::from(text.spans(cursor())).style(focus()),
    ];
    if let Some(reason) = rejected {
        lines.push(Line::styled(
            format!("Rejected: {}", escape(reason)),
            tint(Color::Red),
        ));
    }
    lines
}

/// The tab row: every tab with the selected one in brackets, and the tab keys on the right.
fn tab_line(bindings: &Bindings, popup: &Popup, width: usize) -> Line<'static> {
    let mut spans = Vec::new();
    for (index, (tab, label)) in TABS.iter().enumerate() {
        if index > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(if *tab == popup.tab {
            Span::styled(format!("[{label}]"), focus().add_modifier(Modifier::BOLD))
        } else {
            Span::styled(format!(" {label} "), dim())
        });
    }
    let keys = [Action::PreviousTab, Action::NextTab]
        .into_iter()
        .filter_map(|action| bindings.keys(Mode::Worktrees, action).first().copied())
        .collect::<Vec<_>>();
    let hint = if keys.is_empty() {
        String::new()
    } else {
        format!("{} tabs", keys.join(" "))
    };
    let used = spans.iter().map(Span::width).sum::<usize>();
    let gap = width.saturating_sub(used + Line::raw(hint.as_str()).width());
    spans.push(Span::raw(" ".repeat(gap.max(2))));
    spans.push(Span::styled(hint, dim()));
    Line::from(spans)
}

/// The column heading and one line per shown branch, cut to `width`, the cursor row reversed.
fn branch_lines(popup: &Popup, width: usize) -> Vec<Line<'static>> {
    let rows = popup.branch_rows();
    let now = seconds_now();
    let last_heading = if popup.tab == Tab::Local {
        "checked out"
    } else {
        "local"
    };
    let cells = rows
        .iter()
        .map(|branch| {
            let last = match (&branch.local, &branch.checked_out) {
                (Some(local), _) => {
                    let mut text =
                        format!("{} · {}", escape(&local.name), distance(local.ahead_behind));
                    match popup.checked_out(branch) {
                        Some((_, path)) if *path == popup.repository.primary => {
                            text.push_str(" · primary");
                        }
                        Some((_, path)) => text.push_str(&format!(" · in {}", popup.beside(path))),
                        None => {}
                    }
                    text
                }
                (None, Some(path)) if *path == popup.repository.primary => "primary".to_owned(),
                (None, Some(path)) => popup.beside(path),
                (None, None) => String::new(),
            };
            [
                escape(&branch.name),
                short_id(&branch.commit).to_owned(),
                age(branch.committed, now),
                last,
            ]
        })
        .collect::<Vec<_>>();
    let widest = |column: usize, heading: &str| {
        cells
            .iter()
            .map(|row| Line::raw(row[column].as_str()).width())
            .chain([heading.len()])
            .max()
            .unwrap_or(0)
    };
    let (commit, age_width) = (widest(1, "commit"), widest(2, "age"));
    let last = widest(3, last_heading).min(32);
    let branch = widest(0, "branch").min(width.saturating_sub(commit + age_width + last + 6));
    let last = width.saturating_sub(branch + commit + age_width + 6);
    let row = |cells: [String; 4]| {
        let [name, id, when, rest] = cells;
        [
            pad(abbreviate(&name, branch, false), branch + 2),
            pad(id, commit + 2),
            pad(when, age_width + 2),
            pad(abbreviate(&rest, last, true), last),
        ]
        .concat()
    };
    let mut lines = vec![Line::styled(
        row(["branch", "commit", "age", last_heading].map(str::to_owned)),
        dim(),
    )];
    lines.extend(cells.into_iter().enumerate().map(|(index, cells)| {
        let style = if index == popup.branch_cursor {
            Style::default().add_modifier(Modifier::REVERSED)
        } else if popup.checked_out(rows[index]).is_some() {
            dim()
        } else {
            Style::default()
        };
        Line::styled(row(cells), style)
    }));
    lines
}

fn blocked_body(
    popup: &Popup,
    path: &Path,
    session: Option<&str>,
    blockers: &[Blocker],
    width: u16,
) -> Paragraph<'static> {
    let mut lines = exact_field_lines("path", &popup.shown(path), Style::default(), width);
    if let Some(label) = session {
        lines.extend(open_session_line(label, width));
    }
    for blocker in blockers {
        lines.extend(field_lines(
            "blocked",
            &escape(&blocker.message),
            tint(Color::Red),
            width,
        ));
        if let Some(hint) = &blocker.hint {
            lines.extend(exact_field_lines("hint", &escape(hint), dim(), width));
        }
    }
    Paragraph::new(lines).wrap(Wrap { trim: false })
}

/// A worktree's plan: the lines its changing choice needs on screen, the lines that give way
/// first, and the choices pinned below them.
struct Sheet {
    title: String,
    required: Vec<Line<'static>>,
    optional: Vec<Line<'static>>,
    choices: Vec<Line<'static>>,
    footer: String,
}

impl Sheet {
    /// The popup regions, the fields and choices areas, and whether the required lines and
    /// every choice are in view.
    fn regions(&self, area: Rect) -> ([Rect; 4], Rect, Rect, bool) {
        let wrapped =
            |lines: &[Line<'static>]| Paragraph::new(lines.to_vec()).wrap(Wrap { trim: false });
        let sizing = [
            self.required.clone(),
            self.optional.clone(),
            self.choices.clone(),
        ]
        .concat();
        let regions = popup_regions(area, WIDE_POPUP, &wrapped(&sizing));
        let content = regions[2];
        let [fields, choices] = Layout::vertical([
            Constraint::Min(0),
            Constraint::Length((self.choices.len() as u16).min(content.height)),
        ])
        .areas(content);
        let readable = usize::from(choices.height) == self.choices.len()
            && wrapped(&self.required).line_count(fields.width) <= usize::from(fields.height);
        (regions, fields, choices, readable)
    }
}

fn sheet(popup: &Popup, bindings: &Bindings, area: Rect) -> Option<Sheet> {
    let width = popup_body_width(area, WIDE_POPUP);
    let hint = |action, label| first_key_hint(bindings, Mode::Confirmation, action, label);
    let rows = rows_hint(bindings, Mode::Confirmation);
    let session_hint = |offered: bool| {
        let hint = hint(Action::Session, "session");
        if offered && !hint.is_empty() {
            format!(" · {hint}")
        } else {
            String::new()
        }
    };
    let tick = |label: &str, ticked: bool| format!("[{}] {label}", if ticked { "x" } else { " " });
    match &popup.stage {
        Stage::Plan {
            plan,
            picked,
            choice,
            open,
        } => {
            let mut branch = match &plan.start {
                Some(start) => format!("{} · new, at {}", escape(&plan.branch), short_id(start)),
                None => format!("{} · existing", escape(&plan.branch)),
            };
            if let Some(clause) = upstream_clause(plan) {
                branch.push_str(&format!(" · {clause}"));
            }
            let mut required = Vec::new();
            if picked.is_some() {
                required.extend(exact_field_lines(
                    "name",
                    &escape(&plan.name),
                    Style::default(),
                    width,
                ));
            }
            required.extend(exact_field_lines(
                "path",
                &popup.shown(&plan.destination),
                Style::default(),
                width,
            ));
            required.extend(exact_field_lines(
                "branch",
                &branch,
                Style::default(),
                width,
            ));
            let mut choices = Vec::new();
            if let Some(open) = open {
                required.extend(exact_field_lines(
                    "session",
                    &escape(session_label(popup, &plan.destination)),
                    Style::default(),
                    width,
                ));
                choices.push(choice_line(
                    &tick("Open session", *open),
                    "",
                    true,
                    false,
                    usize::from(width),
                ));
            }
            let choices_shown = plan_choices(picked.is_some());
            choices.extend(choices_shown.iter().enumerate().map(|(index, shown)| {
                let label = match shown {
                    PlanChoice::Create => "Create worktree",
                    PlanChoice::Rename => "Change name",
                    PlanChoice::Back if picked.is_some() => "Back to branches",
                    PlanChoice::Back => "Back to name",
                };
                choice_line(label, "", true, index == *choice, usize::from(width))
            }));
            Some(Sheet {
                title: "Add worktree / plan".to_owned(),
                required,
                optional: vec![Line::default()],
                choices,
                footer: format!(
                    "{rows} select{} · {} · {}",
                    session_hint(open.is_some()),
                    hint(Action::Accept, "choose"),
                    hint(Action::Cancel, "back")
                ),
            })
        }
        _ => None,
    }
}

/// The `session` field of a worktree whose session is open.
fn open_session_line(label: &str, width: u16) -> Vec<Line<'static>> {
    exact_field_lines(
        "session",
        &format!("{} · open", escape(label)),
        Style::default(),
        width,
    )
}

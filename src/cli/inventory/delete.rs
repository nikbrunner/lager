//! The Delete popup on `d`: every place the selected repository exists, each a tick. Enter runs
//! the existing operation the ticks name: a checkout removal batch, an unregister batch, the
//! GitHub delete, or the worktree removal. A branch of the branch tabs is confirmed here too,
//! with no tick and its unmerged commits as the losses.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use super::keys::{Action, Mode};
use super::text::TextInput;
use super::worktrees::Native;
use super::{
    InventoryReport, InventorySession, Selection, View, WIDE_POPUP, bar, cell_chunks, choice_line,
    column_chunks, dim, exact_field_lines, field_lines, first_key_hint, focus, github,
    home_relative, model, path_first_lines, popup_body_width, popup_regions, preview_lines,
    removal_notes, rows_hint, short_names, start_batch, tint, unlisted_target, warn,
};
use crate::application::batch::{self, Batch, BatchAction, BatchTarget, Eligibility};
use crate::application::branches::{self, BranchDeletion, DeletionError};
use crate::application::git_dir;
use crate::application::ports::{ToolInspector, Visibility};
use crate::application::remote;
use crate::application::warehouse;
use crate::application::worktrees::{self, RemovalInspection};
use crate::cli::worktree::removal_losses;
use crate::domain::config::RemoteAction;
use crate::domain::repository::RepositoryRef;
use crate::infrastructure::filesystem::Filesystem;
use crate::infrastructure::git::NativeGit;
use crate::infrastructure::tools::NativeTools;
use crate::presentation::escape;

/// A place the repository exists, one tick of the popup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Checkout,
    Registration,
    Github,
    Worktree,
    CloseSession,
}

/// The ticks the older entries open the popup with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preset {
    Remove,
    RemoveUnregister,
    Github,
}

pub(super) struct Tick {
    place: Place,
    label: String,
    hint: String,
    ticked: bool,
    /// Why the line cannot be ticked.
    disabled: Option<String>,
}

fn tick(place: Place, label: &str, hint: String) -> Tick {
    Tick {
        place,
        label: label.to_owned(),
        hint,
        ticked: false,
        disabled: None,
    }
}

type Checkout = Option<(PathBuf, Result<Vec<String>, String>)>;

pub(super) struct Delete {
    title: String,
    case: String,
    ticks: Vec<Tick>,
    /// Counts the ticks.
    cursor: usize,
    marked: bool,
    keys: Vec<model::RowKey>,
    /// The checkout removal frozen for the rows; with Registration ticked it unregisters too.
    batch: Option<Batch>,
    /// The GitHub repository and its checkout at the configured destination with its losses.
    github: Option<(RepositoryRef, Checkout)>,
    name: TextInput,
    worktree: Option<RemovalInspection>,
    /// The worktree's path as the losses name it.
    worktree_path: String,
    /// The label of the worktree's live session.
    session: Option<String>,
    /// The session record of the checkout, which Close session closes once it is removed.
    checkout_session: Option<PathBuf>,
    /// The question about the losses that need a yes is open instead of the ticks.
    asking: bool,
    /// The question's selected line.
    choice: usize,
    scroll: u16,
    /// The furthest the losses were scrolled; deleting them needs all of them seen.
    seen: u16,
    /// The width, page and scroll limit `scroll` and `seen` count rows in.
    layout: (u16, u16, u16),
    branch: Option<BranchDeletion>,
    /// The checkout lazygit opens in from the question, and whether lazygit is installed.
    lazygit: Option<(PathBuf, bool)>,
}

/// A line of the question.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Lazygit,
    Delete,
}

impl Delete {
    fn ticked(&self, place: Place) -> bool {
        self.ticks
            .iter()
            .any(|tick| tick.place == place && tick.ticked)
    }

    /// GitHub is ticked, so the popup takes the typed name.
    fn naming(&self) -> bool {
        self.ticked(Place::Github)
    }

    pub(super) fn view(&self) -> View {
        if self.naming() && !self.asking {
            View::DeleteName
        } else {
            View::Delete
        }
    }

    /// The checkout the GitHub delete removes, as inspected for the popup.
    fn github_checkout(&self) -> Option<&(PathBuf, Result<Vec<String>, String>)> {
        self.github
            .as_ref()
            .filter(|_| self.naming())
            .and_then(|(_, checkout)| checkout.as_ref())
    }

    /// What is ticked deletes work that needs a yes; ignored files alone do not.
    fn needs_consent(&self) -> bool {
        if let Some(target) = &self.branch {
            return !target.commits.is_empty();
        }
        if self.ticked(Place::Worktree) {
            return self
                .worktree
                .as_ref()
                .is_some_and(RemovalInspection::needs_consent);
        }
        if self.naming() {
            return self.github_checkout().is_some_and(|(_, checkout)| {
                checkout
                    .as_ref()
                    .map_or(true, |losses| git_dir::needs_consent(losses))
            });
        }
        self.ticked(Place::Checkout)
            && self
                .batch
                .iter()
                .flat_map(|batch| &batch.targets)
                .filter(|target| target.blocked.is_none())
                .any(|target| git_dir::needs_consent(&target.removal.losses))
    }

    /// What is ticked deletes some local work, ignored files included.
    fn loses_work(&self) -> bool {
        if let Some(target) = &self.branch {
            return !target.commits.is_empty();
        }
        if self.ticked(Place::Worktree) {
            return self.worktree.as_ref().is_some_and(RemovalInspection::lossy);
        }
        if self.naming() {
            return self.github_checkout().is_some_and(|(_, checkout)| {
                checkout.as_ref().map_or(true, |losses| !losses.is_empty())
            });
        }
        self.ticked(Place::Checkout)
            && self
                .batch
                .iter()
                .flat_map(|batch| &batch.targets)
                .filter(|target| target.blocked.is_none())
                .any(|target| !target.removal.losses.is_empty())
    }

    /// The one checkout lazygit can look at before the losses are accepted; marked rows have none.
    fn lazygit_path(&self) -> Option<PathBuf> {
        if let Some(target) = &self.branch {
            return Some(target.checkout.clone());
        }
        if self.ticked(Place::Worktree) {
            return self
                .worktree
                .as_ref()
                .map(|inspection| inspection.path.clone());
        }
        if self.naming() {
            return self.github_checkout().map(|(path, _)| path.clone());
        }
        let target = self.batch.as_ref()?.targets.first();
        target
            .filter(|_| self.ticked(Place::Checkout) && !self.marked)
            .and_then(|target| target.path.clone())
    }

    /// The lines of the question.
    fn choices(&self) -> Vec<Choice> {
        let lazygit = self.lazygit.is_some().then_some(Choice::Lazygit);
        lazygit.into_iter().chain([Choice::Delete]).collect()
    }

    fn last(&self) -> usize {
        self.ticks.len().saturating_sub(1)
    }
}

/// The places `d` lists for the marks or `row`, or why it lists none.
pub(super) fn places(
    row: Option<&model::InventoryRow>,
    session: &InventorySession,
) -> Result<Vec<Tick>, String> {
    if !session.marks.is_empty() {
        return Ok(vec![
            tick(Place::Checkout, "Checkout", String::new()),
            tick(Place::Registration, "Registration", String::new()),
        ]);
    }
    let row = row.ok_or("no row")?;
    if row.worktree_of().is_some() {
        let path = row.observed_path.as_ref().ok_or("no checkout observed")?;
        return Ok(vec![tick(
            Place::Worktree,
            "Worktree",
            home_relative(path, &session.home),
        )]);
    }
    let mut ticks = Vec::new();
    // A checkout that is not observed yet, or not this repository's, is no place to tick.
    match batch::removal_eligibility(row, BatchAction::Remove, &session.config) {
        Eligibility::Unavailable(_)
            if matches!(
                row.checkout,
                model::CheckoutState::Missing | model::CheckoutState::RemoteOnly
            ) => {}
        Eligibility::Unavailable(reason) => return Err(reason.to_owned()),
        _ => ticks.push(tick(
            Place::Checkout,
            "Checkout",
            row.observed_path
                .as_ref()
                .map(|path| home_relative(path, &session.home))
                .unwrap_or_default(),
        )),
    }
    if matches!(
        row.registration,
        model::RegistrationState::Explicit | model::RegistrationState::Wildcard { .. }
    ) {
        ticks.push(tick(
            Place::Registration,
            &format!("Registration · {}", row.registration.label()),
            String::new(),
        ));
    }
    if let Some(reference) = github::target(row, &session.config).filter(|reference| {
        remote::allowed(&session.config, reference, RemoteAction::Delete).is_ok()
    }) {
        let visibility = github::shown_visibility(session, row, &reference).map(Visibility::as_str);
        let mut line = tick(
            Place::Github,
            "GitHub",
            match visibility {
                Some(visibility) => format!("{} · {visibility}", escape(&reference.path)),
                None => escape(&reference.path),
            },
        );
        // The GitHub delete removes the checkout at the configured destination only.
        if let Some(found) = &row.observed_path {
            let canonical = |path: &Path| std::fs::canonicalize(path).unwrap_or(path.to_owned());
            line.disabled = match warehouse::destination(&session.config, &reference, &session.home)
            {
                Err(error) => Some(escape(error)),
                Ok(destination) if canonical(&destination) != canonical(found) => {
                    Some("checkout is not at its configured destination".to_owned())
                }
                Ok(_) => None,
            };
        }
        ticks.push(line);
    }
    if ticks.is_empty() {
        return Err(
            match batch::removal_eligibility(row, BatchAction::RemoveUnregister, &session.config) {
                Eligibility::Unavailable(reason) => reason.to_owned(),
                _ => "nothing to delete".to_owned(),
            },
        );
    }
    Ok(ticks)
}

/// The session record of `row`'s checkout and the label of its live session.
fn live_session(
    session: &InventorySession,
    row: &model::InventoryRow,
) -> Option<(PathBuf, String)> {
    let hosted = session.hosted.as_ref()?.as_ref().ok()?;
    let checkout = crate::cli::session::key(row.observed_path.as_deref()?);
    let label = hosted.get(&checkout)?.clone();
    Some((checkout, label))
}

/// Unregistering changes every checkout of an identity; all of them must be known.
fn scanning(session: &InventorySession, report: &InventoryReport) -> bool {
    !session.complete || report.incomplete
}

const SCANNING: &str = "Remove + unregister unavailable: the scan is not complete, other checkouts of an identity are not known yet";

/// Freezes the removal of `keys` with the answer of the removal guards; nothing is deleted
/// before Enter.
fn freeze(
    session: &InventorySession,
    report: &InventoryReport,
    visible_rows: &[&model::InventoryRow],
    keys: &[model::RowKey],
    action: BatchAction,
) -> Batch {
    let names = short_names(&report.rows);
    let targets = keys
        .iter()
        .map(|key| {
            let hidden = !visible_rows.iter().any(|row| row.key == *key);
            match report.rows.iter().find(|row| row.key == *key) {
                Some(row) => BatchTarget::freeze_removal(
                    row,
                    names[&row.key].clone(),
                    hidden,
                    action,
                    &session.config,
                    &session.root,
                    &report.rows,
                    keys,
                    &NativeGit,
                    &Filesystem,
                ),
                None => unlisted_target(key.clone(), hidden, &session.home),
            }
        })
        .collect();
    Batch::new(action, targets)
}

/// Opens the popup for the marks, or for `row` when none are marked.
pub(super) fn open(
    session: &mut InventorySession,
    selection: &mut Selection,
    report: &InventoryReport,
    visible_rows: &[&model::InventoryRow],
    row: Option<&model::InventoryRow>,
    preset: Option<Preset>,
) {
    if let Some(reason) = session.batch_blocked() {
        session.message = Some(reason.to_owned());
        return;
    }
    let mut ticks = match places(row, session) {
        Ok(ticks) => ticks,
        Err(reason) => {
            session.message = Some(format!("Delete unavailable: {reason}"));
            return;
        }
    };
    if preset == Some(Preset::Remove)
        && let Some(row) = row.filter(|_| session.marks.is_empty())
        && !ticks.iter().any(|tick| tick.place == Place::Checkout)
    {
        let reason = match batch::removal_eligibility(row, BatchAction::Remove, &session.config) {
            Eligibility::Unavailable(reason) => reason,
            _ => "no checkout to remove",
        };
        session.message = Some(format!("Remove only unavailable: {reason}"));
        return;
    }
    if preset == Some(Preset::RemoveUnregister) && scanning(session, report) {
        session.message = Some(SCANNING.to_owned());
        return;
    }
    let marked = !session.marks.is_empty();
    let row = row.filter(|_| !marked);
    let keys = match row {
        Some(row) => vec![row.key.clone()],
        None => session.marks.keys().cloned().collect(),
    };
    let names = short_names(&report.rows);
    if let Some((row, primary)) = row.and_then(|row| Some((row, row.worktree_of()?))) {
        let path = row.observed_path.as_deref().unwrap_or(primary);
        let inspection = worktrees::inspect_removal(
            &NativeGit,
            &Filesystem,
            path,
            Some(primary),
            Some("in the worktree: git"),
        );
        open_worktree(session, selection, names[&row.key].clone(), inspection);
        return;
    }
    // Close session goes with the checkout, of one row only.
    let live = row
        .filter(|_| ticks.iter().any(|tick| tick.place == Place::Checkout))
        .and_then(|row| live_session(session, row));
    if let Some((_, label)) = &live {
        ticks.push(tick(Place::CloseSession, "Close session", escape(label)));
    }
    let (title, case) = match row {
        Some(row) => {
            let has = |place| ticks.iter().any(|tick: &Tick| tick.place == place);
            let case = match (has(Place::Checkout), has(Place::Registration)) {
                (true, true) => "cloned, registered",
                (true, false) => "cloned",
                (false, true) => "registered, not cloned",
                _ if row.checkout == model::CheckoutState::RemoteOnly => "remote candidate",
                _ => "",
            };
            (names[&row.key].clone(), case.to_owned())
        }
        None => (format!("{} marked", keys.len()), String::new()),
    };
    let github_off = ticks
        .iter()
        .find(|tick| tick.place == Place::Github)
        .and_then(|tick| tick.disabled.clone());
    let first: &[Place] = match preset {
        Some(Preset::Remove) => &[Place::Checkout],
        Some(Preset::RemoveUnregister) => &[Place::Checkout, Place::Registration],
        // Checkout and Registration go only with GitHub, which a disabled line refuses.
        Some(Preset::Github) if github_off.is_some() => &[],
        Some(Preset::Github) => &[Place::Github, Place::Checkout, Place::Registration],
        None => &[],
    };
    for tick in &mut ticks {
        tick.ticked = first.contains(&tick.place) && tick.disabled.is_none();
    }
    if !ticks.iter().any(|tick| tick.ticked) {
        match ticks.iter_mut().find(|tick| tick.disabled.is_none()) {
            Some(tick) => tick.ticked = true,
            None => {
                session.message = Some(format!(
                    "Delete unavailable: {}",
                    github_off.unwrap_or_default()
                ));
                return;
            }
        }
    }
    if preset == Some(Preset::Github)
        && let Some(reason) = github_off
    {
        session.message = Some(format!("! GitHub unavailable: {reason}"));
    }
    let unregisters = ticks
        .iter()
        .any(|tick| tick.place == Place::Registration && tick.ticked);
    let batch = ticks
        .iter()
        .any(|tick| tick.place == Place::Checkout)
        .then(|| {
            let action = if unregisters {
                BatchAction::RemoveUnregister
            } else {
                BatchAction::Remove
            };
            freeze(session, report, visible_rows, &keys, action)
        });
    let github = row
        .filter(|_| {
            ticks
                .iter()
                .any(|tick| tick.place == Place::Github && tick.disabled.is_none())
        })
        .and_then(|row| github::target(row, &session.config))
        .map(|reference| {
            let checkout = github::checkout(session, &reference);
            (reference, checkout)
        });
    selection.preview_fresh = true;
    selection.delete = Some(Delete {
        title,
        case,
        ticks,
        cursor: 0,
        marked,
        keys,
        batch,
        github,
        name: TextInput::default(),
        worktree: None,
        worktree_path: String::new(),
        session: None,
        checkout_session: live.map(|(checkout, _)| checkout),
        asking: false,
        choice: 0,
        scroll: 0,
        seen: 0,
        layout: (0, 0, 0),
        branch: None,
        lazygit: None,
    });
}

/// Opens the popup on a branch of the repository `title` names.
pub(super) fn open_branch(
    session: &mut InventorySession,
    selection: &mut Selection,
    title: String,
    target: BranchDeletion,
) {
    if let Some(reason) = session.batch_blocked() {
        session.message = Some(reason.to_owned());
        return;
    }
    selection.preview_fresh = true;
    selection.delete = Some(Delete {
        title,
        case: if target.remote.is_some() {
            "remote"
        } else {
            "local"
        }
        .to_owned(),
        ticks: Vec::new(),
        cursor: 0,
        marked: false,
        keys: Vec::new(),
        batch: None,
        github: None,
        name: TextInput::default(),
        worktree: None,
        worktree_path: String::new(),
        session: None,
        checkout_session: None,
        asking: false,
        choice: 0,
        scroll: 0,
        seen: 0,
        layout: (0, 0, 0),
        branch: Some(target),
        lazygit: None,
    });
}

/// Opens the popup on the linked worktree `inspection` names, titled `title`, or says which
/// blocker refuses it.
pub(super) fn open_worktree(
    session: &mut InventorySession,
    selection: &mut Selection,
    title: String,
    inspection: RemovalInspection,
) {
    if let Some(reason) = session.batch_blocked() {
        session.message = Some(reason.to_owned());
        return;
    }
    if let Some(blocker) = inspection.blockers.first() {
        session.message = Some(format!("Delete unavailable: {}", escape(&blocker.message)));
        return;
    }
    let home = std::fs::canonicalize(&session.home).unwrap_or(session.home.clone());
    let worktree_path = home_relative(&inspection.path, &home);
    let primary = inspection.primary.as_deref();
    let beside = primary
        .and_then(Path::parent)
        .and_then(|parent| inspection.path.strip_prefix(parent).ok())
        .map_or_else(
            || worktree_path.clone(),
            |beside| escape(beside.to_string_lossy()),
        );
    let mut ticks = vec![Tick {
        ticked: true,
        ..tick(Place::Worktree, "Worktree", beside)
    }];
    let live = session
        .hosted
        .as_ref()
        .and_then(|hosted| hosted.as_ref().ok())
        .and_then(|hosted| hosted.get(&inspection.path))
        .cloned();
    if let Some(label) = &live {
        ticks.push(tick(Place::CloseSession, "Close session", escape(label)));
    }
    let case = primary.map_or_else(String::new, |primary| {
        format!(
            "worktree of {}",
            escape(
                primary
                    .file_name()
                    .unwrap_or(primary.as_os_str())
                    .to_string_lossy()
            )
        )
    });
    selection.preview_fresh = true;
    selection.delete = Some(Delete {
        title,
        case,
        ticks,
        cursor: 0,
        marked: false,
        keys: Vec::new(),
        batch: None,
        github: None,
        name: TextInput::default(),
        worktree: Some(inspection),
        worktree_path,
        session: live,
        checkout_session: None,
        asking: false,
        choice: 0,
        scroll: 0,
        seen: 0,
        layout: (0, 0, 0),
        branch: None,
        lazygit: None,
    });
}

/// Applies one key to the open popup. Returns the worktree removal to run once confirmed.
pub(super) fn key(
    session: &mut InventorySession,
    selection: &mut Selection,
    report: &InventoryReport,
    visible_rows: &[&model::InventoryRow],
    action: Option<Action>,
    key: KeyEvent,
    area: Rect,
) -> Option<Native> {
    let open = selection.delete.as_mut()?;
    // In the name field letters are text; Space, the arrows and paging keep their popup jobs.
    let action = if open.naming() && !open.asking && key.modifiers.is_empty() {
        match key.code {
            KeyCode::Char(' ') => Some(Action::Toggle),
            KeyCode::Up | KeyCode::BackTab => Some(Action::Up),
            KeyCode::Down | KeyCode::Tab => Some(Action::Down),
            KeyCode::PageUp => Some(Action::PageUp),
            KeyCode::PageDown => Some(Action::PageDown),
            _ => action,
        }
    } else {
        action
    };
    let (page, limit, readable) = measure(open, &session.home, area);
    // Rows seen at another layout say nothing about what the losses show now.
    let layout = (popup_body_width(area, WIDE_POPUP), page, limit);
    if std::mem::replace(&mut open.layout, layout) != layout {
        let scrolled = open.scroll > 0;
        open.scroll = 0;
        open.seen = 0;
        // The page key that finds the new layout only brings its top back; it counts nothing the
        // popup had not drawn yet.
        if scrolled && action == Some(Action::PageDown) {
            return None;
        }
    }
    match action {
        Some(Action::Cancel) if open.asking => {
            open.asking = false;
            open.scroll = 0;
            open.seen = 0;
        }
        Some(Action::Cancel) => {
            selection.delete = None;
            session.message = Some("Delete cancelled · nothing changed".to_owned());
        }
        Some(Action::Up) if open.asking => open.choice = open.choice.saturating_sub(1),
        Some(Action::Down) if open.asking => {
            open.choice = (open.choice + 1).min(open.choices().len() - 1);
        }
        Some(Action::Up) => open.cursor = open.cursor.saturating_sub(1),
        Some(Action::Down) => open.cursor = (open.cursor + 1).min(open.last()),
        Some(Action::PageUp) => open.scroll = open.scroll.saturating_sub(page),
        Some(Action::PageDown) => {
            open.scroll = open.scroll.saturating_add(page).min(limit);
            open.seen = open.seen.max(open.scroll);
        }
        Some(Action::Toggle) if open.asking => {}
        Some(Action::Toggle) => toggle(session, selection, report, visible_rows),
        Some(Action::Accept) if open.asking => match open.choices().get(open.choice) {
            Some(Choice::Delete) => {
                return confirm(session, selection, report, visible_rows, limit, readable);
            }
            Some(Choice::Lazygit) => open_lazygit(session, selection),
            None => {}
        },
        Some(Action::Accept) if !readable => session.message = Some(TOO_SMALL.to_owned()),
        Some(Action::Accept) => return accept(session, selection, report, visible_rows, false),
        None if open.asking => {
            if key.modifiers.is_empty() && key.code == KeyCode::Char('y') {
                return confirm(session, selection, report, visible_rows, limit, readable);
            }
            if key.modifiers.is_empty() && key.code == KeyCode::Char('g') {
                open_lazygit(session, selection);
            }
        }
        None if open.naming() => open.name.edit(key),
        _ => {}
    }
    None
}

/// Deletes once the question is answered with yes: every loss has been on screen and the popup
/// is large enough to show it.
fn confirm(
    session: &mut InventorySession,
    selection: &mut Selection,
    report: &InventoryReport,
    visible_rows: &[&model::InventoryRow],
    limit: u16,
    readable: bool,
) -> Option<Native> {
    let open = selection.delete.as_ref()?;
    if !readable {
        session.message = Some(TOO_SMALL.to_owned());
    } else if open.seen < limit {
        session.message = Some(format!(
            "Scroll through every loss before deleting · {}",
            session
                .bindings
                .keys(Mode::Popup, Action::PageDown)
                .join("/")
        ));
    } else {
        return accept(session, selection, report, visible_rows, true);
    }
    None
}

/// Starts lazygit in the checkout the question is about; the inventory checks everything again
/// when it returns.
fn open_lazygit(session: &mut InventorySession, selection: &Selection) {
    match selection
        .delete
        .as_ref()
        .and_then(|open| open.lazygit.as_ref())
    {
        Some((path, true)) => session.lazygit = Some(session.scanned_path(path)),
        Some((_, false)) => session.message = Some("lazygit not found on PATH".to_owned()),
        None => {}
    }
}

/// Reads again everything the popup inspected, after lazygit may have changed it. Nothing the
/// question showed or the user scrolled through carries over. The popup returns to its ticks when
/// nothing needs a yes any more, asks again with the new list otherwise, and closes with a line
/// when its worktree or branch is gone.
pub(super) fn recheck(
    session: &mut InventorySession,
    selection: &mut Selection,
    report: &InventoryReport,
    visible_rows: &[&model::InventoryRow],
) {
    let Some(open) = selection.delete.as_mut() else {
        return;
    };
    let gone = if let Some(previous) = open.branch.clone() {
        match branches::recount(&NativeGit, &previous) {
            Ok(mut now) => {
                now.commits.truncate(super::worktrees::SHOWN_COMMITS);
                open.branch = Some(now);
                None
            }
            Err(DeletionError::CheckedOut(path)) => Some(format!(
                "! Delete: {} is checked out in {}",
                escape(previous.listed()),
                home_relative(&path, &session.home)
            )),
            Err(DeletionError::Uncounted(reason)) => {
                Some(format!("Delete unavailable: {}", escape(reason)))
            }
        }
    } else if let Some(previous) = open.worktree.clone() {
        let now = worktrees::inspect_removal(
            &NativeGit,
            &Filesystem,
            &previous.path,
            previous.primary.as_deref(),
            previous.command.as_deref(),
        );
        match now.blockers.first() {
            Some(blocker) => Some(format!("Delete unavailable: {}", escape(&blocker.message))),
            None => {
                open.worktree = Some(now);
                None
            }
        }
    } else {
        if open.batch.is_some() {
            let action = if open.ticked(Place::Registration) {
                BatchAction::RemoveUnregister
            } else {
                BatchAction::Remove
            };
            open.batch = Some(freeze(session, report, visible_rows, &open.keys, action));
        }
        if let Some((reference, _)) = open.github.take() {
            let checkout = github::checkout(session, &reference);
            open.github = Some((reference, checkout));
        }
        None
    };
    if gone.is_some() {
        selection.delete = None;
        super::worktrees::reload(selection);
        session.message = gone;
        return;
    }
    open.asking = false;
    open.scroll = 0;
    open.seen = 0;
    let (asks, lost) = (open.needs_consent(), open.loses_work());
    // A blocked target may still hold work the losses do not list.
    let blocked = !open.naming()
        && open.ticked(Place::Checkout)
        && open
            .batch
            .iter()
            .flat_map(|batch| &batch.targets)
            .any(|target| target.blocked.is_some());
    let status = match (asks || blocked, lost) {
        (true, _) => "Checked again after lazygit",
        (false, true) => "Checked again after lazygit · only ignored files left",
        (false, false) => "Checked again after lazygit · no local losses left",
    };
    session.message = Some(match session.message.take() {
        Some(message) => format!("{message} · {status}"),
        None => status.to_owned(),
    });
    selection.preview_fresh = true;
    if asks {
        ask(selection);
    }
}

/// Opens the question about the losses.
fn ask(selection: &mut Selection) {
    if let Some(open) = selection.delete.as_mut() {
        open.asking = true;
        open.scroll = 0;
        open.seen = 0;
        open.lazygit = open
            .lazygit_path()
            .map(|path| (path, NativeTools.command_available("lazygit")));
        // The selection starts on lazygit, so a second Enter never deletes.
        open.choice = if open.lazygit.is_some() {
            0
        } else {
            open.choices().len()
        };
        // Keys typed before the question is drawn never answer it.
        selection.preview_fresh = true;
    }
}

fn toggle(
    session: &mut InventorySession,
    selection: &mut Selection,
    report: &InventoryReport,
    visible_rows: &[&model::InventoryRow],
) {
    let Some(open) = selection.delete.as_mut() else {
        return;
    };
    let Some(place) = open.ticks.get(open.cursor).map(|tick| tick.place) else {
        return;
    };
    if let Some(reason) = &open.ticks[open.cursor].disabled {
        session.message = Some(format!(
            "! {} unavailable: {reason}",
            open.ticks[open.cursor].label
        ));
        return;
    }
    if open.naming() && matches!(place, Place::Checkout | Place::Registration) {
        session.message = Some(
            "! Delete: deleting on GitHub removes the checkout and the registration too".to_owned(),
        );
        return;
    }
    let ticked = !open.ticked(place);
    for tick in &mut open.ticks {
        if tick.place == place
            || (ticked
                && place == Place::Github
                && matches!(tick.place, Place::Checkout | Place::Registration))
        {
            tick.ticked = ticked;
        }
    }
    // Registration decides whether the frozen removal unregisters too. A new freeze lists its
    // losses anew.
    let action = if open.ticked(Place::Registration) {
        BatchAction::RemoveUnregister
    } else {
        BatchAction::Remove
    };
    if open
        .batch
        .as_ref()
        .is_some_and(|batch| batch.action != action)
    {
        let batch = freeze(session, report, visible_rows, &open.keys, action);
        open.batch = Some(batch);
        open.seen = 0;
        open.scroll = 0;
    }
    open.cursor = open.cursor.min(open.last());
}

/// Runs what is ticked, asks first when it deletes work that needs a yes and `consented` is not
/// set, or says in the status line why not.
fn accept(
    session: &mut InventorySession,
    selection: &mut Selection,
    report: &InventoryReport,
    visible_rows: &[&model::InventoryRow],
    consented: bool,
) -> Option<Native> {
    let open = selection.delete.as_ref()?;
    let refuse = |reason: &str| Some(format!("! Delete: {reason}"));
    if open.branch.is_some() {
        if let Some(reason) = session.batch_blocked() {
            session.message = Some(reason.to_owned());
        } else if open.needs_consent() && !consented {
            ask(selection);
        } else {
            let open = selection.delete.take()?;
            super::worktrees::delete_branch(session, selection, open.branch?);
        }
        return None;
    }
    let single = open
        .batch
        .as_ref()
        .and_then(|batch| batch.targets.first())
        .filter(|_| !open.marked);
    // Close session goes with the place whose removal it follows.
    let (partner, name) = if open.worktree.is_some() {
        (Place::Worktree, "worktree")
    } else {
        (Place::Checkout, "checkout")
    };
    let refused = if !open.ticks.iter().any(|tick| tick.ticked) {
        refuse("nothing is ticked")
    } else if open.ticked(Place::CloseSession) && !open.ticked(partner) {
        refuse(&format!("Close session goes with the {name}"))
    } else if let Some(reason) = session.batch_blocked() {
        Some(reason.to_owned())
    } else if let Some((reference, checkout)) = open.github.as_ref().filter(|_| open.naming()) {
        if open.name.as_str() != reference.path {
            refuse("the typed name does not match yet")
        } else {
            match checkout {
                Some((_, Err(error))) => refuse(&format!(
                    "the checkout could not be checked · {}",
                    escape(error)
                )),
                _ => None,
            }
        }
    } else if open.ticked(Place::Checkout)
        && open.ticked(Place::Registration)
        && scanning(session, report)
    {
        Some(SCANNING.to_owned())
    } else {
        single
            .and_then(|target| target.blocked.as_ref())
            .filter(|_| open.ticked(Place::Checkout))
            .map(|reason| format!("Delete unavailable: {}", escape(reason)))
    };
    if refused.is_some() {
        session.message = refused;
        return None;
    }
    if open.needs_consent() && !consented {
        ask(selection);
        return None;
    }
    let open = selection.delete.take()?;
    let close = open
        .checkout_session
        .clone()
        .filter(|_| open.ticked(Place::CloseSession));
    if let Some((reference, checkout)) = open.github.clone().filter(|_| open.naming()) {
        let listed = match checkout {
            Some((_, Ok(losses))) => losses,
            _ => Vec::new(),
        };
        github::delete(session, selection, reference, close, listed);
        return None;
    }
    if let Some(inspection) = open
        .worktree
        .clone()
        .filter(|_| open.ticked(Place::Worktree))
    {
        let close = open
            .session
            .clone()
            .map(|label| (label, open.ticked(Place::CloseSession)));
        return Some(Native::Remove(inspection, close));
    }
    let batch = if open.ticked(Place::Checkout) {
        open.batch.map(|batch| Batch {
            acknowledged: consented,
            ..batch
        })
    } else {
        let names = short_names(&report.rows);
        let targets = open
            .keys
            .iter()
            .map(|key| {
                let hidden = !visible_rows.iter().any(|row| row.key == *key);
                match report.rows.iter().find(|row| row.key == *key) {
                    Some(row) => BatchTarget::freeze(
                        row,
                        names[&row.key].clone(),
                        hidden,
                        BatchAction::Unregister,
                        &session.config,
                    ),
                    None => unlisted_target(key.clone(), hidden, &session.home),
                }
            })
            .collect();
        Some(Batch::new(BatchAction::Unregister, targets))
    };
    if let Some(batch) = batch {
        session.close_after = close;
        start_batch(
            session,
            selection,
            Batch {
                previewed: true,
                ..batch
            },
        );
    }
    None
}

/// The ticks and the name field, the losses that scroll, and the lines of the question. While
/// the question is open the ticks and the name field give way to it.
fn sections(
    open: &Delete,
    home: &Path,
    width: u16,
) -> (Vec<Line<'static>>, Vec<Line<'static>>, Vec<Line<'static>>) {
    let columns = usize::from(width);
    let mark = |ticked: bool| if ticked { 'x' } else { ' ' };
    let mut top = open
        .ticks
        .iter()
        .enumerate()
        .filter(|_| !open.asking)
        .map(|(index, tick)| {
            choice_line(
                &format!("[{}] {}", mark(tick.ticked), tick.label),
                tick.disabled.as_ref().unwrap_or(&tick.hint),
                tick.disabled.is_none(),
                index == open.cursor,
                columns,
            )
        })
        .collect::<Vec<_>>();
    if let Some((reference, _)) = open
        .github
        .as_ref()
        .filter(|_| open.naming() && !open.asking)
    {
        top.push(Line::raw(format!(
            "Type {} to confirm",
            escape(&reference.path)
        )));
        top.push(github::text_line(&open.name, true, ""));
    }
    if let Some(target) = &open.branch {
        top.extend(exact_field_lines(
            "BRANCH",
            &escape(target.listed()),
            Style::default(),
            width,
        ));
        let count = target.count;
        if count > 0 {
            let commits = format!("{count} commit{}", if count == 1 { "" } else { "s" });
            top.extend(field_lines(
                "NOT MERGED",
                &if target.remote.is_some() {
                    format!("{commits} held by no other ref")
                } else {
                    format!("{commits} that no other branch holds")
                },
                warn(),
                width,
            ));
        }
    }
    let list = if let Some(target) = &open.branch {
        let more = target.count - target.commits.len();
        target
            .commits
            .iter()
            .map(escape)
            .chain((more > 0).then(|| format!("… and {more} more")))
            .flat_map(|line| field_lines("", &line, warn(), width))
            .collect()
    } else if open.ticked(Place::Worktree) {
        match &open.worktree {
            Some(inspection) if inspection.lossy() => losses_lines(
                vec![(
                    place_lines(&open.worktree_path, width),
                    removal_losses(inspection),
                )],
                width,
            ),
            _ => Vec::new(),
        }
    } else if open.marked {
        match &open.batch {
            Some(batch) if open.ticked(Place::Checkout) => preview_lines(batch, home, width),
            _ => Vec::new(),
        }
    } else {
        let target = open
            .batch
            .as_ref()
            .and_then(|batch| batch.targets.first())
            .filter(|_| open.ticked(Place::Checkout));
        let mut groups = Vec::new();
        if let Some((reference, _)) = open.github.as_ref().filter(|_| open.naming()) {
            groups.push((
                vec![Line::from(vec![
                    Span::raw(format!("  {} on GitHub, ", escape(&reference.path))),
                    Span::styled("permanently", tint(Color::Red)),
                ])],
                vec!["issues, pull requests and releases".to_owned()],
            ));
        }
        let mut lines = Vec::new();
        let path = |path: Option<&PathBuf>| {
            path.map_or_else(|| "no path".to_owned(), |path| home_relative(path, home))
        };
        match (open.github_checkout(), target) {
            (Some((found, Ok(losses))), _) if !losses.is_empty() => {
                groups.push((
                    place_lines(&path(Some(found)), width),
                    losses.iter().map(escape).collect(),
                ));
            }
            (Some((found, Err(error))), _) => groups.push((
                place_lines(&path(Some(found)), width),
                vec![format!("could not be checked: {}", escape(error))],
            )),
            (Some(_), _) => {}
            (None, Some(target)) if !open.naming() => match &target.blocked {
                Some(reason) => {
                    lines.push(Line::styled("BLOCKED", tint(Color::Red)));
                    lines.extend(path_first_lines(
                        &[path(target.path.as_ref()), escape(reason)],
                        width,
                    ));
                }
                None if !target.removal.losses.is_empty() => groups.push((
                    place_lines(&path(target.path.as_ref()), width),
                    target.removal.losses.iter().map(escape).collect(),
                )),
                None => {}
            },
            (None, _) => {}
        }
        if !groups.is_empty() {
            lines.splice(0..0, losses_lines(groups, width));
        }
        if let Some(target) = target {
            lines.extend(removal_notes(target, home, width));
        }
        lines
    };
    let bottom = if open.asking {
        open.choices()
            .into_iter()
            .enumerate()
            .map(|(index, choice)| {
                let (label, unavailable) = match (choice, &open.lazygit) {
                    (Choice::Lazygit, Some((_, false))) => {
                        ("g  Open lazygit", "lazygit not found on PATH")
                    }
                    (Choice::Lazygit, _) => ("g  Open lazygit", ""),
                    (Choice::Delete, _) => ("y  Delete anyway", ""),
                };
                choice_line(
                    label,
                    unavailable,
                    unavailable.is_empty(),
                    index == open.choice,
                    columns,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    (top, list, bottom)
}

/// The place that loses something, indented under `LOSSES`; a path that wraps continues under
/// its start.
fn place_lines(path: &str, width: u16) -> Vec<Line<'static>> {
    cell_chunks(path, usize::from(width).saturating_sub(2))
        .into_iter()
        .map(|chunk| Line::raw(format!("  {chunk}")))
        .collect()
}

/// `LOSSES`, then each place with what it loses, one loss per line; a loss that wraps continues
/// under its text.
fn losses_lines(places: Vec<(Vec<Line<'static>>, Vec<String>)>, width: u16) -> Vec<Line<'static>> {
    let mut lines = vec![Line::styled("LOSSES", warn())];
    for (place, losses) in places {
        lines.extend(place);
        for loss in losses {
            let chunks = column_chunks(&loss, usize::from(width).saturating_sub(6));
            lines.extend(chunks.into_iter().enumerate().map(|(index, chunk)| {
                let bullet = if index == 0 { "    - " } else { "      " };
                Line::styled(format!("{bullet}{chunk}"), warn())
            }));
        }
    }
    lines
}

/// The popup's regions; the losses between the ticks and the question's lines scroll, and the
/// row below them tells how much is left when they do not fit.
fn regions(
    area: Rect,
    top: &[Line<'static>],
    list: &[Line<'static>],
    bottom: usize,
) -> ([Rect; 4], Rect, Rect, Option<Rect>, Rect) {
    let wrapped = |lines: Vec<Line<'static>>| Paragraph::new(lines).wrap(Wrap { trim: false });
    let mut sizing = [top, list].concat();
    sizing.extend(std::iter::repeat_n(Line::default(), bottom));
    let regions = popup_regions(area, WIDE_POPUP, &wrapped(sizing));
    let content = regions[2];
    let top_height = (wrapped(top.to_vec()).line_count(content.width) as u16).min(content.height);
    let [top_area, list_area, bottom_area] = Layout::vertical([
        Constraint::Length(top_height),
        Constraint::Min(0),
        Constraint::Length(bottom as u16),
    ])
    .areas(content);
    let rows = wrapped(list.to_vec()).line_count(list_area.width);
    if rows > usize::from(list_area.height) && list_area.height > 1 {
        let [list_area, more] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(list_area);
        return (regions, top_area, list_area, Some(more), bottom_area);
    }
    (regions, top_area, list_area, None, bottom_area)
}

/// The rows of losses in view, how far they scroll, and whether the ticks, at least one row of
/// the losses and the question's lines are in view.
fn measure(open: &Delete, home: &Path, area: Rect) -> (u16, u16, bool) {
    let (top, list, bottom) = sections(open, home, popup_body_width(area, WIDE_POPUP));
    let ([_, _, content, _], top_area, list_area, _, bottom_area) =
        regions(area, &top, &list, bottom.len());
    let top_rows = Paragraph::new(top)
        .wrap(Wrap { trim: false })
        .line_count(content.width);
    let readable = usize::from(top_area.height) >= top_rows
        && usize::from(bottom_area.height) == bottom.len()
        && (list.is_empty() || list_area.height >= 1);
    let rows = Paragraph::new(list)
        .wrap(Wrap { trim: false })
        .line_count(list_area.width);
    // A list without a row in view shows nothing, so paging there never counts a loss as seen.
    let limit = rows
        .saturating_sub(usize::from(list_area.height))
        .min(usize::from(u16::MAX)) as u16;
    (list_area.height, limit, readable)
}

const TOO_SMALL: &str = "Delete unavailable: enlarge the terminal to show the whole popup";

pub(super) fn draw(
    frame: &mut ratatui::Frame<'_>,
    open: &Delete,
    session: &InventorySession,
    area: Rect,
) {
    let bindings = &session.bindings;
    let width = popup_body_width(area, WIDE_POPUP);
    let (top, list, bottom) = sections(open, &session.home, width);
    let ([popup, title, _, footer], top_area, list_area, more, bottom_area) =
        regions(area, &top, &list, bottom.len());
    let (_, limit, readable) = measure(open, &session.home, area);
    // A resize can leave the scroll behind the end of the list until the next key resets it.
    let scroll = open.scroll.min(limit);
    let below = Paragraph::new(list.clone())
        .wrap(Wrap { trim: false })
        .line_count(list_area.width)
        .saturating_sub(usize::from(scroll) + usize::from(list_area.height));
    frame.render_widget(Clear, popup);
    frame.render_widget(Block::bordered().border_style(focus()), popup);
    let heading = if open.branch.is_some() {
        "Delete branch"
    } else {
        "Delete"
    };
    frame.render_widget(
        bar(
            &format!("{heading} · {}", open.title),
            if open.asking {
                "loses local work"
            } else {
                &open.case
            },
            title.width,
        ),
        title,
    );
    frame.render_widget(Paragraph::new(top).wrap(Wrap { trim: false }), top_area);
    frame.render_widget(
        Paragraph::new(list)
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0)),
        list_area,
    );
    if let Some(more) = more.filter(|_| below > 0) {
        frame.render_widget(
            Paragraph::new(format!(
                "… {below} more line{} · {}{}",
                if below == 1 { "" } else { "s" },
                bindings.keys(Mode::Popup, Action::PageDown).join("/"),
                if open.asking {
                    " · y works once every loss is shown"
                } else {
                    ""
                }
            ))
            .style(warn()),
            more,
        );
    }
    frame.render_widget(Paragraph::new(bottom), bottom_area);
    let mode = open.view().mode();
    let cancel = first_key_hint(
        bindings,
        mode,
        Action::Cancel,
        if open.asking { "back" } else { "cancel" },
    );
    if !readable {
        frame.render_widget(
            Paragraph::new(format!(
                "Too small to choose here · enlarge the terminal · {cancel}"
            ))
            .style(warn()),
            footer,
        );
        return;
    }
    let hints = if open.asking {
        [
            format!("{} select", rows_hint(bindings, mode)),
            first_key_hint(bindings, mode, Action::Accept, "choose"),
            cancel,
        ]
    } else {
        let tick = if open.naming() {
            "Space tick".to_owned()
        } else if open.ticks.is_empty() {
            String::new()
        } else {
            first_key_hint(bindings, Mode::Popup, Action::Toggle, "tick")
        };
        [
            tick,
            first_key_hint(bindings, mode, Action::Accept, "delete"),
            cancel,
        ]
    };
    frame.render_widget(
        Paragraph::new(
            hints
                .into_iter()
                .filter(|hint| !hint.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        )
        .style(dim()),
        footer,
    );
}

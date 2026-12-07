//! The Session menu on `s`: create, show, rename, yank the label of and close the session of the
//! selected row's checkout, through the session service the `lager session` verbs use.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use super::github::{rejected_line, text_line};
use super::keys::{Action, Mode};
use super::text::TextInput;
use super::{
    InventorySession, POPUP, Selection, choice_line, dim, first_key_hint, model, popup_body_width,
    rows_hint, short_names,
};
use crate::application::ports::Desktop;
use crate::application::sessions::{self, Ensured};
use crate::infrastructure::desktop::NativeDesktop;
use crate::infrastructure::rex::Rex;
use crate::infrastructure::session_record::SessionFile;
use crate::presentation::escape;

/// A line of the Session menu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    Create,
    Show,
    Rename,
    Yank,
    Close,
}

impl Item {
    pub(super) const ALL: [Self; 5] = [
        Self::Create,
        Self::Show,
        Self::Rename,
        Self::Yank,
        Self::Close,
    ];

    /// The fixed key shown next to the line; Show is Enter.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Create => "c",
            Self::Show => "↵",
            Self::Rename => "m",
            Self::Yank => "y",
            Self::Close => "d",
        }
    }

    /// The letter that runs the line; Show runs on Enter alone.
    pub(super) fn letter(self) -> Option<char> {
        match self {
            Self::Show => None,
            item => item.key().chars().next(),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Create => "Create session",
            Self::Show => "Show session",
            Self::Rename => "Rename",
            Self::Yank => "Yank label",
            Self::Close => "Close session",
        }
    }

    /// The line's name in the palette, where it stands without the menu around it.
    pub(super) fn palette_label(self) -> &'static str {
        match self {
            Self::Rename => "Rename session",
            Self::Yank => "Yank session label",
            item => item.label(),
        }
    }
}

/// The open Session menu: its row and the selected line.
pub(super) struct Popup {
    key: model::RowKey,
    cursor: usize,
}

impl Popup {
    pub(super) fn is(&self, row: &model::InventoryRow) -> bool {
        row.key == self.key
    }
}

/// The rename dialog: the record key of the session, its label and the typed one.
pub(super) struct Rename {
    checkout: PathBuf,
    label: String,
    text: TextInput,
    rejected: Option<String>,
}

/// The record key of the row's checkout and the label of its session, when one is open.
fn target(
    session: &InventorySession,
    row: &model::InventoryRow,
) -> Result<(PathBuf, Option<String>), String> {
    if session.session_layout.is_none() {
        return Err(NO_SECTION.to_owned());
    }
    let path = model::working_tree(row).map_err(str::to_owned)?;
    let hosted = match &session.hosted {
        None => return Err("the session list has not answered yet".to_owned()),
        Some(Err(reason)) => return Err(reason.clone()),
        Some(Ok(hosted)) => hosted,
    };
    let checkout = crate::cli::session::key(path);
    let label = hosted.get(&checkout).cloned();
    Ok((checkout, label))
}

const NO_SECTION: &str = "no [session] section in the configuration";

/// Each line for `row`: the line's value on the right, or the reason it is refused.
pub(super) fn lines(
    session: &InventorySession,
    row: &model::InventoryRow,
) -> Vec<(Item, Result<String, String>)> {
    let target = target(session, row);
    let busy = || {
        if session.opening.is_some() {
            Err("a session is opening".to_owned())
        } else {
            Ok(String::new())
        }
    };
    Item::ALL
        .into_iter()
        .map(|item| {
            let line = match (&target, item) {
                (Err(reason), _) => Err(reason.clone()),
                (Ok((_, Some(_))), Item::Create) => Err("already open".to_owned()),
                (Ok((_, None)), Item::Create) => busy(),
                (Ok((_, None)), _) => Err("no session open".to_owned()),
                (Ok(_), Item::Show) => {
                    super::open_refused(session, Some(row)).map_or(Ok(String::new()), Err)
                }
                (Ok((_, Some(label))), Item::Yank) => Ok(escape(label)),
                (Ok(_), _) => busy(),
            };
            (item, line)
        })
        .collect()
}

/// Opens the Session menu on `row`, on its first line that applies; without `[session]` it
/// says why instead.
pub(super) fn open(
    session: &mut InventorySession,
    selection: &mut Selection,
    row: Option<&model::InventoryRow>,
) -> bool {
    if session.session_layout.is_none() {
        session.message = Some(format!("Session unavailable: {NO_SECTION}"));
        return false;
    }
    let Some(row) = row else {
        return false;
    };
    let cursor = lines(session, row)
        .iter()
        .position(|(_, line)| line.is_ok())
        .unwrap_or_default();
    selection.session = Some(Popup {
        key: row.key.clone(),
        cursor,
    });
    true
}

/// Runs `item` on `row` as its key in the Session menu does.
pub(super) fn run(
    session: &mut InventorySession,
    selection: &mut Selection,
    rows: &[model::InventoryRow],
    row: Option<&model::InventoryRow>,
    item: Item,
) {
    if let Some(row) = row
        && open(session, selection, Some(row))
    {
        choose(session, selection, rows, row, item);
        selection.session = None;
    }
}

/// Runs a line: a refused one says why and the menu stays.
fn choose(
    session: &mut InventorySession,
    selection: &mut Selection,
    rows: &[model::InventoryRow],
    row: &model::InventoryRow,
    item: Item,
) {
    if let Some((_, Err(reason))) = lines(session, row).into_iter().find(|(at, _)| *at == item) {
        session.message = Some(format!("{} unavailable: {reason}", item.label()));
        return;
    }
    let Ok((checkout, label)) = target(session, row) else {
        return;
    };
    selection.session = None;
    let label = label.unwrap_or_default();
    session.message = match item {
        Item::Show => {
            session.open_row_session(row);
            None
        }
        Item::Create => Some(create(session, row)),
        Item::Rename => {
            selection.session_rename = Some(Rename {
                checkout,
                text: TextInput::from(label.clone()),
                label,
                rejected: None,
            });
            None
        }
        Item::Yank => Some(match NativeDesktop.copy(std::ffi::OsStr::new(&label)) {
            Ok(()) => format!("Copied session label of {}", short_names(rows)[&row.key]),
            Err(reason) => format!("Copy unavailable: {}", escape(reason)),
        }),
        Item::Close => Some(
            match sessions::close(&Rex, &SessionFile, &checkout) {
                Ok(Some(recorded)) => Ok(format!("Closed session {}", escape(&recorded.label))),
                Ok(None) => Ok("Close session unavailable: no session open".to_owned()),
                Err(error) => Err(error),
            }
            .unwrap_or_else(|error| failure(session, "Close session", error)),
        ),
    };
    if matches!(item, Item::Create | Item::Close) {
        session.list_sessions();
    }
}

/// Creates the session of `row`'s checkout, as `lager session create` does.
fn create(session: &mut InventorySession, row: &model::InventoryRow) -> String {
    let (Some(layout), Ok(path)) = (session.session_layout.clone(), model::working_tree(row))
    else {
        return String::new();
    };
    let created = super::session_checkout(row.worktree_of(), path)()
        .map_err(|reason| format!("Create session unavailable: {}", escape(reason)))
        .map(|(checkout, label)| sessions::ensure(&Rex, &SessionFile, &checkout, &label, &layout));
    match created {
        Err(refused) => refused,
        Ok(Ok(Ensured::Created(recorded))) => {
            format!("Created session {}", escape(&recorded.label))
        }
        Ok(Ok(Ensured::Existing(recorded))) => {
            format!("Session {} already exists", escape(&recorded.label))
        }
        Ok(Err(error)) => failure(session, "Create session", error),
    }
}

/// The status line of a failed host call; a call that failed on a running host is a problem.
fn failure(session: &mut InventorySession, what: &str, error: sessions::SessionError) -> String {
    match session.host_error(error) {
        Ok(reason) => format!("{what} unavailable: {reason}"),
        Err(reason) => {
            let failed = format!("{what} failed: {reason}");
            session.problems.record("session", failed.clone());
            format!("! {failed}")
        }
    }
}

/// Applies one key to the open Session menu. Its letters are fixed; navigation, accept and
/// cancel come from the popup bindings.
pub(super) fn popup_key(
    session: &mut InventorySession,
    selection: &mut Selection,
    rows: &[model::InventoryRow],
    action: Option<Action>,
    key: KeyEvent,
) {
    let Some(popup) = selection.session.as_mut() else {
        return;
    };
    let Some(row) = rows.iter().find(|row| popup.is(row)) else {
        selection.session = None;
        return;
    };
    let cursor = popup.cursor;
    match action {
        Some(Action::Cancel) => selection.session = None,
        Some(Action::Up) => popup.cursor = cursor.saturating_sub(1),
        Some(Action::Down) => popup.cursor = (cursor + 1).min(Item::ALL.len() - 1),
        Some(Action::Accept) => choose(session, selection, rows, row, Item::ALL[cursor]),
        None => {
            if let KeyCode::Char(letter) = key.code
                && key.modifiers.is_empty()
                && let Some(item) = Item::ALL
                    .into_iter()
                    .find(|item| item.letter() == Some(letter))
            {
                choose(session, selection, rows, row, item);
            }
        }
        _ => {}
    }
}

/// Applies one key to the rename dialog.
pub(super) fn rename_key(
    session: &mut InventorySession,
    selection: &mut Selection,
    action: Option<Action>,
    key: KeyEvent,
) {
    let Some(dialog) = selection.session_rename.as_mut() else {
        return;
    };
    match action {
        Some(Action::Cancel) => {
            selection.session_rename = None;
            session.message = Some("Rename cancelled · nothing changed".to_owned());
        }
        Some(Action::Accept) => {
            let label = sessions::tidy(&dialog.text);
            if label.is_empty() {
                dialog.rejected = Some("a label needs a character".to_owned());
                return;
            }
            let Some(dialog) = selection.session_rename.take() else {
                return;
            };
            session.message = Some(
                match sessions::rename(&Rex, &SessionFile, &dialog.checkout, &label) {
                    Ok(Some(_)) => format!(
                        "Renamed session {} to {}",
                        escape(&dialog.label),
                        escape(&label)
                    ),
                    Ok(None) => "Rename unavailable: no session open".to_owned(),
                    Err(error) => failure(session, "Rename", error),
                },
            );
            session.list_sessions();
        }
        None => {
            dialog.text.edit(key);
            dialog.rejected = None;
        }
        _ => {}
    }
}

/// Draws the Session menu inside `area`: `Session · <name>` with open or closed on the right.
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
    let (body, state) = match row {
        None => (
            Paragraph::new("The row is unavailable or stale.").wrap(Wrap { trim: false }),
            "",
        ),
        Some(row) => (
            Paragraph::new(
                lines(session, row)
                    .into_iter()
                    .enumerate()
                    .map(|(index, (item, line))| {
                        let (hint, enabled) = match &line {
                            Ok(value) => (value.as_str(), true),
                            Err(reason) => (reason.as_str(), false),
                        };
                        choice_line(
                            &format!("{} {}", item.key(), item.label()),
                            hint,
                            enabled,
                            index == popup.cursor,
                            width,
                        )
                    })
                    .collect::<Vec<_>>(),
            ),
            match target(session, row) {
                Ok((_, Some(_))) => "open",
                Ok((_, None)) => "closed",
                Err(_) => "",
            },
        ),
    };
    let select = rows_hint(bindings, Mode::Popup);
    super::draw_titled_popup(
        frame,
        area,
        POPUP,
        [&format!("Session · {name}"), state],
        body,
        [
            if select.is_empty() {
                select
            } else {
                format!("{select} select")
            },
            first_key_hint(bindings, Mode::Popup, Action::Cancel, "close"),
        ]
        .into_iter()
        .filter(|hint| !hint.is_empty())
        .collect::<Vec<_>>()
        .join(" · "),
    );
}

/// Draws the rename dialog inside `area`.
pub(super) fn draw_rename(
    frame: &mut ratatui::Frame<'_>,
    dialog: &Rename,
    session: &InventorySession,
    area: Rect,
) {
    let bindings = &session.bindings;
    let mut lines = vec![
        Line::styled("label", dim()),
        text_line(&dialog.text, true, ""),
    ];
    lines.extend(rejected_line(&dialog.rejected));
    super::draw_popup_in(
        frame,
        area,
        POPUP,
        &format!("Rename session {}", escape(&dialog.label)),
        Paragraph::new(lines).wrap(Wrap { trim: false }),
        [
            first_key_hint(bindings, Mode::Input, Action::Accept, "rename"),
            first_key_hint(bindings, Mode::Input, Action::Cancel, "back"),
        ]
        .into_iter()
        .filter(|hint| !hint.is_empty())
        .collect::<Vec<_>>()
        .join(" · "),
    );
}

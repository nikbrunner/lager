//! Branch rules for one working tree: switching, creating and deleting branches, and the
//! remotes it names. A switch refuses while it could lose work; a delete counts what only the
//! branch holds when it is shown, and counts again before Git runs.

use std::path::{Path, PathBuf};

use crate::application::ports::{BranchGit, WorktreeGit};
use crate::application::worktrees::{self, Branch, BranchListing, Repository, WorktreeRecord};

/// Why a branch was not checked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutError {
    /// The local branch is checked out in the checkout already.
    Here(String),
    /// The checkout is not in Git's worktree list.
    Unlisted,
    /// The checkout's changes could not be read.
    ChangesUnknown(String),
    /// The checkout has modified or untracked files; ignored files are no changes.
    Changes { modified: usize, untracked: usize },
    /// The local branch is checked out in the working tree at `path`.
    Elsewhere { branch: String, path: PathBuf },
    /// Git's worktree list could not be read again.
    HeadUnknown(String),
    /// The checkout's HEAD is detached at `commit`, which no branch, tag or remote ref holds.
    Detached { commit: String },
    /// Whether a branch, tag or remote ref holds the detached HEAD at `commit` is unknown.
    Unproven { commit: String, error: String },
    /// Git's complaint.
    Failed(String),
}

/// The branch a check-out left in the checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckedOut {
    Local(String),
    /// A new local branch that tracks the remote-tracking branch it was made from.
    Tracking {
        local: String,
        remote_branch: String,
    },
}

/// Checks `branch` out in `checkout`, whose entry in Git's worktree list as last read is
/// `record`. A remote-tracking branch checks out its local branch, or a new local branch that
/// tracks it.
pub fn check_out<G: WorktreeGit + BranchGit>(
    git: &G,
    repository: &Repository,
    listing: &BranchListing,
    record: Option<&WorktreeRecord>,
    checkout: &Path,
    branch: &Branch,
) -> Result<CheckedOut, CheckOutError> {
    let held = listing.checked_out(branch);
    let local = branch
        .local
        .as_ref()
        .map_or(branch.name.as_str(), |local| local.name.as_str());
    if held == Some(checkout) {
        return Err(CheckOutError::Here(local.to_owned()));
    }
    let record = record.ok_or(CheckOutError::Unlisted)?;
    match worktrees::local_changes(git, record) {
        Some(Err(reason)) => return Err(CheckOutError::ChangesUnknown(reason)),
        Some(Ok(losses)) if losses.modified > 0 || losses.untracked > 0 => {
            return Err(CheckOutError::Changes {
                modified: losses.modified,
                untracked: losses.untracked,
            });
        }
        _ => {}
    }
    if let Some(path) = held {
        return Err(CheckOutError::Elsewhere {
            branch: local.to_owned(),
            path: path.to_owned(),
        });
    }
    detached_head(git, repository, checkout)?;
    match (&branch.remote, &branch.local) {
        (Some(remote), None) => {
            git.switch_tracking(checkout, &branch.name)
                .map_err(CheckOutError::Failed)?;
            Ok(CheckedOut::Tracking {
                local: at_remote(remote, &branch.name).to_owned(),
                remote_branch: branch.name.clone(),
            })
        }
        _ => {
            git.switch(checkout, local).map_err(CheckOutError::Failed)?;
            Ok(CheckedOut::Local(local.to_owned()))
        }
    }
}

/// Refuses a switch that would leave a detached HEAD no branch, tag or remote ref holds, as
/// Git reports the checkout now; Git keeps such a commit only in the reflog.
fn detached_head<G: WorktreeGit>(
    git: &G,
    repository: &Repository,
    checkout: &Path,
) -> Result<(), CheckOutError> {
    let entries = git
        .entries(&repository.primary)
        .map_err(|fault| CheckOutError::HeadUnknown(fault.error))?;
    let Some(head) = entries
        .iter()
        .find(|entry| entry.path == checkout && entry.branch.is_none())
        .and_then(|entry| entry.head.as_deref())
    else {
        return Ok(());
    };
    let commit = worktrees::short_id(head).to_owned();
    match git.protecting_ref(checkout, head) {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(CheckOutError::Detached { commit }),
        Err(error) => Err(CheckOutError::Unproven { commit, error }),
    }
}

/// Creates the branch `name` at the HEAD of `checkout`.
pub fn create<G: BranchGit>(git: &G, checkout: &Path, name: &str) -> Result<(), String> {
    git.create_branch(checkout, name)
}

/// A branch a delete confirms, with what only it holds as counted when it was shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchDeletion {
    /// The working tree Git runs in.
    pub checkout: PathBuf,
    /// The local branch, or the branch's name at the remote.
    pub name: String,
    pub remote: Option<String>,
    /// The commit the branch pointed at when counted. A local branch, or the remote-tracking
    /// branch, must still point there, and the remote must still have its branch there.
    pub commit: String,
    /// How many commits only this branch holds.
    pub count: usize,
    /// Those commits, the newest first, each as its short id and subject.
    pub commits: Vec<String>,
}

impl BranchDeletion {
    /// The branch as the branch tabs list it, such as `feat/x` or `origin/feat/x`.
    pub fn listed(&self) -> String {
        match &self.remote {
            Some(remote) => format!("{remote}/{}", self.name),
            None => self.name.clone(),
        }
    }
}

/// Why a branch cannot be deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeletionError {
    /// The local branch is checked out in the working tree at this path.
    CheckedOut(PathBuf),
    /// What only the branch holds could not be counted.
    Uncounted(String),
}

/// Counts what deleting `branch` from `checkout` loses.
pub fn deletion<G: WorktreeGit + BranchGit>(
    git: &G,
    checkout: &Path,
    branch: &Branch,
) -> Result<BranchDeletion, DeletionError> {
    if let Some(path) = &branch.checked_out {
        return Err(DeletionError::CheckedOut(path.clone()));
    }
    let name = match &branch.remote {
        Some(remote) => at_remote(remote, &branch.name),
        None => &branch.name,
    };
    let commit = match &branch.remote {
        Some(_) => branch.commit.clone(),
        None => local_tip(git, checkout, name).map_err(DeletionError::Uncounted)?,
    };
    let commits = held_alone(git, checkout, branch.remote.as_deref(), name, &commit)
        .map_err(DeletionError::Uncounted)?;
    Ok(BranchDeletion {
        checkout: checkout.to_owned(),
        name: name.to_owned(),
        remote: branch.remote.clone(),
        commit,
        count: commits.len(),
        commits,
    })
}

/// Counts what deleting the branch of `previous` loses as the branch is now, in the same working
/// tree.
pub fn recount<G: WorktreeGit + BranchGit>(
    git: &G,
    previous: &BranchDeletion,
) -> Result<BranchDeletion, DeletionError> {
    let BranchDeletion {
        checkout,
        name,
        remote,
        ..
    } = previous;
    if remote.is_none() {
        let held = format!("refs/heads/{name}");
        let entries = git
            .entries(checkout)
            .map_err(|fault| DeletionError::Uncounted(fault.error))?;
        if let Some(entry) = entries
            .iter()
            .find(|entry| entry.branch.as_deref() == Some(held.as_str()))
        {
            return Err(DeletionError::CheckedOut(entry.path.clone()));
        }
    }
    let tip = match remote {
        Some(remote) => format!("refs/remotes/{remote}/{name}"),
        None => format!("refs/heads/{name}"),
    };
    let commit = git
        .commit(checkout, &tip)
        .ok_or_else(|| DeletionError::Uncounted(format!("{} is gone", previous.listed())))?;
    let commits = held_alone(git, checkout, remote.as_deref(), name, &commit)
        .map_err(DeletionError::Uncounted)?;
    Ok(BranchDeletion {
        commit,
        count: commits.len(),
        commits,
        ..previous.clone()
    })
}

/// Why a confirmed delete did not delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteError {
    /// The branch moved, or holds more commits alone, since it was counted; nothing changed.
    Changed,
    /// Git's complaint.
    Failed(String),
}

/// Deletes the branch `deletion` counted, a local one with `-D`, since its losses were counted
/// and accepted. It stays when it moved or holds more commits alone since.
pub fn delete<G: WorktreeGit + BranchGit>(
    git: &G,
    deletion: &BranchDeletion,
) -> Result<(), DeleteError> {
    let BranchDeletion {
        checkout,
        name,
        remote,
        commit,
        count,
        ..
    } = deletion;
    let tip = match remote {
        Some(remote) => git.commit(checkout, &format!("refs/remotes/{remote}/{name}")),
        None => Some(local_tip(git, checkout, name).map_err(DeleteError::Failed)?),
    };
    let now =
        held_alone(git, checkout, remote.as_deref(), name, commit).map_err(DeleteError::Failed)?;
    if tip.as_ref() != Some(commit) || now.len() > *count {
        return Err(DeleteError::Changed);
    }
    match remote {
        Some(remote) => git.delete_remote_branch(checkout, remote, name, commit),
        None => git.delete_branch(checkout, name),
    }
    .map_err(DeleteError::Failed)
}

/// The branch's name at `remote`, such as `feat/x` for `origin/feat/x`.
fn at_remote<'a>(remote: &str, branch: &'a str) -> &'a str {
    branch.strip_prefix(&format!("{remote}/")).unwrap_or(branch)
}

/// The commit the local branch `name` points at now.
fn local_tip<G: WorktreeGit>(git: &G, checkout: &Path, name: &str) -> Result<String, String> {
    git.commit(checkout, &format!("refs/heads/{name}"))
        .ok_or_else(|| format!("{name} has no commit"))
}

/// The commits up to `commit` that only the branch `name`, at `remote` when given, holds.
fn held_alone<G: BranchGit>(
    git: &G,
    checkout: &Path,
    remote: Option<&str>,
    name: &str,
    commit: &str,
) -> Result<Vec<String>, String> {
    match remote {
        Some(remote) => git.remote_only_commits(checkout, remote, name, commit),
        None => git.unmerged_commits(checkout, name),
    }
}

/// The remotes of the working tree at `path` with their fetch URLs, origin first; a remote
/// whose URL Git cannot read is left out.
pub fn remote_urls<G: WorktreeGit + BranchGit>(
    git: &G,
    path: &Path,
) -> Result<Vec<(String, String)>, String> {
    let mut names = git.remotes(path)?;
    names.sort_by_key(|name| name != "origin");
    Ok(names
        .into_iter()
        .filter_map(|name| {
            let url = git.remote_url(path, &name).ok()?;
            Some((name, url))
        })
        .collect())
}

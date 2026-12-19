//! Worktree rules for one repository: listing, placement, creation and guarded removal.
//! Inspection is separate from execution, so a caller shows what an operation does before
//! it runs, and execution verifies again what was shown.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::application::git_dir;
use crate::application::ports::{
    PathKind, WorktreeCommandError, WorktreeFault, WorktreeFilesystem, WorktreeGit, WorktreeLosses,
};
use crate::domain::config::WorktreeTemplate;

/// A repository with a non-bare primary checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub primary: PathBuf,
    pub common_dir: PathBuf,
}

/// Makes `path` absolute against `cwd` and resolves `.` and `..` by name.
pub fn absolute(cwd: &Path, path: &Path) -> PathBuf {
    let mut absolute = PathBuf::new();
    for component in cwd.join(path).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                absolute.pop();
            }
            other => absolute.push(other),
        }
    }
    absolute
}

/// Resolves the repository a checkout path belongs to; a linked worktree resolves to its
/// primary. With `exact`, `path` has to be the root of a working tree.
pub fn resolve_repository<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    path: &Path,
    exact: bool,
) -> Result<Repository, String> {
    let location = git
        .locate(path)
        .map_err(|_| format!("not a Git checkout: {}", path.display()))?;
    if exact && filesystem.canonicalize(path)? != location.top_level {
        return Err(format!("not the root of a checkout: {}", path.display()));
    }
    let entries = git
        .entries(&location.top_level)
        .map_err(|fault| fault.error)?;
    match entries.first() {
        Some(primary) if !primary.bare => Ok(Repository {
            primary: filesystem.canonicalize(&primary.path)?,
            common_dir: location.common_dir,
        }),
        _ => Err(format!(
            "repository has no primary checkout: {}",
            path.display()
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeRecord {
    pub repository_identity: Option<String>,
    pub primary_path: PathBuf,
    pub path: PathBuf,
    pub is_primary: bool,
    /// Full local ref; `None` when HEAD is detached.
    pub branch: Option<String>,
    /// Full object ID; `None` on an unborn branch.
    pub head: Option<String>,
    pub locked: bool,
    pub lock_reason: Option<String>,
    pub prunable: bool,
    pub prune_reason: Option<String>,
}

/// Records sorted by path text; errors sorted by path text, then code. Any error means the records
/// are incomplete.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorktreeListing {
    pub worktrees: Vec<WorktreeRecord>,
    pub errors: Vec<WorktreeFault>,
}

/// Lists the primary and every linked worktree Git knows, wherever it sits.
pub fn list<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    repository: &Repository,
) -> WorktreeListing {
    let mut errors = git.metadata_faults(&repository.common_dir);
    let fault = |path: &Path, code, error| WorktreeFault {
        path: Some(path.to_path_buf()),
        code,
        error,
    };
    let identity = git
        .origin_identity(&repository.primary)
        .unwrap_or_else(|error| {
            errors.push(fault(
                &repository.primary,
                "git_failed",
                format!("origin: {error}"),
            ));
            None
        });
    let mut worktrees = Vec::new();
    match git.entries(&repository.primary) {
        Err(fault) => errors.push(fault),
        Ok(entries) => {
            for (index, entry) in entries.into_iter().enumerate() {
                if let Err(error) = filesystem.kind(&entry.path) {
                    errors.push(fault(&entry.path, "unreadable", error));
                }
                worktrees.push(WorktreeRecord {
                    repository_identity: identity.clone(),
                    primary_path: repository.primary.clone(),
                    path: entry.path,
                    is_primary: index == 0,
                    branch: entry.branch,
                    head: entry.head,
                    locked: entry.locked,
                    lock_reason: entry.lock_reason,
                    prunable: entry.prunable,
                    prune_reason: entry.prune_reason,
                });
            }
        }
    }
    // Byte order of the path text, which is the order a reader of the JSON strings sees.
    worktrees.sort_by(|left, right| left.path.as_os_str().cmp(right.path.as_os_str()));
    errors.sort_by_key(|fault| (fault.path.clone().map(PathBuf::into_os_string), fault.code));
    WorktreeListing { worktrees, errors }
}

/// The local state a removal of a listed working tree would delete; `None` for a prunable
/// entry, whose directory is absent.
pub fn local_changes<G: WorktreeGit>(
    git: &G,
    record: &WorktreeRecord,
) -> Option<Result<WorktreeLosses, String>> {
    (!record.prunable).then(|| git.local_state(&record.path).map(|state| state.losses))
}

/// What removing a listed linked worktree deletes from its Git directory, by name; `None`
/// for the primary checkout and a prunable entry.
pub fn named_state_of<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    record: &WorktreeRecord,
) -> Option<Result<Vec<String>, String>> {
    (!record.is_primary && !record.prunable).then(|| {
        let location = git.locate(&record.path)?;
        let shown = record.path.display().to_string();
        named_state(
            git,
            filesystem,
            &record.path,
            &location.git_dir,
            &shown,
            None,
        )
    })
}

/// The state in the linked Git directory `git_dir` of the worktree at `path` that its
/// removal deletes: entries beyond normal use, and the refs only this worktree sees.
fn named_state<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    path: &Path,
    git_dir: &Path,
    shown: &str,
    command: Option<&str>,
) -> Result<Vec<String>, String> {
    let entries = filesystem.entries(git_dir)?;
    let mut state = git_dir::losses(
        &entries,
        true,
        &git_dir.display().to_string(),
        &command.map_or_else(|| format!("git -C {shown}"), str::to_owned),
        |below| filesystem.holds(&git_dir.join(below)),
    );
    let refs = git
        .worktree_refs(path)
        .map_err(|error| format!("cannot read the refs of this worktree: {error}"))?;
    state.extend(
        refs.into_iter()
            .map(|name| format!("per-worktree ref {name}")),
    );
    Ok(state)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchChoice<'a> {
    /// A new branch named after the worktree.
    Named,
    New(&'a str),
    /// A local branch, or a remote-tracking branch such as `origin/feat/x`, which gets a new
    /// local branch that tracks it. A local branch of that name wins.
    Existing(&'a str),
    /// A remote-tracking branch such as `origin/feat/x`, never a local branch of that name.
    /// An existing local branch of the same name is checked out as `Existing` does.
    Remote(&'a str),
}

#[derive(Debug, Clone, Copy)]
pub struct AddRequest<'a> {
    /// The worktree's directory name. With an existing branch, `None` takes the last `/`
    /// segment of the local branch name.
    pub name: Option<&'a str>,
    pub branch: BranchChoice<'a>,
    /// The revision a new branch starts at; the primary's HEAD when absent.
    pub start: Option<&'a str>,
    /// An absolute destination that overrides the configured placement.
    pub path: Option<&'a Path>,
}

/// The configured `root` and `worktree_path`, with the HOME that `~` stands for.
#[derive(Debug, Clone, Copy)]
pub struct Placement<'a> {
    pub home: &'a Path,
    pub root: Option<&'a Path>,
    pub template: Option<&'a WorktreeTemplate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddError {
    /// The request itself is invalid.
    Usage(String),
    /// The repository or the destination does not allow it.
    Refused(String),
    /// The new branch would take the name of this existing local branch.
    BranchExists(String),
}

/// The remote-tracking branch a local branch follows, and how far apart the two are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    /// Such as `origin/feat/x`.
    pub name: String,
    /// Commits only on the local branch.
    pub ahead: usize,
    /// Commits only on the remote-tracking branch.
    pub behind: usize,
}

/// A validated creation: where it goes and which branch it checks out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddPlan {
    pub repository: Repository,
    /// The worktree's name: the requested one, or the one the branch gives.
    pub name: String,
    pub destination: PathBuf,
    pub branch: String,
    /// The commit a new branch starts at; `None` checks out the existing `branch`.
    pub start: Option<String>,
    /// The remote-tracking branch of `branch`. A new branch with an upstream is created from
    /// it and tracks it.
    pub upstream: Option<Upstream>,
}

impl AddPlan {
    pub fn tracks(&self) -> bool {
        self.start.is_some() && self.upstream.is_some()
    }
}

/// The worktree name a branch gives: its last `/` segment, which is no valid NAME for some
/// branches.
pub fn name_of_branch(branch: &str) -> &str {
    branch.rsplit('/').next().unwrap_or(branch)
}

/// Splits a remote-tracking branch such as `origin/feat/x` into its remote and the branch on
/// it. The longest remote name that fits wins, so `origin/fork/x` belongs to `origin/fork`
/// beside `origin`. A remote's `HEAD` is no branch.
fn split_remote<'a>(remotes: &'a [String], name: &'a str) -> Option<(&'a str, &'a str)> {
    remotes
        .iter()
        .filter_map(|remote| {
            name.strip_prefix(remote.as_str())?
                .strip_prefix('/')
                .filter(|branch| !branch.is_empty() && *branch != "HEAD")
                .map(|branch| (remote.as_str(), branch))
        })
        .max_by_key(|(remote, _)| remote.len())
}

fn valid_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
}

/// Checks what a creation request states on its own, before any repository is read.
pub fn check_request<G: WorktreeGit>(git: &G, request: &AddRequest<'_>) -> Result<(), String> {
    if request.name.is_some_and(|name| !valid_name(name)) {
        return Err(
            "NAME is one path component of letters, digits, `.`, `_` or `-`, starting with a letter or digit".to_owned(),
        );
    }
    let branch = match (request.branch, request.name) {
        (BranchChoice::Existing(_) | BranchChoice::Remote(_), _) if request.start.is_some() => {
            return Err("--start applies only to a new branch".to_owned());
        }
        (BranchChoice::Existing(_) | BranchChoice::Remote(_), _) => return Ok(()),
        (_, None) => return Err("NAME is required unless --branch is given".to_owned()),
        (BranchChoice::Named, Some(name)) => name,
        (BranchChoice::New(branch), Some(_)) => branch,
    };
    if !git.valid_branch_name(branch) {
        return Err(format!("invalid branch name: {branch}"));
    }
    Ok(())
}

/// Fetches each remote on its own, so one that fails does not stop the others. Returns the
/// remotes that failed, each with Git's reason. `quiet` drops Git's output.
pub fn fetch_remotes<G: WorktreeGit>(
    git: &G,
    repository: &Repository,
    quiet: bool,
) -> Result<Vec<(String, String)>, String> {
    let primary = &repository.primary;
    Ok(git
        .remotes(primary)?
        .into_iter()
        .filter_map(|remote| {
            git.fetch(primary, &remote, quiet)
                .err()
                .map(|reason| (remote, reason))
        })
        .collect())
}

/// The local branch of the same name as a remote-tracking branch, and how far apart the two are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalMatch {
    pub name: String,
    /// Commits only on the local branch, then commits only on the remote-tracking branch;
    /// `None` when Git could not count them.
    pub ahead_behind: Option<(usize, usize)>,
}

/// One local or remote-tracking branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// Such as `feat/x`, or `origin/feat/x` for a remote-tracking branch.
    pub name: String,
    /// The remote of a remote-tracking branch; `None` for a local branch.
    pub remote: Option<String>,
    pub commit: String,
    /// Committer date of the commit, in seconds since the Unix epoch.
    pub committed: i64,
    /// The working tree that has the local branch checked out. A remote-tracking branch stays
    /// `None`; callers use `BranchListing::checked_out`.
    pub checked_out: Option<PathBuf>,
    /// For a remote-tracking branch, the local branch of the same name.
    pub local: Option<LocalMatch>,
}

/// Every branch of a repository, the newest commit first in each list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchListing {
    pub local: Vec<Branch>,
    pub remote: Vec<Branch>,
}

impl BranchListing {
    /// The working tree that has the branch checked out. A remote-tracking branch resolves
    /// through the local branch of the same name.
    pub fn checked_out<'a>(&'a self, branch: &'a Branch) -> Option<&'a Path> {
        match &branch.local {
            None => branch.checked_out.as_deref(),
            Some(local) => self
                .local
                .iter()
                .find(|row| row.name == local.name)?
                .checked_out
                .as_deref(),
        }
    }
}

/// Lists the local and the remote-tracking branches with where each local branch is checked
/// out. Remote-tracking refs of no configured remote, and each remote's `HEAD`, are left out.
pub fn branches<G: WorktreeGit>(git: &G, repository: &Repository) -> Result<BranchListing, String> {
    let primary = &repository.primary;
    let entries = git.entries(primary).map_err(|fault| fault.error)?;
    let checked_out = |branch: &str| {
        let ref_name = format!("refs/heads/{branch}");
        entries
            .iter()
            .find(|entry| entry.branch.as_deref() == Some(ref_name.as_str()))
            .map(|entry| entry.path.clone())
    };
    let remotes = git.remotes(primary)?;
    let refs = git.branch_refs(primary)?;
    let mut listing = BranchListing::default();
    for reference in &refs {
        if let Some(name) = reference.name.strip_prefix("refs/heads/") {
            listing.local.push(Branch {
                name: name.to_owned(),
                remote: None,
                commit: reference.commit.clone(),
                committed: reference.committed,
                checked_out: checked_out(name),
                local: None,
            });
        }
    }
    for reference in &refs {
        let Some(name) = reference.name.strip_prefix("refs/remotes/") else {
            continue;
        };
        let Some((remote, branch)) = split_remote(&remotes, name) else {
            continue;
        };
        let local = listing
            .local
            .iter()
            .find(|local| local.name == branch)
            .map(|local| LocalMatch {
                name: local.name.clone(),
                ahead_behind: git.ahead_behind(primary, &local.name, name).ok(),
            });
        listing.remote.push(Branch {
            name: name.to_owned(),
            remote: Some(remote.to_owned()),
            commit: reference.commit.clone(),
            committed: reference.committed,
            checked_out: None,
            local,
        });
    }
    Ok(listing)
}

/// What a view of a repository's branches shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchState {
    pub listing: Result<BranchListing, String>,
    pub remotes: Result<Vec<String>, String>,
    /// When a fetch in any working tree of the repository last finished.
    pub last_fetch: Option<std::time::SystemTime>,
}

/// Reads the branches, the remotes and the time of the last fetch.
pub fn branch_state<G: WorktreeGit>(git: &G, repository: &Repository) -> BranchState {
    BranchState {
        listing: branches(git, repository),
        remotes: git.remotes(&repository.primary),
        last_fetch: git.last_fetch(&repository.common_dir),
    }
}

/// The branch an existing-branch request names.
enum Existing {
    /// A local branch, with the remote-tracking branch the request named.
    Local {
        branch: String,
        remote: Option<String>,
    },
    /// A remote-tracking branch without a local branch of the same name.
    Remote { branch: String, remote: String },
}

impl Existing {
    fn branch(&self) -> &str {
        match self {
            Self::Local { branch, .. } | Self::Remote { branch, .. } => branch,
        }
    }
}

/// Looks for the local branch `given` first unless `remote_only`, then for the
/// remote-tracking branch of that name.
fn resolve_existing<G: WorktreeGit>(
    git: &G,
    primary: &Path,
    given: &str,
    remote_only: bool,
) -> Result<Existing, String> {
    if !remote_only && git.branch_exists(primary, given)? {
        return Ok(Existing::Local {
            branch: given.to_owned(),
            remote: None,
        });
    }
    let remotes = git.remotes(primary)?;
    if let Some((_, branch)) = split_remote(&remotes, given)
        && git.remote_branch_exists(primary, given)?
    {
        let remote = given.to_owned();
        let branch = branch.to_owned();
        return Ok(if git.branch_exists(primary, &branch)? {
            Existing::Local {
                branch,
                remote: Some(remote),
            }
        } else {
            Existing::Remote { branch, remote }
        });
    }
    Err(if remote_only {
        format!("no remote branch named {given}")
    } else {
        format!("no local or remote branch named {given}")
    })
}

/// The remote-tracking branch a local branch follows, else the one of the same name on the
/// first remote that has it.
fn upstream_of<G: WorktreeGit>(
    git: &G,
    primary: &Path,
    branch: &str,
) -> Result<Option<String>, String> {
    if let Some(upstream) = git.upstream(primary, branch)? {
        return Ok(Some(upstream));
    }
    for remote in git.remotes(primary)? {
        let candidate = format!("{remote}/{branch}");
        if git.remote_branch_exists(primary, &candidate)? {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// Validates a creation without creating anything.
pub fn plan_add<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    repository: &Repository,
    request: &AddRequest<'_>,
    placement: &Placement<'_>,
) -> Result<AddPlan, AddError> {
    let refused = AddError::Refused;
    check_request(git, request).map_err(AddError::Usage)?;
    let primary = &repository.primary;
    let (existing, given) = match request.branch {
        BranchChoice::Existing(given) => (
            Some(resolve_existing(git, primary, given, false).map_err(refused)?),
            given,
        ),
        BranchChoice::Remote(given) => (
            Some(resolve_existing(git, primary, given, true).map_err(refused)?),
            given,
        ),
        BranchChoice::Named | BranchChoice::New(_) => (None, ""),
    };
    let name = match (request.name, &existing) {
        (Some(name), _) => name.to_owned(),
        (None, Some(existing)) => {
            let segment = name_of_branch(existing.branch());
            if !valid_name(segment) {
                return Err(AddError::Usage(format!(
                    "branch {given} gives no valid NAME; pass NAME"
                )));
            }
            segment.to_owned()
        }
        (None, None) => {
            return Err(AddError::Usage(
                "NAME is required unless --branch is given".to_owned(),
            ));
        }
    };
    let destination = match (request.path, placement.template) {
        (Some(path), _) => path.to_path_buf(),
        (None, None) => derived(primary, &name),
        (None, Some(template)) => {
            let relative = if template.uses_relative() {
                let canonical = |path: &Path| filesystem.canonicalize(path).ok();
                let relative = placement
                    .root
                    .and_then(canonical)
                    .and_then(|root| primary.strip_prefix(root).ok().map(Path::to_path_buf))
                    .filter(|relative| !relative.as_os_str().is_empty())
                    .ok_or_else(|| {
                        AddError::Usage(format!(
                            "{} is outside the configured root; a worktree_path with {{relative}} needs --path here",
                            primary.display()
                        ))
                    })?;
                Some(relative)
            } else {
                None
            };
            template
                .expand(placement.home, primary, relative.as_deref(), &name)
                .ok_or_else(|| {
                    AddError::Usage(format!(
                        "{} has no parent directory or folder name for worktree_path; pass --path",
                        primary.display()
                    ))
                })?
        }
    };
    let (branch, start, upstream) = match (request.branch, existing) {
        (_, Some(existing)) => {
            let branch = existing.branch().to_owned();
            match existing {
                Existing::Local { remote, .. } => {
                    let ref_name = format!("refs/heads/{branch}");
                    let entries = git.entries(primary).map_err(|fault| refused(fault.error))?;
                    if let Some(entry) = entries
                        .iter()
                        .find(|entry| entry.branch.as_deref() == Some(ref_name.as_str()))
                    {
                        return Err(refused(format!(
                            "{branch} is checked out in {}",
                            entry.path.display()
                        )));
                    }
                    let remote = match remote {
                        Some(remote) => Some(remote),
                        None => upstream_of(git, primary, &branch).map_err(refused)?,
                    };
                    let upstream = remote
                        .map(|name| {
                            let (ahead, behind) = git.ahead_behind(primary, &branch, &name)?;
                            Ok(Upstream {
                                name,
                                ahead,
                                behind,
                            })
                        })
                        .transpose()
                        .map_err(refused)?;
                    (branch, None, upstream)
                }
                Existing::Remote { remote, .. } => {
                    let commit = git
                        .commit(primary, &format!("refs/remotes/{remote}"))
                        .ok_or_else(|| refused(format!("{remote} names no commit")))?;
                    let upstream = Upstream {
                        name: remote,
                        ahead: 0,
                        behind: 0,
                    };
                    (branch, Some(commit), Some(upstream))
                }
            }
        }
        (choice, _) => {
            let branch = match choice {
                BranchChoice::New(branch) => branch,
                _ => &name,
            };
            if git.branch_exists(primary, branch).map_err(refused)? {
                return Err(AddError::BranchExists(branch.to_owned()));
            }
            let start = match request.start {
                Some(revision) => git.commit(primary, revision).ok_or_else(|| {
                    refused(format!("--start does not name a local commit: {revision}"))
                })?,
                None => git.commit(primary, "HEAD").ok_or_else(|| {
                    refused("the primary checkout has no commit to branch from".to_owned())
                })?,
            };
            (branch.to_owned(), Some(start), None)
        }
    };
    validate_destination(git, filesystem, primary, &destination).map_err(refused)?;
    Ok(AddPlan {
        repository: repository.clone(),
        name,
        destination,
        branch,
        start,
        upstream,
    })
}

/// `<checkout>.worktrees/<name>`.
fn derived(checkout: &Path, name: &str) -> PathBuf {
    let mut container = OsString::from(checkout);
    container.push(".worktrees");
    PathBuf::from(container).join(name)
}

/// A destination is a missing path whose existing ancestors are plain directories outside
/// every checkout and Git directory.
fn validate_destination<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    primary: &Path,
    destination: &Path,
) -> Result<(), String> {
    if destination
        .components()
        .any(|component| component.as_os_str() == ".git")
    {
        return Err(format!(
            "destination is inside Git metadata: {}",
            destination.display()
        ));
    }
    if filesystem.kind(destination)? != PathKind::Missing {
        return Err(format!("destination exists: {}", destination.display()));
    }
    let mut ancestors = destination.ancestors().skip(1).collect::<Vec<_>>();
    ancestors.reverse();
    for ancestor in ancestors {
        let shown = ancestor.display();
        match filesystem.kind(ancestor)? {
            PathKind::Missing => break,
            PathKind::Symlink => {
                return Err(format!("destination has a symlink ancestor: {shown}"));
            }
            PathKind::Other => {
                return Err(format!("destination ancestor is not a directory: {shown}"));
            }
            PathKind::Directory => {
                if filesystem.kind(&ancestor.join(".git"))? != PathKind::Missing {
                    return Err(format!("destination is inside the checkout {shown}"));
                }
                if filesystem.kind(&ancestor.join("HEAD"))? != PathKind::Missing
                    && filesystem.kind(&ancestor.join("objects"))? == PathKind::Directory
                {
                    return Err(format!("destination is inside Git metadata: {shown}"));
                }
            }
        }
    }
    let entries = git.entries(primary).map_err(|fault| fault.error)?;
    if entries.iter().any(|entry| entry.path == destination) {
        return Err(format!(
            "destination is still registered as a worktree: {}; clear it with: git -C {} worktree prune",
            destination.display(),
            primary.display()
        ));
    }
    Ok(())
}

/// A creation that did not finish. Nothing is rolled back; `remaining` names what is left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddFailure {
    pub message: String,
    pub cancelled: bool,
    pub remaining: Vec<String>,
}

/// Creates the planned worktree through `git worktree add`. The destination is validated
/// again first; missing parent directories are created only after that.
pub fn add<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    plan: &AddPlan,
) -> Result<(), AddFailure> {
    let primary = &plan.repository.primary;
    let failure = |message, cancelled, remaining| AddFailure {
        message,
        cancelled,
        remaining,
    };
    validate_destination(git, filesystem, primary, &plan.destination)
        .map_err(|error| failure(error, false, Vec::new()))?;
    let mut created = plan
        .destination
        .ancestors()
        .skip(1)
        .take_while(|ancestor| filesystem.kind(ancestor) == Ok(PathKind::Missing))
        .collect::<Vec<_>>();
    created.reverse();
    let remaining = || {
        let mut remaining = created
            .iter()
            .copied()
            .chain([plan.destination.as_path()])
            .filter(|path| filesystem.kind(path) != Ok(PathKind::Missing))
            .map(|path| format!("directory {}", path.display()))
            .collect::<Vec<_>>();
        if plan.start.is_some() && git.branch_exists(primary, &plan.branch) != Ok(false) {
            remaining.push(format!("branch {}", plan.branch));
        }
        if git.entries(primary).map_or(true, |entries| {
            entries.iter().any(|entry| entry.path == plan.destination)
        }) {
            remaining.push(format!(
                "worktree metadata for {}",
                plan.destination.display()
            ));
        }
        remaining
    };
    if let Some(parent) = plan.destination.parent() {
        filesystem.create_dir_all(parent).map_err(|error| {
            failure(
                format!("could not create {}: {error}", parent.display()),
                false,
                remaining(),
            )
        })?;
    }
    match &plan.upstream {
        Some(upstream) if plan.tracks() => {
            git.add_tracking(primary, &plan.destination, &plan.branch, &upstream.name)
        }
        _ => git.add(
            primary,
            &plan.destination,
            &plan.branch,
            plan.start.as_deref(),
        ),
    }
    .map_err(|error| failure(error.message, error.cancelled, remaining()))
}

/// A reason a removal does not run. `--force` waives none of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocker {
    pub message: String,
    /// The native Git command that resolves it.
    pub hint: Option<String>,
}

/// One linked worktree as the removal guards saw it. A confirmation binds to this value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemovalInspection {
    /// The exact path; canonical once it is known to exist.
    pub path: PathBuf,
    pub primary: Option<PathBuf>,
    /// Full `refs/heads/` ref of the checked-out branch, which the removal keeps; `None`
    /// when HEAD is detached or names any other ref.
    pub branch: Option<String>,
    pub head: Option<String>,
    /// The shared ref that keeps the HEAD commit when no branch is checked out.
    pub protected_by: Option<String>,
    /// Commits on the branch that no remote ref holds.
    pub unpushed: Option<usize>,
    pub losses: WorktreeLosses,
    /// State in the worktree's Git directory that the removal deletes, by name.
    pub git_state: Vec<String>,
    /// The Git command its hints name, such as `git`, for a caller that shows the worktree
    /// itself; `git -C PATH` when absent.
    pub command: Option<String>,
    pub blockers: Vec<Blocker>,
    /// Identity of the worktree directory, its Git directory and the common directory.
    ownership: String,
}

impl RemovalInspection {
    /// True when the removal deletes local state.
    pub fn lossy(&self) -> bool {
        !self.losses.is_empty() || !self.git_state.is_empty()
    }

    /// True when the removal deletes work that needs a yes: modified or untracked files, or
    /// named Git state. Ignored files alone need none.
    pub fn needs_consent(&self) -> bool {
        self.losses.modified > 0 || self.losses.untracked > 0 || !self.git_state.is_empty()
    }

    /// True when the only obstacle is local state that `--force` accepts.
    pub fn force_helps(&self) -> bool {
        self.blockers.is_empty() && self.needs_consent()
    }
}

pub fn short_id(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

/// Runs every removal guard on one exact path and changes nothing. `context` is a checkout
/// of the repository expected to own the path; it names the owner of an absent path.
/// `command` replaces `git -C PATH` in the hints.
pub fn inspect_removal<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    path: &Path,
    context: Option<&Path>,
    command: Option<&str>,
) -> RemovalInspection {
    let mut inspection = RemovalInspection {
        path: path.to_path_buf(),
        command: command.map(str::to_owned),
        ..RemovalInspection::default()
    };
    if let Err(blocker) = inspect(git, filesystem, context, &mut inspection) {
        inspection.blockers.push(blocker);
    }
    inspection
}

fn blocker(message: String, hint: Option<String>) -> Blocker {
    Blocker { message, hint }
}

fn inspect<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    context: Option<&Path>,
    inspection: &mut RemovalInspection,
) -> Result<(), Blocker> {
    let requested = inspection.path.clone();
    let shown = requested.display().to_string();
    let plain = |message: String| blocker(message, None);
    match filesystem
        .kind(&requested)
        .map_err(|error| plain(format!("cannot read {shown}: {error}")))?
    {
        PathKind::Directory => {}
        PathKind::Missing => return Err(absent(git, filesystem, context, &requested)),
        PathKind::Symlink => return Err(plain(format!("{shown} is a symlink, not a worktree"))),
        PathKind::Other => return Err(plain(format!("{shown} is not a Git worktree"))),
    }
    let path = filesystem
        .canonicalize(&requested)
        .map_err(|error| plain(format!("cannot read {shown}: {error}")))?;
    let location = git
        .locate(&path)
        .map_err(|_| plain(format!("{shown} is not a Git worktree")))?;
    if location.top_level != path {
        return Err(plain(format!(
            "{shown} is inside the worktree {}, not a worktree itself",
            location.top_level.display()
        )));
    }
    let entries = git
        .entries(&path)
        .map_err(|fault| plain(format!("cannot list worktrees: {}", fault.error)))?;
    let primary = entries.first().map(|entry| entry.path.clone());
    inspection.path = path.clone();
    inspection.primary = primary.clone();
    let primary = primary.unwrap_or_default();
    if location.git_dir == location.common_dir {
        let identity = git.origin_identity(&path).ok().flatten();
        return Err(blocker(
            format!("{shown} is the primary checkout, not a linked worktree"),
            identity.map(|identity| format!("lager remove {identity}")),
        ));
    }
    // Both directions: the worktree names its Git directory under the common directory, and
    // that Git directory names this exact worktree back.
    let entry = entries
        .iter()
        .skip(1)
        .find(|entry| filesystem.canonicalize(&entry.path).as_ref() == Ok(&path))
        .filter(|_| location.git_dir.parent() == Some(&location.common_dir.join("worktrees")))
        .filter(|_| git.linked_path(&location.git_dir).as_ref() == Ok(&path))
        .ok_or_else(|| {
            // No repair command: it would bind the path to whatever its `.git` file names.
            plain(format!(
                "{shown} and the Git directory its .git file names, {}, do not name each other",
                location.git_dir.display()
            ))
        })?;
    let identity = |directory: &Path| {
        filesystem
            .identity(directory)
            .map_err(|error| plain(format!("cannot read {}: {error}", directory.display())))
    };
    inspection.ownership = format!(
        "{} {} {}",
        identity(&path)?,
        identity(&location.git_dir)?,
        location.common_dir.display()
    );
    // Only a local branch outlives the worktree; any other ref HEAD names keeps nothing.
    inspection.branch = entry
        .branch
        .clone()
        .filter(|branch| branch.starts_with("refs/heads/"));
    inspection.head = entry.head.clone();
    let blockers = &mut inspection.blockers;
    if entry.locked {
        blockers.push(blocker(
            match &entry.lock_reason {
                Some(reason) if !reason.is_empty() => format!("worktree is locked: {reason}"),
                _ => "worktree is locked".to_owned(),
            },
            Some(format!(
                "git -C {} worktree unlock {shown}",
                primary.display()
            )),
        ));
    }
    match (&inspection.branch, &entry.head) {
        (Some(branch), _) => inspection.unpushed = git.unpushed(&primary, branch),
        (None, Some(head)) => match git.protecting_ref(&primary, head) {
            Ok(Some(protecting)) => inspection.protected_by = Some(protecting),
            proof => {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| valid_name(name))
                    .unwrap_or(short_id(head));
                blockers.push(blocker(
                    match proof {
                        Err(error) => format!(
                            "cannot prove that detached HEAD {} is kept by a branch, tag or remote ref: {error}",
                            short_id(head)
                        ),
                        _ => format!(
                            "detached HEAD {} is not reachable from a branch, tag or remote ref",
                            short_id(head)
                        ),
                    },
                    Some(format!(
                        "keep the commit first: git -C {shown} branch keep-{name}"
                    )),
                ));
            }
        },
        (None, None) => blockers.push(plain("HEAD is unknown".to_owned())),
    }
    match git.populated_submodules(&path) {
        Err(error) => blockers.push(plain(format!("submodule state is unknown: {error}"))),
        Ok(populated) => {
            let modules = location.git_dir.join("modules");
            if populated.is_empty() && filesystem.kind(&modules) != Ok(PathKind::Missing) {
                blockers.push(plain(format!(
                    "Git keeps submodule repositories of this worktree in {}",
                    modules.display()
                )));
            }
            for submodule in populated {
                blockers.push(blocker(
                    format!("initialized submodule {submodule}"),
                    Some(format!("git -C {shown} submodule deinit {submodule}")),
                ));
            }
        }
    }
    // Git keeps the changes it set aside for a rebase, merge or checkout only in these files.
    for (file, holder, hint) in [
        (
            "rebase-merge/autostash",
            "a stopped rebase",
            format!("git -C {shown} rebase --abort"),
        ),
        (
            "rebase-apply/autostash",
            "a stopped rebase",
            format!("git -C {shown} rebase --abort"),
        ),
        (
            "MERGE_AUTOSTASH",
            "a stopped merge",
            format!("git -C {shown} merge --abort"),
        ),
        (
            "CHECKOUT_AUTOSTASH_HEAD",
            "an interrupted checkout",
            format!(
                "apply the commit that file names, then delete the file: git -C {shown} stash apply COMMIT"
            ),
        ),
    ] {
        let autostash = location.git_dir.join(file);
        if filesystem.kind(&autostash) != Ok(PathKind::Missing) {
            blockers.push(blocker(
                format!("{holder} holds an autostash in {}", autostash.display()),
                Some(hint),
            ));
        }
    }
    // The canonical path, so a second inspection from the confirmed path names the same.
    match named_state(
        git,
        filesystem,
        &path,
        &location.git_dir,
        &path.display().to_string(),
        inspection.command.as_deref(),
    ) {
        Ok(state) => inspection.git_state = state,
        Err(error) => blockers.push(plain(error)),
    }
    match git.local_state(&path) {
        Ok(state) => {
            inspection.losses = state.losses;
            for repository in state.nested_repositories {
                blockers.push(plain(format!("nested repository {repository}")));
            }
        }
        Err(error) => blockers.push(plain(format!("local state is unknown: {error}"))),
    }
    Ok(())
}

fn absent<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    context: Option<&Path>,
    path: &Path,
) -> Blocker {
    let resolved = path
        .parent()
        .zip(path.file_name())
        .and_then(|(parent, name)| Some(filesystem.canonicalize(parent).ok()?.join(name)));
    let listed = context
        .and_then(|context| git.entries(context).ok())
        .and_then(|entries| {
            let primary = entries.first()?.path.clone();
            entries
                .into_iter()
                .skip(1)
                .find(|entry| entry.path == path || Some(&entry.path) == resolved.as_ref())
                .map(|entry| (primary, entry.prunable))
        });
    match listed {
        Some((primary, prunable)) => blocker(
            format!(
                "path is absent; Git still lists this worktree{}",
                if prunable { " as prunable" } else { "" }
            ),
            Some(format!("git -C {} worktree prune", primary.display())),
        ),
        None => blocker(
            format!("path is absent: {}", path.display()),
            Some("if Git still lists it, run inside its repository: git worktree prune".to_owned()),
        ),
    }
}

/// What a removal that Git did not finish left behind, read after it returned.
pub fn removal_remains<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    confirmed: &RemovalInspection,
) -> Vec<String> {
    let path = &confirmed.path;
    let mut remaining = Vec::new();
    if filesystem.kind(path) != Ok(PathKind::Missing) {
        remaining.push(format!("directory {}", path.display()));
    }
    let listed = confirmed
        .primary
        .as_deref()
        .map(|primary| git.entries(primary));
    if !matches!(&listed, Some(Ok(entries)) if entries.iter().all(|entry| entry.path != *path)) {
        remaining.push(format!("worktree metadata for {}", path.display()));
    }
    remaining
}

/// Why a confirmed removal did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoveError {
    /// The worktree no longer is what was confirmed; nothing was removed.
    Stale,
    Blocked(Vec<Blocker>),
    /// Local state would be lost and was not accepted.
    Losses,
    Failed(WorktreeCommandError),
}

/// Removes the confirmed worktree through `git worktree remove` and keeps its branch.
/// Every guard runs again first, and the result has to equal `confirmed`. Git gets
/// `--force` only when `accept_losses` is set and the inspection lists losses that need a yes.
pub fn remove<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    confirmed: &RemovalInspection,
    accept_losses: bool,
    context: Option<&Path>,
) -> Result<(), RemoveError> {
    remove_with(git, filesystem, confirmed, accept_losses, context, false)
}

/// `remove` with Git run without a terminal, for a caller that draws on it.
pub fn remove_unattended<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    confirmed: &RemovalInspection,
    accept_losses: bool,
    context: Option<&Path>,
) -> Result<(), RemoveError> {
    remove_with(git, filesystem, confirmed, accept_losses, context, true)
}

fn remove_with<G: WorktreeGit, F: WorktreeFilesystem>(
    git: &G,
    filesystem: &F,
    confirmed: &RemovalInspection,
    accept_losses: bool,
    context: Option<&Path>,
    unattended: bool,
) -> Result<(), RemoveError> {
    let current = inspect_removal(
        git,
        filesystem,
        &confirmed.path,
        context,
        confirmed.command.as_deref(),
    );
    if current != *confirmed {
        return Err(RemoveError::Stale);
    }
    if !current.blockers.is_empty() {
        return Err(RemoveError::Blocked(current.blockers));
    }
    let consent = current.needs_consent();
    if consent && !accept_losses {
        return Err(RemoveError::Losses);
    }
    let primary = current.primary.as_deref().ok_or(RemoveError::Stale)?;
    if unattended {
        git.remove_unattended(primary, &current.path, consent)
    } else {
        git.remove(primary, &current.path, consent)
    }
    .map_err(RemoveError::Failed)
}

#[cfg(test)]
mod tests {
    use super::{name_of_branch, valid_name};

    #[test]
    fn a_branch_names_its_worktree_by_the_last_segment() {
        for (branch, name) in [
            ("feature/login", "login"),
            ("CP-244-sign-in-page", "CP-244-sign-in-page"),
            ("plain", "plain"),
            ("chore/deps/bump", "bump"),
        ] {
            assert_eq!(name_of_branch(branch), name);
            assert!(valid_name(name), "{name}");
        }
    }
}

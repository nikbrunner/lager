use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Component, Path};
use std::process::{Command, ExitStatus, Stdio};

use rustix::fd::OwnedFd;
use rustix::fs::{AtFlags, Dir, Mode, OFlags, mkdirat, openat, unlinkat};

use crate::application::git_dir;
use crate::application::ports::{
    BranchGit, BranchRef, GitClient, GitInit, GitRemoval, GitState, WorktreeCommandError,
    WorktreeEntry, WorktreeFault, WorktreeGit, WorktreeLocation, WorktreeState,
};
use crate::domain::repository::normalize_remote;
use crate::domain::state::LocalState;

#[derive(Debug, Default, Clone, Copy)]
pub struct NativeGit;

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("unsafe clone destination {path}: {message}")]
    UnsafePath { path: String, message: String },
    #[error("could not prepare Git directory {path}: {source}")]
    Parent {
        path: String,
        source: std::io::Error,
    },
    #[error("could not start git: {0}")]
    Start(#[source] std::io::Error),
    #[error("git exited with {}", super::exit_status::describe(.0))]
    Failed(ExitStatus),
    #[error("git failed and its fresh destination could not be safely cleaned: {0}")]
    Cleanup(#[source] std::io::Error),
}

// Preserve the native status even when cleanup replaces the public error variant.
#[derive(Debug, thiserror::Error)]
#[error("{source}")]
struct CloneCleanupError {
    status: ExitStatus,
    #[source]
    source: std::io::Error,
}

pub fn clone_repository(
    url: &str,
    home: &Path,
    root: &Path,
    destination: &Path,
) -> Result<(), GitError> {
    let (parent_fd, destination_name, destination_fd) = fresh_destination(home, root, destination)?;
    let child_directory = rustix::io::fcntl_dupfd_cloexec(&destination_fd, 0)
        .map_err(|error| parent_error(destination, error))?;

    let mut command = Command::new("git");
    command
        .arg("clone")
        .arg(url)
        .arg(".")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    // SAFETY: fchdir is async-signal-safe, performs no allocation, and the owned
    // descriptor remains captured by the closure until after the child execs.
    unsafe {
        command.pre_exec(move || {
            rustix::process::fchdir(&child_directory).map_err(std::io::Error::from)
        });
    }
    let status = match command.status() {
        Ok(status) => status,
        Err(source) => {
            cleanup_destination(&parent_fd, destination_name, &destination_fd)
                .map_err(GitError::Cleanup)?;
            return Err(GitError::Start(source));
        }
    };
    if status.success() {
        Ok(())
    } else {
        cleanup_destination(&parent_fd, destination_name, &destination_fd).map_err(|source| {
            GitError::Cleanup(std::io::Error::new(
                source.kind(),
                CloneCleanupError { status, source },
            ))
        })?;
        Err(GitError::Failed(status))
    }
}

/// Runs `git init` in a fresh `destination`, quietly, so a full-screen caller keeps its screen.
/// A failed init removes the directory it made.
pub fn init_repository(home: &Path, root: &Path, destination: &Path) -> Result<(), String> {
    init_with(OsStr::new("git"), home, root, destination)
}

/// `init_repository` with `program` standing for `git`.
fn init_with(program: &OsStr, home: &Path, root: &Path, destination: &Path) -> Result<(), String> {
    let (parent_fd, destination_name, destination_fd) = fresh_destination(home, root, destination)
        .map_err(|error| match error {
            GitError::UnsafePath { message, .. } => message,
            error => error.to_string(),
        })?;
    let child_directory = rustix::io::fcntl_dupfd_cloexec(&destination_fd, 0)
        .map_err(|error| parent_error(destination, error).to_string())?;
    let mut command = Command::new(program);
    command
        .args(["init", "-q", "."])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    crate::infrastructure::inventory::clean_git_environment(&mut command);
    // SAFETY: as in `clone_repository`.
    unsafe {
        command.pre_exec(move || {
            rustix::process::fchdir(&child_directory).map_err(std::io::Error::from)
        });
    }
    let failure = match command.output() {
        Ok(output) if output.status.success() => return Ok(()),
        Ok(output) => Some(String::from_utf8_lossy(&output.stderr).trim().to_owned())
            .filter(|message| !message.is_empty())
            .unwrap_or_else(|| GitError::Failed(output.status).to_string()),
        Err(source) => GitError::Start(source).to_string(),
    };
    Err(
        match cleanup_destination(&parent_fd, destination_name, &destination_fd) {
            Ok(()) => failure,
            Err(error) => format!("{failure}; {}", GitError::Cleanup(error)),
        },
    )
}

/// Makes `destination` below `root`, which sits below `home`, without following a symlink on
/// the way, and returns its parent, its name and the new directory. Anything already at
/// `destination` refuses.
fn fresh_destination<'a>(
    home: &Path,
    root: &Path,
    destination: &'a Path,
) -> Result<(OwnedFd, &'a OsStr, OwnedFd), GitError> {
    let root_relative = root.strip_prefix(home).map_err(|_| {
        unsafe_path(
            root,
            "configured root is outside the trusted home directory",
        )
    })?;
    let destination_relative = destination
        .strip_prefix(root)
        .map_err(|_| unsafe_path(destination, "destination is outside the configured root"))?;
    let mut destination_components = normal_components(destination_relative, destination)?;
    let destination_name = destination_components
        .pop()
        .ok_or_else(|| unsafe_path(destination, "destination has no repository name"))?;

    let canonical_home = std::fs::canonicalize(home).map_err(|source| GitError::Parent {
        path: home.display().to_string(),
        source,
    })?;
    let home_fd = open_absolute_directory(&canonical_home)?;
    let root_fd = walk_or_create(&home_fd, root_relative, root)?;
    let parent_fd = walk_components_or_create(&root_fd, &destination_components, destination)?;

    mkdirat(&parent_fd, destination_name, directory_mode()).map_err(|error| {
        if error == rustix::io::Errno::EXIST {
            unsafe_path(destination, "destination already exists")
        } else {
            parent_error(destination, error)
        }
    })?;
    let destination_fd = open_directory_at(&parent_fd, destination_name, destination)?;
    Ok((parent_fd, destination_name, destination_fd))
}

fn open_absolute_directory(path: &Path) -> Result<OwnedFd, GitError> {
    let mut directory: OwnedFd = File::open("/")
        .map_err(|source| GitError::Parent {
            path: "/".to_owned(),
            source,
        })?
        .into();
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                directory = open_directory_at(&directory, name, path)?;
            }
            _ => return Err(unsafe_path(path, "trusted home path is not normalized")),
        }
    }
    Ok(directory)
}

fn walk_or_create(parent: &OwnedFd, relative: &Path, display: &Path) -> Result<OwnedFd, GitError> {
    let components = normal_components(relative, display)?;
    walk_components_or_create(parent, &components, display)
}

fn walk_components_or_create(
    parent: &OwnedFd,
    components: &[&OsStr],
    display: &Path,
) -> Result<OwnedFd, GitError> {
    let mut directory =
        rustix::io::fcntl_dupfd_cloexec(parent, 0).map_err(|error| parent_error(display, error))?;
    for name in components {
        directory = match open_directory_at(&directory, name, display) {
            Ok(child) => child,
            Err(GitError::Parent { source, .. })
                if source.raw_os_error() == Some(rustix::io::Errno::NOENT.raw_os_error()) =>
            {
                mkdirat(&directory, *name, directory_mode())
                    .map_err(|error| parent_error(display, error))?;
                open_directory_at(&directory, name, display)?
            }
            Err(error) => return Err(error),
        };
    }
    Ok(directory)
}

fn open_directory_at(parent: &OwnedFd, name: &OsStr, display: &Path) -> Result<OwnedFd, GitError> {
    openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| {
        if matches!(error, rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR) {
            unsafe_path(
                display,
                "an existing ancestor is a symlink or not a directory",
            )
        } else {
            parent_error(display, error)
        }
    })
}

fn normal_components<'a>(path: &'a Path, display: &Path) -> Result<Vec<&'a OsStr>, GitError> {
    path.components()
        .map(|component| match component {
            Component::Normal(name) => Ok(name),
            _ => Err(unsafe_path(
                display,
                "destination contains a non-portable component",
            )),
        })
        .collect()
}

fn cleanup_destination(
    parent: &OwnedFd,
    name: &OsStr,
    destination: &OwnedFd,
) -> Result<(), std::io::Error> {
    clear_directory(destination)?;
    unlinkat(parent, name, AtFlags::REMOVEDIR).map_err(std::io::Error::from)
}

fn clear_directory(directory: &OwnedFd) -> Result<(), std::io::Error> {
    let mut entries = Dir::read_from(directory).map_err(std::io::Error::from)?;
    let mut names = Vec::<CString>::new();
    for entry in &mut entries {
        let entry = entry.map_err(std::io::Error::from)?;
        let name = entry.file_name();
        if name != c"." && name != c".." {
            names.push(name.to_owned());
        }
    }
    for name in names {
        match openat(
            directory,
            name.as_c_str(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(child) => {
                clear_directory(&child)?;
                unlinkat(directory, name.as_c_str(), AtFlags::REMOVEDIR)
                    .map_err(std::io::Error::from)?;
            }
            Err(_) => unlinkat(directory, name.as_c_str(), AtFlags::empty())
                .map_err(std::io::Error::from)?,
        }
    }
    Ok(())
}

fn directory_mode() -> Mode {
    Mode::from_bits_truncate(0o755)
}

fn parent_error(path: &Path, error: rustix::io::Errno) -> GitError {
    GitError::Parent {
        path: path.display().to_string(),
        source: error.into(),
    }
}

fn unsafe_path(path: &Path, message: &str) -> GitError {
    GitError::UnsafePath {
        path: path.display().to_string(),
        message: message.to_owned(),
    }
}

impl GitClient for NativeGit {
    type Error = GitError;

    fn is_cancelled(&self, error: &Self::Error) -> bool {
        match error {
            GitError::Failed(status) => super::exit_status::is_cancelled(*status),
            GitError::Cleanup(error) => error
                .get_ref()
                .and_then(|source| source.downcast_ref::<CloneCleanupError>())
                .is_some_and(|error| super::exit_status::is_cancelled(error.status)),
            _ => false,
        }
    }

    fn clone_repository(
        &self,
        url: &str,
        home: &Path,
        root: &Path,
        destination: &Path,
    ) -> Result<(), Self::Error> {
        clone_repository(url, home, root, destination)
    }
}

impl GitInit for NativeGit {
    fn init_repository(&self, home: &Path, root: &Path, destination: &Path) -> Result<(), String> {
        init_repository(home, root, destination)
    }
}

impl GitState for NativeGit {
    fn classify_destination(&self, destination: &Path, expected_url: &str) -> LocalState {
        classify_destination(destination, expected_url)
    }
}

impl GitRemoval for NativeGit {
    fn inspect_removal(
        &self,
        destination: &Path,
        expected_url: &str,
    ) -> Result<Vec<String>, String> {
        inspect_removal(destination, expected_url)
    }

    fn origin_identity(&self, destination: &Path) -> Result<String, String> {
        git_output(destination, &["remote", "get-url", "origin"])
            .map(|output| normalize_remote(output.trim()).map_err(|error| error.to_string()))?
    }
}

pub fn inspect_removal(destination: &Path, expected_url: &str) -> Result<Vec<String>, String> {
    let git_marker = destination.join(".git");
    if !git_marker.is_dir() {
        return Err("destination does not contain a real .git directory".to_owned());
    }
    let inside = git_output(destination, &["rev-parse", "--is-inside-work-tree"])?;
    if inside.trim() != "true" {
        return Err("destination is not inside a Git work tree".to_owned());
    }
    let bare = git_output(destination, &["rev-parse", "--is-bare-repository"])?;
    if bare.trim() != "false" {
        return Err("bare repositories cannot be removed".to_owned());
    }
    let root = git_output(destination, &["rev-parse", "--show-toplevel"])?;
    let requested = std::fs::canonicalize(destination).map_err(|error| error.to_string())?;
    let actual_root = std::fs::canonicalize(root.trim()).map_err(|error| error.to_string())?;
    if requested != actual_root {
        return Err("destination is not the Git work-tree root".to_owned());
    }
    let git_dir = git_output(destination, &["rev-parse", "--git-dir"])?;
    let common_dir = git_output(destination, &["rev-parse", "--git-common-dir"])?;
    let git_dir = std::fs::canonicalize(destination.join(git_dir.trim()))
        .or_else(|_| std::fs::canonicalize(git_dir.trim()))
        .map_err(|error| error.to_string())?;
    let common_dir = std::fs::canonicalize(destination.join(common_dir.trim()))
        .or_else(|_| std::fs::canonicalize(common_dir.trim()))
        .map_err(|error| error.to_string())?;
    if git_dir != common_dir {
        return Err("linked worktrees cannot be removed".to_owned());
    }
    let origin = git_output(destination, &["remote", "get-url", "origin"])?;
    let actual = normalize_remote(origin.trim()).map_err(|error| error.to_string())?;
    let expected = normalize_remote(expected_url).map_err(|error| error.to_string())?;
    if actual != expected {
        return Err("origin does not match the requested repository".to_owned());
    }

    let worktrees = common_dir.join("worktrees");
    match std::fs::symlink_metadata(&worktrees) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "cannot inspect dependent worktree metadata: {error}"
            ));
        }
        Ok(metadata) => {
            if !metadata.is_dir() {
                return Err("dependent worktree metadata is not a real directory".to_owned());
            }
            let mut entries = std::fs::read_dir(&worktrees)
                .map_err(|error| format!("cannot read dependent worktree metadata: {error}"))?;
            if let Some(entry) = entries.next() {
                entry.map_err(|error| {
                    format!("cannot read dependent worktree metadata entry: {error}")
                })?;
                // Even stale or malformed entries may own linked-checkout state.
                return Err(
                    "dependent worktree metadata prevents primary checkout removal".to_owned(),
                );
            }
        }
    }

    let (mut warnings, unpushed) = proof(&requested, destination, &git_dir, None)?;
    let branch = git_output(destination, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    if branch.is_err() {
        warnings.push("detached HEAD".to_owned());
    }
    // The ref warning already names a branch whose commits no remote holds.
    let named = branch.is_ok_and(|branch| unpushed.contains(&format!("branch {}", branch.trim())));
    if git_output(destination, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        // A repository without a single ref holds no commit to lose; a broken ref makes
        // for-each-ref fail, so it stays unsafe.
        let empty = git_output(destination, &["for-each-ref", "--count=1"])
            .is_ok_and(|refs| refs.trim().is_empty());
        if empty {
            return Ok(warnings);
        }
        warnings.push("unsafe branch tip".to_owned());
    }
    if git_output(
        destination,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )
    .is_err()
    {
        warnings.push("no upstream".to_owned());
    } else {
        let ahead = git_output(destination, &["rev-list", "--count", "@{u}..HEAD"])?;
        if !named && ahead.trim().parse::<u64>().unwrap_or(1) > 0 {
            warnings.push("local commits absent from the remote-tracking ref".to_owned());
        }
    }
    Ok(warnings)
}

/// What removing `work_tree` and its Git directory would lose, as warnings, and the refs the
/// ref warning names. `root` is the checkout being removed. `submodule` is the path of a submodule below it: its warnings
/// carry that path, and its HEAD counts as a ref, since Git checks submodules out detached.
fn proof(
    root: &Path,
    work_tree: &Path,
    git_dir: &Path,
    submodule: Option<&str>,
) -> Result<(Vec<String>, Vec<String>), String> {
    // Commits recorded for a submodule show whatever `ignore` says; its own files are the
    // submodule's to prove.
    let state = local_state(work_tree, &["--ignore-submodules=dirty"])?;
    let mut warnings = Vec::new();
    for (lost, warning) in [
        (state.losses.ignored, git_dir::IGNORED_FILES),
        (state.staged, "staged changes"),
        (state.unstaged, "unstaged changes"),
        (state.losses.untracked > 0, "untracked files"),
    ] {
        if lost {
            warnings.push(warning.to_owned());
        }
    }
    let unpushed = unpushed_refs(work_tree, submodule.is_some())?;
    if unpushed.stashes {
        warnings.push("stashes".to_owned());
    }
    if !unpushed.refs.is_empty() {
        warnings.push(format!(
            "commits not on any remote: {}",
            unpushed.refs.join(", ")
        ));
    }
    if state.hidden > 0 {
        warnings.push(
            "tracked files hidden from git status (skip-worktree or assume-unchanged)".to_owned(),
        );
    }
    let mut nested = state.nested_repositories;
    nested.sort();
    warnings.extend(
        nested
            .into_iter()
            .map(|repository| format!("nested repository {repository}")),
    );
    let entries = super::filesystem::entry_names(git_dir)?;
    let place = git_dir
        .strip_prefix(root)
        .unwrap_or(git_dir)
        .display()
        .to_string();
    let git = submodule.map_or("git".to_owned(), |path| format!("git -C {path}"));
    // Each initialized submodule is proved like the checkout; its warnings name it.
    let mut inner = Vec::new();
    let mut proved = Vec::new();
    match NativeGit.populated_submodules(work_tree) {
        Ok(populated) => {
            for path in populated {
                let shown = submodule.map_or(path.clone(), |parent| format!("{parent}/{path}"));
                let tree = work_tree.join(&path);
                let found = captured_text(git_at(&tree).args(["rev-parse", "--absolute-git-dir"]))
                    .and_then(|directory| {
                        std::fs::canonicalize(directory).map_err(|error| error.to_string())
                    })
                    .and_then(|directory| {
                        proved.push(directory.clone());
                        proof(root, &tree, &directory, Some(&shown))
                    });
                match found {
                    Ok((found, _)) => inner.extend(found),
                    Err(error) => {
                        inner.push(format!("submodule state is unknown: {shown}: {error}"))
                    }
                }
            }
        }
        Err(error) => warnings.push(format!("submodule state is unknown: {error}")),
    }
    if entries.iter().any(|entry| entry == "modules") {
        let mut unproved = Vec::new();
        match unproved_modules(
            &git_dir.join("modules"),
            Path::new(""),
            &proved,
            &mut unproved,
        ) {
            Ok(()) if !unproved.is_empty() => {
                unproved.sort();
                warnings.push(format!(
                    "submodule repositories in {place}/modules: {}",
                    unproved.join(", ")
                ));
            }
            Ok(()) => {}
            Err(error) => warnings.push(format!("submodule state is unknown: {error}")),
        }
    }
    warnings.extend(git_dir::losses(&entries, false, &place, &git, |path| {
        super::filesystem::holds(&git_dir.join(path))
    }));
    if let Some(path) = submodule {
        for warning in &mut warnings {
            *warning = format!("submodule {path}: {warning}");
        }
    }
    warnings.extend(inner);
    Ok((warnings, unpushed.refs))
}

/// Collects, below `directory`, the submodule repositories that no proved submodule
/// claims, and every other entry that holds something.
fn unproved_modules(
    directory: &Path,
    name: &Path,
    proved: &[std::path::PathBuf],
    unproved: &mut Vec<String>,
) -> Result<(), String> {
    for entry in super::filesystem::entry_names(directory)? {
        let path = directory.join(&entry);
        let name = name.join(&entry);
        if proved.contains(&path) || super::filesystem::holds(&path) == Some(false) {
            continue;
        }
        // A symlink is named, never followed.
        let directory = std::fs::symlink_metadata(&path).is_ok_and(|entry| entry.is_dir());
        if !directory || path.join("HEAD").exists() {
            unproved.push(name.display().to_string());
        } else {
            unproved_modules(&path, &name, proved, unproved)?;
        }
    }
    Ok(())
}

/// Reads `git status` once, with `extra` status arguments, plus the files status hides.
fn local_state(worktree: &Path, extra: &[&str]) -> Result<WorktreeState, String> {
    let output = captured(
        git_at(worktree)
            .args([
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignored=matching",
            ])
            .args(extra),
    )?;
    let mut state = WorktreeState::default();
    // Every directory below the root that holds a tracked or untracked path.
    let mut directories = std::collections::BTreeSet::new();
    let mut holds = |path: &[u8]| {
        let mut directory = Path::new(OsStr::from_bytes(path)).parent();
        while let Some(parent) = directory.filter(|parent| !parent.as_os_str().is_empty()) {
            if !directories.insert(parent.to_path_buf()) {
                break;
            }
            directory = parent.parent();
        }
    };
    let mut fields = output
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty());
    while let Some(field) = fields.next() {
        let (Some(code), Some(path)) = (field.get(..2), field.get(3..)) else {
            return Err("unexpected Git status output".to_owned());
        };
        let directory = path
            .strip_suffix(b"/")
            .map(|path| Path::new(OsStr::from_bytes(path)));
        match (code, directory) {
            // With every untracked file listed, a directory entry is an embedded repository.
            (b"??", Some(directory)) => state
                .nested_repositories
                .push(directory.display().to_string()),
            (b"??", None) => {
                holds(path);
                state.losses.untracked += 1;
            }
            (b"!!", directory) => {
                state.losses.ignored = true;
                // Only the ignored directory itself: its contents are ignored-file loss.
                if let Some(directory) = directory
                    && std::fs::symlink_metadata(worktree.join(directory).join(".git")).is_ok()
                {
                    state
                        .nested_repositories
                        .push(directory.display().to_string());
                }
            }
            _ => {
                state.losses.modified += 1;
                state.staged |= code[0] != b' ';
                state.unstaged |= code[1] != b' ';
                // A rename or copy carries its source path as a second field.
                if code.contains(&b'R') || code.contains(&b'C') {
                    fields.next();
                }
            }
        }
    }
    // Status skips files marked skip-worktree (`S`) or assume-unchanged (lower case),
    // edited or not; a present one counts as modified.
    let hidden = captured(git_at(worktree).args(["ls-files", "-v", "-z"]))?;
    for entry in hidden.split(|byte| *byte == 0) {
        let (Some(tag), Some(path)) = (entry.first(), entry.get(2..)) else {
            continue;
        };
        holds(path);
        if (*tag == b'S' || tag.is_ascii_lowercase())
            && std::fs::symlink_metadata(worktree.join(OsStr::from_bytes(path))).is_ok()
        {
            state.losses.modified += 1;
            state.hidden += 1;
        }
    }
    // Status names a repository only where the directory is untracked or ignored; one
    // beside tracked files, or one Git does not accept, shows as a `.git` entry alone.
    for directory in directories {
        match std::fs::symlink_metadata(worktree.join(&directory).join(".git")) {
            Ok(_) => {
                let name = directory.display().to_string();
                if !state.nested_repositories.contains(&name) {
                    state.nested_repositories.push(name);
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            Err(error) => return Err(format!("{}: {error}", directory.display())),
        }
    }
    Ok(state)
}

struct UnpushedRefs {
    stashes: bool,
    /// Local refs whose commit no remote-tracking ref reaches, as `branch x`, `tag y` or the
    /// full name of any other ref.
    refs: Vec<String>,
}

/// Orders names with runs of digits by value, so `feature-2` comes before `feature-10`.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let digits = |text: &[u8]| text.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while let (Some(&x), Some(&y)) = (a.first(), b.first()) {
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let (left, right) = (digits(a), digits(b));
            let trim = |run: &[u8]| run.iter().take_while(|byte| **byte == b'0').count();
            let (left_run, right_run) = (&a[trim(&a[..left])..left], &b[trim(&b[..right])..right]);
            match left_run
                .len()
                .cmp(&right_run.len())
                .then_with(|| left_run.cmp(right_run))
            {
                std::cmp::Ordering::Equal => (a, b) = (&a[left..], &b[right..]),
                order => return order,
            }
        } else if x == y {
            (a, b) = (&a[1..], &b[1..]);
        } else {
            return x.cmp(&y);
        }
    }
    a.len().cmp(&b.len())
}

/// How many refs one warning names before it counts the rest.
const NAMED_REFS: usize = 8;

/// With `head`, a commit only HEAD names counts as well, as `HEAD`.
fn unpushed_refs(destination: &Path, head: bool) -> Result<UnpushedRefs, String> {
    // Replacement refs and a grafts file rewrite ancestry, so the proof reads the real objects.
    let real = || {
        let mut command = git_at(destination);
        command
            .env("GIT_GRAFT_FILE", "/dev/null")
            .arg("--no-replace-objects");
        command
    };
    let refs = captured_text(real().args([
        "for-each-ref",
        "--format=%(refname) %(objecttype) %(objectname) %(*objecttype) %(*objectname)",
    ]))?;
    let local: std::collections::HashSet<String> =
        captured_text(real().args(["rev-list", "--all", "--not", "--remotes"]))?
            .lines()
            .map(str::to_owned)
            .collect();
    let mut unpushed = UnpushedRefs {
        stashes: false,
        refs: Vec::new(),
    };
    if head
        && local.contains(&captured_text(real().args([
            "rev-parse",
            "--verify",
            "--quiet",
            "HEAD^{commit}",
        ]))?)
    {
        unpushed.refs.push("HEAD".to_owned());
    }
    let mut lines = refs.lines().collect::<Vec<_>>();
    lines.sort_by(|a, b| {
        let (left, right) = (a.split(' ').next(), b.split(' ').next());
        natural_cmp(left.unwrap_or_default(), right.unwrap_or_default()).then_with(|| a.cmp(b))
    });
    for line in lines {
        let mut fields = line.split(' ');
        let (Some(name), Some(kind), Some(id)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err("unexpected Git ref output".to_owned());
        };
        // `git maintenance` keeps copies of remote refs here; they prove nothing.
        if name.starts_with("refs/remotes/") || name.starts_with("refs/prefetch/") {
            continue;
        }
        if name == "refs/stash" {
            unpushed.stashes = true;
            continue;
        }
        // An annotated tag is judged by the object it names. A ref that names no commit
        // cannot be shown to be on a remote.
        let commit = match (kind, fields.next(), fields.next()) {
            ("commit", _, _) => Some(id),
            ("tag", Some("commit"), Some(peeled)) => Some(peeled),
            _ => None,
        };
        if commit.is_none_or(|commit| local.contains(commit)) {
            unpushed.refs.push(
                match (
                    name.strip_prefix("refs/heads/"),
                    name.strip_prefix("refs/tags/"),
                ) {
                    (Some(branch), _) => format!("branch {branch}"),
                    (_, Some(tag)) => format!("tag {tag}"),
                    _ => name.to_owned(),
                },
            );
        }
    }
    if unpushed.refs.len() > NAMED_REFS {
        let more = unpushed.refs.len() - NAMED_REFS;
        unpushed.refs.truncate(NAMED_REFS);
        unpushed.refs.push(format!("{more} more"));
    }
    Ok(unpushed)
}

fn git_output(directory: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command.args(["-C"]).arg(directory).args(args);
    crate::infrastructure::inventory::clean_git_environment(&mut command);
    let output = command.output().map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(if message.is_empty() {
            "git command failed".to_owned()
        } else {
            message
        })
    }
}

pub fn classify_destination(destination: &Path, expected_url: &str) -> LocalState {
    let metadata = match std::fs::symlink_metadata(destination) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return LocalState::Missing,
        Err(_) => return LocalState::Unreadable,
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return LocalState::Conflict;
    }

    let inside = match Command::new("git")
        .args(["-C"])
        .arg(destination)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
    {
        Ok(output) => output,
        Err(_) => return LocalState::Unreadable,
    };
    if !inside.status.success() || String::from_utf8_lossy(&inside.stdout).trim() != "true" {
        return LocalState::Conflict;
    }

    let origin = match Command::new("git")
        .args(["-C"])
        .arg(destination)
        .args(["remote", "get-url", "origin"])
        .output()
    {
        Ok(output) => output,
        Err(_) => return LocalState::Unreadable,
    };
    if !origin.status.success() {
        return LocalState::Conflict;
    }
    let actual = String::from_utf8_lossy(&origin.stdout);
    match (
        normalize_remote(actual.trim()),
        normalize_remote(expected_url),
    ) {
        (Ok(actual), Ok(expected)) if actual == expected => LocalState::Cloned,
        (Ok(_), Ok(_)) => LocalState::Conflict,
        _ => LocalState::Conflict,
    }
}

fn git_at(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(directory);
    crate::infrastructure::inventory::clean_git_environment(&mut command);
    command
}

fn captured(command: &mut Command) -> Result<Vec<u8>, String> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("could not start git: {error}"))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(if message.is_empty() {
        format!(
            "git exited with {}",
            super::exit_status::describe(&output.status)
        )
    } else {
        message
    })
}

fn ref_exists(repository: &Path, name: &str) -> Result<bool, String> {
    let output = git_at(repository)
        .args(["show-ref", "--verify", "--quiet"])
        .arg(name)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("could not start git: {error}"))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(String::from_utf8_lossy(&output.stderr).trim().to_owned()),
    }
}

fn captured_text(command: &mut Command) -> Result<String, String> {
    captured(command).map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
}

/// Lets Git ask for no credentials, on no terminal.
fn detach(command: &mut Command) {
    command.env("GIT_TERMINAL_PROMPT", "0");
    // SAFETY: setsid is async-signal-safe and allocates nothing. Without a controlling
    // terminal, ssh and credential helpers cannot prompt on the terminal lager draws on.
    unsafe {
        command.pre_exec(|| {
            rustix::process::setsid()
                .map(drop)
                .map_err(std::io::Error::from)
        });
    }
}

/// The first line of Git's complaint, or how it exited.
fn complaint(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(
            || {
                format!(
                    "git exited with {}",
                    super::exit_status::describe(&output.status)
                )
            },
            str::to_owned,
        )
}

/// Runs a branch command with its output captured.
fn branch_command(command: &mut Command) -> Result<(), String> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("could not start git: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(complaint(&output))
    }
}

/// A name Git could read as an option is never passed on.
fn plain(name: &str) -> Result<&str, String> {
    if name.is_empty() || name.starts_with('-') {
        Err(format!("'{name}' is not a valid name"))
    } else {
        Ok(name)
    }
}

thread_local! {
    static STDOUT_TO_STDERR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `run` with the stdout of Git's worktree mutations on stderr, so the caller's stdout
/// carries only its own output.
pub(crate) fn stdout_to_stderr<T>(run: impl FnOnce() -> T) -> T {
    STDOUT_TO_STDERR.set(true);
    let result = run();
    STDOUT_TO_STDERR.set(false);
    result
}

/// Runs a mutation on the caller's own streams.
fn native(command: &mut Command) -> Result<(), WorktreeCommandError> {
    if STDOUT_TO_STDERR.get() {
        command.stdout(std::io::stderr());
    }
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(WorktreeCommandError {
            message: format!("git exited with {}", super::exit_status::describe(&status)),
            cancelled: super::exit_status::is_cancelled(status),
        }),
        Err(error) => Err(WorktreeCommandError {
            message: format!("could not start git: {error}"),
            cancelled: false,
        }),
    }
}

fn fault(path: &Path, code: &'static str, error: impl ToString) -> WorktreeFault {
    WorktreeFault {
        path: Some(path.to_path_buf()),
        code,
        error: error.to_string(),
    }
}

/// Reads `git worktree list --porcelain -z`: NUL ends an attribute, an empty one ends a record.
fn parse_worktree_entries(bytes: &[u8]) -> Result<Vec<WorktreeEntry>, String> {
    let text = |value: Option<&[u8]>| {
        String::from_utf8(value.unwrap_or_default().to_vec())
            .map_err(|_| "worktree attribute is not UTF-8".to_owned())
    };
    let reason = |value: Option<&[u8]>| value.map(|bytes| String::from_utf8_lossy(bytes).into());
    let mut entries = Vec::new();
    let mut current: Option<WorktreeEntry> = None;
    for field in bytes.split(|byte| *byte == 0) {
        if field.is_empty() {
            entries.extend(current.take());
            continue;
        }
        let (key, value) = match field.iter().position(|byte| *byte == b' ') {
            Some(space) => (&field[..space], Some(&field[space + 1..])),
            None => (field, None),
        };
        if key == b"worktree" {
            let path = value.filter(|path| !path.is_empty());
            if current.is_some() || path.is_none() {
                return Err("worktree record is malformed".to_owned());
            }
            current = Some(WorktreeEntry {
                path: std::path::PathBuf::from(OsStr::from_bytes(path.unwrap_or_default())),
                ..WorktreeEntry::default()
            });
            continue;
        }
        let entry = current
            .as_mut()
            .ok_or_else(|| "worktree attribute precedes its record".to_owned())?;
        match key {
            b"HEAD" => {
                let id = text(value)?;
                entry.head = (!id.bytes().all(|byte| byte == b'0')).then_some(id);
            }
            b"branch" => entry.branch = Some(text(value)?),
            b"bare" => entry.bare = true,
            b"locked" => {
                entry.locked = true;
                entry.lock_reason = reason(value);
            }
            b"prunable" => {
                entry.prunable = true;
                entry.prune_reason = reason(value);
            }
            _ => {}
        }
    }
    entries.extend(current);
    if entries.is_empty() {
        return Err("Git listed no worktree".to_owned());
    }
    Ok(entries)
}

impl WorktreeGit for NativeGit {
    fn locate(&self, path: &Path) -> Result<WorktreeLocation, String> {
        let output = captured_text(git_at(path).args([
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--absolute-git-dir",
            "--git-common-dir",
        ]))?;
        let [top_level, git_dir, common_dir] = output.lines().collect::<Vec<_>>()[..] else {
            return Err("unexpected Git location output".to_owned());
        };
        let canonical = |path: &str| std::fs::canonicalize(path).map_err(|error| error.to_string());
        Ok(WorktreeLocation {
            top_level: canonical(top_level)?,
            git_dir: canonical(git_dir)?,
            common_dir: canonical(common_dir)?,
        })
    }

    fn entries(&self, repository: &Path) -> Result<Vec<WorktreeEntry>, WorktreeFault> {
        let output = captured(git_at(repository).args(["worktree", "list", "--porcelain", "-z"]))
            .map_err(|error| fault(repository, "git_failed", error))?;
        parse_worktree_entries(&output)
            .map_err(|error| fault(repository, "invalid_metadata", error))
    }

    fn metadata_faults(&self, common_dir: &Path) -> Vec<WorktreeFault> {
        use std::io::ErrorKind;
        let directory = common_dir.join("worktrees");
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Vec::new(),
            Err(error) => return vec![fault(&directory, "unreadable", error)],
        };
        let mut faults = Vec::new();
        for entry in entries {
            let path = match entry {
                Ok(entry) => entry.path(),
                Err(error) => {
                    faults.push(fault(&directory, "unreadable", error));
                    continue;
                }
            };
            match std::fs::read_to_string(path.join("gitdir")) {
                Ok(text) if text.trim().is_empty() => {
                    faults.push(fault(&path, "invalid_metadata", "gitdir file is empty"));
                }
                Ok(_) => {}
                Err(error)
                    if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
                {
                    faults.push(fault(
                        &path,
                        "invalid_metadata",
                        "worktree entry has no gitdir file",
                    ));
                }
                Err(error) => faults.push(fault(&path, "unreadable", error)),
            }
        }
        faults
    }

    fn origin_identity(&self, repository: &Path) -> Result<Option<String>, String> {
        let remotes = captured_text(git_at(repository).arg("remote"))?;
        if !remotes.lines().any(|remote| remote == "origin") {
            return Ok(None);
        }
        let url = captured_text(git_at(repository).args(["remote", "get-url", "origin"]))?;
        Ok(normalize_remote(&url).ok())
    }

    fn commit(&self, repository: &Path, revision: &str) -> Option<String> {
        captured_text(git_at(repository).args([
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ]))
        .ok()
        .filter(|commit| !commit.is_empty())
    }

    fn remotes(&self, repository: &Path) -> Result<Vec<String>, String> {
        Ok(captured_text(git_at(repository).arg("remote"))?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    fn fetch(&self, repository: &Path, remote: &str, quiet: bool) -> Result<(), String> {
        let mut command = git_at(repository);
        command.args(["fetch", "--", remote]).stdin(Stdio::null());
        if quiet {
            detach(&mut command);
        }
        let output = command
            .output()
            .map_err(|error| format!("could not start git: {error}"))?;
        if output.status.success() {
            if !quiet {
                let mut stderr = std::io::stderr().lock();
                let _ = stderr.write_all(&output.stdout);
                let _ = stderr.write_all(&output.stderr);
            }
            return Ok(());
        }
        Err(complaint(&output))
    }

    fn branch_refs(&self, repository: &Path) -> Result<Vec<BranchRef>, String> {
        let output = captured(git_at(repository).args([
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)%00%(objectname)%00%(committerdate:unix)%00%(symref)",
            "refs/heads",
            "refs/remotes",
        ]))?;
        Ok(output
            .split(|byte| *byte == b'\n')
            .filter_map(|line| {
                let mut fields = line.split(|byte| *byte == 0);
                let name = std::str::from_utf8(fields.next()?).ok()?;
                let commit = std::str::from_utf8(fields.next()?).ok()?;
                let committed = std::str::from_utf8(fields.next()?).ok()?.parse().ok()?;
                // A symbolic ref such as `refs/remotes/origin/HEAD` names no branch of its own.
                fields.next().filter(|symref| symref.is_empty())?;
                Some(BranchRef {
                    name: name.to_owned(),
                    commit: commit.to_owned(),
                    committed,
                })
            })
            .collect())
    }

    fn last_fetch(&self, common_dir: &Path) -> Option<std::time::SystemTime> {
        // A fetch inside a linked worktree writes the FETCH_HEAD of that worktree.
        let linked = std::fs::read_dir(common_dir.join("worktrees"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path().join("FETCH_HEAD"));
        std::iter::once(common_dir.join("FETCH_HEAD"))
            .chain(linked)
            .filter_map(|path| {
                std::fs::metadata(path)
                    .and_then(|data| data.modified())
                    .ok()
            })
            .max()
    }

    fn origin_url(&self, repository: &Path) -> Result<Option<String>, String> {
        if !self
            .remotes(repository)?
            .iter()
            .any(|remote| remote == "origin")
        {
            return Ok(None);
        }
        captured_text(git_at(repository).args(["config", "--get", "remote.origin.url"])).map(Some)
    }

    fn set_origin_url(&self, repository: &Path, url: &str) -> Result<(), String> {
        captured(git_at(repository).args(["remote", "set-url", "origin", url])).map(drop)
    }

    fn branch_exists(&self, repository: &Path, name: &str) -> Result<bool, String> {
        ref_exists(repository, &format!("refs/heads/{name}"))
    }

    fn remote_branch_exists(&self, repository: &Path, name: &str) -> Result<bool, String> {
        ref_exists(repository, &format!("refs/remotes/{name}"))
    }

    fn upstream(&self, repository: &Path, branch: &str) -> Result<Option<String>, String> {
        let upstream = captured_text(git_at(repository).args([
            "for-each-ref",
            "--format=%(upstream:short)",
            &format!("refs/heads/{branch}"),
        ]))?;
        if upstream.is_empty() || !self.remote_branch_exists(repository, &upstream)? {
            return Ok(None);
        }
        Ok(Some(upstream))
    }

    fn ahead_behind(
        &self,
        repository: &Path,
        branch: &str,
        remote_branch: &str,
    ) -> Result<(usize, usize), String> {
        let counts = captured_text(git_at(repository).args([
            "rev-list",
            "--left-right",
            "--count",
            &format!("refs/heads/{branch}...refs/remotes/{remote_branch}"),
        ]))?;
        counts
            .split_once('\t')
            .and_then(|(ahead, behind)| Some((ahead.parse().ok()?, behind.parse().ok()?)))
            .ok_or_else(|| format!("unexpected rev-list output: {counts}"))
    }

    fn valid_branch_name(&self, name: &str) -> bool {
        let mut command = Command::new("git");
        crate::infrastructure::inventory::clean_git_environment(&mut command);
        !name.starts_with('-')
            && name != "HEAD"
            && captured(command.args(["check-ref-format", &format!("refs/heads/{name}")])).is_ok()
    }

    fn add(
        &self,
        repository: &Path,
        destination: &Path,
        branch: &str,
        start: Option<&str>,
    ) -> Result<(), WorktreeCommandError> {
        let mut command = git_at(repository);
        command.args(["worktree", "add"]);
        if start.is_some() {
            command.args(["-b", branch]);
        }
        command
            .arg("--")
            .arg(destination)
            .arg(start.unwrap_or(branch));
        native(&mut command)
    }

    fn add_tracking(
        &self,
        repository: &Path,
        destination: &Path,
        branch: &str,
        remote_branch: &str,
    ) -> Result<(), WorktreeCommandError> {
        let mut command = git_at(repository);
        command
            .args(["worktree", "add", "--track", "-b", branch, "--"])
            .arg(destination)
            .arg(format!("refs/remotes/{remote_branch}"));
        native(&mut command)
    }

    fn linked_path(&self, git_dir: &Path) -> Result<std::path::PathBuf, String> {
        let text =
            std::fs::read_to_string(git_dir.join("gitdir")).map_err(|error| error.to_string())?;
        // Git writes this pointer absolute, or relative to the linked Git directory.
        let pointer = git_dir.join(text.trim_end_matches(['\n', '\r']));
        let worktree = pointer
            .parent()
            .filter(|_| pointer.file_name() == Some(OsStr::new(".git")))
            .ok_or_else(|| "gitdir file does not name a .git file".to_owned())?;
        std::fs::canonicalize(worktree).map_err(|error| error.to_string())
    }

    fn local_state(&self, worktree: &Path) -> Result<WorktreeState, String> {
        local_state(worktree, &[])
    }

    fn populated_submodules(&self, worktree: &Path) -> Result<Vec<String>, String> {
        let output = captured(git_at(worktree).args(["ls-files", "-z", "--stage"]))?;
        let mut populated = Vec::new();
        for field in output.split(|byte| *byte == 0) {
            let Some(tab) = field.iter().position(|byte| *byte == b'\t') else {
                continue;
            };
            if !field.starts_with(b"160000 ") {
                continue;
            }
            let path = Path::new(OsStr::from_bytes(&field[tab + 1..]));
            match std::fs::symlink_metadata(worktree.join(path).join(".git")) {
                Ok(_) => {
                    let name = path.display().to_string();
                    if !populated.contains(&name) {
                        populated.push(name);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    // Git does not walk a submodule path, so its status names nothing in here.
                    // A symlink there is not a directory to read.
                    let directory = worktree.join(path);
                    if std::fs::symlink_metadata(&directory).is_ok_and(|entry| entry.is_dir()) {
                        match std::fs::read_dir(&directory) {
                            Ok(mut entries) => {
                                if entries.next().is_some() {
                                    return Err(format!(
                                        "{}: unpopulated submodule directory holds files Git does not report",
                                        path.display()
                                    ));
                                }
                            }
                            Err(error)
                                if matches!(
                                    error.kind(),
                                    std::io::ErrorKind::NotFound
                                        | std::io::ErrorKind::NotADirectory
                                ) => {}
                            Err(error) => return Err(format!("{}: {error}", path.display())),
                        }
                    }
                }
                Err(error) => return Err(format!("{}: {error}", path.display())),
            }
        }
        Ok(populated)
    }

    fn worktree_refs(&self, worktree: &Path) -> Result<Vec<String>, String> {
        let refs = captured_text(git_at(worktree).args([
            "for-each-ref",
            "--format=%(refname)",
            "refs/worktree",
            "refs/bisect",
            "refs/rewritten",
        ]))?;
        Ok(refs.lines().map(str::to_owned).collect())
    }

    fn protecting_ref(&self, repository: &Path, commit: &str) -> Result<Option<String>, String> {
        // Replacement refs rewrite ancestry, so the proof reads the real objects.
        // A grafts file rewrites ancestry the same way; the proof reads none.
        let protecting =
            captured_text(git_at(repository).env("GIT_GRAFT_FILE", "/dev/null").args([
                "--no-replace-objects",
                "for-each-ref",
                "--count=1",
                "--format=%(refname)",
                "--contains",
                commit,
                "refs/heads/",
                "refs/tags/",
                "refs/remotes/",
            ]))?;
        Ok((!protecting.is_empty()).then_some(protecting))
    }

    fn unpushed(&self, repository: &Path, branch: &str) -> Option<usize> {
        let remote = captured_text(git_at(repository).args([
            "for-each-ref",
            "--count=1",
            "--format=%(refname)",
            "refs/remotes/",
        ]))
        .ok()?;
        if remote.is_empty() {
            return None;
        }
        captured_text(git_at(repository).args([
            "rev-list",
            "--count",
            branch,
            "--not",
            "--remotes",
        ]))
        .ok()?
        .parse()
        .ok()
    }

    fn remove(
        &self,
        repository: &Path,
        worktree: &Path,
        force: bool,
    ) -> Result<(), WorktreeCommandError> {
        let mut command = git_at(repository);
        command.args(["worktree", "remove"]);
        if force {
            command.arg("--force");
        }
        native(command.arg("--").arg(worktree))
    }

    fn remove_unattended(
        &self,
        repository: &Path,
        worktree: &Path,
        force: bool,
    ) -> Result<(), WorktreeCommandError> {
        let mut command = git_at(repository);
        command.args(["worktree", "remove"]);
        if force {
            command.arg("--force");
        }
        detach(&mut command);
        branch_command(command.arg("--").arg(worktree)).map_err(|message| WorktreeCommandError {
            message,
            cancelled: false,
        })
    }
}

impl BranchGit for NativeGit {
    fn remote_url(&self, repository: &Path, remote: &str) -> Result<String, String> {
        captured_text(git_at(repository).args(["remote", "get-url", "--", remote]))
    }

    fn switch(&self, checkout: &Path, branch: &str) -> Result<(), String> {
        branch_command(git_at(checkout).args(["switch", "--no-guess", "--", plain(branch)?]))
    }

    fn switch_tracking(&self, checkout: &Path, remote_branch: &str) -> Result<(), String> {
        branch_command(git_at(checkout).args([
            "switch",
            "--track",
            "--",
            &format!("refs/remotes/{}", plain(remote_branch)?),
        ]))
    }

    fn create_branch(&self, checkout: &Path, name: &str) -> Result<(), String> {
        let name = plain(name)?;
        // Git expands a name such as `@{-1}`; only a name that stays as typed is created.
        let checked = captured_text(git_at(checkout).args(["check-ref-format", "--branch", name]))
            .map_err(|error| error.lines().next().unwrap_or_default().to_owned())?;
        if checked != name {
            return Err(format!("'{name}' is not a valid branch name"));
        }
        branch_command(git_at(checkout).args(["branch", "--", name]))
    }

    fn delete_branch(&self, checkout: &Path, name: &str) -> Result<(), String> {
        branch_command(git_at(checkout).args(["branch", "-D", "--", plain(name)?]))
    }

    fn delete_remote_branch(
        &self,
        checkout: &Path,
        remote: &str,
        name: &str,
        expected: &str,
    ) -> Result<(), String> {
        let branch = format!("refs/heads/{}", plain(name)?);
        let mut command = git_at(checkout);
        command.args([
            "push",
            "--delete",
            &format!("--force-with-lease={branch}:{}", plain(expected)?),
            "--",
            plain(remote)?,
            &branch,
        ]);
        detach(&mut command);
        let output = command
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("could not start git: {error}"))?;
        if output.status.success() {
            return Ok(());
        }
        // A rejected push starts with `To <url>`; the line that says why comes later.
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(stderr
            .lines()
            .map(str::trim)
            .find(|line| {
                line.contains("[rejected]")
                    || line.contains("[remote rejected]")
                    || ["error:", "fatal:", "remote: error"]
                        .iter()
                        .any(|start| line.starts_with(start))
            })
            .map_or_else(
                || complaint(&output),
                |line| line.split_whitespace().collect::<Vec<_>>().join(" "),
            ))
    }

    fn unmerged_commits(&self, repository: &Path, branch: &str) -> Result<Vec<String>, String> {
        let branch = plain(branch)?;
        // `--exclude` leaves out exactly this branch from the `--branches` after it.
        commit_lines(
            repository,
            &[
                &format!("refs/heads/{branch}"),
                "--not",
                &format!("--exclude={branch}"),
                "--branches",
                "--remotes",
            ],
        )
    }

    fn remote_only_commits(
        &self,
        repository: &Path,
        remote: &str,
        name: &str,
        commit: &str,
    ) -> Result<Vec<String>, String> {
        let remote = plain(remote)?;
        // The remote's `HEAD` points at a branch, maybe this one, so it holds nothing of its own.
        commit_lines(
            repository,
            &[
                plain(commit)?,
                "--not",
                "--branches",
                &format!("--exclude={remote}/{}", plain(name)?),
                &format!("--exclude={remote}/HEAD"),
                "--remotes",
            ],
        )
    }
}

/// `git rev-list` of `revisions`, each commit as its short id and subject.
fn commit_lines(repository: &Path, revisions: &[&str]) -> Result<Vec<String>, String> {
    let commits = captured_text(
        git_at(repository)
            .args(["rev-list", "--no-commit-header", "--format=%h %s"])
            .args(revisions),
    )?;
    Ok(commits.lines().map(str::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use std::fs;

    #[test]
    fn a_failed_init_removes_only_the_folder_it_made() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(temp.path()).unwrap().join("home");
        let root = home.join("repos");
        let owner = root.join("org");
        fs::create_dir_all(owner.join("sibling")).unwrap();
        fs::write(owner.join("notes"), "keep\n").unwrap();
        let git = temp.path().join("failing-git");
        fs::write(&git, "#!/bin/sh\necho 'fatal: init refused' >&2\nexit 1\n").unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        let destination = owner.join("demo");
        assert_eq!(
            super::init_with(git.as_os_str(), &home, &root, &destination),
            Err("fatal: init refused".to_owned())
        );
        assert!(!destination.exists());
        assert!(owner.join("sibling").is_dir());
        assert_eq!(fs::read_to_string(owner.join("notes")).unwrap(), "keep\n");
    }

    #[test]
    fn natural_order_compares_digit_runs_by_value_past_leading_zeros() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        assert_eq!(super::natural_cmp("v01", "v1"), Equal);
        assert_eq!(super::natural_cmp("v01", "v2"), Less);
        assert_eq!(super::natural_cmp("v010", "v9"), Greater);
        assert_eq!(super::natural_cmp("v00", "v0a"), Less);
    }

    #[test]
    fn reports_local_state_warnings_without_network_access() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let sub_source = temp.path().join("sub-source");
        let remote = temp.path().join("origin.git");
        let clone = temp.path().join("clone");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&sub_source).unwrap();
        run_git(&source, &["init", "-q"]);
        run_git(&source, &["config", "user.email", "lager@example.invalid"]);
        run_git(&source, &["config", "user.name", "lager"]);
        run_git(&sub_source, &["init", "-q"]);
        run_git(
            &sub_source,
            &["config", "user.email", "lager@example.invalid"],
        );
        run_git(&sub_source, &["config", "user.name", "lager"]);
        fs::write(sub_source.join("README"), "submodule\n").unwrap();
        run_git(&sub_source, &["add", "README"]);
        run_git(&sub_source, &["commit", "-qm", "initial"]);
        fs::write(source.join("README"), "initial\n").unwrap();
        run_git_args(&[
            "-c",
            "protocol.file.allow=always",
            "-C",
            source.to_str().unwrap(),
            "submodule",
            "add",
            "-q",
            sub_source.to_str().unwrap(),
            "modules/sub",
        ]);
        run_git(&source, &["add", "."]);
        run_git(&source, &["commit", "-qm", "initial"]);
        run_git_args(&[
            "clone",
            "-q",
            "--bare",
            source.to_str().unwrap(),
            remote.to_str().unwrap(),
        ]);
        run_git_args(&[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            clone.to_str().unwrap(),
        ]);
        run_git(&clone, &["config", "user.email", "lager@example.invalid"]);
        run_git(&clone, &["config", "user.name", "lager"]);
        let origin = super::git_output(&clone, &["remote", "get-url", "origin"]).unwrap();

        fs::write(clone.join("stash.txt"), "stashed\n").unwrap();
        run_git(&clone, &["add", "stash.txt"]);
        run_git(&clone, &["stash", "push", "-qm", "preserve"]);
        let stashed = super::inspect_removal(&clone, origin.trim()).unwrap();
        assert!(stashed.iter().any(|warning| warning == "stashes"));
        // A submodule that was never initialized holds nothing to lose.
        assert!(!stashed.iter().any(|warning| warning.contains("submodule")));

        fs::write(clone.join("README"), "staged\n").unwrap();
        run_git(&clone, &["add", "README"]);
        fs::write(clone.join("README"), "unstaged\n").unwrap();
        fs::write(clone.join("new.txt"), "untracked\n").unwrap();
        fs::write(clone.join(".git/info/exclude"), "*.ignored\n").unwrap();
        fs::write(clone.join("local.ignored"), "ignored\n").unwrap();
        let states = super::inspect_removal(&clone, origin.trim()).unwrap();
        for expected in [
            "staged changes",
            "unstaged changes",
            "untracked files",
            "ignored files",
        ] {
            assert!(
                states.iter().any(|warning| warning == expected),
                "missing {expected}: {states:?}"
            );
        }

        run_git(&clone, &["add", "README"]);
        fs::write(clone.join("commit.txt"), "ahead\n").unwrap();
        run_git(&clone, &["add", "commit.txt"]);
        run_git(&clone, &["commit", "-qm", "ahead"]);
        let ahead = super::inspect_removal(&clone, origin.trim()).unwrap();
        let (_, named) = super::proof(&clone, &clone, &clone.join(".git"), None).unwrap();
        assert_eq!(named.len(), 1);
        assert!(named[0].starts_with("branch "), "{named:?}");
        // The ref warning names the branch, so the ahead count does not repeat it.
        assert!(
            ahead
                .iter()
                .any(|warning| warning.starts_with("commits not on any remote: branch "))
        );
        assert!(
            !ahead
                .iter()
                .any(|warning| warning.contains("absent from the remote-tracking ref"))
        );

        run_git(&clone, &["checkout", "-qb", "local-only"]);
        let no_upstream = super::inspect_removal(&clone, origin.trim()).unwrap();
        assert!(no_upstream.iter().any(|warning| warning == "no upstream"));
    }

    #[test]
    fn empty_clone_loses_nothing_until_it_holds_work() {
        let temp = tempfile::tempdir().unwrap();
        let remote = temp.path().join("origin.git");
        let clone = temp.path().join("clone");
        run_git_args(&["init", "-q", "--bare", remote.to_str().unwrap()]);
        run_git_args(&[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            clone.to_str().unwrap(),
        ]);
        let origin = remote.to_str().unwrap();
        assert_eq!(
            super::inspect_removal(&clone, origin).unwrap(),
            Vec::<String>::new()
        );

        fs::write(clone.join("new.txt"), "untracked\n").unwrap();
        let untracked = super::inspect_removal(&clone, origin).unwrap();
        assert_eq!(untracked, ["untracked files"]);
    }

    #[test]
    fn detached_head_is_unsafe_but_clean_attached_clone_is_not() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let remote = temp.path().join("origin.git");
        let clone = temp.path().join("clone");
        fs::create_dir_all(&source).unwrap();
        run_git(&source, &["init", "-q"]);
        run_git(&source, &["config", "user.email", "lager@example.invalid"]);
        run_git(&source, &["config", "user.name", "lager"]);
        fs::write(source.join("README"), "safe\n").unwrap();
        run_git(&source, &["add", "README"]);
        run_git(&source, &["commit", "-qm", "initial"]);
        run_git_args(&[
            "clone",
            "-q",
            "--bare",
            source.to_str().unwrap(),
            remote.to_str().unwrap(),
        ]);
        run_git_args(&[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            clone.to_str().unwrap(),
        ]);
        let origin = super::git_output(&clone, &["remote", "get-url", "origin"]).unwrap();

        let attached = super::inspect_removal(&clone, origin.trim()).unwrap();
        assert!(!attached.iter().any(|warning| warning == "detached HEAD"));

        run_git(&clone, &["checkout", "--detach", "HEAD"]);
        let detached = super::inspect_removal(&clone, origin.trim()).unwrap();
        assert!(detached.iter().any(|warning| warning == "detached HEAD"));
    }

    fn run_git(directory: &std::path::Path, args: &[&str]) {
        let mut command = std::process::Command::new("git");
        command
            .current_dir(directory)
            .args(args)
            .env_remove("GIT_AUTHOR_NAME")
            .env_remove("GIT_AUTHOR_EMAIL")
            .env_remove("GIT_COMMITTER_NAME")
            .env_remove("GIT_COMMITTER_EMAIL");
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn run_git_args(args: &[&str]) {
        let output = std::process::Command::new("git")
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn git_text(directory: &std::path::Path, args: &[&str]) -> String {
        super::captured_text(super::git_at(directory).args(args)).unwrap()
    }

    /// `work` on `main` with one commit, pushed to the bare `remote.git` as its origin.
    fn branch_fixture(temp: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
        let remote = temp.join("remote.git");
        let work = temp.join("work");
        run_git_args(&[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            remote.to_str().unwrap(),
        ]);
        run_git_args(&["init", "-q", "-b", "main", work.to_str().unwrap()]);
        run_git(&work, &["config", "user.email", "lager@example.invalid"]);
        run_git(&work, &["config", "user.name", "lager"]);
        fs::write(work.join("README"), "one\n").unwrap();
        run_git(&work, &["add", "README"]);
        run_git(&work, &["commit", "-qm", "one"]);
        run_git(
            &work,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        run_git(&work, &["push", "-q", "-u", "origin", "main"]);
        (work, remote)
    }

    /// Adds a commit titled `subject` on `branch` without checking it out.
    fn commit_on(work: &std::path::Path, branch: &str, subject: &str) {
        let parent = git_text(work, &["rev-parse", branch]);
        let commit = git_text(
            work,
            &["commit-tree", "HEAD^{tree}", "-p", &parent, "-m", subject],
        );
        run_git(
            work,
            &["update-ref", &format!("refs/heads/{branch}"), &commit],
        );
    }

    #[test]
    fn unmerged_commits_are_those_no_other_branch_and_no_remote_holds() {
        use crate::application::ports::BranchGit;
        let temp = tempfile::tempdir().unwrap();
        let (work, _) = branch_fixture(temp.path());
        let git = super::NativeGit;
        run_git(&work, &["branch", "feat/x"]);
        assert_eq!(git.unmerged_commits(&work, "feat/x").unwrap().len(), 0);
        commit_on(&work, "feat/x", "x one");
        commit_on(&work, "feat/x", "x two");
        let commits = git.unmerged_commits(&work, "feat/x").unwrap();
        let subjects = commits
            .iter()
            .map(|line| line.split_once(' ').unwrap().1)
            .collect::<Vec<_>>();
        assert_eq!(subjects, ["x two", "x one"]);
        // Another local branch holds them, even one whose name starts with the same text.
        run_git(&work, &["branch", "feat/x-2", "feat/x"]);
        assert_eq!(git.unmerged_commits(&work, "feat/x").unwrap().len(), 0);
        commit_on(&work, "feat/x-2", "only on x-2");
        assert_eq!(git.unmerged_commits(&work, "feat/x").unwrap().len(), 0);
        assert_eq!(git.unmerged_commits(&work, "feat/x-2").unwrap().len(), 1);
        run_git(&work, &["branch", "-D", "feat/x-2"]);
        assert_eq!(git.unmerged_commits(&work, "feat/x").unwrap().len(), 2);
        // A remote-tracking branch holds them once they are pushed.
        run_git(&work, &["push", "-q", "origin", "feat/x"]);
        assert_eq!(git.unmerged_commits(&work, "feat/x").unwrap().len(), 0);
    }

    #[test]
    fn branch_commands_switch_create_and_delete_through_native_git() {
        use crate::application::ports::{BranchGit, WorktreeGit};
        let temp = tempfile::tempdir().unwrap();
        let (work, remote) = branch_fixture(temp.path());
        let git = super::NativeGit;
        let head = |work: &std::path::Path| git_text(work, &["rev-parse", "--abbrev-ref", "HEAD"]);

        git.create_branch(&work, "feat/new").unwrap();
        assert_eq!(head(&work), "main");
        assert_eq!(
            git_text(&work, &["rev-parse", "feat/new"]),
            git_text(&work, &["rev-parse", "main"])
        );
        for name in ["-f", "bad..name", "@{-1}", "feat/new"] {
            assert!(git.create_branch(&work, name).is_err(), "{name}");
        }
        assert!(!git.branch_exists(&work, "-f").unwrap());

        git.switch(&work, "feat/new").unwrap();
        assert_eq!(head(&work), "feat/new");
        assert!(git.switch(&work, "-").is_err());
        assert!(git.switch(&work, "absent").is_err());
        assert_eq!(head(&work), "feat/new");

        // A remote branch becomes a new local branch that tracks it.
        let other = temp.path().join("other");
        run_git_args(&[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            other.to_str().unwrap(),
        ]);
        run_git(&other, &["push", "-q", "origin", "main:feat/remote"]);
        run_git(&work, &["fetch", "-q", "origin"]);
        git.switch_tracking(&work, "origin/feat/remote").unwrap();
        assert_eq!(head(&work), "feat/remote");
        assert_eq!(
            git_text(&work, &["rev-parse", "--abbrev-ref", "@{u}"]),
            "origin/feat/remote"
        );

        // A branch that only another branch holds loses nothing, though Git's -d keeps it as
        // unmerged; -D deletes it. The checked-out branch stays.
        git.switch(&work, "main").unwrap();
        commit_on(&work, "feat/new", "only here");
        run_git(&work, &["branch", "keeper", "feat/new"]);
        assert!(git.unmerged_commits(&work, "feat/new").unwrap().is_empty());
        git.delete_branch(&work, "feat/new").unwrap();
        assert!(!git.branch_exists(&work, "feat/new").unwrap());
        assert!(git.branch_exists(&work, "keeper").unwrap());
        assert!(git.delete_branch(&work, "main").is_err());
        assert!(git.branch_exists(&work, "main").unwrap());
        assert!(git.delete_branch(&work, "-D").is_err());

        // The delete holds only while the remote branch is where it was last fetched.
        let seen = git_text(&work, &["rev-parse", "refs/remotes/origin/feat/remote"]);
        run_git(&other, &["config", "user.email", "lager@example.invalid"]);
        run_git(&other, &["config", "user.name", "lager"]);
        run_git(&other, &["fetch", "-q", "origin"]);
        run_git(&other, &["switch", "-q", "feat/remote"]);
        fs::write(other.join("moved"), "moved\n").unwrap();
        run_git(&other, &["add", "moved"]);
        run_git(&other, &["commit", "-qm", "moved"]);
        run_git(&other, &["push", "-q", "origin", "feat/remote"]);
        let rejected = git
            .delete_remote_branch(&work, "origin", "feat/remote", &seen)
            .unwrap_err();
        assert!(rejected.contains("[rejected]"), "{rejected}");
        assert!(!git_text(&remote, &["branch", "--list", "feat/remote"]).is_empty());
        run_git(&work, &["fetch", "-q", "origin"]);
        let seen = git_text(&work, &["rev-parse", "refs/remotes/origin/feat/remote"]);
        git.delete_remote_branch(&work, "origin", "feat/remote", &seen)
            .unwrap();
        assert!(git_text(&remote, &["branch", "--list", "feat/remote"]).is_empty());
        assert!(
            !git.remote_branch_exists(&work, "origin/feat/remote")
                .unwrap()
        );
        let main = git_text(&work, &["rev-parse", "main"]);
        assert!(
            git.delete_remote_branch(&work, "origin", "-x", &main)
                .is_err()
        );
        assert!(
            git.delete_remote_branch(&work, "-o", "main", &main)
                .is_err()
        );
        assert!(
            git.delete_remote_branch(&work, "origin", "main", "-x")
                .is_err()
        );
        assert!(!git_text(&remote, &["branch", "--list", "main"]).is_empty());
    }

    #[test]
    fn remote_only_commits_are_those_no_other_ref_holds_and_never_count_the_remote_head() {
        use crate::application::ports::BranchGit;
        let temp = tempfile::tempdir().unwrap();
        let (work, _) = branch_fixture(temp.path());
        let git = super::NativeGit;
        run_git(&work, &["branch", "feat/x"]);
        commit_on(&work, "feat/x", "x one");
        run_git(&work, &["push", "-q", "origin", "feat/x"]);
        let tip = git_text(&work, &["rev-parse", "refs/remotes/origin/feat/x"]);
        let count = || {
            git.remote_only_commits(&work, "origin", "feat/x", &tip)
                .unwrap()
                .len()
        };
        // The local branch holds the commit.
        assert_eq!(count(), 0);
        run_git(&work, &["branch", "-D", "feat/x"]);
        assert_eq!(count(), 1);
        // The remote's HEAD pointing at the branch holds nothing of its own.
        run_git(
            &work,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/feat/x",
            ],
        );
        assert_eq!(count(), 1);
        // Another remote-tracking branch holds it.
        run_git(
            &work,
            &["push", "-q", "origin", &format!("{tip}:refs/heads/feat/y")],
        );
        assert_eq!(count(), 0);
    }

    #[test]
    fn remote_branch_commands_take_a_remote_name_with_a_slash() {
        use crate::application::ports::{BranchGit, WorktreeGit};
        let temp = tempfile::tempdir().unwrap();
        let (work, _) = branch_fixture(temp.path());
        let mirror = temp.path().join("mirror.git");
        run_git_args(&["init", "-q", "--bare", mirror.to_str().unwrap()]);
        run_git(
            &work,
            &["remote", "add", "team/mirror", mirror.to_str().unwrap()],
        );
        let git = super::NativeGit;
        run_git(&work, &["branch", "feat/z"]);
        commit_on(&work, "feat/z", "z one");
        run_git(&work, &["push", "-q", "team/mirror", "main", "feat/z"]);
        run_git(&work, &["branch", "-D", "feat/z"]);
        // The mirror's HEAD points at the branch, so only the right exclude keeps the count.
        run_git(
            &work,
            &[
                "symbolic-ref",
                "refs/remotes/team/mirror/HEAD",
                "refs/remotes/team/mirror/feat/z",
            ],
        );
        let tip = git_text(&work, &["rev-parse", "refs/remotes/team/mirror/feat/z"]);
        let commits = git
            .remote_only_commits(&work, "team/mirror", "feat/z", &tip)
            .unwrap();
        assert_eq!(commits.len(), 1, "{commits:?}");
        git.delete_remote_branch(&work, "team/mirror", "feat/z", &tip)
            .unwrap();
        assert!(git_text(&mirror, &["branch", "--list", "feat/z"]).is_empty());
        assert!(
            !git.remote_branch_exists(&work, "team/mirror/feat/z")
                .unwrap()
        );
    }
}

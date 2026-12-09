use std::collections::hash_map::DefaultHasher;
use std::ffi::OsStr;
use std::hash::{Hash, Hasher};
use std::io::Read;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

use crate::application::inventory::{
    CheckoutState, InventoryFilesystem, LinkedWorktree, LocalCheckout, LocalScan, ObservationField,
    OriginFact, ROOT_MISSING, ScanDiagnostic,
};

pub struct LocalInventoryFilesystem;

impl InventoryFilesystem for LocalInventoryFilesystem {
    fn destination_state(&self, destination: &Path) -> CheckoutState {
        match std::fs::symlink_metadata(destination) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => CheckoutState::Missing,
            Ok(metadata) if metadata.file_type().is_symlink() => CheckoutState::Unreadable,
            Ok(metadata) if metadata.is_dir() => match std::fs::read_dir(destination) {
                Ok(_) => CheckoutState::Unknown,
                Err(_) => CheckoutState::Unreadable,
            },
            Ok(_) | Err(_) => CheckoutState::Unreadable,
        }
    }

    fn config_revision(&self, path: &Path) -> String {
        match std::fs::metadata(path).and_then(|metadata| {
            let modified = metadata.modified()?;
            let elapsed = modified
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            Ok((metadata.len(), elapsed.as_nanos()))
        }) {
            Ok((length, nanos)) => format!("{}:{length}:{nanos}", path.to_string_lossy()),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }
}

pub struct ScanHandle {
    pub receiver: mpsc::Receiver<ScanEvent>,
    cancel: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl ScanHandle {
    #[cfg(test)]
    pub(crate) fn for_test(receiver: mpsc::Receiver<ScanEvent>) -> Self {
        Self {
            receiver,
            cancel: Arc::new(AtomicBool::new(false)),
            worker: None,
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Cancels the scan and lets its worker finish on its own, without waiting for it.
    pub fn detach(mut self) {
        self.cancel();
        self.worker = None;
    }

    /// Whether the worker has ended or is no longer waited for.
    pub fn finished(&self) -> bool {
        self.worker
            .as_ref()
            .is_none_or(|worker| worker.is_finished())
    }

    /// Cancels the scan and waits for its worker until `deadline`. The worker owns every probe
    /// worker and waits for their children to be reaped; a traversal blocked in a filesystem
    /// call cannot see the cancel flag, so a worker still running at the deadline is left behind.
    pub fn finish_by(&mut self, deadline: std::time::Instant) {
        self.cancel();
        let Some(worker) = self.worker.take() else {
            return;
        };
        while !worker.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if worker.is_finished() {
            let _ = worker.join();
        }
    }
}

/// How long ending background work may hold the caller before it is left behind.
pub const CANCELLATION_BOUND: std::time::Duration = std::time::Duration::from_secs(2);

impl Drop for ScanHandle {
    fn drop(&mut self) {
        self.finish_by(std::time::Instant::now() + CANCELLATION_BOUND);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanContext {
    pub generation: u64,
    pub config_revision: String,
    pub root: PathBuf,
    /// Each checkout's linked worktrees are observed with it.
    pub worktrees: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSnapshot {
    pub path: PathBuf,
    receiver_token: Option<String>,
    content_token: Option<u64>,
}

impl TargetSnapshot {
    fn capture(path: PathBuf) -> Self {
        Self {
            receiver_token: target_metadata_token(&path),
            content_token: config_contents_token(&path),
            path,
        }
    }

    #[cfg(test)]
    pub(crate) fn capture_for_test(path: PathBuf) -> Self {
        Self::capture(path)
    }

    /// This runs on the terminal event owner, so it is limited to metadata identity checks.
    pub fn matches_current(&self) -> bool {
        self.receiver_token == target_metadata_token(&self.path)
    }

    /// Probe workers verify config contents immediately before publishing their observations.
    fn contents_match_current(&self) -> bool {
        self.content_token == config_contents_token(&self.path)
    }

    #[cfg(test)]
    pub(crate) fn contents_match_current_for_test(&self) -> bool {
        self.contents_match_current()
    }
}

pub enum ScanEvent {
    Failure {
        path: PathBuf,
        message: String,
    },
    Discovered {
        path: PathBuf,
        context: ScanContext,
        target: TargetSnapshot,
    },
    Checkout {
        checkout: LocalCheckout,
        context: ScanContext,
        target: TargetSnapshot,
        content_current: bool,
    },
    Diagnostic {
        diagnostic: ScanDiagnostic,
        context: ScanContext,
    },
    Complete {
        incomplete: bool,
        context: ScanContext,
    },
}

fn target_metadata_token(path: &Path) -> Option<String> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    let git_path = path.join(".git");
    let git = std::fs::symlink_metadata(&git_path).ok();
    let config = std::fs::symlink_metadata(git_path.join("config")).ok();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Git commands can update a .git directory's timestamps while probing. Its device/inode
        // identifies a replacement without rejecting the probe's own harmless bookkeeping.
        let identity = |entry: Option<std::fs::Metadata>| {
            entry
                .map(|entry| format!("{}:{}", entry.dev(), entry.ino()))
                .unwrap_or_default()
        };
        let config_identity = config
            .map(|entry| {
                format!(
                    "{}:{}:{}:{}:{}:{}:{}",
                    entry.dev(),
                    entry.ino(),
                    entry.len(),
                    entry.mtime(),
                    entry.mtime_nsec(),
                    entry.ctime(),
                    entry.ctime_nsec()
                )
            })
            .unwrap_or_default();
        Some(format!(
            "{}:{}:{config_identity}",
            identity(Some(metadata)),
            identity(git),
        ))
    }
    #[cfg(not(unix))]
    {
        Some(format!(
            "{:?}:{:?}:{:?}",
            metadata.modified().ok(),
            git.and_then(|marker| marker.modified().ok()),
            config.and_then(|entry| entry.modified().ok())
        ))
    }
}

fn config_contents_token(path: &Path) -> Option<u64> {
    let contents = std::fs::read(path.join(".git/config")).ok()?;
    let mut hasher = DefaultHasher::new();
    contents.hash(&mut hasher);
    Some(hasher.finish())
}

const MAX_CONCURRENT_PROBES: usize = 4;

/// Runs traversal and Git observations away from the terminal owner. Discovered paths are sent
/// to bounded probe workers as traversal finds them, so slow later paths cannot delay early rows.
pub fn start_local_scan(root: PathBuf, worktrees: bool) -> ScanHandle {
    start_local_scan_with_context(ScanContext {
        generation: 1,
        config_revision: root.to_string_lossy().into_owned(),
        root,
        worktrees,
    })
}

pub fn start_local_scan_with_context(context: ScanContext) -> ScanHandle {
    let root = context.root.clone();
    let (sender, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let worker = std::thread::spawn(move || {
        let (paths, path_receiver) = mpsc::channel::<TargetSnapshot>();
        let path_receiver = Arc::new(Mutex::new(path_receiver));
        let mut probes = Vec::new();
        for _ in 0..MAX_CONCURRENT_PROBES {
            let sender = sender.clone();
            let context = context.clone();
            let cancel = Arc::clone(&worker_cancel);
            let path_receiver = Arc::clone(&path_receiver);
            probes.push(std::thread::spawn(move || {
                while !cancel.load(Ordering::Relaxed) {
                    let next = path_receiver
                        .lock()
                        .expect("probe queue lock poisoned")
                        .recv_timeout(std::time::Duration::from_millis(20));
                    let path = match next {
                        Ok(path) => path,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let observed =
                        inspect_checkout(&path.path, context.worktrees, &cancel, |message| {
                            let _ = sender.send(ScanEvent::Failure {
                                path: path.path.clone(),
                                message,
                            });
                        });
                    let Some(checkout) = observed else {
                        continue;
                    };
                    let content_current = path.contents_match_current();
                    let _ = sender.send(ScanEvent::Checkout {
                        checkout,
                        context: context.clone(),
                        target: path,
                        content_current,
                    });
                }
            }));
        }
        let traversal_sender = sender.clone();
        let traversal_context = context.clone();
        let incomplete = Arc::new(AtomicBool::new(false));
        let traversal_incomplete = Arc::clone(&incomplete);
        discover_checkout_paths(
            &root,
            &worker_cancel,
            |path| {
                let target = TargetSnapshot::capture(path);
                traversal_sender
                    .send(ScanEvent::Discovered {
                        path: target.path.clone(),
                        context: traversal_context.clone(),
                        target: target.clone(),
                    })
                    .is_ok()
                    && paths.send(target).is_ok()
            },
            |diagnostic| {
                if diagnostic.incomplete {
                    traversal_incomplete.store(true, Ordering::Relaxed);
                }
                traversal_sender
                    .send(ScanEvent::Diagnostic {
                        diagnostic,
                        context: traversal_context.clone(),
                    })
                    .is_ok()
            },
        );
        drop(paths);
        for probe in probes {
            let _ = probe.join();
        }
        let _ = sender.send(ScanEvent::Complete {
            incomplete: incomplete.load(Ordering::Relaxed),
            context,
        });
    });
    ScanHandle {
        receiver,
        cancel,
        worker: Some(worker),
    }
}

/// Scans `root` to completion; with `worktrees`, each checkout's linked worktrees are observed
/// with it.
pub fn scan_local_repositories(root: &Path, worktrees: bool) -> LocalScan {
    let mut scan = LocalScan::default();
    let handle = start_local_scan(root.to_path_buf(), worktrees);
    while let Ok(event) = handle.receiver.recv() {
        match event {
            ScanEvent::Failure { path, message } => scan.failures.push(ScanDiagnostic {
                path,
                message,
                incomplete: false,
            }),
            ScanEvent::Discovered { path, .. } => scan.pending_paths.push(path),
            ScanEvent::Checkout { checkout, .. } => scan.checkouts.push(checkout),
            ScanEvent::Diagnostic { diagnostic, .. } => {
                scan.incomplete |= diagnostic.incomplete;
                scan.diagnostics.push(diagnostic);
            }
            ScanEvent::Complete { .. } => break,
        }
    }
    scan.complete = true;
    scan.checkouts
        .sort_by(|left, right| left.path.cmp(&right.path));
    scan.diagnostics
        .sort_by(|left, right| left.path.cmp(&right.path));
    scan.failures
        .sort_by(|left, right| left.path.cmp(&right.path));
    scan
}

fn discover_checkout_paths(
    root: &Path,
    cancel: &AtomicBool,
    mut emit_path: impl FnMut(PathBuf) -> bool,
    mut emit_diagnostic: impl FnMut(ScanDiagnostic) -> bool,
) {
    // Follows a root symlink: a dangling link is a missing root, a link to a file is no directory.
    match std::fs::metadata(root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            emit_diagnostic(exclusion(root.to_path_buf(), ROOT_MISSING));
            return;
        }
        Ok(metadata) if !metadata.is_dir() => {
            emit_diagnostic(diagnostic(root.to_path_buf(), "root is not a directory"));
            return;
        }
        _ => {}
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                if !emit_diagnostic(diagnostic(path, format!("unreadable path: {error}"))) {
                    break;
                }
                continue;
            }
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            continue;
        }
        if path.join("HEAD").is_file()
            && path.join("objects").is_dir()
            && path.join("refs").is_dir()
        {
            match git_dir_output(&path, ["rev-parse", "--is-bare-repository"], cancel) {
                Ok(value) if value.trim() == "true" => {
                    if !emit_diagnostic(exclusion(path, "bare repository ignored")) {
                        break;
                    }
                    continue;
                }
                Err(ProbeError::Cancelled) => break,
                Err(error) => {
                    if !emit_diagnostic(diagnostic(
                        path,
                        format!("could not inspect bare repository: {error}"),
                    )) {
                        break;
                    }
                    continue;
                }
                Ok(_) => {}
            }
        }
        let git_marker = path.join(".git");
        if let Ok(marker) = std::fs::symlink_metadata(&git_marker) {
            if marker.is_dir() {
                if !emit_path(path.clone()) {
                    break;
                }
                continue;
            }
            if marker.is_file() {
                if !emit_diagnostic(exclusion(path, "linked worktree or submodule ignored")) {
                    break;
                }
                continue;
            }
        }
        match std::fs::read_dir(&path) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) => stack.push(entry.path()),
                        Err(error) => {
                            if !emit_diagnostic(diagnostic(
                                path.clone(),
                                format!("unreadable directory entry: {error}"),
                            )) {
                                return;
                            }
                        }
                    }
                }
            }
            Err(error) => {
                if !emit_diagnostic(diagnostic(path, format!("unreadable path: {error}"))) {
                    break;
                }
            }
        }
    }
}

/// Observes one checkout on the caller's thread, as a scan does for each path it finds; with
/// `worktrees`, its linked worktrees too.
pub fn probe_checkout(path: &Path, worktrees: bool) -> Option<LocalCheckout> {
    inspect_checkout(path, worktrees, &AtomicBool::new(false), |_| {})
}

/// Observes the linked worktree at `path` on the caller's thread, as a discovery does.
pub fn probe_worktree(path: &Path) -> Option<LinkedWorktree> {
    let cancel = AtomicBool::new(false);
    Some(LinkedWorktree {
        branch: observe_branch(path, &cancel, "branch", &mut |_| {})?,
        changes: observe_changes(path, &cancel, "status", &mut |_| {})?,
        path: path.to_path_buf(),
    })
}

/// What a worktree discovery reports, each with the generation it was started for.
pub enum WorktreeEvent {
    /// The linked worktrees of the primary checkout at `primary`, observed.
    Found {
        generation: u64,
        primary: PathBuf,
        worktrees: Vec<LinkedWorktree>,
    },
    Failure {
        generation: u64,
        path: PathBuf,
        message: String,
    },
    Complete {
        generation: u64,
    },
}

/// A running worktree discovery; dropping it cancels the Git observations still running.
pub struct WorktreeDiscovery {
    pub receiver: mpsc::Receiver<WorktreeEvent>,
    cancel: Arc<AtomicBool>,
}

impl Drop for WorktreeDiscovery {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Observes the linked worktrees of each primary checkout in `primaries` away from the
/// terminal owner, after a scan that left them out.
pub fn start_worktree_discovery(primaries: Vec<PathBuf>, generation: u64) -> WorktreeDiscovery {
    let (sender, receiver) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    std::thread::spawn(move || {
        for primary in primaries {
            let mut failures = Vec::new();
            let observed = observe_worktrees(&primary, &worker_cancel, &mut |message| {
                failures.push(message)
            });
            let Some(worktrees) = observed else {
                return;
            };
            for message in failures {
                let _ = sender.send(WorktreeEvent::Failure {
                    generation,
                    path: primary.clone(),
                    message,
                });
            }
            if sender
                .send(WorktreeEvent::Found {
                    generation,
                    primary,
                    worktrees,
                })
                .is_err()
            {
                return;
            }
        }
        let _ = sender.send(WorktreeEvent::Complete { generation });
    });
    WorktreeDiscovery { receiver, cancel }
}

fn inspect_checkout(
    path: &Path,
    worktrees: bool,
    cancel: &AtomicBool,
    mut failed: impl FnMut(String),
) -> Option<LocalCheckout> {
    let origin = match git_output(path, ["remote", "get-url", "origin"], cancel) {
        Ok(origin) => OriginFact::of_url(origin.trim().to_owned()),
        Err(ProbeError::Cancelled) => return None,
        Err(error @ ProbeError::Exit { code: Some(2), .. }) => {
            match git_output(path, ["remote"], cancel) {
                Ok(remotes) if !remotes.lines().any(|remote| remote == "origin") => {
                    OriginFact::Absent
                }
                Err(ProbeError::Cancelled) => return None,
                Ok(_) | Err(_) => {
                    failed(format!("origin: {error}"));
                    OriginFact::Error(error.to_string())
                }
            }
        }
        Err(error) => {
            failed(format!("origin: {error}"));
            OriginFact::Error(error.to_string())
        }
    };
    let identity = match &origin {
        OriginFact::Supported { identity, .. } => Some(identity.clone()),
        _ => None,
    };
    let branch = observe_branch(path, cancel, "branch", &mut failed)?;
    let changes = observe_changes(path, cancel, "status", &mut failed)?;
    let worktrees = if worktrees {
        observe_worktrees(path, cancel, &mut failed)?
    } else {
        Vec::new()
    };
    Some(LocalCheckout {
        path: path.to_path_buf(),
        identity,
        origin,
        branch,
        changes,
        worktrees,
    })
}

/// The linked worktrees of the primary checkout at `path`, each observed as a checkout is;
/// `None` once cancelled. A failure is reported naming the worktree.
fn observe_worktrees(
    path: &Path,
    cancel: &AtomicBool,
    failed: &mut impl FnMut(String),
) -> Option<Vec<LinkedWorktree>> {
    let mut worktrees = Vec::new();
    for worktree in linked_worktrees(path) {
        let name = worktree
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        worktrees.push(LinkedWorktree {
            branch: observe_branch(
                &worktree,
                cancel,
                &format!("branch of worktree {name}"),
                failed,
            )?,
            changes: observe_changes(
                &worktree,
                cancel,
                &format!("status of worktree {name}"),
                failed,
            )?,
            path: worktree,
        });
    }
    Some(worktrees)
}

/// The branch of the working tree at `path`; `None` once cancelled. A failure is reported as
/// `field` and kept as an error.
fn observe_branch(
    path: &Path,
    cancel: &AtomicBool,
    field: &str,
    failed: &mut impl FnMut(String),
) -> Option<ObservationField> {
    match branch_output(path, cancel) {
        Ok(branch) => Some(ObservationField::Known(branch.trim().to_owned())),
        Err(ProbeError::Cancelled) => None,
        Err(error) => {
            failed(format!("{field}: {error}"));
            Some(ObservationField::Error(error.to_string()))
        }
    }
}

/// The changes of the working tree at `path`, as [`observe_branch`] observes its branch.
fn observe_changes(
    path: &Path,
    cancel: &AtomicBool,
    field: &str,
    failed: &mut impl FnMut(String),
) -> Option<ObservationField> {
    match git_output(
        path,
        ["status", "--porcelain=v1", "--untracked-files=all"],
        cancel,
    ) {
        Ok(status) if status.trim().is_empty() => Some(ObservationField::Clean),
        Ok(status) => Some(ObservationField::Dirty(format!(
            "{} modified",
            status.lines().count()
        ))),
        Err(ProbeError::Cancelled) => None,
        Err(error) => {
            failed(format!("{field}: {error}"));
            Some(ObservationField::Error(error.to_string()))
        }
    }
}

/// The working trees of the linked worktrees Git keeps for the primary checkout at `path`,
/// sorted by path. Each `<path>/.git/worktrees/<id>/gitdir` names the `.git` file of one, as an
/// absolute path or one relative to its own directory. A worktree whose `.git` file is gone
/// is left out, and a primary without linked worktrees costs one directory read. Git records
/// real paths, so a worktree below the real folder holding the primary is named below that
/// folder as the scan found it.
fn linked_worktrees(path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(path.join(".git").join("worktrees")) else {
        return Vec::new();
    };
    let mut worktrees = entries
        .flatten()
        .filter_map(|entry| {
            let named = std::fs::read_to_string(entry.path().join("gitdir")).ok()?;
            let marker = crate::application::worktrees::absolute(
                &entry.path(),
                Path::new(named.trim_end_matches(['\n', '\r'])),
            );
            marker
                .is_file()
                .then(|| marker.parent().map(Path::to_path_buf))?
        })
        .collect::<Vec<_>>();
    if let Some(folder) = path.parent().filter(|_| !worktrees.is_empty())
        && let Ok(real) = std::fs::canonicalize(folder)
    {
        for worktree in &mut worktrees {
            if let Ok(rest) = worktree.strip_prefix(&real) {
                *worktree = folder.join(rest);
            }
        }
    }
    worktrees.sort();
    worktrees
}

fn branch_output(path: &Path, cancel: &AtomicBool) -> Result<String, ProbeError> {
    match git_output(path, ["symbolic-ref", "--quiet", "--short", "HEAD"], cancel) {
        Err(ProbeError::Exit {
            code: Some(1),
            stderr,
        }) if stderr.is_empty() => {
            git_output(path, ["rev-parse", "--short", "--verify", "HEAD"], cancel)
                .map(|commit| format!("detached HEAD {}", commit.trim()))
        }
        result => result,
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ProbeError {
    #[error("cancelled")]
    Cancelled,
    #[error("{1}")]
    Spawn(std::io::ErrorKind, String),
    #[error("{0}")]
    Failed(String),
    #[error("git command failed (exit {code:?}): {stderr}")]
    Exit { code: Option<i32>, stderr: String },
}

impl From<std::io::Error> for ProbeError {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

fn git_output<const N: usize>(
    directory: &Path,
    args: [&str; N],
    cancel: &AtomicBool,
) -> Result<String, ProbeError> {
    let mut command = Command::new("git");
    command.args(["-C"]).arg(directory).args(args);
    clean_git_environment(&mut command);
    command_output(command, cancel)
}

fn git_dir_output<const N: usize>(
    directory: &Path,
    args: [&str; N],
    cancel: &AtomicBool,
) -> Result<String, ProbeError> {
    let mut command = Command::new("git");
    command.arg("--git-dir").arg(directory).args(args);
    clean_git_environment(&mut command);
    command_output(command, cancel)
}

pub(crate) fn clean_git_environment(command: &mut Command) {
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_NAMESPACE",
        "GIT_PREFIX",
    ] {
        command.env_remove(OsStr::new(name));
    }
    // Without this `git status` refreshes the index under index.lock, racing the user's own Git.
    command.env("GIT_OPTIONAL_LOCKS", "0");
}

pub(crate) fn command_output(
    mut command: Command,
    cancel: &AtomicBool,
) -> Result<String, ProbeError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(ProbeError::Cancelled);
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // Background probes get their own process group. A Git wrapper can leave descendants holding
    // the capture pipes, so killing only the immediate child would make reader joins unbounded.
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|error| ProbeError::Spawn(error.kind(), error.to_string()))?;
    let stdout = child.stdout.take().expect("stdout was piped");
    let stderr = child.stderr.take().expect("stderr was piped");
    let read = |mut pipe: std::process::ChildStdout| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).map(|_| bytes)
        })
    };
    let stdout_reader = read(stdout);
    let stderr_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut pipe = stderr;
        pipe.read_to_end(&mut bytes).map(|_| bytes)
    });
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            #[cfg(unix)]
            terminate_background_group(child.id());
            #[cfg(not(unix))]
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err(ProbeError::Cancelled);
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    // The immediate parent can exit while a descendant still owns the capture pipes. These
    // probes have a dedicated process group, so ending that owned group before joining readers
    // prevents a successful parent status from becoming an unbounded pipe wait.
    #[cfg(unix)]
    terminate_background_group(child.id());
    let stdout = stdout_reader
        .join()
        .map_err(|_| ProbeError::Failed("stdout reader panicked".to_owned()))??;
    let stderr = stderr_reader
        .join()
        .map_err(|_| ProbeError::Failed("stderr reader panicked".to_owned()))??;
    if status.success() {
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&stderr).trim().to_owned();
        Err(ProbeError::Exit {
            code: status.code(),
            stderr,
        })
    }
}

#[cfg(unix)]
fn terminate_background_group(pid: u32) {
    if let Some(pid) = rustix::process::Pid::from_raw(pid as i32) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

fn diagnostic(path: PathBuf, message: impl Into<String>) -> ScanDiagnostic {
    ScanDiagnostic {
        path,
        message: message.into(),
        incomplete: true,
    }
}

fn exclusion(path: PathBuf, message: impl Into<String>) -> ScanDiagnostic {
    ScanDiagnostic {
        path,
        message: message.into(),
        incomplete: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[cfg(unix)]
    #[test]
    fn receiver_target_validation_uses_metadata_not_config_contents() {
        let temp = tempfile::tempdir().unwrap();
        let checkout = temp.path().join("checkout");
        std::fs::create_dir_all(checkout.join(".git")).unwrap();
        let config = checkout.join(".git/config");
        std::fs::write(&config, "origin = old\n").unwrap();
        let target = TargetSnapshot::capture(checkout);

        // Keep the config length stable while changing the existing inode in place.
        std::fs::write(config, "origin = new\n").unwrap();

        assert!(!target.matches_current());
        assert!(!target.contents_match_current());
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_kills_descendants_holding_capture_pipes() {
        let cancel = Arc::new(AtomicBool::new(false));
        let command_cancel = Arc::clone(&cancel);
        let started = Instant::now();
        let command = std::thread::spawn(move || {
            let mut command = Command::new("sh");
            command.args(["-c", "(sleep 10) & wait"]);
            command_output(command, &command_cancel)
        });
        std::thread::sleep(Duration::from_millis(50));
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(command.join().unwrap(), Err(ProbeError::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn successful_parent_exit_reaps_descendant_holding_capture_pipes() {
        let temp = tempfile::tempdir().unwrap();
        let pid_file = temp.path().join("descendant-pid");
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let mut command = Command::new("sh");
        command.args([
            "-c",
            &format!("(sleep 60) & echo $! > {} ; exit 0", pid_file.display()),
        ]);
        assert!(command_output(command, &cancel).is_ok());
        assert!(started.elapsed() < Duration::from_secs(2));
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        let exists = || {
            Command::new("sh")
                .args(["-c", &format!("kill -0 {}", pid.trim())])
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !exists(),
            "managed descendant still exists after successful parent exit"
        );
    }

    #[test]
    fn a_relative_origin_keeps_its_written_text_and_gives_an_identity() {
        let temp = tempfile::tempdir().unwrap();
        let repository = temp.path().join("local/relative");
        for args in [
            vec!["init", "-q", repository.to_str().unwrap()],
            vec![
                "-C",
                repository.to_str().unwrap(),
                "remote",
                "add",
                "origin",
                "../relative-origin",
            ],
        ] {
            let output = Command::new("git")
                .args(args)
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let checkout = inspect_checkout(&repository, false, &AtomicBool::new(false), |failure| {
            panic!("{failure}")
        })
        .expect("not cancelled");
        assert_eq!(checkout.origin.display(), "../relative-origin");
        assert_eq!(
            checkout.origin,
            OriginFact::of_url("../relative-origin".to_owned())
        );
        let identity = checkout
            .identity
            .expect("a relative origin has an identity");
        assert!(identity.ends_with("/relative-origin"), "{identity}");
    }

    #[test]
    fn dirty_git_status_larger_than_a_pipe_completes() {
        let temp = tempfile::tempdir().unwrap();
        let repository = temp.path().join("repository");
        let init = Command::new("git")
            .arg("init")
            .arg("-q")
            .arg(&repository)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .unwrap();
        assert!(
            init.status.success(),
            "{}",
            String::from_utf8_lossy(&init.stderr)
        );
        for index in 0..5_000 {
            std::fs::write(
                repository.join(format!(
                    "untracked-{index:04}-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
                )),
                "x",
            )
            .unwrap();
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (sender, receiver) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let result = git_output(
                &repository,
                ["status", "--porcelain=v1", "--untracked-files=all"],
                &worker_cancel,
            );
            let _ = sender.send(result);
        });
        let deadline = Duration::from_secs(30);
        let result = match receiver.recv_timeout(deadline) {
            Ok(result) => result.map_err(|error| format!("real Git status failed: {error}")),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Do not merely time out the assertion: cancel the managed Git process, require
                // its worker to report cleanup, then fail after joining it below.
                cancel.store(true, Ordering::Relaxed);
                match receiver.recv_timeout(deadline) {
                    Ok(Err(error)) => Err(format!(
                        "real large Git status exceeded its independent deadline; cleanup: {error}"
                    )),
                    Ok(Ok(_)) => {
                        Err("large status completed only after watchdog cancellation".to_owned())
                    }
                    Err(error) => Err(format!(
                        "large-status watchdog could not cancel and reap Git: {error}"
                    )),
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("large-status worker disconnected before reporting".to_owned())
            }
        };
        worker.join().expect("large-status worker panicked");
        let output = result.unwrap_or_else(|error| panic!("{error}"));
        assert!(output.len() > 200_000, "status output was not pipe-sized");
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_pipe_drains_accept_large_status_output() {
        let cancel = AtomicBool::new(false);
        let mut command = Command::new("sh");
        command.args(["-c", "yes status | head -c 200000"]);
        assert_eq!(command_output(command, &cancel).unwrap().len(), 200000);
    }
}

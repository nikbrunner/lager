# Exit codes

- `0`: success, no-op, empty candidate set, or an explicitly skipped removal.
- `1`: configuration, provider, Git, hook, filesystem, or aggregate operation failure.
- `2`: invalid usage, missing non-TTY confirmation/registration choice, a picker command without repositories outside a TTY, or unsupported command/flag.
- `130`: picker or repository interaction cancellation (Esc or Ctrl-C), or a completed
  native Git/hook child reported as interrupted by SIGINT or exiting with
  status `130`.

For `tui`, normal-mode `q` or popup Ctrl-Q perform a normal
quit, except while a batch runs, when they do nothing: `1` if discovery, observation or another operational failure occurred in
the run, including
failures followed by successful refresh; otherwise `0`. Informational exclusions,
deliberate background-work cancellation and a configuration changed on disk that
fails to load automatically do not count as failures. A
cancelled confirmation and a cancelled batch do not count either; blocked and
failed batch targets do. A session that fails to open on a running Rex counts, as do a list of
sessions that fails on a running Rex, a session that fails to close on a running
Rex after its worktree or checkout was removed, and a session record file that cannot be
read or written; a missing or stopped Rex does not. When Enter or Show session in the `s` popup has opened a session, the inventory closes with
the status of a normal quit. Non-TTY
use and invalid flags exit `2` before raw mode;
fatal startup/configuration errors exit `1`. In Unix binary inventory runs,
Ctrl-C or SIGINT exits `130`, SIGTERM `143` and SIGHUP `129` (128 plus the
signal number). The terminal is restored first; the local scan and the provider
requests then share one 2-second budget to end, and work still running after it,
such as a scan held in a blocking filesystem call, is left behind. Every exit
route does the same. SIGQUIT and SIGTSTP keep their default actions.
While a clone or hook owns the terminal, Ctrl-C interrupts it and the batch, and
a child that reports an interruption or exits `130` does the same: the run
exits `130` without returning to the inventory, and completed targets keep their
checkouts and registrations. SIGTERM or SIGHUP during that time takes effect when
the child returns; the inventory then exits `143` or `129`.

For `worktree`, `1` covers a repository that cannot be found, a refused
destination or branch, a branch that is checked out in another worktree, a blocked removal, local losses other than ignored files without `--force`, a
worktree that changed after its summary was shown, a failed Git command, any
entry in the `errors` of `worktree list --json` or `worktree branches --json`, a session flag without a
`[session]` section, and a session that fails after its worktree was created or
removed. `2` covers invalid `NAME` or
branch names, a `--branch` whose last segment gives no valid `NAME` when none is passed, a missing `NAME` without `--branch`, `--start` without a new branch, `worktree list` or `worktree branches` outside a
repository without a target, `worktree_path` placement with `{relative}` of a
primary checkout outside `root` without `--path`, and `worktree remove` without `--yes` outside a
terminal. Declining the removal question exits `0`; Ctrl-C at it exits `130`.

For `remove --close-session`, `1` also covers a missing `[session]` section, before anything is removed, and a session that fails to close after its checkout was removed, including Rex that is missing or stopped, even when no session was recorded for the checkout; the other repositories are still removed. A removed checkout without a session exits `0`.

For `session`, `0` covers a created, existing, opened or closed session, a `close` that finds no session, and a picker with nothing to offer. `1` covers a missing `[session]` section, an invalid configuration, Rex that is not installed or not running, a Rex call that fails, a missing checkout, a `NAME` that matches no linked worktree or several, a record file that cannot be locked, read or written, an `fzf` that is missing or fails, and a root the `open` picker cannot resolve or walk. `2` covers invalid arguments, `open` or `close` without `REPOSITORY` outside a terminal, and more than one picked checkout. `130` covers a cancelled picker.

Native Git and hooks inherit stdin, stdout, and stderr; under `worktree add --json`
their stdout goes to stderr. Ordinary child failures
return aggregate status `1` and allow independent later targets to run.
An observed child cancellation stops the batch: later targets do not run, and a cancelled clone is
not registered and does not run its hook. Completed clones and configuration
changes remain; cancellation is not a rollback. A cancelled hook can therefore
leave its clone and declaration intact.

Repository commands leave signal handling, foreground process groups and job
control to the OS, shell and native programs. They do not forward signals sent
only to Lager; an external signal can terminate Lager before it observes a child
result or performs cleanup. `lager::cli::run()` installs no signal handlers for
library callers. `lager::cli::run_binary()` scopes its interruption policy to
inventory and restores previous signal actions afterward.

`status` (and its aliases `list` and `ls`) exits `0` when the scan finished
and nothing failed. It exits `1` when a path could not be read, a Git
observation failed, or a provider failed with `--remote`: the failures that
make a `tui` run exit `1`. A root that does not exist yet is an empty
scan with a note on stderr and exits `0`; a root that is not a directory
exits `1`. The rows are printed in every case, and each failure is one line on
stderr. Invalid flags exit `2` and invalid configuration exits `1`, both before
any output. With `--json`, only the versioned document is written to stdout;
its `problems` list holds the same failures.

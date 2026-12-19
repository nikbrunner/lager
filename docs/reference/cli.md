# CLI reference

```text
lager [--config PATH] <COMMAND>
```

Lager selects the configuration path in this order:

1. `--config PATH`
2. `LAGER_CONFIG`
3. `$HOME/.config/lager/config.toml`

`--config` and `LAGER_CONFIG` accept any path. The default path is derived from `HOME`, or from the current directory when `HOME` is unavailable.

## Commands

| Command | Syntax | Behavior |
| --- | --- | --- |
| `init` | `init --root ROOT [--create-root\|--no-create-root] [--github\|--no-github]` | Creates a configuration once. It optionally creates the root and adds the GitHub provider. |
| `register` | `register [REPOSITORY]... [--post-clone CMD] [--include-archived]` | Declares repositories or wildcards. A hook belongs to an explicit declaration. |
| `unregister` | `unregister [REPOSITORY]... [--include-archived]` | Removes explicit declarations, or excludes concrete members from matching wildcards. |
| `add` | `add [REPOSITORY]... [--register\|--no-register] [--post-clone CMD] [--include-archived]` | Creates local checkouts. A checkout already at the destination is a no-op that prints `Already cloned REPOSITORY` on stderr. `--post-clone` implies `--register`. |
| `create` | `create <REPOSITORY> [--public] [--description TEXT] [--readme] [--gitignore TEMPLATE] [--license LICENSE] [--template OWNER/REPO] [--no-clone] [--local] [--from DIR] [--register\|--no-register] [--post-clone CMD]` | Creates a repository on GitHub, or with `--local` on this machine only, and checks it out. See [`create`](#create). |
| `remove` | `remove [REPOSITORY]... [--unregister\|--keep-registered] [--yes] [--force] [--close-session]` | Permanently deletes validated local checkouts. `--force` accepts local-state warnings only. `--close-session` closes each removed checkout's session; see [Sessions on `remove` of a checkout](#sessions-on-remove-of-a-checkout). |
| `ensure` | `ensure [--include-archived]` | Creates missing effective declarations sequentially. It never pulls or resets an existing checkout. |
| `hook` | `hook [REPOSITORY]...` | Runs hooks for explicit declarations. Without repositories, it selects explicit declarations. |
| `status`, `list`, `ls` | `status [--remote] [--include-archived] [--registered] [--worktrees] [--json]` | Prints the rows `tui` shows, once its scan has finished: a table, or one JSON document with `--json`. `--remote` expands wildcards through providers; `tui` with remote discovery on shows those rows and adds the providers' unregistered and excluded repositories as candidates. `--registered` keeps declared repositories and wildcard patterns. The rows are repositories only and no linked worktree is observed; `--worktrees` observes each checkout's linked worktrees and lists each below its repository (`├ NAME` or `└ NAME`, with path, branch and status), and a failed worktree observation is then a problem that exits `1`. |
| `tui` | `tui [--remote] [--include-archived]` | Opens the inventory with its repository actions; requires TTY stdin and stdout. `--remote` starts with remote discovery on. |
| `worktree list` | `worktree list [REPOSITORY] [--json]` | Lists the primary checkout and every linked worktree of one repository. |
| `worktree branches` | `worktree branches [REPOSITORY] [--remote] [--json]` | Lists the local branches of one repository, or with `--remote` its remote-tracking branches, newest commit first. |
| `worktree add` | `worktree add <REPOSITORY> [NAME] [--branch EXISTING \| --new-branch NEW] [--start REF] [--path PATH] [--fetch] [--open-session \| --create-session] [--json]` | Creates a linked worktree through `git worktree add`. |
| `worktree remove` | `worktree remove <PATH> [--yes] [--force] [--close-session]` | Removes one linked worktree through `git worktree remove` and keeps its branch. |
| `session open` | `session open [REPOSITORY] [NAME]` | Shows the checkout's terminal session in Rex, creating it first when there is none. |
| `session create` | `session create <REPOSITORY> [NAME] [--json]` | Creates the checkout's session without showing it. |
| `session close` | `session close [REPOSITORY] [NAME]` | Closes the checkout's session. |
| `session list` | `session list [--json]` | Lists the checkouts that have a session. |
| `skill` | `skill [install]` | Prints the usage guide for agents. `skill install` writes the agent skill to `$HOME/.agents/skills/lager`. |

`list` and `ls` are visible aliases of `status`. All three names accept the same arguments, options, and configuration selection, and produce identical output and exit statuses.

`status` needs no terminal. It scans the root the way `tui` does, through Git with optional locks off, and writes nothing to the configuration or to any repository. The table has the columns of the full inventory grid (repository, owner, local, branch, status, registration) with the same cell text, ordered by owner and then repository name as the grid is, aligned with two spaces, never truncated. A repository the provider reports as archived reads `NAME [archived]` in the repository column. An empty inventory prints the header only. A root that does not exist yet, or a symlink to nothing, is an empty, complete scan: the declared rows read `missing`, stderr gets one note such as `lager: ~/repos: root does not exist yet`, and the exit status is `0`. A root that is a plain file, or a symlink to one, is a problem. Each problem (an unreadable path, a root that is not a directory, a failed Git observation, a failed provider) is one line on stderr, and the rows are still printed. See [status JSON](status-json.md) for the document.

Repository arguments accept canonical IDs such as `github.com/org/project`, GitHub shorthand such as `org/project`, and full SCP, SSH, HTTP(S), or file clone URLs. Canonical IDs and GitHub shorthand become SSH clone URLs.

Explicit clone references retain their transport and text, with or without a
`.git` suffix. SCP accepts ordinary `USER@HOST:PATH` usernames (not only `git`);
SSH URLs retain custom usernames and ports. Canonical IDs and GitHub shorthand
clone over SSH with the `ssh_user` and `ssh_port` of the provider configured for
their host, and with user `git` on port 22 without a provider (see
[configuration](config.md)).
Only HTTP(S) `/projects/PROJECT/repos/REPO/browse` URLs, optionally with one
trailing slash, are browser conveniences: these become
`ssh://git@HOST:7999/PROJECT/REPO.git`. Neighboring `/archive` and `/browse/src`
paths remain literal clone URLs.

HTTP(S) userinfo (including username-only tokens), passwords in any scheme,
all file-URL userinfo, and all queries/fragments are rejected. A rejected
reference aborts argument preflight before prompts, writes, or subprocesses,
without echoing its value. Use credential helpers or SSH authentication instead
of embedding credentials. See [configuration](config.md) for loaded-config behavior.

## Defaults and interactive behavior

| Situation | Default behavior |
| --- | --- |
| `init` in a terminal without `--root` | Prompts with `repos`. |
| `init` without a root-creation choice | Prompts to create the root, default yes. |
| `init` without a GitHub choice | Prompts to configure GitHub, default yes. |
| `register`, `unregister`, `add`, or `hook` without repositories | Uses `fzf --multi` to select candidates. Outside a TTY it exits `2` with `lager: COMMAND requires a repository outside a TTY` and starts no `fzf`. |
| `session open` or `session close` without `REPOSITORY` | Uses `fzf` to pick one checkout; see [Picking the checkout](#picking-the-checkout). |
| `remove` without repositories | Uses `fzf` to select local checkouts that have an `origin`; guards run after selection. Outside a TTY, after the flag check, it exits `2` with `lager: remove requires a repository outside a TTY` and starts no `fzf`. |
| Interactive `register` without `--post-clone` | Asks whether to add a hook for each repository, default no. |
| Interactive `add` without a registration choice | Asks whether to register each successful checkout, default yes, then offers its hook. |
| Interactive `create` without a registration choice | Without `--local`, asks before anything is created whether to register the new repository, default yes, then offers its hook. With `--no-clone` it asks only whether to register. |
| Interactive `remove` without `--yes` | Asks to remove each existing checkout, default no. |
| Interactive `remove` without a registration choice | Asks whether to unregister after successful or absent disk removal, default yes. |
| `status` without `--remote` | Reads configuration and disk only. Wildcard members appear only where a checkout exists. |
| `status` without `--json` | Prints an aligned table with a header row. |

`init` still writes the configuration when Git, `fzf`, or authenticated `gh` is missing. It reports those missing tools on stderr.

### Registration batches

`register` collects all per-repository hook choices before committing one atomic
configuration update, whether references come from arguments or the picker.
Invalid references, conflicting hooks, or cancelled prompts leave the original
configuration unchanged. Cancellation exits 130.

Successful batches report `added` or `already managed` for each input in order.
Equivalent repeated references are no-ops after the first change. Retrying the
same batch is safe. `add` and `ensure` retain per-target behavior; they are not
all-or-nothing clone batches.

## `create`

```text
lager create <REPOSITORY> [--public] [--description TEXT] [--readme] [--gitignore TEMPLATE]
             [--license LICENSE] [--template OWNER/REPO] [--no-clone] [--local]
             [--from DIR] [--register|--no-register] [--post-clone CMD]
```

`create` makes one repository. `REPOSITORY` is exactly one `owner/name` reference, parsed as every other command parses one; `owner/name` is on `github.com`. A wildcard, a name with more or fewer than two segments, or a leading `-` is refused.

On GitHub, `create` needs `create` in the provider's [`remote_actions`](config.md) and a logged-in `gh`. It refuses a checkout path that is taken and a name GitHub already has, before it creates anything. It then runs `gh repo create`, clones the new repository into the root, and declares it as `--register` or `--post-clone` ask. Output is `REPOSITORY: created`.

| Flag | Effect |
| --- | --- |
| `--public` | Creates the repository as public. It is private otherwise. |
| `--description TEXT` | Sets the description. |
| `--readme` | Starts the repository with a README. |
| `--gitignore TEMPLATE` | Starts the repository with the named `.gitignore` template, such as `Rust`. |
| `--license LICENSE` | Starts the repository with the named license, such as `mit`. |
| `--template OWNER/REPO` | Makes the repository from a template repository on the same host. |
| `--no-clone` | Creates the repository on GitHub and does not clone it. `--register` still declares it, without a checkout. |
| `--local` | Runs `git init` at `<root>/<owner>/<name>` and creates nothing on GitHub. |
| `--from DIR` | Publishes the repository in `DIR` instead of creating an empty one. |
| `--register`, `--no-register`, `--post-clone CMD` | As on `add`: declare the repository, do not, or declare it and run `CMD` in the new checkout. |

Each value reaches `gh` as one argument, such as `--gitignore=Rust`, so a value that starts with `-` stays a value.

`--template` conflicts with `--readme`, `--gitignore` and `--license`, because GitHub takes those from the template. Lager reads the template with `gh repo view` before it creates anything, and refuses a template it cannot read with `template OWNER/REPO not found or not readable on HOST`, exit `1`.

`--no-clone` creates the repository on GitHub and stops there: no checkout appears under the root. `--register` then declares the repository without a checkout and prints `added`; `--no-register` declares nothing. Outside a terminal one of the two is required, and in a terminal `create` asks whether to register. `--no-clone` conflicts with `--local`, `--from` and `--post-clone`, since there is no checkout to run a hook in.

`--from DIR` publishes the Git repository at `DIR`, which needs a commit and no remote. It sets `origin`, pushes, moves `DIR` into its checkout path and declares it as `--register` or `--post-clone` ask; it clones nothing. It takes `--public` and `--description`, and conflicts with `--local`, `--readme`, `--gitignore`, `--license`, `--template` and `--no-clone`. Output is `REPOSITORY: published`. A `DIR` that is not ready, such as one with no commit, with a remote, or inside the root, is refused before GitHub is touched.

`--local` needs no provider and no `create` in `remote_actions`. It checks the reference and the destination as the other forms do, creates `<root>/<owner>/<name>` with `git init`, and prints `REPOSITORY: created PATH`. The repository has no origin and no declaration; a clone and a declaration need a remote. `--local` conflicts with `--public`, `--description`, `--readme`, `--gitignore`, `--license`, `--template`, `--no-clone`, `--from`, `--register`, `--no-register` and `--post-clone`. Outside a terminal it needs no registration flag.

Without `--local`, `create` asks in a terminal whether to register, default yes, before it touches GitHub, so cancelling creates nothing. Outside a terminal it requires exactly one of `--register` or `--no-register`, unless `--post-clone` supplies registration, and exits `2` without it. A clone that fails after the repository was created exits `1` and names the repository and the `lager add` command that finishes the job.

## What `remove` proves

`remove` deletes a checkout without `--force` only when it can show that nothing is lost. Each part it cannot show is a warning with a name. In a terminal Lager lists the warnings one per line and asks whether to force the removal; outside a terminal it exits `1` with `lager: REPOSITORY: unsafe local state: WARNING; WARNING; rerun with --force to accept these losses`. With `--force` it prints `lager: REPOSITORY: removing with --force; this is lost: WARNING; WARNING` on stderr before it deletes, without the commands in brackets.

Ignored files alone are no warning that needs a yes, since Git is told to leave them out. `remove` deletes such a checkout without `--force`, prints `lager: REPOSITORY: this is lost: ignored files` on stderr and, in a terminal, still asks `Remove PATH permanently?`. Ignored files beside any other warning are listed with it, and the other warning needs `--force`. A submodule's ignored files (`submodule PATH: ignored files`) need `--force`. `remove --remote` and the Delete popup follow the same rule.

| Warning | What Lager found |
| --- | --- |
| `staged changes`, `unstaged changes`, `untracked files`, `ignored files` | `git status` lists them. A submodule checked out at another commit than the recorded one counts whatever `submodule.NAME.ignore` or `diff.ignoreSubmodules` say. |
| `tracked files hidden from git status (skip-worktree or assume-unchanged)` | A tracked file with one of these marks is present. Git's status skips it, edited or not. |
| `nested repository PATH` | A directory in the checkout holds a `.git` entry of its own. |
| `stashes` | The stash holds an entry. |
| `detached HEAD`, `unsafe branch tip`, `no upstream` | HEAD names no branch, no commit, or a branch without an upstream. A repository with no refs at all, such as a fresh clone of an empty repository, has no commit to lose and gets neither of the last two. |
| `local commits absent from the remote-tracking ref` | The branch is ahead of its upstream, and the ref warning does not list it already. |
| `commits not on any remote: branch NAME, tag NAME, REF` | The commit a local branch, tag or other ref names is reachable from no remote-tracking ref as of the last fetch. Refs under `refs/prefetch/` are copies of remote refs and are not listed. A branch whose upstream is another local branch is listed here. So is a tag fetched from the remote whose commit no remote branch holds. A warning with more than eight refs ends with the number of the rest. |
| `submodule PATH: WARNING` | An initialized submodule fails the same proof as the checkout, nested submodules included. In a submodule the commit HEAD names counts as a ref, listed as `HEAD`, because Git checks submodules out detached. A shallow submodule whose commit is below the tip it fetched reads as `HEAD` not on any remote, since its history does not reach a remote-tracking ref; `--force` accepts it. |
| `submodule repositories in .git/modules: NAME` | Git keeps a submodule's repository there that no initialized submodule uses, as after `git submodule deinit`. |
| `submodule state is unknown: REASON` | Git could not answer, or an unpopulated submodule directory holds files that Git does not report. |
| `stopped rebase (git rebase --continue or git rebase --abort)`, `stopped git am (git am --continue or git am --abort)`, `merge in progress (...)`, `cherry-pick in progress (...)`, `revert in progress (...)`, `unfinished sequence of picks or reverts (...)`, `bisect in progress (git bisect reset)` | The Git directory holds the state of that operation. The commands in brackets finish it or drop it. |
| `autostash of a stopped rebase`, `autostash of a stopped merge`, `autostash of an interrupted checkout` | Git set local changes aside in the Git directory and has not put them back. |
| `unknown entries in .git: NAME, NAME` | The Git directory has a top-level entry that Git does not keep there in normal use and that holds something, such as the state of another tool. An empty file or directory is not listed, nor are `CLAUDE_BASE` and `opencode`, which hold only an id a coding agent keeps. |

The commits part reads the real objects, without replacement refs or grafts, so neither can make a commit look pushed. The Git-directory part reads top-level entries only. A checkout's Git directory holds without a warning `HEAD`, `config`, `config.worktree`, `description`, `index`, `objects`, `refs`, `reftable`, `packed-refs`, `info`, `hooks`, `logs`, `FETCH_HEAD`, `ORIG_HEAD`, `COMMIT_EDITMSG`, `REBASE_HEAD`, `AUTO_MERGE`, `gc.log`, `shallow`, `lfs`, `fsmonitor--daemon`, any `.ipc` socket, `CLAUDE_BASE`, `opencode` and `modules`. A symlink in `modules` counts as an unused submodule repository. The Git directory of a linked worktree has its own set, listed under [`worktree remove`](#worktree-remove).

Two inspections of the same checkout give the same warnings, word for word. The inventory lists them as the losses of a target.

The proof covers what the remote-tracking refs held at the last fetch; Lager does not contact the remote, so a branch deleted there after the last fetch still counts as pushed. Commits that only a reflog reaches, the names of local branches and tags whose commits a remote holds, local configuration, and the files inside `info/`, `logs/`, `hooks/` and `lfs/` (custom hooks, notes in `info/`, LFS objects never uploaded) go with the checkout unnamed: of the Git directory only the top-level entries are read.

### Sessions on `remove` of a checkout

`--close-session` closes the [session](#sessions) of each checkout once `remove` has removed it, with or without `--remote`. After the `REPOSITORY: removed` line, or `REPOSITORY: deleted remote, removed, …` with `--remote`, comes `Closed session LABEL`, or `No session for PATH` when the checkout has no live session. A skipped, blocked or failed removal leaves the session running. Closing a session ends every program in its panes.

A `--close-session` without a `[session]` section exits `1` with `lager: sessions are not configured; add [session] to CONFIG` before lager inspects or removes anything. When the checkout is removed and closing fails, the command prints `lager: REPOSITORY: checkout removed, session not closed: REASON`, goes on with the other repositories and exits `1`; the session keeps running and stays in `lager session list`. `lager session close PATH` closes it by the checkout's path. Lager asks Rex for its live sessions before it closes one, so while Rex is missing or stopped every removed checkout gets that line with `session host unavailable: REASON`, whether a session was recorded for it or not, and the command exits `1`.

## Inventory

The screen reads top to bottom: a header bar with the mode, the visible row count with the visible worktree rows counted apart (`10 rows · 4 worktrees`) and, once one has occurred, the problem count; the source line; the search row; the unbordered table with a mark gutter before each name; the status line, which shows the current state only; and the hint footer. The grid has the columns repository, owner, local, branch, status and registration. The owner is the first folder of the row's path below the root, so `~/repos/imfusion/cp/repo` shows `imfusion`; a path outside the root, or a repository directly in the root, shows `—`. Rows are ordered by owner, then by the repository name shown, both ignoring case, with rows that have no owner last; the order holds through refreshes and search narrows the ordered list. `status --json` keeps its row-key order. The grid shows the widest of three column sets that fits the terminal: all six columns from 113 columns, without registration from 99 columns, and below that repository, branch and status. A hidden column is not drawn, and Inspect still shows its value. The table shows short repository names and `~`-relative paths; Inspect shows the full values, the origin among them. A row is selected whole, without shifting its text, and there is no permanent detail pane or cell focus. Query, cursor and marks last for one run; the checkouts and the provider answers carry over to the next run through the inventory cache.

`tui` starts from declarations and local
Git roots beneath the configured root. It makes no provider request until remote
discovery is on and writes no configuration until an action is chosen. Registration and checkout state are independent; duplicate origins keep
separate rows for their exact paths. Originless checkouts display `No origin`.

Discovery recurses through directories, prunes found Git roots, and excludes
directory symlinks, linked worktrees, submodules and bare repositories. Unreadable
paths produce partial-scan diagnostics. Pending, failed and stale observations
remain distinct from clean status.

Each primary checkout's linked worktrees come from its Git directory, wherever
they sit. The repository scan leaves them out; once it has finished, a worktree
discovery observes them in the background, and again after every refresh. Worktree
rows are hidden at start. `t w` (Worktree rows in Toggle display) shows or hides
them, and a filter for open sessions or dirty rows shows them while it is ticked; switched on while the discovery still runs, the status line reads
`Worktrees loading…` until the rows appear. A worktree observation that fails is a problem only while the rows are
shown; hidden, it neither counts in the header nor sets the exit status. Hiding the
rows moves the cursor from a worktree row to its repository. A shown worktree row sits directly below the repository's row: an
indented `├` or `└` and the worktree's directory name, then its path, branch and
status, observed as a checkout's are. Owner, registration and the mark gutter stay
empty; they belong to the repository. A worktree whose directory is gone has no
row, and the Worktrees popup still lists it as `prunable`. With sessions a
worktree row shows its own `●`. On a worktree row Enter opens the worktree's
session, `s` opens the Session popup of the worktree's session, `i` inspects the worktree, `g` starts lazygit in it, `y` yanks
its path, remote or branch, `d` opens the Delete popup with the worktree as
its one place, and `w` and `b` open the worktrees and branches of its
repository. Every other row action answers with one status line,
`ACTION unavailable: REASON`: Space with `Mark unavailable: a worktree row cannot be
marked`, and the repository and GitHub actions with `a worktree belongs
to the repository above`.

The inventory opens with the checkouts the last inventory run found, by path
and origin, while its scan starts. Their branch and changes are pending, and
their linked worktrees follow the scan. The scan wins: a kept checkout the
first scan does not find leaves the table, even when that scan is incomplete, a
new one joins it, and a changed origin replaces the kept one. The cache also
keeps the provider answers of the last run, which Remote discovery describes.
Only `lager tui` reads and writes this cache, `inventory.json` in the cache
directory; every other command scans from scratch.

The source line under the header says how far the local sources are:
`Local + registrations · remote off` once the scan has read everything and every
Git status is in, otherwise `Local: cached` while the rows still come from the
last run, `Local: scanning`, `Local: incomplete, still scanning`,
`Local: incomplete`, or `Local: ready` for a finished scan while Git
status is pending or remote discovery is on, followed by `status: N pending` while Git
observations are outstanding. A scan that could not read a path shows one
warning line above the state, `! Scan incomplete:` with each unreadable path and
its reason and each ignored repository (`PATH ignored: bare repository`); the
failures are also listed in Problems. An inventory with no rows and
nothing registered says so in the table, names the root, and offers `a` to add a
repository; its status line reads `Scan complete · 0 repositories · 0
registrations` and its footer shows only the keys that act without a row. A root
that does not exist yet is shown the same way, with `~/repos does not exist
yet` in the table, or as a status line when declarations give the table rows;
it is not a problem.

Press Ctrl+r to reload configuration, refresh local observations and, while
remote discovery is on, fetch every provider again, the failed ones included.
Earlier observations remain marked stale until refreshed. Press `q` to cancel
background work and quit, restoring the terminal. A normal quit returns `1` if
an operational failure occurred during the run, even after a successful
refresh; otherwise it returns `0`. Informational exclusions and deliberate
cancellation do not count as failures.

Use `j`/`k` or arrow keys to select a row, `/` for live ranked search, Space to
mark the row, Enter for its session, `i` to inspect the selected repository, `R` to register or unregister it, `y` to yank one of its values, `r` for its remote actions, `c` to create a repository, `a` to add a repository by reference, `d` to delete it from the places you tick, `w` for the worktrees and branches of the selected repository, `b` for the same on its local branches, `g` for lazygit in its checkout, `s` for the session of its checkout, `f` to filter the rows by property, `t` to toggle what the table shows, `p` for Problems,
Ctrl+p for the palette, and `?` for effective bindings. Esc clears every mark; with
no mark it clears the search, and with neither it does nothing. Search ranks the rows by repository name and owner, and
worktree rows by worktree name and branch, best
match first, in fzf syntax (space, `'`, `^`, `$`, `!`, smart case); a query with a `/`
matches the local path as the grid shows it. A matching worktree keeps its repository row
above it, and a matching repository keeps its worktrees below it. Typing moves the cursor to the best match, a worktree row when that matches best. Enter/Esc
retain the search and normal-mode Backspace clears it. Ordinary search letters
remain text; F1 opens search help. Help describes the mode it was opened from;
from the table it groups the keys under Inventory, This row, Every popup and
Batch progress, in two columns when the window is wide enough.
Every text field of the inventory (search, the Add reference, the worktree name
and branch filter, the Create repository, Publish to GitHub and Rename forms, and the GitHub name in
the Delete popup)
edits at a cursor, shown as the reversed character it stands on, or as a block
after the last one. Left and Right move by character, Home and End (or Ctrl+a and
Ctrl+e) to the start and end, and Alt+Left and Alt+Right (or Alt+b and Alt+f) by
word, a run of letters and digits. Typing inserts at the cursor. Backspace removes
the character before it, Delete the one under it, Alt+Backspace or Ctrl+w the word
before it, and Ctrl+u everything before it. A key that `[inventory.keys.search]` or
`[inventory.keys.input]` binds to an action acts as that action instead of editing.
A marked row shows `▌` in the gutter before its name and a tinted background; under
`NO_COLOR` the `▌` alone shows the mark. The selected row stays reversed and keeps its `▌`.
While marks exist the hint footer leads with the clear key and lists the keys
that act on marks, two spaces apart:
`Esc clear marks  Space mark  R register  d delete  y yank  Ctrl+p palette  ? help  q quit`
by default.
Marks survive search, filter and refresh while their exact target remains; the search
row shows the marked and hidden-marked counts, and the status line reports marks
removed with a vanished entry. Wildcard pattern rows and worktree rows cannot be marked.
Ctrl+p opens the palette, `Actions · <row>`: a text field over every action of
the selected row and the inventory, each listed once. It lists Inspect
repository, Yank …, Worktrees & branches …, … on Local, Open lazygit, Open session (with a `[session]`
section), Add …, Filter…, Create repository…, Refresh all, Problems…,
Help / keybindings, Quit, Clone only, Clone + register,
Remove only, Remove + unregister, Delete everywhere…, Yank path, Yank remote,
Yank identity, Yank branch, Retry failed providers, Include archived, Mark this
row, Toggle display…, Only open sessions (with a `[session]` section), Only
dirty rows, Clear marks, then search, Register / unregister, Delete …, Remote …,
Session … (with a `[session]` section), the five lines of the Remote popup and,
with a `[session]` section, the five lines of the Session menu as Create session,
Show session, Rename session, Yank session label and Close session. The title counts the
matching ones as `N of M`. Typing filters them with the fuzzy match of search,
best match first. Up and Down, or Ctrl+p and Ctrl+n, select; Enter runs the
selected action as its key does; Esc closes the palette. Each line shows
the action's normal-mode key on the right, as the key map binds it, and nothing
for an action without one; a yank, a Remote or a Session line shows its two keys, such as `y p`, `r o` or `s c`. A disabled action stays in the list, dimmed, with
its reason in place of the key; Enter on it reports the reason on the status
line and the palette stays open.
`f` or Filter… opens a popup that narrows the rows by property. Changes offers
`dirty` (the row has changes) and `clean` (observed clean); Owner offers every
owner of the inventory in the grid's order, and `—` for rows without one;
Registration offers `explicit`, `wildcard`, `unregistered` and `excluded`,
each only while a row has it. With a `[session]` section and once the session
list has answered, Session offers `open` (the row's own checkout has a
live session, the `●` of the grid: a repository row's primary checkout, a
worktree row's worktree) and `none`. Each value shows the number of
rows that have it in the whole inventory, before search; worktree rows count
under Changes and Session only. A worktree row matches Changes and Session by
its own values and Owner and Registration by its repository's, and a worktree
row that stays keeps its repository row above it. A repository row shown only
above a matching worktree, under a filter or a search, counts in the header like
every row on screen, and leaves the
cursor to the first worktree below it. Values within a group
combine with "or", groups combine with "and", and a group with no value ticked
does not filter. A row without a changes observation (missing, remote only,
unknown, error) matches neither `dirty` nor `clean`, so a ticked Changes value
hides it. A row whose changes are stale after a refresh keeps its last known
value until it is observed again.
`j`/`k` move over the values, Space ticks one and the table behind the
popup narrows at once, `c` clears every value, and Enter, Esc or `q` closes the
popup with the filter in place. While a filter is active the source line ends with
`filter:` and the ticked values (a session value reads `session open`), and the
header counts `N of M rows`. Search applies on top of the filter, and marks on
rows the filter hides behave as under search: the search row counts them as
hidden and a batch names them as hidden. The filter reads row data, so it
applies in every column set. It lasts for the run and survives a refresh; a
value that disappears stops matching and drops out of the popup, and a ticked
session value keeps applying while the session list is refreshed.
`Ctrl+s` ticks or clears the Session value `open` of that same filter without
the popup, so the popup, the source line and the header show it. Without a
`[session]` section, or before the session list has answered, it changes
nothing and the status line gives the reason.
`Ctrl+d` ticks or clears the Changes value `dirty` the same way.
Ticking `open` or `dirty`, by key or in the popup, shows the worktree rows, so a
worktree with a session or changes of its own is found too. Once neither is
ticked, the rows the filter switched on are hidden again. A change with `t w`
wins: rows switched on there outlast the filter, and rows hidden there stay
hidden while it is ticked.
`t` opens Toggle display, a popup of three lines, each with a fixed letter:
`w` Worktree rows, `r` Remotes, which turns remote discovery on or off, and `a`
Archived repositories, the archive preference, which needs Remotes and says so
while they are off. A letter flips its line; `j`/`k` select a line and Space or
Enter flips it; Esc or `q` closes the popup. While it is open the status line
reads each line on or off, such as `Worktree rows on · Remotes off · Archived
repositories off`. Without a configured provider, Remotes says `no providers
configured`.
`c` or Create repository… opens Create repository, which needs no row, and
offers the flags of [`lager create`](#create). Owner starts as the selected
row's owner as the grid shows it; Name and the other fields start empty.
While Owner has focus, a list of owners takes the place of the lines below it:
with Remote ticked the GitHub login (`you`) and its organizations (`org`),
which gh lists once in the background when the form opens, and without Remote
the folders directly under root that are no repository themselves. The list
shows `loading owners…` until gh answers. Typing filters it, an exact match
first; ↑ and ↓ move the highlight; Tab takes the highlighted owner and moves to
Name, and a name that matches no owner stays as typed. A `Rejected: …` line
takes the list's place until the next key. When gh cannot list the owners, the
status line reads `Owners unavailable: REASON` while the form stays open, and
Owner is a plain field; without any owner to offer it is one as well. Remote
creates the repository on the first host whose `github` provider has `create`
in `remote_actions`; the line shows the address it gets, `HOST/OWNER/NAME`,
dimmed while Remote is off, and the title reads `on GitHub`. Visibility below
it chooses `private` or `public`
with ←, → or Space and starts at private. Description and README stand for
`--description` and `--readme`: README is a tick, Description a text field, and
an empty field is left out. The popup offers no field for `--gitignore`,
`--license` and `--template`, which are free text until it lists GitHub's
choices; pass them to `lager create`. Clone shows the checkout path, and
Register declares the repository.
With Remote ticked, Enter creates the repository on GitHub with the same checks
as `lager create`, so a template that is not `owner/name` or that GitHub cannot
read comes back in the form as `Rejected: …` before anything is created. The
create runs in the Job popup, as every GitHub action does (see below); it then
clones the repository, registers it, or both, through the batch Add uses, which
takes over the same popup; with neither ticked it only creates. Every GitHub
line, Description, Visibility, README, Clone and Register, needs Remote and
reads `needs Remote` while it is off. Without Remote the title reads `local only`, and Enter runs `git init` at
`<root>/<owner>/<name>`, which the form shows as `git init at PATH`; the status
line reads `Created OWNER/NAME at PATH`. The new repository
has no origin and no registration, so discovery shows it as an unregistered row
with `No origin`, and `r p` publishes it later. Without a `github` provider
that allows create, Remote is unticked and dimmed with `no GitHub provider` or
`not in remote_actions (add "create")`. Tab and Shift+Tab walk Owner, Name,
Description, Remote, Visibility, README, Clone and Register, stepping over the
dimmed lines, Space ticks the focused line,
Enter creates from any line, Owner included, and Esc closes the form with
`Create repository cancelled · nothing changed`. A text field is a box with one
row of text: text wider than the box shows the part at the cursor while the
field has focus and its start otherwise, cut with `…`. The form lists Owner,
Name and Description, then Remote to README, then Clone and Register, each
group set off by a blank row. Labels stand left of their controls; on a
terminal under 72 columns each label stands above its control instead. A form
taller than the terminal scrolls to keep the focused line in view.
Owner and Name are one folder name each: letters, digits, `-`, `_` and `.`,
without a leading `-`, not `.` or `..` and not ending in `.git`. Anything else
is refused in the form, `Rejected: owner: …` or `Rejected: name: …`, before Git
or GitHub is touched. A local create refuses a path that already holds anything,
a file included, with `Rejected: destination already exists`, and leaves it as
it is.
`r` opens Remote, `Remote · <row>` with the row's host on the right: five lines,
each with a fixed letter, its value on the right, or the reason it is refused,
dimmed. `j`/`k` select a line, Enter runs it, and Esc or `q` closes the popup.
A refused line stays in the popup; its letter answers `<Line> unavailable:
REASON` on the status line and the popup stays open.

- `o` Open in browser opens the repository's HTTPS address, derived from its
  identity, never from the origin's own scheme. With several remotes the line
  names them, such as `origin, mirror`, and `o` asks which: one line per remote
  with the address it opens. Its status line reads `Opening URL in the browser`,
  or `Open in browser unavailable: REASON`.
- `v` Visibility shows `public`, `private` or `unknown`. Known, it opens the
  confirmation to make the repository private or public; unknown, it asks
  first, Make public… or Make private….
- `a` Archive, or Unarchive for an archived repository, runs at once.
- `m` Move: owner / name shows `owner / name` and opens the Rename form; the
  owner stays fixed, and the checkout, its origin and its declaration follow
  the new name.
- `p` Publish to GitHub publishes a local repository without a remote. Its form
  starts with `github.com/<owner>/<folder>` (the owner as the grid shows it),
  Private and Register ticked, and the checkout line: `stays at PATH` when the
  folder already sits at its checkout path, else `FROM → PATH`, where the folder
  moves after the push. Publish creates the repository, pushes the folder with
  origin set, moves it, and with Register ticked declares it; the status line
  reads `<identity>: published`. A row with a remote reads `already on GitHub`
  or `already on <host>`.

`v`, `a` and `m` need one GitHub repository and the matching entry in the
provider's `remote_actions`; `p` needs `create` there. A missing one reads
`not in remote_actions (add "ACTION")`, a row without a GitHub repository `no
GitHub repository`, and with marks `one row only · N marked`. On a worktree row
`r` answers `Remote unavailable: a worktree belongs to the repository above`.
On a row whose host has a `github` provider, the palette adds Delete
everywhere…, which opens the Delete popup with GitHub ticked. The palette's
Remote lines and the `open`, `rename`, `archive` and `visibility` actions run
`o`, `m`, `a` and `v`. Their
forms and confirmations, and the Create repository and Publish to GitHub
forms, change nothing on GitHub until their choice is made; Esc closes them
with `<Action> cancelled · nothing changed`. After a rename, GitHub redirects
the old URL to the new name.
A confirmed GitHub action runs in the Job popup: archive, visibility, rename,
the GitHub delete, publish, and the GitHub step of Create repository. Its title
reads `<Action> · OWNER/NAME`, such as `Delete · org/tool`, with the steps done
of all on the right, `1 / 3`, or `failed` once a step fails. Below a progress
bar of one segment per step it lists the steps in order, each marked `✓` done,
`▸` running or `·` not yet reached, with a note on the right. Archive,
visibility and create have one step on GitHub. A rename renames on GitHub, sets
origin and moves the checkout when there is one, and renames the declaration. A
delete deletes on GitHub, removes the checkout when there is one, and
unregisters. A publish creates and pushes, moves the folder into root unless it
already sits at its checkout path, and registers when Register is ticked. The
checks before the first change count as the first step running. While the
action runs, the header reads `JOB`, the status line `<Verbing> OWNER/NAME on
HOST…`, and the popup takes every key and shows no key row: Esc answers on the
status line, such as `! Delete finishes once GitHub has deleted`, and the popup
stays, since the action cannot stop between GitHub and the checkout. A
confirmed GitHub action and a branch delete always finish ([ADR
3](../adr/0003-a-confirmed-github-action-finishes.md)). A form whose action
fails before GitHub has changed, at its checks or at the call to GitHub itself,
closes the popup and comes back with `Rejected: …` and what was typed. When the
action ends, the header reads `RESULTS`, the status line its outcome, and the
popup stays until Enter or Esc closes it; keys typed while it ran are
discarded. A failed step reads `✗` with its reason in red, the steps after it
read `not attempted`, and when GitHub has changed already a line below names
the command that finishes the local side, such as ``Finish with `lager remove
github.com/org/tool --unregister` ``; the failure is listed as a problem.
Ctrl-C leaves the screen at once and exits `130`: the action still finishes,
and lager prints `lager: waiting for the <action> of OWNER/NAME to finish…` and
then the outcome on stderr, followed by `· completed changes remain` when the
action succeeded or failed after GitHub had changed.
`w` or Worktrees & branches … opens the worktrees and branches of the current
row's checkout on the Worktrees tab; `b` or … on Local opens the same popup on
the Local tab. Marks are not used. On a worktree row both open the popup of its
repository, `w` with the cursor on that worktree. The popup has three tabs,
Worktrees, Local and Remote; `[` and `]` switch them, and the selected tab shows
in brackets, `[Worktrees]`. The active tab names the popup: on Worktrees the
popup reads `Worktrees / NAME` and the header `WORKTREES`, on Local and Remote
`Branches / NAME` and `BRANCHES`. The title shows what the tab holds: `N worktrees`,
`N local branches`, or on Remote the last fetch. On every tab `/` types into a
filter, of the worktrees by path or branch and of the branches by name; while
typing, Enter keeps the filter and Esc clears it. Outside the filter, Esc closes
the popup. `y` copies the selected path or branch name.

Worktrees lists the primary checkout and every linked worktree Git knows,
wherever it sits, with its path, branch and state: `primary`, `locked` and
`prunable` with Git's reason, and `clean` or the counts of modified and
untracked files. `c` asks for one name with the form of `NAME` in
[`worktree add`](#worktree-add) and creates a new branch of that name at the
primary checkout's HEAD, as the command does without `--branch`. A name whose
local branch exists is refused with `branch NAME exists; pick it on Local`. `d`
runs the guards of [`worktree remove`](#worktree-remove) on the selected
worktree. A blocker is shown with its hint and no confirmation, and the blocker
view scrolls. Otherwise `d` opens the Delete popup with the worktree as its one
place, as `d` on a worktree row does, and Esc there returns to the popup. `d` on the
primary checkout reports that it is removed from the table.

Local lists the local branches and Remote the remote-tracking branches, the
newest commit first, each with its commit and its age. Local shows where a
branch is checked out, `primary` for the primary checkout; Remote shows the
local branch of the same name and how far apart the two are, such as
`feat/x · 2 behind` or `main · same commit`, and where that local branch is
checked out, such as `feat/x · 2 behind · in core.worktrees/x` or
`main · same commit · primary`. A remote's `HEAD` is left out. `w` on a branch
picks it as `--branch` does: a local branch is checked out as it is, and a
remote-tracking branch gets a new local branch that tracks it. On Remote the
pick names the remote-tracking branch, never a local branch of the same name.
The worktree is named after the branch's last `/` segment. A branch that is
checked out in another worktree is refused on the status line with
`! BRANCH is checked out in PATH`. On Worktrees, `w` answers
`Worktree from branch unavailable: pick a branch on Local or Remote`.

The branch tabs change branches through native Git in the checkout of the row
the popup was opened on, then read the tab again. Space checks the selected
branch out with `git switch`: `Checked out BRANCH in CHECKOUT`. On Remote it
checks out the local branch of the same name, or creates one that tracks the
remote-tracking branch with `git switch --track`: `Checked out BRANCH in
CHECKOUT, tracking REMOTE/BRANCH`. Space refuses, and changes nothing, while
the checkout has modified or untracked files (`! Check out: CHECKOUT has 2
modified files · commit or stash first`; ignored files do not count), while
another worktree has the branch checked out (`! Check out: BRANCH is checked
out in PATH`), while the checkout sits on a detached HEAD that no branch, tag
or remote ref holds (`! Check out: detached HEAD COMMIT is not reachable from a
branch, tag or remote ref · create a branch first`), and on the branch the
checkout already has. It never forces.
`c` on Local asks for a name and creates a branch of that name at the
checkout's HEAD with `git branch`, staying on the current branch: `Created
branch NAME`. A name Git does not accept as it is typed, or one that exists,
is refused in the form with Git's reason. `c` on Remote answers `Create branch
unavailable: branches are created on Local`. `d` on a branch opens the Delete
popup, titled `Delete branch · REPOSITORY` with `local` or `remote`, and Esc
there returns to the tab. A local branch checked out in a worktree is refused
on the status line with `! Delete: BRANCH is checked out in PATH`. When no
other local branch and no remote-tracking branch holds some of a local branch's
commits, the popup lists them under `NOT MERGED` (`N commits that no other
branch holds`); on Remote it lists the commits of the remote-tracking branch
that no local branch and no other remote-tracking branch holds (`N commits held
by no other ref`), the remote's `HEAD` aside. The list shows the newest 200
commits and `… and N more`. With such commits Enter opens the question of the
Delete popup, which lists them again and deletes on `y`. A local
branch is deleted with `git branch -D`, since the popup counted what it loses.
Enter runs the delete in the Job popup, titled `Delete branch · BRANCH` as the
tab lists the branch, with one step: `delete BRANCH` on Local, `delete
REMOTE/BRANCH on REMOTE` on Remote. The delete reads the branch again first, on
Local and on Remote, and a branch that points at another commit or holds more
commits alone than the popup opened with stays: the step reads `✗` with
`changed since the popup opened · nothing deleted`, the status line `! Delete:
BRANCH changed since the popup opened · nothing deleted`. On Remote, the delete
then runs `git push --delete` with `--force-with-lease` at the commit the
remote-tracking branch showed, with no terminal for Git to ask for credentials
on. While it runs, the header reads `JOB`, the status line `Deleting branch
BRANCH…` or `Deleting remote branch REMOTE/BRANCH…`, and the popup takes every
key: Esc answers `! Delete branch finishes once Git has pushed` on Remote and
`! Delete branch finishes once Git has deleted it` on Local, and the popup
stays: there is no cancel, since a push may have reached the remote already. A
deleted branch's step reads `✓` with `deleted`, the status line `Deleted branch
BRANCH` or `Deleted remote branch REMOTE/BRANCH`. When the remote branch moved
since the last fetch, Git rejects the push and nothing is deleted. A Git command
that fails shows its reason at the step and on the status line, such as
`! Delete failed: ! [rejected] (delete) -> BRANCH (stale info)`. The outcome
stays until Enter or Esc, which shows the tab again, read anew; a fetch that
ended meanwhile reports then. Ctrl-C while the delete runs exits `130` once it
finishes: lager prints `lager: waiting for the branch delete of BRANCH to
finish…`, then the outcome on stderr, followed by `· completed changes remain`
when the branch is gone.

The footer of each tab shows the hints that fit the popup, in order, and drops
the rest from its end; help lists every key.

#### Removing a worktree in the Job popup

Enter in the Delete popup of a worktree, from the Worktrees tab or from a
worktree row's `d`, runs the removal in the Job popup, titled `Delete worktree ·
NAME`. The inventory stays on screen. Its first step is `remove PATH`; with
`[x] Close session` ticked, `close session LABEL` follows. The header reads
`JOB` and the status line `Removing worktree PATH…` while Git runs, and the
popup takes every key: Esc answers `! Delete worktree finishes once Git has
removed it`, and the popup stays, since the removal is not cancelled. The
removal reads the worktree again first and removes exactly what the Delete popup
listed, as `lager worktree remove` does. A removed worktree's step reads `✓`
with `removed`, the status line `Removed worktree PATH · branch BRANCH kept`,
with the session line of the table above when `Close session` was ticked.

A worktree that changed after the popup inspected it stays: the step reads `✗`
with `the worktree changed after it was inspected; nothing removed`, followed by
` · the session stays open` when `Close session` was ticked. A Git failure shows
`git worktree remove failed: REASON`, with Git's own complaint as the reason, at
the step and `remaining:` lines under it, naming what is left: the directory,
the worktree metadata, or nothing; the status line carries both, as `Worktree
removal failed: …`. Git runs without a terminal: it reads no input, writes
nothing on the inventory's screen, and keeps running when Ctrl-C leaves the
screen. The outcome stays until Enter or Esc, which shows the
Worktrees popup again, read anew, or the inventory without the row. Ctrl-C while
the removal runs exits `130` once it finishes: lager prints `lager: waiting for
the worktree removal of PATH to finish…`, then the outcome on stderr, followed
by `· completed changes remain` when the worktree is gone. `lager worktree
remove` keeps Git on the terminal.

Ctrl+r fetches each remote on its own while the list stays usable; the status
line reads `Fetching NAME: origin, upstream… N s`, and afterwards
`Fetched origin, upstream`, or `! fetch REMOTE failed: REASON` for each remote
that failed, and the branches are read again with the selection kept on its
branch. A list that cannot be read again stays as it was, and the status line
says so. Git shows no prompt on the terminal during that fetch. The fetch goes
on when the popup closes; until it ends, Ctrl+r reports
`! a fetch is already running` and its hint is hidden. Remote shows
`last fetch HH:MM`, or `never fetched`, in its title. A repository without
remotes shows `No remote branches`, and Ctrl+r reports
`! NAME has no remote to fetch`.

`--new-branch`, `--start` and `--path` belong to the command only. A name or a
picked branch shows the planned path and branch; a picked branch also shows the
worktree's `name`, with "Change name" to edit it and "Back to branches". Nothing
is created before "Create worktree" is chosen there. In a terminal too small to
show the plan and its choices, the popup says so and "Create worktree" does
nothing until the terminal is enlarged. Keys typed before a plan is on screen
do not answer it. After a worktree is created the popup shows the Worktrees tab.
While Git adds a worktree, the inventory hands it the terminal as for a clone;
Ctrl-C there exits `130`, and after a failure Enter returns to the popup. A
removal runs in the Job popup instead, since `git worktree remove` asks nothing
and runs no hooks (see "Removing a worktree in the Job popup" above). A row without a checkout
(missing, remote only, wildcard pattern, unreadable) reports `Worktrees unavailable: …`, or
`Branches unavailable: …` when `b` asked, and opens nothing.
`g` or Open lazygit in the palette hands the terminal to `lazygit` in the current
row's checkout. The program is `lazygit` from `PATH`; marks are not used. When
lazygit exits, whatever its status, the inventory takes the terminal back and
observes that row's branch and changes again, without scanning the other rows;
the cursor stays on the row. A row without a checkout (missing, remote only,
wildcard pattern, unreadable) reports `Open lazygit unavailable: …`, and
without `lazygit` on `PATH` the status line reads `lazygit not found on PATH`.
Neither starts a process.
`R` (Register / unregister in the palette) acts on the marked rows, hidden
ones included, or on the current row when nothing is marked. It registers or
unregisters each target and changes the configuration only, through the same
registry services as `register` and `unregister`: Register keeps a checkout's own clone URL text, otherwise the
identity, and removes the member's exclusions from every matching wildcard;
Unregister removes the explicit declaration and excludes the member from every
matching wildcard. On marked rows a preview lists every target with its exact
path and identity, eligible or blocked with the reason; the list scrolls
while Cancel and the action stay in view, Cancel is the default and changes
nothing. A target that the search or the filter hides carries `(hidden)` in the list and
in the outcomes, and the action choice adds `K hidden`. The current row alone acts directly. Targets are fixed when
the action starts, and a refresh never changes them. They run one after another,
each with its own configuration write; targets of one identity share one change
and one reported failure. The batch popup lists every target with its outcome
(succeeded, no-op, failed, blocked, cancelled or unattempted) and separate disk
and registration cells, empty when unchanged. When the batch ends, the status
line reads `Batch done ·` and the count of each outcome that occurred, such as
`Batch done · 2 succeeded · 1 failed`. Path-identified rows (no origin, an
unsupported origin, or an origin that is pending, stale or failed) and wildcard
patterns are blocked; `R` and the palette say why. Immediately before its
write, each target is checked again. A target found as a checkout must still be
at its exact path with the same origin identity, and the configuration must
still declare the identity as it did when the action started, so a target shown
as a no-op is never written and a change that was already made is not reported
as done. Otherwise the target is blocked as stale (`stale: origin changed`,
`stale: checkout is gone or unreadable` or `stale: registration changed`,
followed by `after preview`, or `since the action started` for the current row
alone), nothing is written for it, and the other targets go on. Blocked and
failed targets are problems; a cancelled preview is not.
`R` toggles the registration of the current row by what its Registration column
reads: an `explicit` or `wildcard` row is unregistered, so its declaration goes
and every matching wildcard excludes it, and an `excluded` or `unregistered` row
is registered, so it loses its exclusions or gains a declaration. It runs Register
or Unregister on that row as above; a row without a registration to change, such
as a path-identified row, reports `Register / unregister unavailable: …`. With
marks, `R` toggles every marked row by its own registration in one batch titled
Toggle registration: the preview names each target's change (`registers` or
`unregisters`), and the registration cell of each outcome reads `registered` or
`unregistered`.
Clone only and Clone + register in the palette run through the same
service as `add`, with the same targets, preview and outcomes as above. A clone
lands at the identity's configured destination. A matching checkout there is a
no-op; a conflicting, unreadable or unobserved destination blocks the target,
as do originless rows and patterns. A row whose checkout was found at another
path clones at the configured destination and leaves the found checkout alone;
the palette line, Inspect and the preview name both paths, and such a row is
previewed even when nothing is marked. Clone only never writes configuration.
Clone + register registers after a successful or no-op clone; a failed
configuration write reports `write failed` in the registration cell and keeps the
checkout. A post-clone hook declared for the identity runs after a fresh clone
and before the registration write; when it fails the target fails, the checkout
stays and Clone + register does not register it. A checkout found at the
destination never starts Git. Immediately before a
clone starts, the configured layout must still lead to the previewed
destination and a destination previewed as missing must still be missing;
otherwise the target is blocked (`stale: configured destination changed` or
`stale: destination is no longer missing`) and nothing is cloned over.
`d` opens the Delete popup, `DELETE` in the header, titled `Delete · NAME` and the
row's case: `cloned, registered`, `cloned`, `registered, not cloned`, `remote
candidate` or `worktree of REPOSITORY`. It lists each place the repository
exists as a line to tick with Space: Checkout with its path, Registration with
its kind (`explicit` or `wildcard`), and GitHub with the repository and its
visibility when the host's `github` provider allows `delete` in
`remote_actions`. A row whose checkout has a live session adds `Close session`
with the session's label, unticked. A worktree row lists Worktree with its path
instead, and `Close session` with the session's label when one is open. The row decides the
first tick: Checkout on a cloned row, Registration on a registered row without a
checkout, GitHub on a remote candidate, and Worktree on a worktree row. With
marks the popup is titled `Delete · N marked`, applies to every marked row,
hidden ones included, and lists Checkout and Registration only, without
`Close session`. Enter deletes
what is ticked, Esc reads `Delete cancelled · nothing changed`, and a row
without a place, or with a checkout that is not observed yet, reports `Delete
unavailable: REASON` and opens nothing. The palette lists `Delete …` with its
key, and its lines Remove only, Remove + unregister and Delete
everywhere… open the popup with Checkout, Checkout and Registration, or GitHub
ticked. Remove only on a row without a checkout reports `Remove only
unavailable: REASON` and opens nothing.
Checkout runs Remove only, Checkout and Registration run Remove + unregister,
and Registration alone runs Unregister. These delete exact checkouts through the
same guards as `remove`. Opening the popup runs the guards once on every
target's exact found path, never on the configured destination of a checkout
found elsewhere, and fixes the targets, their identities and what the guards
answered; ticking Registration fixes them again for Remove + unregister, which
lists the losses fixed anew. For one row the popup lists its losses under
`LOSSES`, one place per group: the path, then each loss as `- LOSS`. With
GitHub ticked the first group is `OWNER/NAME on GitHub, permanently` with `-
issues, pull requests and releases`, then the checkout with its local losses.
A blocked row shows `BLOCKED` with the guard that forbids it, which no key
waives. With marks the popup lists each target
as `ELIGIBLE` (`clean`, or its ignored files, which need no yes),
`LOSS ACKNOWLEDGMENT REQUIRED` with its named local-state losses, or `BLOCKED`. A checkout found at the configured destination
of another identity's registration is removed at that found path, and the popup
names that registration, which stays. The popup, like the batch previews of the
other actions and the Add preview, is answered only by keys typed once it is on
screen: input typed before it is drawn is discarded. In a terminal too small to
show the ticks and a row of the losses, or the question below, the footer reads
`Too small to choose here`, and Enter answers `Delete unavailable: enlarge the
terminal to show the whole popup`. When the losses do not fit,
their last row reads `… N more lines` and names the key that pages on; a page is
the visible list.

Losses that need a yes are every loss except ignored files alone. With them,
Enter opens the question, a screen of its own with the title `loses local work`:
the losses again under `LOSSES`, then `g  Open lazygit` and `y  Delete anyway`,
and the footer `j/k select · Enter choose · Esc back`. The question works for a
checkout, for marked rows, for GitHub with a checkout, for a worktree and for a
branch with commits nothing else holds. `y`, or Enter on that line, deletes
exactly the losses listed. Until the list has been paged to its end, `y` does
nothing and the status line reads `Scroll through every loss before deleting`.
The selection starts on lazygit, so a second Enter never deletes, and keys typed
before the question is drawn are discarded. Esc goes back to the ticks, with the
ticks and the typed name as they were. With marks, `y` runs the eligible targets
one after another, and Enter does when no loss needs a yes; blocked targets are
reported as `BLOCKED` and the others go on.

`g`, or Enter on that line, opens lazygit in the checkout, the worktree, or the
repository of the branch. Marked rows have no lazygit line, since it opens one
checkout. Without lazygit on `PATH` the line is dim and reads `lazygit not found
on PATH`, and `g` and Enter on it change nothing. When lazygit exits, everything
the popup inspected is read again, and nothing confirmed before carries over:
the losses, the GitHub repository's checkout, the worktree's blockers and the
branch's commits. With nothing left that needs a yes the popup returns to its
ticks and the typed name, and the status line reads `Checked again after lazygit
· no local losses left`, or `· only ignored files left`; Enter deletes. A checkout
that lazygit left blocked reads plain `Checked again after lazygit`, since work may
remain that the losses do not list. With
losses left the question opens again with the new list. A worktree or branch that
is gone closes the popup with a line that says so.
GitHub runs the same delete as `remove --remote`: ticking it ticks Checkout and
Registration too, which stay ticked while GitHub is, and the popup adds a field to
type the repository's name, `owner/name`. Enter is refused with `! Delete: the
typed name does not match yet` until the name matches. When the checkout at the
configured destination has losses other than ignored files, Enter then opens the
question, and `y` deletes on GitHub only if the checkout still has exactly the
losses the question listed; any difference stops the delete with `local state
changed; GitHub was not touched`. A row whose checkout sits away from its configured destination
shows GitHub dim with `checkout is not at its configured destination`, since the
GitHub delete removes only the checkout at the destination; Space on it repeats
the reason, and Delete everywhere… opens the popup with the row's own first tick
and the reason on the status line. Once the name matches, Enter runs the delete
in the Job popup, which shows its steps and has no cancel.
Worktree runs the guards of [`worktree remove`](#worktree-remove) and removes
the worktree as that command does, its branch kept; a worktree with losses other
than ignored files asks in the question first, and a blocker reports `Delete unavailable: REASON`. `Close
session` closes the worktree's session after the removal, as `--close-session`
does.
On a repository row `Close session` goes with Checkout: it closes the
checkout's session once the checkout is removed, by the batch or by the GitHub
delete, as `remove --close-session` does, and Enter with Close session ticked
and Checkout not is refused with `! Delete: Close session goes with the
checkout`.
Immediately before a checkout deletion the target is checked again: the
configuration must still declare the identity as it did, the checkout must
still be at its exact path with the same origin, and every guard must pass
against the current configured root with exactly the losses that were listed.
The popup binds to the checkout that was inspected: its canonical path
and the device and inode of its directory and Git directory, read before and
after the Git guards and equal both times, must be the same,
so another checkout put at the path since, or reached through an ancestor that
became a symlink, is never deleted.
Any difference, including a loss that appeared while the question was open, blocks
that target as stale (`stale: registration changed`, `stale: origin changed`,
`stale: checkout is gone or unreadable`, `stale: selected clone path changed`,
`stale: checkout was replaced`, `stale: local state changed` or `stale:` with
the failing guard, followed by `after preview`), deletes nothing
and leaves its registration alone. Remove only never writes configuration.
Remove + unregister unregisters an identity once, with its last selected
target, and only when every selected checkout of that identity is gone from
disk; a selected checkout that was blocked, failed, stale or left unattempted
keeps the registration. A removed target whose identity is settled by a later
one reads `unregister waits for name` until that target has run, then
`unregistered with name` or `registration kept: …`; the last target of an
identity that could not unregister reads `registration kept: name was not
removed`. Remove + unregister needs a complete scan, because unregistering
changes every checkout of an identity: while a scan runs or is partial its
palette line is unavailable with `the scan is not complete`, and Enter with
Checkout and Registration ticked reports the same. Remove only is unaffected.
The popup names unselected checkouts of the same identity whose registration
the unregister changes; their files stay. A marked declared row whose
destination is missing is unregistered by Remove + unregister only if its
destination is still the configured one and still absent when the target runs
(`stale: destination is no longer missing` otherwise); Remove only blocks it.
Originless rows, patterns, and conflicting, unreadable or unobserved
destinations have no place to delete. A deletion whose configuration write then fails reports
`removed` in the disk cell and `write failed` in the registration cell; the checkout
is not restored.
A batch runs in the Job popup, which keeps the batch's table under the progress
bar, titled `Batch / <action>`. While a batch runs, the popup takes every key:
the header reads `JOB`, the status line `Batch running`, the popup's title
counts the targets done as `n / m`, and the targets not yet attempted are
dimmed. A progress bar above the table holds one segment per target: `█` done
or a no-op, `▒` failed or blocked (red), `░` not attempted, and the running
target's segment pulses between `▒` and `░`. A target is never interrupted
midway: keys typed while it runs are read once it has finished, before the next
target starts. Esc stops the batch before its next target:
completed targets keep their outcomes, the rest stay `UNATTEMPTED`, the
inventory refreshes, and the cancellation is not a problem. Esc and the key
typed after it while a target runs arrive from the terminal as one Alt+key; the
inventory reads that as Esc and then the key. The keys that quit the table (`q`
by default) and Ctrl-Q do nothing while the batch runs; Ctrl-C exits `130` at
once and prints `lager: batch interrupted; completed changes remain` once the
terminal is restored. When the batch ends, the popup shows the outcome until Enter or Esc closes
it; keys typed before the outcome is on screen are discarded. Outside a running
batch an Alt+key matches no binding and does nothing outside a text field, where
it edits as described above.
While Git or a hook runs, the inventory leaves the alternate screen, restores
cooked mode and the cursor, and reads no input: Git and the hook keep the
terminal's streams for output, prompts and authentication, without a timeout.
Above Git's output Lager prints the target (`lager: clone 2 of 3 · identity →
destination`) and that Git owns the terminal. Keys typed before a child starts
are discarded and never answer its prompts; that holds for Git and for a hook.
The terminal stays handed over across consecutive clones. When no target in the
handoff failed the inventory returns at once. Otherwise the output stays on the
normal screen under one `lager: failed · name · reason` line per failure
(`registration failed` for a configuration write), and Enter returns to
the inventory; Ctrl-C exits `130` there too. On return the inventory discards
keys typed at the child and shows the batch outcomes; Git's own output stays in
the shell's scrollback. Ctrl-C during the handover interrupts the child and the
batch and exits `130` without returning to the inventory; targets already
completed keep their checkouts and registrations. `y`, at the table and in
Inspect, opens Yank, a popup of the row's values, each with a fixed letter: `p`
Path, `r` Remote, `i` Identity and `b` Branch. A row whose checkout has several
remotes shows one line per remote, `Remote · <name>` with its URL, origin first;
`r` yanks the first and `j`/`k` and Enter reach the others. A letter, or Enter
on the selected line, puts the full original value on the clipboard and closes
the popup; a value the row lacks stays listed, dimmed, with its reason, and
choosing it reports the reason on the status line. Esc or `q` closes the popup.
The clipboard is reached through `pbcopy`
(macOS), `clip` (Windows) or `wl-copy`, `xclip` or `xsel`, trying the next one
when a utility fails, and gives up after 2 seconds in total. Open in browser hands an HTTPS address derived from the repository
identity, or from the identity of the chosen remote's URL, to `open` (macOS) or `xdg-open` without waiting for it, never the
origin's own scheme; Windows has no opener. A missing or failing utility is
explained in the status line and is not a failure.
Add (`a`, or Add … in the palette) takes one concrete reference through
the same parser as the CLI: shorthand, a canonical identity or a supported clone
URL. Its letters are text; Enter previews and Esc closes the form. On a remote
candidate row, Add holds the candidate's identity and opens on its preview.
References with credentials, a query or a fragment are rejected without showing
the value again: the field is emptied and only the reason remains. Any `*`
rejects the reference as a wildcard; a wildcard or an unparsable reference keeps
its text in the field for editing. The preview
shows the identity, the checkout state observed at the configured destination,
the registration and any declared post-clone hook, then offers Register only,
Clone only and Clone + register, each clone with the configured destination, and
Back, which returns to the field with the reference kept. Esc closes Add from
the preview. Only a destination that does
not exist reads `missing`; a file, a symlink or a path that cannot be read reads
`unreadable`; a directory reads `cloned` or `conflict` once the scan has observed
a checkout there and `unknown` otherwise, either not observed yet or holding no
observed checkout after the scan. An unknown, unreadable or conflicting
destination disables both clone choices with the reason.
Each choice runs as a one-target batch with the same re-checks, terminal
handover and outcomes as the matching palette line, keeping
the typed reference text. The preview observes the destination once, when it
opens; a destination that appeared since then blocks the clone as stale.
Add never targets or changes marks, and closing it changes no files or
configuration and keeps the query, cursor and marks.
Problems… lists every failure that makes the inventory exit `1`; the header
shows their count.
Popup content scrolls independently of its title and effective action hints.
A popup shows its hints inside its frame, and the hint bar at the bottom of the
screen stays empty while it is open.
In Inspect, Help, Toggle display, Yank, Remote, the batch preview and the Add
preview, q or Esc closes the current popup; closing the Add preview closes Add.
Ctrl-Q quits the app. Normal-mode q quits.
Configure shortcuts through [inventory key maps](config.md#inventory-key-maps).
Clone only, Clone + register, Remove only, Remove + unregister, Open in browser,
Retry failed providers, Include archived, Move, Archive, Visibility and Delete
everywhere… have no default key; a configured key runs the same line
as the palette and answers with the palette's reason where the palette refuses. Hints and Help show the effective keys, and Help names the actions without
one. A refresh with an invalid key map keeps the previous bindings and records a
problem.

Register and unregister (`R`), Clone only and Clone + register, from the
palette or from Add, and Remove only and Remove + unregister are the repository
mutations.
`--include-archived` without `--remote` exits `2` before raw mode.
Non-TTY use exits `2`; fatal startup/configuration errors exit `1`.

#### Sessions in the inventory

With a [`[session]` section](config.md#session) the inventory opens the session of a repository or a linked worktree. A `●` after the mark gutter shows that the row's own checkout has a live session: on a repository row its primary checkout, on a worktree row the worktree. Lager asks Rex for its sessions in the background when the inventory starts, on every refresh, after an open that failed and after a create, rename or close from the Session menu. The `●` dots and the `Enter session` hint appear once Rex has answered.

Enter or Open session in the palette opens the session of the selected row, with the status `Opening session LABEL…`. Without the section Enter says `Open session unavailable: no [session] section in the configuration`. On a worktree row it is the worktree's session, as Enter in the Worktrees popup opens it. The table keeps answering keys while Rex works. When the session is open, the inventory closes with the exit status of a normal quit and prints one line after the terminal is restored:

| Outcome | Line |
| --- | --- |
| A new session | `Opened session LABEL` |
| The session existed | `Switched to session LABEL` |

The inventory stays open in these cases:

| Case | Status line | Problem |
| --- | --- | --- |
| The row has no checkout, or Git cannot name its repository | `Open session unavailable: REASON`, such as `no checkout at the destination` | No |
| Another session is opening | `Open session unavailable: a session is opening` | No |
| Rex is missing or stopped | `Open session unavailable: REASON` | No |
| A call fails on a running Rex, or the session record cannot be read or written | `! Open session failed: REASON` | Yes |

`s` opens Session, `Session · <row>` with `open` or `closed` on the right: the session of the row's checkout, on a worktree row the worktree's. Its five lines each have a fixed key and show the reason they are refused, dimmed. The popup opens on its first line that applies; `j`/`k` select a line, Enter runs it, and Esc or `q` closes the popup. A letter runs its line; a refused line answers `<Line> unavailable: REASON` and the popup stays open. Every line needs the session list: before Rex has answered it reads `the session list has not answered yet`, and while Rex is missing or stopped it gives Rex's reason.

- `c` Create session creates the session without showing it, as `lager session create` does, and reads `Created session LABEL`. While a session is open it reads `already open`.
- `↵` Show session shows the open session as Enter in the table does: the inventory closes with `Switched to session LABEL`.
- `m` Rename opens a field with the session's label. Enter renames the session in Rex (`rex session rename`) and in lager's session record and reads `Renamed session OLD to NEW`; Esc reads `Rename cancelled · nothing changed`. Control characters are dropped, and a label with no character left is rejected.
- `y` Yank label shows the label and puts it on the clipboard: `Copied session label of <row>`.
- `d` Close session closes the session, as `lager session close` does, and reads `Closed session LABEL`.

Without an open session, `↵`, `m`, `y` and `d` read `no session open`. While a session opens, Create, Rename and Close read `a session is opening`, and Show takes the reasons of Enter in the table. Without the section `s` says `Session unavailable: no [session] section in the configuration` and opens nothing. A create, rename or close that Rex refuses reads `<Line> unavailable: REASON` while Rex is missing or stopped, and `! <Line> failed: REASON` as a problem when a call fails on a running Rex or the session record cannot be read or written.

When Rex is missing or stopped, its first answer turns the status line into `Sessions unavailable: REASON` until the next refresh, and the `●` dots and the `Enter session` hint stay hidden. A missing Rex does not change the exit status. A list that fails on a running Rex, or a record file that cannot be read, is a problem as well.

An inventory that quits while a session opens restores the terminal, prints `lager: waiting for session LABEL to open…` on stderr and waits for Rex, so lager records the session. An open makes up to four Rex calls, each cut off after 10 seconds, and keys or signals do not end the wait. Then it prints the session line, or the status line of a failed open after `lager: `, and a failure on a running Rex makes it exit `1`. Without the section the inventory shows nothing about sessions and never calls Rex.

#### Sessions in the Worktrees popup

With a `[session]` section the Worktrees popup works with the session of each worktree. A `●` before the path marks a worktree with a live session, and the hint row adds `Enter session`. Both appear once Rex has answered, as in the table.

Enter opens the session of the selected worktree. Its status line, its exit lines and the cases that keep the inventory open are those of Enter in the table. A worktree whose directory is gone answers `Open session unavailable: no checkout at the destination`. On Local and Remote, Enter opens the session of the worktree the selected branch is checked out in, and a branch without one answers `Open session unavailable: BRANCH has no worktree · w creates one`.

The plan of a new worktree shows its session label in a `session` field and the line `[x] Open session`. After Git has created the worktree, lager opens its session with the status `Opening session LABEL…`. The inventory then closes and prints two lines:

```text
Created worktree ~/repos/org/core.worktrees/fix on new branch fix
Opened session core · Fix
```

When a session for that path is still running, the second line reads `Switched to session LABEL`.

When that open cannot run, the worktree stays created and the inventory stays open. The status line starts with the worktree line, which reads `on branch BRANCH` for a branch that existed:

| Case | Status line | Problem |
| --- | --- | --- |
| Another session is opening | `Created worktree PATH on new branch BRANCH · Open session unavailable: a session is opening` | No |
| Rex is missing or stopped | `Created worktree PATH on new branch BRANCH · Open session unavailable: REASON` | No |
| A call fails on a running Rex, or the session record cannot be read or written | `! Created worktree PATH on new branch BRANCH · Open session failed: REASON` | Yes |

For a worktree with a live session, the Delete popup adds the tick `[ ] Close session` with the session's label. Ticked, lager closes the session once Git has removed the worktree, as the second step of the removal's Job popup. While the popup shows the outcome, the status line reads `Removed worktree PATH · branch BRANCH kept · Closed session LABEL`. A worktree without a live session gets no such tick.

`s` in the plan switches the line to `[ ] Open session` for this one worktree, and lager leaves the session alone. While Rex is missing or stopped, the plan shows no session line.

When the close fails, the worktree stays removed:

| Case | Status line | Problem |
| --- | --- | --- |
| Rex is missing or stopped | `Removed worktree PATH · branch BRANCH kept · Close session unavailable: REASON` | No |
| A call fails on a running Rex, or the session record cannot be read or written | `! Removed worktree PATH · branch BRANCH kept · Close session failed: REASON` | Yes, listed as `Close session failed: REASON` |

A blocked removal keeps the session open. Its blocker view shows `session  LABEL · open` beside the blockers. A removal refused after the Delete popup, because the worktree changed or would lose more than listed, closes nothing either, and its status line ends in `· the session stays open` when the close was ticked.

The Delete popup of a repository row whose checkout has a live session adds the same tick beside Checkout. Ticked, lager closes the session once the checkout is removed, and the status line reads `Batch done · 1 succeeded · Closed session LABEL`, or `REPOSITORY: deleted remote, removed, unregistered · Closed session LABEL` after the GitHub delete. When the close fails, the checkout stays removed and the status line follows the table above: it ends in `· Close session unavailable: REASON` while Rex is missing or stopped, and starts with `!` and ends in `· Close session failed: REASON`, listed as a problem, when a call fails on a running Rex or the session record cannot be read or written. A target that is blocked, stale or failed closes nothing.

Closing the session the inventory runs in ends the inventory too. Lager saves its record before it asks Rex to close the session, so the record stays correct.

#### Remote discovery

Remote discovery adds what the configured providers list to the table. It reads
from providers and changes nothing: no registration, no clone, no hook.
`tui --remote` starts with it on, and `t r` (Remotes in the Toggle display
popup) turns it on and off. It stays on until it is disabled. Add leaves it as it is; `a` on a
candidate row opens Add on that candidate.

Each provider is asked for its whole catalog and for the members of the wildcard
declarations on its host. The rows are merged as `status --remote` merges them:
one row per identity, every local checkout of an identity kept, exclusions and
explicit declarations first, archived repositories only with the archive
preference. Once every provider answered, each row of `status --remote` is on
the screen with the same cells. The screen adds the catalog's other repositories
as candidates: `unregistered`, or `excluded` where a wildcard excludes them, with
the checkout `remote only` while nothing is at their destination. A candidate
that shares its short name with another row lengthens both names, as any two
rows do.

Providers load in the background, one request each. Local rows, navigation,
search and marks work meanwhile, and the rows of a provider appear when it
answered. The source line under the header names every provider with its state:
`loading… N s`, `ready, N candidates`, `failed`, or `refreshing, N cached,
fetched WHEN` while rows of an earlier answer are still shown. `WHEN` is the
time of that answer, or its date when it came on an earlier day.

The inventory keeps each provider's last answer in its cache, so a later run
starts from it. With remote discovery off, nothing is fetched and the kept
answers add no rows. Once remote discovery is on, through `--remote` or `t r`,
the kept answers show at once as `refreshing, N cached, fetched WHEN`
while every provider is fetched again. A kept answer has no expiry; while
remote discovery is on, Ctrl+r fetches it again. A
changed configuration file starts the next run without the kept answers, as it
does for the checkouts, and an answer whose provider settings or wildcards
changed during a run is not kept. A failed provider leaves the other providers'
rows in place. Its error is the status line's state and a problem, so the
inventory exits `1`. When only the catalog or one
wildcard of a provider fails, the provider reads `failed` and keeps the rows the
rest of its answer returned. A request without an answer after 30 seconds is
ended and fails, also while Git or a hook holds the terminal; the failure shows
once the inventory is back. Quitting waits at most 2 seconds for running
requests to end. Neither bound applies to Git or hooks that run on the terminal.

These keys and palette lines control remote discovery:

| Key or line | Effect |
| --- | --- |
| `t r` on | Fetches every configured provider. |
| Retry failed providers | Fetches the failed providers again and no other. |
| Ctrl+r | Fetches every provider again; the cached rows stay until the answers arrive. |
| `t a`, Include archived | Switches the archive preference while remote discovery is on: the running requests are dropped and every provider is fetched again. While it is off, both answer `needs Remotes`. |
| `t r` off | Drops the running requests, hides the rows the providers added and removes their marks, naming them in the status line once the popup closes. The answers and the archive preference stay for the next enable, and the source line reads `remote off · N cached, fetched WHEN`. |

An answer to a request that was dropped by disabling, a refresh or the archive
preference is ignored. Ctrl+r also reloads the configuration and rescans the
disk. A provider
whose settings or wildcards changed reads `N cached (stale), config changed`
until remote discovery fetches again. A configuration saved during a scan is
reloaded once per saved revision as soon as no dialog, popup or input is open
(`Config changed on disk · reloaded`). A save that does not load keeps the
previous configuration with `Ctrl+r retries · config changed on disk but did not load:
<reason> · previous configuration stays`, naming the effective refresh key, or
without the retry part while refresh has none; a scan in progress completes with the
previous configuration, and the next save is tried again.

On Unix, Ctrl-C or SIGINT interrupts binary inventory with exit `130`, SIGTERM
with `143` and SIGHUP with `129`. Inventory restores the terminal first, then
gives its background work one shared 2-second budget to end; when that wait
starts, stderr shows `lager: waiting up to 2 s for background work to stop…`. This signal policy is scoped to the binary inventory invocation;
`lager::cli::run()` retains the embedding process's signal policy.

Use the [isolated inventory walkthrough](../how-to/verify-inventory.md) for
acceptance testing without your normal repositories or configuration.

## Worktrees

`lager worktree` works on one repository at a time through native Git. The commands need Git 2.36 or later. With an older Git they exit with Git's own error and create or remove nothing. Worktrees are not declarations: the configuration file does not name them and `ensure` does not create them. The commands run without a configuration file as long as the repository is given as a path.

### Naming the repository

`REPOSITORY` is a checkout path or a repository reference.

- An argument that is absolute, or that is `.` or `..` or starts with `./` or `../`, is a path. It has to be the root of a non-bare checkout.
- Anything else is a repository reference, such as `org/project`, and resolves to the checkout the configuration assigns to it.
- A linked worktree resolves to its primary checkout.

`worktree list` and `worktree branches` without `REPOSITORY` use the repository of the working directory, from any directory inside it. Outside a repository they exit `2`. `worktree add` and `worktree remove` always take their target as an argument.

### `worktree list`

The human listing has one line per working tree with three columns, two spaces apart: the path, the branch, and the state. A detached HEAD reads `detached` followed by the short commit ID. The state column holds `primary`, `locked` and `prunable`, the last two with Git's reason when there is one. Worktrees placed outside the default location and worktrees created by other tools are listed too. With `--json` the command prints one document; see [worktree JSON](worktree-json.md).

With a [`[session]` section](config.md#session), a fourth column shows the label of each working tree's live session and stays empty for one without a session. The command asks Rex once. When Rex cannot answer, the column reads `unknown` on every row, one line on stderr gives the reason, and the exit status stays what the listing makes it:

```text
$ lager worktree list org/project
/home/dev/repos/org/project                   main    primary  project
/home/dev/repos/org/project.worktrees/hotfix  hotfix           project · Hotfix
```

The stderr line reads `lager: warning: REASON`, where `REASON` is one of the session errors in [Outcomes](#outcomes) without its `error:`, such as `session host unavailable: …`.

A failure after the repository is found is one line on stderr and exit `1`, with the readable rows still printed.

### `worktree branches`

The command prints what the Local and Remote tabs of the Worktrees popup show, newest commit first. It reads the branches Git already has and never touches the network; [`worktree add --fetch`](#worktree-add) and the popup's `f` bring remote branches up to date.

Without `--remote` it lists the local branches in four columns under a heading, two spaces apart. They are the branch, the short commit ID, the age of the commit, and where the branch is checked out. The last column holds `primary` for the primary checkout, the path of a linked worktree, or nothing for a branch no worktree has.

With `--remote` it lists the remote-tracking branches, such as `origin/feat/x`, in the same first three columns. The fourth column, headed `local`, names the local branch of the same name and its distance from the remote branch. The distance reads `same commit`, `N ahead`, `N behind` or `N ahead, M behind`, counting commits only on the local branch first. It reads `distance unknown` when Git could not count them. The column ends with `primary` or `in PATH` when a worktree has that local branch checked out. It stays empty for a remote branch without a local one. A remote's `HEAD` is not listed. Without remotes the list is empty and the exit status is `0`.

```text
$ lager worktree branches org/project
branch    commit   age  checked out
main      9f2c1ab  now  primary
feat/new  4d0e7a1  3d
feat/mid  b81c2f0  2w   /home/dev/repos/org/project.worktrees/mid

$ lager worktree branches org/project --remote
branch           commit   age  local
origin/main      9f2c1ab  now  main · same commit · primary
origin/feat/new  71aa0c3  3d   feat/new · 1 ahead
origin/feat/mid  e5d9b02  2w   feat/mid · 1 behind · in /home/dev/repos/org/project.worktrees/mid
```

A list with no rows prints nothing. With `--json` the command prints one document; see [worktree JSON](worktree-json.md#worktree-branches---json). A failed Git call after the repository is found is one line on stderr and exit `1`; the document then holds the failure in `errors`.

### `worktree add`

| Options | Branch | Starts at |
| --- | --- | --- |
| none | A new branch named `NAME` | The primary checkout's HEAD, also when the command runs in a linked worktree |
| `--new-branch NEW` | A new branch named `NEW` | The primary checkout's HEAD |
| `--branch EXISTING`, a local branch | The existing local branch | Where the branch is |
| `--branch REMOTE/EXISTING`, a remote-tracking branch without a local branch of that name | A new local branch `EXISTING` that tracks `REMOTE/EXISTING` | `REMOTE/EXISTING` |
| `--start REF` with a new branch | The new branch | The commit `REF` names in the local repository |

`--branch` looks for the local branch of that name first, then for the remote-tracking branch, such as `origin/feat/x`. A remote branch needs its `REMOTE/` prefix: with only `origin/feat/x` known, `--branch feat/x` exits `1`. When one remote's name extends another's, such as `origin/fork` beside `origin`, `origin/fork/x` belongs to the longer one, as in [`worktree branches`](#worktree-branches). With `--branch`, `NAME` is optional and defaults to the last `/` segment of the local branch name: `--branch origin/feat/session-tabs` creates the worktree `session-tabs`. A `NAME` that is given always wins. When the last segment is not a valid `NAME`, the command exits `2` with `branch BRANCH gives no valid NAME; pass NAME`.

`--start` applies only to a new branch, and `--branch` conflicts with `--new-branch`; both mistakes exit `2`. `NAME` is required without `--branch`. A new branch whose name exists, a `--branch` that names no local or remote-tracking branch, a branch that is checked out in another worktree, and a `--start` that names no local commit exit `1`. The checked-out refusal reads `BRANCH is checked out in PATH`, names the primary checkout or the linked worktree that has the branch, and comes before anything is created. Lager never moves an existing branch.

`worktree add` never touches the network unless `--fetch` is given, so without it a remote branch has to be known to the repository already. With `--fetch`, Lager runs `git fetch REMOTE` once for each remote, in the order `git remote` lists them, before it looks for the branch or resolves `--start`. It passes no `--prune`, so Git's `fetch.prune` decides. A remote that fails prints one line on stderr and the others still run:

```text
lager: warning: fetch REMOTE failed: REASON
```

`REASON` is the first line of Git's message. The command goes on when the branch is found afterwards, and otherwise exits `1` with `no local or remote branch named BRANCH`. A repository without remotes fetches nothing. `--fetch` without `--branch` fetches and then creates the worktree as usual. Git's fetch output goes to stderr, also under `--json`.

`NAME` is one path component: ASCII letters, digits, `.`, `_` and `-`, starting with a letter or digit. Git checks the branch name separately.

The destination is the first of these that applies:

1. `--path PATH`, absolute or relative to the working directory. `..` is resolved by name. The path can lie outside the repository root and is never written to the configuration.
2. With [`worktree_path`](config.md#worktree-path) set: the template with its placeholders expanded. A template with `{relative}` needs `--path` for a primary checkout outside `root`.
3. `<primary>.worktrees/<NAME>`, beside the primary checkout.

Every destination has to be a path where nothing exists, an empty directory included. Lager refuses a destination below a symlink, inside a checkout, inside a Git directory, or still registered as a worktree whose directory is gone. On macOS `/tmp` and `/var` are symlinks, so an explicit path there is written as `/private/tmp/...`. Missing parent directories are created after every check has passed.

Git's own output appears on its own streams, followed by one line from Lager:

```text
$ lager worktree add org/project hotfix
Preparing worktree (new branch 'hotfix')
HEAD is now at 4be1d02 Release 2.3.1
Created worktree /home/dev/repos/org/project.worktrees/hotfix on new branch hotfix
```

The line says how the branch relates to its remote-tracking branch, when there is one:

| Branch | Line ends with |
| --- | --- |
| A new local branch that tracks a remote branch | `on new branch feat/x, tracking origin/feat/x` |
| An existing branch that is behind | `on branch feat/x, 2 behind origin/feat/x` |
| An existing branch that is ahead | `on branch feat/x, 1 ahead of origin/feat/x` |
| An existing branch with both | `on branch feat/x, 1 ahead, 2 behind origin/feat/x` |
| An existing branch at the same commit | `on branch feat/x, up to date with origin/feat/x` |
| A new branch, or an existing branch without a remote-tracking branch | `on new branch hotfix`, `on branch feat/x` |

The remote-tracking branch of an existing local branch is the upstream it is configured with, or else the branch of the same name on the first remote that has one. A `--branch origin/feat/x` that reaches an existing local `feat/x` compares it with `origin/feat/x`, the branch it names, whatever upstream `feat/x` is configured with. Lager reads the remote-tracking refs as they are.

A new worktree holds what Git checks out. Lager copies no environment files, dependencies or ignored files into it and runs none of its own hooks for it. Git runs the repository's `post-checkout` hook as it does for any `git worktree add`.

When Git fails, Lager rolls nothing back. It exits `1` and names what is left, one `remaining:` line each for a directory, a new branch and worktree metadata, or `remaining: nothing`.

`--json` prints one document about the new worktree on stdout and sends Git's output to stderr; see [worktree JSON](worktree-json.md#worktree-add---json).

#### Sessions on `add`

`--open-session` opens the new worktree's [session](#sessions) and shows it in Rex. `--create-session` creates the session and leaves Rex where it is, which suits agents and scripts. The two flags conflict. Without either one, `add` calls no Rex.

The session belongs to the worktree's canonical path and carries its label, such as `project · Hotfix`. A ticket key at the start of the worktree's name moves to the end: `CP-244-sign-in-page` gives `project · Sign in page · CP-244`. A key is capital letters or digits that start with a letter, a `-` and digits, followed by `-`, `_` or the end of the name. After the `Created worktree` line comes one more:

| Flag and outcome | Line |
| --- | --- |
| `--open-session` | `Opened session LABEL` |
| `--create-session`, a new session | `Created session LABEL` |
| `--create-session`, the session exists | `Session LABEL already exists` |

A session exists already when an earlier worktree at the same path left its session running. With `--json` the lines are left out and the document's `session` holds the session.

A session flag without a `[session]` section exits `1` with `error: sessions are not configured; add [session] to CONFIG` before lager creates anything. When the worktree is created and the session fails, the worktree stays, the command prints `error: worktree created, session not opened: REASON` and exits `1`. `REASON` is the session error without its `error:`, such as `session host unavailable: …`; [Outcomes](#outcomes) lists them. With `--json`, stdout stays empty then.

### `worktree remove`

`PATH` is the exact path of a linked worktree, absolute or relative to the working directory. A branch name does not select a worktree. Removal goes through `git worktree remove`; Lager deletes no directory itself and never prunes or repairs. The branch always stays.

Lager prints what it is about to remove, then asks:

```text
$ lager worktree remove /home/dev/repos/org/project.worktrees/hotfix
Remove worktree
  path      /home/dev/repos/org/project.worktrees/hotfix
  branch    hotfix · kept · 2 commits not pushed
  losses    none
```

The confirmation defaults to no. Declining prints `Skipped PATH` and exits `0`; Ctrl-C exits `130`. `--yes` skips the question. Commits on the branch that no remote holds are counted in the summary and never block the removal.

`losses` lists modified files, untracked files and ignored files on one line, then each named state of the worktree on a line of its own. A tracked file marked skip-worktree or assume-unchanged counts as modified whether or not it was edited, because Git's status hides it. A repository deeper inside an ignored directory is part of the ignored files. The Git directory of a linked worktree is read like the one of a checkout in [What `remove` proves](#what-remove-proves): a stopped rebase, `git am`, merge, cherry-pick, revert or bisect is named with the commands that finish or drop it, as `git -C PATH ... --continue or --abort` (the popup, which shows the path, reads `in the worktree: git ...`), and an entry Git does not keep there in normal use is named as `unknown entries in GITDIR: NAME`, with the absolute path of `.git/worktrees/NAME`. Each ref only this worktree sees (`refs/worktree/*`, `refs/bisect/*`, `refs/rewritten/*`) is named as `per-worktree ref REF`, since it goes with the worktree. With any of them except ignored files alone, the command exits `1` unless `--force` is given, with `error: local changes would be lost; rerun with --force to accept these losses` when the losses are files only and `error: the listed state would be lost; ...` otherwise, and the question reads "Accept these losses and remove this worktree?". Git receives `--force` only in that case.

The Git directory of a linked worktree holds without a warning `HEAD`, `index`, `logs`, `refs`, `reftable`, `info`, `config.worktree`, `commondir`, `gitdir`, `locked`, `FETCH_HEAD`, `ORIG_HEAD`, `COMMIT_EDITMSG`, `REBASE_HEAD`, `AUTO_MERGE`, `gc.log`, `fsmonitor--daemon`, any `.ipc` socket, `CLAUDE_BASE`, `opencode` and `modules`, and an entry that is an empty file or directory is not named either.

These block the removal with or without `--force`. Each prints `error: blocked: ...` and, where Git has a command for it, a `hint:` line:

| Blocker | Hint |
| --- | --- |
| The path is the primary checkout | `lager remove IDENTITY` |
| The path is not the root of a Git worktree, or is a symlink | none |
| The path and the Git directory its `.git` file names do not name each other | none; the message names that Git directory |
| The worktree is locked | `git worktree unlock` |
| The path is absent | `git worktree prune` |
| HEAD is detached, or names a ref outside `refs/heads/`, at a commit that no branch, tag or remote ref holds | `git branch keep-NAME` in the worktree |
| A submodule is populated | `git submodule deinit` |
| Git keeps submodule repositories for the worktree in its Git directory (`modules`) | none |
| A stopped rebase or merge, or an interrupted checkout, holds an autostash in the worktree's Git directory (`rebase-merge/autostash`, `rebase-apply/autostash`, `MERGE_AUTOSTASH` or `CHECKOUT_AUTOSTASH_HEAD`) | `git rebase --abort` or `git merge --abort` in the worktree, which puts the stashed changes back; for a checkout, `git stash apply` with the commit the file names, then deleting the file |
| An untracked directory, or an ignored directory itself, is a Git repository of its own, or a directory with tracked or untracked files holds a `.git` entry | none; the message names the directory |
| Submodule state, local state or HEAD cannot be read | none |

A detached commit counts as held when it is an ancestor of a commit under `refs/heads/`, `refs/tags/` (peeled to a commit) or `refs/remotes/`. HEAD, reflogs, the stash, per-worktree refs and replacement refs do not count. Only a ref under `refs/heads/` is a branch that stays: a HEAD that names any other ref is checked like a detached one, and the summary reads `detached` with the short commit ID. A submodule that `.gitmodules` declares and that holds no repository in the worktree does not block while its directory is empty. Git reports nothing inside a submodule path, so any entry in that directory blocks as unreadable submodule state; the message names the path.

For an absent path Lager names the owning repository when the command runs inside it. No remote origin is needed for any of this.

Lager checks again immediately before it calls Git. If the worktree differs from what the summary showed (its losses, its HEAD, its lock, its ownership), the command exits `1` and removes nothing.

#### Sessions on `remove`

`--close-session` closes the worktree's [session](#sessions) once Git has removed the worktree. A refused, blocked or declined removal leaves the session running. After the `Removed worktree` line comes `Closed session LABEL`, or `No session for PATH` when the worktree has no live session. Closing a session ends every program in its panes.

A `--close-session` without a `[session]` section exits `1` with `error: sessions are not configured; add [session] to CONFIG` before lager inspects or removes anything. When the worktree is removed and closing fails, the command prints `error: worktree removed, session not closed: REASON` and exits `1`; the session keeps running and stays in `lager session list`. `lager session close PATH` closes it by the worktree's path.

The worktree commands print `error:` and `hint:` lines, the session commands print `error:` lines, and the other commands prefix diagnostics with `lager:`.

## Sessions

`lager session` opens a checkout as a terminal session in Rex with the tabs and panes of the configured layout. Every pane starts in the checkout. The commands need a [`[session]` section](config.md#session) in the configuration; without one they exit `1` with `error: sessions are not configured; add [session] to CONFIG` and call no Rex. Only `session open`, `--open-session`, Enter on a row of the inventory or the Worktrees popup, Show session in the `s` popup, and a worktree created from the popup with `[x] Open session` change what Rex shows. Every other call, `session create` and `--create-session` included, leaves Rex's view alone. The [sessions how-to](../how-to/sessions.md) walks through the setup.

Lager keeps one session per checkout and finds it again through a record on this machine, never by its label. A session made by hand, or by another tool, is unknown to lager. Every command first asks Rex which sessions are live and forgets the records of the others, so a session closed in Rex is created again on the next `open` or `create`.

### Naming the checkout

`REPOSITORY` is a checkout path or a repository reference:

- A path (absolute, `.`, `..`, or starting with `./` or `../`) names the working tree it lies in, from any directory inside it. Inside a linked worktree that is the worktree.
- A reference such as `org/project` names the primary checkout the configuration assigns to it.

`NAME` picks a linked worktree of that repository by its directory name. No match, or more than one, exits `1` and lists the linked worktrees, or the matches, one indented path per line, followed by `error: PATH: ERROR` for each worktree entry Git could not read:

```text
error: no linked worktree of /home/dev/repos/acme/core is named spike
  /home/dev/repos/acme/core.worktrees/review
```

```text
error: several linked worktrees are named spike
  /home/dev/one/spike
  /home/dev/two/spike
```

`open` and `create` need the checkout's directory and exit `1` with `error: not a Git checkout: PATH` without it; for a reference, `PATH` is the destination under the root. `close` also reaches a worktree whose directory is gone. While Git still lists the worktree, `REPOSITORY NAME` names it. A worktree removed with `git worktree remove`, or by `lager worktree remove` without `--close-session`, leaves its session running and in `lager session list`. Git does not list that worktree, so `REPOSITORY NAME` cannot name it; `lager session close PATH` closes the session recorded under its path. With no session recorded there, `close` exits `1` with `error: not a Git checkout: PATH`.

### Picking the checkout

`open` and `close` without `REPOSITORY` let you pick the checkout in `fzf`. Each row shows a label and a path. `open` offers every checkout under the root and every worktree of their repositories, and a trailing ` ●` marks a checkout with a live session. `close` offers only the checkouts with a live session. Lager then acts as if the picked checkout's path were given as `REPOSITORY`.

A pick acts on one checkout. Marking more than one exits `2` with `error: session open takes one checkout; N were picked`. Esc or Ctrl-C in `fzf` exits `130` and changes nothing. With no rows to offer, `fzf` does not start and the command exits `0`. Outside a terminal there is no picker: the command exits `2` with `error: session open requires a repository outside a terminal` and starts no `fzf`. For `close`, both lines say `session close`. Without a `[session]` section the command fails as above before any of this.

### Labels

A session's label is the primary checkout's directory name, such as `core`. A linked worktree's label adds its directory name in words: `-` and `_` become spaces and the first letter is upper-cased, so `dev_spike-one` gives `core · Dev spike one`. Control characters are dropped, the label is cut to at most 128 bytes on a character boundary, and surrounding whitespace is trimmed. For an existing session lager prints the label it recorded at creation, also when the label was edited in Rex since.

### Outcomes

| Command and outcome | Output | Exit |
| --- | --- | --- |
| `create`, a new session | `Created session LABEL` | `0` |
| `create`, the session exists | `Session LABEL already exists` | `0` |
| `open`, new or existing | `Opened session LABEL` | `0` |
| `close` | `Closed session LABEL` | `0` |
| `close PATH` of a removed worktree with a recorded session | `Closed session LABEL` | `0` |
| `close`, no live session | `No session for PATH` | `0` |
| No `[session]` section, or no configuration file | `error: sessions are not configured; add [session] to CONFIG` | `1` |
| Rex is not installed or not running | `error: session host unavailable: REASON` | `1` |
| A Rex call fails on a running Rex | `error: session host failed: REASON` | `1` |
| The checkout is missing | `error: not a Git checkout: PATH` | `1` |
| The record cannot be locked, read or written | `error: could not lock sessions: …`, `error: could not read sessions PATH: …` or `error: could not write sessions PATH: …` | `1` |
| `open` or `close` without `REPOSITORY` outside a terminal | `error: session open requires a repository outside a terminal` | `2` |
| More than one checkout picked | `error: session open takes one checkout; N were picked` | `2` |
| The picker is cancelled | nothing | `130` |
| `fzf` is missing or fails, or the `open` picker cannot resolve or walk the root | `error: REASON`, such as `error: fzf is required for interactive repository selection; install fzf and try again` | `1` |
| Invalid arguments | clap's usage error | `2` |

Success lines go to stdout, error lines to stderr. `PATH` is the canonical checkout path. `REASON` is Rex's own first line, such as `no Rex server is running at SOCKET, and autostart is disabled`, or one of lager's: `rex is not installed`, `no Rex app connected`, `rex did not answer within 10 s`, `rex listed no session ids`.

Every command that gets past its arguments asks Rex first, `list` and a `close` that finds nothing included, so with Rex unavailable each one exits `1`. An `open` or `close` without `REPOSITORY` outside a terminal fails before that and calls no Rex. Lager never starts the Rex server. `open` creates the session before it asks Rex to show it, so when showing fails the session stays and `list` shows it. It asks the connected Rex app that owns the pane lager runs in, named by `REX_BLOCK`, else the app that connected last.

`close` forgets the session, then asks Rex to end it. When Rex fails, the record comes back. Closing a session ends every program in its panes. Run from inside the session it closes, the command ends with the session, so its `Closed session` line is not seen; the session is closed and forgotten all the same.

`create --json` prints one document with the session and its panes by name, and `list --json` prints every recorded session; see [session JSON](session-json.md).

### `session list`

The human listing has one line per checkout with a live session, sorted by path, with three columns two spaces apart: the label, the path and Rex's session id. It has no header, and with no sessions it prints nothing.

```text
$ lager session list
core              /home/dev/repos/acme/core                      session:01a1f8aa-76be-721e-8f28-6e3ba611fe57
core · Dev spike  /home/dev/repos/acme/core.worktrees/dev-spike  session:01a1f8ab-8ffc-76ae-836e-30d02892582e
```

## Agent skill

`lager skill` writes the usage guide for coding agents to stdout. The guide is embedded in the binary, so it describes the commands of the installed version. It reads no configuration and touches no file.

`lager skill install` writes `SKILL.md` and `references/setup.md` to `$HOME/.agents/skills/lager`, creating the directories and replacing existing files, then prints `Installed skill to PATH`. `SKILL.md` tells the agent to run `lager skill`; `references/setup.md` covers installing lager for the case that the command is missing; configuration is part of the guide. The command fails with exit `1` when `HOME` is unset or a file cannot be written.

`npx skills add nikbrunner/lager --skill lager` installs the same two files from GitHub.

## Non-interactive use

Outside a terminal, Lager never prompts:

- `init` requires `--root`, one root-creation choice, and one GitHub choice.
- `add` requires exactly one of `--register` or `--no-register`, unless `--post-clone` supplies registration.
- `create` requires exactly one of `--register` or `--no-register`, unless `--post-clone` supplies registration or `--local` is given.
- `remove` requires exactly one of `--unregister` or `--keep-registered`, plus `--yes`, and `--force` as well when the checkout has warnings other than ignored files.
- `tui` requires TTY stdin and stdout; use `status --json` for automation.
- `worktree remove` requires `--yes`, and `--force` as well when the worktree has local losses other than ignored files.

`--post-clone` conflicts with `--no-register`. `status --include-archived` and `tui --include-archived` require `--remote`. Explicit repository arguments bypass the picker.

## Output and exit status

Flag-driven and JSON output contain no interactive styling. `status --json` writes one stable JSON document to stdout; warnings and problems use stderr. Git and hook processes retain their native streams, except under `worktree add --json`, where their stdout goes to stderr. A selected repository without a post-clone hook reports that on stderr.

Lager-owned human fields escape C0, DEL, and C1 controls: newline, carriage
return, and tab appear as `\n`, `\r`, and `\t`; other controls appear as
`\x00` through `\x9f`. Literal backslashes appear as `\\`, so a literal
`\x1b` cannot impersonate an escaped ESC. Status table columns and picker columns
are separated by the renderer; field values cannot inject extra rows or columns.
This applies to diagnostics, progress messages, prompt labels/default hints, and
picker labels. It does not change references, paths, hook commands, prompt
answers, JSON field values, or native Git/hook streams.

Removal picker labels are rendered from identity and exact path, not parsed from
display text. The Rust `Fzf` adapter treats `SelectionCandidate.display` as an
opaque escaped field when `exact_path` is absent; when present, it renders the
identity and path instead. Duplicate labels map back to distinct untouched
candidates by hidden row ID, in the order returned by the picker.

A picker or repository interaction cancellation exits 130. Inventory's `q` uses the exit status described above. Invalid usage exits 2. Configuration, provider, Git, hook, filesystem, and aggregate failures exit 1. Success, no-op, empty selections, and explicitly skipped removals exit 0.

See [status JSON](status-json.md), [worktree JSON](worktree-json.md), [session JSON](session-json.md), [exit codes](exit-codes.md), [automation](../how-to/automation.md), and [safe removal](../how-to/remove-safely.md) for the detailed contracts.

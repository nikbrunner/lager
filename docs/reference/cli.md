# CLI reference

```text
lager [--config PATH] <COMMAND>
```

Lager selects the configuration path in this order:

1. `--config PATH`
2. `LAGER_CONFIG`
3. `$HOME/.config/lager/config.toml`

`--config` and `LAGER_CONFIG` accept any path. The default path is derived from `HOME`, or from the current directory when `HOME` is unavailable.

The interactive version of these commands, `lager tui`, has its own page: the [TUI reference](tui.md).

## Commands

| Command | Syntax | Behavior |
| --- | --- | --- |
| `init` | `init --root ROOT [--create-root\|--no-create-root] [--github\|--no-github]` | Creates a configuration once. It optionally creates the root and adds the GitHub provider. |
| `register` | `register [REPOSITORY]... [--post-clone CMD] [--include-archived]` | Declares repositories or wildcards. A hook belongs to an explicit declaration. |
| `unregister` | `unregister [REPOSITORY]... [--include-archived]` | Removes explicit declarations, or excludes concrete members from matching wildcards. Prints `removed`, or `already unmanaged` when nothing covered the repository. |
| `add` | `add [REPOSITORY]... [--register\|--no-register] [--post-clone CMD] [--include-archived]` | Creates local checkouts. A checkout already at the destination is a no-op that prints `Already cloned REPOSITORY` on stderr. `--post-clone` implies `--register`. |
| `ensure` | `ensure [--include-archived]` | Creates missing effective declarations sequentially. It never pulls or resets an existing checkout. A repository that fails to clone and that `gh` cannot find on GitHub is skipped with a warning. |
| `hook` | `hook [REPOSITORY]...` | Runs hooks for explicit declarations. Without repositories, it opens a picker of the explicit declarations. |
| [`status`](#status), `list`, `ls` | `status [--remote] [--include-archived] [--registered] [--worktrees] [--json]` | Prints every repository with its state, as a table or as JSON. |
| [`tui`](tui.md) | `tui [--remote] [--include-archived]` | Opens the interactive table. |
| [`remove`](#remove) | `remove [REPOSITORY]... [--unregister\|--keep-registered] [--yes] [--force] [--remote] [--close-session]` | Permanently deletes local checkouts, and with `--remote` one repository on GitHub too. |
| [`create`](#create) | `create <REPOSITORY> [--public] [--description TEXT] [--readme] [--gitignore TEMPLATE] [--license LICENSE] [--template OWNER/REPO] [--no-clone] [--local] [--from DIR] [--register\|--no-register] [--post-clone CMD]` | Creates a repository on GitHub, or with `--local` on this machine only, and checks it out. |
| [`rename`](#rename-archive-and-visibility) | `rename <REPOSITORY> <NEW_NAME> [--yes]` | Renames a repository on GitHub, then its origin, checkout and declaration. |
| [`archive`](#rename-archive-and-visibility) | `archive <REPOSITORY> [--undo]` | Archives a repository on GitHub, or unarchives it with `--undo`. |
| [`visibility`](#rename-archive-and-visibility) | `visibility <REPOSITORY> <public\|private> [--yes]` | Makes a repository on GitHub public or private. |
| [`worktree list`](#worktree-list) | `worktree list [REPOSITORY] [--json]` | Lists the primary checkout and every linked worktree of one repository. |
| [`worktree branches`](#worktree-branches) | `worktree branches [REPOSITORY] [--remote] [--json]` | Lists the local branches of one repository, or with `--remote` its remote-tracking branches, newest commit first. |
| [`worktree add`](#worktree-add) | `worktree add <REPOSITORY> [NAME] [--branch EXISTING \| --new-branch NEW] [--start REF] [--path PATH] [--fetch] [--open-session \| --create-session] [--json]` | Creates a linked worktree through `git worktree add`. |
| [`worktree remove`](#worktree-remove) | `worktree remove <PATH> [--yes] [--force] [--close-session]` | Removes one linked worktree through `git worktree remove` and keeps its branch. |
| [`session open`](#sessions) | `session open [REPOSITORY] [NAME]` | Shows the checkout's terminal session in Rex, creating it first when there is none. |
| [`session create`](#sessions) | `session create <REPOSITORY> [NAME] [--json]` | Creates the checkout's session without showing it. |
| [`session close`](#sessions) | `session close [REPOSITORY] [NAME]` | Closes the checkout's session. |
| [`session list`](#session-list) | `session list [--json]` | Lists the checkouts that have a session. |
| [`skill`](#agent-skill) | `skill [install]` | Prints the usage guide for agents. `skill install` writes the agent skill to `$HOME/.agents/skills/lager`. |

### Naming a repository

A `REPOSITORY` argument takes one of these forms:

| Form | Example | Clones over |
| --- | --- | --- |
| GitHub shorthand | `org/project` | SSH |
| Repository identity | `github.com/org/project` | SSH |
| Clone URL | Any SCP, SSH, HTTP(S) or file URL | The URL as written |

Shorthand and identities use the `ssh_user` and `ssh_port` of the [provider](config.md#provider-fields) configured for their host, and user `git` on port 22 without one.

Clone URLs keep their transport and text, with or without a `.git` suffix. SCP URLs accept any username, and SSH URLs keep custom usernames and ports. Only an HTTP(S) `/projects/PROJECT/repos/REPO/browse` URL, as a browser shows it, becomes `ssh://git@HOST:7999/PROJECT/REPO.git`.

URLs with credentials in them, with a query or with a fragment are rejected before lager prompts, writes or starts anything, and the message does not repeat the value. Use a credential helper or SSH instead.

### Defaults and prompts

| Situation | Default behavior |
| --- | --- |
| `init` in a terminal without `--root` | Prompts with `repos`. |
| `init` without a root-creation choice | Prompts to create the root, default yes. |
| `init` without a GitHub choice | Prompts to configure GitHub, default yes. |
| `register`, `unregister`, `add`, or `hook` without repositories | Uses `fzf --multi` to select candidates. |
| `session open` or `session close` without `REPOSITORY` | Uses `fzf` to pick one checkout; see [Picking the checkout](#picking-the-checkout). |
| `remove` without repositories | Uses `fzf` to select local checkouts that have an `origin`; guards run after selection. |
| Interactive `register` without `--post-clone` | Asks whether to add a hook for each repository, default no. |
| Interactive `add` without a registration choice | Asks whether to register each successful checkout, default yes, then offers its hook. |
| Interactive `create` without a registration choice | Without `--local`, asks before anything is created whether to register the new repository, default yes, then offers its hook. With `--no-clone` it asks only whether to register. |
| Interactive `remove` without `--yes` | Asks to remove each existing checkout, default no. |
| Interactive `remove` without a registration choice | Asks whether to unregister after successful or absent disk removal, default yes. |

`init` still writes the configuration when Git, `fzf`, or authenticated `gh` is missing. It reports those missing tools on stderr.

### Outside a terminal

Outside a terminal, Lager never prompts, and a command that would need an answer exits `2`:

- `init` requires `--root`, one root-creation choice, and one GitHub choice.
- `register`, `unregister`, `add`, `hook`, `remove`, `session open` and `session close` require a repository.
- `add` requires exactly one of `--register` or `--no-register`, unless `--post-clone` supplies registration.
- `create` requires exactly one of `--register` or `--no-register`, unless `--post-clone` supplies registration or `--local` is given.
- `remove` requires exactly one of `--unregister` or `--keep-registered`, plus `--yes`. With `--remote` it requires `--yes` and no registration choice.
- `rename`, `visibility` and `worktree remove` require `--yes`.
- `tui` requires a terminal for stdin and stdout; use `status --json` for automation.

`remove` and `worktree remove` also need `--force` when local work other than ignored files would be lost, and exit `1` without it.

`--post-clone` conflicts with `--no-register`. `status --include-archived` and `tui --include-archived` require `--remote`.

### Registration batches

`register` collects all per-repository hook choices before it commits one configuration update, whether references come from arguments or the picker. Invalid references, conflicting hooks, or cancelled prompts leave the configuration unchanged. Cancellation exits `130`.

Successful batches report `added` or `already managed` for each input in order. Equivalent repeated references are no-ops after the first change. `add` and `ensure` work through their targets one by one, so one that fails leaves the others done.

## `status`

`status` scans the root the way `tui` does and prints one row per repository. It writes nothing to the configuration or to any repository. `list` and `ls` are aliases with the same options, output and exit status.

| Option | Effect |
| --- | --- |
| none | Reads configuration and disk, and asks GitHub through `gh` about each declared GitHub repository without a checkout. The answer fills `remote` in the JSON document; a lookup that fails is ignored. Wildcard members appear only where a checkout exists. |
| `--remote` | Expands wildcards through their providers. `tui` with [remote discovery](tui.md#remote-discovery) on also lists the providers' other repositories. |
| `--include-archived` | Adds archived wildcard members; needs `--remote`. |
| `--registered` | Keeps declared repositories only. |
| `--worktrees` | Reads each checkout's linked worktrees and lists them below it, as `├ NAME` or `└ NAME`. A worktree that cannot be read is then a problem. |
| `--json` | Prints one [JSON document](status-json.md). It also has a row for each wildcard itself. |

The table has the columns repository, owner, local, branch, status and registration, with the text and order of the [TUI's table](tui.md#columns), aligned with two spaces and never truncated. An archived repository reads `NAME [archived]`. An empty inventory prints the header only.

Each problem is one line on stderr and makes the command exit `1`: an unreadable path, a root that is not a directory, a failed Git observation, or with `--remote` a failed provider or repository lookup. The rows are still printed. A root that does not exist yet is no problem: the declared rows read `missing`, and stderr has one note such as `lager: ~/repos: root does not exist yet`.

## `remove`

`remove` deletes a checkout from disk. `--unregister` removes its declaration too, and `--keep-registered` keeps it. Output is one line per repository: `removed`, `absent` when there was no checkout, or `skipped` when you declined.

| Option | Effect |
| --- | --- |
| `--yes` | Skips the confirmation. In a terminal, losses that need `--force` still bring up a question. |
| `--force` | Accepts the losses listed. Checks of the root, symlinks and the origin stay in force. |
| `--remote` | Deletes the repository on GitHub too; see [`remove --remote`](#remove---remote) |
| `--close-session` | Closes the checkout's session; see [Sessions on `remove` of a checkout](#sessions-on-remove-of-a-checkout) |

### What `remove` proves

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

### `remove --remote`

`remove REPOSITORY --remote` deletes one repository on GitHub, then its checkout and its declaration. It needs `delete` in the provider's [`remote_actions`](config.md#provider-fields), and `gh` with the `delete_repo` scope:

```sh
gh auth refresh --hostname github.com --scopes delete_repo
```

It takes exactly one repository, includes `--unregister` and conflicts with `--keep-registered`. In a terminal it asks you to type `owner/name`; any other answer prints `REPOSITORY: skipped`, exits `0` and changes nothing. Outside a terminal it needs `--yes` and exits `2` without it.

The checks of [What `remove` proves](#what-remove-proves) run on the checkout before GitHub is touched. A loss that needs `--force` exits `1` without it, in a terminal too, and `--force` accepts the losses listed. Output is `REPOSITORY: deleted remote`, followed by `, removed` and `, unregistered` for what it changed locally. When a local step fails after the delete, the error names the `lager remove` command that finishes it.

### Sessions on `remove` of a checkout

`--close-session` closes the [session](#sessions) of each checkout once `remove` has removed it, with or without `--remote`. After the `REPOSITORY: removed` line, or `REPOSITORY: deleted remote, removed, …` with `--remote`, comes `Closed session LABEL`, or `No session for PATH` when the checkout has no live session. A skipped, blocked or failed removal leaves the session running. Closing a session ends every program in its panes.

A `--close-session` without a `[session]` section exits `1` with `lager: sessions are not configured; add [session] to CONFIG` before lager inspects or removes anything. When the checkout is removed and closing fails, the command prints `lager: REPOSITORY: checkout removed, session not closed: REASON`, goes on with the other repositories and exits `1`; the session keeps running and stays in `lager session list`. `lager session close PATH` closes it by the checkout's path. Lager asks Rex for its live sessions before it closes one, so while Rex is missing or stopped every removed checkout gets that line with `session host unavailable: REASON`, whether a session was recorded for it or not, and the command exits `1`.

## `create`

```text
lager create <REPOSITORY> [--public] [--description TEXT] [--readme] [--gitignore TEMPLATE]
             [--license LICENSE] [--template OWNER/REPO] [--no-clone] [--local]
             [--from DIR] [--register|--no-register] [--post-clone CMD]
```

`create` makes one repository. `REPOSITORY` is exactly one `owner/name` reference, parsed as every other command parses one; `owner/name` is on `github.com`. A wildcard, a name with more or fewer than two segments, or a leading `-` is refused.

On GitHub, `create` needs `create` in the provider's [`remote_actions`](config.md#provider-fields) and a logged-in `gh`. It refuses a checkout path that is taken and a name GitHub already has, before it creates anything. It then runs `gh repo create`, clones the new repository into the root, and declares it as `--register` or `--post-clone` ask. Output is `REPOSITORY: created`.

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

## `rename`, `archive` and `visibility`

```text
lager rename <REPOSITORY> <NEW_NAME> [--yes]
lager archive <REPOSITORY> [--undo]
lager visibility <REPOSITORY> <public|private> [--yes]
```

Each command changes one repository on GitHub. It needs the action of the same name in the provider's [`remote_actions`](config.md#provider-fields) and a logged-in `gh`. `REPOSITORY` is one `owner/name` reference, spelled as GitHub spells it.

`rename` keeps the owner. After GitHub it sets the checkout's `origin`, moves the checkout to its new path and rewrites the declaration. It prints `REPOSITORY: renamed to OWNER/NEW_NAME`, followed by `, moved` and `, redeclared` for what it changed locally. Before it touches GitHub, it refuses:

- a new name that GitHub or the configuration already has
- a destination that exists
- a checkout with linked worktrees
- a checkout whose `origin` is another repository

When a local step fails after the rename, the error names what is done and the commands that finish the rest. GitHub redirects the old URL to the new name.

`archive` runs without a question and prints `REPOSITORY: archived`, or `unarchived` with `--undo`. `visibility` prints `REPOSITORY: made public` or `made private`. Either command exits `0` when the repository is already in that state and says so, such as `already archived`. Making a repository private erases its stars and watchers for good and detaches its forks.

In a terminal, `rename` and `visibility` ask first, default no; declining prints `REPOSITORY: skipped` and exits `0`. Outside a terminal both need `--yes` and exit `2` without it.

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

The command prints what the Local and Remote tabs of the [Worktrees popup](tui.md#worktrees-and-branches) show, newest commit first. It reads the branches Git already has and never touches the network; [`worktree add --fetch`](#worktree-add) and the popup's `Ctrl+r` bring remote branches up to date.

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

## Sessions

`lager session` opens a checkout as a terminal session in Rex with the tabs and panes of the configured layout. Every pane starts in the checkout. The commands need a [`[session]` section](config.md#session) in the configuration; without one they exit `1` with `error: sessions are not configured; add [session] to CONFIG` and call no Rex. Only `session open`, `--open-session`, and the [TUI's ways to open a session](tui.md#sessions) change what Rex shows. Every other call, `session create` and `--create-session` included, leaves Rex's view alone. The [sessions how-to](../how-to/sessions.md) walks through the setup.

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

## Output and exit status

Flag-driven and JSON output contain no interactive styling. `status --json` writes one stable JSON document to stdout; warnings and problems use stderr. Git and hook processes retain their native streams, except under `worktree add --json`, where their stdout goes to stderr. A selected repository without a post-clone hook reports that on stderr.

The worktree commands print errors as `error:` and `hint:` lines and warnings as `lager: warning:`. The session commands and `skill install` print `error:` lines. The other commands prefix diagnostics with `lager:`.

Text that lager prints for people escapes control characters: newline, carriage return, and tab appear as `\n`, `\r`, and `\t`, other C0, DEL and C1 controls as `\x00` through `\x9f`, and a literal backslash as `\\`. A name from outside can therefore not change the terminal or add rows and columns. References, paths, hook commands, JSON values and the output of Git and hooks stay as they are.

[Exit codes](exit-codes.md) lists the exit status of every command.

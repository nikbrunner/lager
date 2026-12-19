# TUI reference

```text
lager tui [--remote] [--include-archived]
```

`lager tui` opens the inventory: one table of every repository on your list and in your folder. `--remote` starts with [remote discovery](#remote-discovery) on, and `--include-archived` needs `--remote`. The TUI needs a terminal for stdin and stdout; scripts use [`lager status --json`](status-json.md).

This page describes each part of the screen and each popup with its default keys. [Key maps](config.md#inventory-key-maps) change the keys. The commands behind the actions are in the [CLI reference](cli.md).

## Keys

In the table:

| Key | Action |
| --- | --- |
| `j`, `k`, arrow keys | Move between rows |
| `/` | [Search](#search) |
| `Space` | [Mark](#marks) the row |
| `Esc` | Clear every mark; without marks, clear the search |
| `Backspace` | Clear the search |
| `Enter` | Open the row's [session](#sessions) |
| `s` | [Session popup](#session-popup): create, show, rename, close |
| `i` | Inspect the row: full paths, origin and every hidden column |
| `a` | [Add](#add) a repository by reference |
| `c` | [Create](#create-repository) a repository |
| `R` | [Register or unregister](#register-and-unregister) |
| `d` | [Delete](#delete) from the places you tick |
| `r` | [Remote](#remote): browser, visibility, archive, rename, publish |
| `w` | [Worktrees and branches](#worktrees-and-branches) |
| `b` | The same popup on the local branches |
| `g` | Open [lazygit](#lazygit) in the checkout |
| `y` | [Yank](#yank) a path, remote, identity or branch |
| `f` | [Filter](#filter) the rows |
| `Ctrl+s` | Only rows with an open session |
| `Ctrl+d` | Only rows with changes |
| `t` | [Toggle display](#toggle-display): worktree rows, remotes, archived |
| `p` | Problems: every failure that makes the TUI exit `1` |
| `Ctrl+p` | [Palette](#palette): find any action by name |
| `Ctrl+r` | [Refresh](#refresh) |
| `?`, `F1` | Help for the current mode |
| `q` | Quit |

In every popup without a text field:

| Key | Action |
| --- | --- |
| `j`, `k`, arrow keys, `Tab`, `Shift+Tab` | Move |
| `PageUp`, `PageDown` | Move or scroll by a page |
| `Enter` | Choose |
| `Esc`, `q` | Close, or go back one step |
| `?` | Help |
| `Ctrl+q` | Quit the TUI |

A running [job](#jobs-and-batches) takes every key and has rules of its own.

### Text fields

Every text field edits at a cursor. Letters are text there, so help is `F1` and quit is `Ctrl+q`. A key that the `search` or `input` key map binds to an action runs that action instead of editing.

| Key | Edit |
| --- | --- |
| `Left`, `Right` | Move by character |
| `Home`, `End`, or `Ctrl+a`, `Ctrl+e` | Move to the start or end |
| `Alt+Left`, `Alt+Right`, or `Alt+b`, `Alt+f` | Move by word, a run of letters and digits |
| `Backspace`, `Delete` | Remove the character before or under the cursor |
| `Alt+Backspace`, `Ctrl+w` | Remove the word before the cursor |
| `Ctrl+u` | Remove everything before the cursor |

## Screen

From top to bottom:

1. The header: the mode, the number of visible rows with worktree rows counted apart (`10 rows · 4 worktrees`), and the number of problems once there is one.
2. The [source line](#source-line): how far the scan and the providers are.
3. The search row.
4. The table, with a gutter for marks before each name.
5. The status line: the current state or the outcome of the last action.
6. The hint footer. While a popup is open it stays empty, and the popup shows its own hints.

### Columns

| Terminal width | Columns |
| --- | --- |
| 113 columns or more | repository, owner, local, branch, status, registration |
| 99 to 112 | Without registration |
| Below 99 | repository, branch, status |

Inspect shows the values of hidden columns. The table shows short repository names and paths relative to `~`.

The owner is the first folder of the row's path below the root, so `~/repos/imfusion/cp/repo` shows `imfusion`. A repository directly in the root or outside it shows `—`.

Rows are sorted by owner and then by repository name, ignoring case, with rows that have no owner last. Several checkouts of one origin each have a row. A checkout without an origin reads `No origin`.

### Source line

| Text | Meaning |
| --- | --- |
| `Local: cached` | The rows come from the last run; the scan has not replaced them yet. |
| `Local: scanning` | The scan is running. |
| `Local: incomplete, still scanning` | The scan is running and could not read a path. |
| `Local: incomplete` | The scan finished and could not read a path. |
| `Local: ready` | The scan finished. Git statuses are pending, or remote discovery is on. |
| `Local + registrations · remote off` | Everything local is read. |

`status: N pending` follows while Git statuses are outstanding, and `filter:` with the ticked values while a filter is active. A scan that could not read a path adds a warning line, `! Scan incomplete:`, with each path and its reason, and each ignored repository (`PATH ignored: bare repository`). [Remote discovery](#remote-discovery) adds the state of each provider.

An inventory without rows and registrations says so in the table, names the root and offers `a`. A root that does not exist yet reads `~/repos does not exist yet`; that is not a problem.

## Search

`/` ranks the rows as you type and moves the cursor to the best match. `Enter` or `Esc` leaves the field and keeps the search; `Backspace` in the table clears it.

Search matches the repository name and owner, and worktree rows by worktree name and branch. A query with a `/` matches the local path as the table shows it. The syntax is that of `fzf`: space, `'`, `^`, `$`, `!` and smart case.

A matching worktree keeps its repository row above it, and a matching repository keeps its worktrees below it.

## Marks

`Space` marks a row: `▌` appears in the gutter and the background is tinted. With marks, `R`, `d`, and the clone and remove lines of the palette act on every marked row, hidden ones included. Other actions use the current row or refuse with `one row only · N marked`.

Marks survive search, filter and refresh while their row exists. The search row counts the marked rows and those hidden, and the status line names marks that left with their row. Worktree rows cannot be marked.

Search, cursor and marks last for one run.

## Palette

`Ctrl+p` opens `Actions · <row>`, a text field over every action of the current row and the inventory. Typing filters the list, `Up` and `Down` or `Ctrl+p` and `Ctrl+n` select, `Enter` runs the action as its key would, and `Esc` closes it.

Each line shows the action's keys on the right, such as `y p` or `r o`. An action that does not apply is dimmed with its reason; `Enter` on it repeats the reason and keeps the palette open.

These actions have no default key and are reached through the palette or a [key map](config.md#inventory-key-maps):

- Clone only, Clone + register
- Remove only, Remove + unregister, Delete everywhere…
- Retry failed providers, Include archived
- Open in browser, Move, Archive and Visibility, which the [Remote popup](#remote) also has

## Filter

`f` opens a popup of values to tick. The table narrows at once.

| Group | Values |
| --- | --- |
| Changes | `dirty`, `clean` |
| Owner | Every owner, and `—` for rows without one |
| Registration | `explicit`, `wildcard`, `unregistered`, `excluded`, each while a row has it |
| Session | `open`, `none`; needs a [`[session]` section](config.md#session) and an answer from Rex |

`Space` ticks a value, `c` clears all of them, and `Enter`, `Esc` or `q` closes the popup and keeps the filter. Values in one group combine with "or", groups with "and". The number beside a value counts the rows that have it in the whole inventory.

`Ctrl+s` toggles `open` and `Ctrl+d` toggles `dirty` without the popup. Without a `[session]` section, or before Rex has answered, `Ctrl+s` changes nothing and the status line says why.

The filter follows these rules:

- A row without a known status (missing, remote only, unknown, error) matches neither `dirty` nor `clean`. A stale status counts until it is read again.
- Ticking `open` or `dirty` shows the worktree rows, since a worktree has changes and a session of its own. They hide again with the tick, unless you switched them with `t w`.
- A worktree row matches Changes and Session by its own values, and Owner and Registration by its repository's. A matching worktree keeps its repository row above it.
- Search applies on top of the filter. Marks on hidden rows stay.
- The filter lasts for the run and survives a refresh. A value that no row has any more drops out.

## Toggle display

`t` opens three switches. The letter flips its line, as do `Space` and `Enter` on the selected one.

| Letter | Line | Effect |
| --- | --- | --- |
| `w` | Worktree rows | Shows linked worktrees below their repository |
| `r` | Remotes | Turns [remote discovery](#remote-discovery) on or off; without a provider it reads `no providers configured` |
| `a` | Archived repositories | Includes archived repositories; needs Remotes |

### Worktree rows

A worktree row shows `├` or `└` with the worktree's directory name, then its path, branch, status and session dot. Owner and registration stay empty, since they belong to the repository.

| Key on a worktree row | Effect |
| --- | --- |
| `Enter`, `s` | The worktree's session |
| `i`, `g`, `y` | Inspect, lazygit and yank for the worktree |
| `d` | Delete the worktree |
| `w`, `b` | Worktrees and branches of its repository |
| Every other action on the row | `ACTION unavailable: REASON`, such as `a worktree belongs to the repository above` |

Lager reads worktrees in the background after the scan; until then the status line reads `Worktrees loading…`. A worktree that cannot be read is a problem only while the rows are shown. One whose directory is gone has no row and appears as `prunable` in the [Worktrees popup](#worktrees-and-branches).

## Add

`a` takes one repository reference: `org/project`, `github.com/org/project` or a clone URL. On a remote candidate it starts with that repository. A wildcard is refused, and so is a reference with credentials, a query or a fragment, whose text is not shown again.

`Enter` opens a preview with the identity, the checkout state, the registration and any post-clone hook. It offers:

| Choice | Effect |
| --- | --- |
| Register only | Adds the repository to the configuration |
| Clone only | Clones it to the path shown |
| Clone + register | Both |
| Back | Returns to the field |

The checkout state is what sits at the configured path: `missing`, `cloned`, `conflict` (another repository), `unreadable`, or `unknown` while nothing was observed there. Only `missing` and `cloned` allow the clone choices.

## Create repository

`c` opens a form with the options of [`lager create`](cli.md#create). `Tab` and `Shift+Tab` move between the fields, `Space` ticks, `Enter` creates from any field, and `Esc` cancels.

| Field | Starts as | Meaning |
| --- | --- | --- |
| Owner | The current row's owner | With Remote, your GitHub login and organizations are offered; without it, the folders in the root. `Tab` takes the highlighted one. |
| Name | Empty | The repository and folder name |
| Description | Empty | `--description` |
| Remote | Ticked when a provider allows `create` | Creates on GitHub at the address shown. Unticked, the form runs `git init` at the path shown. |
| Visibility | `private` | `←`, `→` or `Space` switches to `public` |
| README | Unticked | `--readme` |
| Clone | Ticked | Clones the new repository to the path shown |
| Register | Ticked | Adds it to the configuration |

Description, Visibility, README, Clone and Register need Remote. Remote needs a `github` provider with `create` in [`remote_actions`](config.md#provider-fields) and is dimmed with the reason otherwise. `--gitignore`, `--license` and `--template` are options of the command only.

Owner and Name take letters, digits, `-`, `_` and `.`, do not start with `-` and do not end in `.git`. A value that is refused comes back in the form as `Rejected: …` before anything is created, and so does a local path that already exists.

On GitHub the creation runs as a [job](#jobs-and-batches), then clones and registers as ticked. A local repository has no origin and no registration; `r p` publishes it later.

## Register and unregister

`R` toggles the registration of the current row and changes only the configuration. An `explicit` or `wildcard` row is unregistered: its declaration goes, and every wildcard that covers it excludes it. An `excluded` or `unregistered` row is registered: its exclusions go, or it gains a declaration with the checkout's own clone URL.

With marks, `R` toggles each marked row by its own registration and shows a [preview](#batches) first. A row without a usable origin has no registration to change and is refused with the reason.

## Clone

Clone only and Clone + register, from Add or the palette, do what [`lager add`](cli.md#commands) does. A clone goes to the repository's configured path:

| At that path | Result |
| --- | --- |
| Nothing | Cloned |
| A checkout of the same repository | No-op |
| Anything else, or not observed yet | Blocked |

A repository that is already cloned somewhere else is cloned again at its configured path, and the preview names both. Clone + register registers once the clone and its hook succeeded. When only the registration fails, the checkout stays and the outcome reads `write failed`.

## Remote

`r` opens `Remote · <row>`. A line that does not apply is dimmed with its reason.

| Letter | Line | Effect |
| --- | --- | --- |
| `o` | Open in browser | Opens the repository's HTTPS page. With several remotes it asks which. |
| `v` | Visibility | Asks, then makes the repository public or private |
| `a` | Archive, or Unarchive | Runs at once |
| `m` | Move: owner / name | Renames the repository on GitHub, and its origin, checkout and declaration. The owner stays. |
| `p` | Publish to GitHub | Creates a GitHub repository for a local one without a remote and pushes it |

`v`, `a` and `m` need one GitHub repository and the matching entry in [`remote_actions`](config.md#provider-fields). `p` needs a local repository without a remote, and `create` in `remote_actions`. All four run as [jobs](#jobs-and-batches). `v`, `m` and `p` change nothing on GitHub until you confirm.

The publish form starts with the folder's owner and name, Private and Register ticked. It shows whether the folder `stays at PATH` or moves (`FROM → PATH`) after the push.

The browser opens through `open` on macOS and `xdg-open` on Linux. A missing opener is named in the status line and is not a failure.

## Delete

`d` opens a popup with each place the repository exists. Tick what goes, then press `Enter`. `Esc` cancels and changes nothing.

| Line | Deletes | Ticked at the start |
| --- | --- | --- |
| Checkout | The directory on disk | On a cloned row |
| Registration | The entry in the configuration | On a registered row without a checkout |
| GitHub | The repository on GitHub, with Checkout and Registration | On a remote candidate |
| Worktree | The worktree; its branch stays | On a worktree row |
| Close session | The running session of the checkout or worktree | Never |

GitHub appears when the provider lists `delete` in [`remote_actions`](config.md#provider-fields). Close session appears while a session is open and goes together with Checkout or Worktree. With marks, the popup covers every marked row and offers Checkout and Registration only.

In the palette, Remove only, Remove + unregister and Delete everywhere… open this popup with Checkout, with Checkout and Registration, or with GitHub ticked.

### Losses

The popup checks the checkout as [`lager remove`](cli.md#what-remove-proves) does and lists what would be lost under `LOSSES`.

| State | Meaning |
| --- | --- |
| Nothing listed, or ignored files only | `Enter` deletes |
| Losses listed | `Enter` opens a question first |
| `BLOCKED` | A guard forbids the delete, and no key waives it |

The question lists the losses again and offers `g` Open lazygit and `y` Delete anyway. `y` works once you have scrolled through the whole list. The selection starts on lazygit, so pressing `Enter` twice never deletes.

After lazygit closes, lager checks everything again. With no losses left, the popup returns to the ticks and `Enter` deletes. Marked rows have no lazygit line, since it opens one checkout.

In a terminal too small to show the ticks and the losses, `Enter` refuses and asks you to enlarge it. Keys typed before the popup or the question is drawn are discarded.

### Deleting on GitHub

With GitHub ticked, the popup asks you to type `owner/name`, and `Enter` is refused until it matches. `Space` and the arrow keys still work on the ticks meanwhile, so you can untick GitHub again. The delete then runs as a [job](#jobs-and-batches) like [`lager remove --remote`](cli.md#remove---remote).

GitHub is dimmed with `checkout is not at its configured destination` when the checkout sits elsewhere, since the GitHub delete removes only the checkout at the configured path.

### Checks before a delete

Right before it deletes, lager compares the target with what the popup showed. Any difference blocks that target, deletes nothing and keeps its registration:

| Reason | What changed |
| --- | --- |
| `stale: registration changed` | The configuration declares the repository differently |
| `stale: origin changed` | The checkout has another origin |
| `stale: checkout is gone or unreadable` | The directory is missing or cannot be read |
| `stale: selected clone path changed` | The path leads somewhere else |
| `stale: checkout was replaced` | Another directory sits at the path |
| `stale: local state changed` | The losses are different |

Two rules apply to Checkout together with Registration:

- A repository is unregistered only when every selected checkout of it is gone from disk. When one is blocked or fails, the outcome reads `registration kept: …`.
- The scan has to be complete, because unregistering affects every checkout of the repository. Until then the popup refuses with `the scan is not complete`.

A checkout found at another repository's configured path is removed from there, and that repository's registration stays. When the configuration cannot be written after a delete, the outcome reads `removed` and `write failed`; the checkout is not restored.

## Worktrees and branches

`w` opens the popup on its Worktrees tab, `b` on Local. `[` and `]` switch tabs. On a worktree row both open the popup of its repository.

| Key | Worktrees | Local | Remote |
| --- | --- | --- | --- |
| `c` | New worktree on a new branch | New branch at the checkout's HEAD | |
| `w` | | New worktree from the branch | New worktree on a local branch that tracks it |
| `Space` | | Check the branch out | Check out the local branch of that name, or create it |
| `d` | Delete the worktree | Delete the branch | Delete the branch on the remote |
| `Enter` | Open its session | Open the session of the branch's worktree | Open the session of the branch's worktree |
| `y` | Copy the path | Copy the name | Copy the name |
| `/` | Filter by path or branch | Filter by name | Filter by name |
| `Ctrl+r` | Fetch every remote | Fetch every remote | Fetch every remote |

While you type in the filter, `Enter` keeps it and `Esc` clears it.

Worktrees shows the primary checkout and every linked worktree Git knows, each with its path, branch and state: `primary`, `locked` or `prunable` with Git's reason, and `clean` or the number of modified and untracked files.

Local and Remote show the newest commit first. Local names where a branch is checked out. Remote names the local branch of the same name and how far the two are apart, such as `feat/x · 2 behind · in core.worktrees/x`.

A row without a checkout answers `Worktrees unavailable: …` or `Branches unavailable: …`.

### New worktree

`c` asks for one name, for the directory and the new branch, with the rules of [`lager worktree add`](cli.md#worktree-add). `w` takes the last segment of the branch as the name.

Both show a plan with the path and the branch, and nothing is created before you choose Create worktree there. The plan of a picked branch also has Change name and Back to branches. With a [`[session]` section](config.md#session), `s` in the plan switches `[x] Open session` off for this worktree.

A branch that is checked out in another worktree is refused with `! BRANCH is checked out in PATH`. `--new-branch`, `--start` and `--path` are options of the command only.

### Check out a branch

`Space` runs `git switch` in the checkout the popup was opened on. It never forces, and it refuses when:

- the checkout has modified or untracked files; ignored files do not count
- another worktree has the branch checked out
- the checkout sits on a detached commit that no branch, tag or remote ref holds
- the branch is already checked out

### Delete a branch

`d` opens the [Delete popup](#delete) for the branch. A local branch that is checked out somewhere is refused.

Commits that nothing else holds are listed under `NOT MERGED`, the newest 200 of them. With such commits, `Enter` opens the question and `y` deletes.

A local branch is deleted with `git branch -D`. A remote branch is deleted with `git push --delete` and `--force-with-lease`, so the delete fails when the branch moved since the last fetch. A branch that changed since the popup opened stays, with `changed since the popup opened · nothing deleted`.

### Delete a worktree

`d` runs the guards of [`lager worktree remove`](cli.md#worktree-remove). A blocker is shown with its hint and ends there. Otherwise the [Delete popup](#delete) opens, and the removal runs as a [job](#jobs-and-batches). The branch stays.

A worktree that changed after the popup inspected it stays, with `the worktree changed after it was inspected; nothing removed`. When Git fails, `remaining:` names what is left: the directory, the worktree metadata or nothing.

The primary checkout cannot be removed here; delete it from the table.

### Fetch

`Ctrl+r` fetches each remote while the list stays usable, and then reads the branches again. The status line names the remotes fetched and, with its reason, each that failed. Git cannot ask for credentials during this fetch. It goes on when you close the popup, and a second fetch is refused until it ends. Remote shows `last fetch HH:MM` or `never fetched` in its title.

## lazygit

`g` hands the terminal to `lazygit` in the checkout of the current row. When it exits, lager reads that row's branch and changes again. Without `lazygit` on `PATH` the status line reads `lazygit not found on PATH`.

## Yank

`y`, in the table or in Inspect, opens the row's values. The letter copies the value and closes the popup.

| Letter | Value |
| --- | --- |
| `p` | Path |
| `r` | Remote: the first one; select the others with `j` and `k` |
| `i` | Identity |
| `b` | Branch |

The clipboard is reached through `pbcopy` on macOS, `clip` on Windows, and `wl-copy`, `xclip` or `xsel` on Linux, within 2 seconds in total. A missing utility is named in the status line and is not a failure.

## Sessions

With a [`[session]` section](config.md#session) the TUI works with the Rex sessions of checkouts and worktrees. A `●` before a name marks a row whose own checkout has a live session: on a repository row the primary checkout, on a worktree row the worktree.

Lager asks Rex in the background at the start, on every refresh and after each session action. The dots and the `Enter session` hint appear once Rex has answered. Without the section, the TUI shows nothing about sessions and never calls Rex.

### Open a session

`Enter` opens the session of the selected row and creates it when there is none. The TUI then closes with the exit status of a normal quit and prints one line:

| Outcome | Line |
| --- | --- |
| A new session | `Opened session LABEL` |
| The session existed | `Switched to session LABEL` |

It stays open in these cases:

| Case | Status line | Problem |
| --- | --- | --- |
| No `[session]` section | `Open session unavailable: no [session] section in the configuration` | No |
| The row has no checkout, or Git cannot name its repository | `Open session unavailable: REASON`, such as `no checkout at the destination` | No |
| Another session is opening | `Open session unavailable: a session is opening` | No |
| Rex is missing or stopped | `Open session unavailable: REASON` | No |
| A call fails on a running Rex, or the session record cannot be read or written | `! Open session failed: REASON` | Yes |

Quitting while a session opens restores the terminal and waits for Rex, so lager can record the session. An open makes up to four Rex calls, each cut off after 10 seconds, and neither keys nor `Ctrl-C` end the wait.

### Session popup

`s` opens `Session · <row>` with `open` or `closed` on the right.

| Key | Line | Effect |
| --- | --- | --- |
| `c` | Create session | Creates it without showing it, as `lager session create` does |
| `Enter` | Show session | Opens it, as `Enter` in the table does |
| `m` | Rename | Renames it in Rex and in lager's record |
| `y` | Yank label | Copies its label |
| `d` | Close session | Closes it, as `lager session close` does |

A line that does not apply is dimmed with its reason: `already open` on Create, `no session open` on the others, `a session is opening` while one opens, or Rex's reason while Rex is missing or stopped. An action that Rex refuses reads `<Line> unavailable: REASON`. One that fails on a running Rex reads `! <Line> failed: REASON` and is a problem.

When Rex is missing or stopped, the status line reads `Sessions unavailable: REASON` until the next refresh. That does not change the exit status. A list that fails on a running Rex is a problem, and so is a session record that cannot be read.

### Sessions in the Worktrees popup

A `●` before the path marks a worktree with a live session, and `Enter` opens it. On Local and Remote, `Enter` opens the session of the worktree the branch is checked out in. A branch without one answers `Open session unavailable: BRANCH has no worktree · w creates one`.

After a new worktree, with `[x] Open session` in its plan, lager opens the session, closes the TUI and prints two lines:

```text
Created worktree ~/repos/org/core.worktrees/fix on new branch fix
Opened session core · Fix
```

When that open cannot run, the worktree stays created and the TUI stays open:

| Case | Status line | Problem |
| --- | --- | --- |
| Another session is opening | `Created worktree PATH on new branch BRANCH · Open session unavailable: a session is opening` | No |
| Rex is missing or stopped | `Created worktree PATH on new branch BRANCH · Open session unavailable: REASON` | No |
| A call fails on a running Rex, or the session record cannot be read or written | `! Created worktree PATH on new branch BRANCH · Open session failed: REASON` | Yes |

For a branch that existed, the line reads `on branch BRANCH`.

### Closing a session with a delete

With Close session ticked in the [Delete popup](#delete), lager closes the session once the checkout or worktree is gone. A delete that is blocked, stale or failed closes nothing.

| Case | Status line | Problem |
| --- | --- | --- |
| Closed with a worktree | `Removed worktree PATH · branch BRANCH kept · Closed session LABEL` | No |
| Closed with a checkout | `Batch done · 1 succeeded · Closed session LABEL` | No |
| Rex is missing or stopped | The outcome, then `· Close session unavailable: REASON` | No |
| A call fails on a running Rex, or the session record cannot be read or written | `!`, the outcome, then `· Close session failed: REASON` | Yes |

Closing the session the TUI runs in ends the TUI too.

## Remote discovery

Remote discovery adds the repositories your providers list. It only reads: it registers, clones and runs nothing. `--remote` starts with it on, and `t r` switches it.

The table then shows the rows of `lager status --remote`, and the other repositories of each provider as candidates: `unregistered`, or `excluded` where a wildcard excludes them, with `remote only` as their checkout. `a` on a candidate adds it.

Until remote discovery is on, the only provider request is a lookup through `gh` of each registered GitHub repository without a checkout.

| Key or line | Effect |
| --- | --- |
| `t r` on | Fetches every provider |
| `t r` off | Stops running requests, hides the added rows and removes their marks |
| `Ctrl+r` | Fetches every provider again; known rows stay until the answers arrive |
| Retry failed providers | Fetches only the failed ones |
| `t a`, Include archived | Includes or leaves out archived repositories and fetches again |

Providers load in the background, and the source line names the state of each:

| State | Meaning |
| --- | --- |
| `loading… N s` | The first answer is outstanding |
| `ready, N candidates` | The answer is in |
| `refreshing, N cached, fetched WHEN` | An earlier answer is shown while a new one loads |
| `N cached (stale), config changed` | The provider's settings or wildcards changed since the answer |
| `failed` | The request failed. The rest of its answer stays, and so do the rows of other providers. |

A request without an answer after 30 seconds fails. A failed provider is a problem, so the TUI exits `1`.

## Jobs and batches

Batches, GitHub actions, and the delete of a branch or a worktree run in the Job popup. While one runs, the header reads `JOB` and the popup takes every key. At the end the header reads `RESULTS`, and `Enter` or `Esc` closes the popup. Keys typed before the outcome is on screen never close it.

### Jobs

A job lists its steps, each `✓` done, `▸` running, `·` waiting or `✗` failed with its reason.

| Job | Steps |
| --- | --- |
| Archive, Visibility, Create | One step on GitHub |
| Rename | GitHub, then origin and checkout, then the declaration |
| Delete on GitHub | GitHub, then the checkout, then the registration |
| Publish | Create and push, then move the folder, then register |
| Delete a branch | One step |
| Delete a worktree | The removal, then the session when ticked |

A job that has started always finishes ([ADR 3](../adr/0003-a-confirmed-github-action-finishes.md)), and `Esc` only answers what it waits for. `Ctrl-C` leaves the screen at once: lager finishes the job, prints its outcome on stderr and exits `130`.

A GitHub action that fails before GitHub has changed comes back to its form with `Rejected: …` and what you typed. When a later step fails, the popup names the command that finishes the local side, such as ``Finish with `lager remove github.com/org/tool --unregister` ``, and the failure is a problem.

### Batches

Registering, cloning and removing run as a batch over their targets, one after another. With marks, a preview lists every target first, as eligible or blocked with its reason, and starts on Cancel. Rows that search or filter hides carry `(hidden)`.

The batch shows each target's outcome, `succeeded`, `no-op`, `failed`, `blocked`, `cancelled` or `unattempted`, with one cell for the disk and one for the registration. In the progress bar `█` is done, `▒` failed or blocked, and `░` not attempted.

Every target is checked again right before it runs. One that changed since the preview is blocked as `stale: …`, and the others go on. Blocked and failed targets are problems.

`Esc` stops the batch before its next target. What is done stays done, and the rest reads `UNATTEMPTED`. `Ctrl-C` exits `130` at once with `lager: batch interrupted; completed changes remain`.

### Git and hooks on the terminal

A clone, its hook and a new worktree get the terminal, so Git can ask for a passphrase and you see its output. Lager prints the target above it, such as `lager: clone 2 of 3 · identity → destination`.

When everything succeeds, the TUI returns at once. Otherwise the output stays with one `lager: failed · name · reason` line per failure until you press `Enter`. `Ctrl-C` interrupts Git or the hook and the batch, and exits `130`; completed targets stay.

## Scan, cache and refresh

The scan walks the folders below the root and stops at each Git repository it finds. It leaves out symlinked directories, submodules, linked worktrees and bare repositories.

The TUI starts with the checkouts and provider answers of its last run while the new scan is running. The scan wins: a checkout it does not find leaves the table. This cache, [`inventory.json`](config.md#files-lager-keeps), belongs to `lager tui` alone, and a changed configuration starts the next run without it.

### Refresh

`Ctrl+r` reloads the configuration, scans again and, with remote discovery on, fetches every provider. Known values stay, marked stale, until they are read again.

A configuration you save while the TUI runs is loaded as soon as no popup or text field is open (`Config changed on disk · reloaded`). When it does not load, the previous one stays in force and the status line gives the reason. An invalid key map keeps the previous keys and is a problem.

## Quit

`q` stops background work, restores the terminal and exits `0`, or `1` when a problem occurred during the run. [Exit codes](exit-codes.md) has the rules for problems, signals and interrupted batches.

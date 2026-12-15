# Open checkouts as terminal sessions

Lager opens a checkout or a worktree as a session in [Rex](https://www.superlogical.com/) with your tabs and panes, each pane starting in the checkout. When the session exists, lager takes you back to it. The [CLI reference](../reference/cli.md#sessions) lists every outcome.

## Set up the section

Add a `[session]` section to the configuration with one layout called `default`:

```toml
[session]
host = "rex"

[session.layouts.default]
focus = "Agents"

[session.layouts.default.tabs.Agents]
order = 1
root = { pane = "Agent I" }
splits = [{ source = "Agent I", pane = "Agent II", direction = "right" }]

[session.layouts.default.tabs.Shells]
order = 2
root = { pane = "Shell I" }
splits = [{ source = "Shell I", pane = "Shell II", direction = "right" }]
```

Each tab starts as its `root` pane, and each split divides a pane in two. `focus` names the tab a new session shows first. The [configuration reference](../reference/config.md#session) has every field and rule.

Check the section with any command, such as `lager status`. An invalid section stops every lager command with a message that names the setting at fault, so fix it before anything else.

## Open a session

```sh
lager session open org/project
lager session open .
lager session open org/project hotfix
```

The first form opens the repository's primary checkout. The second opens the checkout or worktree of the working directory. The third opens the linked worktree whose directory is named `hotfix`.

Run `lager session open` alone to pick the checkout in `fzf`. It lists every checkout under the root and the worktrees of each repository, and a trailing `●` marks those with a session. Outside a terminal it fails at once, so scripts and agents name the checkout.

The first `open` creates the session and switches Rex to it: `Opened session project`. The next `open` of the same checkout switches to the same session.

## Open a session from the inventory

Run `lager tui`, select a repository and press Enter. The inventory closes once Rex shows the session and prints `Opened session project`. When the session exists, it prints `Switched to session project`. Open session in the palette (`Ctrl+p`) does the same.

A `●` between the mark and the name shows a repository whose primary checkout has a session. Worktree sessions show in the Worktrees popup and in `lager worktree list`.

When Rex is missing or not running, the inventory says `Sessions unavailable: …` once, and Enter repeats the reason. Everything else in the inventory keeps working. The [CLI reference](../reference/cli.md#sessions-in-the-inventory) lists every outcome.

## Manage a session from the inventory

Select a repository or a worktree row and press `s`. The Session popup acts on that checkout's session and says whether it is open:

- `c` creates the session without leaving the inventory: `Created session project`.
- Enter shows the open session, as Enter on the table does.
- `m` renames it. Type the new label and press Enter; Rex and lager's record both take it: `Renamed session project to Project main`.
- `y` copies its label.
- `d` closes it: `Closed session project`.

A line that does not fit stays in the popup with its reason, such as `already open` on `c` or `no session open` on the others. Without a `[session]` section, `s` says so and opens nothing. The palette lists the same lines as Create session, Show session, Rename session, Yank session label and Close session.

## Create a session for an agent

`create` makes the session and leaves Rex showing what it shows:

```sh
lager session create org/project hotfix --json
```

The answer names the session and maps every pane name to Rex's pane id, so an agent can start work in the pane it wants. Without `--json` it prints `Created session project · Hotfix`, or `Session project · Hotfix already exists`. See [session JSON](../reference/session-json.md) for the document.

For a session that already existed, the pane ids come from the record lager wrote when it created the session. A pane closed in Rex since then keeps its old id there, so treat the ids of an existing session as possibly stale.

## Start and finish a worktree with its session

The worktree commands open and close the session in the same step:

```sh
lager worktree add org/project hotfix --open-session
lager worktree remove ~/repos/org/project.worktrees/hotfix --close-session
```

`--create-session` on `add` creates the session without switching Rex to it. The [worktrees how-to](worktrees.md#start-a-topic-in-its-own-session) has the details.

In the inventory, press `w` on a repository. The Worktrees popup marks each worktree that has a session with `●`, and Enter opens the selected one. Its plan and its Delete popup carry a session line:

- Create worktree with `[x] Open session` creates the worktree, opens its session, closes the inventory and prints both lines. The second reads `Switched to session LABEL` when a session for that path was still running. Press `s` in the plan to clear the tick for that worktree.
- `d` with `[x] Close session` ticked closes the session once Git has removed the worktree. The inventory stays open.

A blocked removal leaves the session running and shows it as open. The [CLI reference](../reference/cli.md#sessions-in-the-worktrees-popup) lists every outcome.

## Close a session

```sh
lager session close org/project hotfix
```

This prints `Closed session project · Hotfix`, or `No session for PATH` when the checkout has none. Closing a session ends every program in its panes.

`lager session close` alone lets you pick from the checkouts that have a session.

You can close the session you are working in. The pane closes with the session, so the `Closed session` line never shows, but the session is closed and lager forgets it.

## See which sessions exist

```sh
lager session list
lager session list --json
```

The listing shows the label, path and session id of every checkout with a live session.

## Know the limits

- Lager knows only the sessions it created. A session you made by hand in Rex, or one another tool made, is not found. `open` creates a session of its own beside it.
- The record of sessions lives on this machine, in `sessions.json` in lager's cache directory, `LAGER_CACHE_DIR` or `~/.cache/lager`. Deleting that file makes lager forget its sessions while they keep running in Rex. The next `open` creates a new session. Close the old ones in Rex.
- A session closed in Rex is gone for lager too. The next `open` or `create` makes a new one.
- Remove a worktree with `lager worktree remove PATH --close-session`, or a repository's checkout with `lager remove REPOSITORY --close-session`, to close its session in the same step. In the inventory, tick `Close session` in the Delete popup. A session left behind by a plain removal, or by `git worktree remove`, stays in `lager session list`. Close it with `lager session close PATH`, giving the path the checkout or worktree had. `REPOSITORY NAME` finds only worktrees that Git lists, so it cannot name this one. A worktree directory deleted without Git is still listed by Git, and `lager session close REPOSITORY NAME` closes its session.

## What `open` needs from Rex

- A running Rex server. Lager never starts it. With no server, every session command prints `error: session host unavailable: …` and exits `1`.
- The `rex` command. Lager looks for it on `PATH`, then at `/opt/homebrew/bin/rex`, `/usr/local/bin/rex`, in `REX_BIN_DIR`, and in the Rex Server app under `~/Library/Application Support/com.superlogical.rex`. A shell with a short `PATH` still finds the bundled one.
- A connected Rex app. `open` asks the app to select the session. With apps on several machines connected, it asks the one that owns the pane lager runs in, which is the app you work in. Outside Rex, or in a pane no connected app owns, it asks the app that connected last. Without one it prints `error: session host failed: no Rex app connected`.
- Remote Control turned on in that app. Rex can refuse the select while this setting is off, and it is off by default. When `open` does not switch Rex to the session, check this setting first.

`create`, `close` and `list` need only the server.

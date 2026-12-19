# Remove a repository safely

`remove` permanently deletes a local repository only after it validates a standalone, non-bare Git checkout inside the configured root and matches its normalized `origin` to the requested repository.

```sh
lager remove github.com/my-org/project --keep-registered --yes
lager remove github.com/my-org/project --unregister --yes
```

`--unregister` removes the declaration after successful disk removal. `--keep-registered` leaves it. A missing destination skips the disk confirmation and still honors `--unregister`.

## Understand the guards

Lager rejects symlinks, paths outside the root, the root itself, bare repositories, linked worktrees, plain directories, unreadable paths, and mismatched origins.

Lager also rejects a primary checkout whose Git common directory contains dependent worktree metadata. Every entry in `worktrees` blocks removal, including live, external, locked, stale (missing checkout), or malformed entries. A symlink, unexpected file type, or failure to read that metadata also blocks removal. An absent or empty `worktrees` directory is allowed, subject to the other guards.

These checks run during initial inspection and again before deletion. Lager does not prune, repair, or remove dependent worktrees for you. Resolve their state with Git before retrying; `--unregister` leaves the declaration unchanged when removal is blocked. Other eligible repositories in the same batch can still be removed.

Lager removes a checkout without `--force` only when it can show that nothing is lost; every part it cannot show is a named warning, such as changed, untracked or ignored files, stashes, commits not on any remote, state in an initialized submodule, or a stopped operation in the Git directory. [What `remove` proves](../reference/cli.md#what-remove-proves) lists every warning. Ignored files alone need no `--force`: Lager names them and deletes them. Beside any other warning they are listed with it, and `--force` accepts the whole list. It never bypasses the root boundary, symlink rejection, repository-shape checks, dependent worktree checks, or origin matching.

A removal confirmation defaults to no. After a successful removal, the unregister prompt defaults to yes. Outside a terminal, pass `--yes` and exactly one of `--unregister` or `--keep-registered`.

## Remove from the picker

With no repository argument, Lager lists every checkout under the root that has an `origin`, without descending into checkouts. The guards run only on the checkout you select, so a blocked checkout still appears in the list and fails with its reason. Lager passes the selected canonical path through deletion and revalidates that exact path and its origin immediately before deleting it.

If the selected checkout vanishes, removal fails and leaves registration
unchanged. Lager does not fall back to another clone of the same origin, including
the configured destination. Picker labels and confirmations show visible escapes
for control characters and literal backslashes; the actual selected path is
unchanged.

Declining a warning or confirmation leaves the checkout and declaration unchanged. Failed or partial disk removal also leaves configuration unchanged: configuration cleanup happens only after disk removal succeeds.

## Remove in the TUI

1. In `lager tui`, select the repository and press `d`. To remove several, mark them with `Space` first.
2. Tick what goes: the checkout, its registration, or the repository on GitHub. A cloned repository starts with Checkout ticked and keeps its registration.
3. Read what would be lost, and press `Enter`.

When uncommitted or unpushed work would be lost, lager asks again. `g` opens lazygit, so you can commit, push or stash first, and lager checks again when you come back. `y` deletes anyway, once you have scrolled through the whole list. A repository that is blocked stays blocked.

With several repositories, `Esc` stops before the next one. What is already deleted stays deleted.

The [TUI reference](../reference/tui.md#delete) has every state of the popup and the checks before a delete.

## Remove the GitHub repository too

`--remote` deletes the repository on GitHub together with the checkout and the registration:

```sh
lager remove github.com/my-org/project --remote
```

It needs `delete` in `remote_actions` and an extra `gh` permission; [Manage repositories on GitHub](github-repositories.md#delete-a-repository) has the setup. Lager checks the checkout first and does not touch GitHub when local work would be lost.

## Close the checkout's session too

With a [`[session]` section](sessions.md#set-up-the-section), `--close-session` closes the checkout's Rex session once the checkout is removed:

```sh
lager remove github.com/my-org/project --keep-registered --yes --close-session
```

A removal that is skipped, blocked or fails leaves the session running. In the TUI, tick Close session in the Delete popup.

The [CLI reference](../reference/cli.md#remove) has the exit status and the rules for scripts.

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

## Remove from the inventory

In `lager tui`, `d` opens the Delete popup. It lists every place the repository exists, and you tick with Space what goes: the Checkout, the Registration, the repository on GitHub, or a worktree. The row decides the first tick, so a cloned row starts with Checkout ticked and its registration kept. With marks the popup acts on every marked row and offers Checkout and Registration. Checkout runs the guards above on each exact found path.

The popup lists the losses and blockers before anything is deleted: named local-state losses, and blocked targets with the guard that forbids them; with marks it lists every target, clean ones included. Esc changes nothing.

Enter deletes at once when nothing is lost, or when the only loss is ignored files, which the popup lists and needs no yes for. With any other loss it opens a question that lists them again: `g` opens lazygit in the checkout, so you can commit, push or stash first, `y` deletes and Esc goes back with your ticks and the typed name. When lazygit exits, lager reads everything again: with nothing left to lose you return to the ticks and Enter deletes, otherwise the question shows the new list. `y` covers the listed losses at the listed paths and nothing else, and works only once every loss has been on screen. It never unblocks a guard.

Ticking GitHub ticks Checkout and Registration too. The popup then asks you to type the repository's name and lists the GitHub repository first, with its issues, pull requests and releases, then the checkout with its local losses. The question covers those losses; if the checkout differs when you answer, GitHub is not touched. A checkout found away from its configured destination keeps GitHub disabled, since the GitHub delete removes only the checkout at the destination.

Keys typed before the popup is on screen are discarded, so it cannot be answered unseen.

Each target is checked again immediately before deletion. A changed origin, a path that moved or vanished, another checkout put at the same path, a changed registration, or a loss that was not on the list blocks that target as stale and leaves it and its registration alone; the other targets go on. Remove + unregister needs a complete scan and unregisters an identity only after every selected checkout of it is gone, and a declared repository whose destination is missing is unregistered only if that destination is still absent.

A running batch stops before its next target when you press Esc in its progress popup. Completed deletions are not rolled back.

## Close the checkout's session too

With a `[session]` section, `--close-session` closes the checkout's Rex session once the checkout is removed, also with `--remote`:

```sh
lager remove github.com/my-org/project --keep-registered --yes --close-session
```

A skipped, blocked or failed removal leaves the session running. In the inventory, the Delete popup of a single row whose checkout has a live session adds `[ ] Close session` with the session's label. Tick it to close the session once the checkout is gone; it goes with Checkout, so Enter refuses it while Checkout is not ticked.

See the [CLI reference](../reference/cli.md) for exit status and non-interactive rules.

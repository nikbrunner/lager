# Work in several branches at once

A worktree is a second working directory of the same repository, checked out at another branch. Lager creates, lists and removes them through native Git, one repository at a time. Worktrees are not declarations: the configuration does not name them and `ensure` does not recreate them.

The commands need Git 2.36 or later. The [CLI reference](../reference/cli.md#worktrees) lists every option and blocker.

## Start a branch in a new worktree

```sh
lager worktree add org/project hotfix
```

This creates the branch `hotfix` at the primary checkout's HEAD and checks it out in `~/repos/org/project.worktrees/hotfix`, beside the primary checkout. The repository can be a reference, as here, or a checkout path such as `.` from inside it.

Check out a branch that already exists, or name the new branch apart from the directory:

```sh
lager worktree add . review --branch feature/login
lager worktree add . spike --new-branch dev/spike --start v2.3.0
```

`--start` takes a local commit, tag or branch. When the branch or tag lives on the remote only, add `--fetch`, which runs before `--start` is resolved.

With `--branch`, the name is optional. Lager takes the last segment of the branch name, and a remote branch becomes a new local branch that tracks it:

```sh
lager worktree add . --branch origin/feat/session-tabs
```

This creates `~/repos/org/project.worktrees/session-tabs` on a new branch `feat/session-tabs`. For an existing local branch the output says how far it is from its remote branch, such as `2 behind origin/feat/session-tabs`; Lager never moves the branch. A branch that is checked out in another worktree is refused with the path of that worktree.

A branch pushed since the last fetch is unknown to the repository. Add `--fetch` to fetch every remote first:

```sh
lager worktree add . --branch origin/feat/session-tabs --fetch
```

A remote that fails to fetch prints a warning, and the command goes on as long as the branch is found.

## Start a topic in its own session

With a [`[session]` section](sessions.md#set-up-the-section) in the configuration, one command creates the worktree and opens it as a session in Rex:

```sh
lager worktree add org/project hotfix --open-session
```

After Git's output and the `Created worktree` line, lager prints `Opened session project · Hotfix` and Rex shows the new session, every pane in the worktree. `--create-session` makes the same session and leaves Rex where it is. When the session cannot be opened, the worktree stays and the command names what went wrong.

## Put worktrees somewhere else

For one worktree, pass the destination:

```sh
lager worktree add . spike --path ../spike
```

For every worktree, set `worktree_path` in the configuration:

```toml
root = "~/repos"
worktree_path = "~/worktrees/{relative}.worktrees/{name}"
```

`lager worktree add org/project hotfix` then creates `~/worktrees/org/project.worktrees/hotfix`. A primary checkout outside `root` needs `--path` while the template uses `{relative}`. [Worktree path](../reference/config.md#worktree-path) lists the other placeholders, such as `{parent}/{repo}-{name}` for a sibling folder.

## See what exists

```sh
lager worktree list org/project
lager worktree list --json
```

Without an argument the command lists the repository of the working directory. It shows the primary checkout and every linked worktree Git knows, also those created by other tools or placed elsewhere, with branch and `locked` or `prunable` state. With a `[session]` section, a last column names each worktree's session.

## See which branches you can check out

```sh
lager worktree branches
lager worktree branches org/project --remote
```

The command lists the local branches with the newest commit first, and where each is checked out. With `--remote` it lists the remote-tracking branches with the local branch of the same name and its distance. It reads what Git already has: `worktree add --fetch` brings remote branches up to date first. Add `--json` for a document that scripts and agents read; see [worktree JSON](../reference/worktree-json.md#worktree-branches---json).

## Remove a worktree

```sh
lager worktree remove ~/repos/org/project.worktrees/hotfix
```

Lager shows the path, the branch it keeps and the local files that would be lost, then asks; the answer defaults to no. The branch always stays, so a removed worktree can be added again with `--branch`. With modified or untracked files, or named Git state, the command refuses unless you add `--force`, which accepts exactly those losses. Ignored files alone are named in the summary and need no `--force`. A locked worktree, a detached HEAD that no branch or tag holds, or a populated submodule blocks the removal even with `--force`; the error names the Git command that resolves it.

In scripts, pass `--yes`, and `--force` as well when modified or untracked files are expected to be lost.

To end the worktree's session with it, add `--close-session`:

```sh
lager worktree remove ~/repos/org/project.worktrees/hotfix --close-session
```

Lager closes the session only once Git has removed the worktree, and prints `Closed session project · Hotfix`. When the removal is refused or you decline it, the session keeps running.

## From the inventory

In `lager tui`, select a repository and press `w` for its worktrees and branches, or `b` to start on its local branches. On a worktree row both keys open the popup of its repository. The popup has three tabs, which `[` and `]` switch:

- Worktrees lists the same working trees as `worktree list`. `c` asks for a name and creates a new branch of that name; a name whose branch exists is refused. `d` inspects the selected worktree and shows blockers, or opens the Delete popup, which asks about its losses before it removes anything: `y` deletes, `g` opens lazygit in the worktree first. The removal runs in the Job popup over the inventory, with its outcome on screen until you close it.
- Local and Remote list the branches with the newest commit first. `w` creates a worktree from the selected branch, unless another worktree has it checked out.
- Space checks the selected branch out in the checkout you opened the popup from; on Remote it creates a local branch that tracks the remote one. It refuses while the checkout has modified or untracked files, so commit or stash first, and while another worktree has the branch checked out. On a detached HEAD whose commit no branch, tag or remote ref holds, it refuses with `create a branch first`, so the commit stays reachable.
- `c` on Local asks for a name and creates a branch at the checked-out commit; the checkout stays on its branch.
- `d` on a branch asks first. A local branch with commits no other branch and no remote holds lists them, and Enter asks once more: `y` deletes it anyway. On Remote, `d` deletes the branch at the remote with `git push --delete`, after the same question when the remote branch holds commits nothing else holds; when someone pushed to it since your last fetch, nothing is deleted. A branch checked out in a worktree is refused.
- On every tab `/` filters the list, `y` copies the selected path or branch, and Ctrl+r fetches every remote.

Creating a worktree shows the planned path and branch before anything is created.

With a [`[session]` section](sessions.md#set-up-the-section), a `●` marks each worktree that has a session, and Enter opens the selected one; on Local and Remote, Enter opens the session of the worktree the branch is checked out in. The plan opens the new worktree's session after Git created it, shown as a ticked line that `s` clears. The Delete popup offers Close session as a tick for a worktree with a session.

The primary checkout is removed from the table with `d`, not from the popup. `--new-branch`, `--start` and `--path` are available on the command only.

Press `t` then `w` to show each linked worktree as a row below its repository, and again to hide them. Select one and press Enter to open its session, `i` to inspect it, `d` to remove it, with its session when you tick Close session, or `w` and `b` for the popup of its repository. `lager status --worktrees` lists them the same way.

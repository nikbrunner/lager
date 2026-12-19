# Manage repositories on GitHub

Lager can create, publish, rename, archive and delete repositories on GitHub, and change their visibility. It does this through `gh`, and keeps your checkout and your config in step with what changed there.

## Allow the actions

Every action is off until you list it in the config, so a typo cannot change anything on GitHub. Add the ones you want to your GitHub provider:

```toml
[providers."github.com"]
preset = "github"
remote_actions = ["create", "rename", "archive", "visibility", "delete"]
```

Log in with `gh auth login` if you have not yet. Deleting also needs an extra permission:

```sh
gh auth refresh --hostname github.com --scopes delete_repo
```

An action that is missing from the list is refused, and the message names the setting to change.

## Create a repository

```sh
lager create my-org/new-tool --register
```

This creates a private repository, clones it to `~/repos/my-org/new-tool` and registers it. Add `--public`, `--description TEXT`, `--readme`, `--license mit` or `--template OWNER/REPO` as you need.

To start on this machine only, use `--local`. It runs `git init` in the right folder and needs neither `gh` nor `remote_actions`:

```sh
lager create my-org/scratch --local
```

## Publish a repository you already have

`--from` takes a local repository with at least one commit and no remote. The folder has to be outside your root:

```sh
lager create my-org/old-tool --from ~/code/old-tool --register
```

Lager creates the GitHub repository, pushes, and moves the folder to `~/repos/my-org/old-tool`.

For a repository inside your root, such as one made with `--local`, use the TUI: select it, press `r`, then `p`.

## Rename a repository

```sh
lager rename my-org/new-tool better-tool
```

The GitHub repository, your checkout's folder, its `origin` and the entry in your config all get the new name. Lager shows the changes and asks first. The owner stays the same.

A checkout with linked worktrees cannot move. Remove them with `lager worktree remove`, then rename.

## Archive a repository

```sh
lager archive my-org/better-tool
lager archive my-org/better-tool --undo
```

Both run without a question, since each undoes the other.

## Change the visibility

```sh
lager visibility my-org/better-tool public
lager visibility my-org/better-tool private
```

Lager asks first, because neither change can be taken back completely. Public shows the code and its whole history to everyone. Private erases the stars and watchers for good and detaches the forks.

## Delete a repository

```sh
lager remove my-org/better-tool --remote
```

This deletes the repository on GitHub, your checkout and the entry in your config. You confirm by typing `my-org/better-tool`.

Lager checks your checkout first. When uncommitted or unpushed work would be lost, it stops before it touches GitHub. `--force` accepts that loss.

Without `--remote`, `remove` deletes only the checkout; see [Remove a repository safely](remove-safely.md).

## Do the same in the TUI

| Action | Keys in `lager tui` |
| --- | --- |
| Create | `c` |
| Publish a local repository | `r`, then `p` |
| Rename | `r`, then `m` |
| Archive or unarchive | `r`, then `a` |
| Change the visibility | `r`, then `v` |
| Delete | `d`, then tick GitHub |

## In scripts

Outside a terminal, lager asks nothing. `rename`, `visibility` and `remove --remote` need `--yes`, and `create` needs `--register` or `--no-register`.

The [CLI reference](../reference/cli.md#rename-archive-and-visibility) has every option, and [exit codes](../reference/exit-codes.md) lists what each failure returns.

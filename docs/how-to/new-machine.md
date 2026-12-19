# Set up a new machine

Your config is the list of your repositories, so a new machine needs that one file and access to your Git hosts. Lager clones the rest.

## Before you start

- Install [lager](../../README.md#install) and Git.
- Set up the SSH key your Git hosts know. Lager clones `org/project` and `github.com/org/project` over SSH.
- Run `gh auth login` when your config has a `github` provider.
- Export the variables your config names when it has a Bitbucket provider, such as `BITBUCKET_TOKEN`. The config holds only their names.

## Bring the config

Copy `~/.config/lager/config.toml` from the old machine to the same path on the new one. Skip `lager init`, which creates a new config.

The file holds no machine-specific paths: `root` is relative to your home directory. You can keep it in a dotfiles repository and link it into place, since lager follows the symlink when it reads and writes.

## Clone everything

See what lager is going to clone:

```sh
lager status
```

```text
repository  owner   local    branch  status  registration
project     my-org  missing  —       —       explicit
website     my-org  missing  —       —       explicit
lager: ~/repos: root does not exist yet
```

Then clone it:

```sh
lager ensure
```

`ensure` creates the root folder, clones each repository that is missing and runs its after-clone command. Members of a [wildcard](wildcards.md) such as `github.com/my-org/*` are cloned too.

When one repository fails, the others go on. Fix the cause and run `ensure` again: it clones only what is still missing.

A repository that GitHub does not have any more, or that `gh` cannot see, is skipped with a warning. The warning names the `lager unregister` command that takes it off your list. Before you use it, check that `gh` is logged in to the right account.

## What does not come along

- Repositories that are in the old folder but not on your list. `lager status` on the old machine shows them as `unregistered`. Press `R` on them in `lager tui`, or run `lager register`, before you copy the config.
- Work that is not pushed. The old machine's `lager status` shows uncommitted changes; check for unpushed commits as well.
- Worktrees and terminal sessions, which belong to one machine.

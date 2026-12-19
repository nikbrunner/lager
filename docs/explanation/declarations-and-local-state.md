# The list and the folder

Lager keeps two things apart: the repositories you want, and the repositories that are on this machine. The first is the list in your config. The second is the folder on your disk. Most of lager's behavior follows from that separation.

## Two questions about every repository

Is it on the list? Is it on disk? The answers are independent, so there are four cases, and three of them show up in `lager status`:

| | On disk | Not on disk |
| --- | --- | --- |
| On the list | The normal case | `missing`; `lager ensure` clones it |
| Not on the list | `unregistered`; lager shows it and leaves it alone | Nothing to show |

Each command changes one side, unless you ask for both:

| Command | List | Folder |
| --- | --- | --- |
| `register`, `unregister` | Changes | Stays |
| `add`, `remove` | Stays, or changes with `--register` and `--unregister` | Changes |
| `ensure` | Stays | Gains what is missing |
| `status` | Stays | Stays |

The reference pages call an entry on the list a declaration, and a repository's copy on disk a checkout.

## Why they are separate

The list can travel. It holds no absolute paths and nothing about branches or changes, so the same file works on every machine. A new machine with an empty folder runs `lager ensure`. A machine that already has some of the repositories runs the same command and gets the rest.

The folder can be messy. You clone something to try it, and lager shows it without making you decide whether it belongs on the list. `ensure` only adds. It never deletes a checkout that is not on the list, and it never pulls or resets one that is.

## When names match

The same repository can be written in several ways: `org/project`, `github.com/org/project` or `git@github.com:org/project.git`. Lager compares the host and the path, so it recognizes them as one. It keeps the text you wrote and clones from it.

That identity also decides the place on disk. `github.com/org/project` belongs at `org/project` below your root. When another repository sits there, lager reports a conflict and touches neither.

## One entry for many repositories

A wildcard such as `github.com/my-org/*` puts every repository of an organization on the list. What it stands for changes as the organization does, so lager asks GitHub or Bitbucket when a command needs the members. Single members can be left out with `exclude`, and an entry of its own takes precedence over the wildcard. [Use repository wildcards](../how-to/wildcards.md) shows how.

## What stays outside the list

Worktrees and terminal sessions belong to one machine and to the work you are doing on it. The list does not name them, and `ensure` does not recreate them. Removing a worktree keeps its branch.

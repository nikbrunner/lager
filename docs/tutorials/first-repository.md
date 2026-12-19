# Manage your first repositories

In this tutorial you create a config, clone a repository with a command, clone a second one in the TUI, and let lager bring back a third. At the end you know the two things lager works with: the list in your config and the folder on your disk.

## Before you start

You need `lager`, Git, and an SSH key that GitHub knows. Log in with `gh auth login` if you want to browse your GitHub repositories later; without it, `init` prints a warning and goes on.

Pick three of your own repositories and use their names in place of `my-org/project`, `my-org/website` and `my-org/tools`.

## Create the config

```sh
lager init --root ~/repos --create-root --github
```

This creates the folder `~/repos` and the config file `~/.config/lager/config.toml`:

```toml
root = "~/repos"

[providers]

[providers."github.com"]
preset = "github"
prefix = ""
```

The list of repositories is still empty.

## Clone a repository

```sh
lager add my-org/project --register
```

Lager clones the repository to `~/repos/my-org/project`. `--register` also puts it on the list, so the config now ends with:

```toml
[[repositories]]
url = "my-org/project"
```

Look at the result:

```sh
lager status
```

```text
repository  owner   local                   branch  status  registration
project     my-org  ~/repos/my-org/project  main    clean   explicit
```

`local` is where the checkout is, and `explicit` says that the repository is on your list by name.

## Do the same in the TUI

```sh
lager tui
```

1. Press `a`, type `my-org/website` and press `Enter`.
2. Lager shows where the repository will go. Select Clone + register with `j` and `k`, and press `Enter`.
3. Press `Enter` again to close the result. The table now has two rows.
4. Move between them with `j` and `k`, and press `i` to see everything lager knows about one. `Esc` goes back.
5. Press `q` to quit.

Your config has a second entry, as if you had run `lager add my-org/website --register`.

## Let lager fill in what is missing

So far you cloned and registered in one step. Now only put a repository on the list:

```sh
lager register my-org/tools
lager status
```

```text
repository  owner   local                   branch  status  registration
project     my-org  ~/repos/my-org/project  main    clean   explicit
tools       my-org  missing                 —       —       explicit
website     my-org  ~/repos/my-org/website  main    clean   explicit
```

`tools` is on the list but not in the folder. `ensure` closes that gap:

```sh
lager ensure
```

It clones `tools` and leaves the other two alone: `1 cloned, 2 already present`. Run it again and it finds nothing to do.

That is the whole idea. On a new machine the folder is empty and the list is full, and the same command clones everything.

## Where to go next

- [Set up a new machine](../how-to/new-machine.md)
- [Register many repositories with a wildcard](../how-to/wildcards.md)
- [Manage repositories on GitHub](../how-to/github-repositories.md)
- [Remove a repository safely](../how-to/remove-safely.md)
- [The list and the folder](../explanation/declarations-and-local-state.md), why lager keeps the two apart

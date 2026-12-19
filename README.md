<h1 align="center">lager</h1>

<p align="center">Keeps your Git repositories in one folder, from a list you can take to any machine.</p>

<p align="center">
  <a href="https://github.com/nikbrunner/lager/actions/workflows/ci.yml"><img src="https://github.com/nikbrunner/lager/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/nikbrunner/lager/releases/latest"><img src="https://img.shields.io/github/v/release/nikbrunner/lager?display_name=tag&amp;sort=semver" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/nikbrunner/lager" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/Rust-2024-dea584?logo=rust" alt="Rust 2024">
</p>

<p align="center">
  <img src="assets/lager-banner.png" alt="A sunlit warehouse with the lager name on a storage pillar">
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/inventory-dark.webp">
  <img alt="Searching the inventory, inspecting a repository and filtering for uncommitted changes" src="docs/assets/readme/inventory-light.webp">
</picture>

## How it works

Lager works with two things: a list and a folder.

The list is a config file. It names the repositories you want to have:

```toml
root = "~/repos"

[[repositories]]
url = "github.com/my-org/project"
```

A repository on the list is called registered.

The folder is the `root` in that file. Each repository gets a fixed place in it, sorted by owner, so this one lives at `~/repos/my-org/project`. That copy on disk is called a checkout.

`lager ensure` compares the two and clones every registered repository that has no checkout yet. That is also how you set up a new machine: copy the config and run `lager ensure`.

The folder can hold more than the list. Lager shows unregistered repositories too, and leaves them alone until you register or delete them.

### CLI and TUI

You can do this with commands or on screen. The CLI is the base: every command takes flags and works in scripts. `lager tui` is the interactive version. It shows all your repositories in one table that you search, filter and act on with the keyboard.

| In the TUI | As a command |
| --- | --- |
| Browse the table | `lager status` |
| `a` adds a repository | `lager add my-org/project` |
| `d` deletes a checkout | `lager remove my-org/project` |
| `w` lists the worktrees | `lager worktree list my-org/project` |
| `Enter` opens the session | `lager session open my-org/project` |

Switching, creating and deleting branches, fetching on its own, and renaming a session work only in the TUI so far.

## Features

### Your repositories

- See every repository with its branch and uncommitted changes.
- Clone a repository and register it in one step.
- Delete a checkout. Lager first checks for uncommitted and unpushed work.
- Run a command after cloning, such as `npm install`.

### GitHub and Bitbucket

- Register a whole GitHub organization or Bitbucket workspace with one line, such as `github.com/my-org/*`.
- Browse the repositories your account can see, and clone from there.
- On GitHub, create, publish, rename, archive and delete repositories, or make them public or private. You allow each of these actions in the config first.

### Worktrees and sessions

- Create a Git worktree to work on a second branch side by side, and remove it when you are done.
- Open a checkout or worktree as a terminal session in [Rex](https://www.superlogical.com/), with your own tabs and panes.

### Scripts and agents

- Read the state of your repositories, worktrees and sessions as JSON.
- Install the [agent skill](#agent-skill), which teaches a coding agent to use lager.

## Install

`lager` runs on Linux and macOS and needs Git. Mise and the release archives cover Linux on x86_64 and Macs with Apple silicon; on other machines, build it with Cargo. Four more tools are optional:

- [`gh`](https://cli.github.com/), logged in, to browse GitHub, register a whole organization or change repositories there.
- [`fzf`](https://github.com/junegunn/fzf), to pick repositories when you run a command without naming one.
- [Rex](https://www.superlogical.com/), for terminal sessions.
- [lazygit](https://github.com/jesseduffield/lazygit), to commit and push from the TUI.

With [Mise](https://mise.jdx.dev/):

```sh
mise use --global github:nikbrunner/lager
```

From a release: download the archive for your platform from [GitHub Releases](https://github.com/nikbrunner/lager/releases) and unpack it somewhere on your `PATH`.

From source, with Cargo:

```sh
cargo install --git https://github.com/nikbrunner/lager --locked
```

## Quick start

Create the config and the folder for your repositories:

```sh
lager init --root ~/repos --create-root --github
```

Then add your first repository, in the TUI or with commands.

### In the TUI

```sh
lager tui
```

1. Press `a`, type `my-org/project` and press Enter.
2. Choose Clone + register. Lager clones the repository and puts it on the list.
3. Press `t`, then `r`, to show your GitHub repositories too. Press `a` on one to add it.
4. Press `?` to see every key, or `Ctrl+p` to search all actions by name.

### With commands

```sh
lager add my-org/project --register   # clone it and put it on the list
lager status                          # show every repository and its state
lager ensure                          # clone every registered repository that is missing
```

## Commands

| To do this | Run |
| --- | --- |
| Create the config | `lager init` |
| Put a repository on the list, or take it off | `lager register`, `lager unregister` |
| Clone one repository | `lager add` |
| Clone every registered repository that is missing | `lager ensure` |
| Run a repository's after-clone command again | `lager hook` |
| See every repository and its state | `lager status`, also as `list` or `ls` |
| Open the interactive table | `lager tui` |
| Delete a checkout, and the GitHub repository too if you ask for it | `lager remove` |
| Create a repository on GitHub or only on this machine | `lager create` |
| Rename, archive, or change the visibility of a GitHub repository | `lager rename`, `lager archive`, `lager visibility` |
| List, create and remove worktrees, and list branches | `lager worktree` |
| Open, create, close and list terminal sessions | `lager session` |
| Print or install the guide for coding agents | `lager skill` |

`lager <command> --help` shows the flags of each command, and the [CLI reference](docs/reference/cli.md) explains the behavior behind them. The [TUI reference](docs/reference/tui.md) has every key.

## Configuration

The config lives at `~/.config/lager/config.toml`. To use another file, pass `--config PATH` or set `LAGER_CONFIG`.

The [configuration reference](docs/reference/config.md) covers every field, including GitHub and Bitbucket access, after-clone commands, session layouts and TUI keys.

## Agent skill

The skill teaches a coding agent to use lager. It reads its guide from the installed binary through `lager skill`, so the guide always matches your version.

```sh
lager skill install                            # writes ~/.agents/skills/lager
npx skills add nikbrunner/lager --skill lager  # installs from GitHub
```

## Documentation

Start here:

- [Manage your first repositories](docs/tutorials/first-repository.md), a short tutorial
- [The list and the folder](docs/explanation/declarations-and-local-state.md), the idea behind lager

Guides:

- [Set up a new machine](docs/how-to/new-machine.md)
- [Set up GitHub and Bitbucket](docs/how-to/providers.md)
- [Manage repositories on GitHub](docs/how-to/github-repositories.md)
- [Register many repositories with a wildcard](docs/how-to/wildcards.md)
- [Remove checkouts safely](docs/how-to/remove-safely.md)
- [Work with worktrees](docs/how-to/worktrees.md)
- [Open terminal sessions](docs/how-to/sessions.md)
- [Use lager in scripts](docs/how-to/automation.md)
- [Troubleshooting](docs/troubleshooting.md)

Reference:

- [Commands](docs/reference/cli.md)
- [TUI](docs/reference/tui.md)
- [Configuration](docs/reference/config.md)
- [Exit codes](docs/reference/exit-codes.md)
- JSON output of [`status`](docs/reference/status-json.md), [`worktree`](docs/reference/worktree-json.md) and [`session`](docs/reference/session-json.md)

## Roadmap

Open work lives in [GitHub issues](https://github.com/nikbrunner/lager/issues). Next:

- Daily use on Linux.
- Deeper provider integration through `gh` and `bkt`, and opening repositories in editors and other apps.

Out of scope:

- General Git work: commits, staging, merges, rebases and submodules.
- Declarative worktrees and worktree setup automation.
- Daemons, and web, cloud or multi-user features.
- Terminal hosts other than Rex.

## Development

Install [Lefthook](https://lefthook.dev/) and [cargo-nextest](https://nexte.st/), then set up the Git hooks from the repository root:

```sh
lefthook install
```

`pre-commit` checks the formatting, and `pre-push` runs Clippy and the tests. To run the same checks by hand:

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo nextest run --locked --all-targets
```

Install your working copy as a release build, and again after each change:

```sh
cargo install --path . --force
```

Cargo puts it in `~/.cargo/bin`, and `lager --version` shows the commit, such as `lager 0.1.1-dev.55d7d5b`. If you also installed lager with Mise, the Mise version wins. Remove it to run your own build:

```sh
mise use --global --remove github:nikbrunner/lager
mise uninstall --all github:nikbrunner/lager
mise reshim --force
```

More for contributors: [test suite](docs/contributing/test-suite.md), [performance](docs/contributing/performance.md), [TUI walkthrough](docs/contributing/verify-inventory.md), [releases](docs/contributing/releases.md) and [design decisions](docs/adr/README.md).

## License

MIT

# Automate Lager

Use explicit arguments and flags in scripts; commands never require a terminal when their non-interactive choices are supplied.

```sh
lager add github.com/my-org/project --no-register
lager remove github.com/my-org/project --unregister --yes
lager ensure --include-archived
lager status --remote --json > repositories.json
```

This `remove` exits `1` and deletes nothing when local work would be lost. `--force` accepts that loss, so add it only where the script may destroy the work; see [safe removal](remove-safely.md).

`register` and `unregister` accept repeated repository arguments. `add` requires exactly `--register` or `--no-register` outside a TTY; `--post-clone` implies registration and conflicts with `--no-register`. `remove` similarly requires exactly one of `--unregister`/`--keep-registered` plus `--yes` outside a TTY. Invalid choices fail before disk or config mutation. Without a repository, `register`, `unregister`, `add`, `hook`, `remove`, `session open` and `session close` exit `2` outside a TTY and start no picker, so pass the repository.

Use `status --json` as the automation boundary. It prints the rows `lager tui`
shows, as one [JSON document](../reference/status-json.md) on stdout. With `--remote`, `tui` adds the providers' unregistered and excluded repositories as candidates that `status` does not print; warnings and
problems use stderr, and any problem makes it exit `1`. Git and hook subprocesses inherit stdin,
stdout, and stderr; under `worktree add --json` their stdout goes to stderr.

Human field values are presentation-escaped (`\n`, `\r`, `\t`, `\xNN`,
and `\\`) without changing renderer-owned separators. Do not decode those rows
into operational paths: JSON preserves the original serialized values.
Native Git and hook output is deliberately not filtered and may contain terminal
controls. Only run trusted hooks.

## Start an agent in a new worktree

An agent that works on a topic of its own gets a worktree and a session in one call, and Rex stays where you are:

```sh
lager worktree add org/project fix-login --create-session --json
```

stdout holds one [JSON document](../reference/worktree-json.md#worktree-add---json) with the worktree's path and branch and, under `session`, Rex's id for every pane by name. Git's own output goes to stderr. Read the id of the pane you want, such as `.session.tabs[0].panes["Agent I"]`, and send the agent's work there through Rex. With exit `1` stdout is empty: either nothing was created, or the stderr line `error: worktree created, session not opened: …` says the worktree exists without its session.

When the topic is done:

```sh
lager worktree remove ~/repos/org/project.worktrees/fix-login --yes --close-session
```

The session closes only after Git has removed the worktree. See [sessions](sessions.md) for the `[session]` section this needs.

## Batches and interruption

An `add`, `ensure`, or `hook` batch continues after ordinary independent failures
and returns aggregate status `1`. A native child reported as terminated by SIGINT
or exiting `130` instead stops later targets and returns `130`. Earlier successful disk and configuration
changes remain. An interrupted clone does not get registered or run a post-clone
hook; an interrupted hook can leave its completed clone and registration intact.
Do not use `exit 130` in a hook to report an ordinary error. Use another nonzero
status if later independent targets should still run.
Lager does not intercept or forward signals sent to its own PID. Native shell
and process behavior remains in charge; external termination may bypass cleanup.
See [exit codes](../reference/exit-codes.md).

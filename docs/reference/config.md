# Configuration reference

Lager stores portable TOML. The default path is `$HOME/.config/lager/config.toml`; select another file with `--config PATH` or `LAGER_CONFIG`.

```toml
root = "~/repos"

[providers."github.com"]
preset = "github"

[[repositories]]
url = "github.com/my-org/project"
post_clone = "make setup"
```

`root` is the local destination base. Providers enable discovery and wildcard expansion. Repository declarations are processed in file order.

## Top-level fields

| Field | Required | Default | Rules |
| --- | --- | --- | --- |
| `root` | Yes | — | `~`, `~/relative`, or a relative path under `HOME`. Absolute paths, `..`, and escapes are rejected. |
| `providers` | No | Empty table | Provider entries are keyed by lowercase host names. |
| `repositories` | No | Empty array | Each item is an explicit repository or a trailing `/*` wildcard. |
| `inventory` | No | Default bindings | Mode-aware inventory key maps. |
| `worktree_path` | No | `{primary}.worktrees/{name}` | Path template for new worktrees. It starts with `{primary}`, `{parent}` or `~/` and contains `{name}`. Absolute paths and `..` are rejected. See [Worktree path](#worktree-path). |
| `session` | No | None | The terminal host and the layout of new sessions. See [Session](#session). |

`root` resolves from `HOME`, never from the working directory. A root that does not exist yet is an empty inventory: `status` and `tui` say so in a note and exit `0`. `init` converts an absolute root under `HOME` to a portable `~` path before writing it.

### Worktree path

`worktree_path` is the template `lager worktree add` expands into the destination of a new worktree. Without it, the destination is `{primary}.worktrees/{name}`, beside the primary checkout.

| Placeholder | Expands to |
| --- | --- |
| `{primary}` | The absolute path of the primary checkout. |
| `{parent}` | The parent directory of the primary checkout. |
| `{repo}` | The folder name of the primary checkout. |
| `{relative}` | The path of the primary checkout below `root`. |
| `{name}` | The `NAME` argument. |

```toml
root = "~/repos"
worktree_path = "~/worktrees/{relative}.worktrees/{name}"
```

`lager worktree add org/project hotfix` then creates `~/worktrees/org/project.worktrees/hotfix`. `{parent}/{repo}-{name}` creates `~/repos/org/project-hotfix`.

The template starts with `{primary}`, `{parent}` or `~/`, and `{primary}` and `{parent}` appear only there. It contains `{name}` at least once. Absolute paths and `..` segments are rejected, as is any unknown placeholder or stray `{` or `}`. An invalid template fails every command when the configuration is loaded. `{relative}` needs the primary checkout to lie below `root`; for one outside it, `lager worktree add` asks for `--path`. A template without `{relative}` places any primary checkout.

You set the key by editing the file; configuration mutations keep it as written.

## Provider fields

Provider entries live under `[providers."host"]`.

| Field | Required | Default | Rules |
| --- | --- | --- | --- |
| `preset` | Yes | — | `github`, `bitbucket-cloud`, or `bitbucket-data-center`. |
| `prefix` | No | `""` | Normalized relative path below the root. It cannot be absolute, `~`, `.`, or contain `..`. |
| `api_url` | Data Center only | None | HTTP(S) URL with a host and no userinfo. GitHub forbids it. |
| `auth` | Bitbucket only | `anonymous` | `anonymous`, `bearer`, or `basic`. GitHub uses authenticated `gh`. |
| `token_env` | Bearer only | None | Name of the environment variable containing the token. |
| `username_env` | Basic only | None | Name of the environment variable containing the username. |
| `password_env` | Basic only | None | Name of the environment variable containing the password. |
| `ssh_user` | No | `git` | Non-empty SSH username without `@`, `/`, or `:`. It applies to the provider's catalog URLs and to typed IDs on the provider's host. |
| `ssh_port` | No | `7999` for Data Center, otherwise none | Port from 1 through 65535. It applies to the provider's catalog URLs and to typed IDs on the provider's host. 7999 is the standard SSH port of Bitbucket Data Center ([Atlassian](https://support.atlassian.com/bitbucket-data-center/kb/which-ports-does-bitbucket-server-listen-on-and-what-are-they-used-for/)). |
| `remote_actions` | No | `[]` | GitHub only. The changes lager may make to the provider's repositories, each at most once: `create`, `rename`, `archive`, `visibility` and `delete`. `create` covers `lager create` except `--local`, `--from` included, Remote in Create repository and Publish to GitHub in the inventory; `rename` covers `rename` and Move; `archive` covers `archive`, `--undo` included; `visibility` covers `visibility`; `delete` covers `remove --remote` and the GitHub line of the Delete popup. An action missing from the list is refused before `gh` is called, and the inventory shows its line dimmed with `not in remote_actions (add "ACTION")`. |

Authentication modes are complete combinations: `anonymous` has no credential fields; `bearer` has only `token_env`; `basic` has `username_env` and `password_env`. Lager reads secrets from the environment and never writes them to TOML.

### Provider presets

```toml
[providers."github.com"]
preset = "github"
```

GitHub discovery uses authenticated `gh`. `init --github` writes this provider with an explicit empty `prefix`.

```toml
[providers."bitbucket.org"]
preset = "bitbucket-cloud"
auth = "bearer"
token_env = "BITBUCKET_TOKEN"
```

```toml
[providers."git.example.com"]
preset = "bitbucket-data-center"
prefix = "company"
api_url = "https://git.example.com"
auth = "basic"
username_env = "BITBUCKET_USER"
password_env = "BITBUCKET_PASSWORD"
ssh_user = "git"
ssh_port = 7999
```

Bitbucket Cloud may use `api_url`. Data Center requires it. Both support anonymous, bearer, and basic authentication.

## Repository fields

Repository declarations use an array of TOML tables.

| Field | Required | Default | Rules |
| --- | --- | --- | --- |
| `url` | Yes | — | Canonical ID or full SCP, SSH, HTTP(S), or file clone URL. |
| `post_clone` | No | None | Shell command run after a fresh clone. Allowed only on explicit declarations. |
| `exclude` | No | Empty array | Provider-relative members excluded from a wildcard. Allowed only on wildcard declarations. |

```toml
[[repositories]]
url = "github.com/my-org/*"
exclude = ["retired"]
```

Only one trailing `/*` is valid. Wildcards require a configured provider and cannot have hooks. Explicit declarations cannot have exclusions. Equivalent declarations must have the same hook, exclusions, and wildcard status.

Accepted explicit SCP, SSH, HTTP(S), and file clone references retain their text
in TOML, the `origin` value of `status --json`, and Git clone arguments regardless of a `.git` suffix.
Identity comparison and destination mapping remain transport-independent; an
equivalent registration does not replace the existing stored URL.
Shorthand (`org/repo`, GitHub) and canonical (`host/path`) IDs materialize an SSH
URL when lager uses them, and TOML keeps the typed text. A host with a provider
entry builds it from `ssh_user` and `ssh_port` as `ssh://USER@HOST:PORT/PATH.git`,
or `USER@HOST:PATH.git` without a port; the Data Center preset uses port `7999`
without `ssh_port`. A host without a provider entry uses `git@HOST:PATH.git`. The sole browser
convenience is an HTTP(S) URL with exact `/projects/PROJECT/repos/REPO/browse`
path (optionally one trailing slash), converted to SSH user `git` on port `7999`.
`/archive`, `/browse/src`, and other neighboring paths retain literal transport.

Explicit URL schemes are limited to `http`, `https`, `ssh`, and `file`.
Repository references may not contain HTTP(S) userinfo, including username-only
tokens, passwords in any scheme, file-URL userinfo, or queries/fragments.
Ordinary SSH/SCP usernames (including `alice+ci`) remain supported; usernames
cannot contain whitespace, password/userinfo separators, path separators, or
percent escapes. SCP hosts must be nonempty and contain no whitespace or path
separators, and the clone path must be nonempty. All declarations are checked before
diagnostics can quote them or operations begin. Providers apply the same policy
to the selected clone link after archive filtering; unused links and excluded
archived repositories are not displayed, persisted, or validated as clone inputs.
Existing affected configuration fails with a generic diagnostic and is never
automatically rewritten. TOML syntax/type errors report line and column when
available, without source values that could expose credentials. Trusted
`post_clone` commands remain executable configuration, not a secret-scanning surface.

A canonical ID for a custom host requires a matching provider entry. Full clone URLs remain valid without a provider. GitHub and Bitbucket Cloud map `host/path` to `root/prefix/path`; custom hosts include the host in the destination. Data Center removes a leading `~` only from a personal-project path segment.

## Session

The `[session]` section turns on [`lager session`](cli.md#sessions). It names the terminal host and the layout every new session starts with. Without the section, lager calls no terminal host: the session commands and the session flags of `lager worktree` exit `1` and name the missing section, and every other command is unaffected. With it, `lager worktree list` adds a session column.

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
splits = [{ source = "Shell I", pane = "Shell II", direction = "down", ratio = 0.3 }]
```

| Field | Required | Default | Rules |
| --- | --- | --- | --- |
| `host` | Yes | — | `rex`. |
| `layouts.default` | Yes | — | The layout of every new session. |
| `layouts.default.focus` | No | None | The name of the tab a new session shows first. It has to name a tab. |
| `layouts.default.tabs.NAME` | At least one | — | A tab named `NAME`. |
| `…tabs.NAME.order` | No | `0` | Tabs open sorted by `order`, then by name. |
| `…tabs.NAME.root` | Yes | — | `{ pane = "PANE" }`: the pane the tab starts with. |
| `…tabs.NAME.splits` | No | Empty array | Splits applied in order, each `{ source, pane, direction, ratio }`. |
| `source` | Yes | — | The pane to split, the root or a pane an earlier split created. |
| `pane` | Yes | — | The name of the new pane, unique within its tab. |
| `direction` | Yes | — | Where the new pane goes: `right`, `left`, `down` (or `below`) or `up` (or `above`). |
| `ratio` | No | `0.5` | The new pane's share of the split pane's room, between 0 and 1, both excluded. |

Every pane starts a shell in the checkout and carries its name as its label. Lager uses the layout named `default`. The layout has the shape of Helm's layout configuration, so a Helm layout moves over once its tables sit under `session.`: Helm's `[layouts.default]` becomes `[session.layouts.default]`.

The section is validated whenever the configuration is loaded, by every lager command. An invalid `[session]` section is a configuration error for all of them, `status` and `tui` included, and they exit `1` at startup before doing anything. A running inventory that reloads it keeps the previous configuration, as for any configuration that fails to load. The layout errors name the setting at fault:

| Message | Cause |
| --- | --- |
| `session.layouts.default: is missing` | The section has no `default` layout. |
| `session.layouts.default: has no tabs` | The layout has no tab. |
| `session.layouts.default: focus names no tab "X"` | `focus` names a tab that does not exist. |
| `session.layouts.default: tab T: no pane "X"` | A split's `source` names no pane of tab `T` at that point. |
| `session.layouts.default: tab T: pane "X" is named twice` | A split's `pane` names a pane that tab `T` already has. |
| `session.layouts.default: ratio R is not between 0 and 1` | A `ratio` is 0, 1 or outside that range. |

`lager session` and `lager worktree` print these as `error: invalid config: MESSAGE`; `status` and the other repository commands print `lager: invalid config: MESSAGE`.

Unknown keys inside `[session]` are errors, unlike unknown keys at the top level, which only warn. A missing `host`, an unknown host, an unknown direction or an unknown key fails with the TOML parser's message, for example:

```text
error: could not parse config /home/dev/.config/lager/config.toml: session: unknown variant `tmux`, expected `rex`
error: could not parse config /home/dev/.config/lager/config.toml: session: unknown variant `diagonal`, expected one of `right`, `left`, `below`, `down`, `above`, `up`
```

Lager records which session it opened for which checkout in `sessions.json`, beside the configuration lock under `LAGER_CACHE_DIR` or `$HOME/.cache/lager`. The record belongs to this machine and is never written to the configuration.

`lager tui` keeps the checkouts its last scan found, by path and origin, and each provider's last answer with the time it was fetched, in `inventory.json` in the same directory, and starts the next run from them. The file holds its schema version, the lager version, the resolved root and a hash of the configuration file; when any of them differs, or the file cannot be read, the inventory starts without it. Deleting the file costs only that head start.

## Inventory key maps

Shortcuts live under `[inventory.keys.<mode>]`. The modes are `normal`,
`search`, `input`, `confirmation`, `inspection`, `worktrees`, `filter`, `palette` and `popup`. Omitted actions inherit their
defaults; an explicit list replaces every default key for that action.

```toml
[inventory.keys.normal]
down = ["n", "Down"]
refresh = ["x"]

[inventory.keys.search]
accept = ["Ctrl+a"]
cancel = ["Ctrl+e"]

[inventory.keys.inspection]
page_down = ["x", "PageDown"]
```

Normal actions are `up`, `down`, `refresh` (default `Ctrl+r`), `search`, `clear` (default Esc), `clear_search`, `inspect` (default `i`),
`palette` (default `Ctrl+p`), `mark`, `add`, `create_repository` (default `c`), `delete` (default `d`), `worktrees` (default `w`), `branches` (default `b`), `lazygit` (default `g`), `filter` (default `f`), `session` (default Enter), `problems` (default `p`), `toggle_display` (default `t`), `toggle_registration` (default `R`), `copy` (default `y`), `remote` (default `r`), `session_menu` (default `s`), `help` (default `?` and F1) and `quit` (default `q`). `refresh` reloads the local state and the configuration and fetches every enabled provider again, failed ones included. `clear` clears the marks; with none it clears the search, and with neither it does nothing. `palette` opens the palette of the current row. `delete` opens the Delete popup of the marks or the current row. `worktrees` opens the Worktrees popup of the current row's repository on its Worktrees tab, and `branches` on its Local tab. `lazygit` opens lazygit in the current row's checkout. `filter` opens the Filter popup. `problems` opens Problems. `toggle_display` opens the Toggle display popup. `toggle_registration` unregisters the current row when it is registered and registers it otherwise; with marks, it toggles every marked row by its own registration in one batch. `copy` opens the Yank popup of the current row. `remote` opens the Remote popup of the current row. `create_repository` (default `c`) opens Create repository, which needs no row. `open_sessions` (default `Ctrl+s`) ticks or clears the Session value `open` of the filter, and needs a [`[session]` section](#session). `dirty` (default `Ctrl+d`) ticks or clears the Changes value `dirty` of the filter. `session` opens the session of the current row and needs a [`[session]` section](#session); without one its key says so on the status line. `session_menu` opens the Session popup of the current row and needs a [`[session]` section](#session) as well. `clone`, `clone_register`,
`remove`, `remove_unregister`, `open`, `retry`, `archives`, `rename`,
`archive`, `visibility` and `delete_remote` have no default
key. Bound to a key, each runs its palette line on the marked rows or the
current row, with the same previews, eligibility and outcomes; a disabled line
reports its reason instead. `remove` and `remove_unregister` open the Delete
popup with Checkout, or Checkout and Registration, ticked. `open`, `rename`,
`archive` and `visibility` run `o`, `m`, `a` and `v` of the Remote popup;
`retry` fetches the failed providers again and `archives` switches the archive
preference. Inspection uses navigation, paging, `copy` (default `y`), which
opens the Yank popup of the inspected row, accept, cancel, help and quit. Help
popups use inspection bindings to scroll and close while listing the invoking
mode's bindings. Inspect, Help and the batch preview default to Esc/q for
cancel and Ctrl-Q for quit. Normal
mode uses q for quit. To bind popup quit to q explicitly, also set
`cancel = ["Esc"]` in that mode so the actions do not collide.

Popup drives the Toggle display popup: navigation, paging, `toggle` (default
Space), which ticks or clears the line under the cursor, accept (Enter), which
does the same, cancel (Esc/q), which closes it, help and quit. Its letters are
fixed: `w` shows or hides the linked worktrees as rows below their repository,
`r` turns remote discovery on or off, and `a` includes or leaves out archived
repositories, which needs remote discovery.

Popup drives the Yank popup too: navigation selects a line, accept
(Enter) copies it, cancel (Esc/q) closes the popup, and help and quit work as
above. Its letters are fixed: `p` copies the path, `r` the first remote, `i` the
identity and `b` the branch.

Popup drives the Remote popup too: navigation selects a line, accept (Enter)
runs it, cancel (Esc/q) closes the popup, and help and quit work as above. Its
letters are fixed: `o` opens the repository in the browser, `v` changes its
visibility, `a` archives or unarchives it, `m` moves it and `p` publishes a
local repository to GitHub. When `o` or `v` asks which remote or which
visibility, navigation and accept pick the answer.

Popup drives the Session popup too: navigation selects a line, accept (Enter)
runs it, cancel (Esc/q) closes the popup, and help and quit work as above. Its
letters are fixed: `c` creates the session, `m` renames it, `y` copies its label
and `d` closes it. Show session, the line marked `↵`, has no letter: accept runs
it while it is selected, which it is when the popup opens on an open session.
The Rename field takes the input settings.

The question of the Delete popup has the fixed letters `g`, which opens lazygit,
and `y`, which deletes. The fixed letters of these popups take no popup binding: a key map that
binds one of them in `[inventory.keys.popup]` fails to load, such as
`[inventory.keys.popup] binds y to accept and to a fixed popup letter`.

Popup drives the Delete popup as well: navigation moves between its lines,
paging scrolls the losses, `toggle` ticks or clears the line under the cursor,
accept deletes what is ticked and cancel closes it. When the ticked places lose
work that needs a yes, accept opens the question instead: navigation selects its
line, accept chooses it, and cancel goes back to the ticks. While GitHub is
ticked the popup takes the typed name with the input settings, and Space, the
arrow keys, Tab, Shift+Tab, PageUp and PageDown keep their popup jobs.

Worktrees drives the Worktrees popup on all three tabs: navigation and paging
move the selection, `previous_tab` (default `[`) and `next_tab` (default `]`)
switch the tab, `filter` (default `/`) types into the filter, `copy` (default
`y`) copies the selected path or branch, `fetch` (default `Ctrl+r`) fetches
every remote, accept opens the session of the selected worktree or of the
branch's worktree and needs a [`[session]` section](#session), and cancel
closes the popup, with help and quit and the popup defaults for those. On the
Worktrees tab `add` (default `c`) creates a worktree on a new branch and
`delete` (default `d`) deletes the selected worktree; on Local and Remote
`worktrees` (default `w`) creates a worktree from the selected branch,
`checkout` (default Space) checks the branch out and `delete` deletes it, and on
Local `add` creates a branch. Its name forms and its filter use the input
settings, its plan uses the confirmation settings, the delete of a worktree or
a branch uses the popup settings, and its blocker view
scrolls with the inspection navigation keys and closes with the inspection
accept and cancel keys.

Filter drives the Filter popup: navigation, paging, `toggle` (default Space),
which ticks or clears the value under the cursor, `clear_filter` (default `c`),
accept and cancel, which both close the popup and keep the filter, help and
quit, with the popup defaults for those.

Palette drives the palette: up (default Up and `Ctrl+p`) and down (default Down
and `Ctrl+n`) move the selection, accept (Enter) runs the selected action,
cancel (Esc) closes the palette, plus help (F1) and quit (Ctrl-Q). Its letters
remain text: they filter the actions.

Search uses accept, cancel, help and quit, with Enter, Esc, F1 and Ctrl-Q as
defaults. Its letters remain text. Confirmation settings drive the batch preview:
up and down move the cursor between Cancel and the action, page up and down
scroll the target list, accept chooses, cancel closes it, plus help and quit.
With a `[session]` section, `session` (default `s`) ticks or
clears the session line of a worktree's plan.
Input settings drive the Add reference form: accept previews the reference,
cancel closes the form, plus help and quit, with Enter, Esc, F1 and Ctrl-Q as
defaults; its letters remain text. The Add preview uses the confirmation
settings: up and down move between its choices, accept chooses and cancel closes
Add.

Every mode is validated when the inventory starts and on every refresh. An
unknown mode or action name, a key bound to two actions in one mode, an explicit
empty list for accept, cancel, help or quit, and a typing-mode key that would
swallow ordinary text are errors. A collision names the mode, the key and both
actions:

```text
[inventory.keys.normal] binds x to remove and to clone
```

A default key collides with an explicit key like any other key. To give a
default key to another action, rebind or empty the action that has it, for
example `lazygit = []` before `search = ["g"]`. An emptied action has no key in
that mode, and Help says so; its palette line still works.

At startup an invalid map stops the inventory before raw mode. On refresh (`Ctrl+r`)
the configuration and bindings are installed together or not at all: an invalid
map keeps the previous map active, the status line shows `! Config refresh
failed: … · previous bindings stay active`, and the failure is listed in
Problems and counted in the header.

Help lists the mode it was opened from with the effective keys and adds
`(config: action = [...])` next to each overridden action. In normal mode it
groups them under Inventory, This row, Every popup (the `popup` keys) and Batch
progress (the `inspection` keys of the batch popup), with Inventory in a column
beside the other three when the window is wide enough for every line, and one
column below that. The normal actions without a key follow the groups, and every
mode lists the actions its map leaves without a key. It scrolls with the
inspection bindings and leaves the status line visible.

Keys include single characters, Enter, Esc, arrows, Home, End, PageUp, PageDown,
Tab, Shift+Tab, Backspace, Delete, Space, F1 and Ctrl combinations. Ctrl-letter
case is equivalent. Terminal aliases are normalized before collision checks:
`Ctrl+i` is Tab, `Ctrl+m` is Enter, `Ctrl+[` / `Ctrl+3` is Esc, and `Ctrl+?` /
`Ctrl+8` is Backspace. `Ctrl+@` / `Ctrl+2` is `Ctrl+Space`; `Ctrl+\`, `Ctrl+]`,
`Ctrl+^` and `Ctrl+_` / `Ctrl+/` share the terminal encodings of `Ctrl+4` through
`Ctrl+7`. Unsupported Ctrl
combinations are rejected. Ctrl-C and Ctrl-Z are native controls and cannot be
rebound.

Unknown modes/actions, collisions, missing required help/quit/accept/cancel
routes, and bindings that consume ordinary text-editing keys in typing modes
are rejected. A Ctrl+a, Ctrl+e, Ctrl+u or Ctrl+w binding in `search` or `input`
is accepted and takes that key from text editing, where it moves to the start or
end, deletes up to the cursor, or deletes a word; Help lists the editing keys the
map leaves. Startup rejects invalid maps before raw mode. A valid local
refresh swaps configuration and bindings together; an invalid refresh keeps
the previous map, shows the failure and makes the inventory exit 1.
Repository configuration mutations preserve inventory settings.

## Reads and writes

Unknown TOML keys produce one stderr warning per key per command, remain preserved through mutations, and never contaminate JSON stdout. Recognized invalid values fail before external operations. Semantic CLI usage errors are reported before reading configuration.

Warnings visibly escape control characters and literal backslashes in key names;
the stored keys and values are not rewritten for display safety.

A configuration may be a direct, relative, multi-hop, or dangling symlink. Mutations write the resolved target atomically while preserving the target permissions and the logical link. Lager serializes mutations with a lock under `LAGER_CACHE_DIR`, or `$HOME/.cache/lager` by default.

`init` refuses any existing logical configuration path, including a dangling
symlink, without creating its target or the requested root. Mutations require a
readable existing target; they do not repair dangling links.

CLI registration validates all inputs and the loaded configuration before asking
for hook choices outside the lock, then reads the latest
configuration under the lock, applies requests in order, validates the final
document, and writes once. A failed batch leaves original bytes, symlinks, and
target permissions unchanged; a no-op batch does not rewrite the file.

For Rust callers, `AtomicRegistrationStore` and `registry::register_batch` expose
this all-or-nothing capability. The original `ConfigStore::register` remains
available for uniform-hook requests, and `registry::register_many` retains its
legacy incremental behavior: earlier writes survive a later failure or cancellation.
Credential/query/fragment-sensitive reference failures abort an entire target
batch before effects, including unsupported-scheme userinfo. Ordinary malformed
`add`, `remove`, and `hook` targets fail independently while other targets continue.
The legacy incremental registration helper keeps earlier writes on an ordinary
malformed later reference; atomic CLI registration still validates every input
before any writes.

See [provider setup](../how-to/providers.md), [wildcards](../how-to/wildcards.md), and [automation](../how-to/automation.md) for operational use.

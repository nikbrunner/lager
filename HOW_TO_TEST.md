# Repository-management acceptance checklist

For the inventory TUI, use the [inventory acceptance walkthrough](docs/how-to/verify-inventory.md).

## Test context

- Build: the binary under test. Record `lager --version` with
  the acceptance results.
- Surface: CLI, its terminal prompts and picker, the inventory TUI for worktrees and remote discovery, and the Rex app for sessions; no browser.
- Persona: ordinary local user, not root. Use only disposable repositories.
- Agent platform: macOS ARM64. Linux evidence is outstanding.
- Change: atomic registration, URL retention, guarded removal, child-result cancellation,
  terminal-safe human fields, config/provider acceptance evidence, worktree
  commands and the Worktrees popup, remote discovery in the inventory, the
  session commands, the session flags of the worktree commands, sessions in the
  inventory and its Worktrees popup, and the lean popups.
- Local evidence: formatting, warning-denying Clippy, the locked all-target suite
  and the release build passed on macOS ARM64.
- Boundary: native OS/shell signal and job-control behavior is unchanged.
  Custom signal forwarding and universal signal-driven terminal restoration are
  deferred; this checklist does not claim those guarantees.

## Entry criteria

- [ ] Build using your **normal HOME**, before creating the isolated runtime environment; expect all build tools to use the existing installation, not download a new toolchain.
  - Agent check: PASS — `cargo build --locked`, `cargo fmt --check`, and `cargo clippy --locked --all-targets --all-features -- -D warnings` on macOS ARM64.

```sh
# Run from the project root, with your normal HOME and toolchain.
cargo build --locked
BIN="$(pwd)/target/debug/lager"
SANDBOX="$(mktemp -d "${TMPDIR:-/tmp}/lager-acceptance.XXXXXX")"
mkdir -p "$SANDBOX/home"
CONFIG="$SANDBOX/config.toml"
export BIN SANDBOX CONFIG

# Only the compiled program gets the isolated HOME. Do not run cargo or mise
# with the sandbox HOME; use the absolute binary rather than a Lager shim.
lager() {
  env HOME="$SANDBOX/home" LAGER_CONFIG="$CONFIG" \
    LAGER_CACHE_DIR="$SANDBOX/cache" GIT_CONFIG_NOSYSTEM=1 \
    GIT_CONFIG_GLOBAL=/dev/null GIT_TERMINAL_PROMPT=0 "$BIN" "$@"
}
fixture_git() {
  env HOME="$SANDBOX/home" GIT_CONFIG_NOSYSTEM=1 \
    GIT_CONFIG_GLOBAL=/dev/null git "$@"
}
printf 'Sandbox: %s\nBinary: %s\n' "$SANDBOX" "$BIN"
```

- [ ] Confirm Git is installed; use an existing `fzf` only for picker checks. Run `lager --version` and `lager --help`; expect the checkout build and the visible `ls` alias. Do not use real accounts or repositories.
  - Agent check: PASS — compiled-binary sandbox smoke used local Git and isolated HOME/config; existing alias tests cover command parity.

## Critical user journeys

- [ ] Initialize with `lager init --root repos --create-root --no-github </dev/null`; expect exit 0, a portable `root = "repos"` in `$CONFIG`, and `$SANDBOX/home/repos`. Repeat the command; expect exit 1 without overwriting the file.
  - Agent check: PASS — `providers_e2e::init_persists_portable_root_and_github_provider` and sandbox compiled-binary init smoke.

- [ ] Register a batch with `lager register org/first invalid </dev/null`; expect exit 1 and no `org/first` declaration. Then run `lager register org/first org/second </dev/null` twice; expect `added` first and `already managed` on retry.
  - Agent check: PASS — `registration_e2e` atomic/duplicate cases and compiled-binary batch rejection smoke.

- [ ] Run `lager status --json > "$SANDBOX/status.json"`, `lager list --json > "$SANDBOX/list.json"` and `lager ls --json > "$SANDBOX/ls.json"`; compare with `cmp`. Expect identical JSON, two missing declarations, no decorative output. Run `lager status` again in the same shell; declarations persist.
  - Agent check: PASS — `status_e2e::status_list_and_ls_print_identical_bytes_and_exit_codes` ran on 2026-11-13 (macOS ARM64) and compares the three names byte for byte in table and JSON.

Create a local clone fixture and remove the placeholder declarations:

```sh
lager unregister org/first org/second </dev/null
fixture_git init -q "$SANDBOX/source"
printf 'acceptance fixture\n' > "$SANDBOX/source/README"
fixture_git -C "$SANDBOX/source" add README
fixture_git -C "$SANDBOX/source" -c user.name=Fixture \
  -c user.email=fixture@example.invalid commit -qm initial
fixture_git clone -q --bare "$SANDBOX/source" "$SANDBOX/remote.git"
REF="file://$SANDBOX/remote.git"
export REF
```

- [ ] Run `lager add "$REF" --register --post-clone 'printf "fixture hook\n"' </dev/null`; expect a checkout at `$SANDBOX/home/repos/remote`, native Git output and one hook message. Run `lager ensure`, then `lager hook "$REF"`; ensure is a no-op and explicit hook runs again.
  - Agent check: PASS — existing `task5_e2e`/`task6_e2e` cover fresh-clone hooks and ensure idempotence; `terminal_output_e2e` preserves raw native child streams.

- [ ] Run `lager remove "$REF" --keep-registered` in a real terminal and answer no to removal; expect checkout and declaration to survive. Then use `lager remove "$REF" --keep-registered --yes --force </dev/null`; only the sandbox checkout disappears. `lager ensure` recreates it from the local remote.
  - Agent check: PASS — existing removal tests preserve skipped disk/config state; focused removal suite proves bounded force and exact selection.

## Worktrees

These steps use the `remote` checkout from the journeys above; recreate it with `lager ensure` if a removal step left it missing. Never point `lager worktree` at a repository outside the sandbox.

```sh
PRIMARY="$SANDBOX/home/repos/remote"
export PRIMARY
```

- [ ] Run `lager worktree list "$PRIMARY"`; expect one line with the primary path, branch and `primary`. Run `lager worktree add "$REF" review </dev/null`; expect Git's own output and `Created worktree $PRIMARY.worktrees/review on new branch review`. List again, then with `--json`; expect two records, the new one with `"branch": "refs/heads/review"` and `"is_primary": false`.
  - Agent check: PASS — run in a sandbox on macOS ARM64 with the debug binary (the primary's branch was Git's default `master`); `worktree_e2e` covers branch modes, placement, collisions and JSON failures.

- [ ] Run `lager worktree add "$REF" review </dev/null` a second time; expect exit 1 with `branch already exists: review; --branch checks it out`, and nothing new on disk. Run `lager worktree add "$REF" spike --path "$(cd "$SANDBOX" && pwd -P)/spike" --start HEAD </dev/null`; expect the worktree at the explicit path and the configuration file unchanged. The physical path matters on macOS, where `/var` is a symlink and a destination below a symlink is refused.
  - Agent check: PASS — run in the same sandbox.

- [ ] Add a file with `printf 'draft\n' > "$PRIMARY.worktrees/review/notes.txt"` and run `lager worktree remove "$PRIMARY.worktrees/review" </dev/null`; expect exit 2 because a non-interactive removal needs `--yes`. Run it with `--yes`; expect exit 1 with `losses    1 untracked file`. Run it with `--yes --force`; expect the directory gone and `git -C "$PRIMARY" branch --list review` still showing the branch.
  - Agent check: PASS — run in the same sandbox.

- [ ] In a real terminal, open `lager tui`, select the `remote` row and press `w`. Expect a popup listing the primary checkout and `spike` with path, branch and state. Press `c`, type `popup`, press Enter; expect the planned path `$PRIMARY.worktrees/popup` and a new branch, and nothing on disk before "Create worktree" is chosen. Create it, then select it, press `d` and then Esc; it stays. Press `d` again and Enter to remove it. On a missing or wildcard row, `w` reports that worktrees are unavailable.
  - Agent check: PASS. `inventory_worktree_popup_*` PTY tests cover listing, copy, add through plan, removal with losses, blockers, unavailable rows, keys typed before a confirmation, and Ctrl-C during Git. Real-terminal acceptance remains for the tester.

## Remote discovery

A stub `gh` stands in for GitHub; no network or account is used.

```sh
mkdir -p "$SANDBOX/tools"
cat > "$SANDBOX/tools/gh" <<'SH'
#!/bin/sh
sleep 2
case "$*" in
  *viewer*) owner=me; field=viewer ;;
  *) owner=org; field=organization ;;
esac
printf '[{"data":{"%s":{"repositories":{"nodes":[{"name":"catalog","isArchived":false,"sshUrl":"git@github.com:%s/catalog.git","owner":{"login":"%s"}}],"pageInfo":{"hasNextPage":false,"endCursor":null}}}}}]' "$field" "$owner" "$owner"
SH
chmod +x "$SANDBOX/tools/gh"
cat > "$SANDBOX/remote.toml" <<'TOML'
root = "repos"

[providers."github.com"]
preset = "github"

[[repositories]]
url = "github.com/org/*"
TOML
remote_lager() { PATH="$SANDBOX/tools:$PATH" lager --config "$SANDBOX/remote.toml" "$@"; }
```

- [ ] Run `remote_lager tui --remote`. Expect the local rows at once and a source line with `github.com: loading…` while navigation and `/` search keep working; after a few seconds (the stub answers each of its two requests after two seconds) it reads `github.com: ready, 2 candidates` and the catalog's repositories appear as candidates with checkout `remote only`. Run `remote_lager status --remote` in another shell; every row it prints is on the screen with the same cells.
  - Agent check: PASS — `inventory_remote_keeps_local_rows_usable_while_providers_load_and_keeps_rows_beside_a_failure` and `inventory_remote_rows_agree_with_status_remote` against stubbed providers.

- [ ] Press Ctrl+p and type `retry`; expect Retry failed providers, which answers `none failed` while the stub answers. Press Esc. Press `t`; expect the Toggle display popup with `r [x] Remotes` and `a [ ] Archived repositories`. Press `r`; the candidates disappear and the source line reads `remote off` with the cached count. Quit.
  - Agent check: PASS. `inventory_palette_retries_only_the_failed_provider`, `inventory_remote_refresh_keeps_cached_rows_stale_while_every_provider_reloads` and `inventory_remote_disable_hides_candidates_removes_their_marks_and_keeps_the_cache`.

- [ ] Run `remote_lager tui` without `--remote` and press `a`. Expect the Add form and the source line still reading `remote off`. Press Esc; expect `Add cancelled · nothing changed` and remote discovery still off.
  - Agent check: PASS. `inventory_add_leaves_remote_discovery_as_it_was` and `inventory_opening_add_from_the_palette_leaves_remote_off_and_without_providers_asks_nothing`.

## Sessions

These steps use your real Rex, because they check what it shows. They create throwaway sessions for the sandbox `remote` checkout (`$PRIMARY` from Worktrees) and for its worktree `topic`, labelled `remote` and `remote · Topic`, and close them at the end. Rex must be running, with its app open.

The wrapper keeps your real `HOME`, unlike `lager` above: lager finds the bundled `rex` under `HOME`, and Rex may find its server through it. Only the configuration and the session record are sandboxed. Name the checkout by path, never by reference.

```sh
cat > "$SANDBOX/session.toml" <<'TOML'
root = "repos"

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
TOML
session_lager() {
  env LAGER_CONFIG="$SANDBOX/session.toml" LAGER_CACHE_DIR="$SANDBOX/cache" "$BIN" "$@"
}
```

- [ ] From a shell outside the Rex session you want to test, run `session_lager session open "$PRIMARY"`. Expect `Opened session remote` and exit 0. Rex comes to the front, showing a new session `remote` on the `Agents` tab with `Agent I` on the left and `Agent II` on the right, and a second tab `Shells` with `Shell I`. Run `pwd -P` in `Agent II` and in `Shell I`; both print the physical path of `$PRIMARY` (under `/private/var` on macOS).
  - Agent check: NOT RUN — `open` moves the Rex view. `session_e2e::open_creates_once_and_selects_on_the_newest_connected_app` and `create_makes_one_session_with_the_configured_layout` pass against a fake `rex`.

- [ ] Switch Rex to another session, then run `session_lager session open "$PRIMARY"` again. Expect `Opened session remote` and Rex back on the same `remote` session, with no second one. `session_lager session list` prints one line: `remote`, the `$PRIMARY` path and a `session:` id.
  - Agent check: NOT RUN — moves the Rex view. `open_creates_once_and_selects_on_the_newest_connected_app` (one create, a select per open) passes against the fake.

- [ ] Turn off Rex's Remote Control setting. Close the session in Rex by hand, then run `session_lager session open "$PRIMARY"`. Expect Rex not to switch. Run `echo $?` and record what `open` printed and its exit status in the defect log. `session_lager session list` shows a new `remote` session. Turn Remote Control on again and repeat `open`; expect `Opened session remote` and still one session in the list.
  - Agent check: NOT RUN — needs the Rex app with Remote Control off. `open_without_an_app_fails_on_a_running_host` passes against the fake for an app that cannot select.

- [ ] Quit the Rex app, start it again from the Dock, and open a pane in any session. Set the two values the entry block printed, `SANDBOX=…` and `BIN=…`, then run `env -u REX_BIN_DIR PATH=/usr/bin:/bin LAGER_CONFIG="$SANDBOX/session.toml" LAGER_CACHE_DIR="$SANDBOX/cache" "$BIN" session create "$SANDBOX/home/repos/remote"`. Expect exit 0 with `Session remote already exists`, or `Created session remote` if the session did not survive the restart, and Rex staying where it is. No `rex is not installed`: lager finds the bundled `rex` without `PATH`.
  - Agent check: NOT RUN — needs Rex restarted from the Dock; the lookup's bundled path cannot be sandboxed in tests.

- [ ] In a pane of the `remote` session, set `SANDBOX=…` and `BIN=…` as before and run `env LAGER_CONFIG="$SANDBOX/session.toml" LAGER_CACHE_DIR="$SANDBOX/cache" "$BIN" session close .`. Expect the whole session to close, the pane with it, so the `Closed session remote` line is never seen. From another shell, `session_lager session list` prints nothing, and Rex no longer lists `remote`.
  - Agent check: NOT RUN — closes the session the command runs in. `close_ends_the_session_and_forgets_it` passes against the fake; the record is saved before Rex is asked to close.

- [ ] From a shell outside the Rex session you want to test, run `session_lager worktree add "$PRIMARY" topic --open-session </dev/null`. Expect Git's output, then `Created worktree …/remote.worktrees/topic on new branch topic` and `Opened session remote · Topic`, and exit 0. Rex comes to the front on a new session `remote · Topic`; `pwd -P` in `Agent I` prints the physical path of `$PRIMARY.worktrees/topic`. `session_lager worktree list "$PRIMARY"` shows `remote · Topic` at the end of the `topic` row.
  - Agent check: NOT RUN — moves the Rex view. `worktree_e2e::add_open_session_creates_the_session_and_shows_it` and `list_shows_each_worktrees_session_once_sessions_are_configured` pass against a fake `rex`.

- [ ] From a shell outside that session, run `session_lager worktree remove "$PRIMARY.worktrees/topic" --yes --close-session`. Expect the removal summary, `Removed worktree … · branch topic kept` and `Closed session remote · Topic`, exit 0, and the session gone from Rex.
  - Agent check: NOT RUN — needs the real Rex. `remove_close_session_destroys_only_after_a_successful_removal` passes against the fake; its log shows the close after Git's removal and none after a refused one.

The inventory steps run the sandbox inventory with your real Rex and a sandbox `HOME`. Run them in a Rex pane outside the `remote` session: there `rex` is on `PATH` and `REX_SERVER` names your server, so lager finds both without your `HOME`. `rex is not installed` or `Sessions unavailable` in the first step means the pane lacks those variables, not that lager failed.

```sh
session_tui() {
  env HOME="$SANDBOX/home" LAGER_CONFIG="$SANDBOX/session.toml" LAGER_CACHE_DIR="$SANDBOX/cache" "$BIN" tui "$@"
}
```

- [ ] Run `session_tui`, select the `remote` row and press Enter. Expect `Opening session remote…` in the status line, then the inventory closes and the shell prints `Opened session remote` as its last line. `echo $?` prints `0`. Rex comes to the front on a new session `remote`.
  - Agent check: NOT RUN. Moves the Rex view. `inventory_e2e::inventory_enter_opens_the_session_closes_and_names_it` and `inventory_answers_keys_while_a_session_opens` pass against a fake `rex`.

- [ ] Go back to the first pane and run `session_tui` again. Once the table settles, expect `●` between the mark and `remote`, and `Enter session` in the footer. Press Enter. Expect `Switched to session remote`, Rex back on the same session, and one `remote` line in `session_lager session list`.
  - Agent check: NOT RUN. Moves the Rex view. The second run of `inventory_enter_opens_the_session_closes_and_names_it` passes against the fake.

- [ ] Look at the session screens at 132×32 and at 80×24, each in a dark theme, a light theme and with `NO_COLOR=1`. Compare them with the canvas boards: the table and footer with KeysRoot, `s` on `remote` with KeysSessionOpen, and `?` with KeysHelp. In `lager tui`, whose configuration has no `[session]`, expect no `●` and no `Enter session` hint. Then run `env REX_SERVER="unix://$SANDBOX/none.sock" session_tui`: expect the status line `Sessions unavailable: REX_SERVER: no Rex server is running at …`, no `●` and no `Enter session` hint. Enter there prints `Open session unavailable: …`, and `q` exits `0`.
  - Agent check: NOT RUN. Needs eyes. `inventory_says_once_that_sessions_are_unavailable_and_enter_repeats_it`, `inventory_s_menu_enter_shows_an_open_session_and_escapes_its_label` and `inventory_without_a_session_section_shows_and_asks_nothing_about_sessions` pin the text against the fake.

- [ ] In the first pane, run `session_tui`, select `remote` and press `w`, then `c`. Type `desk` and press Enter. Expect the plan with `session  remote · Desk`, the line `[x] Open session` above `Create worktree`, and the hint row `j/k select · s session · Enter choose · Esc back`. Press Enter. Expect Git's output, then the inventory closes and the shell's last two lines read `Created worktree ~/repos/remote.worktrees/desk on new branch desk` and `Opened session remote · Desk`. `echo $?` prints `0`, and Rex comes to the front on a new session `remote · Desk`.
  - Agent check: NOT RUN. Moves the Rex view. `inventory_e2e::inventory_worktree_popup_opens_the_session_of_a_worktree_it_creates` passes against a fake `rex`.

- [ ] Go back to the first pane, run `session_tui` and press `w` on `remote`. Expect `●` before the primary row and before `desk`, none before `spike`, and `Enter session` in the hint row. Select `desk` and press `d`. Expect `Delete · desk` with `[x] Worktree` and `[ ] Close session`, and the hint row `Space tick · Enter delete · Esc cancel`. Press `j`, Space, then Enter. Expect `Removed worktree ~/repos/remote.worktrees/desk · branch desk kept · Closed session remote · Desk` in the status line, the inventory still open, and no `remote · Desk` session in Rex.
  - Agent check: NOT RUN. Needs the real Rex. `inventory_worktree_popup_closes_a_session_only_when_ticked_and_after_the_removal` passes against the fake; its log shows no destroy for the cleared tick and one destroy after the ticked removal.

- [ ] Create the worktree `inside` from the popup as you created `desk`, so Rex shows the session `remote · Inside`. In a pane of that session, set `SANDBOX=…` and `BIN=…`, define `session_tui` as above, run it and press `w` on `remote`. Select `inside`, press `d`, then `j`, Space and Enter. Expect the session to close with the inventory in it. From the first pane, `session_lager session list` prints no `remote · Inside` line, and `session_lager worktree list "$PRIMARY"` has no `inside` row.
  - Agent check: NOT RUN. Closes the session the inventory runs in. The record is saved before Rex is asked to close, as `close_ends_the_session_and_forgets_it` shows for the command.

- [ ] Look at the Worktrees popup with sessions at 132×32 and at 80×24, each in a dark theme, a light theme and with `NO_COLOR=1`, and compare it with the canvas boards: the list with KeysWorktrees and the Delete popup of a worktree with KeysDeleteWorktree. For a blocked removal, run `session_lager worktree add "$PRIMARY" held </dev/null` and `session_lager session create "$PRIMARY.worktrees/held"`, lock it with `git -C "$PRIMARY" worktree lock --reason "in review" "$PRIMARY.worktrees/held"`, and press `d` on `held`: expect `Remove worktree / blocked` with `session  remote · Held · open` above `blocked  worktree is locked: in review`. Esc leaves the session running. Afterwards run `git -C "$PRIMARY" worktree unlock "$PRIMARY.worktrees/held"` and `session_lager worktree remove "$PRIMARY.worktrees/held" --yes --close-session`.
  - Agent check: NOT RUN. Needs eyes. `inventory_worktree_popup_keeps_the_session_of_a_blocked_worktree_open` pins the blocker view and the summary without a session line against the fake.

- [ ] Clean up if a step failed before the close: `session_lager session close "$PRIMARY"`. Expect `Closed session remote` or `No session for …`, and no `remote` session left in Rex. If the `topic` worktree is still there, run `session_lager worktree remove "$PRIMARY.worktrees/topic" --yes --force --close-session`.
  - Agent check: NOT RUN — needs the real Rex.

## Lean popups

These steps use the sandbox from the journeys above and the stub `gh` from Remote discovery. The stub answers every call, so nothing reaches GitHub, and every GitHub step ends with Esc.

```sh
cat > "$SANDBOX/github.toml" <<'TOML'
root = "repos"

[providers."github.com"]
preset = "github"
remote_actions = ["create", "rename", "archive", "visibility", "delete"]

[[repositories]]
url = "github.com/org/*"
TOML
github_lager() { PATH="$SANDBOX/tools:$PATH" lager --config "$SANDBOX/github.toml" "$@"; }
```

- [ ] Run `lager tui` at 132×32 and again at 80×24. Open each popup and compare it with its board on the canvas: Ctrl+p with KeysPalette, `?` with KeysHelp, `a` with KeysAddReference, `w` on `remote` with KeysWorktrees, `t` with KeysToggle, `y` with KeysYank, and Batch with the outcome of `R` on `remote` with KeysBatchOutcome. If the batch unregistered it, press `R` on `remote` again afterwards. In `remote_lager tui --remote`, compare `r` on a candidate with KeysRemote. Each popup shows a title, its table or list and one row of key hints inside its frame, with no sentence that explains the interface. The bar at the bottom of the screen stays empty, and the status line above it shows the state, such as `No active operation`. Where the 80-column popup cuts its hint row, the keys that act come first.
  - Agent check: NOT RUN. Needs eyes. `inventory_palette_holds_its_entries_and_one_hint_row_over_an_empty_hint_bar`, `inventory_help_follows_its_board_with_one_hint_row_over_an_empty_hint_bar`, `inventory_add_follows_its_boards_with_one_hint_row_over_an_empty_hint_bar` and `inventory_palette_retries_only_the_failed_provider` pin the text, the hint rows and the empty bar. The sandbox records no problem, so the Problems board is checked by `inventory_session_problems_list_every_failure_behind_exit_one` only. The quit prompt of a running batch is checked only by the held-batch PTY tests.

- [ ] Run `printf 'draft\n' > "$SANDBOX/home/repos/remote/notes.txt"`, then `lager tui`. Select `remote` and press `d`. Compare the Delete popup with KeysDeleteCloned at both sizes: `Delete · remote`, the hint row `Space tick · Enter delete · Esc cancel`, and once the checkout is ticked, its losses with `[ ] Accept losing`. Press Esc and expect `Delete cancelled · nothing changed`. Delete `notes.txt` afterwards.
  - Agent check: NOT RUN. Needs eyes. `inventory_removal_confirmation_lists_clean_loss_and_blocked_targets_and_cancelling_changes_nothing` and `inventory_removal_confirmation_at_80_by_24_shows_every_loss_before_it_arms` pin the text.

- [ ] Run `github_lager tui --remote` and wait for `github.com: ready`. Select the `org/catalog` row, press `r` and compare with KeysRemote. Choose Move and compare the form, then press Esc. Press Ctrl+p, choose Delete everywhere… and compare with KeysDeleteRemote: expect `deleted permanently, with issues, pull requests and releases` and `Type org/catalog to confirm`. Type part of the name and press Enter; expect `! Delete: the typed name does not match yet`. Press Esc. Never type the full name. Press `c`, compare Create repository with KeysCreateRemote. Tab to Template and type `org/starter`; compare with KeysCreateTemplate. Shift+Tab back to Remote, press Space and compare with KeysCreateLocal, then press Esc. Repeat at the other size.
  - Agent check: NOT RUN. Needs eyes. `inventory_delete_stays_disabled_until_the_typed_name_matches`, `inventory_rename_form_holds_one_hint_row_over_an_empty_hint_bar_and_refuses_a_bad_name`, `inventory_c_creates_a_github_repository_and_clones_it_into_a_new_row`, `inventory_c_template_disables_readme_gitignore_and_license` and `inventory_c_creates_a_local_only_repository_without_a_provider` pin the text against a fake `gh`.

For the `create` command, a second stub `gh` logs its arguments and finds no repository, so `create` may go ahead. It is a script of its own, because the first stub answers every call with a catalog.

```sh
mkdir -p "$SANDBOX/create-tools"
cat > "$SANDBOX/create-tools/gh" <<'SH'
#!/bin/sh
printf '%s\n' "$*" >> "$GH_LOG"
if [ "$1 $2" = "repo view" ]; then
  echo "GraphQL: Could not resolve to a Repository with the name '$3'. (repository)" >&2
  exit 1
fi
SH
chmod +x "$SANDBOX/create-tools/gh"
```

- [ ] Run `PATH="$SANDBOX/create-tools:$PATH" GH_LOG="$SANDBOX/gh.log" lager --config "$SANDBOX/github.toml" create org/new --readme --no-clone --no-register`. Expect exit 0, `org/new: created` on stdout, a last line `repo create org/new --private --add-readme` in `$SANDBOX/gh.log`, and no `repos/org/new` folder. Run `lager --config "$SANDBOX/github.toml" create org/new --local`: expect `org/new: created` followed by the path of a fresh repository under the root, and no new line in `gh.log`.
  - Agent check: PASS on 2026-12-07 with this stub and config in a scratch HOME: exit 0, `org/new: created`, the log ended on `repo create org/new --private --add-readme`, no folder. `create_passes_readme_gitignore_and_license_to_gh_as_single_arguments`, the `create_no_clone_*` tests and `create_local_runs_git_init_at_the_checkout_path_without_a_provider_or_gh` pin the arguments, the message and the local form against the fake `gh`.

## Important edge cases

- [ ] In the sandbox, run `lager init </dev/null`; expect usage exit 2 without a prompt. Create a dangling link using `ln -s missing.toml "$SANDBOX/dangling.toml"` and run `lager --config "$SANDBOX/dangling.toml" init --root another --create-root --no-github </dev/null`; expect exit 1, the link unchanged, no target file and no `another` root.
  - Agent check: PASS — `config_e2e::non_tty_init_requires_each_omitted_choice_without_prompting` and `init_refuses_dangling_config_symlink_without_creating_target_or_root`.

- [ ] Verify precedence using the commands below; expect `org/explicit`, then `org/environment`, then `org/home`, respectively.
  - Agent check: PASS — `config_e2e::config_precedence_is_explicit_then_environment_then_home_default`.

```sh
mkdir -p "$SANDBOX/home/.config/lager"
printf "root = 'repos'\n[[repositories]]\nurl = 'org/home'\n" \
  > "$SANDBOX/home/.config/lager/config.toml"
printf "root = 'repos'\n[[repositories]]\nurl = 'org/environment'\n" \
  > "$SANDBOX/environment.toml"
printf "root = 'repos'\n[[repositories]]\nurl = 'org/explicit'\n" \
  > "$SANDBOX/explicit.toml"
env HOME="$SANDBOX/home" LAGER_CONFIG="$SANDBOX/environment.toml" \
  "$BIN" --config "$SANDBOX/explicit.toml" list
env HOME="$SANDBOX/home" LAGER_CONFIG="$SANDBOX/environment.toml" "$BIN" list
env -u LAGER_CONFIG HOME="$SANDBOX/home" "$BIN" list
```

- [ ] Create a dependent checkout with `fixture_git -C "$SANDBOX/home/repos/remote" worktree add --detach "$SANDBOX/dependent"`; run `lager remove "$REF" --yes --force --unregister </dev/null`. Expect exit 1, a dependent-worktree diagnostic, both checkouts and the declaration intact. Remove only the disposable dependent using `fixture_git -C "$SANDBOX/home/repos/remote" worktree remove "$SANDBOX/dependent"` before continuing.
  - Agent check: PASS — `repository_removal_e2e` covers live/external/locked/stale/malformed/unreadable dependent metadata and final revalidation.

- [ ] If `fzf` is installed, run `lager remove --keep-registered --yes --force </dev/null` and select the sandbox `remote` row. Expect exactly that checkout to disappear, its declaration retained, and `lager ensure` to recreate it. If a selected path disappears while the picker is open, expect failure rather than fallback deletion or unregister.
  - Agent check: PASS — captured fake-fzf tests prove safe exact-candidate mapping; `vanished_exact_picker_checkout_never_falls_back_or_unregisters_same_origin` preserves the other clone and config.

## UX and terminal-safety pass

Create a separate display-only config; do not clone from this fixture:

```sh
cat > "$SANDBOX/display.toml" <<'TOML'
root = "repos\n\r\t\u001b\u007f\u0085end"
"future\n\u001b" = true
[[repositories]]
url = "org/repo"
TOML
```

- [ ] Run `lager --config "$SANDBOX/display.toml" status`; expect exit 0, a header, one repository row, no raw tab, one warning line, and one note line for the root, which does not exist yet. The field text shows `\n`, `\r`, `\t`, `\x1b`, `\x7f`, `\x85`; no cursor movement, terminal title change, or injected row. Run with `--json`; a JSON parser must recover the original control characters in the destination, not the human escape notation.
  - Agent check: PASS — `terminal_output_e2e::human_rows_and_unknown_keys_escape_controls_while_json_preserves_values` ran on 2026-11-13 (macOS ARM64) and covers every C0/C1/DEL value, all three unknown-key warning levels, exact line counts, and raw JSON field values.

- [ ] In a real terminal, run `lager --config "$SANDBOX/prompt.toml" init`; press Enter for the default root and answer no to root creation and GitHub setup. Expect readable prompts, normal keyboard control, and the stored root `repos`. Cancel a new registration prompt with Ctrl-C; check the terminal still accepts normal input.
  - Agent check: PASS — safe input/default and confirmation PTY tests, registration prompt cancellation, and the full local suite pass; real-terminal acceptance remains for the tester.

- [ ] Edit the display fixture root to `"repos\\x1bend"` and list again; expect `repos\\x1bend` visibly distinct from a real ESC rendered as `\x1b`. Confirm long escaped labels remain understandable in your terminal.
  - Agent check: PASS — `literal_escape_notation_cannot_collide_with_an_exact_path_control` selects the intended unchanged candidate; terminal layout/accessibility still needs human judgment.

## Regression smoke test

- [ ] Register `https://github.com/org/transport` without cloning, then inspect `lager status --json`; expect HTTPS retained verbatim. Try both `https://token@github.com/org/rejected` and `https:///token@github.com/org/rejected`; expect redacted errors without persisting or echoing the token. Unregister `org/transport` afterward.
  - Agent check: PASS — `references_e2e` covers transport retention, actual clone argv, credential rejection before effects, and malformed loaded configuration.

- [ ] Create a separate config with `printf '# fixture\nroot = 42\n' > "$SANDBOX/invalid.toml"` and run `lager --config "$SANDBOX/invalid.toml" list --json`; expect exit 1, empty stdout, and a line-2 error location on stderr without the source value.
  - Agent check: PASS — `config_e2e::invalid_toml_reports_a_location_without_exposing_values` covers syntax/type errors, locations, and secret redaction.

- [ ] For an ordinary non-root user, repeat a removal with unreadable Git worktree metadata only in a disposable checkout; expect failure, no deleted checkout, and no removed declaration. Restore permissions before cleaning up.
  - Agent check: PASS — `repository_removal_e2e::unreadable_worktree_metadata_fails_closed` verified a genuine permission-denied probe on macOS.

Provider acceptance uses isolated loopback HTTP fixtures, not live accounts:
`providers_e2e::cloud_bearer_and_basic_environment_credentials_succeed_without_persistence`
passed for both auth modes and subsequent config mutation; existing Data Center
auth/pagination tests passed. No real provider credentials were supplied or saved.

## Exploratory prompts

- [ ] Try empty, repeated, and long declarations in a new sandbox config; compare human rows with JSON, cancel pickers, and retry failed registration. Expect no silent partial registration, extra terminal rows, or execution values reconstructed from display labels.
  - Agent check: PASS — registration, picker duplicate/collision, raw JSON, unknown-key preservation, and provider partial-success tests cover the underlying contracts; free exploration not run.

- [ ] Repeat this checklist on Linux with an existing toolchain and an ordinary user; verify child-status cancellation as well as normal native terminal behavior. Do not infer Linux success or custom signal-restoration guarantees from macOS results.
  - Agent check: NOT RUN — no Linux runner available; no targets, services, or toolchains installed.

## Defect log

| Severity | Steps | Expected / actual | Environment | Evidence |
| --- | --- | --- | --- | --- |
| Deferred scope | PID-directed signals and universal terminal restoration | Native ownership retained; no custom supervision guarantee | Unix | See the exit-code reference |
| Coverage gap | Linux checklist | Cross-platform proof / unavailable locally | Linux | Pending CI or human run |
| [fill in] | Exact commands and fixture | Expected versus actual | OS, terminal, binary version | Redacted transcript / config |

## Sign-off

- Decision: local automated gates passed; **pending** human acceptance and Linux validation.
- Known limitations: broader process/signal supervision is deferred. This
  checklist claims no completion until the human run and Linux validation pass.
- Tester/date: [fill in].
- Preserve this sandbox while reporting defects. It contains disposable data;
  delete it manually only after confirming the printed path and finishing review.

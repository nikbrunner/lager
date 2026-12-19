# Lager

Lager is a stable Rust CLI and library for declarative local Git repositories.

- Keep domain and application services independent of terminal UI and subprocess details.
- Keep CLI and TUI adapters on the same application services. Every inventory action is a CLI command first, and its popup offers the command's flags (ADR 0002).
- Use native Git and shell processes where the product contract requires native output.
- Persist portable TOML through the symlink-aware config store; never persist machine-specific absolute paths.
- Keep Git, filesystem, providers and config storage behind explicit boundaries. Add no generic plugin or workflow framework, and keep the public Rust library contract.
- Configure one terminal host at a time and keep its adapter small enough that another host needs no change elsewhere.
- Pass paths and references as process arguments, and quote intentional shell substitutions. Hooks are trusted executable configuration; discovery never runs repository-supplied code. Escape external text against terminal control sequences and store no credentials.
- Test user-visible flows through the real binary, a real terminal (a PTY for the TUI) and real Git repositories. Worktrees and removal run on real temporary repositories. Test plain logic (parsing, formatting, state changes) in unit tests in `src/` (ADR 0004). Use isolated HOME and config roots, state-based waits and retained failure diagnostics.
- Fake tools in tests go through the `tests/support` stubs (`write_stub`, `make_stub`), since a newly written executable is slow on its first run on macOS.
- The whole pre-push (clippy and tests) after a source change stays under 3 minutes on the reference machine (`docs/contributing/test-suite.md`), measured with `scripts/measure-push.sh`. A test over 10 s, which nextest flags as SLOW, needs a stated reason or a fix.
- A claim about the inventory's performance needs a measured comparison from `scripts/inventory-performance.py`, and a change of target needs review.
- A user-visible change updates the help text and the matching `docs/reference` page in the same change.

## Agent skills

### Issue tracker

Track issues and specs in GitHub Issues. Before issue operations, read `docs/agents/issue-tracker.md`.

### Triage labels

Use the five canonical triage labels. Before triaging, read `docs/agents/triage-labels.md`.

### Domain docs

Use a single-context layout. Before exploring the codebase, read `docs/agents/domain.md`. A decision that settles a design question gets an ADR in `docs/adr/`.

### Design canvas

The Design canvas "Lager" is the working space for all design work: https://claude.ai/artifact/VqhtkQHMxKMFd6T2hN8X9p. Before drawing or changing a screen, a layout or UI wording, read `docs/agents/design-canvas.md`.

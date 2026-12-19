# Troubleshooting

**`fzf` is missing.** Supply repository arguments to avoid interactive selection, or install `fzf` and retry the no-argument command.

**GitHub discovery fails.** Install `gh`, run `gh auth login`, and verify the configured host is `github.com`.

**A wildcard cannot expand.** Check its provider entry, API URL, credentials, and `--include-archived` choice. Explicit repository commands do not require provider access.

**A destination is a conflict or unknown.** `status` reports `conflict` when another repository's checkout sits at a declared destination and `unknown` when something else does. Lager will not overwrite a non-matching directory or Git origin; inspect it and choose a different declaration/root.

**Removal is refused with `unsafe local state`.** Lager removes a checkout without `--force` only when it can show that nothing is lost, and it names each part it cannot show. `worktree remove` applies the same rule and lists what it found under `losses`. Push or delete what a `commits not on any remote` warning lists, finish or drop a named operation with a command in its brackets, and look at the entries an `unknown entries in` warning names before deciding; the [CLI reference](reference/cli.md#what-remove-proves) explains every warning. Ignored files alone need no `--force`. `--force` accepts exactly the other named warnings. It does not bypass root, symlink, repository-shape, or origin checks.

**A script gets unexpected stdout.** Use `status --json` for machine output. Human summaries and native Git/hook streams are intentionally separate from the JSON contract.

**On macOS, a push or test run hangs for minutes.** If `syspolicyd` and `XprotectService` take the CPU during the wait, check `target/debug/deps`: it can hold hundreds of thousands of `.o` files. Builds with debug info leave them, and a folder that large can slow the first launch of each new test binary. Count them with `find target/debug/deps -name '*.o' | wc -l`, and run `cargo clean`, which deletes the whole `target/`. The test profile builds without debug info, so test builds do not refill the folder. A plain `cargo build` still adds about 260 object files per rebuild, so clean now and then. `CARGO_PROFILE_TEST_DEBUG=2` builds tests with debug info to debug a test. That adds about 3,200 object files per test rebuild, so run `cargo clean` when you are done. The [test suite reference](reference/test-suite.md) has the measured cost of a push.

**The inventory is empty and says the root does not exist yet.** The configured `root` names a directory that is not there. Check it for a typo, or create it; `status` and `tui` report it as a note and exit `0` until then.

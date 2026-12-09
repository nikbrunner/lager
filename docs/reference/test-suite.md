# Test suite cost

This page records what the pre-push hook runs, the time budget for it, how to measure it and what it measured. [ADR 0004](../adr/0004-tests-by-layer-with-a-time-budget.md) decides the budget and where tests live.

## What pre-push runs

`lefthook.yml` runs two commands on `git push`, and its output streams while they run:

```sh
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo nextest run --locked --all-targets
```

CI runs the same checks. nextest prints one line per finished test, and a test that runs past 10 s shows as SLOW (`.config/nextest.toml`).

## Reference machine

The budget and every result below refer to one machine: an Apple M5 Pro with 18 cores.

## Budget

- The whole pre-push after a source change stays under 3 minutes on the reference machine.
- A single test over 10 s has its reason written down or is fixed.

The push is measured on a warm checkout after touching `src/lib.rs`, which is what an ordinary push pays. A cold worktree build is measured beside it.

## Measure it

`scripts/measure-push.sh` touches `src/lib.rs` and times `lefthook run pre-push` once per sample, with the load average before and after. It needs `python3` for the timestamps.

```sh
sh scripts/measure-push.sh <checkout> <label> <samples> [<results-dir>]
```

Results go to `<results-dir>/push-timings.tsv` and the logs to `<results-dir>/logs`. Without a directory they go to `${XDG_CACHE_HOME:-~/.cache}/lager/push-timings`. Set `CARGO_TARGET_DIR` to a fresh directory for a cold sample, and keep other cargo work off the machine while it runs.

The clippy and test times in the results come from the `summary:` block that lefthook prints at the end of each log.

## Results

Every series used a fresh `CARGO_TARGET_DIR`. A first push builds the dependencies and is the cold row. Warm samples follow it, each after touching `src/lib.rs`, with a two-minute pause between samples. The load average before each run differs between series, so compare the ranges.

| Commit | Date | Run | Load before | Wall | Clippy | Test step |
| --- | --- | --- | --- | --- | --- | --- |
| `27c858e` | 2026-12-08 | cold | 8.7 | 152 s | 17 s | 135 s |
| `27c858e` | 2026-12-08 | cold, another fresh target | 5.9 | 187 s | not recorded | not recorded |
| `27c858e` | 2026-12-08 | warm 1 | 16.8 | 144 s | 3.4 s | 140 s |
| `27c858e` | 2026-12-08 | warm 2 | 17.5 | 124 s | 1.9 s | 122 s |
| `27c858e` | 2026-12-08 | warm 3 | 9.3 | 121 s | 1.8 s | 119 s |
| `f99611f` | 2026-12-09 | cold | 2.0 | 92 s | 17.1 s | 74.9 s |
| `f99611f` | 2026-12-09 | warm 1 | 3.0 | 52 s | 1.5 s | 50.6 s |
| `f99611f` | 2026-12-09 | warm 2 | 7.6 | 59 s | 1.7 s | 56.7 s |
| `f99611f` | 2026-12-09 | warm 3 | 7.4 | 60 s | 1.7 s | 58.0 s |

A warm push takes 121 to 144 s at `27c858e` and 52 to 60 s at `f99611f`. The numbers date from those two commits. Under full parallelism 4 to 6 tests still pass 10 s from contention. With 6 test threads only `version_e2e::version_changes_after_an_empty_commit` does.

A long-used checkout is slower. At `27c858e` on 2026-12-08, one held 60 GB in `target/`, and `target/debug/deps` held 908,543 files, 906,287 of them `.o` files. Three warm pushes took 928 to 1,912 s at load 5.2 to 11.6. Each test binary waited 20 to 30 s before its first test. A [troubleshooting entry](../troubleshooting.md) covers this case.

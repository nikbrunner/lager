# Test suite cost

This page records what the pre-push hook runs, the time budget for it, how to measure it and what it measured. [ADR 0004](../adr/0004-tests-by-layer-with-a-time-budget.md) decides the budget and where tests live.

## What pre-push runs

`lefthook.yml` runs two commands on `git push`, and its output streams while they run:

```sh
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo nextest run --locked --all-targets --show-progress only
```

CI runs both checks on Linux, together with `cargo fmt --check`. In a terminal, nextest shows a progress bar with the tests that are running and prints only slow and failing tests; a test that runs past 10 s shows as SLOW (`.config/nextest.toml`). Without a terminal, as in CI, it prints one line per finished test.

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

Every series used a fresh `CARGO_TARGET_DIR`. A first push builds the dependencies and is the cold row. Warm samples follow it, each after touching `src/lib.rs`.

At `27c858e`, the warm samples ran back to back. Each started as the previous one ended, so the load before the first two (16.8 and 17.5) is partly their own. At `f99611f`, the warm samples started two minutes apart, each under a load of 8 or less. The two series are not like for like, though the gap between them is large.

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

A warm push takes 121 to 144 s at `27c858e` and 52 to 60 s at `f99611f`. The numbers date from those two commits. Under full parallelism 4 to 6 tests still pass 10 s from contention. With 6 test threads only `version_e2e::version_names_the_release_tag_an_untagged_commit_and_a_checkout_without_git` does.

A long-used checkout is slower. At `27c858e` on 2026-12-08, one held 60 GB in `target/`, and `target/debug/deps` held 908,543 files, 906,287 of them `.o` files. Three warm pushes took 928 to 1,912 s at load 5.2 to 11.6. Each test binary waited 20 to 30 s before its first test. [When a push hangs](#when-a-push-hangs) has the way out.

## When a push hangs

On macOS, a push or test run can hang for minutes while `syspolicyd` and `XprotectService` take the CPU. Count the object files:

```sh
find target/debug/deps -name '*.o' | wc -l
```

With hundreds of thousands of them, run `cargo clean`, which deletes the whole `target/`. Test builds do not refill the folder. A plain `cargo build` and a test build with `CARGO_PROFILE_TEST_DEBUG=2` do, so clean now and then.

## Build profile

`Cargo.toml` sets `debug = false` in `[profile.test]`. Debug info leaves about 3,200 object files per test rebuild in `target/debug/deps`. A folder that large can slow the first launch of each new test binary on macOS. Without debug info a test rebuild adds none.

The profile covers everything `cargo test` and nextest build, including the lager binary the end-to-end tests start. Backtrace frames in tests carry no `at file:line` line, and lldb has no source-level view of them. `CARGO_PROFILE_TEST_DEBUG=2 cargo nextest run` builds tests with debug info for debugging a test. Plain `cargo build` keeps its debug info and adds about 260 object files per rebuild.

These settings were measured and are not in the profile. Timings carry about 10 s of noise from load.

- `incremental = false` bounds the object files at 543 and doubles the rebuild time.
- `split-debuginfo = "packed"` leaves no object files, and a push takes 7 to 10 s longer.
- `debug = "line-tables-only"` alone leaves the object files as they are.
- Dependency `opt-level = 3` gains nothing on a slow test (0.10 s with and without). The cold build grows from 27.7 s to 35.7 s.
- `opt-level = 2` for the test profile slows a full run from 80.9 s to 94.7 s wall. User plus sys time rises from 248.3 s to 270.6 s, and the cold build takes 57 s longer.

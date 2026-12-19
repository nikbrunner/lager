# Inventory performance

This page records the inventory's responsiveness: process start to first usable frame (target p95 ≤250 ms), to the full row set and to source completion, and input latency while a refresh or a slow provider is loading (target p95 ≤50 ms), against fixtures of 100 and 1,000 repositories. Each startup condition has at least 20 runs and each interactive condition at least 100 events. Each p95 is nearest-rank. A target that misses is recorded as measured. A performance claim needs a measured comparison, and a change of target needs review.

## Results

Measured 2026-12-03 on an Apple M5 Pro (18 cores, 48 GB), macOS 26.4.1 (25E253), Python 3.9.6, release build of commit `24a28b7`. The machine was in ordinary use: load average 2.8 at the start of the run and 4.1 at its end. One run of the script covers every row, delayed-provider rows included, with `lager ls` at 3 runs per size instead of 20.

| Condition | Samples | 100 repos p95 | 1,000 repos p95 | Target | Result |
| --- | --- | --- | --- | --- | --- |
| First usable frame, cold | 20 runs | 12.9 ms | 39.0 ms | ≤250 ms | pass |
| First usable frame, warm | 20 runs | 13.2 ms | 43.1 ms | ≤250 ms | pass |
| First usable frame, cached | 20 runs | 11.6 ms | 39.0 ms | ≤250 ms | pass |
| Full row set, cold | 20 runs | 680.8 ms | 6,120.1 ms | none | recorded |
| Full row set, warm | 20 runs | 678.7 ms | 6,155.7 ms | none | recorded |
| Full row set, cached | 20 runs | 11.6 ms | 39.0 ms | none | recorded |
| Source completion, cold | 20 runs | 855.4 ms | 7,959.5 ms | none | recorded |
| Source completion, warm | 20 runs | 860.1 ms | 7,995.0 ms | none | recorded |
| Source completion, cached | 20 runs | 853.6 ms | 8,417.2 ms | none | recorded |
| Search key during local refresh | 100 keys | 1.3 ms | 18.0 ms | ≤50 ms | pass |
| Search key during delayed provider | 100 keys | 0.8 ms | 4.3 ms | ≤50 ms | pass |
| Row navigation during local refresh | 100 keys | 3.0 ms | 31.2 ms | ≤50 ms | pass |
| Row navigation during delayed provider | 100 keys | 0.7 ms | 4.3 ms | ≤50 ms | pass |
| `lager ls`, whole process | 3 runs | 30,841.1 ms | 37,917.0 ms | none | recorded |

In every cached launch, 20 of 20 at both sizes, the first usable frame already holds the full row set. At 1,000 repositories the cached full row set is 39.0 ms, against 6,120.1 ms for the cold full row set and 7,959.5 ms for cold source completion. The 2026-11-14 measurement of commit `4c94544` has no full row set row; its cold source completion at 1,000 repositories is 7,987.3 ms. The cache does not speed up source completion, since the scan and every Git observation still run. The cached medians are 847.4 ms and 7,950.4 ms, against 845.5 ms and 7,908.9 ms cold. At 1,000 repositories the cached p95 is 458 ms higher than the cold one; the slowest warm launch, at 8,414.4 ms, shows a similar tail.

Medians at 1,000 repositories: 5.7 ms for search and 18.1 ms for navigation during a refresh, 3.6 ms and 3.6 ms while only the provider loads. Input slows while local observations arrive, not while a provider loads. Navigation during a refresh varies between runs: in four interleaved runs on one 1,000-repository fixture, its p95 is 25.6 and 26.6 ms with the kept inventory saved after every scan (194 KB), and 26.2 and 25.7 ms with the save left out (commit `925ec0e`). Search p95 is 18.4 and 18.2 ms against 18.8 and 18.8 ms. The save adds no measurable input latency.

`lager ls` exits `1` on both fixtures because the unreadable checkouts are scan problems. Before printing, it looks up each missing declaration through `gh repo view`, one after another under one 30-second bound. The stub holds every call for 20 seconds, so its time is that bound plus the scan, not Lager's own work. That is why it has 3 runs per size.

## Fixtures

The fixture holds 100 or 1,000 declared and unregistered entries in the shares below. Each conflicting checkout also shows as a row of its own identity beside the declaration it blocks, so the inventory has 105 or 1,050 rows.

| Kind | Share | How it is built |
| --- | --- | --- |
| Declared, clean | 50% | Explicit declaration and a checkout at its destination |
| Declared, dirty | 10% | As above, with a modified tracked file |
| Declared, missing | 10% | Explicit declaration, no checkout |
| Unregistered | 20% | Checkout with an origin and no declaration |
| Conflicting | 5% | Declared destination holding a checkout of another identity |
| Unreadable | 5% | Declared destination holding a checkout with mode `000` |

Every checkout is a copy of one single-commit repository with its own `origin`. The configuration declares a `github.com` provider. Its `gh` is a stub that answers with an empty catalog after 20 seconds, longer than any delayed-provider measurement. Every other `gh` call, such as the lookup of a missing declaration, waits the same 20 seconds.

## Method

```sh
cargo build --release --locked
python3 scripts/inventory-performance.py
```

The script takes `--sizes`, `--runs`, `--events`, `--binary`, `--provider-only`, which measures the delayed-provider rows alone, and `--worktrees N`, which gives every tenth clean checkout `N` linked worktrees, and prints JSON. For each size it builds the fixture in a fresh temporary directory with its own HOME, configuration, `LAGER_CACHE_DIR`, a PATH of stub `gh`, `pbcopy` and `open` before the system tools, Git's global and system configuration off, and dead HTTP proxies. It never reads the real HOME and removes the directory afterwards.

Every measurement runs `lager tui` on a pseudo-terminal of 132×32 that is its controlling terminal, reads the output as it arrives and keeps a screen model of it.

- **First usable frame:** from just before the process is spawned to the read after which the header shows `NORMAL ·`, which the table frame draws and the loading frame does not.
- **Full row set:** from the same start to the read after which the header's `N rows` last changes before source completion, so the table shows every row it holds at completion. When the count never changes, the full row set is the first usable frame.
- **Source completion:** from the same start to the read after which the source line reads `Local + registrations` or `Local: incomplete` without `scanning` and without a `pending` count.
- **Cold, warm and cached:** the OS disk caches are never flushed. Cold and warm launches start without Lager's cached inventory, since the script deletes `LAGER_CACHE_DIR` before each one. The cold series starts right after the fixture is built. The warm series follows three discarded launches that warm the OS caches. The cached series follows one discarded launch that completes its scan and keeps the inventory, and every measured launch starts from the inventory the launch before it kept. The script stops when a cached launch finds no kept inventory, and it counts the launches whose first usable frame already holds the full row set. The interactive launches, delayed-provider ones included, start without the cached inventory.
- **Search:** `/` opens search, then `z` and Backspace alternate; each key is timed from the write to the read after which the search row shows the new query.
- **Navigation:** `j` and `k` alternate; each key is timed from the write to the read after which another row is highlighted.
- **During local refresh:** after the first scan completes, `Ctrl+r` starts a refresh, ten keys follow, and the cycle repeats. Only keys sent while the source line shows `scanning` or `pending` count, until 100 have.
- **During delayed provider:** `tui --remote` starts, and keys are sent once the local scan and every Git observation have finished while the source line still shows `github.com: loading`.
- **`lager ls`:** wall time of the whole process, output captured.

The measured time includes the reading side's own processing, so each figure is an upper bound for Lager.

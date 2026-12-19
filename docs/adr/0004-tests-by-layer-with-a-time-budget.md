# 4. Tests by layer, with a time budget

- Status: Accepted
- Date: 2026-12-09

## Context

This record decides where a test lives and what the suite may cost. The earlier rule kept every test at the binary boundary: the TUI through a real PTY, worktrees and removal on real temporary Git repositories. It set no limit on what that costs.

Applied to every test, the rule produced a suite of 933 tests that adds up to about 1,270 seconds of summed test time per run. On the [reference machine](../contributing/test-suite.md#reference-machine), a push after a source change took 121 to 144 s in a fresh target directory. In a long-used checkout it took 928 to 1,912 s. [Issue #45](https://github.com/nikbrunner/lager/issues/45) brings the existing tests in line with this record.

The measured causes were these:

- A new executable file queues machine-wide on its first run on macOS, about 0.3 s each under parallel tests. Every test that wrote a fresh fake tool paid it, 2 to 3 s per test under load.
- Debug info left hundreds of thousands of `.o` files in `target/debug/deps`, 906,287 in one checkout. The first launch of a test binary took 25.7 s there and 0.31 s from an empty folder. Over the 26 test binaries of one push that is about 10 minutes.
- Two tests clone the repository and run `cargo build` inside, 16 to 24 s each.

The first two causes are fixed in the suite: stubs share one runner, and the test profile builds without debug info. The rule decides how the suite stays small.

## Options

- **Strict, no budget.** Every test goes through the real binary, a real terminal and real Git repositories. Nothing bounds the cost.
- **Strict, plus a budget.** The same rule, with a limit on the push and on a single test.
- **User flows through the binary, logic below it, plus a budget.** Flows a person or script sees go through the real binary. Plain logic goes into unit tests in `src/`. The same limits apply.

## Decision

User flows go through the real binary, plain logic is tested in `src/`, and the push has a time budget.

- User-visible flows are tested through the real binary, a real terminal and real Git repositories. Plain logic (parsing, formatting, state changes) is tested in unit tests in `src/`.
- The whole pre-push (clippy and tests) after a source change stays under 3 minutes on the reference machine. A test over 10 s needs a stated reason or a fix.
- Strict with no budget loses because nothing in the rule bounded the cost.
- Strict with a budget loses because it limits the cost and keeps paying a process for every logic check. A slow test becomes a speed-up problem, where the first question is whether it belongs at that layer.
- The 3 minutes are measured on a warm checkout after touching `src/lib.rs`, which is what an ordinary push pays. A cold worktree build is measured and recorded beside it.
- The 10 s threshold is nextest's slow-test timeout, so every run shows a test over budget as SLOW.

## Consequences

- A flow is what a person or script sees: output, exit status, screens, and the files and refs a command changes. Every user-visible behavior keeps at least one test through the real binary.
- Parsing and formatting prove no more through a process, a PTY and a Git repository than in a unit test, which starts no process. A test for plain logic is a unit test in `src/`. A test that exercises logic through the binary moves there unless it is the one test of a user-visible behavior.
- A test that stays over 10 s has its reason written down where the test is.
- Fake tools go through the `tests/support` stubs, so a test never waits on the first run of a fresh executable.
- The [test suite reference](../contributing/test-suite.md) records the measured cost of a push and how to measure it.
- Enforced by: `scripts/measure-push.sh` measures the push. Nextest flags a test over 10 s as SLOW. Review catches a push over 3 minutes and a test at the wrong layer.

# 3. A confirmed GitHub action finishes

- Status: Accepted
- Date: 2026-12-08

## Context

An action in the inventory can change two places in a row: GitHub first, then the local checkout and the declaration. A delete deletes the repository on GitHub, removes the checkout and unregisters it. A rename renames on GitHub, sets origin, moves the checkout and renames the declaration. Stopping between the GitHub step and the local steps leaves a checkout and a declaration that point at a repository that is gone or renamed. A `gh` call reports no progress, and once it runs, GitHub may already have made the change, whatever lager does to the process.

A batch is different: it stops cleanly before its next target, since each target is whole on its own. Deleting a remote branch is a single push that may already have reached the remote.

This record decides what Esc and Ctrl-C do while such an action runs in the Job popup.

## Options

- **Cancel at any time.** Esc kills the running `gh` or Git call and skips the remaining steps.
- **Cancel between steps.** Esc lets the running step finish, then skips the rest.
- **No cancel; the action finishes.** Esc answers on the status line and the popup stays. Ctrl-C leaves the screen, and lager waits for the action before it exits.

## Decision

A confirmed GitHub action, and a branch delete, always runs to its end; only a batch offers cancel, before its next target.

- A job may stop only where stopping leaves a clean state. For a batch that is the gap between two targets; for a GitHub action there is no such gap after the GitHub step.
- Cancel at any time loses, because killing `gh` cannot undo a change GitHub has already made, and lager would no longer know whether it did.
- Cancel between steps loses, because the steps after the GitHub step are the ones that make the local side match GitHub again; skipping them is the broken state this record avoids.
- Ctrl-C still leaves the screen at once, so the terminal is never held hostage by a slow `gh` call. Lager then waits for the action, prints its outcome, adding `· completed changes remain` when the action succeeded or failed after GitHub had changed, and exits `130`.

## Consequences

- The Job popup of a GitHub action or a branch delete shows no cancel key. Esc while it runs answers on the status line what it waits for: `<Action> finishes once GitHub has <done>` for a GitHub action, `Delete branch finishes once Git has pushed` or `… has deleted it` for a branch delete.
- Ctrl-C during an action leaves the screen and waits for it; lager never exits with an action half done.
- A step that fails after GitHub has changed names the command that finishes the local side, since the action cannot be rolled back.
- Enforced by: the inventory PTY tests that press Esc and Ctrl-C during a held `gh` call and a held push in `tests/inventory_e2e.rs`.

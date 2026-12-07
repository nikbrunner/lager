# 1. Lager's Git boundary

- Status: Accepted
- Date: 2026-12-06

## Context

Lager works on Git repositories in several places: it clones, registers and removes repositories, creates and removes worktrees, and acts on repositories at their provider. Each new action raises the same question: does it belong in lager, or in a Git client? Lazygit already covers history in depth, and the inventory opens it in the selected row's checkout with one key (the `lazygit` action, `g` by default).

## Decision

Lager manages repositories, checkouts and branches, locally and at the provider:

- It switches, creates and deletes branches, and creates and removes worktrees.
- It fetches, and it clones, registers and removes repositories.
- At the provider, it creates and publishes repositories, renames them, changes their visibility, archives and unarchives them, deletes them, and deletes remote branches.

Lager never writes history. It never commits, stages, merges, rebases or resets, and it creates and rewrites no commits. It pushes only to publish a repository and to delete a remote branch. Work on commits happens in lazygit.

## Consequences

- An action that writes a commit or rewrites a branch's history stays out of lager; lazygit handles it.
- An action that can lose work refuses or asks first:
  - Switching a branch refuses while the checkout has changes, while the branch is checked out in another worktree, or while the checkout sits on a detached HEAD that no branch, tag or remote ref holds.
  - Deleting an unmerged branch needs the "Accept losing N commits" tick.
  - Deleting a repository at the provider refuses while the checkout would lose work.
- Lager's Git adapter stays small: it reads repository state and runs native Git for the operations above, and needs no model of the index, conflicts or history editing.

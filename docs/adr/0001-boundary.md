# 1. Lager's boundary

- Status: Accepted
- Date: 2026-12-06

## Context

Lager sits between Git, the providers and the terminal multiplexer. Each pulls it toward something bigger: a Git client, a provider client, a session manager. Each new action raises the same question: does it belong in lager, or in the tool next to it?

## Decision

Lager manages local Git repositories: which ones exist, where their checkouts and worktrees live, their branches and their declarations. Each checkout is one step from its session. Everything else belongs to the tools around it.

### Git

Lager switches, creates and deletes branches, creates and removes worktrees, fetches, and clones, registers and removes repositories. It never writes history: no commits, staging, merges, rebases or resets. It pushes only to publish a repository and to delete a remote branch. Work on commits happens in lazygit.

Lager is no replacement for a Git client like lazygit. The two overlap where it makes repository work convenient, such as creating a worktree or a branch, and lager goes no further.

### Providers

Lager creates, publishes, renames, archives and deletes repositories at the provider, changes their visibility, and deletes remote branches. Issues, pull requests, reviews and CI stay with the provider's own tools.

### Multiplexer

Lager opens, creates, renames, closes and lists the sessions of checkouts, and decides how a session starts: its label and its layout. A session that belongs to no checkout is none of lager's business.

### No AI inside

Lager is a simple interface for a person to manage their repositories, and plain on purpose. It calls no model, and it never reads a session's output, watches the agents or processes in it, reports their state or notifies about them.

### Easy for agents

Agents get first-class support through the CLI. Every action is a command with flags (ADR 0002), and the listings render stable JSON. An agent hands repository work to lager and gets a deterministic result, instead of improvising it from Git and provider commands.

## Consequences

- Lager never aims for feature parity with a Git client. Committing and history editing stay there.
- A session switcher, an agent dashboard or an activity notification stays out of lager.
- An action that can lose work refuses or asks first. That covers a branch switch away from changes or from a lone detached HEAD, an unmerged branch delete, and a provider delete while the checkout would lose work.
- The Git and terminal host adapters stay small. They run native commands and need no model of history or of what runs in a session.

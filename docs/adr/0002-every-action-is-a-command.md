# 2. Every inventory action is a CLI command

- Status: Accepted
- Date: 2026-12-07

## Context

Lager has two adapters on the same application services: the CLI and the inventory. The inventory calls the services directly, so an action can exist there alone. Creating a local-only repository did: the Create repository popup offered it, and no command could do it. A script or an agent then cannot do what a person in the inventory can. The two adapters also drift apart in options, refusals and wording.

## Decision

Every action the inventory offers is a CLI command first. An action is anything that changes a repository, checkout, branch, worktree, session or declaration, locally or at the provider. Display, navigation, marks and yanking are no actions.

The command defines the action's options. The inventory's popup offers those options as ticks and fields, and runs the same application service the command runs.

## Consequences

- A new inventory action is planned together with its command, its flags, its help text and its `docs/reference/cli.md` section. The command lands first or in the same change.
- An option a popup offers exists as a flag of the command.
- `lager create` creates repositories, on GitHub or local-only, and replaces `lager add --create`. The Create repository popup offers its flags.

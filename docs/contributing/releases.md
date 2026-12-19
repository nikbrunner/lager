# Releases

Release with an agent: run [`repo-release`](../../.agents/skills/repo-release/SKILL.md). It asks for
approval before it merges the release PR.

This page is the process that skill follows, and every step can also be run by hand.

```mermaid
sequenceDiagram
  participant You
  participant main
  participant PR as Release PR
  participant Actions as GitHub Actions
  You->>main: Push Conventional Commits
  Actions->>PR: once CI passes, release-please opens or updates the release PR with the generated CHANGELOG.md section
  You->>PR: Push the curated Highlights and copy the section into the PR description
  You->>main: Merge the release PR
  Actions->>Actions: once CI passes, release-please tags vX.Y.Z and creates the GitHub Release from the PR description
  Actions->>Actions: The build and publish jobs attach the archives
```

## Versioning

[release-please](https://github.com/googleapis/release-please) reads
[Conventional Commits](https://www.conventionalcommits.org/) on `main` and keeps one release PR open
that bumps [`.github/.release-please-manifest.json`](../../.github/.release-please-manifest.json).
Before `1.0.0`, a breaking change and `feat` bump the minor version, and `fix` and `perf` the patch
version. A `Release-As: X.Y.Z` footer in a commit body forces the next version.

## Changelog

release-please writes each release section of `CHANGELOG.md` in the release PR: a heading with the
version, compare link, and date, then the `feat`, `fix`, and `perf` commits grouped by type. Its
configuration is [`.github/release-please-config.json`](../../.github/release-please-config.json). It
inserts the new section above the first heading that starts with `## [` or `## <digit>`, so every
release heading keeps that format.

The curated `### Highlights` go directly under the heading, above the generated groups.
release-please publishes the release PR description as the GitHub Release notes, so the description
carries the same section and the release page matches `CHANGELOG.md`.

## Prepare the release

release-please runs in [`release.yml`](../../.github/workflows/release.yml) after CI has passed on the
latest commit of `main`. Every push to `main` makes it rebuild the release PR branch and its
description, which drops anything added to them. Push everything for the release first, wait for
release-please to finish its run, then curate and merge without pushing to `main` in between.

Before curating, confirm that the help text and the config, CLI, and JSON references match the
behavior.

Read the version from the release PR title and check out its branch:

```sh
gh pr list --label "autorelease: pending"
gh pr checkout <number>
```

Write the Highlights with
[`repo-changelog`](../../.agents/skills/repo-changelog/references/curated-release.md).

For each highlight that changes the inventory, record a clip of `lager tui` with the
`nbr-record-clip` skill. Record in the throwaway home that `docs/assets/tapes/demo.sh` opens (after
`cargo build --locked`), so no private repository name reaches a public release. Stage the clips in
`docs/assets/changelog/` and their tapes in `docs/assets/tapes/`.

Check and push the release branch, staging any release assets with the changelog:

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo nextest run --locked --all-targets
git add CHANGELOG.md
git commit -m "docs: curate the <version> release notes"
git push
```

This push runs CI on the release branch. release-please's own commits start no checks: GitHub holds
their run as `action_required`. Copy the section into the PR description, keeping release-please's
header line, the `---` lines around the notes, and its footer:

```sh
gh pr edit <number> --body-file <file>
```

## Merge the release PR

Merge once CI on the release PR is green:

```sh
gh pr merge <number> --squash
```

The merge runs CI on `main`, and when it passes, `release.yml` starts. release-please tags
`v<version>` and creates the GitHub Release with the PR description as its notes. The workflow then
checks the tag against the crate version, builds the archives for Linux on x86_64 and macOS on Apple
silicon, and attaches them with `SHA256SUMS` and build provenance, keeping the notes.

## Verify

```sh
gh run list --workflow release.yml --limit 1
gh release view v<version>
```

The release notes must match the version's `CHANGELOG.md` section.

The install prints `lager <version>`:

```sh
mise exec github:nikbrunner/lager@<version> -- lager --version
```

The Cargo and archive installs from the [README](../../README.md#install) work too.

---
name: repo-release
description:
  "Prepare and ship a lager release. Use this when cutting a version, preparing release notes, or
  merging the release-please PR. Ask for approval before merging the release PR."
disable-model-invocation: true
argument-hint: "[version, for example 0.7.0; defaults to the release PR's version]"
allowed-tools: Bash Read Edit
---

# Release lager

Follow [`docs/contributing/releases.md`](../../../docs/contributing/releases.md). It is the maintainer
source of truth for the release PR, the curated release section, and checking the GitHub Release.

Read the version from the release PR title after release-please has finished its run for the latest
push to `main`; each run can change the version. Curate the section on the release branch with
[`repo-changelog`](../repo-changelog/SKILL.md).

For each highlight that changes the inventory, record a clip of `lager tui` with the
`nbr-record-clip` skill. Record in the throwaway home that `docs/assets/tapes/demo.sh` opens (after
`cargo build --locked`), so no private repository name reaches a public release. Stage the clips in
`docs/assets/changelog/` and their tapes in `docs/assets/tapes/`.

Check the README against the release. When a highlight changes what the README describes or shows,
update that text and its media in the release branch commit. A project with a visible surface keeps
a hero clip of its main view at the top of the README: the same dark/light pair as the highlight,
copied to `docs/assets/readme/<topic>-{dark,light}.webp` and referenced by relative path so it
follows `main`, not the tag.

Nothing lands on `main` between curating and merging. Ask for explicit approval immediately before
merging the release PR.

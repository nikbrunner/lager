#!/usr/bin/env bash
# Opens a shell in a throwaway HOME with made-up repositories, for recording clips.
# The tapes beside it run it. Build first: cargo build --locked
set -euo pipefail

project="$(cd "$(dirname "$0")/../../.." && pwd)"
demo="$(mktemp -d /tmp/lager-demo.XXXXXX)"
trap 'rm -rf "$demo"' EXIT
home="$demo/home"
mkdir -p "$home/.config/lager" "$home/repos" "$demo/bin" "$demo/remotes"
ln -s "$project/target/debug/lager" "$demo/bin/lager"
printf '[user]\n\tname = Demo\n\temail = demo@example.invalid\n' >"$home/.gitconfig"

clean=(env -i "HOME=$home" "PATH=$demo/bin:/usr/bin:/bin" "TERM=${TERM:-xterm-256color}"
  "COLORTERM=${COLORTERM:-}" LANG=en_US.UTF-8 GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0)

# Git reaches the GitHub origins through local bare repositories while the fixture is built.
# The recorded shell runs without this, since lager would show the local path as the origin.
git=("${clean[@]}" GIT_CONFIG_COUNT=1 "GIT_CONFIG_KEY_0=url.$demo/remotes/.insteadOf"
  GIT_CONFIG_VALUE_0=git@github.com: git)

now="$(date +%s)"
# commit PATH HOURS_AGO MESSAGE
commit() {
  local date="$((now - $2 * 3600)) +0000"
  "${git[@]}" -C "$1" add -A
  "${clean[@]}" "GIT_AUTHOR_DATE=$date" "GIT_COMMITTER_DATE=$date" git -C "$1" commit -qm "$3"
}

# repo OWNER/NAME [REMOTE_BRANCH...]
repo() {
  local name="$1" path="$home/repos/$1" hours=3 branch
  shift
  "${git[@]}" init -q --bare "$demo/remotes/$name.git"
  "${git[@]}" init -qb main "$path"
  printf '# %s\n' "${name#*/}" >"$path/README.md"
  commit "$path" 200 "Start ${name#*/}"
  "${git[@]}" -C "$path" remote add origin "git@github.com:$name.git"
  "${git[@]}" -C "$path" push -qu origin main
  for branch in "$@"; do
    "${git[@]}" -C "$path" switch -qc "$branch" main
    printf '%s\n' "$branch" >"$path/notes.md"
    commit "$path" "$hours" "Work on $branch"
    "${git[@]}" -C "$path" push -q origin "$branch"
    "${git[@]}" -C "$path" switch -q main
    "${git[@]}" -C "$path" branch -qD "$branch"
    hours=$((hours * 5))
  done
}

repo acme/design-tokens
repo acme/docs
repo acme/payments-api fix/refund-rounding
repo acme/webshop feat/gift-cards feat/search-filters fix/cart-total
repo mia/dotfiles
repo mia/garden-planner
repo mia/recipes
repo tools/image-resizer
repo tools/release-notes

printf 'draft\n' >>"$home/repos/acme/payments-api/README.md"
printf 'alias g=git\n' >"$home/repos/mia/dotfiles/aliases"
"${git[@]}" -C "$home/repos/mia/recipes" switch -qc feat/meal-plan

cat >"$home/.config/lager/config.toml" <<'TOML'
root = "~/repos"

[providers."github.com"]
preset = "github"

[[repositories]]
url = "github.com/acme/*"

[[repositories]]
url = "github.com/mia/dotfiles"

[[repositories]]
url = "github.com/mia/recipes"

[[repositories]]
url = "github.com/tools/changelog-bot"

[[repositories]]
url = "github.com/tools/release-notes"
TOML

cd "$home"
"${clean[@]}" "PS1=\$ " BASH_SILENCE_DEPRECATION_WARNING=1 bash --noprofile --norc -i

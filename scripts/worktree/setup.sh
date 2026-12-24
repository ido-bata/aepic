#!/usr/bin/env bash
# Prepare the current worktree. Every worktree frontend (Worktrunk, plain git)
# calls this through `mise run worktree:setup`, so a worktree ends up in the
# same state no matter which tool created it. Safe to run repeatedly.
#
# Worktrees live under the project's `.tmp/worktrees/` (placement contract).
# This script detects drift instead of relocating an externally created
# worktree: the frontend must prevent creation outside that root.
set -euo pipefail

root=$(git rev-parse --show-toplevel)
cd "$root"

# The first porcelain record is the main worktree even with --separate-git-dir.
# NUL-delimited fields preserve spaces, newlines and non-ASCII paths.
{
  IFS= read -r -d '' first
  IFS= read -r -d '' kind
} < <(git worktree list --porcelain -z)
case "$first" in 'worktree '*) ;; *) exit 1 ;; esac
case "$kind" in
  bare) printf '%s\n' 'bare repository requires an explicitly provisioned project root' >&2; exit 1 ;;
  'HEAD '*) ;;
  *) exit 1 ;;
esac

root=$(pwd -P)
gitdir=$(cd "$(git rev-parse --absolute-git-dir)" && pwd -P)
common=$(cd "$(git rev-parse --path-format=absolute --git-common-dir)" && pwd -P)
if [ "$gitdir" = "$common" ]; then
  # In a primary checkout --separate-git-dir may make porcelain report the
  # metadata directory; the verified working top-level is authoritative.
  primary="$root"
else
  primary=$(cd "${first#worktree }" && pwd -P)
  actual=$(git -C "$primary" rev-parse --show-toplevel 2>/dev/null) || exit 1
  [ "$(cd "$actual" && pwd -P)" = "$primary" ] || exit 1
fi

case "$root" in
  "$primary") ;;
  "$primary"/.tmp/worktrees/*)
    id=${root#"$primary"/.tmp/worktrees/}
    case "$id" in ''|*/*) exit 1 ;; esac ;;
  *)
    printf '%s\n' "worktree outside project .tmp/worktrees: $root" >&2
    printf '%s\n' "set worktree-path under [projects.\"$(git -C "$primary" config --get remote.origin.url 2>/dev/null || echo repo)\"] in the Worktrunk user config" >&2
    exit 1
    ;;
esac

[ ! -L "$primary/.tmp" ] && [ ! -L "$primary/.tmp/worktrees" ] && [ ! -L "$root/.tmp" ] || exit 1
mkdir -p "$root/.tmp"
[ "$(cd "$root/.tmp" && pwd -P)" = "$root/.tmp" ] || exit 1
export TMPDIR="$root/.tmp" TMP="$root/.tmp" TEMP="$root/.tmp"

# Derive per-worktree values from the branch, not from a frontend template.
branch=$(git branch --show-current)
key=${branch:-$(git rev-parse --short HEAD)}
checksum=$(printf '%s' "$key" | cksum | cut -d' ' -f1)
port=$((20000 + checksum % 10000))

# Write atomically so a concurrent or interrupted run never leaves a partial file.
env_file="$root/.tmp/worktree.env"
tmp=$(mktemp "$root/.tmp/worktree.env.XXXXXX")
trap 'rm -f -- "$tmp"' EXIT
printf 'WORKTREE_KEY=%s\nPORT=%s\n' "$key" "$port" > "$tmp"
[ ! -L "$env_file" ] || exit 1
mv "$tmp" "$env_file"

# Materialize the project toolchain when the project declares one and its tools
# do not resolve yet. `mise install --locked` also evaluates the user's global
# config, so running it on every worktree fails on hosts whose global config
# declares tools this repository does not pin. The mise store is shared between
# worktrees, so a normal worktree only needs the check; a fresh machine still
# gets the locked install.
if [ -f mise.toml ] && command -v mise >/dev/null 2>&1; then
  if mise exec -- rustc --version >/dev/null 2>&1 && mise exec -- bun --version >/dev/null 2>&1; then
    :
  elif [ -f mise.lock ]; then
    mise install --locked
  else
    mise install
  fi
fi

# Project-specific setup goes below. Keep every step idempotent.

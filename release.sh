#!/usr/bin/env bash
# Releases master as the next version: pushes master, then tags it, which starts the Release workflow.
# Usage: release.sh [patch|minor|major]   (default: patch)

set -euo pipefail

bump="${1:-patch}"
case "$bump" in patch | minor | major) ;; *)
  echo "Unknown bump '$bump', use patch, minor or major" >&2
  exit 1
  ;;
esac

cd "$(dirname "$0")"

branch=$(git branch --show-current)
if [[ "$branch" != "master" ]]; then
  echo "On '$branch', releases are made from master" >&2
  exit 1
fi

# The specification submodule is often moved locally without being part of a change.
if [[ -n "$(git status --porcelain --ignore-submodules --untracked-files=no)" ]]; then
  echo "Uncommitted changes, commit or stash them first:" >&2
  git status --short --ignore-submodules --untracked-files=no >&2
  exit 1
fi

git fetch --quiet --tags origin master
if ! git merge-base --is-ancestor origin/master HEAD; then
  echo "master is behind origin/master, pull first" >&2
  exit 1
fi

if existing=$(git describe --tags --exact-match --match 'v*' HEAD 2>/dev/null); then
  echo "HEAD is already released as $existing, nothing new to release" >&2
  exit 1
fi

latest=$(git tag --list 'v*' --sort=-v:refname | head -n1)
IFS=. read -r major minor patch <<<"${latest#v}"
major=${major:-0} minor=${minor:-0} patch=${patch:-0}
case "$bump" in
patch) patch=$((patch + 1)) ;;
minor) minor=$((minor + 1)) patch=0 ;;
major) major=$((major + 1)) minor=0 patch=0 ;;
esac
next="v$major.$minor.$patch"

echo "Releasing $next (previous: ${latest:-none})"
git log --pretty=format:'- %s' --no-merges ${latest:+"$latest"..HEAD}
echo

git push --quiet origin master
git tag "$next"
git push --quiet origin "$next"

echo "Pushed $next, the build runs at https://github.com/kumi-yada/vrc-dashboard/actions"

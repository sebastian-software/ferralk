#!/usr/bin/env bash
# Clones every repository in repos.json at its pinned tag into the directory
# given as the only argument, one subdirectory per repository name.
#
# Each checkout is reduced to what every walker in the comparison reads the
# same way: `.git` and every other hidden entry are removed, because the
# libraries disagree on whether `*` and `**` see hidden names, and so are
# symbolic links, because they disagree on whether a link to a file counts as
# a file. What remains is the project's own visible source tree.
set -euo pipefail

if [ "$#" -ne 1 ]; then
  echo "usage: $0 <directory>" >&2
  exit 2
fi
destination=$1
manifest="$(cd "$(dirname "$0")" && pwd)/repos.json"
mkdir -p "$destination"

python3 -I -c 'import json, sys
for repository in json.load(open(sys.argv[1]))["repositories"]:
    print(repository["name"], repository["url"], repository["tag"])' "$manifest" |
  while read -r name url tag; do
    target="$destination/$name"
    rm -rf "$target"
    git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$tag" "$url" "$target"
    find "$target" -mindepth 1 -name '.*' -prune -exec rm -rf {} +
    find "$target" -type l -delete
    files=$(find "$target" -type f | wc -l | tr -d ' ')
    echo "$name $tag: $files files"
  done

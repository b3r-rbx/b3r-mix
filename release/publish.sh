#!/usr/bin/env bash
# Puts a version on the page of this repository, where people download it and every b3r Mix
# looks for updates:
#   release/publish.sh <folder with b3r-mix-setup.exe and latest.json>
# GITHUB_REPOSITORY is that repository, and GITHUB_SHA what the version was built from.
# GH_TOKEN has to be allowed to change the contents.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
files=$(cd "$1" && pwd)
version=$(jq -r .version "$files/latest.json")

stop() {
  echo "::error::$1"
  exit 1
}

[ "$(head -n 1 "$here/news.md")" = "# $version" ] || stop "release/news.md isn't about $version yet."
[ "$(gh api "repos/$GITHUB_REPOSITORY" --jq .visibility)" = public ] ||
  stop "Nobody else could download it, because this repository is private. Make it public first, at the bottom of https://github.com/$GITHUB_REPOSITORY/settings"
! gh release view "v$version" --repo "$GITHUB_REPOSITORY" > /dev/null 2>&1 || stop "Version $version is out already."

# The versions before it are further down.
awk 'NR > 2 { if (/^# /) exit; print }' "$here/news.md" |
  gh release create "v$version" "$files/b3r-mix-setup.exe" "$files/latest.json" \
    --repo "$GITHUB_REPOSITORY" --target "$GITHUB_SHA" --title "b3r Mix $version" --notes-file -

# The way that every b3r Mix takes, without an account. GitHub can need a moment.
cd "$(mktemp -d)"
for file in latest.json b3r-mix-setup.exe; do
  address=https://github.com/$GITHUB_REPOSITORY/releases/latest/download/$file
  for try in 1 2 3 4 5 6 7 8; do
    curl --fail --silent --show-error --location --remote-name "$address" && cmp --silent "$file" "$files/$file" && continue 2
    sleep "${WAIT:-10}"
  done
  stop "$version is out, but $address isn't the file that was just published."
done
echo "::notice::b3r Mix $version is out: https://github.com/$GITHUB_REPOSITORY/releases/latest"

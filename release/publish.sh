#!/usr/bin/env bash
# Puts a version into the public place, where people download it and every b3r Mix looks for
# updates:
#   release/publish.sh <folder with b3r-mix-setup.exe and latest.json>
# PLACE is that repository. GH_TOKEN has to be allowed to change what is in there.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
files=$(cd "$1" && pwd)
version=$(jq -r .version "$files/latest.json")

stop() {
  echo "::error::$1"
  exit 1
}

[ "$(head -n 1 "$here/news.md")" = "# $version" ] || stop "release/news.md isn't about $version yet."
[ "$(gh api "repos/$PLACE" --jq .visibility)" = public ] ||
  stop "$PLACE has to be a public repository, and the secret RELEASES_TOKEN has to be allowed to change its contents."
! gh release view "v$version" --repo "$PLACE" > /dev/null 2>&1 || stop "Version $version is out already."

# The page comes first, because there can't be a release in an empty repository.
gh auth setup-git
page=$(mktemp -d)
git clone --quiet "https://github.com/$PLACE.git" "$page"
cp -r "$here/page/." "$page"
cd "$page"
git add --all
if ! git diff --cached --quiet; then
  git -c user.name=b3r -c user.email=b3r-rbx@users.noreply.github.com commit --quiet --message "b3r Mix $version"
  git push --quiet origin HEAD:main
fi

tail -n +3 "$here/news.md" |
  gh release create "v$version" "$files/b3r-mix-setup.exe" "$files/latest.json" \
    --repo "$PLACE" --target main --title "b3r Mix $version" --notes-file -

# The way that every b3r Mix takes, without an account. GitHub can need a moment.
cd "$(mktemp -d)"
for file in latest.json b3r-mix-setup.exe; do
  address=https://github.com/$PLACE/releases/latest/download/$file
  for try in 1 2 3 4 5 6 7 8; do
    curl --fail --silent --show-error --location --remote-name "$address" && cmp --silent "$file" "$files/$file" && continue 2
    sleep "${WAIT:-10}"
  done
  stop "$version is out, but $address isn't the file that was just published."
done
echo "::notice::b3r Mix $version is out: https://github.com/$PLACE/releases/latest"

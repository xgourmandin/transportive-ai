#!/bin/sh
# Installs the tai CLI from a GitHub release of xgourmandin/transportive-ai.
#
#   sh install.sh [--version vX.Y.Z] [--dir DIR] [--from DIR]
#
#   --version  release tag to install (default: the latest release)
#   --dir      where to put the binary (default: $TAI_INSTALL_DIR or ~/.local/bin)
#   --from     install from release assets already downloaded into DIR
#
# Downloads with the GitHub CLI (`gh`) when it is installed and signed in,
# which also works while the repository is private. Otherwise it uses curl
# against the public download URLs. The archive is always checked against
# the release's SHA256SUMS before anything is installed.
set -eu

repo="xgourmandin/transportive-ai"
version=""
dir="${TAI_INSTALL_DIR:-$HOME/.local/bin}"
from=""

while [ $# -gt 0 ]; do
  case "$1" in
    --version) version="$2"; shift 2 ;;
    --dir) dir="$2"; shift 2 ;;
    --from) from="$2"; shift 2 ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    *) echo "install.sh: unknown option $1" >&2; exit 2 ;;
  esac
done

die() { echo "install.sh: $*" >&2; exit 1; }

case "$(uname -s)" in
  Linux) os=unknown-linux-musl ;;
  Darwin) os=apple-darwin ;;
  *) die "unsupported OS $(uname -s). On Windows, download the .zip from the release page." ;;
esac
case "$(uname -m)" in
  x86_64|amd64) arch=x86_64 ;;
  arm64|aarch64) arch=aarch64 ;;
  *) die "unsupported CPU $(uname -m)" ;;
esac
target="$arch-$os"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

if [ -n "$from" ]; then
  [ -n "$version" ] || die "--from needs --version"
  cp "$from/tai-$version-$target.tar.gz" "$from/SHA256SUMS" "$tmp/" \
    || die "no tai-$version-$target.tar.gz or SHA256SUMS in $from"
elif command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  if [ -z "$version" ]; then
    version=$(gh release view -R "$repo" --json tagName --jq .tagName) || die "no release found"
  fi
  gh release download "$version" -R "$repo" -D "$tmp" \
    -p "tai-$version-$target.tar.gz" -p SHA256SUMS || die "download failed"
else
  command -v curl >/dev/null 2>&1 || die "needs gh (signed in) or curl"
  if [ -z "$version" ]; then
    # The latest release's URL redirects to /releases/tag/<tag>.
    url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest") \
      || die "cannot find the latest release (a private repository needs gh)"
    version=${url##*/}
  fi
  base="https://github.com/$repo/releases/download/$version"
  for f in "tai-$version-$target.tar.gz" SHA256SUMS; do
    curl -fsSL -o "$tmp/$f" "$base/$f" || die "cannot download $base/$f (a private repository needs gh)"
  done
fi

asset="tai-$version-$target.tar.gz"
expected=$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")
[ -n "$expected" ] || die "$asset is not listed in SHA256SUMS"
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$asset" | cut -d ' ' -f 1)
else
  actual=$(shasum -a 256 "$tmp/$asset" | cut -d ' ' -f 1)
fi
[ "$expected" = "$actual" ] || die "checksum mismatch for $asset"

tar -xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$dir"
cp "$tmp/tai" "$dir/tai.new" && chmod 755 "$dir/tai.new" && mv "$dir/tai.new" "$dir/tai"
echo "installed $("$dir/tai" --version) to $dir/tai"

case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "note: $dir is not on your PATH. Add it, or set TAI_BIN=$dir/tai for the Claude Code plugin." ;;
esac

#!/bin/sh
# Keeps the tai CLI and the Claude Code plugin on one version.
#
#   scripts/version.sh check [TAG]   fail unless tai/Cargo.toml, Cargo.lock and
#                                    plugin.json agree (and match TAG, e.g. v0.4.0)
#   scripts/version.sh set X.Y.Z     write X.Y.Z everywhere
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo_toml="$root/tai/Cargo.toml"
cargo_lock="$root/Cargo.lock"
plugin_json="$root/plugin/.claude-plugin/plugin.json"
marketplace_json="$root/.claude-plugin/marketplace.json"

cargo_version() { sed -n 's/^version = "\(.*\)"$/\1/p' "$cargo_toml" | head -n 1; }
lock_version() { awk '/^name = "tai"$/ { getline; sub(/^version = "/, ""); sub(/"$/, ""); print; exit }' "$cargo_lock"; }
plugin_version() { sed -n 's/^ *"version": *"\(.*\)",\{0,1\}$/\1/p' "$plugin_json" | head -n 1; }

semver='^[0-9]\{1,\}\.[0-9]\{1,\}\.[0-9]\{1,\}\(-[0-9A-Za-z.-]\{1,\}\)\{0,1\}$'

case "${1:-}" in
  check)
    c=$(cargo_version); l=$(lock_version); p=$(plugin_version)
    echo "tai/Cargo.toml: $c, Cargo.lock: $l, plugin.json: $p"
    status=0
    [ "$c" = "$l" ] || { echo "error: Cargo.lock has tai $l, Cargo.toml has $c (run cargo build)" >&2; status=1; }
    [ "$c" = "$p" ] || { echo "error: plugin.json has $p, Cargo.toml has $c (run scripts/version.sh set $c)" >&2; status=1; }
    if grep -q '"version"' "$marketplace_json"; then
      echo "error: set the plugin version in plugin.json only, not in marketplace.json" >&2; status=1
    fi
    if [ -n "${2:-}" ]; then
      tag=$2
      [ "$tag" = "v$c" ] || { echo "error: tag $tag does not match version $c (expected v$c)" >&2; status=1; }
    fi
    exit $status
    ;;
  set)
    v=${2:?usage: scripts/version.sh set X.Y.Z}
    echo "$v" | grep -q "$semver" || { echo "error: $v is not a semver version" >&2; exit 2; }
    awk -v v="$v" '!done && /^version = "/ { print "version = \"" v "\""; done = 1; next } { print }' "$cargo_toml" > "$cargo_toml.tmp" && mv "$cargo_toml.tmp" "$cargo_toml"
    sed -i.bak "s/^\( *\"version\": *\)\"[^\"]*\"/\1\"$v\"/" "$plugin_json" && rm -f "$plugin_json.bak"
    cd "$root"
    cargo update --quiet --offline -p tai 2>/dev/null || cargo update --quiet -p tai
    "$root/scripts/version.sh" check
    ;;
  *)
    echo "usage: scripts/version.sh check [TAG] | set X.Y.Z" >&2
    exit 2
    ;;
esac

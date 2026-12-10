#!/bin/sh
# Thin wrapper for the tai Claude Code hooks: `tai-hook.sh pre-tool-use|stop`.
# All decisions are made by `tai hook <event>`, which reads the hook JSON on
# stdin. This script only finds the project and the tai binary.
#
#   TAI_SPEC  spec directory, relative to the project (default: spec)
#   TAI_BIN   tai binary to use (default: `tai` on PATH, then ~/.local/bin/tai,
#             then ~/.cargo/bin/tai)

event="$1"
root="${CLAUDE_PROJECT_DIR:-$PWD}"
spec="${TAI_SPEC:-spec}"
case "$spec" in
  /*) dir="$spec" ;;
  *) dir="$root/$spec" ;;
esac

# Not a tai project: stay out of the way.
[ -d "$dir" ] || exit 0

bin="${TAI_BIN:-}"
if [ -z "$bin" ]; then
  if command -v tai >/dev/null 2>&1; then
    bin=tai
  elif [ -x "$HOME/.local/bin/tai" ]; then
    bin="$HOME/.local/bin/tai"
  elif [ -x "$HOME/.cargo/bin/tai" ]; then
    bin="$HOME/.cargo/bin/tai"
  fi
fi

if [ -z "$bin" ]; then
  # Fail closed: this is a tai project and nothing can check the edit.
  input=$(cat)
  if [ "$event" = stop ] && printf '%s' "$input" | grep -q '"stop_hook_active": *true'; then
    exit 0
  fi
  echo "tai hooks: the tai CLI is not installed, so edits in this tai project are blocked." \
    "Install it yourself (for example with ! in Claude Code):" \
    "curl -fsSL https://github.com/xgourmandin/transportive-ai/releases/latest/download/install.sh | sh" \
    "(or 'cargo install --git https://github.com/xgourmandin/transportive-ai tai'), then retry." \
    "Set TAI_BIN if it is installed elsewhere." >&2
  exit 2
fi

exec "$bin" --spec "$dir" hook "$event"

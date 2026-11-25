#!/usr/bin/env bash
# The OpenLoop desktop app (apps/openloop-app, Tauri):
#   scripts/app.sh dev                 run it against the installed openloopd, reloading on edits
#   scripts/app.sh build               build OpenLoop.app (target/release/bundle/macos)
#   scripts/app.sh mock [mock args...] run it against a mock openloopd on a scratch socket, which
#                                      cycles through the states the app shows; for example
#                                      `scripts/app.sh mock --state linked-usb` holds one
# The mock's socket is always a fresh scratch path, never the installed openloopd's.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
app="$root/apps/openloop-app"
command="${1:-}"
shift || true

cd "$app"
if [[ ! -d node_modules ]]; then
  pnpm install --frozen-lockfile
fi

case "$command" in
  dev)
    exec pnpm tauri dev
    ;;
  build)
    exec pnpm tauri build
    ;;
  mock)
    scratch="$(mktemp -d /tmp/openloop-mock.XXXXXX)" # short: a socket path has a length limit
    export OPENLOOP_CONTROL_SOCKET="$scratch/control.sock"
    cargo build --manifest-path "$root/Cargo.toml" -p openloop-app --example mock_openloopd
    target="$(cd "${CARGO_TARGET_DIR:-$root/target}" && pwd)"
    "$target/debug/examples/mock_openloopd" "$@" &
    mock=$!
    trap 'kill "$mock" 2>/dev/null; rm -rf "$scratch"' EXIT
    echo "mock openloopd on $OPENLOOP_CONTROL_SOCKET" >&2
    pnpm tauri dev
    ;;
  *)
    sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//' >&2
    exit 2
    ;;
esac

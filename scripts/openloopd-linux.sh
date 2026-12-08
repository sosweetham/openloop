#!/usr/bin/env bash
# scripts/openloopd.sh on Linux: builds openloopd and runs it as a systemd user service
# (openloopd.service), started with the graphical session so the apps it launches find the
# display. Every command is safe to repeat. See docs/ARCHITECTURE.md § Runtime ↔ openloopd.
#   scripts/openloopd.sh install [--release]  build, install and (re)start it
#   scripts/openloopd.sh ensure [--release]   the same, but leaves an up-to-date running openloopd
#                                           (and the headset's link) alone
#   scripts/openloopd.sh restart              restart it
#   scripts/openloopd.sh stop                 stop and disable it until the next install or ensure
#   scripts/openloopd.sh status               systemd's view of it, and how the headset is linked
#   scripts/openloopd.sh log                  follow its log
#   scripts/openloopd.sh uninstall            stop it and remove what install put in place
# OPENLOOP_USB_PORT, when set at install, moves its headset listeners off 47800 (and adb and USB
# networking are then left alone); OPENLOOP_NCM=off leaves the headset on adb only;
# OPENLOOP_WIFI=off serves no headset over Wi-Fi; OPENLOOP_AUDIO (synthetic or off; tap is macOS
# only so far) sets where the app's sound comes from. Each goes into the unit, and wins over the
# settings openloopd reads from $XDG_STATE_HOME/openloop/settings.json (the desktop app's), so
# leave them unset to let the app's settings apply. Restart=always is what starts openloopd again
# when the app restarts it.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"

unit_name=openloopd.service
state_home="${XDG_STATE_HOME:-$HOME/.local/state}"
state="$state_home/openloop"
binary="$state/openloopd"
stamp="$state/openloopd.sha256"
unit="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/$unit_name"
logs="$state/logs"
log="$logs/openloopd.log"

say() { echo "openloopd.sh: $*" >&2; }

user_systemctl() { systemctl --user "$@"; }

build() {
  local profile=dev out_dir=debug
  if [[ "${1:-}" == "--release" ]]; then
    profile=release
    out_dir=release
  fi
  cargo build --manifest-path "$root/Cargo.toml" -p openloopd --profile "$profile" >&2
  local target
  target="$(cd "${CARGO_TARGET_DIR:-$root/target}" && pwd)"
  built="$target/$out_dir/openloopd"
}

# A unit file word, quoted for ExecStart; systemd expands % specifiers, so a literal % doubles.
quote() {
  local word="$1"
  case "$word" in *[\"\\\$$'\n']*) say "cannot put $word in a unit file"; return 1 ;; esac
  printf '"%s"' "${word//%/%%}"
}

render_unit() {
  local exec
  exec="$(quote "$binary")"
  if [[ -n "${OPENLOOP_USB_PORT:-}" ]]; then
    exec+=" --usb-port $(quote "$OPENLOOP_USB_PORT")"
  fi
  if [[ -n "${OPENLOOP_AUDIO:-}" ]]; then
    exec+=" --audio $(quote "$OPENLOOP_AUDIO")"
  fi
  # The state directory this install put the binary and log in, pinned: the user manager's own
  # environment may lack a customised XDG_STATE_HOME, and openloopd would then use another
  # directory's settings and control socket. on has no flag, so OPENLOOP_NCM and OPENLOOP_WIFI
  # pass through as they are, which wins over a saved off just as a flag would.
  local env
  env="Environment=$(quote "XDG_STATE_HOME=$state_home")"
  local name flag
  for name in OPENLOOP_NCM OPENLOOP_WIFI; do
    flag=--no-ncm
    [[ "$name" == OPENLOOP_WIFI ]] && flag=--no-wifi
    case "${!name:-}" in
      "") ;;
      on) env+=$'\n'"Environment=$(quote "$name=on")" ;;
      off) exec+=" $flag" ;;
      *)
        say "$name is on or off, not \"${!name}\""
        return 1
        ;;
    esac
  done
  for name in ANDROID_HOME ANDROID_SDK_ROOT; do
    if [[ -n "${!name:-}" ]]; then
      env+=$'\n'"Environment=$(quote "$name=${!name}")"
    fi
  done
  case "$log" in *$'\n'*) say "the log path has a newline"; return 1 ;; esac
  cat <<EOF
[Unit]
Description=OpenLoop: the agent that owns the headset
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=$exec
Restart=always
RestartSec=1
$env
StandardOutput=append:${log//%/%%}
StandardError=append:${log//%/%%}

[Install]
WantedBy=graphical-session.target
EOF
}

pid() {
  local main
  main="$(user_systemctl show -p MainPID --value "$unit_name" 2>/dev/null || true)"
  [[ -n "$main" && "$main" != 0 ]] && echo "$main"
}

wait_running() {
  for _ in $(seq 50); do
    if [[ -n "$(pid)" ]]; then
      sleep 0.3
      if [[ -n "$(pid)" ]]; then
        say "running, pid $(pid); log: $log"
        return 0
      fi
    fi
    sleep 0.1
  done
  say "systemd has not started it; see $log and: scripts/openloopd.sh status"
  return 1
}

# install: always restarts. ensure: restarts only for a new binary or unit.
deploy() {
  local mode="$1"
  shift
  build "$@"
  mkdir -p "$state" "$logs" "$(dirname "$unit")"

  local binary_changed=0 unit_changed=0
  local hash
  hash="$(sha256sum "$built" | cut -d' ' -f1)"
  if [[ ! -x "$binary" || "$(cat "$stamp" 2>/dev/null)" != "$hash" ]]; then
    # A copy beside the old one, renamed over it, so a running openloopd keeps its own file.
    cp "$built" "$binary.new"
    mv -f "$binary.new" "$binary"
    echo "$hash" >"$stamp"
    binary_changed=1
  fi
  local rendered
  rendered="$(render_unit)"
  if [[ ! -f "$unit" || "$(cat "$unit")" != "$rendered" ]]; then
    printf '%s\n' "$rendered" >"$unit"
    user_systemctl daemon-reload
    unit_changed=1
  fi
  user_systemctl enable "$unit_name" >/dev/null 2>&1

  if ((unit_changed || binary_changed)) || [[ "$mode" == install ]]; then
    user_systemctl restart "$unit_name"
  elif [[ -n "$(pid)" ]]; then
    say "up to date, pid $(pid)"
    return 0
  else
    user_systemctl start "$unit_name"
  fi
  wait_running
  wifi_warning
}

# What openloopd itself says keeps headsets out over Wi-Fi, such as a ufw rule missing.
wifi_warning() {
  local said
  for _ in $(seq 20); do
    said="$("$binary" wifi 2>/dev/null)" && break
    sleep 0.1
  done
  case "$said" in
    *ufw*) say "Wi-Fi: $(head -1 <<<"$said")" ;;
  esac
}

command="${1:-}"
shift || true
case "$command" in
  install) deploy install "$@" ;;
  ensure) deploy ensure "$@" ;;
  restart)
    user_systemctl restart "$unit_name"
    wait_running
    ;;
  stop) user_systemctl disable --now "$unit_name" ;;
  status)
    user_systemctl status --no-pager "$unit_name" || true
    # The headset's link as openloopd last logged it, route included.
    grep -E "headset (connected|disconnected)" "$log" 2>/dev/null | tail -n 1 || true
    ;;
  log) tail -n 50 -F "$log" ;;
  uninstall)
    user_systemctl disable --now "$unit_name" 2>/dev/null || true
    rm -f "$unit" "$binary" "$stamp"
    user_systemctl daemon-reload
    say "removed; logs stay in $logs"
    ;;
  sign) say "nothing to sign on Linux: the runtime trusts the socket in \$XDG_RUNTIME_DIR" ;;
  audio-permission | audio-check)
    say "$command is macOS's: Linux asks no permission to capture audio"
    exit 2
    ;;
  *)
    sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//' >&2
    exit 2
    ;;
esac

#!/usr/bin/env bash
# tools/ui/mochi.sh NAME qml    run target/debug/mochid with Quickshell in session NAME
# tools/ui/mochi.sh NAME gpui   ... with mochi-ui, mochid's default: the one
#                               next to it, or the plugins' host
# tools/ui/mochi.sh NAME stop   stop the mochid this script started
#
# mochid runs with --no-dev, isolated in the session's scratch directories.
# Prints its PID. Its log is /tmp/mg-NAME/mochid.log. Build first:
#   nix develop -c cargo build -p mochid -p mochi -p mochi-ui
# Extra arguments after the mode go to mochid (e.g. --modules idle,osd).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
need_dev_shell "$@"

name=${1:-}
mode=${2:-}
dir=$(session_dir "$name")
shift 2 || true

if [ "$mode" = stop ]; then
    stop_pidfile "$dir/mochid.pid" mochid
    exit 0
fi
case $mode in
    qml) ui=(--ui "$(command -v quickshell)") ;;
    gpui)
        [ -x "$ROOT/target/debug/mochi-ui" ] || die "build mochi-ui first"
        ui=()
        ;;
    *) die "usage: mochi.sh NAME qml|gpui|stop [mochid args...]" ;;
esac
[ -x "$ROOT/target/debug/mochid" ] || die "build mochid first"

load_session "$name"
stop_pidfile "$dir/mochid.pid" mochid

env -i \
    PATH="$PATH" HOME="$HOME" LANG="${LANG:-C.UTF-8}" \
    LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}" MOCHI_FONTS="${MOCHI_FONTS:-}" \
    RUST_LOG="${RUST_LOG:-info}" ${MOCHI_UI_TRACE:+MOCHI_UI_TRACE="$MOCHI_UI_TRACE"} \
    MOCHI_UI="$ROOT/target/debug/mochi-ui" \
    XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" WAYLAND_DISPLAY="$WAYLAND_DISPLAY" SWAYSOCK="$SWAYSOCK" \
    XDG_CONFIG_HOME="$XDG_CONFIG_HOME" XDG_DATA_HOME="$XDG_DATA_HOME" \
    XDG_STATE_HOME="$XDG_STATE_HOME" XDG_CACHE_HOME="$XDG_CACHE_HOME" \
    DBUS_SESSION_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" \
    setsid "$ROOT/target/debug/mochid" --no-dev "${ui[@]}" "$@" \
    >"$dir/mochid.log" 2>&1 </dev/null &
pid=$!
echo "$pid" >"$dir/mochid.pid"

for _ in $(seq 100); do
    [ -S "$MOCHI_SOCKET" ] && break
    pid_alive "$pid" || { tail -n 30 "$dir/mochid.log" >&2; die "mochid exited"; }
    sleep 0.1
done
echo "$pid"

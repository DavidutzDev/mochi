#!/usr/bin/env bash
# tools/ui/pointer.sh NAME start [OUTPUT]   a virtual pointer on OUTPUT (HEADLESS-1)
# tools/ui/pointer.sh NAME move X Y         put it at X, Y (the output's logical pixels)
# tools/ui/pointer.sh NAME click [X Y] [BUTTON]
#                                           move there first when X Y are given;
#                                           BUTTON is left (default), right or middle
# tools/ui/pointer.sh NAME dclick [X Y] [BUTTON]
# tools/ui/pointer.sh NAME press|release [BUTTON]
# tools/ui/pointer.sh NAME wheel N          N wheel notches, down when positive
# tools/ui/pointer.sh NAME scroll DY [DX]   a touchpad scroll, in pixels
# tools/ui/pointer.sh NAME stop
#
# Headless Sway has no input devices, so `swaymsg seat seat0 cursor` reaches
# no client. This keeps one zwlr_virtual_pointer_v1 alive (the
# mochi-ui-pointer program in tools/ui/pointer) and feeds it commands
# through /tmp/mg-NAME/pointer.in. Start it once per session, after Sway;
# its log is /tmp/mg-NAME/pointer.log. Each command returns once it is
# written: give the UI a moment (sleep 0.2) before a screenshot.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
need_dev_shell "$@"

name=${1:-}
cmd=${2:-}
dir=$(session_dir "$name")
fifo=$dir/pointer.in
shift 2 || true

send() {
    [ -p "$fifo" ] && pid_is "$(cat "$dir/pointer.pid" 2>/dev/null)" mochi-ui-pointer ||
        die "no pointer: run pointer.sh $name start"
    printf '%s\n' "$*" >"$fifo"
}

# `click 10 20 right` or `click right` or `click`.
with_position() {
    local verb=$1
    shift
    if [ $# -ge 2 ]; then
        send move "$1" "$2"
        shift 2
        sleep 0.05
    fi
    send "$verb" "$@"
}

case $cmd in
    start)
        output=${1:-HEADLESS-1}
        load_session "$name"
        bin=${CARGO_TARGET_DIR:-$ROOT/target}/debug/mochi-ui-pointer
        if [ ! -x "$bin" ] || [ -n "$(find "$UI_TOOLS/pointer" -newer "$bin" -name '*.rs' -print -quit)" ]; then
            (cd "$ROOT" && cargo build -q -p mochi-ui-pointer) || die "could not build mochi-ui-pointer"
        fi
        stop_pidfile "$dir/pointer.pid" mochi-ui-pointer
        rm -f "$fifo"
        mkfifo "$fifo"
        setsid "$bin" --output "$output" --input "$fifo" >"$dir/pointer.log" 2>&1 </dev/null &
        pid=$!
        echo "$pid" >"$dir/pointer.pid"
        for _ in $(seq 50); do
            grep -q '^pointer on' "$dir/pointer.log" 2>/dev/null && break
            pid_alive "$pid" || { cat "$dir/pointer.log" >&2; die "the pointer exited"; }
            sleep 0.1
        done
        grep -q '^pointer on' "$dir/pointer.log" || die "the pointer did not start; see $dir/pointer.log"
        echo "$pid"
        ;;
    move) send move "$@" ;;
    click | dclick) with_position "$cmd" "$@" ;;
    press | release | wheel | scroll) send "$cmd" "$@" ;;
    stop)
        stop_pidfile "$dir/pointer.pid" mochi-ui-pointer
        rm -f "$fifo"
        ;;
    *) die "usage: pointer.sh NAME start|move|click|dclick|press|release|wheel|scroll|stop ..." ;;
esac

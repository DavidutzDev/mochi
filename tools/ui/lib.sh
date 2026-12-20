# Shared by tools/ui/*.sh. Sourced, not run.
#
# Every session lives in /tmp/mg-NAME: its own XDG_RUNTIME_DIR, config, data,
# state, cache and HOME, and a dead D-Bus address, so nothing reaches the
# user's own session bus, compositor or mochid.

UI_TOOLS=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$UI_TOOLS/../.." && pwd)

die() {
    echo "$(basename "$0"): $*" >&2
    exit 1
}

# Re-run the calling script inside the dev shell when its tools are missing.
need_dev_shell() {
    if ! command -v sway >/dev/null || ! command -v grim >/dev/null || ! command -v magick >/dev/null; then
        [ -n "${MOCHI_UI_TOOLS_IN_SHELL:-}" ] && die "the dev shell lacks sway, grim or magick"
        export MOCHI_UI_TOOLS_IN_SHELL=1
        exec nix develop "$ROOT" -c "$0" "$@"
    fi
}

session_dir() {
    local name=$1
    [ -n "$name" ] || die "give a session name"
    case $name in
        */* | *' '*) die "a session name is one short word" ;;
    esac
    echo "/tmp/mg-$name"
}

# Whether PID is alive and runs a program whose name contains WHAT.
pid_is() {
    local pid=$1 what=$2
    [ -n "$pid" ] && [ -r "/proc/$pid/cmdline" ] && tr '\0' ' ' <"/proc/$pid/cmdline" | grep -q -- "$what"
}

# Whether PID is alive at all, whatever it runs: a child started with
# `setsid PROGRAM &` runs the shell's own command line until setsid has
# exec'd PROGRAM, so a readiness loop can't match on the name yet. A child
# that exited stays a zombie until waited for, which counts as gone.
pid_alive() {
    local pid=$1 state
    [ -n "$pid" ] && [ -r "/proc/$pid/stat" ] || return 1
    state=$(sed 's/^.*) //' "/proc/$pid/stat" 2>/dev/null | cut -d' ' -f1) || return 1
    [ -n "$state" ] && [ "$state" != Z ] && [ "$state" != X ]
}

# Stop the process in PIDFILE if it still runs WHAT. Never by name.
stop_pidfile() {
    local pidfile=$1 what=$2 pid
    [ -f "$pidfile" ] || return 0
    pid=$(cat "$pidfile")
    if pid_is "$pid" "$what"; then
        kill "$pid" 2>/dev/null || true
        for _ in $(seq 50); do
            pid_is "$pid" "$what" || break
            sleep 0.1
        done
        if pid_is "$pid" "$what"; then
            kill -KILL "$pid" 2>/dev/null || true
        fi
        echo "stopped $what ($pid)"
    fi
    rm -f "$pidfile"
}

# Load the session's environment (written by session.sh).
load_session() {
    local dir
    dir=$(session_dir "$1")
    [ -f "$dir/env" ] || die "no session $1: run tools/ui/session.sh $1 first"
    # shellcheck disable=SC1091
    . "$dir/env"
    pid_is "$(cat "$dir/sway.pid" 2>/dev/null)" sway || die "session $1's Sway is not running"
}

#!/usr/bin/env bash
# tools/ui/fake.sh NAME start                 a stand-in daemon for session NAME
# tools/ui/fake.sh NAME ui qml|gpui           (re)start that renderer on it
# tools/ui/fake.sh NAME show [--modal] MODULE VIEW [PAYLOAD_JSON] [OUTPUT]
#                                             present a view on OUTPUT (HEADLESS-1);
#                                             --modal gives it the keyboard, like
#                                             a launcher (for wtype)
# tools/ui/fake.sh NAME hide [OUTPUT]         back to nothing
# tools/ui/fake.sh NAME theme KEY=VALUE...    change the theme, like
#                                             layout.anchor=bottom motion.reduced=true
# tools/ui/fake.sh NAME stop                  stop the renderer and the daemon
#
# For views no module shows in a headless session, such as a Caps Lock
# notice. Stop the session's mochid first (tools/ui/mochi.sh NAME stop): both
# renderers draw on the same outputs. The renderer reads the shell folder
# mochid wrote, so run mochid once in the session before. The renderer's
# log is /tmp/mg-NAME/fake/ui.log, and what it sends is in daemon.log.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
need_dev_shell "$@"

name=${1:-}
cmd=${2:-}
dir=$(session_dir "$name")
fake=$dir/fake
shift 2 || true

# The theme mochid sends for a fresh config.
default_theme='{"type":"theme","theme":{"preset":"obsidian","appearance":"dark","wallpaper":"auto","colors":{"background":"#f5000000","surface":"#1c1c1e","raised":"#2c2c2e","highlight":"#3a3a3c","foreground":"#ffffff","muted":"#8e8e93","accent":"#ff9f0a","on_accent":"#000000","danger":"#ff453a","success":"#30d158","border":"#0dffffff","shadow":"#59000000"},"layout":{"mode":"island","anchor":"top","island":"center","margin":6,"spacing":8,"idle_height":34,"padding":14,"max_radius":34,"radius_small":8,"radius_medium":14,"radius_large":20,"surface_height":640,"notch":{"ear_radius":10}},"motion":{"reduced":false,"speed":1.0,"spring":4.0,"damping":0.32,"fade_in_ms":220,"fade_out_ms":120,"fade_delay_ms":90,"fast_ms":150,"move_ms":350,"waves":true,"scroll_step":120,"smooth_scroll":true},"text":{"family":"","display_family":"","caption":11,"body":13,"title":15,"headline":20,"display":42}}}'

write() {
    [ -p "$fake/in" ] || die "no stand-in daemon: run fake.sh $name start"
    printf '%s\n' "$1" >"$fake/in"
}

case $cmd in
    start)
        load_session "$name"
        mkdir -p "$fake"
        stop_pidfile "$fake/daemon.pid" fake-daemon
        rm -f "$fake/in"
        mkfifo "$fake/in"
        printf '%s\n' "$default_theme" >"$fake/theme.json"
        setsid python3 "$UI_TOOLS/fake-daemon.py" "$fake/mochi.sock" "$fake/in" "$fake/theme.json" \
            >/dev/null 2>"$fake/daemon.log" </dev/null &
        echo $! >"$fake/daemon.pid"
        for _ in $(seq 50); do
            [ -S "$fake/mochi.sock" ] && break
            sleep 0.1
        done
        [ -S "$fake/mochi.sock" ] || die "the stand-in daemon made no socket; see $fake/daemon.log"
        cat "$fake/daemon.pid"
        ;;
    ui)
        mode=${1:-}
        load_session "$name"
        [ -S "$fake/mochi.sock" ] || die "no stand-in daemon: run fake.sh $name start"
        shell=$XDG_RUNTIME_DIR/mochi/shell
        [ -d "$shell" ] || die "no shell folder in $shell: run mochid once in the session"
        case $mode in
            qml) program=(quickshell) ;;
            gpui)
                [ -x "$ROOT/target/debug/mochi-ui" ] || die "build mochi-ui first"
                program=("$ROOT/target/debug/mochi-ui")
                ;;
            *) die "usage: fake.sh NAME ui qml|gpui" ;;
        esac
        stop_pidfile "$fake/ui.pid" --no-color
        env -i \
            PATH="$PATH" HOME="$HOME" LANG="${LANG:-C.UTF-8}" \
            LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}" MOCHI_FONTS="${MOCHI_FONTS:-}" \
            RUST_LOG="${RUST_LOG:-info}" ${MOCHI_UI_TRACE:+MOCHI_UI_TRACE="$MOCHI_UI_TRACE"} \
            XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" WAYLAND_DISPLAY="$WAYLAND_DISPLAY" \
            XDG_CONFIG_HOME="$XDG_CONFIG_HOME" XDG_DATA_HOME="$XDG_DATA_HOME" \
            XDG_STATE_HOME="$XDG_STATE_HOME" XDG_CACHE_HOME="$XDG_CACHE_HOME" \
            DBUS_SESSION_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" \
            MOCHI_SOCKET="$fake/mochi.sock" \
            setsid "${program[@]}" --path "$shell" --no-color >"$fake/ui.log" 2>&1 </dev/null &
        echo $! >"$fake/ui.pid"
        cat "$fake/ui.pid"
        ;;
    show)
        modal=false
        if [ "${1:-}" = --modal ]; then
            modal=true
            shift
        fi
        extra=
        module=${1:-}
        view=${2:-}
        payload=${3:-'{}'}
        output=${4:-HEADLESS-1}
        [ -n "$module" ] && [ -n "$view" ] || die "usage: fake.sh NAME show [--modal] MODULE VIEW [PAYLOAD] [OUTPUT]"
        # A modal activity names its monitor, as mochid's do.
        if [ "$modal" = true ]; then
            extra=",\"modal\":true,\"output\":\"$output\""
        fi
        id=$(( $(date +%s%N) / 1000000 % 1000000000 ))
        write "{\"type\":\"present\",\"activity\":{\"id\":$id,\"module\":\"$module\",\"view\":\"$view\",\"payload\":$payload,\"expanded\":false,\"expandable\":false,\"key\":\"fake\",\"outside\":false$extra},\"output\":\"$output\"}"
        ;;
    hide)
        write "{\"type\":\"present\",\"activity\":null,\"output\":\"${1:-HEADLESS-1}\"}"
        ;;
    theme)
        [ -f "$fake/theme.json" ] || die "no stand-in daemon: run fake.sh $name start"
        python3 - "$fake/theme.json" "$@" <<'PY'
import json, sys
path, *pairs = sys.argv[1:]
with open(path) as f:
    message = json.load(f)
for pair in pairs:
    key, value = pair.split("=", 1)
    try:
        value = json.loads(value)
    except ValueError:
        pass
    node = message["theme"]
    *parents, last = key.split(".")
    for part in parents:
        node = node[part]
    node[last] = value
with open(path, "w") as f:
    f.write(json.dumps(message, separators=(",", ":")) + "\n")
PY
        write "$(cat "$fake/theme.json")"
        ;;
    stop)
        stop_pidfile "$fake/ui.pid" --no-color
        stop_pidfile "$fake/daemon.pid" fake-daemon
        rm -f "$fake/in" "$fake/mochi.sock"
        ;;
    *) die "usage: fake.sh NAME start|ui|show|hide|theme|stop ..." ;;
esac

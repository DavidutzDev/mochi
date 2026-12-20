#!/usr/bin/env bash
# tools/ui/memcycle.sh NAME [CYCLES]   measure mochi-ui's memory over open/close cycles
#
# Starts session NAME's headless Sway when it isn't running, then the release
# mochid (target/release, which runs target/release/mochi-ui next to it) with
# --no-dev, and records mochi-ui's memory at idle and after each panel closes:
# the control center, the settings panel, the launcher, the emoji picker, the
# clipboard picker, the weather page and the performance page, CYCLES times
# (default 5). Stops its mochid at the end, by PID.
#
# Build first:
#   nix develop -c cargo build --release -p mochid -p mochi -p mochi-ui
#
# Output, also written to /tmp/mg-NAME/memcycle.tsv:
#   step  pss_kb  anon_kb  file_kb  threads
# and, at the end, the largest mappings by PSS (/tmp/mg-NAME/memcycle-maps.txt).
#
# Environment:
#   MODULES   mochid --modules list (default: every builtin module)
#   OPEN_S    seconds a panel stays open (default 2)
#   SETTLE_S  seconds to wait after a close before measuring (default 3)
#   STEPS     space-separated subset of the steps below (default: all)
#   KEEP=1    leave mochid running at the end
#   SESSION_BUS  a session bus address for mochid, such as a private
#             dbus-daemon started with a config that has no servicedir, so
#             the notifications module runs (default: a dead address)
#   MOCHI_UI_PERF=1  mochi-ui logs its timing (crates/mochi-ui-kit/src/perf.rs)
#             to the mochid log; more steps: notifications, captures and
#             clipboard-page (control center pages), toggle (TOGGLES
#             presses of the control center toggle, TOGGLE_S apart)
#   SHOTS=1   screenshot SHOT_OUTPUT (default HEADLESS-2, the focused one,
#             where panels open) while each panel is open in the first
#             cycle, to /tmp/mg-shots/memcycle-NAME/STEP.png
#   CLIP_IMAGE  a PNG copied into the session's clipboard before the cycles
#             (needs wl-copy), so the clipboard picker has a picture to show
#   UI        the UI program for mochid's --ui (default: the release mochi-ui),
#             such as a wrapper that runs it under heaptrack
#   BIN       a directory with mochid, mochi and mochi-ui to run instead of
#             target/release, such as result/bin of `nix build .#mochi`.
#             mochid then runs as the package would: PATH is
#             /run/current-system/sw/bin, with no LD_LIBRARY_PATH or
#             MOCHI_FONTS from the dev shell.
# XDG_DATA_DIRS passes through, so the launcher lists the installed apps
# with their icons, as on a real desktop. Both D-Bus addresses are dead, so
# no module reaches the real system bus (NetworkManager, BlueZ, logind).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
need_dev_shell "$@"

name=${1:-}
cycles=${2:-5}
dir=$(session_dir "$name")
release=${BIN:-$ROOT/target/release}
open_s=${OPEN_S:-2}
settle_s=${SETTLE_S:-3}
steps=${STEPS:-control-center settings launcher emoji clipboard weather performance}

for bin in mochid mochi mochi-ui; do
    [ -x "$release/$bin" ] || die "build $bin first: cargo build --release -p $bin"
done

if ! { [ -f "$dir/sway.pid" ] && pid_is "$(cat "$dir/sway.pid")" sway; }; then
    "$UI_TOOLS/session.sh" "$name" >/dev/null
fi
load_session "$name"
# Never stop a mochid this script didn't start: another run may own the session.
if [ -f "$dir/mochid.pid" ] && pid_is "$(cat "$dir/mochid.pid")" mochid; then
    die "session $name already runs a mochid ($(cat "$dir/mochid.pid")); use another name or stop it"
fi

# A package finds its libraries through RUNPATH and its fonts in share/.
if [ -n "${BIN:-}" ]; then
    run_path=/run/current-system/sw/bin run_ld= run_fonts=
else
    run_path=$PATH run_ld=${LD_LIBRARY_PATH:-} run_fonts=${MOCHI_FONTS:-}
fi

modules=()
[ -n "${MODULES:-}" ] && modules=(--modules "$MODULES")

env -i \
    PATH="$run_path" HOME="$HOME" LANG="${LANG:-C.UTF-8}" \
    ${run_ld:+LD_LIBRARY_PATH="$run_ld"} ${run_fonts:+MOCHI_FONTS="$run_fonts"} \
    RUST_LOG="${RUST_LOG:-info}" ${MOCHI_UI_TRACE:+MOCHI_UI_TRACE="$MOCHI_UI_TRACE"} \
    ${MOCHI_UI_PERF:+MOCHI_UI_PERF="$MOCHI_UI_PERF"} \
    XDG_DATA_DIRS="${XDG_DATA_DIRS:-}" \
    XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" WAYLAND_DISPLAY="$WAYLAND_DISPLAY" SWAYSOCK="$SWAYSOCK" \
    XDG_CONFIG_HOME="$XDG_CONFIG_HOME" XDG_DATA_HOME="$XDG_DATA_HOME" \
    XDG_STATE_HOME="$XDG_STATE_HOME" XDG_CACHE_HOME="$XDG_CACHE_HOME" \
    DBUS_SESSION_BUS_ADDRESS="${SESSION_BUS:-$DBUS_SESSION_BUS_ADDRESS}" \
    DBUS_SYSTEM_BUS_ADDRESS="unix:path=$dir/nosystembus" \
    setsid "$release/mochid" --no-dev ${UI:+--ui "$UI"} "${modules[@]}" \
    >"$dir/mochid.log" 2>&1 </dev/null &
mochid=$!
echo "$mochid" >"$dir/mochid.pid"

finish() {
    if [ -n "${clip:-}" ]; then kill "$clip" 2>/dev/null || true; fi
    [ -n "${KEEP:-}" ] && return
    # Only the mochid this run started, by its PID.
    if pid_is "$mochid" mochid; then
        kill "$mochid" 2>/dev/null || true
        for _ in $(seq 50); do
            pid_is "$mochid" mochid || break
            sleep 0.1
        done
    fi
    [ "$(cat "$dir/mochid.pid" 2>/dev/null)" = "$mochid" ] && rm -f "$dir/mochid.pid"
    return 0
}
trap finish EXIT

ipc() {
    "$release/mochi" ipc "$@" >/dev/null 2>&1 || echo "memcycle: mochi ipc $* failed" >&2
}

# mochi-ui runs in mochid's session (setsid above), maybe under a wrapper;
# the newest one if the supervisor restarted it.
ui_pid() {
    pgrep -n -s "$mochid" -x mochi-ui 2>/dev/null || true
}

for _ in $(seq 150); do
    ui=$(ui_pid)
    [ -n "$ui" ] && "$release/mochi" status 2>/dev/null | grep -q 'ui: connected' && break
    pid_alive "$mochid" || { tail -n 30 "$dir/mochid.log" >&2; die "mochid exited"; }
    sleep 0.2
done
[ -n "${ui:-}" ] || die "mochi-ui did not start; see $dir/mochid.log"
# A fresh session offers the tour first, which would hold the island.
sleep 2
ipc tour later
# A picture in the clipboard history, as on a desktop where screenshots get
# copied: the clipboard picker shows it at full size.
if [ -n "${CLIP_IMAGE:-}" ]; then
    command -v wl-copy >/dev/null || die "CLIP_IMAGE needs wl-copy"
    wl-copy --foreground --type image/png <"$CLIP_IMAGE" &
    clip=$!
fi
sleep 5

out=$dir/memcycle.tsv
printf 'step\tpss_kb\tanon_kb\tfile_kb\tthreads\n' | tee "$out"

record() {
    local step=$1 pid
    pid=$(ui_pid)
    [ "$pid" = "$ui" ] || die "mochi-ui restarted ($ui -> ${pid:-none}); see $dir/mochid.log"
    awk -v step="$step" -v threads="$(ls "/proc/$ui/task" | wc -l)" '
        $1 == "Pss:" { pss = $2 }
        $1 == "Pss_Anon:" { anon = $2 }
        $1 == "Pss_File:" { file = $2 }
        END { printf "%s\t%d\t%d\t%d\t%d\n", step, pss, anon, file, threads }
    ' "/proc/$ui/smaps_rollup" | tee -a "$out"
}

open_step() {
    case $1 in
        control-center) ipc control-center open ;;
        settings) ipc settings open ;;
        launcher) ipc launcher open ;;
        emoji) ipc emoji open ;;
        clipboard) ipc clipboard open ;;
        weather) ipc control-center open weather/page ;;
        performance) ipc control-center open performance/page ;;
        notifications) ipc control-center open notifications/history ;;
        captures) ipc control-center open capture/history ;;
        clipboard-page) ipc control-center open clipboard/history ;;
        # super+c pressed again and again: ends closed.
        toggle)
            for _ in $(seq ${TOGGLES:-10}); do
                ipc control-center toggle
                sleep "${TOGGLE_S:-0.15}"
            done
            ;;
        *) die "unknown step $1" ;;
    esac
}

close_step() {
    case $1 in
        control-center | weather | performance | notifications | captures | clipboard-page) ipc control-center close ;;
        toggle) ;;
        settings) ipc settings close ;;
        launcher) ipc launcher close ;;
        emoji) ipc emoji close ;;
        clipboard) ipc clipboard close ;;
    esac
}

record idle
for cycle in $(seq "$cycles"); do
    for step in $steps; do
        open_step "$step"
        sleep "$open_s"
        if [ -n "${SHOTS:-}" ] && [ "$cycle" = 1 ]; then
            "$UI_TOOLS/shot.sh" "$name" "memcycle-$name/$step" "${SHOT_OUTPUT:-HEADLESS-2}" >/dev/null
        fi
        close_step "$step"
        sleep "$settle_s"
        record "$cycle-$step"
    done
done
sleep 10
record "rest"

# The largest mappings by PSS, summed per file (anonymous ones as [anon]).
awk '
    /^[0-9a-f]+-[0-9a-f]+ / { name = (NF >= 6) ? $6 : "[anon]"; for (i = 7; i <= NF; i++) name = name " " $i; next }
    $1 == "Pss:" { pss[name] += $2 }
    END { for (n in pss) if (pss[n] >= 1024) printf "%8d kB  %s\n", pss[n], n }
' "/proc/$ui/smaps" | sort -rn >"$dir/memcycle-maps.txt"
echo "largest mappings: $dir/memcycle-maps.txt" >&2
head -n 15 "$dir/memcycle-maps.txt" >&2

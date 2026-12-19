#!/usr/bin/env bash
# tools/ui/session.sh NAME        start a headless Sway with two outputs
# tools/ui/session.sh NAME down   stop it (and the mochid and pointer the other scripts started)
#
# Outputs: HEADLESS-1 1600x900 at 0,0 and HEADLESS-2 1280x720 at 1600,0.
# Everything lives in /tmp/mg-NAME. Prints the environment to source:
#   . /tmp/mg-NAME/env
set -euo pipefail
. "$(dirname "$0")/lib.sh"
need_dev_shell "$@"

name=${1:-}
dir=$(session_dir "$name")

if [ "${2:-}" = down ]; then
    stop_pidfile "$dir/pointer.pid" mochi-ui-pointer
    stop_pidfile "$dir/mochid.pid" mochid
    stop_pidfile "$dir/sway.pid" sway
    exit 0
fi
[ -z "${2:-}" ] || die "usage: session.sh NAME [down]"

if [ -f "$dir/sway.pid" ] && pid_is "$(cat "$dir/sway.pid")" sway; then
    echo "session $name is already running" >&2
    cat "$dir/env"
    exit 0
fi

mkdir -p "$dir"/{config,data,state,cache,home}
chmod 700 "$dir"
rm -f "$dir"/wayland-* "$dir"/sway-ipc.*

cat >"$dir/sway.conf" <<CONF
output HEADLESS-1 resolution 1600x900 position 0,0 bg #303446 solid_color
output HEADLESS-2 resolution 1280x720 position 1600,0 bg #303446 solid_color
default_border none
focus_follows_mouse no
xwayland disable
CONF

# A clean environment: nothing from the user's session leaks in.
base_env=(
    env -i
    PATH="$PATH"
    HOME="$dir/home"
    LANG="${LANG:-C.UTF-8}"
    LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}"
    XDG_RUNTIME_DIR="$dir"
    XDG_CONFIG_HOME="$dir/config"
    XDG_DATA_HOME="$dir/data"
    XDG_STATE_HOME="$dir/state"
    XDG_CACHE_HOME="$dir/cache"
    DBUS_SESSION_BUS_ADDRESS="unix:path=$dir/nobus"
)

"${base_env[@]}" WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=2 WLR_LIBINPUT_NO_DEVICES=1 \
    setsid "${MOCHI_SWAY:-sway}" -c "$dir/sway.conf" >"$dir/sway.log" 2>&1 </dev/null &
echo $! >"$dir/sway.pid"

for _ in $(seq 100); do
    socket=$(cd "$dir" && ls wayland-? 2>/dev/null | head -n1 || true)
    ipc=$(cd "$dir" && ls sway-ipc.*.sock 2>/dev/null | head -n1 || true)
    [ -n "$socket" ] && [ -n "$ipc" ] && break
    pid_alive "$(cat "$dir/sway.pid")" || { tail -n 20 "$dir/sway.log" >&2; die "Sway exited"; }
    sleep 0.1
done
[ -n "${socket:-}" ] || die "Sway made no Wayland socket; see $dir/sway.log"

cat >"$dir/env" <<ENV
export XDG_RUNTIME_DIR=$dir
export WAYLAND_DISPLAY=$socket
export SWAYSOCK=$dir/$ipc
export XDG_CONFIG_HOME=$dir/config
export XDG_DATA_HOME=$dir/data
export XDG_STATE_HOME=$dir/state
export XDG_CACHE_HOME=$dir/cache
export HOME=$dir/home
export DBUS_SESSION_BUS_ADDRESS=unix:path=$dir/nobus
export MOCHI_SOCKET=$dir/mochi/mochi.sock
unset DISPLAY HYPRLAND_INSTANCE_SIGNATURE NIRI_SOCKET
ENV
echo "Sway $(cat "$dir/sway.pid") on $dir/$socket. Source this:" >&2
echo ". $dir/env"

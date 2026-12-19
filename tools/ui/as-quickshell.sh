#!/bin/sh
# Stood in for Quickshell so mochid from before the cutover ran mochi-ui:
#   mochid --quickshell tools/ui/as-quickshell.sh
# mochid now starts mochi-ui itself; this stays for older checkouts.
# mochid checks `--version` for Quickshell 0.3.x, then starts the program with
# `--path <shell_dir> --no-color`. exec keeps the PID mochid started, so it
# doesn't take mochi-ui for a foreign UI.
#
# MOCHI_UI_HOST, which mochid sets when `mochi plugins install` built a
# mochi-ui with the plugins' native views that fits them, wins over
# MOCHI_UI and the workspace's debug build.
if [ "$1" = --version ]; then
    echo "quickshell 0.3.1 (mochi-ui stand-in)"
    exit 0
fi
exec "${MOCHI_UI_HOST:-${MOCHI_UI:-$(dirname "$0")/../../target/debug/mochi-ui}}" "$@"

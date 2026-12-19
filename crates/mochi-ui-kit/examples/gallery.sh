#!/usr/bin/env bash
# crates/mochi-ui-kit/examples/gallery.sh NAME
#
# Shows the kit's drawn controls on tools/ui session NAME (start it with
# tools/ui/session.sh NAME) and screenshots HEADLESS-1 into
# /tmp/mg-shots/W0-C/gallery-gpui.png. Build the example first:
#   nix develop -c cargo build -p mochi-ui-kit --example gallery
# Stops only what it started.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
name=${1:?usage: gallery.sh NAME}
dir=/tmp/mg-$name
shots=/tmp/mg-shots/W0-C
# Icon themes live where the user's session says; read-only.
data_dirs=${GALLERY_DATA_DIRS:-${XDG_DATA_DIRS:-/usr/share}}
. "$dir/env"
mkdir -p "$shots"

XDG_DATA_DIRS=$data_dirs "${CARGO_TARGET_DIR:-$root/target}/debug/examples/gallery" HEADLESS-1 >"$dir/gallery-gpui.log" 2>&1 &
pid=$!
sleep 3
grim -o HEADLESS-1 "$shots/gallery-gpui.png"
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true
echo "$shots/gallery-gpui.png"

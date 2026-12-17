#!/usr/bin/env bash
# crates/mochi-ui-kit/examples/gallery.sh NAME
#
# Shows the kit's drawn controls in both renderers on tools/ui session NAME
# (start it with tools/ui/session.sh NAME) and screenshots HEADLESS-1:
# /tmp/mg-shots/W0-C/gallery-qml.png and gallery-gpui.png, and the two side
# by side in gallery-qml-vs-gallery-gpui.png. Stops only what it started.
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

# The QML side: the island folder linked in, and three copies with one line
# changed each.
qml=$dir/gallery-qml
rm -rf "$qml"
mkdir -p "$qml/fonts"
island=$root/crates/mochi-core/qml/island
ln -s "$island" "$qml/island"
for font in InterVariable.ttf MaterialSymbolsRounded.ttf; do
    for d in ${MOCHI_FONTS//:/ }; do
        [ -e "$d/$font" ] && ln -sf "$d/$font" "$qml/fonts/$font" && break
    done
done
cp "$here/gallery-qml/shell.qml" "$qml/shell.qml"
{ echo 'import qs.island'; sed 's/required property Island island/required property var island/' "$island/Bar.qml"; } >"$qml/BarG.qml"
{ echo 'import qs.island'; sed 's/property Island island: null/property var island: null/' "$island/Span.qml"; } >"$qml/SpanG.qml"
{ echo 'import qs.island'; sed 's/if (!Theme.hasSymbols || name === "")/if (true)/' "$island/Symbol.qml"; } >"$qml/SymbolDrawn.qml"

XDG_DATA_DIRS=$data_dirs QT_QPA_PLATFORM=wayland quickshell --path "$qml" --no-color >"$dir/gallery-qml.log" 2>&1 &
pid=$!
sleep 3
grim -o HEADLESS-1 "$shots/gallery-qml.png"
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true

XDG_DATA_DIRS=$data_dirs "${CARGO_TARGET_DIR:-$root/target}/debug/examples/gallery" HEADLESS-1 >"$dir/gallery-gpui.log" 2>&1 &
pid=$!
sleep 3
grim -o HEADLESS-1 "$shots/gallery-gpui.png"
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true

"$root/tools/ui/compare.sh" "$shots/gallery-qml.png" "$shots/gallery-gpui.png"

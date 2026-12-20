#!/usr/bin/env bash
# tools/ui/compare.sh A B [OUT]
#
# Put two PNGs side by side, each labeled with its file name, and print the
# result's path (default: A's directory, named A-vs-B.png).
set -euo pipefail
. "$(dirname "$0")/lib.sh"
need_dev_shell "$@"

a=${1:-}
b=${2:-}
[ -f "$a" ] && [ -f "$b" ] || die "usage: compare.sh A.png B.png [OUT.png]"
out=${3:-$(dirname "$a")/$(basename "$a" .png)-vs-$(basename "$b" .png).png}
case $out in
    "$ROOT"/*) die "comparisons stay out of the repository" ;;
esac
# ImageMagick has no default font here: take fontconfig's sans.
font=$(fc-match -f "%{file}" sans)
label() {
    magick "$1" -background "#202020" -fill white -font "$font" -pointsize 18 \
        label:"$(basename "$1")" -gravity center -append png:-
}
magick <(label "$a") <(label "$b") -background '#ff00ff' -splice 4x0 +append -chop 4x0 "$out"
echo "$out"

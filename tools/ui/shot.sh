#!/usr/bin/env bash
# tools/ui/shot.sh NAME FILE [OUTPUT]
#
# Screenshot session NAME's OUTPUT (default HEADLESS-1) with grim. A relative
# FILE goes under /tmp/mg-shots/, and .png is added when missing:
#   tools/ui/shot.sh w0g idle/pill-qml   ->  /tmp/mg-shots/idle/pill-qml.png
set -euo pipefail
. "$(dirname "$0")/lib.sh"
need_dev_shell "$@"

name=${1:-}
file=${2:-}
output=${3:-HEADLESS-1}
[ -n "$file" ] || die "usage: shot.sh NAME FILE [OUTPUT]"
load_session "$name"
case $file in
    /*) ;;
    *) file=/tmp/mg-shots/$file ;;
esac
case $file in
    *.png) ;;
    *) file=$file.png ;;
esac
case $file in
    "$ROOT"/*) die "screenshots stay out of the repository" ;;
esac
mkdir -p "$(dirname "$file")"
grim -o "$output" "$file"
echo "$file"

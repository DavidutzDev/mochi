#!/usr/bin/env bash
# tools/ui/perfdata.sh NAME   fill session NAME with a heavy user's history
#
# Writes, inside /tmp/mg-NAME only:
#   - SHOTS (default 750) 1920x1080 PNG screenshots and RECORDINGS (default
#     35) short videos in home/Pictures/Screenshots, a minute apart;
#   - NOTES (default 50) saved notifications, most with a picture, in
#     state/mochi/notifications.json, as the notifications module keeps them.
# The clipboard history fills while mochid runs: run `perfdata.sh NAME clip`
# then, which copies CLIPS (default 200) texts and every tenth a picture.
#
# The pictures are a few generated ones under different names: decoding
# costs the same whatever the content, and generating 750 takes long.
set -euo pipefail
. "$(dirname "$0")/lib.sh"
need_dev_shell "$@"

name=${1:-}
dir=$(session_dir "$name")
[ -d "$dir/home" ] || die "no session $name: run tools/ui/session.sh $name first"
shots=${SHOTS:-750}
recordings=${RECORDINGS:-35}
notes=${NOTES:-50}
clips=${CLIPS:-200}
seed=$dir/perfdata-seed
mkdir -p "$seed"

# Eight different screenshots, about 0.4 MB each like real ones.
for i in $(seq 0 7); do
    [ -f "$seed/shot$i.png" ] && continue
    magick -size 1920x1080 "gradient:#30${i}446-#c6a0f6" \
        \( -size 480x270 "plasma:#24273a-#8aadf4" -scale 400% \) -compose overlay -composite \
        -fill '#1e2030' -draw "rectangle 0,0 1920,40" \
        -fill white -pointsize 28 -annotate +30+30 "window $i" -depth 8 "PNG24:$seed/shot$i.png"
done

if [ "${2:-}" = clip ]; then
    load_session "$name"
    command -v wl-copy >/dev/null || die "clip needs wl-copy"
    mochi=${BIN:-$ROOT/target/release}/mochi
    for i in $(seq "$clips"); do
        if [ $((i % 10)) = 0 ]; then
            # Serves the picture until the next copy replaces it; stopped by
            # its own PID.
            wl-copy --foreground --type image/png <"$seed/shot$((i % 8)).png" &
            copier=$!
            sleep 0.5
            kill "$copier" 2>/dev/null || true
            wait "$copier" 2>/dev/null || true
        else
            "$mochi" ipc clipboard copy-text \
                "clipboard entry $i: $(head -c 60 /dev/urandom | base64 | tr -d '\n')" >/dev/null
            sleep 0.05
        fi
    done
    echo "copied $clips entries"
    exit 0
fi

pictures=$dir/home/Pictures/Screenshots
mkdir -p "$pictures"
start=$(date -d '2026-06-01 10:00' +%s)
for i in $(seq "$shots"); do
    at=$((start + i * 60))
    file=$pictures/Screenshot_$(date -d "@$at" +%Y%m%d_%H%M%S).png
    cp --reflink=auto "$seed/shot$((i % 8)).png" "$file"
    touch -d "@$at" "$file"
done
if [ "$recordings" -gt 0 ]; then
    [ -f "$seed/rec.mp4" ] || ffmpeg -loglevel error -f lavfi -i testsrc=size=1920x1080:rate=30 \
        -t 3 -pix_fmt yuv420p "$seed/rec.mp4"
    for i in $(seq "$recordings"); do
        at=$((start + shots * 60 + i * 60))
        file=$pictures/Recording_$(date -d "@$at" +%Y%m%d_%H%M%S).mp4
        cp --reflink=auto "$seed/rec.mp4" "$file"
        touch -d "@$at" "$file"
    done
fi

state=$dir/state/mochi
mkdir -p "$state/notifications"
now_ms=$(($(date +%s) * 1000))
{
    echo '['
    for i in $(seq "$notes"); do
        image=null
        if [ $((i % 6)) != 0 ]; then
            picture=$state/notifications/note$i.png
            magick -size 256x256 "gradient:#8aadf4-#f5a97f" "$picture"
            image="\"$picture\""
        fi
        [ "$i" = 1 ] || echo ','
        printf '{"id":%d,"app":"App %d","icon":"dialog-information","summary":"Message %d from someone","body":"Notification body %d with a longer line of text that wraps onto a second line in the list","urgency":"normal","image":%s,"received_ms":%d}' \
            "$i" $((i % 7)) "$i" "$i" "$image" $((now_ms - (notes - i) * 600000))
    done
    echo ']'
} >"$state/notifications.json"
chmod 600 "$state/notifications.json"
echo "$shots screenshots, $recordings recordings in $pictures; $notes notifications in $state"

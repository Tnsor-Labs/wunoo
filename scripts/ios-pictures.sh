#!/bin/bash
# Pictures of all pages of the app for iPhones and iPads, with devices that are not there, in the simulator.
#     scripts/ios-pictures.sh DIR [phone|small|tablet]       after scripts/ios-app.sh try
# SPEAK is a language, such as pt-PT: then it is all the pages of the small one, where long words have the least room.
# On the computers of GitHub a second simulator hardly answers, so each has one of its own there.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$1; only=${2:-}; mkdir -p "$dir"; dir=$(cd "$dir" && pwd)
app=target/ios/Wunoo.app
runtime=$(scripts/ios-runtime.sh)
# At most so many seconds. A simulator can stop to answer, and then it never does again.
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
wanted=0; broken=0
one() {
    local what=$1 kind=$2 id words page
    shift 2
    [ -z "$only" ] || [ "$only" = "$what" ] || return 0
    wanted=$((wanted + $#))
    # Now and then one never starts, and the next one does.
    for _ in 1 2; do
        id=$(xcrun simctl create "wunoo $what" "$kind" "$runtime") || { echo "no $kind here"; return 0; }
        time within 300 xcrun simctl bootstatus "$id" -b > /dev/null && break
        echo "$kind does not start"
        within 60 xcrun simctl shutdown "$id" || true
        id=
    done
    [ -n "$id" ] || return 0
    within 60 xcrun simctl status_bar "$id" override --time 9:41 --batteryState charged --batteryLevel 100 --wifiBars 3 || true
    within 180 xcrun simctl install "$id" $app || { echo "$kind does not take it"; return 0; }
    # Something that can be given to another device.
    echo "https://wunoo.app" | within 60 xcrun simctl pbcopy "$id" || true
    # It has a lot to do at first.
    sleep 10
    shot() {
        local name=$1; shift
        within 60 xcrun simctl terminate "$id" app.wunoo 2> /dev/null || true
        : > "$dir/seen.log"
        env SIMCTL_CHILD_WUNOO_PRETEND=1 "$@" perl -e 'alarm shift; exec @ARGV' 90 xcrun simctl launch --stderr="$dir/seen.log" "$id" app.wunoo "${words[@]}" > /dev/null || { echo "$what $name does not begin"; return 0; }
        # It says when its first page is there. On a busy machine that has taken more than half a minute.
        for _ in $(seq 180); do grep -q seen "$dir/seen.log" && break; sleep 0.5; done
        grep -q seen "$dir/seen.log" || { echo "$what $name has not opened"; return 0; }
        # Without its code that page is of no use. It may take a moment, but it has to come.
        if [ "$name" = code ]; then
            for _ in $(seq 120); do grep -q drawn "$dir/seen.log" && break; sleep 0.5; done
            grep -q drawn "$dir/seen.log" || { echo "$what $name has no code on it"; broken=1; }
        fi
        sleep 1
        within 60 xcrun simctl io "$id" screenshot "$dir/$what-$name.png" 2> /dev/null || { echo "$what $name cannot be seen"; return 0; }
        echo "$what $name"
    }
    for page in "$@"; do
        words=(-AppleLanguages "(${SPEAK:-en})")
        case $page in
            first) shot first SIMCTL_CHILD_WUNOO_PRETEND=first ;;
            code) shot code SIMCTL_CHILD_WUNOO_PRETEND=code ;;
            chat) shot chat SIMCTL_CHILD_WUNOO_PAGE=messages SIMCTL_CHILD_WUNOO_CHAT=1 ;;
            dark-*)
                within 60 xcrun simctl ui "$id" appearance dark || true
                shot "$page" SIMCTL_CHILD_WUNOO_PAGE="${page#dark-}"
                within 60 xcrun simctl ui "$id" appearance light || true ;;
            cover-*) shot "$page" SIMCTL_CHILD_WUNOO_COVER=1 SIMCTL_CHILD_WUNOO_PAGE="${page#cover-}" ;;
            strong-*)
                within 60 xcrun simctl ui "$id" increase_contrast enabled || true
                if [ "$page" = strong-chat ]; then shot "$page" SIMCTL_CHILD_WUNOO_PAGE=messages SIMCTL_CHILD_WUNOO_CHAT=1
                else shot "$page" SIMCTL_CHILD_WUNOO_PAGE="${page#strong-}"; fi
                within 60 xcrun simctl ui "$id" increase_contrast disabled || true ;;
            large-*)
                words=(-AppleLanguages "(${SPEAK:-fr})")
                within 60 xcrun simctl ui "$id" content_size accessibility-extra-large || true
                shot "$page" SIMCTL_CHILD_WUNOO_PAGE="${page#large-}"
                within 60 xcrun simctl ui "$id" content_size large || true ;;
            fr-*)
                words=(-AppleLanguages '(fr)')
                shot "$page" SIMCTL_CHILD_WUNOO_PAGE="${page#fr-}" ;;
            *) shot "$page" SIMCTL_CHILD_WUNOO_PAGE="$page" ;;
        esac
    done
    within 90 xcrun simctl shutdown "$id" || true
    rm -f "$dir/seen.log"
}
if [ -n "${SPEAK:-}" ]; then
    only=small
    one small "iPhone SE (3rd generation)" now first code messages chat touchpad files settings large-now large-touchpad large-files large-settings large-messages
else
    one phone "iPhone 16 Pro" now cover-now dark-now first code messages chat touchpad files settings fr-now strong-now strong-messages strong-chat strong-touchpad strong-files
    one small "iPhone SE (3rd generation)" now fr-files large-now large-files large-settings large-messages
    one tablet "iPad Air 11-inch (M2)" now first chat dark-files settings
fi
# One that is missing is no reason to stop, but many are.
n=$(ls "$dir" | grep -c '^\(phone\|small\|tablet\)-')
[ "$broken" = 0 ] || exit 1
[ "$n" -ge $((wanted * 3 / 4)) ] || { echo "only $n pictures of $wanted"; exit 1; }

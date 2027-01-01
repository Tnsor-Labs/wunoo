#!/bin/bash
# Pictures of the pages on an iPad and an iPhone that lie on their side, in the simulator.
#     scripts/ios-side.sh DIR [ipad|iphone|small]       after scripts/ios-app.sh try
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p "$1"; dir=$(cd "$1" && pwd); only=${2:-}
id=
trap '[ -z "$id" ] || { xcrun simctl shutdown "$id"; xcrun simctl delete "$id"; } || true' EXIT
turn() {
    local what=$1 r
    [ -z "$only" ] || [ "$only" = "$what" ] || return 0
    id=$(xcrun simctl create "wunoo $what on its side" "$2" "$(scripts/ios-runtime.sh)")
    xcrun simctl bootstatus "$id" -b > /dev/null
    xcrun simctl install "$id" target/ios/Wunoo.app
    # On a slow Mac it is not ready the first time. What starts with TEST_RUNNER_ reaches the test without it.
    for _ in 1 2; do
        r=0
        TEST_RUNNER_SEEN="$dir" TEST_RUNNER_WHAT="$what" xcodebuild test -project apps/ios/Heard/Heard.xcodeproj -scheme Heard \
            -only-testing:Heard/Side -destination "id=$id" -derivedDataPath target/ios/heard > "$dir/$what.log" 2>&1 || r=$?
        [ $r != 0 ] || break
    done
    [ $r = 0 ] || { grep -aE 'error:|failed' "$dir/$what.log" | head -20; tail -n 30 "$dir/$what.log"; return $r; }
    # They come as the screen is built in, which is upright.
    sips -r 270 "$dir/$what"-*.png > /dev/null
    xcrun simctl shutdown "$id" || true; xcrun simctl delete "$id" || true; id=
}
turn ipad "iPad Air 11-inch (M2)"
turn iphone "iPhone 16 Pro"
turn small "iPhone SE (3rd generation)"
ls "$dir"

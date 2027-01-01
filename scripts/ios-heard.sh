#!/bin/bash
# Lets Apple's audit for those who hear the screen, or need large letters, look at the pages of the app, in the simulator.
#     scripts/ios-heard.sh LIST       after scripts/ios-app.sh try. What it finds goes to LIST.
set -euo pipefail
list=$1
here=$(cd "$(dirname "$0")/.." && pwd)
id=$(xcrun simctl create "wunoo heard" "iPhone 16 Pro" "$("$here/scripts/ios-runtime.sh")")
trap 'xcrun simctl shutdown "$id" || true; xcrun simctl delete "$id" || true' EXIT
xcrun simctl bootstatus "$id" -b > /dev/null
xcrun simctl install "$id" "$here/target/ios/Wunoo.app"
r=0
# On a Mac that is slow today the simulator is not ready to be looked at in time. Then once more; what is found counts at once.
for _ in 1 2; do
    r=0
    xcodebuild test -project "$here/apps/ios/Heard/Heard.xcodeproj" -scheme Heard -only-testing:Heard/Heard -destination "id=$id" \
        -derivedDataPath "$here/target/ios/heard" > "$list.log" 2>&1 || r=$?
    grep -a '^heard: ' "$list.log" > "$list" || true
    [ $r != 0 ] && grep -aq 'failed to initialize for UI testing' "$list.log" || break
done
cat "$list"
# It could not even look.
[ -s "$list" ] || tail -n 60 "$list.log"
[ $r = 0 ] || grep -aE 'error:|failed' "$list.log" | head -20
exit $r

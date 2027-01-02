#!/bin/bash
# Tries the app on a Mac that nobody uses, such as a machine at GitHub: two of them on one computer pair,
# and send something to each other. Pictures of that go to the folder "seen". $1: the program.
set -euo pipefail
exe=$1
top=$(mktemp -d)
mkdir -p seen
pids=()
trap 'kill ${pids[@]+"${pids[@]}"} 2>/dev/null || true' EXIT

shot() { screencapture -x "seen/$1.png" || echo "no picture of the screen"; }
# One of the two, with a home of its own.
as() { local who=$1; shift; WUNOO_HOME="$top/$who" "$exe" "$@"; }
until_() {
    local what=$1 end=$((SECONDS + 30)); shift
    until "$@" > /dev/null 2>&1; do
        if [ $SECONDS -gt $end ]; then shot failed; echo "not within 30 s: $what"; tail -40 seen/*.log; exit 1; fi
        sleep 0.3
    done
    echo "ok: $what"
}
knows() { as "$1" status | python3 -c "import json,sys; sys.exit('$2' not in [d['name'] for d in json.load(sys.stdin)['devices']])"; }

# Whether a program has a window on the screen.
cat > "$top/there.swift" << 'END'
import CoreGraphics
import Foundation
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
let there = all.contains { "\($0["kCGWindowOwnerPID"]!)" == CommandLine.arguments[1] && ($0["kCGWindowLayer"] as! Int) == 0 }
exit(there ? 0 : 1)
END
swiftc "$top/there.swift" -o "$top/there"

for who in Anna Ben; do
    mkdir -p "$top/$who" "$top/$who-gets"
    printf '{ "name": "%s", "download_dir": "%s" }' $who "$top/$who-gets" > "$top/$who/settings.json"
    WUNOO_HOME="$top/$who" WUNOO_LOG=info,wunoo=debug "$exe" 2> seen/$who.log &
    pids+=($!)
    until_ "$who is there" as $who status
done
# The moment its window is there, the page in it has to be whole, with the code.
until_ "the window is there" "$top/there" "${pids[1]}"
shot window
sleep 3
shot window-later
link=$(as Anna pair | grep -o "wunoo://[^' ]*")
as Ben pair "$link"
until_ "Anna knows Ben" knows Anna Ben
until_ "Ben knows Anna" knows Ben Anna
# What its window does meanwhile, in case it is late.
sample "${pids[1]}" 2 -mayDie -file seen/Ben.sample.txt > /dev/null 2>&1 || true
shot paired
sleep 6
shot later

# The field for everything, over whatever is in front. And then that is in front again.
front() { lsappinfo info -only name "$(lsappinfo front)" | grep -q "\"$1\""; }
echo one > "$top/one.txt"
open -a TextEdit "$top/one.txt"
until_ "another program is in front" front TextEdit
as Anna type
until_ "one can just type" grep -q "for everything has the keys" seen/Anna.log
sleep 2
shot type
as Anna type
until_ "the other program is in front again" front TextEdit
osascript -e 'quit app "TextEdit"' || true

big="$top/a file, with ä and 👍.bin"
head -c 50000000 /dev/urandom > "$big"
as Anna send "$big" --to Ben
came() { local f; f=$(find "$top/Ben-gets" -name '*.bin'); [ -n "$f" ] && cmp "$f" "$big"; }
until_ "the file is there, and whole" came

# "Send with Wunoo", as the Finder asks for it. Which of the two is asked is up to the Mac.
echo "by the Finder" > "$top/by the Finder, ä.txt"
app=${exe%/Contents/MacOS/*}
if [ -d "$app" ]; then
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
    /System/Library/CoreServices/pbs -update || true
    serve() {
        [ -z "$(find "$top" -path '*-gets/*' -name 'by the Finder*')" ] || return 0
        osascript -l JavaScript - "$top/by the Finder, ä.txt" << 'END'
ObjC.import("AppKit");
function run(files) {
    const board = $.NSPasteboard.pasteboardWithUniqueName;
    board.clearContents;
    board.writeObjects($([$.NSURL.fileURLWithPath(files[0])]));
    if (!$.NSPerformService("Send with Wunoo", board)) throw new Error("nobody does that");
}
END
        sleep 1
        [ -n "$(find "$top" -path '*-gets/*' -name 'by the Finder*')" ]
    }
    until_ "what the Finder gives is sent" serve
fi
sleep 1
shot sent
as Anna status | python3 -c "
import json,sys
s=json.load(sys.stdin)
print({k: v for k, v in s.items() if k in ('battery','volume','toast')})"
# Nothing is to do for either any more.
sleep 5
sample "${pids[0]}" 2 -mayDie -file seen/Anna.sample.txt > /dev/null 2>&1 || true
ps -o rss=,%cpu=,command= -p "${pids[0]}" -p "${pids[1]}"
for who in Anna Ben; do as $who quit; done
for p in "${pids[@]}"; do wait "$p" || { echo "it broke at its end"; exit 1; }; done
pids=()
echo "ok: both have ended"

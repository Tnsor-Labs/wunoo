#!/bin/sh
# Pictures of the pages with made-up devices, on the emulator that runs, into the folder $2. $1 is the
# APK for trying out (assembleDebug), as only that one has them. $3: only those whose names contain it.
# HEARD is a folder for what a screen reader finds on each. SPEAK is a language, such as pt-PT, whose
# words may be longer.
set -eu
apk=$1 to=$2 only=${3:-}
mkdir -p "$to"
adb install -r -g "$apk" >/dev/null
[ -z "${SPEAK:-}" ] || adb shell cmd locale set-app-locales app.wunoo --user 0 --locales "$SPEAK"
adb shell settings put secure immersive_mode_confirmations confirmed
# Another program there may not answer, and Android would say so on top of every page.
adb shell settings put global hide_error_dialogs 1
# Or the first ones are of a screen that is off.
adb shell svc power stayon true
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard

# One of them: how it is called, what is there, the page, whether it is dark, and what is typed.
# TAP: what is tapped first.
# CARRY: a finger rests at the first two numbers, and goes to the last two without letting go.
take() {
    case "$1" in *"$only"*) ;; *) return 0 ;; esac
    adb shell cmd uimode night "$4" >/dev/null
    adb shell am start -W -S -n app.wunoo/.GalleryActivity --es what "$2" --ei tab "$3" ${5:+--es wish "$5"} >/dev/null
    # Until the keyboard is there, too.
    [ -z "${5:-}" ] || sleep 3
    if [ -n "${TAP:-}" ]; then
        sleep 2
        adb shell input tap $TAP
    fi
    if [ -n "${CARRY:-}" ]; then
        set -- "$1" $CARRY
        sleep 2
        # All in one shell there: each of them takes a moment to begin.
        adb shell "input motionevent DOWN $2 $3; sleep 1; input motionevent MOVE $(($2 + 30)) $(($3 + 30)); input motionevent MOVE $4 $5"
    fi
    # A black one is a few kilobytes: nothing has been drawn yet.
    for i in 1 2 3 4 5 6; do
        sleep 2
        adb exec-out screencap -p > "$to/$1.png"
        [ "$(wc -c < "$to/$1.png")" -gt 25000 ] && break
    done
    [ -z "${CARRY:-}" ] || adb shell "input motionevent MOVE 2 2; input motionevent UP 2 2"
    # What a screen reader finds there, for android-heard.py.
    if [ -n "${HEARD:-}" ]; then
        mkdir -p "$HEARD"
        adb shell uiautomator dump /data/local/tmp/heard.xml >/dev/null 2>&1 && adb exec-out cat /data/local/tmp/heard.xml > "$HEARD/$1.xml" && echo "$dpi" > "$HEARD/$1.dpi" || echo "$1: not heard"
        adb shell rm -f /data/local/tmp/heard.xml
    fi
    if ! adb shell pidof app.wunoo >/dev/null; then adb logcat -d -b crash | tail -n 40; echo "$1: it is gone" >&2; exit 1; fi
}

# A phone of today, a small one with large letters, one with the largest that Android has, a tablet on its side.
for size in "phone 1080x2400 420 1.0" "small 720x1280 320 1.3" "large 720x1600 320 2.0" "tablet 2000x1200 240 1.0"; do
    set -- $size
    dpi=$3
    adb shell wm size "$2"; adb shell wm density "$3"; adb shell settings put system font_scale "$4"
    sleep 2
    take "$1-now" several 0 no
    take "$1-now-dark" several 0 yes
    [ "$1" != phone ] || ( CARRY="158 635 700 1124"; take phone-carried several 0 no )
    take "$1-one" one 0 no
    take "$1-plain" plain 0 no
    take "$1-away" away 0 no
    take "$1-first" first 0 no
    take "$1-code" first 1 no
    take "$1-give" give 0 no
    take "$1-send" send 0 no
    take "$1-wish" several 0 no desk
    take "$1-touchpad" several 1 no
    take "$1-files" several 2 no
    take "$1-find" find 2 no
    take "$1-settings" several 3 no
    take "$1-call" call-rings 0 no
    take "$1-call-here" call-here 0 no
done
# For whoever asked Android for more contrast: nothing may be without an edge. Android 14 has a wish of its own for it.
if [ "$(adb shell getprop ro.build.version.sdk | tr -d '\r')" -ge 34 ]; then more=contrast_level; else more=high_text_contrast_enabled; fi
dpi=420
adb shell wm size 1080x2400; adb shell wm density 420; adb shell settings put system font_scale 1.0
adb shell settings put secure "$more" 1
sleep 2
for dark in no yes; do
    [ $dark = no ] && name=strong || name=strong-dark
    take $name-now several 0 $dark
    take $name-send send 0 $dark
    take $name-wish several 0 $dark desk
    take $name-touchpad several 1 $dark
    take $name-files several 2 $dark
    take $name-settings several 3 $dark
done
adb shell settings delete secure "$more" >/dev/null
# DeX, or another large screen: nothing may be pulled wide there.
dpi=160
adb shell wm size 1920x1080; adb shell wm density 160; adb shell settings put system font_scale 1.0
sleep 2
take dex-now several 0 no
( CARRY="555 280 1313 843"; take dex-carried several 0 yes )
take dex-one one 0 no
take dex-plain plain 0 yes
take dex-first first 0 yes
take dex-send send 0 no
take dex-touchpad several 1 no
take dex-files several 2 no
take dex-find find 2 no
take dex-settings several 3 no
( TAP="1150 117"; take dex-known several 3 yes )
# Whoever holds it on its side has to find the button that ends the call, too.
dpi=320
adb shell wm size 1280x720; adb shell wm density 320; adb shell settings put system font_scale 1.3
sleep 2
take side-now several 0 no
take side-touchpad several 1 no
take side-call call 0 no
take side-call-here call-here 0 no
take side-call-rings call-rings 0 yes
# French has the longest words: once more on the small one with large letters. Android 13 knows how.
if adb shell cmd locale set-app-locales app.wunoo --locales fr-FR >/dev/null 2>&1; then
    dpi=320
    adb shell wm size 720x1280; adb shell wm density 320; adb shell settings put system font_scale 1.3
    sleep 2
    take small-fr-now several 0 no
    take small-fr-one one 0 no
    take small-fr-first first 0 no
    take small-fr-give give 0 no
    take small-fr-send send 0 no
    take small-fr-touchpad several 1 no
    take small-fr-files several 2 no
    take small-fr-settings several 3 no
    adb shell cmd locale set-app-locales app.wunoo --locales "''" >/dev/null 2>&1 || true
fi
adb shell wm size reset; adb shell wm density reset; adb shell settings put system font_scale 1.0; adb shell cmd uimode night no >/dev/null
ls "$to"

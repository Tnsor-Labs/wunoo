# Wunoo

All your devices, working as one. No device is the main one: start a video here and
continue it there at the same second, send files, answer messages and calls, share the
clipboard. Everything goes directly between your own devices, encrypted, with no account
and no server.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/wunoo-dark.webp">
  <img alt="Wunoo on a computer and on a phone. Each shows all devices, and what plays on every one of them." src="docs/pictures/wunoo-light.webp">
</picture>

Today that means computers with Linux and phones with Android, as many of each as you like, and
since December 2026 a first version for Windows. There are first apps for the Mac, the iPhone and HarmonyOS,
too, which nobody has used on a real one yet; see [the roadmap](docs/ROADMAP.md). Would you like to help?
[Here is how](CONTRIBUTING.md). What we measured on the way, above all on slow links, is in
[what we found out](docs/RESEARCH.md).

| Just type what you want | Answer from any device | Files, wherever they are |
|---|---|---|
| ![One field: ring a phone, call somebody, continue a song elsewhere](docs/pictures/just-type.png) | ![A conversation of the phone on the computer, in the dark](docs/pictures/messages.png) | ![The latest photos of all phones, and what is on its way](docs/pictures/files.png) |

These devices and people are made up, and the colours are those of the cover of what plays.

## What it does

| | |
|---|---|
| **All devices in one place** | Pair once: a new device joins all the ones you have. Every device shows what every other one plays, as it happens. |
| **Hand it on** | No store and no mobile data needed: a phone or a computer with Wunoo gives it to an Android phone beside it. That one scans a code with its camera and gets the app straight from the first, over the Wi-Fi they share or a hotspot. The installers for Windows and Linux bring the app for phones with them, so one download is enough for all. Only while the code is shown. |
| **Also without a network** | If no network leads from one device to the other, because there is no Wi-Fi or each is in another one, they stay together by Bluetooth: messages, calls, the clipboard, even screens, only slower. It takes over by itself, and gives way as soon as there is a network again. The two have to be paired by Bluetooth once. |
| **Also away from home** | Switch on "Reach this computer from anywhere" on the computer and its counterpart on the phone, and they stay together when you go out: answer what comes in, get the file you forgot, see the screen at home. Still with no account and no server of ours: the computer asks your router for a way in, and only your own devices get an answer there, all others find nothing. Where the router or the provider lets nothing in, both call each other at the same moment. They find each other through the public directory of BitTorrent, where only they can read the address. Off until you switch it on. Some networks still do not allow it. New, and so far tried in a small internet on one machine, not yet with a real home. |
| **Where you already look** | What plays elsewhere sits in Android's control centre and notifications, in the sound menu and tray on Linux, and where Windows shows what is playing, under its media keys too, with its cover, play and pause, and "Continue here". A home screen widget does the same, with the cover across all of it. Cards take the colours of the cover, and the rest of the app blends in or, if you prefer, they are blue for the device you hold and yellow for the others. Each device's card has its volume; on some phones, Xiaomi's for one, the volume keys set it too while the other device plays. |
| **Just type** | One field for everything: press Ctrl+K on the computer, or simply start to type, and tap the keyboard sign on the phone. "ring" rings, "lock lap" locks the laptop, "call ana" calls, "copy see you at nine to desk" puts that on the clipboard there, "find invoice" looks for it, and a link opens on the device you choose. A wrong letter does no harm. No assistant listens and nothing you type is kept: it is matched on the device itself. |
| **Photos** | The latest photos and screenshots of your phones, on every other device. New ones turn up within seconds; one click gets and opens them. On a large screen they stand on the first page, too, unless you close them there. If you like, a computer keeps whatever you take from then on, in its folder for pictures, sorted by month: by itself, over your own network, and with nobody in between. What you take while you are out comes once you are back, or from any Wi-Fi if your computer can be reached from anywhere. |
| **Look through your devices** | Open the folders of a phone from another device, see what is in photos and videos, find a file by name, and get it or a whole folder. Or look on all of them at once: type a part of the name, and whoever has it answers, this device as well, so you need not know where it is. Phones share their files once you allow it; computers share nothing until you choose a folder. |
| **Files where they are** | The folders of a phone, right in the file manager of the computer and in every window that opens a file; those of a computer, in every app of the phone that lets you choose one. Attach a photo that is still on the phone, or play a film that is on the computer: only what is read is sent (to Windows all of the file, [as it makes mistakes otherwise](docs/RESEARCH.md#windows-sometimes-copies-zeros)), and a folder full of photos shows small ones first. Whatever you tap in Wunoo opens where it is, too, and one button gets a copy. |
| **Work on them there** | If you say yes to it on a device, its files can also be changed from the others, with the programs you have: write on the computer in a document that is on the phone, sort its photos into folders with the mouse, or save to the computer out of any app of the phone. A large file is copied there at once, and does not come over the network for that. What is deleted that way goes into the bin of the device it is on: *Undo* in the file manager brings it back, and so does *Put back* on the phone. |
| **Continue anywhere** | Moves what is playing, with its position, to or from this device, or between two others. Take the cover and drop it on the device that should go on: with the mouse on a computer, and on a phone after resting a finger on it. Or press the button. The first device pauses only once the second has opened it. |
| **Files** | Drag them towards the edge of the screen: your devices come in there, each in its own shape, and the one you let go over gets them. That goes for a picture out of a page and for what came with a mail, too. A link opens there, and a text can be pasted there. In the window of Wunoo it is the same: drop them on the card of a device. Or send files from the app, the file manager, or Share on the phone, where each device has its own button. Resumes after a lost connection, waits for a device that is away, and goes on after a restart of the computer. Files sent from a phone need Wunoo to keep running on it until they arrive. A notification there shows how far they are, and can stop them; from Android 16 on, that is in the status bar and on the locked screen, too. |
| **Messages** | WhatsApp, SMS, Telegram, Signal and any other app whose notifications have a Reply button. Tested with SMS and a stand-in chat app; with a real WhatsApp account, conversations come in and replies go out, but it is early days. |
| **On whichever device you hold** | A phone can show what comes in on another phone, and answer it, and say who is calling there. An answer that did not get through says so and can be sent again. It can show the notifications of a computer, too: only while nobody is at that computer, and gone again when you are back. Off until you turn it on in the phone's settings. |
| **Calls** | See who is calling, with their photo; answer, silence, mute, hang up, dial, search contacts. Music on the computer pauses. With several phones, choose which one calls. Calls inside WhatsApp, Telegram and other apps are shown and answered the same way. |
| **Move a call** | Talk on the computer, move to another computer, and go back to the phone, without hanging up. Over Bluetooth; if that is off on the phone, Wunoo leads you to the switch, and the call moves as soon as it is on. Tried with a real WhatsApp call, not yet with a normal one. |
| **One sound everywhere** | What plays on one device comes out of several at the same moment: the computer, the phone in the kitchen, the tablet next door. One tap begins it, or type "play everywhere". Each device knows how long its own loudspeaker takes, and all wait for the one with the slowest link. Computers, Android phones, iPhones and iPads can play along. New, and not yet tried in a real room. The part for HarmonyOS is written, but has not run on a device yet. |
| **A call on any device** | Take the call of one phone on another phone, or on a computer without Bluetooth, and hand it on from there. A computer with Linux near the phone fetches the sound by Bluetooth and passes it on over the network. New, and so far only tried with emulated phones. |
| **Screens** | See the screen of any device on any other, live, or show yours there. It stays quick and readable on slow links too: only what changed is sent, as sharp as it can be there in time, and the rest of the sharpness follows. If it is the Wi-Fi of your computer that holds it up, because it dozes off to save power or keeps looking for other networks, Wunoo notices, says so and puts it right with one click. The device that is shown asks first, every time, and says for as long as it lasts who sees it. If the link breaks in between, the picture comes back by itself as soon as there is one again. The window with the other screen has nothing else in it, so that a call can share it. Its sound can come along: one tap, and the video on that screen is heard where you look, and there again when you are done. |
| **A second monitor** | "Use as second monitor" in the menu of a phone, a tablet or another computer, and it is one: Linux makes a new monitor in the shape of that screen, beside your own, and windows can be moved there. It takes fingers, too. The desktop asks once whether that is fine. For now with GNOME on Wayland. |
| **A wireless display** | A computer can be the display of a phone that has no Wunoo: "Be a wireless display" in Devices, then choose Wunoo on the phone. A Samsung shows DeX there, without a cable, others their screen, with sound, and mouse and keyboard work on it where the phone allows that. The computer asks before anything is shown, stays in its own Wi-Fi meanwhile, and on Linux takes the password once to set it up. Films that are copy-protected stay black. Tried with DeX on a Galaxy S21 Ultra; the same without Wunoo, as a script, is in [tools/wireless-display](tools/wireless-display). |
| **Use what you see** | Click, scroll and type in that window, and it is done there. A finger on the picture works too: on a phone it is a finger, and two are two; on a computer it clicks, drags and scrolls, with a keyboard that has the keys phones lack. Two fingers on the touchpad of a computer, or the wheel with Ctrl, bring a map or a photo on the phone closer. Only while the screen is shown, and a phone has to allow it once, in Android's settings for accessibility. Files dropped on the window are sent to that device. |
| **One mouse for all** | Push the pointer over the edge of the screen and it goes on to the phone or the computer that lies there, and the keyboard goes with it. Push it back, and both are here again. Nothing is sent but what your hand does: you look at the device itself. Say once in Devices where each one lies, by dragging it to that side of a small picture of your screen. |
| **Keep a picture** | One button in that window, or on the phone, keeps what is to be seen: the page somebody holds into the camera, or what is on the other screen. On a computer it goes to the downloads and can be pasted right away, on a phone it goes to the photos. |
| **How they are doing** | Each device shows the battery of all the others, laptops too, and how well a phone hears its mobile network. The computer says when the battery of a phone in the other room runs low. |
| **Lock, sleep, light** | Lock a computer from any other device, send it to sleep or turn it off, also from the phone's quick settings. Unlock it with your finger on the phone, if you allow that on the computer. It can also lock itself when you walk away with your phone. What played goes along: the phone offers to continue it, and when you are back the computer does. Lock a phone or turn on its light from the computer. |
| **Start programs** | Choose programs or commands of a computer in its settings, and start them from your phone. With its screen on the phone you can go right on and use them. |
| **A phone as camera** | In a call on your computer, choose "Wunoo camera" and say yes on the phone: it sees better than most laptops, and can stand anywhere in the room. Flip it, zoom in or stop on the phone while the call goes on. A phone that gets hot sends fewer and smaller pictures, before its system ends the call and the hotspot with it. It works in any program, and is set up once in Settings. Or just look through it from another device. The other way around as well: see from your phone what the camera of your computer sees, and hear what goes on there, once somebody has agreed to each. With several cameras, choose which one, also in between. |
| **A phone as microphone** | "Microphone of Pixel 9" is in the list of every program on your computer, with nothing to set up. Choose it, or "Use its microphone" in the phone's menu while a call is going on. Say yes on the phone, and lay it in front of you or hand it around the table. Mute it with a tap. As soon as no program records any more, the phone has it back. |
| **Slides** | The phone turns the pages of a presentation, by touch or with its volume keys, and shows the time. |
| **Clipboard** | Copy on one device and paste on another, text as well as pictures: a part of the screen on the computer, then paste it into a chat on the phone. Between computers files and whole folders, too: copy them in the file manager of one, and paste them in that of the other. On a phone you find them wherever an app lets you choose a file, such as to send it in a chat, and one tap in Wunoo gets them. A phone does not let apps look at its clipboard in the background, so there it takes one tap in the control centre. |
| **Touchpad, keyboard, find my phone** | |
| **In your language** | English, Spanish, French and Portuguese so far, on computers, phones and in the browser, as each is set or as you choose. "Just type" understands the words of each, and English with them. [One file](CONTRIBUTING.md#another-language) makes another language. |
| **For your eyes and hands** | Windows are as large as you have set text in Windows or GNOME, and Ctrl with + or − makes everything larger still. All of it can be used with keys alone and says its names to those who hear the screen. Whoever asks their computer or phone for more contrast, or for less movement, gets it here, too. HarmonyOS does not tell apps about contrast, so there it is a switch in Wunoo. |

## Status

| Platform | |
|---|---|
| Android 11+ | Works |
| Linux, X11 | Works |
| Linux, Wayland | Works, tried with GNOME 46. The desktop asks once before others can see or use the computer. Before its own mouse can go over to them it asks after each login, and only newer desktops remember the answer. Background clipboard depends on the desktop |
| Windows 10 and 11 | New, and tried little so far. There are devices, files both ways, messages and calls of the phone with answers, music and videos, texts and pictures on the clipboard, the browser extension, folders of other devices in Wunoo's window and in the Explorer, screens and cameras of other devices with their sound, the screen of the computer on other devices, where it can be heard and used, and DeX of a Samsung with mouse and keyboard, and one mouse for it and the others. Talking on it in a call of the phone is there, but nobody has tried it with a real one yet. Files that were copied on another device can be pasted in the Explorer, and come over only then; programs that take nothing but files on this computer, as some chats do, cannot paste them. What is deleted from another device goes into its bin. Things can be dragged to the edge of the screen, for the devices that come in there. On Windows 11 the camera of a phone is in the list of every program, tried with real programs on computers of GitHub only. Where there is no network it goes by Bluetooth, which nobody has tried with a real radio yet. What comes in on the computer is shown on the phone while nobody is there, where Windows allows that. Not yet: the phone as microphone |
| Computer to computer | Works between Linux machines |
| Phone to phone | Works between two emulated phones; not tried on two real ones |
| Browsers | Extension for Chrome, Edge, Brave and Firefox. Optional: gives exact links and positions |
| macOS 13+ | A first one. GitHub builds it and opens it with every change, and nobody has used it on a Mac of their own yet. It is meant to do devices, files both ways, messages with answers, the clipboard, Music and Spotify, volume, screens both ways with sound, mouse and keyboard, one mouse for all devices, where Command does what Ctrl does elsewhere, *Send with Wunoo* in the Finder, and the folders of other devices there, so far only to read. Not yet: calls, dragging, and the phone as camera or microphone |
| iOS and iPadOS 16+ | Just begun. GitHub builds it and tries it in the simulator, and it has not run on a real iPhone yet. It is meant to do devices, files both ways, Share from any app, links and texts, what plays elsewhere and bringing it here or to a third device, messages and calls of other phones with answers, touchpad and keyboard, folders of other devices, and their screens and cameras with sound, also as a second monitor. Siri and Shortcuts can ring a device, pause what plays there, or bring it here. iOS stops an app soon after one leaves it, so it is there while it is open, or while one shares something |
| HarmonyOS | A first app, built with every change by `scripts/harmony-app.sh`. It is meant to do devices, files both ways, what plays elsewhere and bringing it here or to a third device, messages and calls of other phones with answers, folders of other devices, and their screens and cameras with sound, to look at and to use. Nobody has tried it on a device yet, and to install it an account at Huawei is needed, which signs it |

## Try it

Computer:

    cargo run --release -p wunoo-desktop      # opens the window with the pairing code
    target/release/wunoo install              # menu entry, autostart, file manager, browser link

The video of screens is much faster if `nasm` is installed when it is built. It is optional.

Or as a package for Debian, Ubuntu and Mint: `scripts/deb.sh`, then `sudo apt install
./target/wunoo_*.deb`. It starts with every session. For Fedora and openSUSE it is `scripts/rpm.sh`
and `./target/wunoo-*.rpm`, with `dnf install` or `zypper install`.

On Windows the first two lines are the same, with the build tools of Visual Studio. There is an installer
with every [build](https://github.com/Tnsor-Labs/wunoo/actions/workflows/build.yml) under *wunoo-windows-setup*,
and one for computers with ARM under *wunoo-windows-arm-setup*. They need no administrator. As they are not signed yet,
Windows warns about them.

On a Mac, `scripts/mac-app.sh` makes `target/Wunoo.app` and a disk image, which is also with every
[build](https://github.com/Tnsor-Labs/wunoo/actions/workflows/apple.yml) under *wunoo-mac* or, for Macs with Intel,
*wunoo-mac-intel*. Drag Wunoo to the programs and open it from there. Apple does not know who made it, so the
first time macOS refuses: System Settings, Privacy & Security, "Open Anyway". Wunoo asks for the screen
and for the use of mouse and keyboard only when another device wants them.

Phone (needs the Android SDK and NDK):

    rustup target add aarch64-linux-android x86_64-linux-android
    cd apps/android && ./gradlew :app:installDebug     # JDK 17 or 21

Then open Wunoo on both and scan the code. On the phone, Settings lists each permission
with what it is for; all of them are optional.

Android blocks notification access for apps installed from a file. If the switch is
greyed out: phone Settings, Apps, Wunoo, the three-dot menu, "Allow restricted settings".

iPhone or iPad (needs a Mac with Xcode 16 or newer):

    scripts/build-ios-core.sh                          # the core, and what Swift has to know of it
    open apps/ios/Wunoo.xcodeproj                      # choose your account under Signing, then Run

Apple only lets apps onto a phone that somebody has signed, a free account does. It wants names of your own for the app
and its group, both in `apps/ios/App.xcconfig` and `Share.xcconfig`.

Browser extension: open `chrome://extensions`, turn on developer mode, "Load unpacked",
choose `apps/browser-extension`.

A firewall on the computer is normally fine: while the pairing code is shown, and later to
reconnect, the computer calls the phone. If pairing still fails, or reconnecting is slow,
allow it: `sudo ufw allow 47474/udp`.

To talk on the computer, and to stay connected where the two share no network, pair the phone
with it in the system's Bluetooth settings, once.
Wunoo connects the sound of the two only for the call: the phone keeps the rest, unless you choose the computer as its speaker in Settings. The Calls page says what is still missing. On Linux, the computer needs PipeWire for its sound. On Windows, choose "Set up" on the Calls page once; it asks for an administrator, as Windows lets only programs with a certificate do that. Turn off calls in Phone Link if you use it, or the two take them from each other.

Another phone, or a computer without Bluetooth, can have the call too: through a computer with Linux that is near the phone and paired with it as above. All three have to be paired with each other in Wunoo.

Xiaomi phones stop apps in the background unless Autostart is on for them; Wunoo's settings
show the switch there.

## Command line

The window is not needed; `wunoo --headless` runs without one.

    wunoo status                     wunoo send photo.jpg folder/
    wunoo continue                   wunoo take
    wunoo open https://example.com   wunoo reply "<chat>" "On my way"
    wunoo call 600111222             wunoo ring
    wunoo talk                       wunoo talk --back            wunoo mute
    wunoo photo                      wunoo volume 40 --on "Pixel 9"
    wunoo type                       # the field that does anything, over what is in front
    wunoo ls Documents               wunoo get Documents/notes.txt
    wunoo find invoice               wunoo status    # what was found, on all of them
    wunoo share ~/Public             wunoo share          # stop sharing
    wunoo share ~/Public --changes   # the others may also change what is in it
    wunoo folders "Pixel 9"          wunoo folders "Pixel 9" --off   # in the file manager
    wunoo see "Pixel 9"              wunoo screen --to "Pixel 9"    wunoo screen --stop
    wunoo monitor "Galaxy Tab"       # one more monitor of this computer, or no longer
    wunoo screen --call              # to those you talk to in an app on the phone
    wunoo see --camera "Pixel 9"     wunoo camera         # for all programs on this computer
    wunoo display                    wunoo display --stop   # a wireless display for DeX and others
    wunoo do lock --on "Laptop"      wunoo do light --on "Pixel 9"
    wunoo allow Firefox              wunoo allow Backup --command "rsync -a ~/docs /mnt"
    wunoo allow Backup --no          wunoo allow          # what your devices may start here

With several devices, say which: `wunoo send photo.jpg --to "Pixel 9"`,
`wunoo take --from "Pixel 9"`, `wunoo ring "Pixel 9"`. From one device to another:
`wunoo take --from "Pixel 9" --to "Work laptop"`.

## Help build it

Wunoo is made in public, and there is room for you, whether you write code or not. What helps most is a device we do not
have: [try Wunoo on yours, and tell us how it went](https://github.com/Tnsor-Labs/wunoo/issues/new?template=device_report.yml).

- [CONTRIBUTING.md](CONTRIBUTING.md): where to start, how to get it running, where things are, and what we look at
- [Good first issues](https://github.com/Tnsor-Labs/wunoo/contribute), and
  [all where help is wanted](https://github.com/Tnsor-Labs/wunoo/issues?q=is%3Aopen+label%3A%22help+wanted%22)
- [docs/ROADMAP.md](docs/ROADMAP.md): where it goes, and in which order

Every push and every pull request builds and tests all of it, see `.github/workflows`: the packages for Linux, the
installers for Windows, the APK for Android and the browser extension can be fetched there for two weeks.

Tests: `cargo test`. `cargo test -- --ignored` adds one that searches YouTube.

## Licence

Copyright (C) 2026 Tnsor Labs, Lda

Wunoo is free software under the [GNU General Public License, version 3](LICENSE). You may use,
change and pass it on, also for money. Whoever you give it to, changed or not, must get the source
code under the same licence. It comes without any warranty.

To make something of it that is not under the GPL, such as a closed product, you need another
licence. Please ask first, with an issue in this repository. See also
[how to contribute](CONTRIBUTING.md).

### What it is made with

The interface font, Familjen Grotesk, is under the SIL Open Font Licence. Slint, used for
the desktop window, is used under the GPL here. A closed version would need its
royalty-free licence (which asks for attribution) or its commercial one.

The computer makes the video of screens with its graphics chip (VA-API) and reads it with the
libavcodec that is installed. Where one of them is missing it uses Cisco's OpenH264, built from
source (BSD). H.264 and HEVC are covered by patents: Cisco pays for those of H.264 only for the
binaries it hands out itself. Look into that before distributing. Phones use the video chip they
come with.

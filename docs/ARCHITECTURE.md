# Architecture

One Rust core does everything two devices must agree on. Each platform adds a native
interface and the parts only its operating system can provide.

    Android (Kotlin, Compose) ─┐
    iOS (Swift, SwiftUI) ──────┤ UniFFI ─┐
    HarmonyOS (ArkTS) ─────────┘         ├─ wunoo-core
    Linux, Windows, macOS (Slint) ───────┘

**Why Rust and native, not Flutter or React Native.** Nearly everything here is about the
operating system: notification listeners, media sessions, call control, share sheets. A
cross-platform interface would still need all of that in native code. The core, which is
worth sharing, is shared.

## Core

| Module | |
|---|---|
| `identity`, `tls` | An Ed25519 key per device. The device id is the hash of its public key. TLS 1.3 checks both sides against the paired ids. |
| `discovery` | mDNS, last known addresses, and addresses in pairing links. |
| `net`, `node` | One QUIC connection per pair, kept alive and re-established. `Node` is the whole API: calls in, events out. |
| `pairing` | One-time link, or a six-digit code compared by eye. |
| `pipe` | Makes anything that carries bytes pass for a network, such as Bluetooth. |
| `pictures` | Lets each cover, face or sign of a program go over once, however often it is part of a message. |
| `transfer` | A stream per file, checked with BLAKE3, resumed from what is on disk. The sender keeps its queue in `sending.json` and the receiver notes what arrived under `arriving/`, so either may restart. Files handed over as open descriptors (Android) cannot be opened again and are not kept. |
| `colours` | Counts all colours of an app out of two covers, for light and dark, so that words can be read on each of them. |
| `wishes` | Says what a few typed letters may mean, with all that is around. |
| `handoff` | Turns "this player, this title" into a link others can open at a position. |

## One group

Devices are paired once. When two pair, each tells its other devices who joined, and they
trust the newcomer because a device they trust vouches for it. Removing a device removes it
everywhere. For each device the latest news wins, so it does not matter in which order
devices hear it, or that some were away. A device that was introduced but does not know
us is tried for a day, then dropped.

This means every device in the group can add another one. Remove a lost device from any of
the others; those that are off hear of it when they return.

## Where no network leads

The phone is no longer the hotspot of the computer, each is in another network, or there is none at
all. Then Bluetooth takes over. All it has to do is to carry bytes: `pipe` sends the packets of the
connection through it, one after the other. For everything else that is a connection like any other,
with the same keys and the same messages. Bluetooth is not trusted with anything, and does not
decide who belongs to the group.

- **Who looks for whom.** Whoever is away is looked for over the network as ever, and by Bluetooth
  besides. A computer begins after three seconds and takes ever longer breaks, up to two minutes. A
  phone waits a little longer, and up to ten minutes later on, but looks at once when its display is
  turned on. Each device has a rhythm of its own, as some are away for good. Trying takes a radio
  five seconds; on a computer that went through 5 GHz meanwhile nothing on its way there was held up
  by it. Bluetooth finds only those that are paired by it, too.
  An app on Android does not get to know the address of its own phone, so devices go by their names.
  Where there is only one phone, or on a phone only one computer, that is the one.
- **On Windows** Bluetooth is a kind of network with sockets of its own. Windows asks a device for the channel
  of Wunoo by itself, and tells others which one it has here, for as long as Wunoo runs. No driver or package is
  needed for that. So far it was tried without a radio only.
- **Back to the network.** It is always better. So both go on looking for each other there, and each
  says at which addresses it is to be found, also when these change (`here`). As soon as there is a
  connection over a network it takes the place of the other one, like any that replaces another.
- **Nothing waits for long.** Between an app and the air there is room for seconds of data. How much
  Bluetooth can carry shows in how long everything takes, and `flow` stays below that, as on any slow
  link.
- **New addresses.** A device hears of it when it gets an address or loses one. A connection that
  went through a lost one is over at once, and not only when nothing has come for 25 seconds.

## Away from home

Off until somebody switches it on, on the computer and on the phone. There is no account for it and no server of ours: the computer asks
the router at home for a way in, and tells its paired devices where that is, while they are still at home (`door`). Where nobody lets
anybody in, the two meet halfway (`node/meet`).

- **Asking the router.** In the three ways that there are, at once: PCP, NAT-PMP and UPnP. The way is asked for again every 20 minutes and after each
  change of the network, ends by itself after two hours if the computer is gone, and is closed when Wunoo ends. If the computer has an
  address of its own, as with IPv6, it tells them that, too: some routers let that in, others have to be told to. Only an answer of the router itself counts, and it cannot
  send the computer to another address.
- **Nobody is to know that there is something.** A port that answers is found within hours and tried from then on. So there is
  a knock: the first packet of a call has to prove that its sender has the secret of one paired device (see the
  protocol). Everything else is dropped before QUIC sees it (`gate`), since QUIC answers some things by itself. Each device has a secret of its own,
  made from the key of the computer, so nothing has to be kept, and one that was removed knocks in vain from then on.
- **The knock opens nothing.** What comes after it is the same as at home: both sides prove who they are with their keys.
  Whoever has found a secret can see that there is something, and is thrown out. Nobody can pair from there.
- **At home it is as ever.** Addresses at home get a head start of one and a half seconds, and a link at home takes the place of one through the
  internet, which takes that of Bluetooth.
- **On mobile data** a device says something only every 25 seconds, and new photos wait for a Wi-Fi.
- **Meeting halfway.** Many providers, above all of mobile networks, give one address to many homes, and some routers have no way in. But whatever goes
  out lets in what comes back from there. So both call each other at the same moment, from the port that they use anyway. The one at home sends small packets
  that mean nothing, and the other one calls as ever, with its knock.
- **How each knows when, and where the other one is.** From a slip on a board that anybody can use: the public directory (DHT) of BitTorrent, which a great many
  programs in the world run together and nobody owns (`board`). It keeps up to a thousand bytes under a key for about two hours, signed by whoever has that key (BEP 44). Those who
  are asked say at the same time how the one who asks is seen from outside. It also helps when the address at home changes while one is away.
- **What the world sees there.** Notices under random keys, always of the same length, that only the two can read or write: key and cipher are made from the
  secret that the two share, and each pair, each side and each day has others. Nobody can tell whose they are, that they belong together, or whether somebody called. Those who keep one see
  the internet address that it comes from, as with everything that one asks on the internet. Nobody finds a way in by it, as the knock is still needed. Nothing else than addresses ever goes there.
- **What it costs.** Word is left once every 50 minutes and after each change. While somebody is out and there is no way in, the computer looks every 5 seconds in the first
  two minutes, every 20 in the first quarter of an hour, then every 45, and after a day every two minutes: some megabytes a day. A phone looks only when it finds nobody, and seldom after four times in vain.
- **What it cannot do.** If a network uses another port for each address that one talks to, as some mobile networks and offices do, nobody can know where to call. If that is so on
  one side only, it may work, if on both it does not. Then only somebody in between would help, which Wunoo does not have. Two phones do not find each other this way either.

`scripts/away-try.sh` makes a home with a router, a mobile network and an internet with a board on one machine, and goes out with the phone and back. It does so with a
router that can be asked, and with one that lets nobody in.

## What plays elsewhere

Each device tells the others what it plays, whenever that changes. On Android a media session
stands for each other device, which is what puts it in the control centre; on Linux an MPRIS
player does the same for the sound menu. Wunoo skips its own players, and those of KDE
Connect, when it looks for what plays here, or devices would echo each other.

On a slow link a cover takes seconds, so it does not hold up the news. The message says which
cover it is, and a device that has not seen it yet asks for it, on a stream that gives way to
everything else. The app waits a moment for it, which is enough on Wi-Fi. If it takes longer, the
app hears the news without it, and once more when it is there. The same goes for the pictures in
notifications, of callers and contacts, and for the latest photos. Nothing of this is written to
disk: up to 12 MB are kept while Wunoo runs, those that were needed last.

## What it looks like

Every colour comes from `colours` in the core, so that all apps look the same with the same covers. It
counts in Oklch, where equal numbers look equally light: two cards beside each other have the same
lightness and nearly the same strength, whatever is on the covers, and only the hue is that of the cover.
The tests go through every pair of hues, light and dark, and want a contrast of 4.5 for words and 3 for
what one only has to see, as WCAG 2 does.

The window of a computer goes by its width: below 680 the pages are named at the foot and cards stand
below each other, below 960 the names are under their signs, and from 1440 the news has a column of its
own. A tablet has the pages at the side.

`wunoo gallery DIR`, in a build for trying out, takes pictures of every page in four sizes, light and dark,
with made-up devices. `scripts/android-pictures.sh` does it on Android, for a phone, a small phone with
large letters and a tablet. GitHub's machines take them all with each change, on Linux, Windows and Android.

Whoever does not see the screen hears it, and a page that looks right says nothing about that. So the systems
themselves are asked what a screen reader would find, with each change: `scripts/windows-heard.ps1` walks through the
window on Windows, `scripts/android-heard.py` through all pages on Android. Something that can be pressed and has no
name makes the build fail. On an iPhone it is Apple's own audit that looks (`apps/ios/Heard`), at colours, sizes and
words that are cut off, too.

## Just type

`wishes` gets what was typed and what there is: devices and what they can do, what plays, conversations,
people. It makes a sentence of everything that could be done, such as "Continue Slow tide on Desk", and
sorts them by how well the words fit: whole words, beginnings, or with one letter wrong. So one reads what
will happen before it does. A text, a link or a number that was typed goes along. Turning a computer off,
or calling somebody whose name was typed without "call", takes another press. The names come from the
phone, which is asked for them while one types. There is no model and no server in this.

On a computer the same field opens over any program, with Ctrl, Alt and Space, or with J if another program
has those already, and with ⌃ ⌥ J on a Mac (`ui/anywhere.rs`). Then one is back where one was. Each system has its way
to hear one shortcut and no other key (`shortcut.rs`), so Wunoo never sees what is typed elsewhere. With
Wayland only the desktop can do that; there `wunoo type` can be given a shortcut in its settings. What goes
wrong is told as a message, as nobody looks at the window then.

## In the language of whoever reads it

All words stand in `lang/*.po`, one file for each language and the same one for all apps. In the code
a text is English and whole, never pieced together, as other languages have another order: `@tr("…")` in
the interface, `say!("…", name)` in Rust, `say("…", name)` in Kotlin and in the extension of the browser. The interface has the words compiled in, and `words.rs` in the
core reads the same files for the rest, and for the phone app. The extension has a copy, `words.json`. What a language has no word for stays English. `scripts/words.py`
collects the texts from the code; GitHub refuses a change that leaves a language behind.

A text that goes to another device is in the language of the one that sends it. "Just type" understands
the words of the language that is spoken and the English ones besides, as `also!` puts both together.

## A call when the network drops
The sound of a moved call travels by Bluetooth, everything else over the network. If a phone
goes out of reach while its call is talked through a computer, the computer leaves the sound
alone. When the phone is back it says whether the call goes on, as it does to every device that
connects during one; if it does not, the computer lets go of the hands-free connection.

## Looking through folders
`FolderAsk {path}` asks what is in a folder; `Folder {path, allowed, entries, error}` answers,
folders first. Paths are relative to what the asked device shares, separated by `/`; empty is
the top. `FileWant {path}` asks for a file or folder, which then comes as an ordinary transfer.

Only `folders.rs` turns such a path into a real one. It refuses `..`, absolute paths, anything
hidden and links that lead outside. A phone shares its storage if the user allows "All files";
a computer shares the one folder its user chose, by default none.

## Files where they are

Programs open files, not devices. So the folders of another device can also be among those of this one,
and any program opens what is in them without knowing where it is. Nothing is copied before it is
read, and then only that part of it.

The core brings what is wanted (`far.rs`). Each question goes over a stream of its own: what is in a
folder, some part of a file, a small picture of what is in it. Asked again, a folder that is as it was
costs a few bytes. Whoever reads on and on gets more and more in advance, up to 4 MB, so a film goes on
while the link pauses; whoever looks at the beginning of a file gets little more than that. What is no
longer wanted stops on its way. If the link breaks in the middle of a file, reading goes on over the next
one, and all that anybody notices is that it took longer.

On Linux it is a file system of the user's own (FUSE), in `~/Wunoo/<name of the device>`, as file
managers show in their sidebars only what is in there. `linux/fuse.rs` speaks with the kernel, of which
reading needs no more than a dozen questions, and `linux/mount.rs` answers them. Nobody has to be
administrator for it: `fusermount3`, which every desktop has, opens the door. It is there once somebody
has chosen it, while the device is near and for a minute after that, and is gone if it is ejected in the
file manager. Whoever opens a file in Wunoo itself gets it from there, too: then it is there until nobody
has had a file open for a quarter of an hour. Programs that save a copy of all that is in the user's own
folder would otherwise read the whole phone, too.

- Many programs stand still while they wait for a file. So none waits for longer than ten seconds for a
  device that gives no sign of life. If it gives any, only the link is slow, and all of it will come.
- A folder with nobody behind it is an error to everybody who looks there. A shell waits for Wunoo to be
  over, however that comes about, and takes the folder away then.
- A computer cannot go to sleep while somebody waits for such an answer. So the folders go away
  before it does, and come back after it (`session.rs`).
- File managers want to show what is in photos and films, and their helpers would read all of each for
  it: hundreds of megabytes for one folder. Those helpers are known by their names, and get the small
  picture that the phone has of it anyway, in place of the file. Nobody else sees that one: it goes past
  the memory in which the kernel keeps what was read.

On Android the same folders are offered to the system as those of a storage service (`FarFolders.kt`, a
`DocumentsProvider`). They turn up wherever an app lets one choose a file, and in the app Files. Apps get
a file that they can read as any other, from any place in it.

### Changing them

Whoever lets the others look through a folder has not yet allowed them to change it. That takes a yes of
its own, on the device that has the files, and until then nothing there can be changed by anybody else.
With that yes, any program here saves, moves and deletes there as anywhere else (`change.rs` in the core).

- What a program writes goes over piece by piece while it goes on writing, but never more than the link
  takes in a moment is on its way. So whoever copies something sees how far it really is, and when the
  program closes the file, all of it is there. Apps on the phone often write in tiny pieces. Those are
  gathered for a third of a second at most.
- Whoever copies a file within the folders of a device does not get it here first, to send it back: that
  device copies it by itself (`Copy`), 16 MB at a time, so that a program sees how far it is. On Linux the
  kernel asks for that when a program lets it copy, as `cp` and many file managers do, and on Android the
  app Files does. Windows has no such question. A device with an older Wunoo does not know it either,
  and all goes there and back as before.
- If the link breaks in the middle of something, it goes on over the next one. Every change has a name,
  so none is made twice, and none is said to have failed although it was made.
- Many programs write what they save into a hidden file, and then put that over the old one. The hidden one
  stays on this computer (`own.rs`), in a file that nobody can find, and goes over as a whole when it gets
  its real name. Until all of it is there, the old one stays as it was. Locks and the like never go
  over at all. If Wunoo is ended while a file is coming in, what there is of it goes at the next start.
- Everything else that is hidden is refused. Otherwise it would seem to be copied, and be gone with the
  folder. The other way round, nobody can change here what makes programs start: such files are hidden.
- What goes into the bin of a file manager goes into the bin of the device it is on: that of the
  desktop (`bin.rs`), or that of Android, which photo apps show. It can be taken out again from here,
  so *Undo* works. Even what a program deletes for good is still in that bin, unless it was empty or
  was made from here a few minutes ago.
- Android's bin knows only files. A folder in it is shown by no app and never goes away. So Wunoo on the
  phone lists what the other devices have deleted there (`Folders.kt`), puts it back, empties the bin,
  and does away with what has been in it for thirty days.
- After each change the other device says how the file is now. So this one knows the folder without asking
  for all of it again: over a slow link, a hundred photos copied into a folder with thousands would
  otherwise bring its list a hundred times.

## What can be done with a device from the others
Each device says what there is (`Abilities`): a computer can be locked, sent to sleep and turned
off; a phone has its light and, where Wunoo may act on it, can be locked. The others show each
thing by the name and the sign that came with it, so something new also works from devices that
have never heard of it. `Do {id}` asks for it.

Before some of it they ask once more (`sure`). Other things are only for the owner (`prove`): a
phone wants the finger or its code before it asks a computer to unlock. Computers cannot ask for
that and do not offer it. Even then a computer unlocks only if someone turned that on in its own
settings; it is off until then.

A computer also offers the programs that its user chose for that, or commands of their own. Only
the name and the picture of those go over the network, never what is run. `programs.rs` reads the
menu of the desktop for this.

A computer does not lock itself while its screen is seen elsewhere, as whoever looks from there
does not move its pointer.

If its user wants that, it locks itself when they leave with their phone (`leaves.rs`). It goes by
the Bluetooth link that is kept for calls, as Wi-Fi reaches through the whole house, and by the
network only for phones that are not paired by Bluetooth. Once nobody has touched anything for 35
seconds, the phone has not been here for 25, and it does not answer three calls by Bluetooth either,
the computer says that it locks in 10 seconds. Whoever touches something then is still here, and is
not asked again before the phone has been back. The same goes for those who worked on for a while
after it had gone.

## The screen of a computer with Windows

How pictures become video that fits the link, how the pointer goes ahead of them, and what is done with
buttons and keys is the same everywhere (`film/`, `input.rs`). Each system only has its own way to the
pictures and to the pointer (`screen/`, `input.rs` in the folder for it).

- **Pictures.** Windows hands out what a monitor shows, as it lies in the graphics chip, and says when there
  is a new one (desktop duplication). The chip makes it smaller, upright, and into the colours of video, so
  that little has to be fetched from it (`turn.rs`). If that is not to be had, the screen is copied thirty
  times a second and compared.
- **Video.** The parts that chips bring for H.264 do not all do as they are told: some keep a picture back,
  and some do not care how coarse it is to be, which slow links depend on. So each has to make four pictures
  first, which are decoded and compared (`chip.rs`). If anything is wrong, the processor makes the video.
- **What cannot be seen.** Windows hides its question for an administrator, and the lock screen, from every program.
  The last picture stays until that is over. Programs that run as administrator are seen, but do not take
  anything from other devices, and whoever tries is told so.
- **Sound.** What the computer plays is taken from the loudspeaker, which is silent meanwhile. Should that silence
  it for the other device as well, it is turned on again.

## The screen of a Mac

ScreenCaptureKit gives the pictures (`mac/screen/grab.rs`), already in the size that goes over and in the
colours that video has, both made by the graphics chip. It gives one only when something has changed. The pointer is
left out of them and told apart, as with other computers. The same service gives what the Mac plays
(`mac/sound.rs`), so no driver is needed for that.

macOS allows none of this to a program by itself. Its user does so once in the system settings, for the
screen and for the use of mouse and keyboard, and only there. Wunoo cannot see for sure whether somebody has
been asked, so whoever wants to see or use the Mac is told what is missing.

## The screen of a computer with Wayland

There no program sees more than its own windows, or touches others. The desktop itself gives its
picture away, moves the pointer and presses keys for those that somebody at the computer has allowed
to, through `xdg-desktop-portal` (`linux/portal.rs`). Its question comes after that of Wunoo, and only
the first time: what the desktop hands out for the next time is kept in `allowed.json`, which only
the user can read. GNOME asks with a switch for "remote interaction" that is off at first. If it stays
off, the other device sees the screen, is told why it cannot use it, and the desktop asks again the
next time. A phone that is a touchpad needs pointer and keyboard without a picture; the desktop is
asked for those when it is used, and they are given back a minute after the last touch.

The pictures come through PipeWire (`linux/screen/cast.rs`), if possible as they lie in the graphics
card, with the pointer beside them and not in them, as on X11.

The desktop only presses keys that the keyboard has. So a letter with an accent that is made of two
strokes there is made of two strokes here as well (`linux/letters.rs`). What the keyboard cannot make at
all, such as 😀, is pasted with Shift and Insert: the clipboard is lent for that (`linux/loan.rs`) and has
its own content back a second later. A window that owns the clipboard is told when somebody fetches the
text, so that the next letter never comes too early. Desktops other than GNOME take no notice of such a
window, but let a program set the clipboard in a way of their own. It does not tell when, so it waits
a moment there. Nobody has tried that yet.

## What the Wi-Fi radio does besides

Even between two devices next to each other, on 5 GHz with hardly any traffic, things got stuck for a
tenth to half a second, again and again. It was the radio of the computer, for two reasons (measured
with a Qualcomm QCA6174 and a phone as its hotspot):

- **It sleeps.** Ubuntu and others let it, to save power. What comes meanwhile waits for one of the
  next beacons, 102.4 ms from one to the other. Packets in both directions every 10 ms did not keep it
  awake. In 24 of 100 half-seconds nothing came through for more than 60 ms; when it was not allowed to
  sleep, it was 4 of 100.
- **It looks for networks.** Wherever a list of them is open, such as the Wi-Fi page of GNOME's
  settings, it goes through all channels every 15 seconds. That takes 7 seconds each time, in which
  packets take 60 ms and some 170, instead of 3.

So while a screen or a camera is seen, or the pointer is on another device, somebody listens
(`app/radio.rs`, `linux/radio.rs`). NetworkManager tells about each search. The third in a row is worth a
word, or the second if the settings are open. The kernel says whether the radio may sleep, and whether
that does any harm here is measured: for ten seconds something tiny goes out every 8 ms, and it is
counted how often nothing at all came back for 50 ms (`Node::silences`). If that was seven times or
more, it is said as well.

It is said in the window with the other screen, because the desktop shows no messages above one that
fills the screen, and there is a button that puts it right. It closes the settings, or has
NetworkManager keep the radio awake in this network, which takes effect once it connects anew. That
needs no password on most computers. Then it is measured once more, and undone if it made no
difference: a radio that stays awake costs some of the battery.

## When the link stands still, or breaks

Hotspots change their channel, and radios have bad moments. Once, a phone that was the hotspot went from
5 GHz to 2.4 GHz and back within five minutes. In between, pictures of a screen took up to 7.7 seconds,
and twice the link was gone for good. Two things keep that as short as it really is:

- **Something follows what got lost.** QUIC sends a packet again when a later one was confirmed and this
  one was not. If no later one leaves, it tries again after a while, then after twice that time, and so
  on: when the link has been gone for four seconds, the next try may be four seconds away. Nobody makes
  new pictures as long as the last ones have not arrived, so this was the rule. Now something tiny
  follows them every 80 ms (`flow::Nudge`), also if as much is on its way as should be. It shows at once
  that the link is back, and what is missing.
- **A screen goes on over the next link.** Whoever agreed to show it did so for that device, not for a
  connection. Both sides wait for each other for two minutes. The one that shows says all the time that
  it does, or waits, and stops when it is told to. The other one keeps its window, with the last picture
  in the dark, and whatever was allowed there still is. If there is a second link while the first one is
  still there, such as a network besides Bluetooth, it moves over without a word.

The same goes for a camera, which is off meanwhile: it would get warm for nobody.

## Touches from elsewhere

On a phone only a service for accessibility may touch the screen (`device/Hands.kt`). Android marks
what it does as the touch of an unknown tool. Most apps do not care, but Android's own list of files
does, which opens wherever an app lets one be chosen: it could be scrolled, and a tap did nothing. It
does listen to services for people who cannot see. So if that list is in front, what is at the place
of a tap is looked up and clicked, and there is no touch. Android tells the service of nothing but
that this list has come to the front, and in which window. So in no other app anybody looks at what is
on the screen, only which window is uppermost at that place: a question may be in front of the list.

## One pointer for all devices

A device lies at a side of the screen, which is said once in Devices, for both of them: the other one is
told (`Beside`), and has this computer at its opposite side then. At that side a barrier of X11 holds the
pointer and tells how hard it is pushed, and costs nothing as long as nobody does (`linux/reach.rs`).
Whoever pushes on for a sixth of a second and a finger's width means it, if the hand does not slow down.
That tells a push from a throw at a scroll bar, which goes on beyond the edge for longer than that, but
only gets slower there. A tenth of a second after that it counts anew, since a throw is over by then, and
whoever is still pushing means it. So does whoever goes a hand's length beyond the edge at once. A computer
that has a lot to do tells several movements at once, and the first of them looks like a hand that has
nearly stopped. So what comes at once is taken as one. A mark grows out of the edge meanwhile, and stays
there for as long as the pointer is away.

`Visit` asks the device there, and `Visited` answers with the size of its display in millimetres, so
that the pointer goes as far there as the hand is used to. After that it is what is done to a screen
that one sees, with the same messages, only that no screen is sent. The pointer comes back when it is pushed
over the side it came through, at that height, and when something here needs it: the lock screen, a
shortcut of the desktop, the key with the logo, another window, or that device being out of reach. A
connection waits much longer for a device that says nothing than somebody can do without a mouse. So
nobody waits for more than two and a half seconds for an answer to what is done there (`falls_silent`).
The keyboard is never taken away from the desktop, which could not lock the screen otherwise.

A phone asks its owner once for each computer, as soon as somebody says there where the phone lies, and
shows an arrow of its own (`Visits.kt`, `Arrow.kt`). Its display is turned on by it, and stays on for
two minutes after the last movement. If somebody turns it off, the pointer goes home. A computer lets
those in that it is paired with, as it does with a phone that is a touchpad. If two of them push at the
same moment, neither goes: each would move the other one for ever.

Windows has no barrier (`windows/reach.rs`). It shows a program every movement before it happens, and waits
for that program meanwhile, so this is only on while a device lies there and is within reach, in a thread
that does nothing else. What would go beyond the edge is the push. While the pointer is away, that thread
keeps back whatever mouse and keyboard do, and Windows never hears of it. Only keys that went down before are
still seen going up. What comes of a key is asked of the layout that is in use (`windows/keyboard.rs`), with
what is held remembered here, since Windows does not know of it. Nothing goes over while something is
pulled, a menu is open or a game keeps the pointer. Windows shows nothing of what goes to a program of an
administrator, so with one of those in front the pointer stays, or the keys would go there.

A Mac is much the same (`mac/reach.rs`). It says of each movement how far the mouse went, also where the
pointer can go no further, and that is the push. While the pointer is away it asks a tap of this program about
all events, and none of them goes on to others. The pointer is parted from the mouse meanwhile. While
somebody types a password the Mac shows keys to nobody, so nothing goes over then. Command does on other
systems what Ctrl does there, and Ctrl of others is Command on a Mac (`here` in `input.rs`), but for Ctrl with
Tab and with what moves by words. Command alone, let go of at once, leads home.

To a computer with Wayland the pointer can come, once somebody there has allowed it. Its desktop takes
movements from a program that sees no screen, but no places, and does not say where the pointer is. So it
is pushed into the lower right corner first, from where the way is known (`known_place`): in the upper left
one GNOME opens its overview.

From a computer with Wayland the pointer leaves in another way (`linux/edges.rs`), since no program sees it
at the edge. The desktop itself watches there, through the portal `InputCapture`, and gives mouse and
keyboard away as soon as the pointer arrives. That is too early. Whoever wants a scroll bar there is no
different yet from whoever wants to go over, and GNOME does it even while a window is being pulled: if the
button is let go then, that window never hears of it, and goes on hanging on the pointer. So both go back at
once, within some milliseconds, and a window that nobody can see lies along the edge for a moment. The
pointer only comes to it if nothing holds it. It goes away as soon as nobody pushes any more, or it would
get the click that follows. After that they are kept the next time, and it is measured what is meant, as
with X11. If it is something here, or the pointer rests for a moment, they go back, to where the pointer
would be by then.

It is the same with keys: the window here never hears that one was let go meanwhile. As long as a letter is
held it comes again and again, and nothing goes over. Ctrl does not, and GNOME says nothing of it. But when it
is let go, nobody has heard it being pressed, so Wunoo asks to press it once more, which sets it right.

What is done on the other device does not count for GNOME as somebody being here. Its screen would get dark
and lock in the middle of it, so it is asked not to, for as long as something is done there.

Nobody is to be left without mouse and keyboard. If the desktop does not take them back, or if this program
ends, the line to it is closed, and then they are back. With a locked screen they go nowhere.

GNOME up to version 48 cannot remember what was allowed, so it asks after each login. A question that
comes out of nowhere would frighten people, so a notification says first which device it is about, and
the desktop asks after a press on it. The same versions tell nothing any more once their edges were changed.
So there they are said once, for all sides at which a device lies, even if it is not within reach, and
after an hour without any of them that is over. Another monitor ends it, too, and the portal keeps that to
itself. GNOME and X11 tell of it, and the number that the portal gives to all monitors together is another
one then.

## Copied here, pasted there

Text goes to all other devices as soon as it is copied. A picture may be a thousand times larger, and
most are never pasted anywhere else. So only its name goes over, with a small version of it and the
kind and size (`Copied`), and whoever pastes it asks for the rest (`Node::copied`), in the same way as
for covers. On a phone the clipboard has an address of Wunoo's own (`Copies.kt`): the app that pastes
opens it, and waits for what it reads. The keyboard, which offers what was copied, gets the small one.
Programs on a computer expect the clipboard to answer at once, so there it is fetched when the name
comes, after everything that somebody waits for. X11 hands over large things in parts, the next one
when the last was taken; `linux/offer.rs` does so both ways, and asks again if a program does not answer.
Only what was copied last counts, wherever that was: a picture that is still on its way then is dropped
on both sides, and a password that was copied here meanwhile stays.

What a screen shows stays exactly as it is, as PNG. A photo, in which hardly any dot is like the one
beside it, becomes a JPEG (`copies.rs`), and what is larger than 16 MB even so becomes smaller. Nothing of
this is written to a disk.

Files that somebody copies in a file manager stay where they are, too. The other devices get to know that
there is something, and a name for it (`CopiedFiles`). Under that name they can read these files, in the
same way as those of a folder that is shared (`far.rs`), but nothing beside them, and nothing of it can be
changed from there (`copied.rs`). What is hidden in a folder comes along: whoever copies one wants all of
it. Another computer says that it has files to paste. Only when a program wants to know which ones are
they put up as a folder, in a place where no file manager shows it (`linux/paste.rs`), and the file manager
copies them from there as it copies any others. They stay until nobody has had one open for half a day,
whatever else is copied meanwhile: a mail program with one of them in a mail reads it when the mail is sent.
No text says where they are: GNOME reads every text as soon as it is copied, and they would be put up each
time for nobody. And once the file manager is closed that they were copied in, GNOME only has that text of
its own, which must not take their place on the other devices.

Windows needs no folder for that: it can take files that are not on any disk (`windows/paste.rs`). Once
somebody pastes, the Explorer asks for their names, and then reads one after the other from the other
device to the place where it is wanted, and shows how far it is. If the other device is gone meanwhile,
reading ends with an error, and never with a file that is only shorter. Programs that ask for the names of
files on a disk see none: for them all would have to come over first, whether somebody wants them or not.

The folders of another device are in the Explorer by the way that OneDrive uses, too (`windows/mount.rs`).
It needs no driver and no administrator. Windows is told what is in a folder when somebody looks into it,
each time anew, and gets what is in a file once somebody reads it, and only that part. After a while it is
let go of again. Files that a program makes in there are ordinary ones at first. Once nobody writes into
them any more they go over, and stand for those on the other device from then on. What cannot go over stays
on this computer: nothing is taken away that is only here. When the folders go because the device is away,
that is Wunoo's own doing, and Windows says so with each file: nothing is deleted there because of it.

A phone has nowhere to paste files. There they are one more place in Android's list of places wherever an
app lets somebody choose a file (`FarFolders.kt`), and Wunoo itself gets them on request. Android hides
whatever has a name with a dot in front of it in its address there, so `.copied` never is in one. A picture
can be pasted on a phone, though, so a file with one in it is also offered as such, to phones only.

## Dragged to the edge

On X11, whoever drags something with the mouse owns the selection `XdndSelection` meanwhile, in every
program. XFixes tells when that begins and ends, so nobody has to look for it (`linux/drag.rs`), and the
program says what it is, as it would to any window below the pointer: files, a page or a text. If it is
something else, such as a tab of a browser or a part of a drawing, nothing happens.

Then the devices within reach look in from the edge (`ui/tray.rs`, `tray.slint`), at the side where they
lie if somebody has said that for the pointer, and otherwise at the right. They come in as the pointer
gets near, and all of them leave when it is over. The window they are drawn in lets everything through.
What takes the drop are windows that nobody sees, one for each device, which are only there while the
devices are. They reach up to the edge of the screen, as hands throw things right against it. None of them
gets the focus, so the drag goes on in the program it comes from. Without a compositor the window would
not be transparent, and so nothing is shown.

A picture out of a page, or what came with a mail, is no file yet. It becomes one when it is let go: the
program is told where to put it (`XdndDirectSave0`), or it hands over the bytes. That place is a folder of
its own beside the received files, since a browser may write there even if it is shut in. It is there for
that moment only. The file is opened and its name taken away before it is sent, so nothing of it is left.

Windows tells everybody that a program begins to drag something, but what it is only to the window below the
pointer (`windows/drag.rs`). So one that nobody sees lies there for a moment, is told, and goes away before
anybody lets go. What becomes a file only when it is let go is written into one that Windows deletes as soon
as nobody has it open any more. If the graphics chip draws nothing here, windows cannot be seen through, and
nothing is shown.

With Wayland no program learns of what is dragged in another one. There things are dropped on the window
of Wunoo, which works everywhere.

## The latest photos

A device asks once and is told about new pictures until it disconnects. What travels is a
small square of each of the last 18; the picture itself only when somebody opens it, as an
ordinary transfer. It needs its own permission on the phone, and works with "Select photos"
on Android 14 and later, which then shows only those.

A computer can also keep all that is taken from now on. It says so each time the two are connected
(`PhotosKeep`), but it is the phone that knows what each computer has: Android counts every change in
its list of pictures, so one number says it all, however long the two were apart (`device/Keep.kt`). The
number goes up only once a batch has arrived whole. If that is lost, or Android begins to count anew, the
phone offers all of it again, and the computer answers for each that is there that it has it, going by
its name and size. Only what a camera of the phone made is meant, not screenshots or what others have sent.
Nothing of it goes by Bluetooth, which would take hours for a film. What is deleted on the phone stays on
the computer, and what is edited is kept besides the first.

## The camera of a computer

The other devices can look through that, too, from the menu of the computer there. PipeWire knows the
cameras (`linux/screen/lens.rs`) and tells when one is plugged in or taken away, and the others hear of it at
once. If there are several, it is the one that the desktop would choose, until somebody chooses another one:
in the question, or while it is lent. Then the other one turns on first and takes its place, and whoever sees
through it does not have to ask again. What programs make themselves, such as
a virtual camera, counts only if there is no real one, and "Wunoo camera" never does.

It is asked for and shown like the screen, with a question and a sign of its own, so both can be seen at once and
stopped apart. It is on from the yes until nobody sees it any more, and so is its light. Most cameras are
fast at 1280 by 720 only as JPEG. That is asked for if they have no other fast way, and becomes the same
video as a screen.

Whoever sees through it can ask to hear its microphone as well. That takes a second yes there, which holds
until the camera is stopped.

## A phone as the camera of a computer

Every program that can choose a camera finds "Wunoo camera" once somebody has set it up. While nobody looks it
costs nothing, and the phone is asked only when a program begins to. What the program sees before the yes, and
after the link broke, is a card that says so (`webcam.rs`, the same for all systems). The pictures always
have 1280 by 720 dots: programs do not expect a camera to turn.

On Linux that is a device of `v4l2loopback` (`linux/webcam.rs`), which an administrator sets up once.

Windows 11 has a way of its own, `MFCreateVirtualCamera`. It wants a part that it loads itself, in a service that
has all cameras, and another one in each program that looks (`crates/wunoo-camera`). As others
run it, it knows nothing of phones or networks and does as little as it can: it reads whole pictures from a pipe,
and hands on the last one thirty times a second. Without the pipe it is black. Only the user of Wunoo and that
service may open the pipe, and an open pipe is how Wunoo knows that somebody looks. Which program it is
stands where Windows writes it down for its own list of who used the camera. The part has to be known to all users,
in a folder that only an administrator can change, so Windows asks once (`wunoo camera-for-all on`). The camera
itself is gone with Wunoo, whatever way that ends.

## The microphone of a phone

On Linux programs get their sound from PipeWire, and whoever may play there may also offer a microphone,
without an administrator. So there is one for each phone within reach (`linux/microphone.rs`), and every
program has it in its list like that of a headset. The phone is asked once a program records with it:
PipeWire says who is linked with it and whether that runs. What only shows how loud it is, such as the
settings of the desktop, says so (`stream.monitor`) and does not count. The question on the phone names the
program, found by its process.

Programs let go for a moment when they want it a little different, so the phone keeps lending it for four
seconds. A phone that goes out of reach stays in the list for two minutes: a program would go on with
another microphone otherwise, and nobody would notice. Once nothing has come from there
for three seconds, Wunoo says so. By itself it is never the usual one as long as the
computer has another.

"Use its microphone" makes it the usual one. PipeWire keeps that choice in a place of its own
(`default.configured.audio.source`, see `linux/volume.rs`) and links programs that record already with the
new one, so a call that goes on is heard through the phone at once. What was chosen before is written down
first and comes back when the phone says no, when it is stopped here or there, when it has been out of
reach for two minutes, and when Wunoo ends. If Wunoo could not do that, it does when it starts again.
Whatever the user has chosen meanwhile stays.

What is heard travels like the sound of a screen, on a stream without pictures. Android lets an app begin
to listen only while somebody looks at it, so that begins with the yes and goes on in the dark
(`MicrophoneService.kt`). Echoes are left to the program that records: it knows what it plays.

## A wireless display

A phone that shows its screen on a television does so by Wi-Fi Display, also called Miracast, and a
Samsung with DeX, too. For it a Linux computer can be that television (`linux/display`). Nothing of this goes
through the core, as the phone is not one of the user's devices and knows nothing of Wunoo.

- **Found and linked.** The Wi-Fi of the computer has to say that it is a display, listen on the three
  channels where phones look, and let in a direct link. Only root may tell it to. `wunoo-display`
  does that and nothing else. It is a small program with no libraries of its own, belongs to root, and polkit lets
  whoever sits at the computer start it. It takes only "yes", "no" and "stop". When its input ends it
  puts everything back, so also if Wunoo is killed. NetworkManager has to make the link: it removes
  those that it has not made. The firewall gets one rule, for the port of the pictures and over direct
  links only.
- **Agreed.** RTSP over TCP: what the display can do, and what the phone chooses (`talk.rs`). DeX of One UI
  6.1 has 1080p with 30 pictures a second and nothing faster; whoever offers only 60 gets 640x480.
- **Seen.** H.264 in an MPEG transport stream over RTP (`stream.rs`). Most pictures do not say how long they are.
  Their last packet is filled up, which others are not, so they need not wait for the next one. When a packet is lost, a
  whole picture is asked for, and until then the last good one stays.
- **Heard.** The phone holds sound back and then sends much of it at once. So it waits in the same queue as
  the sound of other screens, see `Ear::plain`, and never for a picture. It is handed to the sound system in larger pieces than
  the sound of other screens: in small ones a busy computer was late thousands of times.
- **Used.** Mouse and keyboard go back over TCP (UIBC, `hands.rs`). The mouse is said as places on the
  picture, and its pointer is drawn here. As a mouse of its own it would be drawn there, and be as late as the
  picture. The keyboard is one that the phone takes for plugged in, so all keys work, and the phone knows their layout.
- **Not shown.** Films under copy protection want a display that is licensed for HDCP. This one says
  that it is not.

On Windows it is Windows that is the display (`windows/display`), since no program may say over Wi-Fi
Direct that it is one. `MiracastReceiver` makes the link and hands picture and sound to a `MediaPlayer`. It
takes no settings from a program while "Projecting to this PC" is on, so Wunoo says where to switch that
off. Whoever sits there is asked by Wunoo: the picture runs meanwhile, neither seen nor heard, as phones do
not wait. For mouse and keyboard Windows has the way back to the phone, but describes it nowhere, so
`plugged.rs` calls it by its place. If it is not there one day, DeX is still seen and heard. That way knows only
devices that are plugged in, so the mouse is one, and the phone draws its pointer.

## Moving a call

To a phone, a computer can be a Bluetooth hands-free unit, like a car. When one connects
during a call, Android sends the call's sound there, and takes it back when it leaves. Wunoo
connects and disconnects that one profile through BlueZ, and PipeWire carries the sound. The
messages between devices say only where the sound is and who should fetch it.

A phone also says whether its Bluetooth is on, or everyone would learn that only from a call
that does not come. No app may turn it on. So a computer that should fetch a call from a phone
where it is off sends `BluetoothAsk`, the phone opens its settings where the switch is, and the
call moves as soon as the phone says that it is on.

Wunoo disconnects the profile after the call, or the next one would go to the computer
without anyone asking. A phone may still connect by itself, as it does to a headset; how
often that happens in practice is not known yet.

### On Windows
Windows has the same profile, and carries the sound itself, between the phone and the usual loudspeaker
and microphone for calls. It lets a program ask for that only if it has a name that somebody vouches for,
which means a signed package. So `crates/wunoo-calls` is a small program of its own, with a package that
holds nothing but that name. "Set up" makes a certificate on that very computer, signs the package with
it, and throws the key away, so that nothing else can ever be signed with it.

### On another device
No phone is a hands-free unit for another one, and Windows keeps the sound to itself. A computer with Linux
can pass it on (`app/carry.rs`, `linux/relay.rs`). It tells everyone with `CallWays` which phones it hears
by Bluetooth. Whoever wants to talk sends it `CallCarry`. It asks the phone with `CallGuest`, which says yes
for the devices that it is paired with, as they are told of its calls anyway: without that, whoever is
paired with the computer alone could listen. Then it fetches the call as for itself. But to PipeWire a phone
in a call is two programs, one that plays and one that records, and these are linked with a loudspeaker and a
microphone that Wunoo makes for that call, before it comes. What goes through them is sent in the way that
microphones of other devices are: Opus, a fiftieth of a second at a time, each packet also with the last
one if some get lost. The computer itself stays silent, and its microphone is not used.

The device that talks starts it, so nobody else is asked. If somebody at the phone or at that computer wants to
hand it on, the other device gets a `CallOffer` and has to say yes. If a device is out of reach for twelve
seconds, the phone has its call back.

## How a handoff works

1. The source finds the link: from the player or the browser extension if they give one,
   otherwise by searching YouTube for title, artist and duration. A result is used only if
   those agree. For apps Wunoo does not know, the duration must match as well.
2. The receiver opens it, with the position in the link if the site supports it. If not
   (Spotify), it seeks once the right title shows up in the media session.
3. The receiver confirms, and only then does the source pause.

Players also say how fast they play, if it is not the usual speed (`Player::speed`). All count the time by that, as
nobody sends it again and again, and what is continued goes on at that speed where the player there can do it.

To move something between two *other* devices, the one in your hand asks the first for the
handoff, hands it to the second, and passes the confirmation back. So it works even
before those two have found each other.

The search sends the title of what is playing to YouTube, only when you press Continue and
only if the app gave no link. Nothing else leaves the local network.

### For whoever walks away

If a computer locks because its user left with their phone (`app/leaves.rs`), it offers what plays there to that
phone. Nobody asked for this, so the offer says so (`Handoff::waits`): it stays a notification, even on a
phone that could open it at once. The computer plays on until it is touched, as others may be in the room. Nothing
is searched on the web for it, so it is offered only if the player gives a link. When the computer is
unlocked again and that phone plays something that is to be found here too, a notification offers to go on
with it.

### What one sees of it

What goes from one device to another is seen to go there: the cover, or a tile for files, leaves its
card, flies to the card of the other device and lands beside its name. There it waits, in the
place of the device's icon, until that device says that it plays; then the card's cover grows out
of it. If nothing comes of it, it flies back, from halfway too. An app that a phone opens for it
opens out of the cover. The movement never holds anything up: it is told of each step
(`Crossing`) and shows it, on the phone in `Flight.kt`, on the computer in `flights.rs` and
`air.slint`. Those who turned animations off get none.

One can also take the cover there oneself (`Grip` and `Carried` in `air.slint`, `Held` in `Flight.kt`). Every card that
could take it shows an edge, and the one it is over says what happens if one lets go. Its flight begins in the hand
then. Let go anywhere else, it goes back. On a phone a finger rests on it first, as the page scrolls otherwise. On an
iPhone that is the drag and drop of the system (`Takes` in `NowPage.swift`), which has a movement of its own.

Files that are dragged over the window on a computer go the same way, to the card they are let go on. The window hears
that they are there, but not where (winit does not say it), so as long as they are above it, it asks the system for
the pointer (`bring` in `ui.rs`). Under Wayland nobody is told where that is, and one chooses the device afterwards.

### Dots that went missing

On a Tiger Lake with Mesa 25.2, icons had holes in one of three starts, and outlines had gaps. What
is drawn into a texture that Intel's driver keeps compressed does not always come back whole. So
Wunoo asks the driver not to compress for it (`INTEL_DEBUG=noccs`, in `driver.rs`), and starts other
programs without that. To see it for yourself, set `INTEL_DEBUG` to something else.

## Messages, including WhatsApp

Messages come from the phone's notifications. A reply is handed back to the app's own
Reply action, so WhatsApp itself sends it. No second login, and nothing that breaks an
app's terms. The cost: only what appeared in a notification is known. There is no older
history, media arrive as the text of the notification, and archived or silenced chats that
notify nobody stay invisible. "Open WhatsApp Web" covers the rest.

Unofficial WhatsApp Web libraries would give full history. They break WhatsApp's terms and
accounts get banned for it, so Wunoo does not use them.

## What comes in on a computer

Programs tell the desktop over the session bus what to show. That bus lets programs of the same
user listen in, and Wunoo does so (`linux/news.rs`), but only while a phone wants to know: it has
to be turned on there, and can be turned off on the computer. What it hears is told only while
nobody is at the computer, because otherwise it would be said twice: the screen is locked, or
nothing was touched for two minutes. As soon as somebody is back, the phone takes it all away
again. What is clicked away on one side is gone on the other. How loud it is, how far a download
has got and what a program marks as passing is left out. Nothing of it is kept.

Windows tells an ordinary program what comes in as well, if its user has not forbidden it in the privacy
settings (`windows/news.rs`). It does not say when there is something new, so Wunoo looks every four
seconds, only while a phone wants to know and nobody is there. There each one has the time at which it
came, so those that came right after somebody left are told, too. What Microsoft's own program
brought over from a phone is left out: the phone knows it.

Phones have told their notifications to computers all along; other phones hear of them the same
way if they ask. If both have the same app and it says the same on both, the second one stays
silent. An answer only counts as sent once the phone that has to send it says so. Until then the
notification says that it is on its way, or that it was not sent, and offers to send it again.

## Platform limits that no app can remove

- **Android:** an app in the background cannot read the clipboard, hence the quick settings
  tile. Opening things without a tap needs "Display over other apps".
- **Calls:** Android gives the sound of a call only to the system and to Bluetooth. So it can
  move to a computer in Bluetooth range, and to another phone only through such a computer:
  Android phones do not act as hands-free units.
- **Volume keys:** the media session of another device takes them, but recent Android versions
  pass them on only to apps that also act as an audio route. Hence the slider on the card.
- **Wayland:** the desktop has to be asked for its screen and its pointer, see above. Not every one
  has an answer: those without the "remote desktop" portal can only be seen.
- **iOS:** no app may read other apps' notifications, see what they play, or control calls.
  About half a minute after it was left it is stopped, so it says goodbye by then and is back as soon as it is opened;
  files go on from where they were. Only iOS itself may look around on the network, so the core is told
  what it finds (`Node::found`). What appears under Share is a program of its own. It runs the core with
  the same key, so what is shared goes over without opening the app. As a device can only be there once,
  the two take turns: whoever needs it asks, and an app that nobody sees gives way.

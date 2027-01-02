# Roadmap

Where it goes, and in which order. What there is to do is in the [issues](https://github.com/Tnsor-Labs/wunoo/issues): each says
what is there, where it is in the code, and when it is done. What works today is in the [README](../README.md).

All devices of a person are to work as one, whoever made them: Windows, Android, Linux, Mac, iPhone and HarmonyOS, in this
order when we have to choose. No account and no server. It has to feel good on slow links and on cheap phones, and to be there
all day without anybody noticing what it takes.

## Before a first release

[The milestone](https://github.com/Tnsor-Labs/wunoo/milestone/1). Most of it is to be tried on real devices, as nearly all was tried on
GitHub's computers, in emulators, and on one Xiaomi and one Samsung only.

- Windows on real computers: [#1](https://github.com/Tnsor-Labs/wunoo/issues/1)
- Phones that stop apps in the background: [#2](https://github.com/Tnsor-Labs/wunoo/issues/2). Phone to phone: [#3](https://github.com/Tnsor-Labs/wunoo/issues/3)
- A normal phone call that goes to a computer and back: [#4](https://github.com/Tnsor-Labs/wunoo/issues/4)
- How warm phones get as a camera: [#5](https://github.com/Tnsor-Labs/wunoo/issues/5)
- Weak Wi-Fi in real life: [#6](https://github.com/Tnsor-Labs/wunoo/issues/6)
- How people get the app for Android, as Play Protect blocks it: [#7](https://github.com/Tnsor-Labs/wunoo/issues/7). Lasting signatures: [#9](https://github.com/Tnsor-Labs/wunoo/issues/9)
- An outside review of pairing and encryption: [#8](https://github.com/Tnsor-Labs/wunoo/issues/8)

## Next

- **Windows:** the phone as microphone for every program, which takes a driver: [#10](https://github.com/Tnsor-Labs/wunoo/issues/10)
- **Linux:** desktops with Wayland other than GNOME: [#14](https://github.com/Tnsor-Labs/wunoo/issues/14), [#15](https://github.com/Tnsor-Labs/wunoo/issues/15). Folders in KDE's file manager: [#19](https://github.com/Tnsor-Labs/wunoo/issues/19). A second monitor with real screens: [#20](https://github.com/Tnsor-Labs/wunoo/issues/20). Emoji
  without a graphics chip: [#16](https://github.com/Tnsor-Labs/wunoo/issues/16)
- **Mac:** to be tried on real ones: [#22](https://github.com/Tnsor-Labs/wunoo/issues/22). Changing files on other devices: [#24](https://github.com/Tnsor-Labs/wunoo/issues/24)
- **iPhone and iPad:** to be tried on real ones: [#29](https://github.com/Tnsor-Labs/wunoo/issues/29)
- **HarmonyOS:** the first run on a real device: [#33](https://github.com/Tnsor-Labs/wunoo/issues/33)
- **All of them:** one sound on several devices, heard in a real room: [#35](https://github.com/Tnsor-Labs/wunoo/issues/35). How it looks: [#38](https://github.com/Tnsor-Labs/wunoo/issues/38). More languages: [#39](https://github.com/Tnsor-Labs/wunoo/issues/39)

## Later

- **Windows:** a second monitor: [#11](https://github.com/Tnsor-Labs/wunoo/issues/11)
- **Linux:** Flatpak, [#17](https://github.com/Tnsor-Labs/wunoo/issues/17), and Arch, [#18](https://github.com/Tnsor-Labs/wunoo/issues/18). The microphone of a computer for programs on others: [#21](https://github.com/Tnsor-Labs/wunoo/issues/21)
- **Mac:** dragging to the edge, [#25](https://github.com/Tnsor-Labs/wunoo/issues/25), calls, [#26](https://github.com/Tnsor-Labs/wunoo/issues/26), and the phone as camera, [#27](https://github.com/Tnsor-Labs/wunoo/issues/27)
- **iPhone:** showing its screen, [#30](https://github.com/Tnsor-Labs/wunoo/issues/30), its camera for a computer, [#31](https://github.com/Tnsor-Labs/wunoo/issues/31), and a widget, [#32](https://github.com/Tnsor-Labs/wunoo/issues/32)
- **HarmonyOS:** showing its own screen and camera: [#34](https://github.com/Tnsor-Labs/wunoo/issues/34)
- **Without any network**, large files over one that a device opens itself: [#37](https://github.com/Tnsor-Labs/wunoo/issues/37). And two phones that are near each other but
  not paired by Bluetooth, through Bluetooth Low Energy

## Done, and what is left of it

- **Away from home**, with nobody in between: [#36](https://github.com/Tnsor-Labs/wunoo/issues/36). It was tried with a real router program in a small
  internet on one of GitHub's computers, and not yet with the router of a real home. Where the provider gives one address to many homes there is no
  way in, unless both sides have IPv6. Two devices that are both behind such a provider need somebody in between, which would have to be a clear choice, and
  one that can read nothing.
- **Screens.** The screen of any device on any other, live, heard and used, also shared in a call in an app on the phone. Some
  apps on Android let no other app hear them; they stay audible on the phone. With Wayland, other windows can cover the one that says
  who sees this screen, so the window of Wunoo says it as well.
- **Cameras and microphones.** The phone as camera and microphone of a computer with Linux, and as camera with Windows 11. The camera
  of a computer on the other devices, and in the programs of another computer.
- **A wireless display** for phones without Wunoo, DeX above all: tried with one Samsung and one computer with Linux. In the app for
  Windows it is part of [#1](https://github.com/Tnsor-Labs/wunoo/issues/1).
- **Calls on another device** go through a computer with Linux that is near the phone. Without one only the carrier can forward a
  call, which may cost money, so it would have to be a clear choice. Windows gives nobody the sound of the call: there it would take
  a loudspeaker that does not exist, and a driver for it.

## What does not go today

So that nobody looks for it twice. If you know a way, open an issue.

- **The camera of the computer inside WhatsApp on the phone.** A virtual camera takes permissions of the system. Its picture can be
  shared as a screen instead.
- **The cover across the whole media card of Android.** The system draws that card, and an app gives it only the title, the cover, the
  progress and the buttons. A notification of our own does not get the full area since Android 12. Seen on 2026-12-25.
- **The volume keys of a phone for the volume of other devices** work on HyperOS (Android 17), but not on Google's Android 14, which wants a
  media route for that.
- **A second monitor with X11 or on a Mac.** X11 has no way that every graphics chip knows, and a Mac only one that Apple does not describe.
- **Copies within the folders of another device** are made there, if a computer with Linux or a phone asks for them. From the Explorer they go
  through this computer, there and back.

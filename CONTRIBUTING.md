# Contributing to Wunoo

Welcome. Wunoo makes all devices of a person work as one, whoever made them, with no account and no server. It is
free for everybody and built in public, and there is a lot to do for people of very different skills. You need not know
the whole of it: most parts stand on their own.

## Where to start

**Not sure what suits you?** [Start here: where help is needed](https://github.com/Tnsor-Labs/wunoo/issues/46) has a table for it.

- **You have a device we do not have.** That is what we lack most. Nearly everything is tried on GitHub's computers, in
  emulators, and on very few real devices. Install Wunoo, use it, and
  [tell us how it went](https://github.com/Tnsor-Labs/wunoo/issues/new?template=device_report.yml), also if all was fine.
  What is still waiting for somebody to try it has the label
  [`needs real device`](https://github.com/Tnsor-Labs/wunoo/issues?q=is%3Aopen+label%3A%22needs+real+device%22).
- **You are new here and write code.** Begin with a
  [good first issue](https://github.com/Tnsor-Labs/wunoo/contribute). Each stands on its own and names the files it is about.
  If one does not, say so there.
- **You know a system well.** [`help wanted`](https://github.com/Tnsor-Labs/wunoo/issues?q=is%3Aopen+label%3A%22help+wanted%22)
  has the larger ones. The labels that begin with `area/` say what an issue is about: `area/windows`, `area/android`,
  `area/linux`, `area/macos`, `area/ios`, `area/harmonyos`, `area/core`, `area/design`.
- **You speak another language.** See [Another language](#another-language). That takes no programming.

`priority/now` is what a first release waits for, `priority/next` comes after it, and `priority/later` is wanted, too. The
milestone [First release](https://github.com/Tnsor-Labs/wunoo/milestones) shows how far we are. Where it all goes is in
[docs/ROADMAP.md](docs/ROADMAP.md).

**To take an issue**, write a comment there, so that nobody works for nothing. Take one part at a time if it is large.
Questions are welcome on every issue, "is that still so?" too. For something larger that has no issue yet, open one first.
For a weakness that others could use, see [SECURITY.md](SECURITY.md) instead.

## Get it running

You need [Rust](https://rustup.rs) 1.93 or newer. What else depends on the part you work on. **You need only one of them.**

| Part | Works on | What it needs | Begin with |
|---|---|---|---|
| Core | all | nothing else | `cargo test -p wunoo-core` |
| Desktop app, Linux | Linux | `pkg-config`, `libfontconfig-dev` and, for quick video, `nasm` | `cargo run -p wunoo-desktop --bin wunoo` |
| Desktop app, Windows | Windows 10 or 11 | the C++ build tools of Visual Studio | the same |
| Desktop app, Mac | macOS 13 or newer | the command line tools of Xcode | the same |
| Android | all | JDK 17 or 21, the Android SDK, and an NDK | `rustup target add aarch64-linux-android x86_64-linux-android`, then in `apps/android`: `./gradlew :app:installDebug` |
| iPhone and iPad | a Mac | Xcode 16 or newer | `scripts/build-ios-core.sh`, then open `apps/ios/Wunoo.xcodeproj` |
| HarmonyOS | Linux | the SDK of OpenHarmony and hvigor | see [harmony.yml](.github/workflows/harmony.yml), which gets both |
| Browser extension | all | nothing to build | load `apps/browser-extension` as an unpacked extension; `scripts/try-extension.py` tries it in a Chrome without a window |

**You do not have two devices?** Wunoo can show all of its pages with made-up ones, in windows of many sizes, light and dark:

    cargo run -p wunoo-desktop --bin wunoo -- gallery pages              # all of them, into the folder pages
    cargo run -p wunoo-desktop --bin wunoo -- gallery pages files        # only those with "files" in their name

For Android the same is `scripts/android-pictures.sh APK FOLDER`, with an emulator that runs. Two Wunoos can also run on
one computer, each with a home and a port of its own:

    WUNOO_HOME=/tmp/anna WUNOO_PORT=47911 cargo run -p wunoo-desktop --bin wunoo

## Where things are

| Folder | What it is |
|---|---|
| `crates/wunoo-core` | What all devices share: identity, encryption, finding each other, transfers, handing on, screens. Rust, and for the phones with bindings made by UniFFI |
| `crates/wunoo-desktop` | The app for computers. `ui/*.slint` is what one sees, `src/app` what it does, and `src/linux`, `src/windows` and `src/mac` what each system needs. What a system cannot do yet is in its `later.rs` |
| `crates/wunoo-calls`, `crates/wunoo-camera` | Two small parts for Windows: calls by Bluetooth, and the phone as camera |
| `apps/android` | Kotlin and Compose. `ui` is what one sees, `device` what it does with the phone |
| `apps/ios` | Swift and SwiftUI |
| `apps/harmony`, `crates/wunoo-harmony` | ArkTS, and its way to the core |
| `apps/browser-extension` | For Chrome, Edge, Brave and Firefox |
| `lang` | All that people read, one file for each language |
| `scripts`, `.github/workflows` | Packages, and trials on real systems at GitHub |

Why things are as they are is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), what the devices say to each other in
[docs/PROTOCOL.md](docs/PROTOCOL.md), and what we measured in [docs/RESEARCH.md](docs/RESEARCH.md). Read the part about what
you want to change first.

## Before a pull request

1. Work in a fork, on a branch of its own that begins at `main`.
2. Run the tests of what you changed: `cargo test -p wunoo-core`, `cargo test -p wunoo-desktop`.
3. New or other words that people read? Run `scripts/words.py`, which puts them into the files in `lang`. Translate them there
   if you can, or say in the pull request that you cannot.
4. Other looks? Put pictures of before and after into the pull request, one of them small (400 wide) and one of them dark.

GitHub then builds it for all systems and tries it on Windows, Linux, a Mac and in emulators. *Build passed* has to be green.
What it built, pictures of all pages included, is at the bottom of the page of each run, so you can try your change on
a system that you do not have. For your first pull request somebody has to start that by hand; it can take a day.

A few things we look at:

- **Small and about one thing.** That is looked at sooner.
- **Nothing starts without a yes.** Screens, cameras, microphones and files of a device are seen by others only after somebody
  has agreed to it on that device, and it says so for as long as it lasts.
- **It has to feel good on a slow link.** Many people have weak Wi-Fi or a phone's hotspot. Do not send what nobody needs.
- **It is there all day.** Do not wake the processor for nothing, and rather wait to be told than ask again and again.
- **Everybody can use it.** With keys alone, with a screen reader, with large letters, on a small screen and on a large one.
- **Nothing that people write is kept or logged.** Messages, names and numbers never go into a log.
- **Old versions still understand it.** Fields of the protocol are added and never renamed, see [docs/PROTOCOL.md](docs/PROTOCOL.md).
- **Say what you did not try.** "Not tried on a real phone" is a good sentence.
- **A test that cannot fail is no test.** See it fail once.

Comments and commit messages are in plain English and say why. Please do not run `cargo fmt` over whole files: the code is not
formatted that way, and nobody would see what you changed. No co-authorship of AI on commits, issues or pull requests:
use what helps you, but what you send is yours, and you should be able to explain it.

## Another language

All that people read stands in [lang](lang), one file for each language. Copy `lang/es.po` to the
short name of yours, such as `lang/sw.po`, and write what stands after each `msgid` in your language after
the `msgstr` below it. Any editor for `.po` files does that, or a plain one. `{}` stands for a name or
a number and has to stay. What is left empty stays English, so half of it helps, too.

Then name it in `LANGUAGES` in `crates/wunoo-core/src/words.rs`, and for Android in
`res/xml/languages.xml`, where a small `res/values-…/strings.xml` has the few words that Android shows itself. `scripts/words.py` says what is missing,
and brings the files up to date when a text in the code is new or other. To look at it:

    WUNOO_LANG=sw cargo run -p wunoo-desktop --bin wunoo -- gallery pages

A line of words without capitals is what "Just type" also understands for something: put there what
people may type for it, as many as you like.

## Whose it is

Wunoo is under the [GPL, version 3](LICENSE), and its owner, Tnsor Labs, Lda, may also give other licences for it,
such as to a company that wants a closed version. For that to stay possible, with a contribution
you say that:

- it is your own work, or you may pass it on in this way,
- it may be used under the GPL, version 3,
- Tnsor Labs, Lda may also pass it on under other licences, for money too.

You keep your own rights to it. Please write "I agree to CONTRIBUTING.md" in your pull request.

Everybody here keeps to the [code of conduct](CODE_OF_CONDUCT.md). How a release is made is in [RELEASING.md](RELEASING.md).

#!/usr/bin/env python3
"""Collects all that people read in the apps, for lang/*.po. What is translated already stays; what no app
says any more goes; what is new stands there with an empty msgstr.

    scripts/words.py            brings the files up to date, and says what is missing
    scripts/words.py --check    only says it, and fails if something is
"""
import json, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
TEXT = r'"((?:[^"\\]|\\.)*)"'
# Slint, Rust, the extension of the browser, Kotlin, Swift and ArkTS, each as it says that something is for people.
KINDS = [
    ("crates/wunoo-desktop/ui", "*.slint", rf"@tr\(\s*{TEXT}"),
    ("crates/wunoo-core/src", "*.rs", rf"\b(?:say|also)!\(\s*{TEXT}"),
    ("crates/wunoo-desktop/src", "*.rs", rf"\bsay!\(\s*{TEXT}"),
    ("apps/browser-extension", "*.js", rf"\bsay\(\s*{TEXT}"),
    ("apps/android/app/src/main/java", "*.kt", rf"\bsay\(\s*{TEXT}"),
    ("apps/ios", "*.swift", rf"\bsay\(\s*{TEXT}"),
    ("apps/harmony", "*.ets", rf"\bsay\(\s*{TEXT}"),
    # What a Mac itself shows.
    ("crates/wunoo-desktop/src/mac", "install.rs", rf"UsageDescription\", {TEXT}"),
    # What iOS itself shows.
    ("apps/ios", "*.swift", rf"(?:LocalizedStringResource = |IntentDescription\(|@Parameter\(title: |shortTitle: |Representation\(name: ){TEXT}"),
    ("apps/ios", "Info.plist", r"UsageDescription</key><string>([^<]+)</string>"),
]


SAID = {}


def collect():
    found = {}
    for folder, files, what in KINDS:
        for f in sorted((ROOT / folder).rglob(files)):
            s = f.read_text()
            # Not what only tests say.
            s = s.split("#[cfg(test)]\nmod ")[0]
            for m in re.finditer(what, s):
                if f.name != "words.rs":
                    SAID.setdefault(folder, []).append([m[1]])
                    found.setdefault(m[1].replace("\\$", "$"), f.relative_to(ROOT).as_posix())
    return found


def own(found, folder):
    """Some can read no .po files, and have their own words as they are there."""
    here = [t for t, _ in found.items() if any(t in f for f in SAID[folder])]
    all = {}
    for f in sorted((ROOT / "lang").glob("*.po")):
        old = read(f.read_text())
        all[f.stem] = {t: old[t] for t in here if old.get(t)}
    return json.dumps(all, ensure_ascii=False, indent=1) + "\n"


def for_harmony(found):
    """Its language knows JSON only as it is written in the program."""
    return "// Made by scripts/words.py\nexport const WORDS: Record<string, Record<string, string>> = " + own(found, "apps/harmony").rstrip() + ";\n"


def of_ios():
    """What iOS itself shows, it reads from files of its own."""
    plain, plist = KINDS[-2], KINDS[-1]
    texts = [m[1] for f in sorted((ROOT / plain[0]).rglob(plain[1])) for m in re.finditer(plain[2], f.read_text())]
    asks = re.findall(r"<key>(\w+UsageDescription)</key><string>([^<]+)</string>", (ROOT / plist[0] / plist[1]).read_text())
    all = {}
    for f in sorted((ROOT / "lang").glob("*.po")):
        old = read(f.read_text())
        for name, pairs in ("Localizable", [(t, t) for t in dict.fromkeys(texts)]), ("InfoPlist", asks):
            lines = [f'"{k}" = "{old[t]}";\n' for k, t in pairs if old.get(t)]
            all[ROOT / f"apps/ios/Wunoo/{f.stem}.lproj/{name}.strings"] = "/* Made by scripts/words.py */\n" + "".join(lines)
    return all


def read(po):
    all = {}
    for m in re.finditer(rf"^msgid {TEXT}\nmsgstr {TEXT}", po, re.M):
        all[m[1]] = m[2]
    return all


def main():
    check, found, missing = "--check" in sys.argv, collect(), 0
    for f in sorted((ROOT / "lang").glob("*.po")):
        old = read(f.read_text())
        old.pop("", None)
        out = f'msgid ""\nmsgstr ""\n"Content-Type: text/plain; charset=UTF-8\\n"\n"Language: {f.stem}\\n"\n'
        last = None
        for text, where in found.items():
            if where != last:
                out += f"\n#: {where}\n"
                last = where
            out += f'msgid "{text}"\nmsgstr "{old.get(text, "")}"\n\n'
        out = re.sub(r"\n{3,}", "\n\n", out).rstrip("\n") + "\n"
        none = [t for t in found if not old.get(t)]
        missing += len(none)
        # French has them in every other sentence, and two kinds on one page look careless.
        straight = [old[t] for t in found if re.search(r"\w'\w", old.get(t, ""))]
        missing += len(straight)
        print(f"{f.name}: {len(found) - len(none)} of {len(found)}")
        if check:
            for t in none:
                print(f"  missing: {t}")
            for t in straight:
                print(f"  ’ instead of ': {t}")
        elif out != f.read_text():
            f.write_text(out)
    # These are made of the others, so they are only to be brought up to date.
    for to, now in {
        ROOT / "apps/browser-extension/words.json": own(found, "apps/browser-extension"),
        ROOT / "apps/harmony/entry/src/main/ets/parts/Words.ets": for_harmony(found),
        **of_ios(),
    }.items():
        if to.exists() and to.read_text() == now:
            continue
        if check:
            print(f"{to.relative_to(ROOT)} is not up to date")
            missing += 1
        else:
            to.parent.mkdir(exist_ok=True)
            to.write_text(now)
    sys.exit(1 if check and missing else 0)


main()

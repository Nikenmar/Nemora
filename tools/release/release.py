"""Builds everything a release of the native Nemora is made of.

    python tools/release/release.py [--exe-only] [--notes <notes.md>] [--tag v3.1.0-stable]
                                    [--repository Nikenmar/Nemora]

1. The fonts built into the executable (`apps/desktop-native/fonts/make_fonts.py`), when they are not
   there: they are not committed. The icon fonts are made again every time, cut down to the icons the
   sources name now. Needs `pip install fonttools brotli` and `npm ci` in `apps/desktop`.
2. `nemora-mcp.exe` and `nemora-native.exe`, optimized.
3. The installer and, with `TAURI_SIGNING_PRIVATE_KEY`, its signature (`installer.py`).
4. With a signature and `--tag`: `latest.json`, which installed Nemoras, the web builds of 1.x to 3.0.x
   among them, ask for a new version. It has the shape tauri-action wrote for those releases.

The values baked in at build time (the Discord application, the Last.fm key, the secret that stored
logins are encrypted with) come from the environment, as in `.github/workflows/release.yml`, and here
from `apps/desktop/.env` for those the environment does not have. Without one its feature is off. A
build made by a bare `cargo build` has none of them.

Everything lands in `apps/desktop-native/target/release/bundle/nsis`; `--exe-only` stops at step 2.
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import installer  # noqa: E402

ROOT, NATIVE = installer.ROOT, installer.NATIVE
OUT = NATIVE / "target" / "release" / "bundle" / "nsis"
BAKED_IN = ["MAIN_VITE_DISCORD_CLIENT_ID", "MAIN_VITE_LAST_FM_API_KEY", "MAIN_VITE_ENCRYPTION_SECRET"]


def environment() -> dict[str, str]:
    """The environment of the build, with what `apps/desktop/.env` adds to it."""
    env = dict(os.environ)
    saved = ROOT / "apps" / "desktop" / ".env"
    for line in saved.read_text(encoding="utf-8-sig").splitlines() if saved.is_file() else []:
        name, found, value = line.strip().partition("=")
        if found and name in BAKED_IN and value.strip():
            env.setdefault(name, value.strip().strip("\"'"))
    for name in BAKED_IN:
        # An absent secret of GitHub is an empty string, which is not a value either.
        if not env.get(name):
            env.pop(name, None)
            print(f"without {name}: its feature will be off")
    return env


def run(arguments: list[str], folder: Path, env: dict[str, str]) -> None:
    print(">", " ".join(arguments), flush=True)
    subprocess.run(arguments, cwd=folder, env=env, check=True)


def latest(signature: Path, notes: str, tag: str, repository: str) -> dict:
    """`latest.json`: the newest version and where its installer is, for the updater of every build."""
    entry = {
        "signature": signature.read_text(encoding="utf8").strip(),
        "url": f"https://github.com/{repository}/releases/download/{tag}/{signature.name.removesuffix('.sig')}",
    }
    now = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")
    return {
        "version": installer.version(),
        "notes": notes,
        "pub_date": now,
        "platforms": {"windows-x86_64": entry, "windows-x86_64-nsis": entry},
    }


def main() -> int:
    arguments = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    arguments.add_argument("--exe-only", action="store_true", help="no installer: the two executables")
    arguments.add_argument("--notes", type=Path, help="the release's text, which the update card shows")
    arguments.add_argument("--tag", help="the release's tag on GitHub")
    arguments.add_argument("--repository", default="Nikenmar/Nemora")
    options = arguments.parse_args()

    version = installer.version()
    if options.tag and options.tag != f"v{version}":
        print(f"the tag is {options.tag}, the native build is {version}", file=sys.stderr)
        return 1
    env = environment()
    if not list((NATIVE / "assets" / "fonts").glob("*.ttf")):
        run([sys.executable, str(NATIVE / "fonts" / "make_fonts.py")], ROOT, env)
    else:
        run([sys.executable, str(NATIVE / "fonts" / "make_fonts.py"), "symbols"], ROOT, env)
    run(["cargo", "build", "--release", "--locked", "-p", "nemora-mcp"], ROOT, env)
    run(["cargo", "build", "--release", "--locked"], NATIVE, env)
    if options.exe_only:
        return 0

    sys.argv = [sys.argv[0]]
    code = installer.main()
    if code:
        return code
    built = OUT / f"Nemora_{version}_x64-setup.exe"
    # The README's button points at one name whatever the version.
    shutil.copyfile(built, OUT / "Nemora_x64-setup.exe")
    signature = built.with_name(built.name + ".sig")
    if options.tag and signature.is_file():
        notes = options.notes.read_text(encoding="utf8").strip() if options.notes else ""
        feed = latest(signature, notes, options.tag, options.repository)
        (OUT / "latest.json").write_text(json.dumps(feed, indent=2, ensure_ascii=False), encoding="utf8", newline="\n")
        print(OUT / "latest.json")
    elif options.tag:
        print("no signature (TAURI_SIGNING_PRIVATE_KEY): no latest.json", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())

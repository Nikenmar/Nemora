"""Installs the published web releases one after another and updates each to the new installer, as their
own updater does it (docs/gpui/06-platform-release.md, section 3).

    python tools/release/upgrade_check.py <Nemora_x.y.z-stable_x64-setup.exe> [<tag of an old release>...]

For GitHub's throwaway machine only: it installs, starts and removes Nemora for the user it runs as,
so it refuses to run anywhere else. Without tags it takes every release of 3.0.x. For each of them:

1. the old release is installed and started, so that it makes its profile;
2. the new installer runs over it with the updater's arguments (`/P /UPDATE`);
3. Nemora must be the new executable in the same folder, under one entry of the installed programs
   with the new version, with the new `nemora-mcp.exe` beside it;
4. the new one is started on the profile the old one left, and must open it and stay.

Step 4 only warns when it fails: the machine has no graphics card, and a window that cannot be drawn
there says nothing about the update.
"""
from __future__ import annotations

import os
import subprocess
import sys
import time
import winreg
from pathlib import Path

RELEASES = [
    "v3.0.0-stable",
    "v3.0.0-stable.hotfix1",
    "v3.0.1-stable",
    "v3.0.2-stable",
    "v3.0.5-stable",
    "v3.0.6-stable",
]
UNINSTALL = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
INSTALLED = Path(os.environ.get("LOCALAPPDATA", "")) / "Nemora"
PROFILE = Path(os.environ.get("APPDATA", "")) / "Nemora"
WEBVIEW = Path(os.environ.get("LOCALAPPDATA", "")) / "com.cmrdevs.nemora"


def entries() -> list[str]:
    """The versions of Nemora among the installed programs: one, or none."""
    found = []
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL) as programs:
        for index in range(winreg.QueryInfoKey(programs)[0]):
            with winreg.OpenKey(programs, winreg.EnumKey(programs, index)) as program:
                try:
                    if winreg.QueryValueEx(program, "DisplayName")[0] == "Nemora":
                        found.append(winreg.QueryValueEx(program, "DisplayVersion")[0])
                except FileNotFoundError:
                    continue
    return found


def stop() -> None:
    subprocess.run(["taskkill", "/im", "nemora.exe", "/t", "/f"], capture_output=True)
    time.sleep(2)


def stays(seconds: float) -> bool:
    """Starts the installed Nemora and says whether it still runs after this long."""
    started = subprocess.Popen([str(INSTALLED / "nemora.exe")])
    time.sleep(seconds)
    alive = started.poll() is None
    stop()
    return alive


def check(tag: str, new: Path, version: str) -> None:
    old = Path(f"Nemora_{tag.removeprefix('v')}_x64-setup.exe")
    subprocess.run(["gh", "release", "download", tag, "--pattern", old.name, "--clobber"], check=True)
    subprocess.run([str(old.resolve()), "/S"], check=True)
    assert entries() == [tag.removeprefix("v")], entries()
    web = (INSTALLED / "nemora.exe").stat().st_size
    if not stays(20) or not (PROFILE / "nemora.db").is_file():
        print(f"::warning::{tag} did not make its profile here")

    subprocess.run([str(new), "/P", "/UPDATE"], check=True, timeout=300)
    assert entries() == [version], entries()
    native = (INSTALLED / "nemora.exe").stat().st_size
    assert native != web, "nemora.exe is still the old one"
    assert (INSTALLED / "nemora-mcp.exe").is_file(), "no nemora-mcp.exe"
    if not stays(20):
        print(f"::warning::{version} did not stay open on the profile of {tag}")
    print(f"{tag} -> {version}: updated, {web} -> {native} bytes")

    subprocess.run([str(INSTALLED / "uninstall.exe"), "/S"], check=True)
    for _ in range(60):
        if not entries():
            break
        time.sleep(0.5)
    assert not entries(), "Nemora is still among the installed programs"
    # The uninstaller keeps the user's data; it is put aside, so the next release makes its own.
    for folder in (PROFILE, WEBVIEW):
        if folder.exists():
            folder.rename(folder.with_name(f"{folder.name} of {tag}"))


def main() -> int:
    if os.environ.get("GITHUB_ACTIONS") != "true":
        print("only on GitHub's machine: this replaces and removes the installed Nemora", file=sys.stderr)
        return 2
    new = Path(sys.argv[1]).resolve()
    version = new.name.removeprefix("Nemora_").removesuffix("_x64-setup.exe")
    for tag in sys.argv[2:] or RELEASES:
        check(tag, new, version)
    return 0


if __name__ == "__main__":
    sys.exit(main())

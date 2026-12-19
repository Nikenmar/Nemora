"""Builds the NSIS installer of the native build as tauri-bundler builds the web build's.

    python tools/release/installer.py [--exe <nemora-native.exe>] [--mcp <nemora-mcp.exe>]
                                      [--out <folder>] [--nsis <folder>]

The template in `nsis/` is the one Tauri's CLI 2.12.3 renders (`installer.nsi`, `utils.nsh`,
`FileAssociation.nsh`, `English.nsh`), copied byte for byte. It is rendered here with the values
tauri-bundler takes from `apps/desktop/src-tauri/tauri.conf.json` and `tauri.mcp.json`, so the
installer has the web build's identity: the same product, identifier, install mode, install folder,
executable name (`nemora.exe`), file associations, pictures, licence and hooks. Installing it over
3.0.x replaces the web build in place, and the web build's uninstaller entry stays the same one.

What differs from the web build's bundle: no WebView2 (the native build does not use it), and the
version is the native build's (`apps/desktop-native/Cargo.toml`).

NSIS is the one Tauri's CLI has put on this machine (in `tauri/NSIS` of the local application data),
else the same files from Tauri's releases, checked by their SHA-256 and kept in `target/nsis`.

The updater artifact (`.sig`) is signed when `TAURI_SIGNING_PRIVATE_KEY` is set, with Tauri's CLI,
as tauri-action signs it.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WEB = ROOT / "apps" / "desktop" / "src-tauri"
NATIVE = ROOT / "apps" / "desktop-native"
TEMPLATE = Path(__file__).resolve().parent / "nsis"
LOCAL = Path(os.environ.get("LOCALAPPDATA", "")) / "tauri" / "NSIS"
FETCHED = NATIVE / "target" / "nsis"
PLUGINS = Path("Plugins") / "x86-unicode" / "additional"

# What tauri-bundler downloads for the CLI 2.12.3, and the SHA-256 of each file.
NSIS = ("https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip",
        "ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8")
NSIS_UTILS = ("https://github.com/tauri-apps/nsis-tauri-utils/releases/download/"
              "nsis_tauri_utils-v0.5.3/nsis_tauri_utils.dll",
              "5ba143b5db4a87d32d6e7802e033330aae56cbceabe0d1e3ba41948385ad4709")


def fetched(source: tuple[str, str]) -> bytes:
    url, digest = source
    with urllib.request.urlopen(url, timeout=120) as response:
        data = response.read()
    if hashlib.sha256(data).hexdigest() != digest:
        raise SystemExit(f"{url} is not the file it was")
    return data


def nsis_folder() -> Path:
    """NSIS with Tauri's plugin: the one on this machine, or one fetched for this build."""
    for folder in (LOCAL, FETCHED):
        if (folder / "makensis.exe").is_file() and (folder / PLUGINS / "nsis_tauri_utils.dll").is_file():
            return folder
    FETCHED.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(io.BytesIO(fetched(NSIS))) as archive:
        # Everything in the archive is in one folder, `nsis-3.13`.
        for item in archive.infolist():
            inside = Path(*Path(item.filename).parts[1:])
            if item.is_dir() or not inside.parts:
                continue
            (FETCHED / inside).parent.mkdir(parents=True, exist_ok=True)
            (FETCHED / inside).write_bytes(archive.read(item))
    (FETCHED / PLUGINS).mkdir(parents=True, exist_ok=True)
    (FETCHED / PLUGINS / "nsis_tauri_utils.dll").write_bytes(fetched(NSIS_UTILS))
    return FETCHED


# --- Handlebars, the part of it the template uses ---------------------------------------------

TAG = re.compile(r"\{\{(~?)([^{}]*?)(~?)\}\}")


def nsis_escaped(value: str) -> str:
    """tauri-bundler's escape function: what NSIS would read as its own syntax."""
    out = []
    for char in value:
        out.append({'"': '$\\"', "$": "$$", "`": "$\\`", "\n": "$\\n", "\t": "$\\t", "\r": "$\\r"}.get(char, char))
    return "".join(out)


def parse(text: str):
    """The template as a tree: text, expressions, `if` and `each` blocks."""
    root: list = []
    stack = [("root", None, root)]
    position = 0
    for match in TAG.finditer(text):
        before = text[position:match.start()]
        if match.group(1):
            before = before.rstrip()
        stack[-1][2].append(("text", before))
        position = match.end()
        expression = match.group(2).strip()
        trims_after = bool(match.group(3))
        if expression.startswith("#"):
            kind, _, rest = expression[1:].partition(" ")
            node = (kind, rest.strip(), [])
            stack[-1][2].append(node)
            stack.append(node)
        elif expression.startswith("/"):
            kind = expression[1:]
            assert stack[-1][0] == kind, f"{kind} closes {stack[-1][0]}"
            stack.pop()
        else:
            stack[-1][2].append(("expression", expression))
        if trims_after:
            rest = text[position:]
            position += len(rest) - len(rest.lstrip())
    stack[-1][2].append(("text", text[position:]))
    assert len(stack) == 1, "a block is not closed"
    return root


def lookup(name: str, scopes: list[dict]):
    if name.startswith('"'):
        return name.strip('"')
    if name == "this":
        return scopes[-1]["this"]
    if name == "this.[1]":
        return scopes[-1]["this"][1]
    if name == "@key":
        return scopes[-1]["@key"]
    head, _, tail = name.partition(".")
    for scope in reversed(scopes):
        if head in scope:
            value = scope[head]
            for part in tail.split(".") if tail else []:
                value = value.get(part) if isinstance(value, dict) else None
            return value
    return None


def evaluate(expression: str, scopes: list[dict]) -> str:
    words = expression.split()
    if words[0] == "no-escape":
        return str(lookup(words[1], scopes))
    if words[0] == "or":
        return nsis_escaped(str(next((v for v in (lookup(w, scopes) for w in words[1:]) if v), "")))
    if words[0] == "association-description":
        description, ext = lookup(words[1], scopes), lookup(words[2], scopes)
        return nsis_escaped(description or f"{ext.upper()} File")
    value = lookup(expression, scopes)
    return nsis_escaped("" if value is None else str(value))


def render(nodes, scopes: list[dict]) -> str:
    out = []
    for node in nodes:
        kind = node[0]
        if kind == "text":
            out.append(node[1])
        elif kind == "expression":
            out.append(evaluate(node[1], scopes))
        elif kind == "if":
            if lookup(node[1], scopes):
                out.append(render(node[2], scopes))
        elif kind == "each":
            source, _, alias = node[1].partition(" as ")
            alias = alias.strip().strip("|").strip() if alias else None
            items = lookup(source.strip(), scopes) or []
            pairs = items.items() if isinstance(items, dict) else enumerate(items)
            for key, item in pairs:
                scope = {"this": item, "@key": key}
                if alias:
                    scope[alias] = item
                out.append(render(node[2], scopes + [scope]))
        else:
            raise ValueError(f"no block {kind}")
    return "".join(out)


# --- The values -----------------------------------------------------------------------------------

def values(exe: Path, mcp: Path | None, out: Path, work: Path, plugins: Path) -> dict:
    config = json.loads((WEB / "tauri.conf.json").read_text(encoding="utf8"))
    nsis = config["bundle"]["windows"]["nsis"]
    full = version()
    major, minor, patch = re.match(r"(\d+)\.(\d+)\.(\d+)", full).groups()
    product = config["productName"]
    binary = config["mainBinaryName"]
    identifier = config["identifier"]

    # The executable goes in under the web build's name: the template copies the file as it is named.
    staged = work / f"{binary}.exe"
    shutil.copyfile(exe, staged)
    binaries = {}
    if mcp is not None:
        binaries[str(mcp)] = "nemora-mcp.exe"
    size = staged.stat().st_size + sum(Path(path).stat().st_size for path in binaries)

    shutil.copyfile(TEMPLATE / "English.nsh", work / "English.nsh")
    for name in ("utils.nsh", "FileAssociation.nsh"):
        shutil.copyfile(TEMPLATE / name, work / name)
    hooks = WEB / "installer" / "hooks.nsh" if mcp is not None else None

    return {
        "compression": "lzma",
        "signed_plugins_path": None,
        "installer_hooks": str(hooks) if hooks else None,
        "manufacturer": config["bundle"].get("publisher") or identifier.split(".")[1],
        "product_name": product,
        "version": full,
        "version_with_build": f"{major}.{minor}.{patch}.0",
        "homepage": config["bundle"].get("homepage", ""),
        "install_mode": nsis["installMode"],
        "license": str((WEB / config["bundle"]["licenseFile"]).resolve()),
        "installer_icon": str((WEB / nsis["installerIcon"]).resolve()),
        "sidebar_image": str((WEB / nsis["sidebarImage"]).resolve()),
        "header_image": str((WEB / nsis["headerImage"]).resolve()),
        "uninstaller_icon": "",
        "uninstaller_header_image": "",
        "main_binary_name": binary,
        "main_binary_path": str(staged),
        "bundle_id": identifier,
        "copyright": config["bundle"].get("copyright", ""),
        "out_file": str(out / f"{product}_{full}_x64-setup.exe"),
        "arch": "x64",
        "additional_plugins_path": str(plugins),
        "allow_downgrades": "true",
        "display_language_selector": "true" if nsis.get("displayLanguageSelector") else "false",
        "install_webview2_mode": "skip",
        "webview2_installer_args": "",
        "webview2_bootstrapper_path": "",
        "webview2_installer_path": "",
        "minimum_webview2_version": "",
        "uninstaller_sign_cmd": "",
        "estimated_size": str(size // 1024),
        "start_menu_folder": nsis.get("startMenuFolder", ""),
        "languages": ["English"],
        "language_files": [str(work / "English.nsh")],
        "resources_dirs": [],
        "resources": {},
        "resources_ancestors": [],
        "binaries": binaries,
        "file_associations": config["bundle"]["fileAssociations"],
        "deep_link_protocols": [],
    }


def main() -> int:
    arguments = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    arguments.add_argument("--exe", type=Path, default=NATIVE / "target" / "release" / "nemora-native.exe")
    arguments.add_argument("--mcp", type=Path, default=ROOT / "target" / "release" / "nemora-mcp.exe",
                           help="nemora-mcp.exe to ship beside Nemora; `none` for an installer without it")
    arguments.add_argument("--out", type=Path, default=NATIVE / "target" / "release" / "bundle" / "nsis")
    arguments.add_argument("--nsis", type=Path, help="a folder of NSIS with Tauri's plugin, instead of the usual one")
    options = arguments.parse_args()

    mcp = None if str(options.mcp) == "none" else options.mcp
    for needed in [options.exe] + ([mcp] if mcp else []):
        if not needed.is_file():
            print(f"missing: {needed}", file=sys.stderr)
            return 1
    nsis = (options.nsis or nsis_folder()).resolve()
    out = options.out.resolve()
    work = out / "work"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)

    template = (TEMPLATE / "installer.nsi").read_text(encoding="utf8")
    script = render(parse(template), [values(options.exe.resolve(), mcp and mcp.resolve(), out, work, nsis / PLUGINS)])
    # makensis reads a script with a byte order mark as UTF-8 (`Unicode true`), as tauri-bundler writes it.
    installer_script = work / "installer.nsi"
    installer_script.write_bytes(b"\xef\xbb\xbf" + script.encode("utf8"))

    built = subprocess.run([str(nsis / "makensis.exe"), "-V3", "-INPUTCHARSET", "UTF8", str(installer_script)],
                           cwd=work, capture_output=True, text=True, encoding="utf8", errors="replace")
    if built.returncode != 0:
        print(built.stdout[-4000:], built.stderr[-2000:], sep="\n", file=sys.stderr)
        return built.returncode
    installer = out / f"Nemora_{version()}_x64-setup.exe"
    print(installer)

    key = os.environ.get("TAURI_SIGNING_PRIVATE_KEY")
    if key:
        tauri = ROOT / "apps" / "desktop" / "node_modules" / ".bin" / "tauri.cmd"
        signed = subprocess.run([str(tauri), "signer", "sign", "--app-version", version(), str(installer)],
                                capture_output=True, text=True)
        if signed.returncode != 0:
            print(signed.stdout, signed.stderr, sep="\n", file=sys.stderr)
            return signed.returncode
        print(f"{installer}.sig")
    return 0


def version() -> str:
    """The native build's version, which is the release's."""
    return tomllib.loads((NATIVE / "Cargo.toml").read_text(encoding="utf8"))["package"]["version"]


if __name__ == "__main__":
    sys.exit(main())

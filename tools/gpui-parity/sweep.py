"""Draws every surface of surfaces.toml with the native build and compares it with the reference.

    python tools/gpui-parity/sweep.py <data.toml> [--only id,id] [--themes dark,light] [--exe <path>]
                                     [--compare-only]

The arguments of each surface are in native.toml; <data.toml> holds what is the user's and stays out of the
repository: where the reference, the build and the copies of the profile are, and the titles and ids
the surfaces open (native.toml's @names). Every window is drawn on a desktop nobody sees (hidden.py),
muted, with no tray icon. For each shot the script prints the pixel axis of compare.py; at the end it
writes <out>/sweep.json and <out>/sweep.md, one row per surface with both themes.

The reference of a shot is looked for in the data file's references in turn: the reference of
surfaces.toml first, then the matrix's (matrix.mjs, the language and scale runs). `--only` takes ids,
and `<surface>@` for every variant of a surface.
"""
import argparse
import ctypes
import json
import os
import re
import sys
import time
import tomllib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import compare as compare_tool  # noqa: E402
import hidden  # noqa: E402

THEMES = ("dark", "light")
TIMEOUT = 120


def load(path):
    with open(path, "rb") as file:
        return tomllib.load(file)


def fill(word, values):
    def value(match):
        name = match.group(1)
        if name not in values:
            raise SystemExit(f"the data file has no value {name}")
        return str(values[name])

    return re.sub(r"@([a-z0-9_]+)", value, word)


def plan(surface, spec, theme, data, base):
    run = spec.get(f"run_{theme}", spec.get("run", "library"))
    runs = data["runs"]
    if run not in runs:
        raise SystemExit(f"{surface}: the data file names no folder for run {run}")
    args = [*spec.get(theme, spec.get("args", [])), *spec.get("more", [])]
    words = ["--theme", theme, "--profile", runs[run], *base.get(run, base["library"]), *args]
    return [fill(word, data.get("values", {})) for word in words]


def expand(native):
    """The surfaces of native.toml in the order of surfaces.toml, its menus and dialogs, then the shots of its sets."""
    order = [s["id"] for s in load(os.path.join(HERE, "surfaces.toml"))["surface"]]
    surfaces = native["surface"]
    entries = [(surface, surfaces.get(surface)) for surface in order]
    for surface, spec in native.get("openers", {}).items():
        spec = spec if isinstance(spec, dict) else {"args": spec}
        entries.append((surface, {"run": "openers", "themes": ["dark"], **spec}))
    for group in native.get("set", []):
        for value in group["values"]:
            name = group["name"].replace("@@", value)
            for surface in group["surfaces"]:
                # A table of its own for the variant stands in place of the surface's.
                spec = dict(surfaces.get(f"{surface}@{name}", surfaces[surface]))
                spec["more"] = [word.replace("@@", value) for word in group.get("args", [])]
                spec["env"] = {key: text.replace("@@", value) for key, text in group.get("env", {}).items()}
                spec["base"] = surface
                for key in ("run", "themes"):
                    if key in group:
                        spec[key] = group[key].replace("@@", value) if key == "run" else group[key]
                        if key == "run":
                            spec.pop("run_dark", None)
                            spec.pop("run_light", None)
                entries.append((f"{surface}@{name}", spec))
    return entries


def find_reference(references, name):
    """The reference shot and its layout dump: the first folder of the data file's references that has it."""
    for folder in references:
        png = os.path.join(folder, "png", f"{name}.png")
        if os.path.exists(png):
            layout = os.path.join(folder, "layout", f"{name}.json")
            return png, layout if os.path.exists(layout) else None
    return None, None


def shoot(exe, words, png, env=None):
    """Draws the surface on the hidden desktop; env is added to the window's environment."""
    if os.path.exists(png):
        os.remove(png)
    before = {key: os.environ.get(key) for key in env or {}}
    os.environ.update(env or {})
    try:
        app = hidden.App([exe, *words, "--capture", png])
    finally:
        for key, value in before.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value
    code = app.wait(TIMEOUT)
    if code is None:
        hidden.kernel.TerminateProcess(app.info.process, 1)
        return "timed out"
    if code != 0 or not os.path.exists(png):
        return f"exit {code}"
    return None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("data")
    parser.add_argument("--only", default="")
    parser.add_argument("--themes", default="dark,light")
    parser.add_argument("--exe")
    parser.add_argument("--compare-only", action="store_true")
    options = parser.parse_args()

    data = load(options.data)
    references, out = data["references"], data["out"]
    exe = options.exe or data["exe"]
    os.makedirs(os.path.join(out, "png"), exist_ok=True)
    os.makedirs(os.path.join(out, "diff"), exist_ok=True)
    os.environ["NEMORA_NO_TRAY"] = "1"
    # Below normal: the user goes on working while the sweep runs. The windows inherit it.
    ctypes.windll.kernel32.SetPriorityClass(ctypes.windll.kernel32.GetCurrentProcess(), 0x4000)

    native = load(os.path.join(HERE, "native.toml"))
    entries = expand(native)
    only = [s for s in options.only.split(",") if s]
    wanted_themes = [t for t in options.themes.split(",") if t]
    results_path = os.path.join(out, "sweep.json")
    results = load_json(results_path)

    for surface, spec in entries:
        if only and not any(surface == o or (o.endswith("@") and surface.startswith(o)) for o in only):
            continue
        if spec is None:
            results[surface] = {"skip": "not in native.toml"}
            continue
        if "skip" in spec:
            results[surface] = {"skip": spec["skip"]}
            continue
        row = results.setdefault(surface, {})
        row.pop("skip", None)
        for theme in spec.get("themes", THEMES):
            if theme not in wanted_themes:
                continue
            name = f"{surface}.{theme}"
            png = os.path.join(out, "png", f"{name}.png")
            reference, layout = find_reference(references, name)
            if reference is None:
                row[theme] = {"error": "no reference"}
                print(f"{name}: no reference", flush=True)
                continue
            started = time.time()
            words = plan(surface, spec, theme, data, native["base"])
            failed = None if options.compare_only else shoot(exe, words, png, spec.get("env"))
            if failed:
                row[theme] = {"error": failed}
                print(f"{name}: {failed}", flush=True)
                continue
            said = compare_tool.compare(reference, png, layout, os.path.join(out, "diff", f"{name}.png"), None,
                                        spec.get("element"), spec.get("exclude", ()))
            row[theme] = said
            shown = said.get("error") or f"{said['within']:.3f}% {'PASS' if said['pass'] else 'FAIL'}"
            print(f"{name}: {shown} ({time.time() - started:.0f} s)", flush=True)
        with open(results_path, "w", encoding="utf-8") as file:
            json.dump(results, file, ensure_ascii=False, indent=1)

    write_table(entries, results, os.path.join(out, "sweep.md"))


def load_json(path):
    if not os.path.exists(path):
        return {}
    with open(path, encoding="utf-8") as file:
        return json.load(file)


def cell(said):
    if said is None:
        return "-"
    if "error" in said:
        return said["error"]
    return f"{said['within']:.2f}%".replace(".", ",") + ("" if said["pass"] else " ✗")


def write_table(entries, results, path):
    lines = ["| Поверхность | Светлая | Тёмная | Примечание |", "|---|---|---|---|"]
    passed = total = 0
    for surface, spec in entries:
        row = results.get(surface)
        if row is None:
            continue
        spec = spec or {}
        if "skip" in row:
            lines.append(f"| `{surface}` | - | - | не снимается: {row['skip']} |")
            continue
        for theme in THEMES:
            said = row.get(theme)
            if said and "within" in said:
                total += 1
                passed += said["pass"]
        note = spec.get("note", "") if "base" not in spec else ""
        if "element" in spec:
            note = (note + "; " if note else "") + "сравнивается только диалог"
        if "exclude" in spec:
            note = (note + "; " if note else "") + "без намеренно изменённой части"
        lines.append(f"| `{surface}` | {cell(row.get('light'))} | {cell(row.get('dark'))} | {note} |")
    lines.append("")
    lines.append(f"Проходят {passed} снимков из {total}.")
    with open(path, "w", encoding="utf-8") as file:
        file.write("\n".join(lines) + "\n")
    print(f"{passed} of {total} shots pass; table in {path}")


if __name__ == "__main__":
    main()

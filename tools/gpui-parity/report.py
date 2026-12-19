"""Puts the last sweep (sweep.py) on one page: reference, native shot, difference, numbers, status.

    python tools/gpui-parity/report.py <data.toml> [--results <sweep.json>]

Writes <out>/report.html, which points to the pictures where they lie. Those that fail come first.
The pictures show the user's library: the page stays out of the repository.
"""
import argparse
import html
import os
import pathlib

import sweep

STYLE = """
body { font: 14px/1.45 system-ui, sans-serif; margin: 24px; background: #16181c; color: #e6e7ea }
h2 { font-size: 15px; margin: 28px 0 6px } .fail { color: #ff8f8f } .pass { color: #7fd6a0 }
.row { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px }
figure { margin: 0 } img { width: 100%; border: 1px solid #33363d } figcaption, p { color: #a9adb6; margin: 2px 0 }
"""


def picture(path, caption):
    if path is None or not os.path.exists(path):
        return f"<figure><figcaption>{caption}: нет</figcaption></figure>"
    uri = html.escape(pathlib.Path(path).absolute().as_uri())
    return f'<figure><a href="{uri}"><img loading="lazy" src="{uri}"></a><figcaption>{caption}</figcaption></figure>'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("data")
    parser.add_argument("--results")
    options = parser.parse_args()
    data = sweep.load(options.data)
    out = data["out"]
    results = sweep.load_json(options.results or os.path.join(out, "sweep.json"))
    shots = []
    for surface, spec in sweep.expand(sweep.load(os.path.join(sweep.HERE, "native.toml"))):
        for theme in sweep.THEMES:
            said = results.get(surface, {}).get(theme)
            if said:
                shots.append((bool(said.get("pass")), f"{surface}.{theme}", said, (spec or {}).get("note", "")))
    shots.sort(key=lambda shot: shot[0])
    passed = sum(shot[0] for shot in shots)
    parts = [f"<!DOCTYPE html><meta charset=utf-8><title>Сверка натива с 3.0.5</title><style>{STYLE}</style>",
             f"<h1>Проходят {passed} снимков из {len(shots)}</h1>"]
    for is_passed, name, said, note in shots:
        status = "pass" if is_passed else "fail"
        numbers = said.get("error") or (f"в допуске {said['within']:.2f}%, не совпало пикселей "
                                        f"{said['failing_pixels']}, наибольшая разность {said['largest']}")
        reference, _ = sweep.find_reference(data["references"], name)
        parts.append(f'<h2 class="{status}">{html.escape(name)}</h2><p>{html.escape(numbers)}</p>')
        if note:
            parts.append(f"<p>{html.escape(note)}</p>")
        parts += ['<div class="row">', picture(reference, "3.0.5"),
                  picture(os.path.join(out, "png", f"{name}.png"), "натив"),
                  picture(os.path.join(out, "diff", f"{name}.png"), "разница"), "</div>"]
    path = os.path.join(out, "report.html")
    with open(path, "w", encoding="utf-8") as file:
        file.write("\n".join(parts))
    print(f"{passed} of {len(shots)} shots pass; {path}")


if __name__ == "__main__":
    main()

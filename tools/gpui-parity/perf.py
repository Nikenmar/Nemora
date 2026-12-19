"""Start, processor and memory of both builds, side by side (docs/gpui/03-parity.md, section 10).

    python tools/gpui-parity/perf.py --native <release nemora-native.exe> --web <3.0.5 nemora.exe> \
        --source <reference profile> --out <dir>

Both builds run on the hidden desktop (hidden.py), on copies of the reference profile, with the sound
off and no tray icon. What is measured, over the process and every process it started:

- start: from the process's creation to the first frame of its window, and to Home with its covers,
  told apart by the colours of a picture of the window;
- the processor over 10 s at rest on Home and over 10 s while the stand's song plays, in percent of one
  core;
- memory at rest: private bytes and working set, summed over the processes.

The web build runs under its stand (tools/redesign/shots.mjs with perf.mjs), which marks the phases in
its run's marks.jsonl; the native build is started twice (`--play`, then `--play <that song>`) and
measured at the same moments after Home has its covers, both times on Home (`--open Home`). The frame
rate is not measured: Windows does not compose a desktop nobody sees, so how often a page that moves
is drawn there says nothing, and the processor while a song plays (the equalizer of Home moves) is
only a hint. Writes <out>/perf.json and prints a table.
"""
import argparse
import ctypes
import glob
import json
import os
import shutil
import sqlite3
import sys
import threading
import time
from ctypes import wintypes

from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import hidden  # noqa: E402

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
REST, AFTER = 10.0, 3.0
user, kernel, gdi, psapi = hidden.user, hidden.kernel, ctypes.windll.gdi32, ctypes.windll.psapi
user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
for f in (user.GetWindowDC, gdi.CreateCompatibleDC, gdi.CreateCompatibleBitmap, gdi.SelectObject):
    f.restype = ctypes.c_void_p
user.GetWindowDC.argtypes = [wintypes.HWND]
user.ReleaseDC.argtypes = [wintypes.HWND, ctypes.c_void_p]
gdi.CreateCompatibleDC.argtypes = [ctypes.c_void_p]
gdi.CreateCompatibleBitmap.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
gdi.SelectObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
gdi.DeleteObject.argtypes = [ctypes.c_void_p]
gdi.DeleteDC.argtypes = [ctypes.c_void_p]
gdi.GetDIBits.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint]
user.PrintWindow.argtypes = [wintypes.HWND, ctypes.c_void_p, ctypes.c_uint]
user.PostMessageW.argtypes = [wintypes.HWND, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
kernel.OpenProcess.restype = wintypes.HANDLE
kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
kernel.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(ctypes.c_uint64)] * 4
kernel.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
kernel.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]


class Entry(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("pid", wintypes.DWORD), ("heap", ctypes.c_size_t),
                ("module", wintypes.DWORD), ("threads", wintypes.DWORD), ("parent", wintypes.DWORD), ("base", ctypes.c_long),
                ("flags", wintypes.DWORD), ("exe", ctypes.c_wchar * 260)]


class Memory(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
        (name, ctypes.c_size_t) for name in ("peak_set", "working_set", "peak_paged", "paged", "peak_nonpaged", "nonpaged",
                                             "pagefile", "peak_pagefile", "private")]


kernel.Process32FirstW.argtypes = kernel.Process32NextW.argtypes = [wintypes.HANDLE, ctypes.POINTER(Entry)]
psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Memory), wintypes.DWORD]


def processes():
    """(pid, parent, exe name) of every process now."""
    snapshot, entry, found = kernel.CreateToolhelp32Snapshot(2, 0), Entry(), []
    entry.size = ctypes.sizeof(Entry)
    more = kernel.Process32FirstW(snapshot, ctypes.byref(entry))
    while more:
        found.append((entry.pid, entry.parent, entry.exe))
        more = kernel.Process32NextW(snapshot, ctypes.byref(entry))
    kernel.CloseHandle(snapshot)
    return found


def descendants(root):
    """The process and every process it started, by their parents now."""
    listed = processes()
    pids, grew = {root}, True
    while grew:
        grew = False
        for pid, parent, _ in listed:
            if parent in pids and pid not in pids:
                pids.add(pid)
                grew = True
    return pids


def epoch_ms(filetime):
    return filetime / 1e4 - 11_644_473_600_000


class Tree:
    """A process and those it started, sampled every 250 ms from a thread of its own. Handles stay open,
    so a process that ended still counts the time it spent."""

    def __init__(self, root):
        self.root, self.handles, self.samples, self.alive = root, {}, [], True
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.thread.start()

    def pids(self):
        return descendants(self.root)

    def times(self, handle):
        t = [ctypes.c_uint64() for _ in range(4)]
        kernel.GetProcessTimes(handle, *map(ctypes.byref, t))
        return t[0].value, (t[2].value + t[3].value) / 1e7

    def created(self):
        return epoch_ms(self.times(self.handles[self.root])[0])

    def sample(self):
        pids = self.pids()
        for pid in pids - self.handles.keys():
            handle = kernel.OpenProcess(0x1000 | 0x0010, False, pid)
            if handle:
                self.handles[pid] = handle
        spent = sum(self.times(handle)[1] for handle in self.handles.values())
        private = working = 0
        for pid in pids & self.handles.keys():
            memory = Memory()
            memory.cb = ctypes.sizeof(Memory)
            if psapi.GetProcessMemoryInfo(self.handles[pid], ctypes.byref(memory), memory.cb):
                private, working = private + memory.private, working + memory.working_set
        self.samples.append({"at": time.time() * 1000, "spent": spent, "private": private, "working": working, "count": len(pids)})

    def run(self):
        while self.alive:
            self.sample()
            time.sleep(0.25)

    def stop(self):
        self.alive = False
        self.thread.join()

    def between(self, start, end):
        """Processor in percent of one core and memory in MB, from the samples between two moments."""
        inside = [s for s in self.samples if start <= s["at"] <= end]
        first, last = inside[0], inside[-1]
        seconds = (last["at"] - first["at"]) / 1000
        return {
            "processor": round((last["spent"] - first["spent"]) / seconds * 100, 1),
            "private_mb": round(sum(s["private"] for s in inside) / len(inside) / 2**20),
            "working_mb": round(sum(s["working"] for s in inside) / len(inside) / 2**20),
            "processes": max(s["count"] for s in inside),
        }


def windows(pids):
    found = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
    def each(hwnd, _):
        owner, box = wintypes.DWORD(), wintypes.RECT()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        user.GetClientRect(hwnd, ctypes.byref(box))
        if owner.value in pids and user.IsWindowVisible(hwnd) and box.right > 600 and box.bottom > 400:
            found.append(hwnd)
        return True

    user.EnumWindows(each, 0)
    return found


def colours(hwnd):
    box = wintypes.RECT()
    user.GetClientRect(hwnd, ctypes.byref(box))
    width, height = box.right, box.bottom
    screen = user.GetWindowDC(hwnd)
    memory = gdi.CreateCompatibleDC(screen)
    bitmap = gdi.CreateCompatibleBitmap(screen, width, height)
    gdi.SelectObject(memory, bitmap)
    user.PrintWindow(hwnd, memory, 3)
    header = (ctypes.c_uint32 * 10)(40, width, (-height) & 0xFFFFFFFF, 1 | (32 << 16), 0, 0, 0, 0, 0, 0)
    data = ctypes.create_string_buffer(width * height * 4)
    gdi.GetDIBits(memory, bitmap, 0, height, data, header, 0)
    gdi.DeleteObject(bitmap)
    gdi.DeleteDC(memory)
    user.ReleaseDC(hwnd, screen)
    picture = Image.frombuffer("RGB", (width, height), data, "raw", "BGRX", 0, 1).reduce(2)
    return len(picture.getcolors(1 << 24) or []), picture


FRAME, COVERS = 1000, 20_000


def first_pictures(tree, keep, seconds=90):
    """The moments the tree's window first shows more than FRAME colours (the shell is drawn, its
    content may still be placeholders) and more than COVERS (Home with its covers, 56 to 73 thousand in
    the stands' pictures); both pictures are kept as <keep>-frame.png and <keep>-covers.png."""
    deadline, frame = time.time() + seconds, None
    while time.time() < deadline:
        for hwnd in windows(tree.pids()):
            at = time.time() * 1000
            count, picture = colours(hwnd)
            if frame is None and count > FRAME:
                frame = at
                picture.save(f"{keep}-frame.png")
            if count > COVERS:
                picture.save(f"{keep}-covers.png")
                return frame, at, hwnd
        time.sleep(0.05)
    raise TimeoutError("no window showed Home with its covers")


def copy_profile(source, to):
    """A copy that makes no sound and tells Discord nothing: a release build carries its application id."""
    shutil.rmtree(to, ignore_errors=True)
    shutil.copytree(source, to)
    db = sqlite3.connect(os.path.join(to, "nemora.db"))
    row = db.execute("select value from settings_device where key='view.playback'").fetchone()
    if row:
        value = json.loads(json.loads(row[0]))
        value.setdefault("volume", {})["isMuted"] = True
        text = json.dumps(json.dumps(value, ensure_ascii=False, separators=(",", ":")), ensure_ascii=False)
        db.execute("update settings_device set value=? where key='view.playback'", (text,))
    db.execute("update settings_shared set value=replace(value, '\"enableDiscordRPC\":true', '\"enableDiscordRPC\":false') where key='preferences'")
    db.commit()
    db.close()


def web(options):
    out = os.path.join(options.out, "web")
    shutil.rmtree(out, ignore_errors=True)
    stand = hidden.App([shutil.which("node"), "tools/redesign/shots.mjs", "--exe", options.web, "--source", options.source,
                        "--label", "perf", "--out", out, "--skip-empty", "--themes", "dark", "--port", "9381",
                        "--shots-file", "tools/gpui-parity/perf.mjs", "--only", "perf-rest,perf-play"])
    assert user.SetThreadDesktop(stand.desktop)
    name, deadline = os.path.basename(options.web).lower(), time.time() + 120
    app = None
    while app is None and time.time() < deadline:
        under = descendants(stand.pid)
        app = next((pid for pid, _, exe in processes() if exe.lower() == name and pid in under), None)
        time.sleep(0.02)
    tree = Tree(app)
    frame, covers, _ = first_pictures(tree, os.path.join(options.out, "web"))
    code = stand.wait(300)
    tree.stop()
    if code is None:
        kernel.TerminateProcess(stand.info.process, 1)
        raise TimeoutError("the web stand did not end")
    marks = {}
    for line in open(glob.glob(os.path.join(out, "**", "marks.jsonl"), recursive=True)[0], encoding="utf8"):
        mark = json.loads(line)
        marks[mark["name"]] = mark
    return {
        "frame_s": round((frame - tree.created()) / 1000, 2),
        "covers_s": round((covers - tree.created()) / 1000, 2),
        "rest": tree.between(marks["rest-start"]["at"], marks["rest-end"]["at"]),
        "playing": tree.between(marks["play-start"]["at"], marks["play-end"]["at"]),
    }, marks["play"]["data"]["path"]


def native(options, song):
    os.environ["NEMORA_NO_TRAY"] = "1"
    found = {}
    for phase, extra in (("rest", []), ("playing", [song])):
        profile = os.path.join(options.out, f"native-{phase}")
        copy_profile(options.source, profile)
        app = hidden.App([options.native, "--profile", profile, "--play", "--open", "Home", *extra])
        assert user.SetThreadDesktop(app.desktop)
        tree = Tree(app.pid)
        frame, covers, hwnd = first_pictures(tree, os.path.join(options.out, f"native-{phase}"))
        time.sleep(max(0.0, (covers + (AFTER + REST + 0.5) * 1000) / 1000 - time.time()))
        user.PostMessageW(hwnd, 0x10, 0, 0)
        if app.wait(15) is None:
            kernel.TerminateProcess(app.info.process, 1)
        tree.stop()
        start = covers + AFTER * 1000
        found[phase] = tree.between(start, start + REST * 1000)
        if phase == "rest":
            found["frame_s"] = round((frame - tree.created()) / 1000, 2)
            found["covers_s"] = round((covers - tree.created()) / 1000, 2)
    return found


def main():
    parser = argparse.ArgumentParser()
    for name in ("native", "web", "source", "out"):
        parser.add_argument(f"--{name}", required=True)
    options = parser.parse_args()
    for name in ("native", "web", "source", "out"):
        setattr(options, name, os.path.abspath(getattr(options, name)))
    os.chdir(REPO)
    os.makedirs(options.out, exist_ok=True)
    quiet = os.path.join(options.out, "profile")
    copy_profile(options.source, quiet)
    options.source = quiet
    measured = {}
    measured["web"], song = web(options)
    measured["native"] = native(options, song)
    with open(os.path.join(options.out, "perf.json"), "w", encoding="utf8") as file:
        json.dump(measured, file, indent=2)
    rows = [
        ("start to the first frame, s", lambda m: m["frame_s"]),
        ("start to Home with its covers, s", lambda m: m["covers_s"]),
        ("processor at rest, % of a core", lambda m: m["rest"]["processor"]),
        ("processor playing, % of a core", lambda m: m["playing"]["processor"]),
        ("private bytes at rest, MB", lambda m: m["rest"]["private_mb"]),
        ("working set at rest, MB", lambda m: m["rest"]["working_mb"]),
        ("private bytes playing, MB", lambda m: m["playing"]["private_mb"]),
        ("processes", lambda m: m["rest"]["processes"]),
    ]
    print(f"| {'':34} | native | web |\n|---|---|---|")
    for label, read in rows:
        print(f"| {label:34} | {read(measured['native'])} | {read(measured['web'])} |")


if __name__ == "__main__":
    main()

"""Runs a program on a desktop of its own: its windows are never on the user's screen and can not take
the focus. As a script: hidden.py <exe> [args...], waits and returns the program's exit code."""
import ctypes
import subprocess
import sys
from ctypes import wintypes

NAME = "NemoraStand"
user = ctypes.WinDLL("user32", use_last_error=True)
kernel = ctypes.WinDLL("kernel32", use_last_error=True)
user.CreateDesktopW.restype = wintypes.HANDLE
user.CreateDesktopW.argtypes = [wintypes.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
user.SetThreadDesktop.argtypes = [wintypes.HANDLE]


class StartupInfo(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("reserved", wintypes.LPWSTR), ("desktop", wintypes.LPWSTR), ("title", wintypes.LPWSTR)] + [
        (n, wintypes.DWORD) for n in ("x", "y", "w", "h", "cw", "ch", "fill", "flags")
    ] + [("show", wintypes.WORD), ("cb2", wintypes.WORD), ("res2", ctypes.c_void_p)] + [
        (n, wintypes.HANDLE) for n in ("stdin", "stdout", "stderr")
    ]


class ProcessInfo(ctypes.Structure):
    _fields_ = [("process", wintypes.HANDLE), ("thread", wintypes.HANDLE), ("pid", wintypes.DWORD), ("tid", wintypes.DWORD)]


kernel.CreateProcessW.argtypes = [
    wintypes.LPCWSTR, wintypes.LPWSTR, ctypes.c_void_p, ctypes.c_void_p, wintypes.BOOL, wintypes.DWORD,
    ctypes.c_void_p, wintypes.LPCWSTR, ctypes.POINTER(StartupInfo), ctypes.POINTER(ProcessInfo),
]
kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
kernel.GetExitCodeProcess.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
kernel.GetStdHandle.restype = wintypes.HANDLE
kernel.SetHandleInformation.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD]


def desktop():
    made = user.CreateDesktopW(NAME, None, None, 0, 0x10000000, None)
    if not made:
        raise ctypes.WinError(ctypes.get_last_error())
    return made


class App:
    def __init__(self, args):
        self.desktop = desktop()
        info, self.info = StartupInfo(), ProcessInfo()
        info.cb, info.desktop, info.flags = ctypes.sizeof(info), NAME, 0x100
        for name, number in (("stdin", -10), ("stdout", -11), ("stderr", -12)):
            handle = kernel.GetStdHandle(wintypes.DWORD(number & 0xFFFFFFFF))
            if handle:
                kernel.SetHandleInformation(handle, 1, 1)
            setattr(info, name, handle)
        line = ctypes.create_unicode_buffer(subprocess.list2cmdline(args))
        if not kernel.CreateProcessW(None, line, None, None, True, 0, None, None, ctypes.byref(info), ctypes.byref(self.info)):
            raise ctypes.WinError(ctypes.get_last_error())
        self.pid = self.info.pid

    def wait(self, seconds):
        """The exit code, or None if it still runs."""
        if kernel.WaitForSingleObject(self.info.process, int(seconds * 1000)) != 0:
            return None
        code = wintypes.DWORD()
        kernel.GetExitCodeProcess(self.info.process, ctypes.byref(code))
        return code.value


if __name__ == "__main__":
    code = App(sys.argv[1:]).wait(120)
    sys.exit(1 if code is None else code)

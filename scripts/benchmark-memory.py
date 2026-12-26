"""Measure a single benchmark child using the host's resident memory counter."""

import subprocess
import sys


def windows_peak(command):
    """Sample PeakWorkingSetSize on the child process until it exits."""
    import ctypes as c
    from ctypes import wintypes as w

    class Counters(c.Structure):
        _fields_ = [
            ("size", w.DWORD),
            ("faults", w.DWORD),
            ("peak", c.c_size_t),
            ("working_set", c.c_size_t),
            ("quota_and_pagefile", c.c_size_t * 6),
        ]

    kernel = c.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
    kernel.OpenProcess.restype = w.HANDLE
    kernel.K32GetProcessMemoryInfo.argtypes = [w.HANDLE, c.POINTER(Counters), w.DWORD]
    kernel.K32GetProcessMemoryInfo.restype = w.BOOL
    kernel.CloseHandle.argtypes = [w.HANDLE]
    kernel.CloseHandle.restype = w.BOOL
    info = Counters()
    info.size = c.sizeof(info)
    high = 0
    with subprocess.Popen(command) as child:
        handle = kernel.OpenProcess(0x1000, False, child.pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        if handle:
            try:
                while True:
                    finished = child.poll() is not None
                    if kernel.K32GetProcessMemoryInfo(handle, c.byref(info), info.size):
                        high = max(high, info.peak)
                    if finished:
                        break
                    try:
                        child.wait(timeout=0.01)
                    except subprocess.TimeoutExpired:
                        pass
            finally:
                kernel.CloseHandle(handle)
        if child.wait():
            sys.exit(child.returncode)
    return high


def main():
    command = sys.argv[1:]
    if sys.platform == "win32":
        rss = windows_peak(command)
    else:
        import resource
        subprocess.run(command, check=True)
        rss = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        if sys.platform != "darwin":
            rss *= 1024
    if rss:
        print("peak:", rss, file=sys.stderr)


if __name__ == "__main__":
    main()

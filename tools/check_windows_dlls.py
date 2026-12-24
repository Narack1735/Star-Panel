#!/usr/bin/env python3
"""Stop a Windows package that lacks a DLL its programs need (run by package_windows.sh).

    python3 -I tools/check_windows_dlls.py <package folder>

1.0.0 and before went out without WebView2Loader.dll, so the map never opened. Every DLL a program
here names must be part of Windows 10 (SYSTEM) or lie beside it.
"""
import os, re, subprocess, sys

SYSTEM = set('''advapi32 bcrypt bcryptprimitives combase comctl32 comdlg32 crypt32 d3d11 dwmapi dxgi gdi32 hid imm32
iphlpapi kernel32 mmdevapi msvcrt ncrypt ntdll ole32 oleaut32 opengl32 propsys psapi secur32 setupapi shcore shell32
shlwapi uiautomationcore user32 userenv uxtheme version winmm ws2_32'''.split())
bad = 0
for d, _, files in os.walk(sys.argv[1]):
    here = {f.lower() for f in files}
    for f in files:
        if not f.lower().endswith(('.exe', '.dll')):
            continue
        out = subprocess.run(['x86_64-w64-mingw32-objdump', '-p', os.path.join(d, f)], check=True, capture_output=True, text=True).stdout
        for dll in sorted({m.lower() for m in re.findall(r'DLL Name: (\S+)', out)}):
            if dll[:-4] not in SYSTEM and not dll.startswith(('api-ms-win-', 'ext-ms-win-')) and dll not in here:
                print(f'{f} needs {dll}: not in the package, and not known as part of Windows', file=sys.stderr)
                bad += 1
sys.exit(1 if bad else 0)

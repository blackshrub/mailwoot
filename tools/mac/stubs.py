#!/usr/bin/env python3
"""Writes link stubs for the Mac libraries we use: only their install names, no Apple files. usage: stub.py <folder>"""
import os
import sys
root = sys.argv[1]
FRAMEWORKS = dict.fromkeys('ImageIO CoreFoundation CoreGraphics QuartzCore CoreText IOSurface CoreVideo CoreImage CoreData CloudKit Security '
                           'JavaScriptCore WebKit Quartz UserNotifications UniformTypeIdentifiers Carbon Metal IOKit Network'.split(), 'A')
FRAMEWORKS.update(AppKit='C', Foundation='C')
libs = {'usr/lib/libSystem.tbd': '/usr/lib/libSystem.B.dylib', 'usr/lib/libobjc.tbd': '/usr/lib/libobjc.A.dylib',
        'usr/lib/libiconv.tbd': '/usr/lib/libiconv.2.dylib', 'usr/lib/libc++.tbd': '/usr/lib/libc++.1.dylib',
        'usr/lib/libsqlite3.tbd': '/usr/lib/libsqlite3.dylib'}
for f, v in FRAMEWORKS.items():
    libs[f'System/Library/Frameworks/{f}.framework/{f}.tbd'] = f'/System/Library/Frameworks/{f}.framework/Versions/{v}/{f}'
for path, name in libs.items():
    p = os.path.join(root, path)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, 'w') as out:
        out.write(f"--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '{name}'\ncurrent-version: 1\n...\n")
for alias in ('libc', 'libm'):
    link = os.path.join(root, f'usr/lib/{alias}.tbd')
    if not os.path.lexists(link):
        os.symlink('libSystem.tbd', link)
print(len(libs), 'stubs in', root)

#!/usr/bin/env python3
"""Draws the app icon: letters of many accounts fall into one envelope. usage: icon.py <Email.icns> [preview.png]"""
import subprocess
import sys
import tempfile
from pathlib import Path
from PIL import Image

LEFT, SIDE, RADIUS = 100, 824, 185.4


def shape():
    """Apple's rounded square, whose corners grow slowly out of the sides."""
    def at(corner, x, y):
        x, y = x * RADIUS, y * RADIUS
        return [(LEFT + SIDE - x, LEFT + y), (LEFT + SIDE - y, LEFT + SIDE - x), (LEFT + x, LEFT + SIDE - y), (LEFT + y, LEFT + x)][corner]
    path = ''
    for c in range(4):
        p = lambda *xy: '%.2f %.2f' % at(c, *xy)
        path += f"{'L' if path else 'M'}{p(1.52866, 0)}C{p(1.08849, 0)} {p(.86841, 0)} {p(.66993, .0655)}L{p(.63149, .07491)}"
        path += f"C{p(.37282, .16906)} {p(.16906, .37282)} {p(.07491, .63149)}C{p(0, .86841)} {p(0, 1.08849)} {p(0, 1.52866)}"
    return path + 'Z'


def fold(y, deep, round_by=50):
    """Everything below a V, or below a roof when `deep` is negative. The tip is rounded."""
    slope = deep / 452
    return (f'M60 {y}L{512 - round_by} {y + deep - round_by * slope:.1f}Q512 {y + deep:.1f} {512 + round_by} {y + deep - round_by * slope:.1f}'
            f'L964 {y}V990H60Z')


def icon(letters, pocket, shadow):
    layers = ''.join(f'<path d="{fold(y, 296)}" fill="{color}" filter="url(#deep)"/>' for y, color in letters)
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024"><defs>
<clipPath id="shape"><path d="{shape()}"/></clipPath>
<linearGradient id="back" x2="0" y2="1"><stop stop-color="#a81f0c"/><stop offset=".45" stop-color="#cf3917"/></linearGradient>
<linearGradient id="side" x2="0" y2="1"><stop offset=".4" stop-color="#f7efe4"/><stop offset="1" stop-color="#e6d9c8"/></linearGradient>
<linearGradient id="flap" x2="0" y2="1"><stop stop-color="#fff"/><stop offset="1" stop-color="#f6ede1"/></linearGradient>
<filter id="deep" x="-10%" y="-20%" width="120%" height="140%"><feDropShadow dx="0" dy="-8" stdDeviation="{shadow}" flood-color="#6a1504" flood-opacity=".36"/></filter>
<filter id="soft" x="-10%" y="-20%" width="120%" height="140%"><feDropShadow dx="0" dy="-4" stdDeviation="{shadow}" flood-color="#6b3a1c" flood-opacity=".30"/></filter>
<filter id="ground" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="12" flood-opacity=".28"/></filter></defs>
<g filter="url(#ground)"><g clip-path="url(#shape)"><rect width="1024" height="1024" fill="url(#back)"/>{layers}
<path d="{fold(pocket, 296)}" fill="url(#side)" filter="url(#deep)"/><path d="{fold(1000, -352)}" fill="url(#flap)" filter="url(#soft)"/>
<path d="{shape()}" fill="none" stroke="#fff" stroke-opacity=".22" stroke-width="5"/></g></g></svg>'''


def draw(svg):
    with tempfile.TemporaryDirectory() as folder:
        page, shot = Path(folder, 'icon.html'), Path(folder, 'icon.png')
        page.write_text(f'<body style="margin:0;font:0/0 a">{svg}')
        subprocess.run(['chromium', '--headless', '--no-sandbox', '--disable-gpu', '--hide-scrollbars', '--default-background-color=00000000',
                        '--window-size=1024,1024', f'--screenshot={shot}', f'file://{page}'], check=True, capture_output=True, timeout=30)
        return Image.open(shot).convert('RGBA')


full = draw(icon([(92, '#ec5f25'), (200, '#fb9331'), (308, '#ffc64a')], 416, 13))
# Four thin bands blur into each other below 64 pixels, so the small ones have two wide ones.
small = draw(icon([(150, '#f97f2b'), (290, '#ffc64a')], 430, 4))
sizes = {n: (small if n <= 32 else full).resize((n, n), Image.LANCZOS) for n in (16, 32, 64, 128, 256, 512)}
full.save(sys.argv[1], append_images=[sizes[n] for n in (32, 64, 128, 256, 512)])
if len(sys.argv) > 2:
    sheet = Image.new('RGB', (1240, 760), '#e9e6e2')
    sheet.paste('#26282c', (0, 560, 1240, 760))
    for top, row in ((24, (512, 256, 128, 64, 32, 16)), (596, (128, 64, 32, 16))):
        x = 24
        for n in row:
            sheet.paste(sizes[n], (x, top), sizes[n])
            x += n + 40
    sheet.save(sys.argv[2])

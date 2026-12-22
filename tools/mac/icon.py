#!/usr/bin/env python3
"""Draws the icon of Pulse Mail: an envelope whose fold is a heartbeat, and an M. usage: icon.py <PulseMail.icns> <icon.png> [preview.png]"""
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


def icon(wide):
    """`wide` is the line. It is wider in small sizes, where a thin one would fade."""
    beat = 'M40 420H218L286 330L512 700L738 330L806 420H984'
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024"><defs>
<clipPath id="shape"><path d="{shape()}"/></clipPath>
<linearGradient id="flap" x2="0" y2="1"><stop stop-color="#ff7a5c"/><stop offset="1" stop-color="#ff3d43"/></linearGradient>
<linearGradient id="body" x2="0" y2="1"><stop offset=".3" stop-color="#e8273a"/><stop offset="1" stop-color="#b80d2c"/></linearGradient>
<filter id="fall" x="-10%" y="-10%" width="120%" height="130%"><feDropShadow dx="0" dy="14" stdDeviation="20" flood-color="#7d0716" flood-opacity=".5"/></filter>
<filter id="ground" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="12" flood-opacity=".28"/></filter></defs>
<g filter="url(#ground)"><g clip-path="url(#shape)"><rect width="1024" height="1024" fill="url(#body)"/>
<path d="{beat}V0H40Z" fill="url(#flap)" filter="url(#fall)"/><path d="{beat}" fill="none" stroke="#fff" stroke-width="{wide}" stroke-linejoin="round"/>
<path d="{shape()}" fill="none" stroke="#fff" stroke-opacity=".2" stroke-width="5"/></g></g></svg>'''


def draw(svg):
    with tempfile.TemporaryDirectory() as folder:
        page, shot = Path(folder, 'icon.html'), Path(folder, 'icon.png')
        page.write_text(f'<body style="margin:0;font:0/0 a">{svg}')
        subprocess.run(['chromium', '--headless', '--no-sandbox', '--disable-gpu', '--hide-scrollbars', '--default-background-color=00000000',
                        '--window-size=1024,1024', f'--screenshot={shot}', f'file://{page}'], check=True, capture_output=True, timeout=30)
        return Image.open(shot).convert('RGBA')


full, small = draw(icon(66)), draw(icon(92))
sizes = {n: (small if n <= 32 else full).resize((n, n), Image.LANCZOS) for n in (16, 32, 64, 128, 256, 512)}
full.save(sys.argv[1], append_images=[sizes[n] for n in (32, 64, 128, 256, 512)])
sizes[256].save(sys.argv[2])
if len(sys.argv) > 3:
    sheet = Image.new('RGB', (1240, 760), '#e9e6e2')
    sheet.paste('#26282c', (0, 560, 1240, 760))
    for top, row in ((24, (512, 256, 128, 64, 32, 16)), (596, (128, 64, 32, 16))):
        x = 24
        for n in row:
            sheet.paste(sizes[n], (x, top), sizes[n])
            x += n + 40
    sheet.save(sys.argv[3])

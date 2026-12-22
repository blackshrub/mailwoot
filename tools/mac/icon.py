#!/usr/bin/env python3
"""Draws the icon of Pulse Mail: a white envelope whose fold is a heartbeat, in the manner of the apps that come with the Mac. usage: icon.py <PulseMail.icns> <icon.png> [preview.png]"""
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
    """A white envelope on the blue of the Mac's own apps. `wide` is the line. It is wider in small sizes, where a thin one would fade."""
    left, right, top, low = 172, 852, 288, 750
    paper = f'<rect x="{left}" y="{top}" width="{right - left}" height="{low - top}" rx="64"'
    beat = f'M{left} {top + 104}H{left + 108}L{left + 156} {top + 50}L512 {top + 296}L{right - 156} {top + 50}L{right - 108} {top + 104}H{right}'
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024"><defs>
<clipPath id="shape"><path d="{shape()}"/></clipPath><clipPath id="paper">{paper}/></clipPath>
<linearGradient id="sky" x2="0" y2="1"><stop offset=".08" stop-color="#4cc5ff"/><stop offset=".92" stop-color="#0b6cf4"/></linearGradient>
<linearGradient id="white" x2="0" y2="1"><stop stop-color="#fff"/><stop offset="1" stop-color="#e6f1ff"/></linearGradient>
<linearGradient id="ink" gradientUnits="userSpaceOnUse" x1="0" y1="{top}" x2="0" y2="{low}"><stop stop-color="#36adff"/><stop offset="1" stop-color="#0b6cf4"/></linearGradient>
<linearGradient id="rim" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".75"/><stop offset=".35" stop-color="#fff" stop-opacity=".08"/><stop offset="1" stop-color="#fff" stop-opacity=".28"/></linearGradient>
<filter id="lift" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="16" stdDeviation="20" flood-color="#053a94" flood-opacity=".38"/></filter>
<filter id="ground" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="12" flood-opacity=".28"/></filter></defs>
<g filter="url(#ground)"><g clip-path="url(#shape)"><rect width="1024" height="1024" fill="url(#sky)"/>{paper} fill="url(#white)" filter="url(#lift)"/>
<path d="{beat}" clip-path="url(#paper)" fill="none" stroke="url(#ink)" stroke-width="{wide}" stroke-linejoin="round"/>
<path d="{shape()}" fill="none" stroke="url(#rim)" stroke-width="7"/></g></g></svg>'''


def draw(svg):
    with tempfile.TemporaryDirectory() as folder:
        page, shot = Path(folder, 'icon.html'), Path(folder, 'icon.png')
        page.write_text(f'<body style="margin:0;font:0/0 a">{svg}')
        subprocess.run(['chromium', '--headless', '--no-sandbox', '--disable-gpu', '--hide-scrollbars', '--default-background-color=00000000',
                        '--window-size=1024,1024', f'--screenshot={shot}', f'file://{page}'], check=True, capture_output=True, timeout=30)
        return Image.open(shot).convert('RGBA')


full, small = draw(icon(33)), draw(icon(58))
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

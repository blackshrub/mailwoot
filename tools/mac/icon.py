#!/usr/bin/env python3
"""Draws the icon of the app: the whole icon is an envelope, its folds are sheets that lie over each other. usage: icon.py <Mailwoot.icns> <icon.png> [preview.png], or for the square
logos of the website: icon.py logo site/public"""
import re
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


def icon(dark=False):
    """Three sheets, as Apple asks of an icon: the paper from edge to edge, the lower fold of glass, and the flap over both. No thin lines and no words."""
    flap = 'M40 250Q150 262 214 316L436 520Q512 588 588 520L810 316Q874 262 984 250V40H40Z'
    fold = 'M-20 1004L420 562Q512 478 604 562L1044 1004Z'
    paper, over = (('#30343f', '#12141a'), ('#5cc8ff', '#0a5cf0')) if dark else (('#62cfff', '#0a5cf0'), ('#fff', '#dcebff'))
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024"><defs>
<clipPath id="shape"><path d="{shape()}"/></clipPath>
<linearGradient id="paper" x2="0" y2="1"><stop stop-color="{paper[0]}"/><stop offset="1" stop-color="{paper[1]}"/></linearGradient>
<linearGradient id="flap" x2="0" y2="1"><stop stop-color="{over[0]}"/><stop offset="1" stop-color="{over[1]}"/></linearGradient>
<linearGradient id="fold" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".34"/><stop offset="1" stop-color="#fff" stop-opacity=".16"/></linearGradient>
<linearGradient id="rim" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".7"/><stop offset=".35" stop-color="#fff" stop-opacity=".06"/><stop offset="1" stop-color="#fff" stop-opacity=".25"/></linearGradient>
<filter id="lift" x="-20%" y="-20%" width="140%" height="160%"><feDropShadow dx="0" dy="14" stdDeviation="18" flood-color="#04318a" flood-opacity=".36"/></filter>
<filter id="ground" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="12" flood-opacity=".28"/></filter></defs>
<g filter="url(#ground)"><g clip-path="url(#shape)"><rect width="1024" height="1024" fill="url(#paper)"/><path d="{fold}" fill="url(#fold)" filter="url(#lift)"/>
<path d="{flap}" fill="url(#flap)" filter="url(#lift)"/></g><path d="{shape()}" fill="none" stroke="url(#rim)" stroke-width="6"/></g></svg>'''


def draw(svg):
    with tempfile.TemporaryDirectory() as folder:
        page, shot = Path(folder, 'icon.html'), Path(folder, 'icon.png')
        page.write_text(f'<body style="margin:0;font:0/0 a">{svg}')
        subprocess.run(['chromium', '--headless', '--no-sandbox', '--disable-gpu', '--hide-scrollbars', '--default-background-color=00000000',
                        '--window-size=1024,1024', f'--screenshot={shot}', f'file://{page}'], check=True, capture_output=True, timeout=30)
        return Image.open(shot).convert('RGBA')


def logo():
    """The same envelope from edge to edge of a square, for places that cut it themselves, such as Google's sign-in page. The flap is tinted, so that
    it does not vanish on a white page."""
    flat = icon().replace(f'<path d="{shape()}"/></clipPath>', '<rect x="100" y="100" width="824" height="824"/></clipPath>')
    flat = re.sub(r'<path d="[^"]*" fill="none" stroke="url\(#rim\)" stroke-width="6"/>', '', flat).replace('<g filter="url(#ground)">', '<g>')
    flat = flat.replace('<stop stop-color="#fff"/><stop offset="1" stop-color="#dcebff"/>', '<stop offset=".1" stop-color="#a9ccff"/><stop offset="1" stop-color="#f1f7ff"/>')
    return flat.replace('viewBox="0 0 1024 1024"', 'viewBox="100 100 824 824"')


if sys.argv[1] == 'logo':
    square = draw(logo()).convert('RGB')
    for n in (120, 512):
        square.resize((n, n), Image.LANCZOS).save(f'{sys.argv[2]}/logo-{n}.png', optimize=True)
    sys.exit()

full = draw(icon())
sizes = {n: full.resize((n, n), Image.LANCZOS) for n in (16, 32, 64, 128, 256, 512)}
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

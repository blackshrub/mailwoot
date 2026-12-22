"""Draws the bar charts of docs/benchmarks.md from docs/benchmarks.json, for light and dark pages, and once more for narrow screens.
usage: python3 race/charts.py"""
import json
import math
from html import escape
from pathlib import Path

DOCS = Path(__file__).parent.parent / 'docs'
LOOKS = {
    'light': dict(ground='#ffffff', ink='#1f2328', soft='#59636e', ours='#0a74ea', other='#8c959f'),
    'dark': dict(ground='#0d1117', ink='#f0f6fc', soft='#9198a1', ours='#3ba4ff', other='#59626d'),
}
WIDE, ROW, BAR, NAME, FULL = 430, 26, 12, 128, 212


def panel(chart, ours, look, x, y):
    top = max(chart['rows'].values())
    better = 'more is better' if chart.get('more') else 'less is better'
    out = [f'<text x="{x}" y="{y + 16}" fill="{look["ink"]}" font-size="14" font-weight="600">{escape(chart["title"])}</text>',
           f'<text x="{x}" y="{y + 34}" fill="{look["soft"]}" font-size="12">{(chart["unit"] + ", ") if chart["unit"] else ""}{better}</text>']
    for n, (name, value) in enumerate(chart['rows'].items()):
        at, long = y + 46 + n * ROW, max(2.0, value / top * FULL)
        mine, turn = name == ours, min(4.0, long / 2)
        weight = ' font-weight="600"' if mine else ''
        shape = f'M{x + NAME} {at + 7}h{long - turn:.1f}q{turn:.1f} 0 {turn:.1f} {turn:.1f}v{BAR - 2 * turn:.1f}q0 {turn:.1f} -{turn:.1f} {turn:.1f}h-{long - turn:.1f}z'
        text = f'{value:,.0f}' if value >= 1000 or not chart['unit'] else f'{value:g}'
        out += [f'<text x="{x + NAME - 8}" y="{at + 17}" text-anchor="end" fill="{look["ink"]}" font-size="13"{weight}>{escape(name)}</text>',
                f'<path d="{shape}" fill="{look["ours"] if mine else look["other"]}"><title>{escape(name)}: {text} {chart["unit"]}</title></path>',
                f'<text x="{x + NAME + long + 7:.1f}" y="{at + 17}" fill="{look["ink"]}" font-size="13"{weight}>{text}</text>']
    return out


def draw(charts, ours, look, across):
    rows = [charts[n:n + across] for n in range(0, len(charts), across)]
    out, y = [], 12
    for pair in rows:
        for n, chart in enumerate(pair):
            out += panel(chart, ours, look, (16 if across > 1 else 2) + n * WIDE, y)
        y += 46 + ROW * max(len(c['rows']) for c in pair) + 24
    told = '. '.join(f'{c["title"]}: ' + ', '.join(f'{k} {v:g} {c["unit"]}'.strip() for k, v in c['rows'].items()) for c in charts)
    return '\n'.join([f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {across * WIDE + 16 if across > 1 else WIDE - 26} {y - 8}" role="img" aria-label="{escape(told)}" font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
                      f'<rect width="100%" height="100%" fill="{look["ground"]}"/>', *out, '</svg>', ''])


def slowed(chart, ours, look, wide):
    """The race itself: a millisecond takes a second. It runs three times and then stands still. Without motion it is a plain bar chart."""
    left, lane, row, first, size = (150, 660, 40, 26, 15) if wide else (112, 256, 34, 20, 13)
    hold = 6.0
    rows, whole = chart['rows'], max(chart['rows'].values()) + hold
    each = lane / 10
    low = first + row * len(rows) + 4
    style, out = [], []
    for ms in range(11):
        x = left + ms * each
        out += [f'<path d="M{x:.1f} {first - 10}V{low}" stroke="{look["soft"]}" stroke-opacity=".22"/>',
                f'<text x="{x:.1f}" y="{low + 22}" text-anchor="middle" fill="{look["soft"]}" font-size="{size - 2}">{ms}{" ms" if ms == 10 else ""}</text>'] if wide or ms % 2 == 0 else []
    for n, (name, value) in enumerate(rows.items()):
        y, end, done, mine = first + n * row + 14, left + value * each, value / whole * 100, name == ours
        weight = ' font-weight="600"' if mine else ''
        style += [f'@keyframes run{n}{{0%{{stroke-dashoffset:1}}{done:.2f}%,100%{{stroke-dashoffset:0}}}}@keyframes end{n}{{0%,{done:.2f}%{{opacity:0}}{done + .6:.2f}%,100%{{opacity:1}}}}',
                  f'.run{n}{{animation:run{n} {whole:.2f}s linear 3}}.end{n}{{animation:end{n} {whole:.2f}s linear 3}}']
        out += [f'<text x="{left - 14}" y="{y + 5}" text-anchor="end" fill="{look["ink"]}" font-size="{size}"{weight}>{escape(name)}</text>',
                f'<path class="run{n}" d="M{left} {y}H{end:.1f}" pathLength="1" stroke-dasharray="1" stroke="{look["ours"] if mine else look["other"]}" stroke-width="{size + 1}"/>',
                f'<text class="end{n}" x="{end + 9:.1f}" y="{y + 5}" fill="{look["ink"]}" font-size="{size}"{weight}>{value:g}</text>']
    told = ', '.join(f'{k} {v:g} ms' for k, v in rows.items())
    return '\n'.join([f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {876 if wide else 404} {low + 34}" role="img" aria-label="{escape(chart["title"])}: {escape(told)}" font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
                      f'<style>@media (prefers-reduced-motion:no-preference){{{"".join(style)}}}</style>', f'<rect width="100%" height="100%" fill="{look["ground"]}"/>', *out, '</svg>', ''])


def dots(chart, ours, look, wide):
    """A dot for every key. Each step to the right is ten times as long, and the band is one frame of a screen with 120 pictures a second."""
    left, lane, row, first, size = (150, 590, 58, 64, 15) if wide else (8, 388, 74, 74, 13)
    low, frame = first + row * len(chart['rows']), 1000 / 120
    place = lambda ms: left + (math.log10(max(ms, .01)) + 2) / 5.24 * lane
    out = [f'<rect x="{left}" y="{first - 14}" width="{place(frame) - left:.1f}" height="{low - first + 14}" fill="{look["ours"]}" fill-opacity=".1"/>',
           f'<text x="{place(frame) - 8:.1f}" y="{first - 24}" text-anchor="end" fill="{look["ink"]}" font-size="{size}" font-weight="600">One frame at 120 Hz</text>']
    if wide:
        out.append(f'<text x="{left + lane + 20}" y="{first - 24}" fill="{look["soft"]}" font-size="{size - 2}">in one frame</text>')
    for power in range(-2, 4):
        x = place(10 ** power)
        name = {-2: '≤ 0.01 ms', 3: '1,000 ms'}.get(power, f'{10 ** power:g}')
        out += [f'<path d="M{x:.1f} {first - 14}V{low}" stroke="{look["soft"]}" stroke-opacity=".25"/>',
                f'<text x="{x:.1f}" y="{low + 22}" text-anchor="{"middle" if wide or -2 < power < 3 else "start" if power < 0 else "end"}" fill="{look["soft"]}" font-size="{size - 2}">{name}</text>']
    for n, (name, keys) in enumerate(chart['rows'].items()):
        mine, y = name == ours, first + n * row + (row / 2 - 4 if wide else 46)
        weight, inside = ' font-weight="600"' if mine else '', sum(ms <= frame for ms in keys)
        ink = f'fill="{look["ink"]}" font-size="{size}"{weight}'
        out += [f'<text x="{left - 14}" y="{y + 5}" text-anchor="end" {ink}>{escape(name)}</text>', f'<text x="{left + lane + 20}" y="{y + 5}" {ink}>{inside} of {len(keys)} keys</text>'] if wide else [
            f'<text x="{left}" y="{y - 24}" {ink}>{escape(name)}</text>', f'<text x="{left + lane}" y="{y - 24}" text-anchor="end" {ink}>{inside} of {len(keys)} keys in one frame</text>']
        # Four heights in turn, so that keys with the same time do not hide each other.
        out += [f'<circle cx="{place(ms):.1f}" cy="{y + (-7.5, 2.5, -2.5, 7.5)[k % 4]:.1f}" r="4.5" fill="{look["ours"] if mine else look["other"]}" fill-opacity=".72"/>' for k, ms in enumerate(sorted(keys))]
    told = '. '.join(f'{name}: {sum(ms <= frame for ms in keys)} of {len(keys)} keys within one frame, slowest {max(keys):.0f} ms' for name, keys in chart['rows'].items())
    return '\n'.join([f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {876 if wide else 404} {low + 34}" role="img" aria-label="{escape(told)}" font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
                      f'<rect width="100%" height="100%" fill="{look["ground"]}"/>', *out, '</svg>', ''])


data = json.loads((DOCS / 'benchmarks.json').read_text())
ours = data.pop('ours')
keys = data.pop('keys')
for name, charts in data.items():
    for chart in charts:
        ranked = sorted(chart['rows'].values(), reverse=bool(chart.get('more')))
        assert list(chart['rows'].values()) == ranked, f'{chart["title"]}: the best one stands first'
for mode, look in LOOKS.items():
    for shape, wide in (('', True), ('-narrow', False)):
        (DOCS / 'images' / f'race{shape}-{mode}.svg').write_text(slowed(data['layout'][0], ours, look, wide))
        (DOCS / 'images' / f'keys{shape}-{mode}.svg').write_text(dots(keys, ours, look, wide))
        for name, charts in data.items():
            (DOCS / 'images' / f'race-{name}{shape}-{mode}.svg').write_text(draw(charts, ours, look, 2 if wide else 1))

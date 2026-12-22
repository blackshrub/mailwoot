"""Draws the bar charts of docs/benchmarks.md from docs/benchmarks.json, one picture for light pages and one for dark.
usage: python3 race/charts.py"""
import json
from html import escape
from pathlib import Path

DOCS = Path(__file__).parent.parent / 'docs'
LOOKS = {
    'light': dict(ground='#ffffff', ink='#1f2328', soft='#59636e', ours='#d61f31', other='#8c959f'),
    'dark': dict(ground='#0d1117', ink='#f0f6fc', soft='#9198a1', ours='#ff5a68', other='#59626d'),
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


def draw(charts, ours, look):
    rows = [charts[n:n + 2] for n in range(0, len(charts), 2)]
    out, y = [], 12
    for pair in rows:
        for n, chart in enumerate(pair):
            out += panel(chart, ours, look, 16 + n * WIDE, y)
        y += 46 + ROW * max(len(c['rows']) for c in pair) + 24
    told = '. '.join(f'{c["title"]}: ' + ', '.join(f'{k} {v:g} {c["unit"]}'.strip() for k, v in c['rows'].items()) for c in charts)
    return '\n'.join([f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {2 * WIDE + 16} {y - 8}" role="img" aria-label="{escape(told)}" font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
                      f'<rect width="100%" height="100%" fill="{look["ground"]}"/>', *out, '</svg>', ''])


data = json.loads((DOCS / 'benchmarks.json').read_text())
ours = data.pop('ours')
for name, charts in data.items():
    for chart in charts:
        ranked = sorted(chart['rows'].values(), reverse=bool(chart.get('more')))
        assert list(chart['rows'].values()) == ranked, f'{chart["title"]}: the best one stands first'
    for mode, look in LOOKS.items():
        (DOCS / 'images' / f'race-{name}-{mode}.svg').write_text(draw(charts, ours, look))

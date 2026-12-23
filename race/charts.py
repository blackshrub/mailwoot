"""Draws every chart of the README, docs/benchmarks.md and mailwoot.com from docs/benchmarks.json, wide and for narrow screens.
Those for GitHub come in a light and a dark file. Those for the website take the colours of the page, and one of them stands in the page itself.
usage: python3 race/charts.py"""
import json
import math
import re
from html import escape
from pathlib import Path

DOCS = Path(__file__).parent.parent / 'docs'
LOOKS = {
    'light': dict(ground='#ffffff', ink='#1f2328', soft='#59636e', ours='#0a74ea', other='#8c959f'),
    'dark': dict(ground='#0d1117', ink='#f0f6fc', soft='#9198a1', ours='#3ba4ff', other='#59626d'),
}
# The website: colours that follow the page. A picture that is a file of its own cannot see them, so it carries them along.
PAGE = dict(ground='var(--ground)', ink='var(--ink)', soft='var(--soft)', ours='var(--mine)', other='var(--mark)')
CARRY = ('<style>:root{--ground:#fff;--ink:#0b1b33;--soft:#4c5f79;--mine:#0a5cf0;--mark:#7c8fa8}'
         '@media(prefers-color-scheme:dark){:root{--ground:#0d1420;--ink:#edf3fb;--soft:#a3b5cc;--mine:#6fb4ff;--mark:#5d7191}}</style>')
WIDE, ROW, BAR, NAME, FULL = 430, 26, 12, 128, 212


def panel(chart, ours, look, x, y):
    top = max(chart['rows'].values())
    better = 'more is better' if chart.get('more') else 'less is better'
    out = [f'<text x="{x}" y="{y + 16}" fill="{look["ink"]}" font-size="14" font-weight="600">{escape(chart["title"])}</text>',
           f'<text x="{x}" y="{y + 34}" fill="{look["soft"]}" font-size="12">{(chart["unit"] + ", ") if chart["unit"] else ""}{better}</text>']
    for n, (name, value) in enumerate(chart['rows'].items()):
        at, long = y + 46 + n * ROW, max(2.0, value / top * FULL)
        mine, turn = name in chart.get('mine', [ours]), min(4.0, long / 2)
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


def dots(chart, ours, look, wide, lowest, what):
    """A dot for every key, or for every mail. Each step to the right is ten times as long, and the band is one frame of a screen with 120 pictures a second."""
    left, lane, row, first, size = (150, 590, 58, 64, 15) if wide else (8, 388, 74, 74, 14)
    low, frame_, highest = first + row * len(chart['rows']), 1000 / 120, max(max(ms) for ms in chart['rows'].values())
    whole = math.log10(highest) - lowest + .04
    place = lambda ms: left + (math.log10(max(ms, 10 ** lowest)) - lowest) / whole * lane
    out = [f'<rect x="{left}" y="{first - 14}" width="{place(frame_) - left:.1f}" height="{low - first + 14}" fill="{look["ours"]}" fill-opacity=".1"/>',
           write(place(frame_) - 8, first - 24, 'One frame at 120 Hz', look, size, bold=True, end='end')]
    if wide:
        out.append(write(left + lane + 20, first - 24, 'in one frame', look, size - 2, soft=True))
    for power in range(lowest, int(math.log10(highest)) + 1):
        x, edge = place(10 ** power), power == lowest
        name = ('≤ ' if edge and what == 'keys' else '') + f'{10 ** power:,g}' + (' ms' if edge or power == int(math.log10(highest)) else '')
        out += [f'<path d="M{x:.1f} {first - 14}V{low}" stroke="{look["soft"]}" stroke-opacity=".25"/>',
                write(x, low + 22, name, look, size - 2, soft=True, end='middle' if wide or not edge and x < left + lane - 30 else 'start' if edge else 'end')]
    for n, (name, all_) in enumerate(chart['rows'].items()):
        mine, y, inside = name == ours, first + n * row + (row / 2 - 4 if wide else 46), sum(ms <= frame_ for ms in all_)
        count = f'{inside} of {len(all_)}'
        out += [write(left - 14, y + 5, name, look, size, bold=mine, end='end'), write(left + lane + 20, y + 5, count, look, size, bold=mine)] if wide else [
            write(left, y - 24, name, look, size, bold=mine), write(left + lane, y - 24, f'{count} in one frame', look, size - 1, bold=mine, end='end')]
        # Several heights in turn, so that dots with the same time do not hide each other.
        out += [f'<g fill="{look["ours"] if mine else look["other"]}" fill-opacity=".72">', *(
            f'<circle cx="{place(ms):.1f}" cy="{y + (-7.5, 2.5, -2.5, 7.5)[k % 4]:.1f}" r="4.5"/>' for k, ms in enumerate(sorted(all_))), '</g>']
    told = '. '.join(f'{name}: {sum(ms <= frame_ for ms in all_)} of {len(all_)} {what} within one frame, slowest {max(all_):.3g} ms' for name, all_ in chart['rows'].items())
    return frame(wide, low + 34, told, look, out)


BOLD = ' font-weight="600"'


def frame(wide, low, told, look, out, style=''):
    return '\n'.join([f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {876 if wide else 404} {low}" role="img" aria-label="{escape(told)}" font-family="-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif">',
                      *([style] if style else []), f'<rect width="100%" height="100%" fill="{look["ground"]}"/>', *out, '</svg>', ''])


def write(x, y, text, look, size=13, soft=False, bold=False, end='start'):
    more = (BOLD if bold else '') + (f' text-anchor="{end}"' if end != 'start' else '')
    return f'<text x="{x:.1f}" y="{y:.1f}" fill="{look["soft" if soft else "ink"]}" font-size="{size}"{more}>{escape(text)}</text>'


def middle(all_):
    all_ = sorted(all_)
    return (all_[(len(all_) - 1) // 2] + all_[len(all_) // 2]) / 2


def times(data, name, n):
    """How many times what Mailwoot needs each rival needs. The nearest stands first."""
    rows = {who: middle(ms) for who, ms in data['keys']['rows'].items()} if (name, n) == ('search', 0) else data[name][n]['rows']
    return sorted(((who, value / rows[data['ours']]) for who, value in rows.items() if who != data['ours']), key=lambda one: one[1])


MOST = math.log10(2000)


def lead(data, look, wide):
    """Every rival in every metric that can be divided. Mailwoot is the line at the left, and a rival twice as far to the right is ten times as far behind."""
    left, lane, row, size, y = (236, 420, 34, 14, 34) if wide else (4, 396, 54, 14, 34)
    place = lambda ratio: left + math.log10(ratio) / MOST * lane
    top, out, told = y, [], []
    edge = 2 if wide else left + 9
    for title, metrics in data['lead']:
        out.append(write(edge, y + 14, title, look, size, soft=True))
        y += 28
        for metric, name, n, ahead in metrics:
            rivals, at = times(data, name, n), y + (row / 2 if wide else 30)
            out += [write(edge, at + 5 if wide else y + 13, metric, look, size, bold=True),
                    f'<path d="M{left} {at}H{place(rivals[-1][1]):.1f}" stroke="{look["soft"]}" stroke-opacity=".35" stroke-width="2"/>']
            out += [f'<circle cx="{place(ratio):.1f}" cy="{at}" r="5.5" fill="{look["other"]}" stroke="{look["ground"]}" stroke-width="1.5" data-tip="{escape(who)}: {ratio:,.{0 if ratio >= 100 else 1}f} ×"/>' for who, ratio in reversed(rivals)]
            nearest = rivals[0][0]
            out += [write(left + lane + 24, at + 5, ahead, look, size + 1, bold=True), write(left + lane + 74, at + 5, nearest, look, size - 1, soft=True)] if wide else [
                f'<text x="{left + lane}" y="{y + 13}" text-anchor="end" font-size="{size}" fill="{look["soft"]}">{escape(nearest)} <tspan fill="{look["ink"]}" font-weight="600">{ahead}</tspan></text>']
            told.append(f'{metric}: the nearest rival, {rivals[0][0]}, needs {ahead} as much')
            y += row
        y += 10
    grid = []
    for power in range(4):
        x = place(10 ** power)
        grid += [f'<path d="M{x:.1f} {top - 6}V{y}" stroke="{look["ours"] if power == 0 else look["soft"]}" stroke-opacity="{1 if power == 0 else .22}" stroke-width="{4 if power == 0 else 1}"/>',
                 write(x, y + 20, ("Mailwoot" if wide else "Mailwoot, 1 ×") if power == 0 else f'{10 ** power:,} ×', look, size - 1, soft=power > 0, bold=power == 0, end='middle' if power or wide else 'start')]
    head = [write(left + lane + 24, 18, 'Nearest rival', look, size - 1, soft=True)] if wide else []
    return frame(wide, y + 34, '. '.join(told), look, grid + head + out)


def waffle(chart, ours, look, wide):
    """One square for each of the 125 mails. A filled one looks as it does in WebKit."""
    across, step, gap = (4, 8, 24) if wide else (2, 7, 24)
    out, told = [], []
    for n, (name, count) in enumerate(chart['rows'].items()):
        x, y, mine = 2 + n % across * (25 * step + gap), 8 + n // across * (5 * step + 58), name == ours
        x += 0 if wide else 6
        out += [write(x, y + 14, name, look, 14, bold=mine), write(x + 25 * step - 2, y + 14, f'{count}', look, 14, bold=True, end='end')]
        for filled in (False, True):
            cells = ''.join(f'M{x + k // 5 * step} {y + 24 + k % 5 * step}h{step - 2}v{step - 2}h-{step - 2}z' for k in range(125) if (k < count) == filled)
            if cells:
                fill = f'fill="{look["ours"] if mine else look["other"]}"' if filled else f'fill="{look["soft"]}" fill-opacity=".18"'
                out.append(f'<path d="{cells}" {fill}/>')
        told.append(f'{name}: {count} of 125')
    rows = -(-len(chart['rows']) // across)
    # The place that is left over says what a square is.
    x, y = 2 + (len(chart['rows']) % across) * (25 * step + gap) + (0 if wide else 6), 8 + (rows - 1) * (5 * step + 58)
    out += [f'<path d="M{x} {y + 26}h10v10h-10z" fill="{look["other"]}"/>', write(x + 18, y + 36, 'looks as in WebKit', look, 13, soft=True),
            f'<path d="M{x} {y + 48}h10v10h-10z" fill="{look["soft"]}" fill-opacity=".18"/>', write(x + 18, y + 58, 'looks different', look, 13, soft=True)]
    return frame(wide, rows * (5 * step + 58) + 2, '. '.join(told), look, out)


def trust(rows, look, wide):
    """One square for every 10,000 of what went through a test, and how often it went wrong."""
    across, step = (62, 9) if wide else (42, 9)
    out, told, y = [], [], 8
    for name, count, wrong, what in rows:
        squares = round(count / 10_000)
        lines = -(-squares // across)
        out.append(write(2, y + 14, f'{count:,} {name}', look, 14, bold=True))
        cells = ''.join(f'M{2 + k % across * step} {y + 26 + k // across * step}h{step - 2}v{step - 2}h-{step - 2}z' for k in range(squares))
        out.append(f'<path d="{cells}" fill="{look["ours"]}"/>')
        if wide:
            out += [write(616, y + 36, f'{wrong}', look, 30, bold=True), write(616 + 20 * len(str(wrong)) + 4, y + 34, what, look, 14)]
            y += max(26 + lines * step, 44) + 22
        else:
            y += 26 + lines * step
            out += [write(2, y + 28, f'{wrong}', look, 26, bold=True), write(2 + 17 * len(str(wrong)) + 4, y + 27, what, look, 14)]
            y += 56
        told.append(f'{count:,} {name}: {wrong} {what}')
    out += [f'<path d="M2 {y + 1}h{step - 2}v{step - 2}h-{step - 2}z" fill="{look["ours"]}"/>', write(16, y + 9, 'stands for 10,000', look, 13, soft=True)]
    return frame(wide, y + 18, '. '.join(told), look, out)


def apps(rows, look, wide):
    """The engine that each app shows its mail with, and how long that engine takes for one mail."""
    left, lane, row, size = (250, 520, 34, 14) if wide else (4, 316, 48, 14)
    out, top = [], max(ms for *_, ms in rows)
    for n, (name, engine, ms) in enumerate(rows):
        y, long, mine = 8 + n * row, max(3, ms / top * lane), n == 0
        at = y + 8 if wide else y + 22
        out += [write(2, y + 19, name, look, size, bold=mine), write(112, y + 19, engine, look, size - 1, soft=True)] if wide else [
            f'<text x="{left}" y="{y + 14}" font-size="{size}" fill="{look["ink"]}"{BOLD if mine else ""}>{escape(name)} <tspan fill="{look["soft"]}" font-weight="400">{escape(engine)}</tspan></text>']
        turn = min(4.0, long / 2)
        out += [f'<path d="M{left} {at}h{long - turn:.1f}q{turn:.1f} 0 {turn:.1f} {turn:.1f}v{14 - 2 * turn:.1f}q0 {turn:.1f} -{turn:.1f} {turn:.1f}h-{long - turn:.1f}z" fill="{look["ours"] if mine else look["other"]}"/>',
                write(left + long + 9, at + 12, f'{ms:g} ms', look, size, bold=mine)]
    return frame(wide, 14 + len(rows) * row, '. '.join(f'{name}, {engine}: {ms:g} ms' for name, engine, ms in rows), look, out)


def frames(rows, look, wide):
    """What a press takes, beside the pictures of a screen that shows 120 of them a second."""
    left, lane, row, size = (210, 560, 46, 14) if wide else (4, 396, 64, 14)
    one, shown = 1000 / 120, 4
    place = lambda ms: left + ms / (one * shown) * lane
    low = 34 + len(rows) * row + 6
    out = []
    for n in range(shown):
        out += [f'<rect x="{place(n * one):.1f}" y="28" width="{lane / shown:.1f}" height="{low - 28}" fill="{look["ours"]}" fill-opacity="{.11 if n % 2 == 0 else .04}"/>',
                write(place((n + .5) * one), 18, (['1st picture', '2nd', '3rd', '4th'] if wide else ['1st picture', '2nd', '3rd', '4th'])[n], look, size - 1, soft=True, end='middle'),
                write(place((n + 1) * one), low + 20, f'{(n + 1) * one:.1f} ms' if n + 1 == shown else f'{(n + 1) * one:.1f}', look, size - 2, soft=True, end='middle' if n + 1 < shown else 'end')]
    for n, (name, mid, slow, worst) in enumerate(rows):
        y = 34 + n * row
        at = y + row / 2 if wide else y + 38
        out += [write(2, at + 5, name, look, size, bold=True) if wide else write(left + 6, y + 18, name, look, size, bold=True),
                f'<path d="M{place(mid):.1f} {at}H{place(worst):.1f}" stroke="{look["ink"]}" stroke-opacity=".45" stroke-width="2"/>',
                f'<path d="M{place(worst):.1f} {at - 7}v14" stroke="{look["ink"]}" stroke-opacity=".45" stroke-width="2"/>', f'<circle cx="{place(slow):.1f}" cy="{at}" r="4.5" fill="{look["ink"]}" stroke="{look["ground"]}" stroke-width="1.5"/>',
                f'<path d="M{left} {at - 8}H{place(mid) - 4:.1f}q4 0 4 4v8q0 4 -4 4H{left}z" fill="{look["ours"]}"/>']
        out.append(write(left + lane + 14, at + 5, f'{mid:g} ms', look, size + 1, bold=True) if wide else write(left + lane - 6, y + 18, f'{mid:g} ms', look, size, bold=True, end='end'))
    y = low + 44
    out += [f'<path d="M{left} {y - 10}h16q4 0 4 4v2q0 4 -4 4h-16z" fill="{look["ours"]}"/>', write(left + 28, y, 'the middle', look, size - 1, soft=True),
            f'<circle cx="{left + 124}" cy="{y - 5}" r="4.5" fill="{look["ink"]}"/>', write(left + 136, y, 'slowest 5 %', look, size - 1, soft=True),
            f'<path d="M{left + 232} {y - 12}v14" stroke="{look["ink"]}" stroke-opacity=".45" stroke-width="2"/>', write(left + 242, y, 'the worst', look, size - 1, soft=True)]
    return frame(wide, y + 12, '. '.join(f'{name}: {mid:g} ms in the middle, {slow:g} for the slowest 5 %, {worst:g} at worst' for name, mid, slow, worst in rows), look, out)


def memory(rows, most, look, wide):
    """What the app takes from the start to the end of a day. Each step is one state of its window."""
    left, lane, high, size = (2, 872, 190, 14) if wide else (6, 392, 170, 12)
    each, top, base = lane / len(rows), 100, 30 + high
    level = lambda mb: base - mb / top * high
    path = f'M{left} {level(rows[0][1]):.1f}' + ''.join(f'V{level(mb):.1f}H{left + (n + 1) * each:.1f}' for n, (_, mb) in enumerate(rows))
    out = [f'<path d="M{left} {base}H{left + lane}" stroke="{look["soft"]}" stroke-opacity=".4"/>',
           f'<path d="M{left} {level(most):.1f}H{left + lane}" stroke="{look["soft"]}" stroke-width="1.5" stroke-dasharray="6 4"/>',
           write(left, level(most) - 8, f'The most it took at any moment: {most} MB', look, size - (1 if wide else 0), soft=True),
           f'<path d="{path}V{base}H{left}z" fill="{look["ours"]}" fill-opacity=".14"/>', f'<path d="{path}" fill="none" stroke="{look["ours"]}" stroke-width="3" stroke-linejoin="round"/>']
    for n, (name, mb) in enumerate(rows):
        x, small = left + (n + .5) * each, mb == min(mb for _, mb in rows)
        unit = f'<tspan font-size="{14 if wide else 11}"> MB</tspan>' if n == 0 or small else ''
        out.append(f'<text x="{x:.1f}" y="{level(mb) - 11:.1f}" text-anchor="middle" fill="{look["ink"]}" font-size="{26 if wide else 19}" font-weight="600">{mb}{unit}</text>')
        words = name.split(' ')
        lines = [name] if wide else [' '.join(words[:-1]) if len(words) > 1 else name, words[-1] if len(words) > 1 else '']
        out += [write(x, base + 22 + k * 15, line, look, size, soft=not small, bold=small, end='middle') for k, line in enumerate(lines) if line]
    return frame(wide, base + (34 if wide else 50), '. '.join(f'{name}: {mb} MB' for name, mb in rows) + f'. The most at any moment: {most} MB', look, out)


def versions(charts, look, wide):
    """The same thing timed again after each rebuild."""
    across, wide_, high, gap = (4, 196, 78, 29) if wide else (2, 180, 78, 24)
    out, told = [], []
    for n, (title, unit, values) in enumerate(charts):
        x, y = 6 + n % across * (wide_ + gap), 8 + n // across * (high + 84)
        top, low = max(values), y + 40 + high
        spot = [(x + 6 + k / (len(values) - 1) * (wide_ - 12), low - value / top * (high - 18)) for k, value in enumerate(values)]
        line = 'M' + 'L'.join(f'{a:.1f} {b:.1f}' for a, b in spot)
        out += [write(x, y + 14, title, look, 13, bold=True), f'<path d="M{x} {low}h{wide_}" stroke="{look["soft"]}" stroke-opacity=".4"/>',
                f'<path d="{line}L{spot[-1][0]:.1f} {low}L{spot[0][0]:.1f} {low}z" fill="{look["ours"]}" fill-opacity=".1"/>', f'<path d="{line}" fill="none" stroke="{look["ours"]}" stroke-width="2.5" stroke-linejoin="round" stroke-linecap="round"/>']
        out += [f'<circle cx="{a:.1f}" cy="{b:.1f}" r="{5 if k == len(spot) - 1 else 4}" fill="{look["ours"] if k == len(spot) - 1 else look["ground"]}" stroke="{look["ours"] if k < len(spot) - 1 else look["ground"]}" stroke-width="2"/>' for k, (a, b) in enumerate(spot)]
        out += [write(x, low + 18, f'{values[0]:g}', look, 13, soft=True), write(x + wide_, low + 18, f'{values[-1]:g} {unit}', look, 14, bold=True, end='end')]
        told.append(f'{title}: ' + ', then '.join(f'{value:g}' for value in values) + f' {unit}')
    rows = -(-len(charts) // across)
    return frame(wide, rows * (high + 84) - 8, '. '.join(told), look, out)


def blink(rows, look, wide):
    """What fits in the blink of an eye, 0.1 s. Each block is as wide as the time that it takes."""
    left, lane, row, size = (190, 620, 58, 14) if wide else (4, 396, 78, 14)
    out, low, told = [], 34 + row * len(rows), []
    for n, (name, ms) in enumerate(rows):
        y, many, each = 30 + n * row, int(100 / ms), ms / 100 * lane
        at = y + 8 if wide else y + 28
        out += [f'<text x="{0 if wide else left}" y="{at + 22 if wide else y + 18}" fill="{look["ink"]}" font-size="{size}"><tspan font-size="{28 if wide else 20}" font-weight="600">{many}</tspan> {escape(name)}</text>',
                f'<path d="{"".join(f"M{left + k * each:.2f} {at}h{each - 2:.2f}v28h-{each - 2:.2f}z" for k in range(many))}" fill="{look["ours"]}"/>']
        if wide:
            out.append(write(left + lane + 14, at + 19, f'{ms:g} ms', look, size - 1, soft=True))
        told.append(f'{many} {name}, {ms:g} ms each')
    out = [f'<path d="M{left} 26V12H{left + lane / 2 - 108}M{left + lane / 2 + 108} 12H{left + lane}V26" fill="none" stroke="{look["soft"]}" stroke-width="1.5"/>',
           write(left + lane / 2, 17, 'The blink of an eye, 100 ms', look, size, bold=True, end='middle'), *out]
    return frame(wide, low + 4, 'In the blink of an eye: ' + '. '.join(told), look, out)


def scroll(rows, look, wide):
    """Every picture of a scroll as a square, 360 for each. The missed ones are counted, not placed, so they stand at the end."""
    across, columns, step, gap = (5, 30, 5.4, 15) if wide else (2, 30, 6.2, 24)
    out, block = [], 12 * step + 62
    for n, (name, missed) in enumerate(rows):
        x, y = 1 + n % across * (columns * step + gap), 4 + n // across * block
        for bad in (False, True):
            cells = ''.join(f'M{x + k % columns * step:.1f} {y + 26 + k // columns * step:.1f}h{step - 1.2:.1f}v{step - 1.2:.1f}h-{step - 1.2:.1f}z' for k in range(360) if (k >= 360 - missed) == bad)
            if cells:
                out.append(f'<path d="{cells}" fill="{look["ink" if bad else "ours"]}"/>')
        out += [write(x, y + 14, name, look, 13, bold=True), write(x, y + 44 + 12 * step, f'{missed or "None"} missed', look, 13, soft=True)]
    y = 4 + -(-len(rows) // across) * block + 10
    if not wide:
        y -= block - 34
    x = 1 if wide else 1 + columns * step + gap
    out += [f'<path d="M{x} {y - 9}h9v9h-9z" fill="{look["ours"]}"/>', write(x + 15, y, 'shown in time', look, 13, soft=True),
            f'<path d="M{x + (120 if wide else 0)} {y - 9 + (0 if wide else 22)}h9v9h-9z" fill="{look["ink"]}"/>', write(x + (135 if wide else 15), y + (0 if wide else 22), 'missed', look, 13, soft=True)]
    return frame(wide, y + 8 if wide else y + block - 40, '. '.join(f'{name}: {missed} of 360 pictures missed' for name, missed in rows), look, out)


data = json.loads((DOCS / 'benchmarks.json').read_text())
ours, mac = data['ours'], data['mac']
RACES = ('layout', 'search', 'lists', 'toolbar', 'safety')
for name in RACES:
    for chart in data[name]:
        ranked = sorted(chart['rows'].values(), reverse=bool(chart.get('more')))
        assert list(chart['rows'].values()) == ranked, f'{chart["title"]}: the best one stands first'
first = sum(all(mine < data['mails']['rows'][who][n] for who in data['mails']['rows'] if who != ours) for n, mine in enumerate(data['mails']['rows'][ours]))
print(f'{ours} is the fastest in {first} of {len(data["mails"]["rows"][ours])} mails')
CHARTS = {
    'race': lambda look, wide: slowed(data['layout'][0], ours, look, wide),
    'lead': lambda look, wide: lead(data, look, wide),
    'mails': lambda look, wide: dots(data['mails'], ours, look, wide, -1, 'mails'),
    'trust': lambda look, wide: trust(data['trust'], look, wide),
    'waffle': lambda look, wide: waffle(data['layout'][2], ours, look, wide),
    'apps': lambda look, wide: apps(data['apps'], look, wide),
    'keys': lambda look, wide: dots(data['keys'], ours, look, wide, -2, 'keys'),
    'blink': lambda look, wide: blink(mac['blink'], look, wide),
    'frames': lambda look, wide: frames(mac['frames'], look, wide),
    'memory': lambda look, wide: memory(mac['memory'], mac['most'], look, wide),
    'scroll': lambda look, wide: scroll(mac['scroll'], look, wide),
    'versions': lambda look, wide: versions(data['versions'], look, wide),
    **{f'race-{name}': lambda look, wide, name=name: draw(data[name], 'Ours' if name == 'toolbar' else ours, look, 2 if wide else 1) for name in RACES},
}
SITE = DOCS.parent / 'site' / 'public'
(SITE / 'img' / 'charts').mkdir(exist_ok=True)
for shape, wide in (('', True), ('-narrow', False)):
    for name, chart in CHARTS.items():
        for mode, look in LOOKS.items():
            (DOCS / 'images' / f'{name}{shape}-{mode}.svg').write_text(re.sub(' data-tip="[^"]*"', '', chart(look, wide)))
        if name not in ('race', 'lead', 'race-toolbar'):
            svg = re.sub('<rect width="100%" height="100%"[^>]*>\n', '', chart(PAGE, wide))
            (SITE / 'img' / 'charts' / f'{name}{shape}.svg').write_text(svg.replace('>', '>' + CARRY, 1))
# The one chart that answers to the pointer stands in the page.
page = SITE / 'index.html'
both = ''.join(re.sub('<rect width="100%" height="100%"[^>]*>\n', '', lead(data, PAGE, wide)).replace('<svg ', f'<svg class="{name}" ', 1) for name, wide in (('wide', True), ('slim', False)))
text = page.read_text()
if '<!-- lead -->' in text:
    page.write_text(re.sub('(<!-- lead -->\n).*?(<!-- /lead -->)', lambda m: m[1] + both + m[2], text, flags=re.S))

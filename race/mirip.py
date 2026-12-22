# How far each engine's picture is from WebKit's: share of pixels that differ clearly, after a small blur so that edges of letters do not count.
import sys, os
from concurrent.futures import ProcessPoolExecutor
import numpy as np
from PIL import Image, ImageFilter
def load(p):
    i = Image.open(p).convert('RGBA'); b = Image.new('RGBA', i.size, 'white'); b.alpha_composite(i)
    return np.asarray(b.convert('L').filter(ImageFilter.BoxBlur(3)), dtype=np.int16)
def one(a):
    (e, ref), n = a
    try: x, y = load(f'g-{e}/{n}'), load(f'g-{ref}/{n}')
    except Exception: return n, 100.0, 0
    h = max(x.shape[0], y.shape[0]); w = y.shape[1]; f = lambda i: np.pad(i, ((0, h - i.shape[0]), (0, w - min(w, i.shape[1]))), constant_values=255)[:, :w]
    return n, float((np.abs(f(x) - f(y)) > 24).mean() * 100), x.shape[0] - y.shape[0]
if __name__ == '__main__':
    with ProcessPoolExecutor(12) as pool:
        for e in sys.argv[1:]:  # an engine, or `engine:reference`
            e, ref = (e + ':webkit').split(':')[:2]; names = sorted(os.listdir(f'g-{ref}'))
            r = sorted(pool.map(one, [((e, ref), n) for n in names]), key=lambda t: t[1]); v = [t[1] for t in r]; k = len(v)
            print(f"{e:9} beda dari WebKit: tengah {v[k//2]:.1f}% p90 {v[int(k*.9)]:.1f}%; di bawah 5%: {sum(x<5 for x in v)}/{k}; tinggi sama (±8 px): {sum(abs(t[2])<=8 for t in r)}/{k}; terburuk {', '.join(f'{t[0][:-4]} {t[1]:.0f}' for t in r[-3:])}")

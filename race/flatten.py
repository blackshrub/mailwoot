# The same mails without what is not about layout: fonts by a name that every engine finds, and a box of the same size for each picture.
# `flatten.py original` makes `mail4/` with the same pictures and the fonts that the mail names, for the comparison on a Mac.
# `flatten.py picture` makes `mail3/` instead: real pictures of one colour in the mail itself, each with a size of its own that the mail does not always tell.
import base64, os, re, struct, sys, zlib
own = sys.argv[1:] == ['original']; real = own or sys.argv[1:] == ['picture']
to = 'mail4' if own else 'mail3' if real else 'mail2'
os.makedirs(to, exist_ok=True)
def picture(name):
    k = zlib.crc32(name.encode()); w, h = (40, 120, 300, 600, 900, 1200)[k % 6], (30, 60, 100, 200, 400)[k // 6 % 5]
    part = lambda kind, data: struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    rows = (b'\0' + bytes([k >> 8 & 127 | 64, k >> 16 & 127 | 96, k >> 24 & 127 | 64]) * w) * h
    return 'data:image/png;base64,' + base64.b64encode(b'\x89PNG\r\n\x1a\n' + part(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + part(b'IDAT', zlib.compress(rows, 9)) + part(b'IEND', b'')).decode()
def fam(m):
    v = m[2].lower(); f = 'Liberation Mono' if 'mono' in v or 'courier' in v else 'Liberation Serif' if ('serif' in v and 'sans' not in v) or ('georgia' in v or 'times' in v) and 'sans' not in v else 'Liberation Sans'
    return f"{m[1]}{f}{' !important' if 'important' in v else ''}"
def img(m):
    t = m[0]; g = lambda n: (re.search(r'\b' + n + r'\s*=\s*["\']?([^"\'\s>]+)', t, re.I) or [0, ''])[1]
    st = (re.search(r'\bstyle\s*=\s*"([^"]*)"', t, re.I) or re.search(r"\bstyle\s*=\s*'([^']*)'", t, re.I) or [0, ''])[1]
    has = lambda n: re.search(r'(^|;)\s*' + n + r'\s*:', st, re.I)
    px = lambda v, d: v if v.endswith('%') else (re.sub(r'\D', '', v) or d) + 'px'
    w, h = px(g('width'), '200'), px(g('height'), '60')
    if h.endswith('%'): h = '60px'
    if 'height:auto' in st.replace(' ', ''): st = re.sub(r'height\s*:\s*auto', 'height:' + h, st)
    add = ('' if has('display') else 'display:inline-block;') + ('' if has('width') else f'width:{w};') + ('' if has('height') else f'height:{h};')
    st = re.sub(r'display\s*:\s*inline\s*(;|$)', 'display:inline-block;', st)
    c = g('class'); al = g('align').lower(); al = f'float:{al};' if al in ('left', 'right') else ''
    return f'<span{f" class={c!r}" if c else ""} style="background:#9fb4c8;{add}{al}{st}"></span>'
for n in os.listdir('mail'):
    s = open('mail/' + n, encoding='utf-8', errors='replace').read()
    s = re.sub(r'<script[\s\S]*?</script>|<!--\[if[\s\S]*?<!\[endif\]-->|<link[^>]*>|@import[^;]*;|@font-face\s*\{[^}]*\}', '', s, flags=re.I)
    s = re.sub(r'<!--\[if !mso\]><!-->|<!--<!\[endif\]-->', '', s, flags=re.I)
    if real:
        s = re.sub(r'url\([^)]*\)', lambda m: f'url({picture(m[0])})', s); s = re.sub(r'\bbackground\s*=\s*"([^"]+)"', lambda m: f'background="{picture(m[1])}"', s)
        s = re.sub(r'(<img\b[^>]*?\bsrc\s*=\s*)("[^"]*"|\'[^\']*\')', lambda m: f'{m[1]}"{picture(m[2])}"', s, flags=re.I)
    else:
        s = re.sub(r'url\([^)]*\)', 'none', s); s = re.sub(r'\bbackground\s*=\s*"[^"]*"', '', s)
    if not own:
        s = re.sub(r'(font-family\s*:\s*)((?:&quot;|&#39;|[^;"}])*)', fam, s, flags=re.I)
        s = re.sub(r'\bface\s*=\s*"[^"]*"', 'face="Liberation Sans"', s, flags=re.I)
    if not real: s = re.sub(r'<img\b[^>]*>', img, s, flags=re.I)
    if not own: s = re.sub(r'(<body)', r'<style>html{font-family:Liberation Serif}</style>\1', s, count=1, flags=re.I)
    open(f'{to}/{n}', 'w').write(s)
print(len(os.listdir(to)))

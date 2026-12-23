# Test pages as the app shows them: with its own first rule in front, without the elements that it takes out before a browser gets a mail,
# and with a real picture of one colour wherever a page names one. `pages.py <from> <to>`
import os, re, sys
from png import picture
source, to = sys.argv[1:3]
BASE = '<!doctype html><style>body{margin:0;font:14px -apple-system}</style>'
NEVER = 'link|base|meta|script|iframe|frame|frameset|object|embed|applet|audio|video|source|track|portal|model'
os.makedirs(to, exist_ok=True)
for name in os.listdir(source):
    s = open(f'{source}/{name}', encoding='utf-8', errors='replace').read()
    s = re.sub(r'<script[\s\S]*?</script>', '', s, flags=re.I)
    s = re.sub(rf'</?(?:{NEVER})(?![a-z0-9])(?:"[^"]*"|\'[^\']*\'|[^>"\'])*>', '', s, flags=re.I)
    s = re.sub(r'\ssrcset\s*=\s*("[^"]*"|\'[^\']*\')', '', s, flags=re.I)
    s = re.sub(r'url\((?!["\']?(?:data:|#))[^)]*\)', lambda m: f'url({picture(m[0])})', s)
    s = re.sub(r'(<(?:body|table|td|th|tr)\b[^>]*?\sbackground\s*=\s*)"([^"]+)"', lambda m: f'{m[1]}"{picture(m[2])}"', s, flags=re.I)
    s = re.sub(r'(<img\b[^>]*?\ssrc\s*=\s*)("(?!data:)[^"]*"|\'(?!data:)[^\']*\')', lambda m: f'{m[1]}"{picture(m[2])}"', s, flags=re.I)
    open(f'{to}/{name}', 'w').write(BASE + s)
print(len(os.listdir(to)))

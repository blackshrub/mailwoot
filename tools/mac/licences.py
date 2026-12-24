#!/usr/bin/env python3
"""Writes the licences of everything that is built into the app, for its folder Resources. usage: licences.py <list of crates> <folder of crates> <file>

The list comes from `cargo tree --prefix none -e normal`. Crates with the same words stand together. One without a file of its own is named with
what it declares, and one that declares nothing stops the build.
"""
import collections
import pathlib
import re
import sys

tree, sources, target = sys.argv[1:]
crates = sorted({tuple(line.split()[:2]) for line in open(tree) if ' v' in line and '(/' not in line})
groups, bare = collections.defaultdict(list), []
for name, version in crates:
    folder = next(iter(pathlib.Path(sources).glob(f'*/{name}-{version[1:]}')), None)
    if not folder:
        sys.exit(f'{name} {version} is not in {sources}')
    declared = re.search(r'^license = "(.+)"', (folder / 'Cargo.toml').read_text(), re.M)
    texts = sorted(file for file in folder.iterdir() if re.match(r'(?i)(licen[cs]e|copying|notice|copyright|unlicense)', file.name) and file.is_file())
    if not texts and not declared:
        sys.exit(f'{name} {version} declares no licence')
    label = f"{name} {version[1:]} ({declared[1] if declared else 'see below'})"
    if texts:
        groups['\n\n'.join(file.read_text(errors='replace').strip() for file in texts)].append(label)
    else:
        bare.append(label)
line = '\n\n' + '-' * 100 + '\n\n'
parts = ['Mailwoot is free software under the GNU General Public License, version 3. It is built with these libraries, and each keeps its own licence.']
parts += ['\n'.join(names) + '\n\n' + text for text, names in sorted(groups.items(), key=lambda group: group[1])]
if bare:
    parts.append('These come without a file of their own and declare the licence beside their name:\n\n' + '\n'.join(bare))
pathlib.Path(target).write_text(line.join(parts) + '\n')
print(f'{len(crates)} libraries, {len(bare)} without a file of their own')

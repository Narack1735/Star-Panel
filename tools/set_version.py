#!/usr/bin/env python3
"""Give the next build its version number and "what's new" line.

    python3 -I tools/set_version.py 0.3.0 "What's new, in one line"

Run before every build that will be published (middle number for features, last for fixes).
Writes Cargo.toml, Cargo.lock, the plugin's manifest and latest.json. latest.json goes to the
site branch in the same commit as the packages: running copies read it and announce the version.
"""
import json, os, re, sys

if len(sys.argv) != 3 or not re.fullmatch(r'\d+\.\d+\.\d+', sys.argv[1]) or not 0 < len(sys.argv[2]) <= 300:
    sys.exit(__doc__)
new, notes = sys.argv[1:]
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')

def edit(name, pattern):
    path = os.path.join(here, name)
    s = open(path, encoding='utf-8').read()
    s, n = re.subn(pattern, lambda m: m.group(1) + new + m.group(3), s, flags=re.M)
    if n != 1:
        sys.exit(f'{name}: expected one version, found {n}')
    return path, s

old = re.search(r'^version = "([\d.]+)"', open(os.path.join(here, 'Cargo.toml'), encoding='utf-8').read(), re.M).group(1)
if tuple(map(int, new.split('.'))) < tuple(map(int, old.split('.'))):
    sys.exit(f'{new} is older than {old}')
latest = json.load(open(os.path.join(here, 'latest.json'), encoding='utf-8'))   # keep its data part
out = [edit('Cargo.toml', r'^(version = ")([\d.]+)(")'),
       edit('Cargo.lock', r'(name = "star-panel"\nversion = ")([\d.]+)(")'),
       edit('opendeck/com.scforge.netmon.sdPlugin/manifest.json', r'("Version": ")([\d.]+)(")'),
       (os.path.join(here, 'latest.json'), json.dumps({**latest, 'app': {'version': new, 'notes': notes}}, indent=2, ensure_ascii=False) + '\n')]
for path, s in out:
    with open(path + '.tmp', 'w', encoding='utf-8') as f:
        f.write(s)
    os.replace(path + '.tmp', path)
print(f'{old} -> {new}')

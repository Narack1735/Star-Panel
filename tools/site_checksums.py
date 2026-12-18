#!/usr/bin/env python3
"""Write the packages' SHA-256 checksums into the download page.

    python3 -I tools/site_checksums.py <checkout of main> <folder with the released packages>

Run once the GitHub release exists, with the very files in it (dist/release-<version>/), and
before committing: a checksum that doesn't match the file is worse than none.
"""
import hashlib, os, re, sys

site = sys.argv[1]
packages = sys.argv[2] if len(sys.argv) > 2 else site
page = os.path.join(site, 'docs', 'index.html')
s = open(page, encoding='utf-8').read()
for key, name in (('windows', 'star-panel-windows.zip'), ('linux', 'star-panel-linux-x86_64.tar.gz')):
    h = hashlib.sha256(open(os.path.join(packages, name), 'rb').read()).hexdigest()
    s, n = re.subn(rf'(<code id="sha-{key}">)[0-9a-f]*(</code>)', rf'\g<1>{h}\g<2>', s)
    if n != 1:
        sys.exit(f'{page}: expected one place for the {key} checksum, found {n}')
    print(name, h)
with open(page + '.tmp', 'w', encoding='utf-8') as f:
    f.write(s)
os.replace(page + '.tmp', page)

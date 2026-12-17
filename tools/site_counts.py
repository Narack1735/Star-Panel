#!/usr/bin/env python3
"""Write the current blueprint counts into the README and the web page.

    python3 -I tools/site_counts.py [<checkout of the site branch>]

Run on every build, before committing: the page said 1,712 long after the catalog had grown.
"""
import os, re, sys

here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
rows = [l.rstrip('\n').split('\t') for l in open(os.path.join(here, 'data', 'blueprints.tsv'), encoding='utf-8') if not l.startswith('#')]
total, earned = len(rows), sum(bool(r[7]) for r in rows)

def put(path, pattern, text):
    s = open(path, encoding='utf-8').read()
    s, n = re.subn(pattern, text, s)
    if n != 1:
        sys.exit(f'{path}: expected one place for the count, found {n}')
    open(path, 'w', encoding='utf-8').write(s)

put(os.path.join(here, 'README.md'), r'\([\d,]+ blueprints, [\d,]+ of them from missions\)', f'({total:,} blueprints, {earned:,} of them from missions)')
if len(sys.argv) > 1:
    put(os.path.join(sys.argv[1], 'docs', 'index.html'), r'<small>Blueprints</small><strong>[^<]*</strong><span>[^<]*</span>',
        f'<small>Blueprints</small><strong>{earned:,}</strong><span>From missions, of {total:,} in all</span>')
print(f'{total:,} blueprints, {earned:,} from missions')

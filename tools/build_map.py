#!/usr/bin/env python3
"""Put the map's data (data/map-data.json) into the map page, and the page where the program takes it.

    python3 -I tools/build_map.py        before cargo build: the page is built into the program

data/map-data.json is the one source for what the map and the window show: edit that, then run this.
Star-Panel hands the page the newest data it has (src/resources.rs), so a data update changes the map
without a new page. The page is edited in ../harvestables_report (where the map's tools work on it);
map/harvestable_map.html is the copy that build.rs packs. In the published source that's the only one.
"""
import json, os, re, sys

here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
own = os.path.join(here, 'map', 'harvestable_map.html')
path = os.path.join(here, '..', 'harvestables_report', 'harvestable_map.html')
if not os.path.exists(path):
    path = own
d = json.load(open(os.path.join(here, 'data', 'map-data.json'), encoding='utf-8'))
for k in ('systems', 'resources', 'groups', 'hidden', 'services'):
    if not d.get(k):
        sys.exit(f'map-data.json has no {k}')
text = json.dumps(d, ensure_ascii=False, separators=(',', ':')).replace('</', '<\\/')
page = open(path, encoding='utf-8', newline='').read()
new, n = re.subn(r'(?m)^(    const MAP_DATA = window\.STAR_PANEL_MAP_DATA \|\| )\{.*\};$', lambda m: m[1] + text + ';', page)
if n != 1:
    sys.exit(f'{path}: expected one place for the data, found {n}')
def save(to):
    os.makedirs(os.path.dirname(to), exist_ok=True)
    with open(to + '.tmp', 'w', encoding='utf-8', newline='') as f:
        f.write(new)
    os.replace(to + '.tmp', to)
if new != page:
    save(path)
if path != own and not (os.path.exists(own) and open(own, encoding='utf-8', newline='').read() == new):
    save(own)
print('map page: ' + ('data renewed' if new != page else 'data already current'))

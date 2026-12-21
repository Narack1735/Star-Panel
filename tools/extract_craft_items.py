#!/usr/bin/env python3
"""Export the items crafting blueprints make as 3D packages with StarBreaker, for Blender to render
pictures of them (the Craft view), as tools/extract_wikelo_rewards.py does for Wikelo's rewards.

    python3 -I tools/extract_craft_items.py [options]

        --group NAME     only this blueprint group (data/blueprints.tsv's, e.g. "Ship components"); repeatable
        --only TEXT      only items whose class or name contains TEXT (any case); repeatable
        --one-per-type   only the first item of each type (a quick test)
        --painted        only paint variants (a weapon whose record has geometryTags, "engraved01")
        --all            also items whose blueprint no reward pool gives today (left out by default:
                         only blueprints you can get in game, as the panel's "Receivable only")
        --records DIR    the game's records (default: <SCFORGE Data>/game_data/PTU/records)
        --p4k FILE       Data.p4k (default: SC_DATA_P4K, else the LIVE install)
        --out DIR        where the packages go (default: <SCFORGE Data>/craft_items)
        --redo           export again where a package is already there
        --dry-run        only list what would be exported
        --starbreaker F  StarBreaker's command line (default: from the newest AppImage, as the Wikelo tool)

An item whose model is the game's placeholder box is pictured by a stand-in, the same maker's
largest item of its kind (up to its size) with a real model.

Armour is exported as sets (a series' pieces, worn: see below), one picture for all its items.

Each item is exported once (`entity export --kind decomposed`, and where that fails the item without
its attachments, then a bundled .glb), into <out>/<item class>/. <out>/manifest.json lists them in
the shape tools/render_wikelo_rewards.py reads ("trades": id = the item class in lower case, name,
kind, file, status), so the same renderer makes the pictures:

    python3 -I tools/render_wikelo_rewards.py --rewards "<SCFORGE Data>/craft_items" --out "<SCFORGE Data>/craft_renders"
"""
import argparse, json, os, re, shutil, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
SCDATA = os.path.normpath(os.path.join(HERE, '..', '..'))
INSTALL = os.path.expanduser('~/Games/star-citizen/drive_c/Program Files/Roberts Space Industries/StarCitizen')

ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
ap.add_argument('--group', action='append', default=[])
ap.add_argument('--only', action='append', default=[])
ap.add_argument('--one-per-type', action='store_true')
ap.add_argument('--all', action='store_true')
ap.add_argument('--painted', action='store_true', help='only paint variants (weapons with geometryTags)')
ap.add_argument('--records', default=os.path.join(SCDATA, 'game_data', 'PTU', 'records'))
ap.add_argument('--p4k', default=os.environ.get('SC_DATA_P4K') or os.path.join(INSTALL, 'LIVE', 'Data.p4k'))
ap.add_argument('--out', default=os.path.join(SCDATA, 'craft_items'))
ap.add_argument('--redo', action='store_true')
ap.add_argument('--dry-run', action='store_true')
ap.add_argument('--starbreaker')
a = ap.parse_args()


def from_appimage():
    found = []
    for f in os.listdir(os.path.expanduser('~/Downloads')):
        m = re.fullmatch(r'StarBreaker_(\d+)\.(\d+)\.(\d+)_amd64\.AppImage', f)
        if m:
            found.append((tuple(int(x) for x in m.groups()), os.path.join(os.path.expanduser('~/Downloads'), f)))
    if not found:
        return None
    ver, image = max(found)
    home = os.path.join(SCDATA, '.starbreaker', '.'.join(map(str, ver)))
    cli = os.path.join(home, 'squashfs-root', 'usr', 'bin', 'starbreaker-cli')
    if not os.path.exists(cli):
        os.makedirs(home, exist_ok=True)
        subprocess.run([image, '--appimage-extract', 'usr/bin/starbreaker-cli'], cwd=home, capture_output=True)
    return cli if os.path.exists(cli) else None


sb = a.starbreaker or from_appimage()
if not sb or not os.path.exists(sb):
    sys.exit('No StarBreaker command line: give --starbreaker, or put StarBreaker_<version>_amd64.AppImage in Downloads.')

# ---------------------------------------------------------------- the items, from data/blueprints.tsv
rows = [l.rstrip('\n').split('\t') for l in open(os.path.join(HERE, '..', 'data', 'blueprints.tsv'), encoding='utf-8') if not l.startswith('#')]
items, seen = [], set()
for r in rows:
    group, kind, cls, name, sources = r[2], r[3], r[4], r[5], r[7]
    if not cls or cls.lower() in seen or (a.group and group not in a.group):
        continue
    if not sources and not a.all:
        continue  # no reward pool gives this blueprint: not craftable in game today
    if a.only and not any(w.lower() in (cls + ' ' + name).lower() for w in a.only):
        continue
    seen.add(cls.lower())
    items.append({'id': cls.lower(), 'class': cls, 'name': name or cls, 'group': group, 'type': kind, 'kind': 'item'})
# an item whose model is the game's placeholder (objects/spaceships/templates/...: the BroadSpec-Max)
# is pictured by a stand-in: the same maker's item of its kind with a real model, the largest up to its size
recs = {}
for root, _, fs in os.walk(os.path.join(a.records, 'entities', 'scitem')):
    for f in fs:
        if f.endswith('.xml'):
            recs[f[:-4].lower()] = os.path.join(root, f)

def geometry(cls):
    p = recs.get(cls.lower())
    m = re.search(r'Geometry path="([^"]+)"', open(p, encoding='utf-8', errors='replace').read()) if p else None
    return m.group(1).replace('\\', '/').lower() if m else ''

def size(cls):
    m = re.search(r'_S(\d+)_', cls, re.I)
    return int(m.group(1)) if m else 0

for i in items:
    if '/templates/' in geometry(i['class']):
        maker = '_'.join(i['class'].split('_')[:2]).lower() + '_'
        same = [c for c in recs if c.startswith(maker) and os.path.dirname(recs[c]) == os.path.dirname(recs[i['class'].lower()])
                and c != i['class'].lower() and geometry(c) and '/templates/' not in geometry(c) and size(c) <= size(i['class'])]
        if same:
            name = i['class'].lower().split('_')[3] if i['class'].count('_') >= 3 else ''
            near = lambda c: len(os.path.commonprefix([name, c.split('_')[3] if c.count('_') >= 3 else '']))
            best = max(same, key=lambda c: (size(c), near(c), c))  # the largest, then the nearest name
            i['stand_in'] = os.path.basename(recs[best])[:-4]
# armour: one picture for each set, a series' pieces worn together (front and back, by the renderer),
# shared by all its items. A series is the class with its slot word taken out: cds_armor_heavy_arms_01_01_01
# and cds_armor_heavy_core_01_01_01 are cds_armor_heavy_01_01_01 (the ADP-mk4 Woodland). The picture
# has every piece of the series the files have, blueprint or not, so the suit is whole.
SLOTS = {'arms', 'legs', 'core', 'helmet', 'backpack', 'suit'}

def set_key(cls):
    return '_'.join(t for t in cls.lower().split('_') if t not in SLOTS)

if any(i['group'] == 'Armour' for i in items):
    worn = {}
    for c, p in recs.items():
        if '/characters/' in p.replace('\\', '/').lower():
            worn.setdefault(set_key(c), []).append(os.path.basename(p)[:-4])
    sets = {}
    for i in [i for i in items if i['group'] == 'Armour']:
        k = set_key(i['class'])
        s = sets.setdefault(k, {'id': k, 'class': k, 'group': 'Armour', 'type': i['type'], 'kind': 'armour', 'items': [],
                                'pieces': sorted(worn.get(k) or [i['class']]),
                                'name': re.sub(r'\s+', ' ', re.sub(r'\b(Arms|Legs|Core|Helmet|Backpack)\b', '', i['name'])).strip()})
        s['items'].append(i['class'])
    items = [i for i in items if i['group'] != 'Armour'] + sorted(sets.values(), key=lambda s: s['name'])

# a paint variant: a weapon's geometryTags ("engraved01") picks its paint from the model's SubGeometry;
# StarBreaker applies it with --geometry-tag (and the renderer points the parts at its material)
def paint_tag(cls):
    p = recs.get(cls.lower())
    m = re.search(r'\bgeometryTags="([^"]+)"', open(p, encoding='utf-8', errors='replace').read()) if p else None
    return m.group(1).strip() if m else ''

for i in items:
    if i['kind'] != 'armour' and paint_tag(i['class']):
        i['paint'] = paint_tag(i['class'])
if a.painted:
    items = [i for i in items if i.get('paint')]

if a.one_per_type:
    first = {}
    for i in items:
        first.setdefault(i['type'], i)
    items = list(first.values())

# ---------------------------------------------------------------- export
os.makedirs(a.out, exist_ok=True)
env = dict(os.environ, SC_DATA_P4K=a.p4k)


def made(folder):
    pieces = os.path.join(folder, 'pieces')
    if os.path.isdir(pieces):  # an armour set: each piece's scene.blend
        got = [made(os.path.join(pieces, d)) for d in sorted(os.listdir(pieces))]
        got = [g for g in got if isinstance(g, str)]
        return got or None
    glb = os.path.join(folder, 'reward.glb')
    if os.path.exists(glb):
        return glb
    pk = os.path.join(folder, 'Packages')
    if os.path.isdir(pk):
        for root, _, files in sorted(os.walk(pk)):
            if 'scene.blend' in files:
                return os.path.join(root, 'scene.blend')
    return None


def run(cmd):
    return subprocess.run(cmd, env=env, capture_output=True, text=True)


manifest_path = os.path.join(a.out, 'manifest.json')
old = {e['id']: e for e in json.load(open(manifest_path))['trades']} if os.path.exists(manifest_path) else {}
done = 0
for k, t in enumerate(items, 1):
    folder = os.path.join(a.out, t['class'])
    t['folder'] = t['class']
    label = f'[{k}/{len(items)}] {t["type"]:28} {t["name"]}  ({t["class"]})'
    if a.dry_run:
        print(label)
        continue
    if t['kind'] == 'armour':
        folder = os.path.join(a.out, t['class'] + '_set')
        t['folder'] = t['class'] + '_set'
        label = f'[{k}/{len(items)}] armour set {t["name"]}  ({" + ".join(t["pieces"])})'
        if a.dry_run:
            print(label)
            continue
    have = made(folder)
    rel = lambda f: [os.path.relpath(x, a.out) for x in f] if isinstance(f, list) else os.path.relpath(f, a.out)
    if have and not a.redo:
        print(label, '- already there')
        t.update(file=rel(have), status='ok')
    elif t['kind'] == 'armour':
        # each piece as worn by a man (a piece with no male geometry, untagged)
        shutil.rmtree(folder, ignore_errors=True)
        print(label, flush=True)
        t0 = time.time()
        for c in t['pieces']:
            pf = os.path.join(folder, 'pieces', c)
            os.makedirs(pf, exist_ok=True)
            cmd = [sb, 'entity', 'export', c, pf, '--p4k', a.p4k, '--kind', 'decomposed', '--format', 'blend', '--mip', '2', '--lod', '0']
            r = run([*cmd, '--geometry-tag', 'Male'])
            if r.returncode != 0 or not made(pf):
                shutil.rmtree(pf); os.makedirs(pf)
                r = run(cmd)
            if not made(pf):
                print(f'   {c}: no export', flush=True)
                shutil.rmtree(pf)
        have = made(folder)
        t['seconds'] = round(time.time() - t0)
        if have:
            t.update(file=rel(have), status='ok')
            done += 1
        else:
            t.update(file=None, status='failed', error=' | '.join((r.stderr.strip() or r.stdout.strip()).splitlines()[-3:]))
            print('   FAILED:', t['error'], file=sys.stderr)
    else:
        shutil.rmtree(folder, ignore_errors=True)
        os.makedirs(folder)
        print(label, flush=True)
        t0 = time.time()
        if t.get('stand_in'):
            print(f'   its model is a placeholder: pictured by {t["stand_in"]}', flush=True)
        base = [sb, 'entity', 'export', t.get('stand_in') or t['class'], folder, '--p4k', a.p4k, '--kind', 'decomposed', '--format', 'blend', '--mip', '2', '--lod', '0']
        if t.get('paint'):
            base += ['--geometry-tag', t['paint']]
        r = run(base)
        if t.get('paint') and (r.returncode != 0 or not made(folder)) and 'No root geometry variant tagged' in r.stdout + r.stderr:
            # the record asks for a paint its model has no entry for (R97 "Kismet": pink_red01): the base paint
            print(f'   no paint "{t["paint"]}" in its model: the base paint instead', flush=True)
            shutil.rmtree(folder); os.makedirs(folder)
            base = base[:-2]
            t['paint_missing'] = t.pop('paint')
            r = run(base)
        if r.returncode != 0 or not made(folder):
            print('   package export failed; without its attachments instead', flush=True)
            shutil.rmtree(folder); os.makedirs(folder)
            r = run([*base, '--no-attachments'])
            t['fallback'] = 'no-attachments'
            if r.returncode != 0 or not made(folder):
                print('   and that failed too; a bundled GLB', flush=True)
                shutil.rmtree(folder); os.makedirs(folder)
                r = run([sb, 'entity', 'export', t.get('stand_in') or t['class'], os.path.join(folder, 'reward.glb'), '--p4k', a.p4k, '--mip', '2', '--lod', '0'])
                t['fallback'] = 'glb'
        have = made(folder)
        t['seconds'] = round(time.time() - t0)
        if have:
            t.update(file=rel(have), status='ok')
            done += 1
        else:
            t.update(file=None, status='failed', error=' | '.join((r.stderr.strip() or r.stdout.strip()).splitlines()[-3:]))
            print('   FAILED:', t['error'], file=sys.stderr)
    old[t['id']] = t
    with open(manifest_path, 'w', encoding='utf-8') as fh:
        json.dump({'schema': 1, 'p4k': a.p4k, 'trades': sorted(old.values(), key=lambda e: (e['group'], e['type'], e['name']))}, fh, ensure_ascii=False, indent=1)

if not a.dry_run:
    failed = [e for e in old.values() if e.get('status') == 'failed']
    print(f'{done} exported now, {len(old) - len(failed)} ready, {len(failed)} failed -> {manifest_path}')
else:
    print(f'{len(items)} items')

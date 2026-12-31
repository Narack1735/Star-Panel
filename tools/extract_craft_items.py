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
# numbered as a suit it doesn't belong to, and both are crafted (the Tailwind Raider Camo suit has another
# helmet): a picture of its own (tools/gen_items.py has the same list)
OWN_PICTURE = {'vgl_flightsuit_helmet_01_03_01'}  # Tailwind Big Bite

PLAIN = 'cds_undersuit_02_04_03'  # TCS-4 Dark Gray
UNDERSUITS = [  # the start of a set's id, its undersuit
    ('rsi_explorer_armor_light_', 'rsi_explorer_undersuit_01_01_01'),    # Venture
    ('ruso_armor_light_', 'rsi_explorer_undersuit_01_01_ruso'),          # Venture "Rust Society"
    ('rsi_deckcrew_armor_light_', 'rsi_deckcrew_undersuit_01_01_01'),    # Horizon: Beacon
    ('cds_combat_light_02_02_01', 'cds_undersuit_01_02_02'),             # FBL-8a SecondWind: FBL-8u
    ('vgl_armor_light_01_01_02', 'vgl_undersuit_01_01_02'),              # Argus Red/Silver: ForceFlex
    ('vgl_armor_light_', 'vgl_undersuit_01_01_11'),                      # Argus: ForceFlex Greys
    ('slaver_armor_light_', 'slaver_undersuit_01_01_01'),                # Calico: Stoneskin
    ('slaver_armor_medium_', 'slaver_undersuit_01_01_01'),               # DustUp: Stoneskin
    ('cds_legacy_armor_light_', PLAIN),                                  # CBH-3
    ('cds_legacy_armor_medium_', PLAIN),                                 # G-2
    ('outlaw_legacy_armor_light_', PLAIN),                               # Lynx
    ('kap_combat_light_01_', PLAIN),                                     # Geist
]

# pieces that share a set's number but not its paint: what the set wears there instead (None: nothing)
OTHER_PAINT = {
    ('cds_combat_light_02_02_01', 'cds_combat_light_backpack_02_02_01'): None,        # FBL-8a SecondWind: Forest Camo
    ('cds_combat_medium_01_02_01', 'cds_combat_medium_backpack_01_02_01'): None,      # ORC-mkX SecondWind: Epoque
}

# armour made by the piece, and the rest of the suit it belongs to: what an NPC wears with it
# (Scripts/Loadouts/Character in the p4k, the loadout bundles), or the armour that comes in the same paints
CARNIFEX = ['gys_jacket_01_01_01', 'gys_pants_01_01_01', 'srvl_helmet_01_01_01', 'gys_undersuit_01_01_01']
DUST_DEVIL = ['srvl_armor_heavy_arms_02_01_01', 'srvl_armor_heavy_core_02_01_01', 'srvl_armor_heavy_legs_02_01_01',
              'ksar_armor_heavy_helmet_01_01_01', 'srvl_undersuit_02_01_02']
PIECEMEAL = ['srvl_combat_light_arms_01_01_01', 'srvl_combat_light_core_01_01_01', 'srvl_combat_light_legs_01_01_01',
             'clda_combat_light_helmet_01_01_01', 'ksar_undersuit_01_01_01']
BELLATOR = ['hdtc_jacket_01_01_01', 'hdtc_shirt_02_01_01', 'hdtc_pants_01_01_01', 'hdtc_shoes_01_01_01']
strata = lambda n, helmet: [f'grin_utility_medium_{p}_{n}' for p in ('arms', 'backpack', 'core', 'legs')] + [helmet, PLAIN]
WHOLE_SUIT = {  # a set's id: everything in its picture
    'gys_jacket_01_01_01': CARNIFEX, 'gys_pants_01_01_01': CARNIFEX,                   # + Deadhead Helmet: headhunter_boss_01
    'srvl_armor_heavy_02_01_01': DUST_DEVIL, 'ksar_armor_heavy_01_01_01': DUST_DEVIL,  # + Manticore: dusters_grunt_legendary_01
    'srvl_combat_light_01_01_01': PIECEMEAL, 'clda_combat_light_01_01_01': PIECEMEAL,  # + Badami: DustersMedium_01
    'hdtc_jacket_01_01_01': BELLATOR, 'hdtc_shirt_02_01_01': BELLATOR,                 # Bellator and Spettro: the same paints
    'hdtc_pants_01_01_01': BELLATOR, 'hdtc_shoes_01_01_01': BELLATOR,
    'grin_utility_medium_02_01_01': strata('02_01_01', 'fta_medium_helmet_01_01_05'),  # Strata: thecollector_ad2_molten
    'grin_utility_medium_03_05_16': strata('03_05_16', 'fta_medium_helmet_01_15_16'),  # Levski Edition
    'fta_medium_01_15_16': strata('03_05_16', 'fta_medium_helmet_01_15_16'),
    'fta_medium_01_01_01': strata('02_01_12', 'fta_medium_helmet_01_01_01'),           # Shooting Star + Lodestar: Levski_Miner_12
    'qrt_specialist_medium_01_9tails_01': [                                            # Artimex (Modified): NineTails_Medium_01
        'qrt_specialist_medium_arms_01_9tails_01', 'qrt_specialist_medium_core_01_9tails_01',
        'outlaw_legacy_armor_medium_helmet_01_9tails_01', 'outlaw_legacy_armor_medium_legs_01_9tails_01', 'qrt_mantis_undersuit_01_05_01'],
    # Warden backpacks and Monde armour, Novikov backpacks and Corbel armour: the same paints
    'vgl_combat_heavy_01_12_01': [f'kap_combat_heavy_{p}_02_09_01' for p in ('arms', 'core', 'helmet', 'legs')] + ['vgl_combat_heavy_backpack_01_12_01'],
    **{f'clda_env_heavy_01_02_{n}': [f'omc_utility_heavy_{p}_01_01_{n}' for p in ('arms', 'core', 'helmet', 'legs')] + [f'clda_env_heavy_backpack_01_02_{n}']
       for n in ('01', '04', '16', '17')},
    # the Tailwind helmets' paints have no flight suit of their own: the plain one (Raider Camo has one)
    **{f'vgl_flightsuit_01_{n:02}_01': ['vgl_flightsuit_01_01_01', f'vgl_flightsuit_helmet_01_{n:02}_01'] for n in range(4, 11)},
    'vgl_flightsuit_helmet_01_03_01': ['vgl_flightsuit_01_01_01', 'vgl_flightsuit_helmet_01_03_01'],  # Big Bite
    'vgl_flightsuit_01_03_01': ['vgl_flightsuit_01_03_01', 'vgl_flightsuit_helmet_01_11_01'],
    'vgl_flightsuit_01_11_01': ['vgl_flightsuit_01_03_01', 'vgl_flightsuit_helmet_01_11_01'],
}

def set_key(cls):
    if cls.lower() in OWN_PICTURE:
        return cls.lower()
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
    # one suit in two series (the Chiron Purgatory Camo's helmet and backpack are 01_05_01, the rest
    # 01_04_01): the same maker, kind and name, and no slot crafted in both. Each is pictured as the
    # whole suit, the crafted pieces before a series' other ones.
    slot = lambda c: next((t for t in c.lower().split('_') if t in SLOTS), '')
    family = lambda s: (re.split(r'_\d', s['id'])[0], s['name'])
    for s in sets.values():
        kin = [o for o in sets.values() if o is not s and family(o) == family(s)
               and not {slot(c) for c in o['items']} & {slot(c) for c in s['items']}]
        if kin:
            suit = {}
            both = sorted([s, *kin], key=lambda o: o['id'])
            for c in [c.lower() for o in both for c in o['items']] + [c for o in both for c in sorted(worn.get(o['id'], []))]:
                suit.setdefault(slot(c), c)
            s['suit'] = sorted(os.path.basename(recs[c.lower()])[:-4] for c in suit.values())
    for s in sets.values():
        s['pieces'] = s.pop('suit', s['pieces'])
        s['pieces'] = [q for q in (OTHER_PAINT.get((s['id'], p.lower()), p) for p in s['pieces']) if q]
    # armour that leaves the body showing (no waist, upper arms or feet) is pictured over an undersuit:
    # its own maker's match where the game has one, else a plain dark grey one
    for s in sets.values():
        under = next((u for k, u in UNDERSUITS if s['id'].startswith(k)), None)
        if under:
            s['pieces'] = s['pieces'] + [under]
        s['pieces'] = [os.path.basename(recs[c])[:-4] for c in WHOLE_SUIT.get(s['id'], [])] or s['pieces']
    for s in sets.values():
        gone = {c.lower() for c in s['items']} - {p.lower() for p in s['pieces']}
        if gone:
            sys.exit(f"{s['id']}: its picture lacks {', '.join(sorted(gone))}")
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
    label = f'[{k}/{len(items)}] {t["type"]:28} {t["name"]}  ({" + ".join(t.get("pieces", [t["class"]]))})'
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
            if '_suit_' in c.lower() and len(t['pieces']) > 1:
                cmd.append('--no-attachments')  # (the BUL-H4's has its arms and legs built in: they are pieces here)
            r = run([*cmd, '--geometry-tag', 'Male'])
            if (r.returncode != 0 or not made(pf)) and 'No root geometry variant tagged' not in r.stdout + r.stderr:
                # it has a male body but the export failed: once more (untagged it is a crate on the floor)
                shutil.rmtree(pf); os.makedirs(pf)
                r = run([*cmd, '--geometry-tag', 'Male'])
            if r.returncode != 0 or not made(pf):
                shutil.rmtree(pf); os.makedirs(pf)
                r = run(cmd)
                if '_backpack_' not in c.lower():
                    print(f'   {c}: NOT AS WORN (no male body exported), check its picture', file=sys.stderr, flush=True)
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

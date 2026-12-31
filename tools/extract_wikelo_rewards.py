#!/usr/bin/env python3
"""Export every Wikelo reward as a 3D package with StarBreaker, for Blender to render pictures of
them (the Wikelo page's trade cards).

    python3 -I tools/extract_wikelo_rewards.py [options]

        --records DIR    the game's records, read with StarBreaker (default: <SCFORGE Data>/game_data/PTU/records)
        --ini FILE       global.ini for the names (default: beside the records)
        --p4k FILE       Data.p4k to export from (default: SC_DATA_P4K, else the LIVE install)
        --out DIR        where the packages go (default: <SCFORGE Data>/wikelo_rewards)
        --only TEXT      only trades whose name or title contains TEXT (any case); repeatable
        --kind KIND      only vehicle, armour, weapon or item rewards; repeatable
        --glb            one bundled .glb per reward instead of a Blender package (quicker, plainer)
        --redo           export again even where a package is already there
        --painted        only paint variants (a reward whose record has geometryTags)
        --dry-run        only list what would be exported
        --starbreaker F  the StarBreaker command line to use (default: starbreaker-cli from the newest
                         ~/Downloads/StarBreaker_<version>_amd64.AppImage, unpacked once into
                         <SCFORGE Data>/.starbreaker/<version>/). It must be 0.4.0 or newer.

What a trade gives decides the export (Wikelo is "TheCollector" in the files; see tools/gen_wikelo.py):
  ship / vehicle  the vehicle entity, without its interior (`entity export --kind decomposed --no-interior`)
  armour          each piece of the set (helmet included) on its own, as worn by a man (`entity export --geometry-tag Male`,
                  else untagged), into <folder>/pieces/<class>/: the pieces are modelled in the body's rest
                  pose, so loaded into one scene they make the suit. (Worn on the game's character with
                  `armour export` would be better, but StarBreaker 0.4.0 finds no armour ports on it with the
                  5.0 files; untagged, an armour item exports as the crate it's dropped in.)
  weapon / item   the item entity (`entity export --kind decomposed`)
Where the package export fails: the entity without its attached items (`--no-attachments`, the
bare hull in the reward's paint), and failing that a bundled .glb (`entity export`, no --kind).
A backpack is modelled on its own; the render hangs it on the core's backpack bone.
A trade that also gives a helmet or favours with a ship is pictured by the ship alone.

Each reward is exported once, into <out>/<its first entity class>/ (several trades can give the same
thing: four give a Wikelo Favor), and <out>/manifest.json lists every trade: id (the contract's
GUID, as data/wikelo.json has it), name, kind, the entity classes, the package's scene.blend (or
.glb), and how the export went. Wikelo's two introduction contracts give nothing and are left out. Open a scene.blend with StarBreaker's Blender
add-on enabled (blender_addon/), and the materials rebuild by themselves.

Contracts marked notForRelease or workInProgress are left out, as on the Wikelo page.
"""
import argparse, json, os, re, shutil, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
SCDATA = os.path.normpath(os.path.join(HERE, '..', '..'))
INSTALL = os.path.expanduser('~/Games/star-citizen/drive_c/Program Files/Roberts Space Industries/StarCitizen')
NEED = (0, 4, 0)  # StarBreaker 0.4.0 or newer

ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
ap.add_argument('--records', default=os.path.join(SCDATA, 'game_data', 'PTU', 'records'))
ap.add_argument('--ini')
ap.add_argument('--p4k', default=os.environ.get('SC_DATA_P4K') or os.path.join(INSTALL, 'LIVE', 'Data.p4k'))
ap.add_argument('--out', default=os.path.join(SCDATA, 'wikelo_rewards'))
ap.add_argument('--only', action='append', default=[])
ap.add_argument('--kind', action='append', default=[], choices=['vehicle', 'armour', 'weapon', 'item'])
ap.add_argument('--glb', action='store_true')
ap.add_argument('--redo', action='store_true')
ap.add_argument('--painted', action='store_true')
ap.add_argument('--dry-run', action='store_true')
ap.add_argument('--starbreaker')
a = ap.parse_args()

def version_of(exe):
    out = subprocess.run([exe, '--version'], capture_output=True, text=True).stdout
    m = re.search(r'(\d+)\.(\d+)\.(\d+)', out)
    return tuple(int(x) for x in m.groups()) if m else (0, 0, 0)

def from_appimage():
    """starbreaker-cli from the newest StarBreaker AppImage in Downloads, unpacked once."""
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
        print(f'unpacking the command line from {os.path.basename(image)} ...', flush=True)
        # the AppImage's own runtime unpacks it (it doesn't start the app)
        subprocess.run([image, '--appimage-extract', 'usr/bin/starbreaker-cli'], cwd=home, capture_output=True)
    return cli if os.path.exists(cli) else None

sb = a.starbreaker or from_appimage()
if not sb or not os.path.exists(sb):
    sys.exit('No StarBreaker command line: give --starbreaker, or put StarBreaker_<version>_amd64.AppImage in Downloads.')
have = version_of(sb)
if have < NEED:
    sys.exit(f'{sb} is StarBreaker {".".join(map(str, have))}; this needs {".".join(map(str, NEED))} or newer.')
print(f'StarBreaker {".".join(map(str, have))}: {sb}')
records = a.records
ini = a.ini or os.path.join(os.path.dirname(records.rstrip('/')), 'global.ini')

def read(p):
    return open(p, encoding='utf-8', errors='replace').read()

# ---------------------------------------------------------------- names (as gen_wikelo.py)
loc = {}
if os.path.exists(ini):
    with open(ini, encoding='utf-8-sig', errors='replace') as fh:
        for line in fh:
            k, sep, v = line.rstrip('\r\n').partition('=')
            if sep:
                loc[k.split(',')[0].lower()] = v.strip()

def text(key):
    v = loc.get(key[1:].lower()) if key and key.startswith('@') else None
    return v if v and 'UNINITIALIZED' not in v and 'placeholder' not in v.lower() and not v.startswith('@') else None

REF = re.compile(r'__ref="([0-9a-f-]{36})"')
def ref_index(*folders):
    idx = {}
    for folder in folders:
        for root, _, files in os.walk(os.path.join(records, folder)):
            for fn in files:
                if fn.endswith('.xml'):
                    p = os.path.join(root, fn)
                    with open(p, encoding='utf-8', errors='replace') as fh:
                        m = REF.search(fh.read(4000))
                    if m:
                        idx[m.group(1)] = p
    return idx

ents = ref_index('entities', 'actor/actors')  # the ATLS power suits are actors
templates = ref_index('contracts/contracttemplates')

def item_name(path):
    s = read(path) if path else ''
    for k in re.findall(r'\bvehicleName="(@[^"]+)"', s) + re.findall(r'<Localization\b[^>]*?\bName="(@[^"]+)"', s):
        if text(k):
            return re.sub(r'\s+', ' ', text(k).replace('\\n', ' ')).strip()
    return os.path.basename(path)[:-4] if path else '?'

def kind_of(path):
    p = path.replace('\\', '/').lower()
    if '/spaceships/' in p or '/groundvehicles/' in p or '/actor/actors/' in p:
        return 'vehicle'
    if '/fps_weapons/' in p or '/weapons/fps' in p:
        return 'weapon'
    if '/characters/human/armor/' in p or '/characters/human/clothing/' in p or '/armor/' in p or '/starwear/helmet/' in p:
        return 'armour'
    return 'item'

# ---------------------------------------------------------------- the trades and what they give
trades = []
gen = read(os.path.join(records, 'contracts/contractgenerator/thecollector.xml'))
for m in re.finditer(r'<Contract id=.*?</Contract>', gen, re.S):
    s = m.group(0)
    head = dict(re.findall(r'(\w+)="([^"]*)"', s[:s.find('>')]))
    if head.get('notForRelease') == '1' or head.get('workInProgress') == '1':
        continue
    t = read(templates[head['template']]) if head.get('template') in templates else ''
    title = next((text(k) for src in (s, t) for k in re.findall(r'param="Title" value="([^"]+)"', src) if text(k)), None) or head['debugName']
    got = [g for _, g in re.findall(r'<ItemAwardEntityClass amountToAward="(\d+)" entityClass="([^"]+)"', s)]
    got += [g for g, _ in re.findall(r'<ContractResult_Item entityClass="([^"]+)" amount="(\d+)"', s)]
    items = []
    for g in got:
        p = ents.get(g)
        if p:
            items.append({'guid': g, 'class': os.path.basename(p)[:-4], 'kind': kind_of(p), 'name': item_name(p), 'record': os.path.relpath(p, records)})
    if not items:
        continue
    kinds = [i['kind'] for i in items]
    if 'vehicle' in kinds:
        kind, subject = 'vehicle', [i for i in items if i['kind'] == 'vehicle'][:1]
    elif kinds.count('armour') >= 2 or (kinds.count('armour') == 1 and len(items) == 1):
        kind, subject = 'armour', [i for i in items if i['kind'] == 'armour']
    elif 'weapon' in kinds:
        kind, subject = 'weapon', [i for i in items if i['kind'] == 'weapon'][:1]
    else:
        kind, subject = 'item', items[:1]
    if kind == 'armour':
        # a piece can come with others fitted by default (the BUL-H4 suit's arms and legs sit in its
        # Armor_Arms / Armor_Legs ports): they're part of the reward, so they're exported with it
        have = {i['class'] for i in subject}
        for i in list(subject):
            for g in re.findall(r'<defaultItem itemPort="[^"]*" entityClass="([0-9a-f-]{36})"', read(os.path.join(records, i['record']))):
                p = ents.get(g)
                if p and kind_of(p) == 'armour' and os.path.basename(p)[:-4] not in have:
                    have.add(os.path.basename(p)[:-4])
                    i['brings'] = True  # exported bare: a newer StarBreaker adds the fitted pieces to it, and they'd show twice
                    subject.append({'guid': g, 'class': os.path.basename(p)[:-4], 'kind': 'armour', 'name': item_name(p),
                                    'record': os.path.relpath(p, records), 'fitted': True})
    name = subject[0]['name'] if kind != 'armour' or len(subject) == 1 else re.sub(r'\s+', ' ', re.sub(r'\b(Arms|Legs|Core|Helmet|Backpack)\b', '', subject[0]['name'])).strip() + ' set'
    trades.append({'id': head['id'], 'title': title, 'name': name, 'kind': kind, 'classes': [i['class'] for i in subject], 'gives': items,
                   'bare': [i['class'] for i in subject if i.get('brings')]})

# armour that leaves the body showing is pictured over an undersuit (as tools/extract_craft_items.py)
UNDERSUITS = [('grin_utility_medium_', 'cds_undersuit_02_04_03')]  # Strata: TCS-4 Dark Gray
for t in trades:
    if t['kind'] == 'armour':
        t['classes'] += [u for k, u in UNDERSUITS if t['classes'][0].startswith(k)]

# a paint variant (a weapon's geometryTags, "engraved01"): exported with that tag, so it has its own paint
for t in trades:
    if t['kind'] != 'armour':
        rec = next((i['record'] for i in t['gives'] if i['class'] == t['classes'][0]), None)
        m = re.search(r'\bgeometryTags="([^"]+)"', read(os.path.join(records, rec))) if rec else None
        if m and m.group(1).strip():
            t['paint'] = m.group(1).strip()
if a.painted:
    trades = [t for t in trades if t.get('paint')]
if a.kind:
    trades = [t for t in trades if t['kind'] in a.kind]
if a.only:
    want = [w.lower() for w in a.only]
    trades = [t for t in trades if any(w in (t['name'] + ' ' + t['title']).lower() for w in want)]

# ---------------------------------------------------------------- export
os.makedirs(a.out, exist_ok=True)
env = dict(os.environ, SC_DATA_P4K=a.p4k)

def command(t, folder):
    if t['kind'] == 'armour':
        wear = [x for c in t['classes'] for x in ('--wear', c)]
        if a.glb:
            return [sb, 'armour', 'export', os.path.join(folder, 'reward.glb'), '--kind', 'glb', *wear, '--p4k', a.p4k]
        return [sb, 'armour', 'export', folder, '--kind', 'package', '--texture-mip', '2', *wear, '--p4k', a.p4k]
    cls = t['classes'][0]
    extra = ['--no-interior', '--no-lights'] if t['kind'] == 'vehicle' else []
    if t.get('paint'):  # a paint variant: its geometryTags pick its paint (see tools/extract_craft_items.py)
        extra += ['--geometry-tag', t['paint']]
    if a.glb:
        return [sb, 'entity', 'export', cls, os.path.join(folder, 'reward.glb'), '--p4k', a.p4k, '--mip', '2', '--lod', '0', *extra]
    return [sb, 'entity', 'export', cls, folder, '--p4k', a.p4k, '--kind', 'decomposed', '--format', 'blend', '--mip', '2', '--lod', '0', *extra]

def made(folder):
    """The scene.blend (or .glb) an export left, if any; for armour pieces, the list of them."""
    glb = os.path.join(folder, 'reward.glb')
    if os.path.exists(glb):
        return glb
    pk = os.path.join(folder, 'Packages')
    if os.path.isdir(pk):
        for root, _, files in sorted(os.walk(pk)):
            if 'scene.blend' in files:
                return os.path.join(root, 'scene.blend')
    pieces = os.path.join(folder, 'pieces')
    if os.path.isdir(pieces):
        got = [made(os.path.join(pieces, d)) for d in sorted(os.listdir(pieces))]
        return got if got and all(isinstance(g, str) for g in got) else None
    return None

def piece_command(cls, folder, tag=True, bare=False):
    t = (['--geometry-tag', 'Male'] if tag else []) + (['--no-attachments'] if bare else [])
    if a.glb:
        return [sb, 'entity', 'export', cls, os.path.join(folder, 'reward.glb'), '--p4k', a.p4k, '--mip', '2', '--lod', '0', *t]
    return [sb, 'entity', 'export', cls, folder, '--p4k', a.p4k, '--kind', 'decomposed', '--format', 'blend', '--mip', '2', '--lod', '0', *t]

def rel(f):
    return [os.path.relpath(x, a.out) for x in f] if isinstance(f, list) else os.path.relpath(f, a.out)

manifest_path = os.path.join(a.out, 'manifest.json')
old = {e['id']: e for e in json.load(open(manifest_path))['trades']} if os.path.exists(manifest_path) else {}
done = 0
exported = {}  # folder -> (status, file, error), for trades that give the same thing
for k, t in enumerate(trades, 1):
    folder = os.path.join(a.out, t['classes'][0] + ('_set' if t['kind'] == 'armour' and len(t['classes']) > 1 else ''))
    t['folder'] = os.path.relpath(folder, a.out)
    cmd = command(t, folder)
    label = f'[{k}/{len(trades)}] {t["kind"]:7} {t["name"]}  ({" + ".join(t["classes"])})'
    if a.dry_run:
        print(label)
        continue
    have = made(folder)
    if folder in exported:
        t.update(exported[folder])
        print(label, '- same as above')
    elif have and not a.redo:
        print(label, '- already there')
        t.update(file=rel(have), status='ok', pieces=isinstance(have, list))
    else:
        if os.path.isdir(folder):
            shutil.rmtree(folder)
        os.makedirs(folder)
        print(label, flush=True)
        t0 = time.time()
        if t['kind'] == 'armour':
            # each piece as worn by a man; a piece with no male variant (some backpacks) untagged
            for c in t['classes']:
                pf = os.path.join(folder, 'pieces', c)
                os.makedirs(pf, exist_ok=True)
                r = subprocess.run(piece_command(c, pf, bare=c in t['bare']), env=env, capture_output=True, text=True)
                if r.returncode != 0 or not made(pf):
                    shutil.rmtree(pf)
                    os.makedirs(pf)
                    r = subprocess.run(piece_command(c, pf, tag=False, bare=c in t['bare']), env=env, capture_output=True, text=True)
                if r.returncode != 0:
                    break
            t['pieces'] = True
        else:
            r = subprocess.run(cmd, env=env, capture_output=True, text=True)
            if (r.returncode != 0 or not made(folder)) and not a.glb:
                # the package export can stop on a part it doesn't support (StarBreaker 0.4.0: glow modifiers on
                # the Starlifter A2's fitted relays and armories). Then the hull alone, without its attached
                # items, still in the reward's own paint; failing that, a bundled GLB (plainer materials)
                print('   package export failed; the hull without its attachments instead', flush=True)
                shutil.rmtree(folder)
                os.makedirs(folder)
                r = subprocess.run([*cmd, '--no-attachments'], env=env, capture_output=True, text=True)
                t['fallback'] = 'no-attachments'
                if r.returncode != 0 or not made(folder):
                    print('   and that failed too; a bundled GLB', flush=True)
                    shutil.rmtree(folder)
                    os.makedirs(folder)
                    extra = ['--no-interior', '--no-lights'] if t['kind'] == 'vehicle' else []
                    r = subprocess.run([sb, 'entity', 'export', t['classes'][0], os.path.join(folder, 'reward.glb'),
                                        '--p4k', a.p4k, '--mip', '2', '--lod', '0', *extra], env=env, capture_output=True, text=True)
                    t['fallback'] = 'glb'
        have = made(folder)
        t['seconds'] = round(time.time() - t0)
        if have:
            t.update(file=rel(have), status='ok')
            done += 1
        else:
            err = (r.stderr.strip() or r.stdout.strip()).splitlines()[-3:]
            t.update(file=None, status='failed', error=' | '.join(err))
            print('   FAILED:', t['error'], file=sys.stderr)
    exported[folder] = {k: t[k] for k in ('file', 'status', 'error', 'pieces') if k in t}
    old[t['id']] = t
    # written after each one: an interrupted run keeps what it did
    with open(manifest_path, 'w', encoding='utf-8') as fh:
        json.dump({'schema': 1, 'p4k': a.p4k, 'trades': sorted(old.values(), key=lambda e: (e['kind'], e['name']))}, fh, ensure_ascii=False, indent=1)

if a.dry_run:
    kinds = {}
    for t in trades:
        kinds[t['kind']] = kinds.get(t['kind'], 0) + 1
    print(f'{len(trades)} trades: ' + ', '.join(f'{n} {k}' for k, n in sorted(kinds.items())))
else:
    failed = [e for e in old.values() if e.get('status') == 'failed']
    print(f'{done} exported now, {len(old) - len(failed)} ready, {len(failed)} failed -> {manifest_path}')

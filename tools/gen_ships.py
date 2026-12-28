#!/usr/bin/env python3
"""Build data/ships.json: what the "About this ship" popup shows for each ship, vehicle and power suit,
its key figures and the equipment it's sold with.

    starbreaker p4k extract -o <impl folder> --filter "**/Vehicles/Implementations/Xml/*.xml"
    starbreaker p4k extract -o <impl folder> --filter "**/Vehicles/Implementations/Xml/Modifications/*.xml"
    python3 -I tools/gen_ships.py "<SCFORGE Data>/game_data/LIVE" <impl folder>

Where it comes from:
  records/entities/spaceships, groundvehicles   crew, size, description, the default loadout
  records/actor/actors/argo_atls*.xml           the power suits
  records/entities/scitem/**                    each part: size, name, and class and grade from its description
  records/ammoparams/**                         damage per shot (gun damage = damage x pellets x shots per second)
  records/inventorycontainers/**                cargo grids (1 SCU = a 1.25 m cube)
  Implementations/Xml/<ship>.xml                hull health (the part with the most; a variant's changes applied)

Output: {"schema":1,"game":...,"ships":{class:{...}}}
Run after each patch, after gen_names.py.
"""
import glob, json, os, re, sys
import xml.etree.ElementTree as ET
from collections import Counter, OrderedDict

base, impl = sys.argv[1], sys.argv[2]
here = os.path.dirname(os.path.abspath(__file__))
out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(here, '..', 'data', 'ships.json')
sys.path.insert(0, os.path.join(here, '..', '..', '.claude', 'skills', 'harvestables-changes', 'scripts'))
import cryxml
R = lambda *p: os.path.join(base, 'records', *p)
read = lambda f: open(f, encoding='utf-8', errors='replace').read()
stem = lambda f: os.path.splitext(os.path.basename(f))[0].lower()

loc = {}
with open(os.path.join(base, 'global.ini'), encoding='utf-8-sig', errors='replace') as fh:
    for line in fh:
        k, sep, v = line.rstrip('\r\n').partition('=')
        if sep:
            loc[k.split(',')[0].lower()] = v.strip()

def text(key):
    v = loc.get((key or '').lstrip('@').lower(), '')
    return '' if not v or v.startswith('<=') or 'PLACEHOLDER' in v.upper() or v.startswith('@') else v.replace('\\n', '\n').strip()

NAMES = {}
for line in open(os.path.join(here, '..', 'data', 'names.tsv'), encoding='utf-8'):
    p = line.rstrip('\n').split('\t')
    if len(p) > 3 and p[0] in ('class', 'role'):
        NAMES[p[0], p[1]] = (p[2].replace('\\n', ' ').strip(), p[3])

# ---------------------------------------------------------------- parts, ammunition, cargo grids
raw, by_ref, parsed = {}, {}, {}
for f in glob.glob(R('entities', 'scitem', '**', '*.xml'), recursive=True):
    t = read(f)
    raw[stem(f)] = t
    m = re.search(r'__ref="([0-9a-f-]{36})"', t[:6000])
    if m:
        by_ref[m[1]] = stem(f)
ammo = {}
for f in glob.glob(R('ammoparams', '**', '*.xml'), recursive=True):
    t = read(f)
    m = re.search(r'__ref="([0-9a-f-]{36})"', t[:6000])
    d = re.search(r'<damage>.*?<DamageInfo ([^>]*)>', t, re.S)
    if m and d:
        ammo[m[1]] = sum(float(x) for x in re.findall(r'Damage(?:Physical|Energy|Distortion|Thermal|Biochemical|Stun)="([^"]+)"', d[1]))
grids = {}
for f in glob.glob(R('inventorycontainers', '**', '*.xml'), recursive=True):
    t = read(f)
    m, d = re.search(r'__ref="([0-9a-f-]{36})"', t[:6000]), re.search(r'<interiorDimensions x="([^"]+)" y="([^"]+)" z="([^"]+)"', t)
    if m and d:
        n = 1
        for v in d.groups():
            n *= int(float(v) / 1.25 + 1e-6)
        grids[m[1]] = n

def tree(n):
    if n not in parsed:
        try:
            parsed[n] = ET.fromstring(raw[n])
        except (KeyError, ET.ParseError):
            parsed[n] = None
    return parsed[n]

def info(n):
    t = raw.get(n, '')
    a = re.search(r'<AttachDef\b[^>]*>', t)
    g = lambda k: (re.search(r'\b' + k + '="([^"]*)"', a[0]) or ['', ''])[1] if a else ''
    first = lambda K: next((x for x in map(text, re.findall(r'\b' + K + r'="(@[^"]+)"', t)) if x), '')
    d = first('Description')
    q = lambda p: (re.search(r'^' + p + r':[ \t]*([A-Za-z0-9]+)', d, re.M) or ['', ''])[1]
    return {'cls': n, 'type': g('Type'), 'sub': g('SubType'), 'size': int(g('Size') or 0), 'name': first('Name'), 'class': q('Class'), 'grade': q('Grade')}

def gun_dps(n):
    """Damage per second while firing, None where a single number wouldn't be fair (charged, beam)."""
    r = tree(n)
    if r is None:
        return None
    a = r.find('.//SAmmoContainerComponentParams')
    dmg = ammo.get(a.get('ammoParamsRecord') if a is not None else '', 0)
    fa = r.find('.//fireActions')
    if not dmg or fa is None or not len(fa):
        return None
    act = fa[0]
    shot = lambda e: sum(int(float(l.get('pelletCount') or 1)) * float(l.get('damageMultiplier') or 1) for l in e.iter('SProjectileLauncher')) * dmg
    if act.tag == 'SWeaponActionSequenceParams':
        total = secs = 0
        for e in act.iter('SWeaponSequenceEntryParams'):
            wait, n = float(e.get('delay') or 0), max(1, int(float(e.get('repetitions') or 1)))
            if wait <= 0 or e.get('unit') not in ('RPM', 'Seconds'):
                return None
            total += shot(e) * n
            secs += (60 / wait if e.get('unit') == 'RPM' else wait) * n
        return total / secs if secs and total else None
    if act.tag in ('SWeaponActionFireSingleParams', 'SWeaponActionFireRapidParams'):
        return shot(act) * float(act.get('fireRate') or 0) / 60 or None
    return None

# ---------------------------------------------------------------- the loadout, as a tree
def entries(node):
    """The direct entries of the first loadout under `node`: [(port, part, children)]."""
    if node.tag != 'SItemPortLoadoutEntryParams':   # not a vehicle's (empty) defaultLoadoutKit, which comes first
        node = next(node.iter('SEntityComponentDefaultLoadoutParams'), node)
    es = node.find('.//SItemPortLoadoutEntryParams')
    if es is None:
        return []
    holder = next(p for p in node.iter() if es in list(p))
    res = []
    for e in holder.findall('SItemPortLoadoutEntryParams'):
        n = (e.get('entityClassName') or '').lower() or by_ref.get(e.get('entityClassReference') or '', '')
        kids = entries(e)
        if not kids and n:      # nothing said about its own ports: the part's own default
            r = tree(n)
            kids = entries(r) if r is not None and r is not node else []
        res.append((e.get('itemPortName') or '', n, kids))
    return res

GUN = {'WeaponGun'}
TOOL = {'WeaponMining': 'mining laser', 'SalvageHead': 'salvage head', 'TractorBeam': 'tractor beam', 'TowingBeam': 'towing beam', 'EMP': 'EMP', 'QuantumInterdictionGenerator': 'quantum interdiction'}
COMP = OrderedDict([('Shield', 'shield generator'), ('PowerPlant', 'power plant'), ('Cooler', 'cooler'), ('QuantumDrive', 'quantum drive'), ('JumpDrive', 'jump module'), ('Radar', 'radar'), ('LifeSupportGenerator', 'life support')])
other = Counter()

def plain(name):
    return re.sub(r'\s+', ' ', name).strip()

def flat(kids):
    for port, n, sub in kids:
        i = info_of(n)
        yield port, i, sub
        yield from flat(sub)

cache = {}
def info_of(n):
    if n not in cache:
        cache[n] = info(n)
    return cache[n]

def listed(names):
    return ', '.join(f'{c} {n}' for n, c in Counter(names).items())

def loadout(top):
    weapons, comps, s = Counter(), Counter(), {'shield': [], 'h2': 0.0, 'qt': 0.0, 'cargo': [], 'dps': 0.0, 'guns': 0, 'unsure': 0}
    def guns_in(kids):
        return [i for _, i, _ in flat(kids) if i['type'] in GUN and i['sub'] != 'TractorBeam']
    def tally(g):
        d = gun_dps(g['cls'])
        s['guns'] += 1
        if d:
            s['dps'] += d
        else:
            s['unsure'] += 1
    def walk(kids):
        for port, n, sub in kids:
            i = info_of(n)
            ty = i['type']
            if not ty:
                walk(sub)
                continue
            if ty in COMP:
                comps[(list(COMP).index(ty), plain(i['name']) or COMP[ty].capitalize(), COMP[ty], i['class'], i['size'], i['grade'])] += 1
                if ty == 'Shield':
                    m = re.search(r'MaxShieldHealth="([^"]+)"', raw[n])
                    s['shield'].append(float(m[1]) if m else 0)
                walk(sub)
            elif ty in ('FuelTank', 'QuantumFuelTank'):
                m = re.search(r'standardCargoUnits="([^"]+)"', raw[n])
                s['h2' if ty == 'FuelTank' else 'qt'] += float(m[1]) if m else 0
            elif ty in ('CargoGrid', 'Cargo'):
                m = re.search(r'[cC]ontainerParams="([0-9a-f-]{36})"', raw[n])
                if m and grids.get(m[1]):
                    s['cargo'].append(grids[m[1]])
            elif ty in ('Turret', 'TurretBase'):
                gs = guns_in(sub)
                tools = [x for _, x, _ in flat(sub) if x['type'] in TOOL or x['sub'] == 'TractorBeam']
                racks = [(x, k) for _, x, k in flat(sub) if x['type'] in ('MissileLauncher', 'BombLauncher')]
                for g in gs:
                    tally(g)
                kind = 'Point defence turret' if 'PDC' in i['sub'] else 'Manned turret' if ty == 'TurretBase' or 'Manned' in i['sub'] else 'Remote turret'
                if i['sub'] == 'GunTurret' and len(gs) == 1 and not tools:   # a gimbal mount
                    weapons[(0, plain(gs[0]['name']) or 'Gun', 'on a gimbal', gs[0]['size'])] += 1
                elif gs or tools:
                    names = [plain(x['name']) or 'gun' for x in gs + tools]
                    weapons[(1, kind, listed(names), max(x['size'] for x in gs + tools))] += 1
                elif 'PDC' in i['sub']:
                    weapons[(1, kind, plain(i['name']), i['size'])] += 1
                for x, k in racks:
                    rack(x, k)
            elif ty in GUN and i['sub'] != 'TractorBeam':
                tally(i)
                weapons[(0, plain(i['name']) or 'Gun', '', i['size'])] += 1
            elif ty in ('MissileLauncher', 'BombLauncher'):
                rack(i, sub)
            elif ty in TOOL or i['sub'] == 'TractorBeam':
                weapons[(3, plain(i['name']) or 'Tool', TOOL.get(ty, 'tractor beam'), i['size'])] += 1
                walk(sub)
            elif ty == 'WeaponDefensive':
                d = (i['cls'] + ' ' + i['name']).lower()
                weapons[(4, 'Noise launcher' if 'noise' in d or 'chaff' in d else 'Decoy launcher', '', i['size'])] += 1
            else:
                other[ty] += 1
                walk(sub)
    def rack(i, sub):
        load = [x for _, x, _ in flat(sub) if x['type'] in ('Missile', 'Bomb', 'Torpedo')]
        weapons[(2, plain(i['name']) or 'Missile rack', listed([re.sub(r' (Missile|Torpedo|Bomb)$', '', plain(x['name'])) + (f" S{x['size']}") for x in load]), i['size'])] += 1
    walk(top)
    return weapons, comps, s

# ---------------------------------------------------------------- hull
impls = {stem(f): f for f in glob.glob(os.path.join(impl, '**', '*.xml'), recursive=True)}
def xml(f):
    b = open(f, 'rb').read()
    if b[:7] == b'CryXmlB':
        r = cryxml.decode(b)
        return r.getroot() if hasattr(r, 'getroot') else r
    return ET.fromstring(b)
xmls = {}
def hull(definition, modification):
    f = impls.get(stem(definition.replace('\\', '/')))
    if not f:
        return None
    r = xmls.setdefault(f, xml(f))
    ids = {}
    mod = next((m for m in r.iter('Modification') if (m.get('name') or '').lower() == modification.lower()), None) if modification else None
    if mod is not None:
        patch = mod.get('patchFile')
        if patch and stem(patch.replace('\\', '/')) in impls:
            p = xmls.setdefault(patch, xml(impls[stem(patch.replace('\\', '/'))]))
            parts = [float(x.get('damageMax') or 0) for x in p.iter('Part')]
            if parts and max(parts) > 0:
                return round(max(parts))
        ids = {e.get('idRef'): e.get('value') for e in mod.iter('Elem') if e.get('name') == 'damageMax'}
    parts = [float(ids.get(x.get('id')) or x.get('damageMax') or 0) for x in r.iter('Part')]
    return round(max(parts)) if parts and max(parts) > 0 else None

# ---------------------------------------------------------------- every ship
SKIP = re.compile(r'(^|_)(ai|ea|pu|template|derelict|unmanned|wreck|hijacked|tutorial|test|swarm|nointerior|indestructible|nocrimesagainst|display|boarded|drug|temp|dead|module)(_|$)|^(eaobj|orbital|probe|spaceship)')
SHIP_FILE = lambda c: os.path.exists(R('entities', 'spaceships', c + '.xml'))
def record(f, suit=False):
    t = read(f)
    r = ET.fromstring(t)
    c = stem(f)
    v = r.find('.//VehicleComponentParams')
    g = lambda k: v.get(k) or '' if v is not None else ''
    if suit:
        k = re.findall(r'"@(vehicle_Name[^"]*(?<!_short))"', t)
        own = [x for x in k if not x.lower().endswith('_short')]
        name = text(own[0]) if own else ''
        extra = re.findall(r'"@(TheCollector_Mod[^"]*_Name)"', t)
        name = text(extra[0]) if extra and text(extra[0]) else name
        desc = next((x for x in map(text, re.findall(r'"@((?:TheCollector_Mod[^"]*_Desc|vehicle_Desc)[^"]*)"', t)) if x), '')
        maker, career, role = 'Argo Astronautics', '', 'Power suit'
    else:
        name = text(g('vehicleName')) or NAMES.get(('class', c), ('', ''))[0]
        desc = text(g('vehicleDescription'))
        maker = NAMES.get(('class', c), ('', ''))[1] or next((v[1] for k, v in NAMES.items() if k[0] == 'class' and v[1] and k[1].startswith(c.split('_')[0] + '_') and SHIP_FILE(k[1])), '')
        career, role = text(g('vehicleCareer')), text(g('vehicleRole'))
    if not name:
        return None
    # the description starts with "Manufacturer: ..\nFocus: ..\n\n"
    desc = re.sub(r'\n+', '\n', '\n'.join(l for l in desc.split('\n') if not re.match(r'^[A-Z][A-Za-z ]{2,20}:\s*\S', l))).strip()
    w, comps, s = loadout(entries(r))
    o = {'name': re.sub(r'\s+', ' ', name), 'maker': maker, 'career': career, 'role': role, 'text': desc}
    crew = int(float(g('crewSize') or 0))
    if crew:
        o['crew'] = crew
    b = r.find('.//maxBoundingBoxSize')
    if b is not None and not suit:
        d = [round(float(b.get(k) or 0)) for k in 'yxz']
        if min(d) > 0:
            o['size'] = d
    fl = next((raw[n] for p, n, _ in entries(r) if info_of(n)['type'] == 'FlightController'), '')
    for k, a in (('scm', 'scmSpeed'), ('boost', 'boostSpeedForward'), ('nav', 'maxSpeed')):
        m = re.search(r'<IFCSParams\b[^>]*?\b' + a + '="([^"]+)"', fl) or re.search(r'\b' + a + '="([^"]+)"', fl)
        if m and float(m[1]) > 0:
            o[k] = round(float(m[1]))
    if s['shield'] and sum(s['shield']):
        o['shields'] = [round(x) for x in s['shield']]
    h = hull(g('vehicleDefinition'), g('modification')) if v is not None else None
    if h:
        o['hull'] = h
    if s['cargo']:
        o['cargo'] = sorted(s['cargo'], reverse=True)
    if s['dps']:
        o['dps'] = round(s['dps'])
        o['guns'] = s['guns']
        if s['unsure']:
            o['uncounted'] = s['unsure']
    if s['h2']:
        o['h2'] = round(s['h2'], 2)
    qd = next((i['cls'] for _, i, _ in flat(entries(r)) if i['type'] == 'QuantumDrive'), None)
    if qd and s['qt']:
        m, u = re.search(r'\bdriveSpeed="([^"]+)"', raw[qd]), re.search(r'resource="QuantumFuel">\s*<resourceAmountPerSecond>\s*<SMicroResourceUnit microResourceUnits="([^"]+)"', raw[qd])  # (see gen_qt.py)
        if m and u and float(u[1]) > 0:
            o['qt'] = {'gm': round(s['qt'] / float(u[1]) * 1000, 1), 'kms': round(float(m[1]) / 1000), 'scu': round(s['qt'], 2)}
    o['weapons'] = [[n, *k[1:]] for k, n in sorted(w.items(), key=lambda x: (x[0][0], -x[0][3], x[0][1]))]
    o['parts'] = [[n, *k[1:]] for k, n in sorted(comps.items())]
    return o

ships = {}
for kind, files in (('ship', glob.glob(R('entities', 'spaceships', '*.xml'))), ('ground', glob.glob(R('entities', 'groundvehicles', '*.xml'))), ('suit', glob.glob(R('actor', 'actors', 'argo_atls*.xml')))):
    for f in sorted(files):
        c = stem(f)
        if SKIP.search(c):
            continue
        o = record(f, kind == 'suit')
        if not o:
            continue
        o['kind'] = kind
        ships[c] = o
b = json.load(open(os.path.join(base, 'build.json')))
with open(out, 'w', encoding='utf-8') as fh:
    json.dump({'schema': 1, 'game': '.'.join(b['version'].split('.')[:3]), 'ships': ships}, fh, separators=(',', ':'), ensure_ascii=False, sort_keys=True)
print(len(ships), 'ships and vehicles,', os.path.getsize(out) // 1024, 'KB; parts not shown:', dict(other.most_common(40)))

#!/usr/bin/env python3
"""Build data/blueprints.tsv: every crafting blueprint in the game, its type, the item it
makes (in-game name, manufacturer) and the reward pools that can grant it.

Run after each patch (read the new build first: refresh_records.py of the harvestables-changes skill), then rebuild sc-netmon:
    python3 -I tools/gen_blueprints.py "<SCFORGE Data>/game_data/PTU/records" "<SCFORGE Data>/game_data/PTU/global.ini"

Output rows (tab-separated):
  id        the blueprint record's reference (uuid)
  record    its record name, e.g. BP_CRAFT_Mining_Laser_SHIN_Hofstede_S2
  group     display group (Ship components, Ship weapons, Mining and salvage, Armour, FPS weapons,
            Ammo, Mission items, Other)
  type      finer type from the record's folder, e.g. mininglaser, armour/combat/heavy
  item      the item's entity class
  name      the item's in-game name (what "Received Blueprint: <name>" shows)
  maker     manufacturer
  sources   reward pools that grant it, "folder/pool" joined by "|" (empty: not rewarded by any pool)
  time      craft time in seconds
  recipe    what it takes, slot by slot: "Frame=Iron 0.64 SCU;Emitter=Sadaryx x13" (a slot that
            accepts alternatives lists them with " or ")
"""
import os, re, sys
import xml.etree.ElementTree as ET

records, ini = sys.argv[1], sys.argv[2]
out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'data', 'blueprints.tsv')

loc = {}
with open(ini, encoding='utf-8-sig', errors='replace') as fh:
    for line in fh:
        k, sep, v = line.rstrip('\r\n').partition('=')
        if sep:
            loc[k.split(',')[0].lower()] = v.strip()

def text(key):
    if not key or not key.startswith('@'):
        return None
    v = loc.get(key[1:].lower())
    return v if v and not v.startswith('@') and v.lower() not in ('<= placeholder =>', 'placeholder') else None

HEAD = re.compile(r'<(\w+)\.([^\s>]+)')
REF = re.compile(r'__ref="([0-9a-f-]{36})"')
LOCN = re.compile(r'<Localization\b[^>]*?\bName="([^"]+)"')
MFR = re.compile(r'\bManufacturer="([0-9a-f-]{36})"')
ENT = re.compile(r'\bentityClass="([0-9a-f-]{36})"')
BPREF = re.compile(r'\bblueprintRecord="([0-9a-f-]{36})"')

# manufacturers
maker = {}
for fn in os.listdir(os.path.join(records, 'scitemmanufacturer')):
    if fn.endswith('.xml'):
        s = open(os.path.join(records, 'scitemmanufacturer', fn), encoding='utf-8', errors='replace').read(4000)
        r, n = REF.search(s), LOCN.search(s)
        if r and n and text(n.group(1)):
            maker[r.group(1)] = text(n.group(1))

# items: every entity class, by reference -> (class, name, maker)
items = {}
for root, _, files in os.walk(os.path.join(records, 'entities')):
    for fn in files:
        if not fn.endswith('.xml'):
            continue
        s = open(os.path.join(root, fn), encoding='utf-8', errors='replace').read()
        h, r = HEAD.match(s), REF.search(s)
        if not h or not r or h.group(1) != 'EntityClassDefinition':
            continue
        name = None
        for m in LOCN.finditer(s):
            name = text(m.group(1))
            if name:
                break
        mf = MFR.search(s)
        items[r.group(1)] = (h.group(2), name or '', maker.get(mf.group(1), '') if mf else '')

# resources (ores, minerals, materials) by reference -> in-game name
resources = {}
rt = open(os.path.join(records, 'resourcetypedatabase', 'resourcetypedatabase.xml'), encoding='utf-8', errors='replace').read()
for m in re.finditer(r'<ResourceType\.(\w+) displayName="([^"]*)"[^>]*?__ref="([0-9a-f-]{36})"', rt):
    resources[m.group(3)] = text(m.group(2)) or m.group(1)

def recipe(path):
    """(seconds, "Slot=what;Slot=what") from a blueprint's first tier."""
    try:
        root = ET.parse(path).getroot()
    except ET.ParseError:
        return 0, ''
    tier = root.find('.//CraftingBlueprintTier')
    if tier is None:
        return 0, ''
    secs = 0
    tv = tier.find('.//craftTime/TimeValue_Partitioned')
    if tv is not None:
        secs = sum(int(float(tv.get(k, '0'))) * f for k, f in (('days', 86400), ('hours', 3600), ('minutes', 60), ('seconds', 1)))
    slots = []
    for sel in tier.iter('CraftingCost_Select'):
        opts = sel.find('options')
        if opts is None:
            continue
        what = []
        for o in opts:
            if o.tag == 'CraftingCost_Resource':
                q = o.find('.//SStandardCargoUnit')
                scu = float(q.get('standardCargoUnits', '0')) if q is not None else 0
                what.append(f"{resources.get(o.get('resource'), '?')} {scu:g} SCU")
            elif o.tag == 'CraftingCost_Item':
                it = items.get(o.get('entityClass'), ('', '', ''))
                what.append(f"{it[1] or it[0] or '?'} x{o.get('quantity', '1')}")
        if not what:
            continue  # a group of slots (e.g. ASPECTS): its own slots are listed one by one
        ni = sel.find('nameInfo')
        slot = (text(ni.get('displayName')) if ni is not None else None) or (ni.get('debugName', '').title() if ni is not None else '') or 'Part'
        slots.append(f"{slot}={' or '.join(what)}")
    return secs, ';'.join(slots)

# reward pools: blueprint reference -> pools
pools = {}
base = os.path.join(records, 'crafting', 'blueprintrewards')
for root, _, files in os.walk(base):
    for fn in files:
        if fn.endswith('.xml'):
            s = open(os.path.join(root, fn), encoding='utf-8', errors='replace').read()
            src = os.path.relpath(os.path.join(root, fn[:-4]), base).replace(os.sep, '/')
            for b in BPREF.findall(s):
                pools.setdefault(b, []).append(src)

def group(t, record=''):
    t = t.lower()
    if t == 'vehiclegear' and ('pod' in record.lower() or 'module' in record.lower() or 'mining' in record.lower()):
        return 'Mining, salvage and utility'  # ore pods and mining modules sit directly in vehiclegear
    if t.startswith('fpsgear/armour') or t.startswith('fpsgear/clothing'):
        return 'Armour'
    if t.startswith('fpsgear/ammo'):
        return 'Ammo'
    if t.startswith('fpsgear/'):
        return 'FPS weapons and gear'
    if t.startswith('vehiclegear/weapons') or 'missile' in t or 'turret' in t:
        return 'Ship weapons'
    if any(k in t for k in ('mining', 'salvage', 'tractor', 'refuel')):
        return 'Mining, salvage and utility'
    if t.startswith('vehiclegear/'):
        return 'Ship components'
    if t.startswith('missionitems'):
        return 'Mission items'
    return 'Other'

rows = []
bp_root = os.path.join(records, 'crafting', 'blueprints', 'crafting')
for root, _, files in os.walk(bp_root):
    for fn in files:
        if not fn.endswith('.xml'):  # ($templates folders hold real, rewardable blueprints too)
            continue
        s = open(os.path.join(root, fn), encoding='utf-8', errors='replace').read()
        h, r, e = HEAD.match(s), REF.search(s), ENT.search(s)
        if not h or not r:
            continue
        t = os.path.relpath(root, bp_root).replace(os.sep, '/').replace('$templates/', '')
        cls, name, mk = items.get(e.group(1), ('', '', '')) if e else ('', '', '')
        secs, rec = recipe(os.path.join(root, fn))
        rows.append((r.group(1), h.group(2), group(t, h.group(2)), t if t != 'vehiclegear' else 'vehiclegear/mining', cls, name, mk, '|'.join(sorted(set(pools.get(r.group(1), [])))), str(secs), rec))

rows.sort(key=lambda x: (x[2], x[5].lower(), x[1]))
with open(out, 'w', encoding='utf-8') as fh:
    fh.write('# generated by tools/gen_blueprints.py from the game files; do not edit\n')
    for row in rows:
        fh.write('\t'.join(c.replace('\t', ' ') for c in row) + '\n')
named = sum(1 for x in rows if x[5])
rewarded = sum(1 for x in rows if x[7])
with_recipe = sum(1 for x in rows if x[9])
print(f'{len(rows)} blueprints, {named} with an in-game name, {rewarded} in a reward pool, {with_recipe} with a recipe -> {os.path.normpath(out)}')

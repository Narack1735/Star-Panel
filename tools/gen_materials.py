#!/usr/bin/env python3
"""Build data/materials.json: what each material Storage can hold is (the Storage page's cards).

    python3 -I tools/gen_materials.py "<SCFORGE Data>/game_data/PTU/records" "<SCFORGE Data>/game_data/PTU/global.ini"

The materials are the ones recipes use (data/crafting.json). For each: the game's description (its
resource type, resourcetypedatabase), its kind, the 8 SCU commodity box that pictures it
(carryable_tbo_fl_8scu_commodity_<kind>_<name>; a material without one gets its kind's box) and the
commodity symbol on that box's side (UI/SharedAssets/commodityLogos/Inv_Icon_<name>, else its kind's
logo). tools/extract_storage_boxes.py exports and renders the boxes.

Output: {"schema": 1, "materials": {<name as recipes use it>: {"kind", "text", "box", "symbol", "picture"}}}
("picture": the file name the program looks for in data/storage/, without .webp)
"""
import json, os, re, sys

records, ini = sys.argv[1], sys.argv[2]
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(here, 'data', 'materials.json')

loc = {}
with open(ini, encoding='utf-8-sig', errors='replace') as fh:
    for line in fh:
        k, sep, v = line.rstrip('\r\n').partition('=')
        if sep:
            loc[k.split(',')[0].lower()] = v.strip()

def text(key):
    v = loc.get(key[1:].lower()) if key and key.startswith('@') else None
    return v if v and 'PLACEHOLDER' not in v.upper() and not v.startswith('@') else None

def key(name):
    return re.sub(r'[^a-z0-9]', '', name.lower())

# the game's spellings where they differ from the recipes'
ALIAS = {'quantainium': ['quantanium', 'rawquantainium'], 'aluminum': ['aluminium'], 'recycledmaterialcomposite': ['rmc'],
         'saldyniumore': ['oresaldynium']}
SYMBOL = {'recycledmaterialcomposite': 'Inv_Icon_Scrap'}  # where the game's own symbol has another name

# materials recipes use, and whether they're counted in pieces
cr = json.load(open(os.path.join(here, 'data', 'crafting.json'), encoding='utf-8'))
mats = {}
for b in cr['blueprints'].values():
    for s in b['slots']:
        for o in s['options']:
            mats[o[0]] = o[2]

# descriptions, from the resource types
db = open(os.path.join(records, 'resourcetypedatabase', 'resourcetypedatabase.xml'), encoding='utf-8', errors='replace').read()
desc = {}
for m in re.finditer(r'<ResourceType\.(\w+) ([^>]*)>', db):
    a = dict(re.findall(r'(\w+)="([^"]*)"', m.group(2)))
    name, d = text(a.get('displayName', '')), text(a.get('description', ''))
    if name and d:
        desc.setdefault(key(name), d)
        desc.setdefault(key(m.group(1)), d)

# the commodity boxes: kind and name from the class
box_dir = os.path.join(records, 'entities', 'scitem', 'carryables', 'tractorbeamonly')
boxes = {}
for f in sorted(os.listdir(box_dir)):
    m = re.fullmatch(r'carryable_tbo_fl_8scu_commodity_([a-z]+)_(.+)\.xml', f)
    if m:
        boxes.setdefault(key(m.group(2)), (f[:-4], m.group(1)))

# the commodity symbols (Inv_Icon_<name>); the kinds' logos for the rest
ICONS = ['Aluminium', 'Aphorite', 'Astatine', 'Atlasium', 'Beryl', 'Bexalite', 'Borase', 'Chlorine', 'Compboard', 'Copper', 'Diamond',
         'Dolivine', 'Dymantium', 'Etam', 'Fluorine', 'Gold', 'Hadanite', 'Hephaestanite', 'Hydrogen', 'Iodine', 'Laranite', 'Maze',
         'Neon', 'Pitambu', 'PlasmaFuel', 'Prota', 'Quartz', 'QuantumFuel', 'RantaDung', 'Scrap', 'Slam', 'Stims', 'Taranite',
         'Titanium', 'Tungsten', 'Waste', 'Widow', 'InertMaterials', 'MedicalSupplies', 'ProcessedFood', 'DistilledSpirits']
icons = {key(n): f'Inv_Icon_{n}' for n in ICONS}
KIND_LOGO = {'metal': 'Metal_256_diff', 'mineral': 'Mineral_256_diff', 'nonmetal': 'Mineral_256_diff', 'gas': 'Gas_256_diff',
             'organic': 'Agricultural_256_diff', 'processedgoods': 'Consumer_256_diff', 'waste': 'Waste_256_diff', 'vice': 'Vice_256_diff',
             'medical': 'Medical_256_diff', 'food': 'Food_256_diff'}
KIND_BOX = {'organic': 'carryable_tbo_fl_8scu_commodity_organic_pitambu'}  # plants and animal parts: a box of their kind
KIND_NAME = {'metal': 'Metal', 'mineral': 'Mineral', 'nonmetal': 'Non-metal', 'gas': 'Gas', 'organic': 'Organic',
             'processedgoods': 'Processed goods', 'waste': 'Waste', 'vice': 'Vice', 'medical': 'Medical', 'food': 'Food'}

result, missing = {}, []
for name, counted in sorted(mats.items()):
    k = key(name)
    tries = [k] + ALIAS.get(k, [])
    found = next(((t, boxes[t]) for t in tries if t in boxes), None)
    if found:
        box, kind = found[1]
    else:
        kind = 'organic' if counted else 'mineral'
        box = KIND_BOX.get(kind, next(b for b, kd in boxes.values() if kd == kind))
        missing.append(name)
    d = next((desc[t] for t in tries if t in desc), None) or next((desc[t] for t in (key(name.split(' (')[0]),) if t in desc), None)
    symbol = SYMBOL.get(k) or next((icons[t] for t in tries if t in icons), None) or KIND_LOGO.get(kind, 'Metal_256_diff')
    info = {'kind': KIND_NAME.get(kind, kind.capitalize()), 'box': box, 'symbol': symbol, 'picture': k}
    if d and not key(name).startswith(key(d)):  # (Saldynium's says only "Saldynium")
        info['text'] = re.sub(r'\s+', ' ', d.replace('\\n', ' ')).strip()
    result[name] = info

with open(out, 'w', encoding='utf-8') as fh:
    json.dump({'schema': 1, 'materials': result}, fh, ensure_ascii=False, indent=1)
own = sum(1 for v in result.values() if v['symbol'].startswith('Inv_Icon'))
print(f'{len(result)} materials ({len(result) - len(missing)} with their own box, {own} with their own symbol, '
      f'{sum(1 for v in result.values() if "text" in v)} with a description) -> {os.path.normpath(out)}')
for m in missing:
    print(f'  {m}: no box of its own, its kind\'s', file=sys.stderr)

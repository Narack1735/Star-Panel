#!/usr/bin/env python3
"""Build data/items.json: what the items blueprints make are (the Blueprint card): type, size, grade,
class and the game's description.

Run after each patch, with gen_blueprints.py (it reads data/blueprints.tsv):
    python3 -I tools/gen_items.py "<SCFORGE Data>/game_data/PTU/records" "<SCFORGE Data>/game_data/PTU/global.ini"

Only the groups in GROUPS, for now. An item's description starts with lines such as "Item Type:
Cooler", "Size: 2", "Grade: D", "Class: Civilian", then a blank line and its text: those lines give
the details, and what a description leaves out comes from the item's AttachDef (type, size, grade;
grade 1 is A; a weapon's grade is left out, as it's always 1). Items whose blueprint no reward pool gives are left out, as their blueprints are.

Output: {"schema": 1, "items": {<item class, lower case>: {"type", "size", "grade", "class", "text",
"stats": [[label, value]...], "slot" (armour: Arms, Core...), "picture" (armour: its series' picture)}}} (a detail the game doesn't give is left out). The stats are the other
"Label: value" lines a description starts with (a mining laser's power, a fuel nozzle's flow speed).
"""
import json, os, re, sys

GROUPS = {'Ship components', 'Ship weapons', 'Mining, salvage and utility', 'FPS weapons and gear', 'Armour', 'Ammo', 'Mission items'}
# armour: each piece shows its series' picture, the class without its slot word (as tools/extract_craft_items.py)
SLOTS = {'arms', 'legs', 'core', 'helmet', 'backpack', 'suit'}
OWN_PICTURE = {'vgl_flightsuit_helmet_01_03_01'}  # (the same list as there, and why)
SIZED = {'Cooler', 'PowerPlant', 'Shield', 'QuantumDrive', 'Radar'}  # components: their size and grade are real
TYPES = {'MiningModifier': 'Mining module'}  # the files' type, where a description gives none

records, ini = sys.argv[1], sys.argv[2]
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(here, 'data', 'items.json')

loc = {}
with open(ini, encoding='utf-8-sig', errors='replace') as fh:
    for line in fh:
        k, sep, v = line.rstrip('\r\n').partition('=')
        if sep:
            loc[k.split(',')[0].lower()] = v.strip()

def text(key):
    v = loc.get(key[1:].lower()) if key and key.startswith('@') else None
    return v if v and 'PLACEHOLDER' not in v.upper() and not v.startswith('@') else None

files = {}
for root, _, fs in os.walk(os.path.join(records, 'entities', 'scitem')):
    for f in fs:
        if f.endswith('.xml'):
            files[f[:-4].lower()] = os.path.join(root, f)

def sentence(s):
    """'Power Plant' -> 'Power plant', 'PowerPlant' -> 'Power plant'"""
    words = re.sub(r'(?<=[a-z])(?=[A-Z])', ' ', s.strip()).split()
    return ' '.join([words[0]] + [w.lower() if not w.isupper() else w for w in words[1:]]) if words else ''

rows = [l.rstrip('\n').split('\t') for l in open(os.path.join(here, 'data', 'blueprints.tsv'), encoding='utf-8') if not l.startswith('#')]
items, missing = {}, []
for r in rows:
    if r[2] not in GROUPS or not r[4] or not r[7] or r[4].lower() in items:
        continue
    p = files.get(r[4].lower())
    if not p:
        missing.append(r[4])
        continue
    s = open(p, encoding='utf-8', errors='replace').read()
    info = {}
    m = re.search(r'<AttachDef\b([^>]*)>', s)
    a = dict(re.findall(r'(\w+)="([^"]*)"', m.group(1))) if m else {}
    # the files' own size and grade mean something only for components (a weapon's grade is always 1,
    # a mining module's size and grade are always 1)
    sized = a.get('Type', '') in SIZED
    if a.get('Type', '').startswith('Char_'):  # Char_Armor_Arms, Char_Clothing_Torso_1
        info['type'] = 'Clothing' if 'Clothing' in a['Type'] else 'Armor'
    elif a.get('Type') and a['Type'] != 'UNDEFINED':
        info['type'] = TYPES.get(a['Type'], sentence(a['Type']))
    if r[2] == 'Mission items':
        info['type'] = 'Mission item'  # the files say only "Misc" or "Cargo"
    if r[2] == 'Armour':
        words = r[4].lower().split('_')
        info['picture'] = r[4].lower() if r[4].lower() in OWN_PICTURE else '_'.join(w for w in words if w not in SLOTS)
        slot = next((w for w in words if w in SLOTS and w != 'suit'), None)
        if slot:
            info['slot'] = slot.capitalize()
    # (a weapon's size class is real; a magazine's or attachment's, always 1, isn't)
    if a.get('Size', '').isdigit() and (sized or (a.get('Type', '').startswith('Weapon') and a['Type'] != 'WeaponAttachment')):
        info['size'] = int(a['Size'])
    if a.get('Grade', '').isdigit() and 1 <= int(a['Grade']) <= 26 and sized:
        info['grade'] = chr(64 + int(a['Grade']))
    m = re.search(r'<Localization\b[^>]*\bDescription="(@[^"]+)"', s)
    desc = (text(m.group(1)) if m else None) or ''
    desc = re.sub(r'</?EM\d>', '', desc.replace('\\n', '\n'))
    # the leading blocks of "Label: value" lines: size, type, grade and class, then the item's stats
    blocks = [b for b in re.split(r'\n\s*\n', desc)]
    stats = []
    while blocks:
        lines = [l for l in blocks[0].split('\n') if l.strip()]
        pairs = [l.partition(':') for l in lines]
        # a label is short and so is its value (a sentence with a colon in it isn't one)
        if not lines or not all(sep and 0 < len(k.strip()) < 32 and ',' not in k and 0 < len(v.strip()) <= 60 for k, sep, v in pairs):
            break
        for k, _, v in pairs:
            k, v = k.strip(), v.strip()
            low = k.lower()
            if low in ('item type', 'tem type') or (low == 'type' and 'item type' not in desc.lower()):  # attachments say "Type"
                info['type'] = sentence(v)
            elif low == 'size' and re.fullmatch(r'S?\d+', v):  # "2", or a mining laser's "S0"
                info['size'] = int(v.lstrip('S'))
            elif low == 'grade' and re.fullmatch(r'[A-Z]', v):
                info['grade'] = v
            elif low == 'class':
                info['class'] = v
            elif low == 'manufacturer':
                pass  # data/blueprints.tsv has it (gen_blueprints.py), as the game shows it
            else:
                stats.append([k, v])
        blocks.pop(0)
    if any(k.lower() == 'size' for k, _ in stats):
        info.pop('size', None)  # its size is a length ("16 cm", a knife), not the files' size class
    desc = re.sub(r' *\n *', '\n', re.sub(r'[ \t]+', ' ', '\n\n'.join(blocks))).strip()
    if desc and desc.lower() != (r[5] or '').strip().lower():  # some say only the item's name
        info['text'] = desc
    if stats:
        info['stats'] = stats
    items[r[4].lower()] = info

for m in missing:
    print(f'WARNING: no record for {m}', file=sys.stderr)
with open(out, 'w', encoding='utf-8') as fh:
    json.dump({'schema': 1, 'items': dict(sorted(items.items()))}, fh, ensure_ascii=False, separators=(',', ':'))
full = sum(1 for i in items.values() if {'type', 'size', 'grade', 'class', 'text'} <= set(i))
print(f'{len(items)} items ({full} with every detail) -> {os.path.normpath(out)}')

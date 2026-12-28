#!/usr/bin/env python3
"""Build data/qt.json: each ship's stock quantum drive, how much quantum fuel it burns, and the size
of the ship's quantum tank, so the Quantum card can estimate range before you've made a jump.

    python3 -I tools/gen_qt.py "<SCFORGE Data>/game_data/PTU/records"

Where it comes from:
  entities/spaceships/<ship>.xml   <EntityClassDefinition.MISC_Prospector ...> with the default
                                   loadout's ports: itemPortName="hardpoint_quantum_drive"
                                   entityClassName="QDRV_JUST_S01_Goliath_SCItem", and the quantum
                                   fuel tank port(s) (hardpoint_quantum_fuel_tank...)
  entities/scitem/ships/quantumdrive/*.xml   quantumFuelRequirement="0.0058" (SCU per Gm)
  entities/scitem/ships/fueltanks/qtnk_*.xml standardCargoUnits="0.9" (the tank's SCU)
A port names its item, or (some ships) points to its record by id (entityClassReference).
The ship's key is its class name, which telemetry sends as vehicle class_name.

Output: {"schema": 1, "ships": {"MISC_Prospector": {"drive": "Goliath", "scu_per_gm": 0.0058, "tank_scu": 0.9}}}
"""
import glob, json, os, re, sys

records = sys.argv[1]
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
out = sys.argv[2] if len(sys.argv) > 2 else os.path.join(here, 'data', 'qt.json')
R = lambda *p: os.path.join(records, *p)

def head(path, n=4000):
    with open(path, encoding='utf-8', errors='replace') as fh:
        return fh.read(n)

def ref(text):
    m = re.search(r'__ref="([0-9a-f-]+)"', text[:4000])
    return m.group(1) if m else None

def cls(text):
    m = re.search(r'<EntityClassDefinition\.([A-Za-z0-9_]+)', text)
    return m.group(1) if m else None

drives = {}
for f in glob.glob(R('entities', 'scitem', 'ships', 'quantumdrive', '*.xml')):
    s = open(f, encoding='utf-8', errors='replace').read()
    c, m = cls(s), re.search(r'quantumFuelRequirement="([0-9.eE+-]+)"', s)
    if c and m and float(m.group(1)) > 0:
        # the drive's name: the last part of the class ("QDRV_JUST_S01_Goliath_SCItem" -> "Goliath")
        name = re.sub(r'_SCItem$', '', c, flags=re.I).split('_')[-1]
        drives[c.lower()] = (name, float(m.group(1)))
        if ref(s):
            drives[ref(s)] = drives[c.lower()]

tanks = {}
for f in glob.glob(R('entities', 'scitem', 'ships', 'fueltanks', '*.xml')):
    s = open(f, encoding='utf-8', errors='replace').read()
    c, m = cls(s), re.search(r'standardCargoUnits="([0-9.eE+-]+)"', s)
    if c and m and c.upper().startswith('QTNK'):
        tanks[c.lower()] = float(m.group(1))
        if ref(s):
            tanks[ref(s)] = tanks[c.lower()]

ships = {}
for f in sorted(glob.glob(R('entities', 'spaceships', '*.xml'))):
    s = open(f, encoding='utf-8', errors='replace').read()
    c = cls(s)
    if not c:
        continue
    drive = None
    tank = 0.0
    # the ports' names vary: hardpoint_quantum_drive, hardpoint_rear_quantum_drive, hardpoint_fuel_tank_quantum,
    # hardpoint_quantum_tank, Hardpoint_Quantum_Fuel_Tank
    # a port names its item (entityClassName) or points to it by record id (entityClassReference)
    for port, name, uid in re.findall(r'itemPortName="((?i:hardpoint_[a-z0-9_]*quantum[a-z0-9_]*))"[^>]*?entityClassName="([^"]*)"(?:\s+entityClassReference="([0-9a-f-]*)")?', s):
        item = name or uid
        if re.search('fuel|tank', port, re.I):
            tank += tanks.get(item.lower(), 0.0)
        elif drive is None and item.lower() in drives:
            drive = drives[item.lower()]
    if drive and tank > 0:
        ships[c] = {'drive': drive[0], 'scu_per_gm': drive[1], 'tank_scu': round(tank, 4)}

with open(out, 'w', encoding='utf-8') as fh:
    json.dump({'schema': 1, 'ships': ships}, fh, separators=(',', ':'), sort_keys=True)
print(f'{len(drives)} drives, {len(tanks)} quantum tanks -> {len(ships)} ships in {out}')

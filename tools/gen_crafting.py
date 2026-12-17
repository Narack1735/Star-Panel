#!/usr/bin/env python3
"""Build data/crafting.json: what material quality does to each crafted item (the Craft view).

Run after each patch with gen_blueprints.py (read the new build first: refresh_records.py of the harvestables-changes skill), then rebuild:
    python3 -I tools/gen_crafting.py "<SCFORGE Data>/game_data/PTU/records" "<SCFORGE Data>/game_data/PTU/global.ini"

How the game uses it (checked in game, 2026-12-10):
  * a material's quality first snaps to its band's value (qualityquantization),
  * each slot then scales its stats along straight lines, one per quality segment
    (startQuality .. endQuality, modifierAtStart .. modifierAtEnd); a stat often has two
    segments (0-500: x0.8-x1.0, 501-1000: x1.0-x1.2), and power pips move in whole steps
    (LinearIntegerAdditive: -1 / 0 / +1 by quality),
  * slots that move the same stat add their effects: total = 1 + sum(slot modifier - 1),
  * one quality per input; refining keeps quality.

Output:
  stats      id -> {name, laser (name on mining lasers), unit: "pct" | "rpm" | "m" | "c" | "mrem" |
             "mrems" | "" }
  materials  name -> {bands: [[start, end, value]...], dist: [min, max, mean, sd] | null,
             places: [[label, [min, max, mean, sd]]...]  (quality spread where it differs),
             sites: where the harvestables index finds it (fallback when the map has no list)}
  blueprints id -> {type: item type, slots: [{name, options: [[material, amount, is_count]...],
             min: lowest quality the slot accepts (only when the game asks for more than 1),
             mods: [[stat, "mul" | "add", [[q0, q1, at_q0, at_q1]...]]...]}],
             base: {stat: standard value},
             info: [[stat id or "", label, standard value (or text), unit]...]  (the item's main stats)}
"""
import json, os, re, sys

records, ini = sys.argv[1], sys.argv[2]
out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'data', 'crafting.json')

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
    return v if v and not v.startswith('@') and 'placeholder' not in v.lower() else None

REF = re.compile(r'__ref="([0-9a-f-]{36})"')
def read(p):
    return open(p, encoding='utf-8', errors='replace').read()
def ref_index(folder, head=3000):
    idx = {}
    for root, _, files in os.walk(os.path.join(records, folder)):
        for fn in files:
            if fn.endswith('.xml'):
                p = os.path.join(root, fn)
                m = REF.search(read(p)[:head])
                if m:
                    idx[m.group(1)] = p
    return idx

# ---- stats ----
UNITS = {'@StatUnits_Percent': 'pct', '@StatUnits_RPM': 'rpm', '@StatUnits_Meters': 'm', '@StatUnits_Temperature': 'c',
         '@StatUnits_RadiationCapacity': 'mrem', '@StatUnits_RadiationDissipation': 'mrems'}
stats, stat_by_ref = {}, {}
pdir = os.path.join(records, 'crafting', 'craftedproperties')
for fn in sorted(os.listdir(pdir)):
    s = read(os.path.join(pdir, fn))
    sid = fn[4:-4]  # gpp_weapon_damage.xml -> weapon_damage
    stat_by_ref[REF.search(s).group(1)] = sid
    names = re.findall(r'propertyName="([^"]+)"', s)
    unit = re.search(r'unitFormat="([^"]+)"', s)
    e = {'name': text(names[0]) or sid.replace('_', ' ').title(), 'unit': UNITS.get(unit.group(1) if unit else '', '')}
    if len(names) > 1 and 'WeaponMining' in s:
        e['laser'] = text(names[1]) or e['name']
    stats[sid] = e

# ---- materials: bands and quality spread ----
quant = {}
for p in ref_index('crafting/qualityquantization').items():
    quant[p[0]] = [[int(a), int(b), int(v)] for a, b, v in re.findall(r'start="(\d+)" end="(\d+)" mappedValue="(\d+)"', read(p[1]))]
starmap = {r: os.path.basename(p)[:-4] for r, p in ref_index('starmap', 1500).items()}
def place_label(loc_ref):
    n = re.sub(r'_\d+$', '', starmap.get(loc_ref, ''))
    return {'pyrosolarsystem': 'Pyro', 'asteroidclusterbase_nyx_rockcracker': 'Rockcracker sites (Nyx)'}.get(n, n.replace('_', ' ').title() or '?')
def dist_of(seg):
    m = re.search(r'min="(\d+)" max="(\d+)" mean="(\d+)" stddev="(\d+)"', seg)
    return [int(x) for x in m.groups()] if m else None
dists, overrides = {}, {}
for r, p in ref_index('crafting/qualitydistribution').items():
    s = read(p)
    if 'CraftingQualityLocationOverrideRecord' in s:
        places = []
        for m in re.finditer(r'location="([0-9a-f-]{36})".*?(<CraftingQualityDistributionNormal[^>]*>)', s, re.S):
            lab, d = place_label(m.group(1)), dist_of(m.group(2))
            if d and lab not in [x[0] for x in places]:
                places.append([lab, d])
        overrides[r] = places
    else:
        dists[r] = dist_of(s)

rt = read(os.path.join(records, 'resourcetypedatabase', 'resourcetypedatabase.xml'))
resources = {}  # ref -> name
materials = {}
segs = {m.group(1): rt[m.end():rt.find('</ResourceType.', m.end())] for m in re.finditer(r'<ResourceType\.(\w+) ', rt)}
for m in re.finditer(r'<ResourceType\.(\w+) displayName="([^"]*)"[^>]*?__ref="([0-9a-f-]{36})"', rt):
    name = text(m.group(2)) or m.group(1)
    resources[m.group(3)] = name
    seg = segs.get(m.group(1), '')
    q = re.search(r'qualityQuantizationRecord="([^"]+)"', seg)
    if not q:
        # refined Silicon / Ouratite carry no quality data of their own: the raw ore's applies
        # (refining keeps quality)
        seg = segs.get('Raw' + m.group(1), '')
        q = re.search(r'qualityQuantizationRecord="([^"]+)"', seg)
    if not q:
        continue
    d = re.search(r'qualityDistributionRecord="([^"]+)"', seg)
    o = re.search(r'locationOverrideRecord="([^"]+)"', seg)
    materials[name] = {'bands': quant.get(q.group(1), []), 'dist': dists.get(d.group(1)) if d else None,
                       'places': overrides.get(o.group(1), []) if o else []}

# ---- items (entities) ----
ents = ref_index('entities', 4000)
def item_name(p):
    s = read(p)
    for k in re.findall(r'<Localization\b[^>]*?\bName="([^"]+)"', s):
        if text(k):
            return text(k)
    return os.path.basename(p)[:-4]

def num(s, pat):
    m = re.search(pat, s)
    return float(m.group(1)) if m else None

def base_values(s, kind):
    """Standard values the game shows as numbers (stats shown as % need none)."""
    b = {}
    v = num(s, r'<SHealthComponentParams\b[^>]*?\bHealth="([\d.]+)"')
    if v: b['health_maxhealth'] = v
    if kind == 'WeaponPersonal':
        rates = [float(x) for x in re.findall(r'\bfireRate="([\d.]+)"', s) if float(x) > 0]
        if rates: b['weapon_firerate'] = rates[0]
    if kind == 'PowerPlant':
        v = num(s, r'<generation resource="Power">\s*<resourceAmountPerSecond>\s*<SPowerSegmentResourceUnit units="([\d.]+)"')
        if v is not None: b['itemresource_powergeneration'] = v
    if kind == 'Cooler':
        v = num(s, r'<generation resource="Coolant">\s*<resourceAmountPerSecond>\s*<SStandardResourceUnit standardResourceUnits="([\d.]+)"')
        if v is not None: b['itemresource_coolantgeneration'] = v
    if kind == 'QuantumDrive':
        v = num(s, r'\bdriveSpeed="([\d.]+)"')
        if v: b['quantum_speed'] = v / 1e6  # Mm/s
    if kind == 'Shield':
        v = num(s, r'\bMaxShieldHealth="([\d.]+)"')
        if v: b['shield_maxhealth'] = v
    if kind == 'Radar':
        v1, v2 = num(s, r'\bdistanceMinAssignment="([\d.]+)"'), num(s, r'\bdistanceMaxAssignment="([\d.]+)"')
        if v1: b['radar_minaimassistdistance'] = v1
        if v2: b['radar_maxaimassistdistance'] = v2
    if kind.startswith('Char_'):
        lo, hi = num(s, r'<TemperatureResistance MinResistance="(-?[\d.]+)"'), num(s, r'<TemperatureResistance [^>]*MaxResistance="(-?[\d.]+)"')
        if lo is not None: b['armor_temperaturemin'] = lo
        if hi is not None: b['armor_temperaturemax'] = hi
        c, r = num(s, r'MaximumRadiationCapacity="([\d.]+)"'), num(s, r'RadiationDissipationRate="([\d.]+)"')
        if c is not None: b['armor_radiationcapacity'] = c
        if r is not None: b['armor_radiationdissipation'] = r
    if kind == 'WeaponMining':
        v = num(s, r'<DamageInfo [^>]*DamageEnergy="([\d.]+)"')
        if v: b['weapon_damage'] = v  # the mining beam's laser power
    return b

# ---- full item stats (the Result panel's "Other stats") ----
ammo = ref_index('ammoparams', 3000)
by_stem = {os.path.basename(p)[:-4].lower(): p for p in ents.values()}
damage_ref = ref_index('damage', 1500)

def impact(a):
    """an ammo record's impact damage: the DamageInfo directly under <damage>, by type"""
    # the first <damage> with any damage in it (an explosion block before it may be all zeros)
    for m in re.finditer(r'<damage>\s*<DamageInfo ([^>]*)>', a):
        parts = {k: float(v) for k, v in re.findall(r'Damage(\w+)="([\d.]+)"', m.group(1)) if float(v) > 0.001}  # (a few hold a stray 0.00009)
        if parts:
            return sum(parts.values()), ' + '.join(k for k in parts)
    return None, ''

def info_rows(s, kind):
    """[stat id or '', label, value, unit] for the item's main stats, from its record"""
    rows = []
    def add(key, label, v, unit=''):
        if v is not None:
            rows.append([key, label, round(v, 4), unit])
    size = num(s, r'<AttachDef [^>]*\bSize="(\d+)"')
    if kind in ('WeaponGun', 'WeaponMining', 'Shield', 'PowerPlant', 'Cooler', 'QuantumDrive', 'Radar', 'TractorBeam', 'SalvageHead') and size is not None:
        add('', 'Size', size)
    if kind == 'WeaponGun':
        ar = ammo.get((re.search(r'ammoParamsRecord="([0-9a-f-]{36})"', s) or [None, None])[1])
        if ar:
            a = read(ar)
            dmg, kinds = impact(a)
            add('', f'Damage per shot ({kinds.lower()})' if kinds else 'Damage per shot', dmg)
            sp, life = num(a, r'\bspeed="([\d.]+)"'), num(a, r'\blifetime="([\d.]+)"')
            add('', 'Projectile speed', sp, 'm/s')
            if sp and life:
                add('', 'Range', sp * life, 'm')
        rates = [float(x) for x in re.findall(r'\bfireRate="([\d.]+)"', s) if float(x) > 0]
        if rates:
            add('weapon_firerate', 'Fire rate', rates[0], 'rpm')
        cap = num(s, r'<SAmmoContainerComponentParams [^>]*maxAmmoCount="(\d+)"')
        if cap:
            add('', 'Ammo capacity', cap)
    if kind == 'WeaponMining':
        beams = [float(x) for x in re.findall(r'<damagePerSecond>\s*<DamageInfo [^>]*DamageEnergy="([\d.]+)"', s)]
        if beams:
            add('weapon_damage', 'Laser power', beams[0])
        if len(beams) > 1:
            add('', 'Extraction power', beams[1])
        add('', 'Optimal range', num(s, r'\bfullDamageRange="([\d.]+)"'), 'm')
        add('', 'Maximum range', num(s, r'\bzeroDamageRange="([\d.]+)"'), 'm')
    if kind == 'WeaponPersonal':
        modes = re.findall(r'<SWeaponActionFire(\w+?)Params [^>]*?name="([^"]*)"[^>]*?fireRate="([\d.]+)"', s)
        seen = []
        for _, name, rate in modes:
            if float(rate) > 0 and name not in [x[0] for x in seen]:
                seen.append((name, float(rate)))
        if seen:
            add('weapon_firerate', 'Fire rate', seen[0][1], 'rpm')
            if len(seen) > 1:
                rows.append(['', 'Fire modes', ' · '.join(f'{n} {r:g}' for n, r in seen), ''])
        mag = re.search(r'itemPortName="magazine_attach" entityClassName="([^"]+)"', s)
        mp = by_stem.get(mag.group(1).lower()) if mag else None
        if mp:
            ms = read(mp)
            add('', 'Magazine', num(ms, r'<SAmmoContainerComponentParams [^>]*maxAmmoCount="(\d+)"'))
            ar = ammo.get((re.search(r'ammoParamsRecord="([0-9a-f-]{36})"', ms) or [None, None])[1])
            if ar:
                a = read(ar)
                dmg, kinds = impact(a)
                add('', f'Damage per round ({kinds.lower()})' if kinds else 'Damage per round', dmg)
                sp, life = num(a, r'\bspeed="([\d.]+)"'), num(a, r'\blifetime="([\d.]+)"')
                add('', 'Bullet speed', sp, 'm/s')
                if sp and life:
                    add('', 'Range', sp * life, 'm')
    if kind == 'WeaponAttachment' and '<SAmmoContainerComponentParams' in s:
        # magazines and batteries
        add('', 'Capacity', num(s, r'<SAmmoContainerComponentParams [^>]*maxAmmoCount="(\d+)"'))
        ar = ammo.get((re.search(r'ammoParamsRecord="([0-9a-f-]{36})"', s) or [None, None])[1])
        if ar:
            dmg, kinds = impact(read(ar))
            add('', f'Damage per round ({kinds.lower()})' if kinds else 'Damage per round', dmg)
    if kind == 'Shield':
        add('shield_maxhealth', 'Shield strength', num(s, r'\bMaxShieldHealth="([\d.]+)"'))
        add('', 'Regeneration', num(s, r'\bMaxShieldRegen="([\d.]+)"'), '/s')
        add('', 'Regen delay after damage', num(s, r'\bDamagedRegenDelay="([\d.]+)"'), 's')
        add('', 'Regen delay when down', num(s, r'\bDownedRegenDelay="([\d.]+)"'), 's')
    if kind == 'PowerPlant':
        add('itemresource_powergeneration', 'Power pips', num(s, r'<generation resource="Power">\s*<resourceAmountPerSecond>\s*<SPowerSegmentResourceUnit units="([\d.]+)"'))
    if kind == 'Cooler':
        add('itemresource_coolantgeneration', 'Coolant rating', num(s, r'<generation resource="Coolant">\s*<resourceAmountPerSecond>\s*<SStandardResourceUnit standardResourceUnits="([\d.]+)"'))
    if kind == 'QuantumDrive':
        v = num(s, r'\bdriveSpeed="([\d.]+)"')
        add('quantum_speed', 'Quantum speed', v / 1e6 if v else None, 'Mm/s')
        add('', 'Cooldown', num(s, r'\bcooldownTime="([\d.]+)"'), 's')
        add('quantum_fuelrequirement', 'Fuel requirement', num(s, r'\bquantumFuelRequirement="([\d.]+)"'))
    if kind == 'Radar':
        add('radar_minaimassistdistance', 'Aim assist from', num(s, r'\bdistanceMinAssignment="([\d.]+)"'), 'm')
        add('radar_maxaimassistdistance', 'Aim assist to', num(s, r'\bdistanceMaxAssignment="([\d.]+)"'), 'm')
    if kind in ('TractorBeam', 'SalvageHead'):
        add('weapon_tractor_maxdist', 'Maximum distance', num(s, r'\bmaxDistance="([\d.]+)"'), 'm')
        add('weapon_tractor_fullstrengthdist', 'Full-strength distance', num(s, r'\bfullStrengthDistance="([\d.]+)"'), 'm')
    if kind.startswith('Char_'):
        dr = damage_ref.get((re.search(r'<SCItemSuitArmorParams [^>]*damageResistance="([0-9a-f-]{36})"', s) or [None, None])[1])
        if dr:
            m = num(read(dr), r'<PhysicalResistance Multiplier="([\d.]+)"')
            if m is not None:
                add('', 'Damage reduction', (1 - m) * 100, '%')
        add('armor_temperaturemin', 'Min temperature', num(s, r'<TemperatureResistance MinResistance="(-?[\d.]+)"'), '°C')
        add('armor_temperaturemax', 'Max temperature', num(s, r'<TemperatureResistance [^>]*MaxResistance="(-?[\d.]+)"'), '°C')
        add('armor_radiationcapacity', 'Radiation capacity', num(s, r'MaximumRadiationCapacity="([\d.]+)"'), 'mRem')
        add('armor_radiationdissipation', 'Radiation dissipation', num(s, r'RadiationDissipationRate="([\d.]+)"'), 'mRem/s')
    add('health_maxhealth', 'Integrity', num(s, r'<SHealthComponentParams\b[^>]*?\bHealth="([\d.]+)"'))
    return rows

# ---- blueprints ----
blueprints = {}
bp_root = os.path.join(records, 'crafting', 'blueprints', 'crafting')
for root, _, files in os.walk(bp_root):
    for fn in files:
        if not fn.endswith('.xml'):
            continue
        s = read(os.path.join(root, fn))
        r, e = REF.search(s), re.search(r'CraftingProcess_Creation entityClass="([0-9a-f-]{36})"', s)
        if not r or not e:
            continue
        tier = s[s.find('<CraftingBlueprintTier'):]
        slots = []
        # a slot = a count="1" select with a name and options that are resources or items
        for m in re.finditer(r'<CraftingCost_Select count="1"', tier):
            end = tier.find('</CraftingCost_Select>', m.end())
            seg = tier[m.start():end]
            if '<CraftingCost_Select count=' in seg[10:]:
                continue  # a group of slots
            ni = re.search(r'<nameInfo debugName="([^"]*)" displayName="([^"]*)"', seg)
            name = (text(ni.group(2)) if ni else None) or (ni.group(1).title().rstrip(':') if ni else 'Part')
            opts = []
            for o in re.finditer(r'<CraftingCost_Resource resource="([0-9a-f-]{36})".*?standardCargoUnits="([\d.]+)"', seg, re.S):
                opts.append([resources.get(o.group(1), '?'), float(o.group(2)), False])
            for o in re.finditer(r'<CraftingCost_Item entityClass="([0-9a-f-]{36})" quantity="(\d+)"', seg):
                p = ents.get(o.group(1))
                opts.append([item_name(p) if p else '?', int(o.group(2)), True])
            if not opts:
                continue
            mods = []
            for mm in re.finditer(r'<CraftingGameplayPropertyModifierCommon gameplayPropertyRecord="([0-9a-f-]{36})"(.*?)</CraftingGameplayPropertyModifierCommon>', seg, re.S):
                segs, kind = [], 'mul'
                for rg in re.finditer(r'<CraftingGameplayPropertyModifierValueRange_(\w+) startQuality="(\d+)" endQuality="(\d+)" (additiveM|m)odifierAtStart="(-?[\d.]+)" (?:additiveM|m)odifierAtEnd="(-?[\d.]+)"', mm.group(2)):
                    if rg.group(4) == 'additiveM':
                        kind = 'add'
                    segs.append([int(rg.group(2)), int(rg.group(3)), float(rg.group(5)), float(rg.group(6))])
                if segs:
                    mods.append([stat_by_ref.get(mm.group(1), '?'), kind, sorted(segs)])
            slot = {'name': name, 'options': opts, 'mods': mods}
            # its own field, so versions that don't know it still read the file
            low = max([int(q) for q in re.findall(r'<CraftingCost_(?:Resource|Item)\b[^>]*?\bminQuality="(\d+)"', seg)], default=0)
            if low > 1:
                slot['min'] = low
            slots.append(slot)
        if not slots:
            continue
        p = ents.get(e.group(1))
        es = read(p) if p else ''
        t = re.search(r'<AttachDef[^>]*\bType="([^"]+)"', es)
        kind = t.group(1) if t else ''
        blueprints[r.group(1)] = {'type': kind, 'slots': slots, 'base': base_values(es, kind), 'info': info_rows(es, kind)}

# keep only materials a recipe uses (and gems by their in-game names)
used = {o[0] for b in blueprints.values() for sl in b['slots'] for o in sl['options']}
mats = {}
for n in sorted(used):
    k = next((m for m in materials if m.lower() == n.lower()), None)
    if k is None:  # gems: "Hadanite" item vs resource type "Hadanite"; "Carinite (Pure)" -> "Carinite"
        k = next((m for m in materials if m.lower() == n.split(' (')[0].lower()), None)
    if k:
        mats[n] = materials[k]
# where the harvestables index finds each material (used when the map has no list for it)
index = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'harvestables_report', 'harvestable_index.csv')
if not os.path.exists(index):
    print('WARNING: no harvestables_report/harvestable_index.csv: materials lose their places', file=sys.stderr)
else:
    rows = [l.rstrip('\n').split(',', 2) for l in open(index, encoding='utf-8')][1:]
    for n, m in mats.items():
        key = n.split(' (')[0].replace(' ', '').lower()
        found = []
        for h, _, where in rows:
            if key in h.lower().replace('_', ''):
                for w in where.split('; '):
                    w = w.strip()
                    if w.startswith('site: '):
                        w = re.sub(r'^(v3slotpreset_|loot_)', '', w[6:]).replace('_', ' ').strip().capitalize() + ' sites'
                    if w and 'sandbox' not in w.lower() and w not in found:
                        found.append(w)
        m['sites'] = found[:6]
data = {'schema': 2, 'stats': stats, 'materials': mats, 'blueprints': blueprints}
with open(out, 'w', encoding='utf-8') as fh:
    json.dump(data, fh, separators=(',', ':'), sort_keys=True)
missing = sorted(used - set(mats))
with_base = sum(1 for b in blueprints.values() if b['base'])
print(f'{len(blueprints)} blueprints with a recipe ({sum(1 for b in blueprints.values() if any(sl["mods"] for sl in b["slots"]))} with quality effects), {len(mats)} of {len(used)} materials with bands'
      f'{" (no bands: " + ", ".join(missing) + ")" if missing else ""}, {with_base} with standard values -> {os.path.normpath(out)}')

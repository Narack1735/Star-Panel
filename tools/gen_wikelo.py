#!/usr/bin/env python3
"""Build data/wikelo.json: what Wikelo wants for each trade and what it gives (the Wikelo page).

Run after each patch (read the new build first: refresh_records.py of the harvestables-changes skill), then rebuild:
    python3 -I tools/gen_wikelo.py "<SCFORGE Data>/game_data/PTU/records" "<SCFORGE Data>/game_data/PTU/global.ini"

Wikelo is "TheCollector" in the files. Each trade is a contract of contractgenerator/thecollector.xml;
the items it asks for are hauling orders, in the contract itself (HaulingOverride, which replaces
the template's) or else written out in its contract template. Contracts marked notForRelease or
workInProgress are left out. A trade being in the files doesn't prove it's offered right now.

Output: {"schema": 1, "trades": [{id (contract GUID), group, name (what you get), title (as the
contract is called in game), says (Wikelo's own words for it, the contract's description), needs:
[[item, amount, "scu" | "pcs"]...], gives: [[item, amount]...]}]}
"""
import json, os, re, sys

records, ini = sys.argv[1], sys.argv[2]
out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'data', 'wikelo.json')
GROUPS = ['Ships and vehicles', 'Armor', 'Weapons', 'Favors and parts', 'Other']

def read(p):
    return open(p, encoding='utf-8', errors='replace').read()

loc = {}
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

ents = ref_index('entities', 'actor/actors')
templates = ref_index('contracts/contracttemplates')
resources = {m.group(2): text(m.group(1)) for m in re.finditer(r'<ResourceType\.\w+ displayName="([^"]+)"[^>]*?__ref="([0-9a-f-]{36})"', read(os.path.join(records, 'resourcetypedatabase/resourcetypedatabase.xml')))}
unnamed = set()

def item_name(guid):
    if guid in resources and resources[guid]:
        return resources[guid]
    p = ents.get(guid)
    s = read(p) if p else ''
    # the vehicle's own name, then the item's
    for k in re.findall(r'\bvehicleName="(@[^"]+)"', s) + re.findall(r'<Localization\b[^>]*?\bName="(@[^"]+)"', s):
        if text(k):
            return re.sub(r'\s+', ' ', text(k).replace('\\n', ' ')).strip()
    unnamed.add(p or guid)
    return os.path.basename(p)[:-4] if p else '?'

def orders(s, kind):
    """kind '' = written out in a template, 'Content' = the contents of a hauling property"""
    got = []
    for m in re.finditer(rf'<HaulingOrder{kind}_(EntityClass|Resource)\b([^>]*)>', s):
        a = dict(re.findall(r'(\w+)="([^"]*)"', m.group(2)))
        scu = m.group(1) == 'Resource'
        n = float(a['minSCU'] if scu else a['minAmount'])
        got.append([item_name(a['resource'] if scu else a['entityClass']), int(n) if n == int(n) else n, 'scu' if scu else 'pcs'])
    return got

SLOT = re.compile(r'\b(Arms|Legs|Core|Helmet|Backpack|Armor|Flight Suit|Flight Helmet)\b')
def described(gives, paths, ident, title):
    """group and name of what you get"""
    if '_Vehicle_' in ident:
        return GROUPS[0], gives[-1][0] if 'Helmet' in gives[0][0] else gives[0][0]
    if not gives:
        return GROUPS[4], title
    if any('/fps_weapons/' in p for p in paths):
        return GROUPS[2], gives[[('/fps_weapons/' in p) for p in paths].index(True)][0]
    if gives[0][0] in ('Wikelo Favor', 'Polaris Bit'):
        return GROUPS[3], gives[0][0]
    if len(gives) > 1:
        return GROUPS[1], re.sub(r'\s+', ' ', SLOT.sub('', gives[0][0])).strip() + ' set'
    return GROUPS[4], gives[0][0]

trades = []
gen = read(os.path.join(records, 'contracts/contractgenerator/thecollector.xml'))
for m in re.finditer(r'<Contract id=.*?</Contract>', gen, re.S):
    s = m.group(0)
    head = dict(re.findall(r'(\w+)="([^"]*)"', s[:s.find('>')]))
    if head['notForRelease'] == '1' or head['workInProgress'] == '1':
        continue
    t = read(templates[head['template']]) if head['template'] in templates else ''
    param = lambda n: next((text(k) for src in (s, t) for k in re.findall(rf'param="{n}" value="([^"]+)"', src) if text(k)), None)
    needs = []
    for item, n, unit in orders(s, 'Content') or orders(t, 'Content') or orders(t, ''):
        same = next((x for x in needs if x[0] == item and x[2] == unit), None)
        if same:
            same[1] += n
        else:
            needs.append([item, n, unit])
    got = [(g, int(n)) for n, g in re.findall(r'<ItemAwardEntityClass amountToAward="(\d+)" entityClass="([^"]+)"', s)]
    got += [(g, int(n)) for g, n in re.findall(r'<ContractResult_Item entityClass="([^"]+)" amount="(\d+)"', s)]
    gives = [[item_name(g), n] for g, n in got]
    title = param('Title') or head['debugName']
    # the contract's description, as plain text: no emphasis tags, no mission placeholders
    says = param('Description') or ''
    says = re.sub(r'</?EM\d>', '', says.replace('\\n', '\n'))
    says = re.sub(r'~mission\([^)]*\)', '', says)
    says = re.sub(r' *\n *', '\n', re.sub(r'[ \t]+', ' ', says))
    says = re.sub(r'\n{3,}', '\n\n', says).strip()
    group, name = described(gives, [ents.get(g, '').replace('\\', '/') for g, _ in got], head['debugName'], title)
    trades.append({'id': head['id'], 'group': group, 'name': name, 'title': title, 'says': says, 'needs': needs, 'gives': gives})

trades.sort(key=lambda t: (GROUPS.index(t['group']), t['name'].lower(), t['title']))
for t in trades:
    if not t['needs']:
        print(f'WARNING: {t["title"]}: no items found', file=sys.stderr)
for u in sorted(unnamed):
    print(f'WARNING: no name for {u}', file=sys.stderr)
with open(out, 'w', encoding='utf-8') as fh:
    json.dump({'schema': 1, 'trades': trades}, fh, ensure_ascii=False, separators=(',', ':'))
print(f'{len(trades)} trades, {len({n[0] for t in trades for n in t["needs"]})} different items -> {os.path.normpath(out)}')

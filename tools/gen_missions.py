#!/usr/bin/env python3
"""Build data/missions.json: the missions that reward crafting blueprints, with their full
details for the Blueprints view's "Missions" card; and data/contracts.json: every releasable
contract's pay and reputation (title, contractor), for the tracked-contract card.

Run with gen_blueprints.py after each PTU patch (read the new build first: refresh_records.py of the harvestables-changes skill):
    python3 -I tools/gen_missions.py "<SCFORGE Data>/game_data/PTU/records" "<SCFORGE Data>/game_data/PTU/global.ini"

How a mission is put together in the game data:
  ContractGenerator (records/contracts/contractgenerator/**)
    handler (ContractGeneratorHandler_*): contractor name, Illegal flag, where it's offered,
             the organisation (MissionProperty extendedTextToken="Contractor")
      contract (CareerContract / Contract): Title / Description, time, difficulty, rewards
               (BlueprintRewards blueprintPool=… chance=…), prerequisites (chain, rank)
  Text: a localisation key, often "~mission(Contractor|<Tag>)": the organisation's own text for
  that tag (records/missiondata/pu_organizations/*.xml, MissionStringVariant), whose tag name
  is in records/tagdatabase. Runtime values (~mission(Location|Address) ...) are kept as
  [LOCATION]-style tokens.
  aUEC: ContractResult_CalculatedReward is the formula in contract_rewards/CONTRACT_REWARDS.md
  (uecCurve from gamemode/sc_default.xml, weights from contractdifficultyprofiles). Hauling pays
  by route at runtime, so it's marked "route".

Output: {"missions": [...], "pool_notes": {pool: note}} — missions with the same title from the
same contractor are one entry ("variants").
"""
import glob, json, math, os, re, sys
import xml.etree.ElementTree as ET

records, ini = sys.argv[1], sys.argv[2]
out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'data', 'missions.json')
R = lambda *p: os.path.join(records, *p)

# ---------------------------------------------------------------- localisation
loc = {}
with open(ini, encoding='utf-8-sig', errors='replace') as fh:
    for line in fh:
        k, sep, v = line.rstrip('\r\n').partition('=')
        if sep:
            loc[k.split(',')[0].lower()] = v

def L(key):
    if not key or not key.startswith('@'):
        return None
    v = loc.get(key[1:].lower())
    return v if v and v.strip() and not v.startswith('@') and 'PLACEHOLDER' not in v.upper() else None

def ref_of(path):
    with open(path, errors='replace') as fh:
        m = re.search(r'__ref="([0-9a-f-]+)"', fh.read(6000))
    return m.group(1) if m else None

# ---------------------------------------------------------------- tags, organisations, places
tag_name = {}   # name -> uuid
for m in re.finditer(r'<Tag\.[0-9a-f-]+ [^>]*tagName="([^"]+)"[^>]*__ref="([0-9a-f-]+)"', open(R('tagdatabase', 'tagdatabase.tagdatabase.xml'), errors='replace').read()):
    tag_name.setdefault(m.group(1).lower(), m.group(2))

orgs = {}       # org uuid -> {tag uuid: string key}
for f in glob.glob(R('missiondata', 'pu_organizations', '*.xml')):
    s = open(f, errors='replace').read()
    u = ref_of(f)
    orgs[u] = {m.group(1): m.group(2) for m in re.finditer(r'<MissionStringVariant tag="([0-9a-f-]+)" string="([^"]+)"', s)}

LOCALITY = {'stanton': 'Stanton', 'stanton1': 'Hurston', 'stanton2': 'Crusader', 'stanton3': 'ArcCorp', 'stanton4': 'microTech',
            'pyro': 'Pyro', 'pyro1': 'Pyro I', 'pyro2': 'Monox', 'pyro3': 'Bloom', 'pyro5': 'Pyro V', 'pyro6': 'Terminus', 'nyx': 'Nyx',
            'pyroandnyx': 'Pyro, Nyx', 'stantonandnyx': 'Stanton, Nyx', 'stantonandpyro': 'Stanton, Pyro', 'stantonpyronyx': 'Stanton, Pyro, Nyx'}
SYSTEM_OF = lambda name: 'Stanton' if name.startswith('stanton') else 'Pyro' if name.startswith('pyro') else 'Nyx' if name.startswith('nyx') else None
places = {}     # locality / location uuid -> (system set, place name)
for f in glob.glob(R('missiondata', 'pu_missionlocality', '**', '*.xml'), recursive=True):
    n = os.path.relpath(f, R('missiondata', 'pu_missionlocality'))[:-4].lower().replace(os.sep, '/')
    if n.startswith('pyro_regions/'):
        n = 'pyro region ' + n.split('/')[-1].replace('region', '').upper()
    systems = {s for s in ('Stanton', 'Pyro', 'Nyx') if s.lower() in n} or {SYSTEM_OF(n)} - {None}
    places[ref_of(f)] = (systems, LOCALITY.get(n, n[0].upper() + n[1:]))

# star map objects (ContractPrerequisite_Location): system from the folder, name from the record
for f in glob.glob(R('starmap', '**', '*.xml'), recursive=True):
    rel = os.path.relpath(f, R('starmap')).lower()
    sysname = next((s for s in ('Stanton', 'Pyro', 'Nyx') if s.lower() in rel), None)
    with open(f, errors='replace') as fh:
        head = fh.read(6000)
    m = re.search(r'__ref="([0-9a-f-]+)"', head)
    n = re.search(r' name="([^"]+)"', head)
    if m and m.group(1) not in places:
        nm = re.sub(r' System$', '', (L(n.group(1)) if n else None) or (sysname or ''))
        places[m.group(1)] = ({sysname} if sysname else set(), nm)

standing = {}   # reputation standing uuid -> display name
rank_order = {}  # display name -> lowest minReputation (to list ranks lowest first)
for f in glob.glob(R('reputation', 'standings', '**', '*.xml'), recursive=True):
    s = open(f, errors='replace').read(3000)
    m = re.search(r'displayName="([^"]+)"', s)
    standing[ref_of(f)] = (L(m.group(1)) if m else None) or ''
    r = re.search(r'minReputation="([-0-9.]+)"', s)
    rank_order[standing[ref_of(f)]] = min(rank_order.get(standing[ref_of(f)], 1e12), float(r.group(1)) if r else 0)

pools = {}      # pool uuid -> "folder/name" (as data/blueprints.tsv sources)
for f in glob.glob(R('crafting', 'blueprintrewards', '**', '*.xml'), recursive=True):
    pools[ref_of(f)] = os.path.relpath(f, R('crafting', 'blueprintrewards'))[:-4]

weights = {}    # difficulty profile uuid -> weights
for f in glob.glob(R('contracts', 'contractdifficultyprofiles', '*.xml')):
    s = open(f, errors='replace').read(1500)
    w = {k: float(v) for k, v in re.findall(r'(\w+)Weight="([0-9.]+)"', s)}
    weights[ref_of(f)] = w
curve = re.search(r'<uecCurve i="([-0-9.]+)" k="([-0-9.]+)" m="([-0-9.]+)"', open(R('gamemode', 'sc_default.xml'), errors='replace').read())
CI, CK, CM = (float(x) for x in curve.groups())

def reward(c):
    """aUEC for a CalculatedReward contract (CONTRACT_REWARDS.md), None if not calculable."""
    res = c.find('contractResults')
    d = res.find('difficulty/ContractDifficulty') if res is not None else None
    if d is None:
        return None
    w = weights.get(d.get('difficultyProfile'))
    if not w:
        return None
    lvl = lambda v: int(re.search(r'(\d+)$', v or '0').group(1)) if re.search(r'(\d+)$', v or '') else 0
    D = (lvl(d.get('mechanicalSkill')) * w.get('mechanicalSkill', 0) + lvl(d.get('mentalLoad')) * w.get('mentalLoad', 0)
         + lvl(d.get('riskOfLoss')) * w.get('riskOfLoss', 0) + lvl(d.get('gameKnowledge')) * w.get('gameKnowledge', 0))
    raw = CI * math.exp((D - CM) * CK) * float(res.get('timeToComplete') or 0) / 60.0
    return int((round(raw) + 125) // 250) * 250

# ---------------------------------------------------------------- text
TOKENS = {'location': 'LOCATION', 'destination': 'DESTINATION', 'item': 'ITEM', 'reputationrank': 'RANK', 'cargogradetoken': 'GRADE',
          'contractor': 'CONTRACTOR', 'target': 'TARGET', 'ship': 'SHIP', 'missionmaxscusize': 'SCU SIZE', 'totalscu': 'SCU'}

def tokens(text):
    """Game markup -> plain text with [TOKENS] for runtime values and **emphasis**."""
    def tok(m):
        first = m.group(1).split('|')[0].strip()
        return '[' + TOKENS.get(first.lower(), re.sub(r'(?<!^)(?=[A-Z])', ' ', first).upper()) + ']'
    t = text.replace('\\n', '\n')
    t = re.sub(r'~mission\(([^)]*)\)', tok, t)
    t = re.sub(r'<EM\d>(.*?)</EM\d>', lambda m: m.group(1) if re.fullmatch(r'\s*\[[^\]]+\]\s*', m.group(1)) else '**' + m.group(1).strip() + '**', t, flags=re.S)
    t = re.sub(r'</?[A-Za-z0-9]+>', '', t)
    t = re.sub(r'[ \t]+\n', '\n', t)
    return re.sub(r'\n{3,}', '\n\n', t).strip()

def text(key, org_ids):
    """A string param resolved to its words, through the organisation when it says so."""
    v = L(key)
    if v is None:
        return None
    m = re.fullmatch(r'\s*~mission\(Contractor\|(\w+)\)\s*', v)
    if m:
        tu = tag_name.get(m.group(1).lower())
        for o in org_ids:
            s = orgs.get(o, {}).get(tu)
            if s and L(s):
                return tokens(L(s))
        return None
    return tokens(v)

# ---------------------------------------------------------------- mission type
KIND = [('haul', 'Hauling'), ('delivery', 'Delivery'), ('courier', 'Delivery'), ('blackbox', 'Recovery'), ('recover', 'Recovery'),
        ('salvage', 'Salvage'), ('mining', 'Mining'), ('bounty', 'Bounty hunting'), ('eliminat', 'Combat'), ('defend', 'Defence'),
        ('escort', 'Escort'), ('hijack', 'Recovery'), ('mercenary', 'Mercenary'), ('investigat', 'Investigation'), ('repair', 'Maintenance'),
        ('collector', 'Collection'), ('wikelo', 'Collection'), ('vaughn', 'Combat'), ('incursion', 'Combat'), ('strike', 'Combat')]

def kind(*names):
    s = ' '.join(n.lower() for n in names if n)
    return next((k for w, k in KIND if w in s), 'Mission')

# ---------------------------------------------------------------- contracts
def strings(e):
    return {p.get('param'): p.get('value') for p in e.findall('.//stringParamOverrides/ContractStringParam')} if e is not None else {}

def org_refs(e):
    out = []
    for mp in e.iter('MissionProperty'):
        if mp.get('extendedTextToken') == 'Contractor':
            out += [r.get('value') for r in mp.iter('Reference')]
    return out

def prereqs(e, tag):
    return [p for p in e.iter(tag)]

# reputation amounts and faction names (LegacyReputation)
rep_amount, faction_name = {}, {}
for f in glob.glob(R('reputation', 'rewards', '**', '*.xml'), recursive=True):
    s = open(f, errors='replace').read(2000)
    m = re.search(r'reputationAmount="(-?[0-9.]+)"', s)
    if m:
        rep_amount[ref_of(f)] = int(float(m.group(1)))
for f in glob.glob(R('factions', '**', '*.xml'), recursive=True):
    s = open(f, errors='replace').read(4000)
    m = re.search(r'displayName="([^"]+)"', s)
    if m and L(m.group(1)):
        faction_name[ref_of(f)] = L(m.group(1))

# difficulty wording: "Moments_of_concentration_required_4" -> (4, "Moments of concentration required")
def rating(v):
    m = re.match(r'(.*)_(\d)$', v or '')
    return (int(m.group(2)), m.group(1).replace('_', ' ')) if m else (0, '')

# enemy ship tags: what each tag says about a spawned ship
SKILL = {'VeryEasy': 'very easy', 'Easy': 'easy', 'Medium': 'medium', 'Hard': 'hard', 'VeryHard': 'very hard', 'Super': 'elite'}
ROLE = {'Fighter': 'fighters', 'Bomber': 'bombers', 'Bombers': 'bombers', 'CombatShip': 'combat ships', 'LargeCombatShip': 'large combat ships',
        'Gun_Boat': 'gunships', 'Large': 'large ships'}
SIDE = {'Criminal': 'criminal', 'Civilians': 'civilian', 'Legal': 'lawful', 'Ilegal': 'outlaw', 'Vanduul': 'Vanduul', 'XenoThreat': 'XenoThreat',
        'CitizensForProsperity': 'Citizens for Prosperity', 'Ninetails': 'Nine Tails', 'HeadHunters': 'Headhunters', 'Headhunters': 'Headhunters',
        'PrivateSecurity': 'private security', 'UEE': 'UEE', 'UEENavy': 'UEE Navy', 'UEE Navy': 'UEE Navy', 'Advocacy': 'Advocacy'}
CONTROL = re.compile(r'^(ArriveViaQT|Target|Targets|Bounty|Mixed|LowValue|MediumValue|HighValue|Full Cargo|Half Cargo|Minimal Cargo|Scraps Cargo|'
                     r'HumanPilot\d+|IgnoreHostility|EnableInteractions|General|PoweredOff|EngineOff|IgnoreCrimes|PU_.*|ItemPortsUnlocked|EmptyCrew|'
                     r'Primary|Unmanned|LandingGearDeployed|Hull[A-Z]|Refuel.*|Special_Archetype|CombatRaiting\d|DisablePowerInteractions|'
                     r'AvailableToSalvage|Defenders|DefendShip|Distortion|Escort|Allies|Ambush.*|.*_BP|Salvage.*)$')
PROTECT = re.compile(r'defend|escort|recipient|allies|protect', re.I)
OBJECTIVE = re.compile(r'salvage|heist|target', re.I)

def ship_desc(tag_ids):
    names = [tag_names.get(u, '') for u in tag_ids]
    skill = next((SKILL[n] for n in names if n in SKILL), None)
    role = next((ROLE[n] for n in names if n in ROLE), None)
    side = next((SIDE[n] for n in names if n in SIDE), None)
    models = []
    for n in names:
        if n and n not in SKILL and n not in ROLE and n not in SIDE and not CONTROL.match(n):
            w = re.sub(r'(?<=[a-z])(?=[A-Z])', ' ', n.replace('_', ' '))
            if w not in models:
                models.append(w)
    words = ' '.join(w for w in [side, ', '.join(models) if models else (role or 'ships')] if w)
    return words[0].upper() + words[1:] + (f' ({skill} pilots)' if skill else ''), 'DefendShip' in names

def enemies(*elems):
    """Ship spawn groups: [{name, side: hostile|protect|objective, options: [{min, max, what}]}]."""
    out = []
    for e in elems:
        if e is None:
            continue
        for g in e.iter('SpawnDescription_ShipGroup'):
            opts, defend = [], False
            for sh in g.iter('SpawnDescription_Ship'):
                t = sh.find('tags/tags')
                what, d = ship_desc([r.get('value') for r in (t.iter('Reference') if t is not None else [])])
                defend |= d
                n = int(sh.get('concurrentAmount') or 1)
                o = next((o for o in opts if o['what'] == what), None)
                if o:
                    o['min'], o['max'] = min(o['min'], n), max(o['max'], n)
                else:
                    opts.append({'min': n, 'max': n, 'what': what})
            name = g.get('Name') or 'Ships'
            side = 'protect' if defend or PROTECT.search(name) else 'objective' if OBJECTIVE.search(name) else 'hostile'
            name = re.sub(r'(?<=[a-z])(?=[A-Z0-9])', ' ', re.sub(r'_BP$', '', name)).replace('  ', ' ').strip()
            name = re.sub(r'Wave 0?(\d)', r'wave \1', name).replace('Escort Reinforcements', 'Reinforcements')
            name = {'Defend Location Wrapper Enemy Ships': 'Attackers', 'Ships': 'Other ships', 'Enemy Ships': 'Enemies'}.get(name, name)
            name = name[0].upper() + name[1:]
            if opts and not any(x['name'] == name for x in out):
                out.append({'name': name, 'side': side, 'options': opts})
    return out

tag_names = {u: n for n, u in tag_name.items()}
tag_names.update({m.group(2): m.group(1) for m in re.finditer(r'<Tag\.[0-9a-f-]+ [^>]*tagName="([^"]+)"[^>]*__ref="([0-9a-f-]+)"',
                  open(R('tagdatabase', 'tagdatabase.tagdatabase.xml'), errors='replace').read())})

# sharing: the contract template's canBeShared, overridden by a CanBeShared param
shareable_t = {}
for f in glob.glob(R('contracts', 'contracttemplates', '**', '*.xml'), recursive=True):
    s = open(f, errors='replace').read(4000)
    m = re.search(r'canBeShared="([01])"', s)
    if m:
        shareable_t[ref_of(f)] = m.group(1) == '1'

light = []      # every releasable contract: title, contractor, pay, route, reputation
requires = {}   # completion tag -> [(title, contractor, debugName)] of releasable missions that need it
entries = []
for f in sorted(glob.glob(R('contracts', 'contractgenerator', '**', '*.xml'), recursive=True)):
    s = open(f, errors='replace').read()
    root = ET.fromstring(s)
    gen = os.path.relpath(f, R('contracts', 'contractgenerator'))[:-4]
    for h in root.iter():
        if not h.tag.startswith('ContractGeneratorHandler') or h.get('notForRelease') == '1':
            continue
        hp = h.find('contractParams')
        hstr = strings(hp)
        illegal = any(b.get('param') == 'Illegal' and b.get('value') == '1' for b in (hp.iter('ContractBoolParam') if hp is not None else []))
        horgs = org_refs(hp) if hp is not None else []
        hplaces = [p.get('localityAvailable') or p.get('locationAvailable') for p in h.findall('defaultAvailability/prerequisites/*')]
        cs = h.find('contracts')
        for c in (list(cs) if cs is not None else []):
            if c.get('notForRelease') == '1' or c.find('contractResults') is None:
                continue
            bps = [(pools.get(b.get('blueprintPool')), float(b.get('chance') or 1)) for b in c.iter('BlueprintRewards')]
            bps = [(p, ch) for p, ch in bps if p]
            cstr = {**hstr, **strings(c.find('paramOverrides'))}
            corgs = org_refs(c.find('paramOverrides')) if c.find('paramOverrides') is not None else []
            o = corgs or horgs
            title = text(cstr.get('Title'), o)
            # every releasable mission: which completion tags it needs (for "Opens up")
            for q in c.iter('requiredCompletedContractTags'):
                for x in q.iter():
                    u = x.get('value') or x.get('tag')
                    if u and title:
                        requires.setdefault(u, []).append((title, L(cstr.get('Contractor')) or '', c.get('debugName') or ''))
            # every releasable contract: its pay and reputation, for the tracked-contract card
            # (data/contracts.json; the blueprint missions get their full card below)
            if title:
                res0 = c.find('contractResults')
                route0 = 'haul' in gen.lower() or 'haul' in (c.get('debugName') or '').lower()
                pay0 = None if route0 else (reward(c) if res0.find('.//ContractResult_CalculatedReward') is not None else None)
                reps0 = [(faction_name.get(a.get('factionReputation'), ''), rep_amount.get(a.get('reward')))
                         for a in res0.iter('contractResultReputationAmounts') if rep_amount.get(a.get('reward')) is not None]
                light.append(dict(title=title, contractor=L(cstr.get('Contractor')) or '', pay=pay0, route=route0, reps=reps0))
            if not bps:
                continue
            brief = text(cstr.get('Description'), o)
            contractor = L(cstr.get('Contractor')) or ''
            if not title:
                continue
            pre = c.find('additionalPrerequisites')
            # where it's offered: the handler's default, the contract's own, and each sub-contract's
            # (sub-contracts are the same mission offered in other regions)
            subs = [p for sc in c.findall('subContracts/SubContract') for p in sc.findall('additionalPrerequisites/*')]
            pl = hplaces + [p.get('localityAvailable') or p.get('locationAvailable') for p in (list(pre) if pre is not None else []) + subs
                            if p.get('localityAvailable') or p.get('locationAvailable')]
            systems, where = set(), []
            for u in pl:
                if u in places:
                    systems |= places[u][0]
                    if places[u][1] not in where:
                        where.append(places[u][1])
            chain = None
            ranks = []
            # career boards: a CareerContract carries its rank band as attributes (minStanding..maxStanding)
            def rank_of(uuid, fac):
                r = standing.get(uuid)
                if not r:
                    return None
                fn = faction_name.get(fac) or ''
                return f"{r} ({fn})" if fn and fn.lower() != contractor.lower() else r
            if c.get('minStanding') and rank_of(c.get('minStanding'), h.get('factionReputation')):
                ranks.append(rank_of(c.get('minStanding'), h.get('factionReputation')))
            # rank / chain / crime rules: the contract's own defaultAvailability (or the handler's)
            # (rank + completed-contract chain; its crime-stat cap is generic) plus additionalPrerequisites —
            # hauling and Battaglia boards gate rank / the intro there
            da0 = c.find('defaultAvailability') if c.find('defaultAvailability') is not None else h.find('defaultAvailability')
            allpre = [q for q in (list(da0.find('prerequisites')) if da0 is not None and da0.find('prerequisites') is not None else [])
                      if q.get('__polymorphicType', '').endswith(('_Reputation', '_CompletedContractTags'))] + (list(pre) if pre is not None else [])
            if allpre:
                for p in allpre:
                    t = p.get('__polymorphicType', '')
                    if t.endswith('CompletedContractTags'):
                        if p.find('requiredCompletedContractTags') is not None and len(list(p.find('requiredCompletedContractTags'))):
                            chain = 'follow-up'
                        elif p.find('excludedCompletedContractTags') is not None and chain is None:
                            chain = 'once'
                    elif t.endswith('_Reputation') and p.get('exclude') != '1':
                        r = rank_of(p.get('minStanding'), p.get('factionReputation'))
                        if r and r not in ranks:
                            ranks.append(r)
                    elif t.endswith('_CrimeStat'):
                        ranks.append('crime stat limit')
            res = c.find('contractResults')
            route = 'haul' in gen.lower() or 'haul' in (c.get('debugName') or '').lower()
            aUEC = None if route else (reward(c) if res.find('.//ContractResult_CalculatedReward') is not None else None)
            da = c.find('defaultAvailability') if c.find('defaultAvailability') is not None else h.find('defaultAvailability')
            bools = {b.get('param'): b.get('value') == '1' for e2 in (hp, c.find('paramOverrides')) if e2 is not None for b in e2.iter('ContractBoolParam')}
            share = bools.get('CanBeShared', shareable_t.get(c.get('template')))
            reps = [(faction_name.get(a.get('factionReputation'), ''), rep_amount.get(a.get('reward')))
                    for a in res.iter('contractResultReputationAmounts') if rep_amount.get(a.get('reward')) is not None]
            items = [(i.get('entityClass'), int(float(i.get('amount') or 1)), False) for i in res.iter('ContractResult_Item')]
            for w in res.iter('ContractResult_ItemsWeighting'):
                items += [(a.get('entityClass'), int(float(a.get('amountToAward') or 1)), True) for a in w.iter('ItemAwardEntityClass')]
            d = res.find('difficulty/ContractDifficulty')
            diff = {k: rating(d.get(k)) for k in ('mechanicalSkill', 'mentalLoad', 'riskOfLoss', 'gameKnowledge')} if d is not None else {}
            # one overall difficulty: the game's own combination (the reward formula's weighted sum),
            # divided by the profile's total weight so pay-boost profiles don't read as harder (1..7)
            wts = weights.get(d.get('difficultyProfile')) if d is not None else None
            score = (sum(diff[k][0] * wts.get(k, 0) for k in diff) / sum(wts.get(k, 0) for k in diff)) if wts and diff and sum(wts.get(k, 0) for k in diff) else None
            entries.append(dict(gen=gen, debug=c.get('debugName') or '', title=title, contractor=contractor, brief=brief or '',
                                illegal=illegal, systems=sorted(systems), where=where, chain=chain, ranks=ranks,
                                kind=kind(gen, h.get('debugName'), c.get('debugName')), minutes=float(res.get('timeToComplete') or 0),
                                reward=aUEC, route=route, pools=bps, share=share, buyin=int(float(res.get('contractBuyInAmount') or 0)),
                                reps=reps, items=items, diff=diff, score=score, enemies=enemies(hp, c),
                                tags=[t.get('tag') for t in res.iter('ContractResult_CompletionTag')]))

# ---------------------------------------------------------------- item names (entity records)
want = {i[0] for e in entries for i in e['items']}
item_name = {}
for f in glob.glob(R('entities', '**', '*.xml'), recursive=True):
    with open(f, errors='replace') as fh:
        head = fh.read(6000)
    m = re.search(r'__ref="([0-9a-f-]+)"', head)
    if m and m.group(1) in want:
        n = re.search(r' Name="(@[^"]+)"', open(f, errors='replace').read())
        item_name[m.group(1)] = (L(n.group(1)) if n else None) or os.path.basename(f)[:-4].replace('_', ' ')

# ---------------------------------------------------------------- group variants
def rank_key(r):
    # the contractor's own ladder first, then other factions' (e.g. Mercenary Guild); low to high in each
    return (' (' in r, rank_order.get(r.split(' (')[0], 0))

TIERS = [('VeryEasy', 'Very easy'), ('VeryHard', 'Very hard'), ('Easy', 'Easy'), ('Medium', 'Medium'), ('Hard', 'Hard'), ('Super', 'Super')]
def tier_of(debug):
    for word, label in TIERS:
        if re.search(rf'(^|_){word}(_|$)', debug):
            return label
    return None

groups = {}
for e in entries:
    rk = tuple(sorted(e['ranks'], key=rank_key))
    k = (e['gen'], e['title'], e['contractor'], rk)
    g = groups.setdefault(k, dict(id=f"{e['gen']}#{e['title']}" + (f"#{'+'.join(rk)}" if rk else ''), title=e['title'], contractor=e['contractor'], kind=e['kind'],
                                  illegal=e['illegal'], briefs=[], systems=set(), where=[], chain=set(), ranks=[], rewards=[],
                                  route=False, minutes=[], pools={}, variants=0, share=set(), buyin=0, reps={}, items={},
                                  diff={}, scores=[], enemies=[], unlocks={}, unlock_count=set(), debugs=set(), tiers=[]))
    g['variants'] += 1
    if e['brief'] and e['brief'] not in g['briefs']:
        g['briefs'].append(e['brief'])
    g['systems'] |= set(e['systems'])
    g['where'] += [w for w in e['where'] if w not in g['where']]
    if e['chain']:
        g['chain'].add(e['chain'])
    for r in e['ranks']:
        if r not in g['ranks']:
            g['ranks'].append(r)
    g['ranks'].sort(key=rank_key)
    t = tier_of(e['debug'])
    if t and t not in g['tiers']:
        g['tiers'].append(t)
    if e['reward'] is not None:
        g['rewards'].append(e['reward'])
    g['route'] |= e['route']
    g['minutes'].append(e['minutes'])
    for p, ch in e['pools']:
        g['pools'][p] = max(ch, g['pools'].get(p, 0))
    if e['share'] is not None:
        g['share'].add(e['share'])
    g['buyin'] = max(g['buyin'], e['buyin'])
    g['debugs'].add(e['debug'])
    for fac, amt in e['reps']:
        lo, hi = g['reps'].get(fac, (amt, amt))
        g['reps'][fac] = (min(lo, amt), max(hi, amt))
    for u, n, choice in e['items']:
        nm = item_name.get(u)
        if nm:
            k2 = (nm, choice)
            g['items'][k2] = max(n, g['items'].get(k2, 0))
    if e['score'] is not None:
        g['scores'].append(e['score'])
    for k2, (lvl, words) in e['diff'].items():
        if lvl > g['diff'].get(k2, (0, ''))[0]:
            g['diff'][k2] = (lvl, words)
    for grp in e['enemies']:
        old = next((x for x in g['enemies'] if x['name'] == grp['name']), None)
        if old is None:
            g['enemies'].append(grp)
        else:
            for o in grp['options']:
                if not any(x['what'] == o['what'] for x in old['options']):
                    old['options'].append(o)
    for t in e['tags']:
        for (ti, co, dbg) in requires.get(t, []):
            g['unlock_count'].add(dbg)
            g['unlocks'][(ti, co)] = g['unlocks'].get((ti, co), 0) + 1
split = {}
for (gen_, ti, co, rk) in groups:
    split[(gen_, ti, co)] = split.get((gen_, ti, co), 0) + 1
ORDER = ['Very easy', 'Easy', 'Medium', 'Hard', 'Very hard', 'Super']
for (gen_, ti, co, rk), g in groups.items():
    tiers = sorted(g.pop('tiers'), key=ORDER.index)
    g['tier'] = ('Any' if tiers == ORDER else ' / '.join(tiers)) if split[(gen_, ti, co)] > 1 and tiers else None
missions = []
for g in groups.values():
    rw = g.pop('rewards')
    mins = g.pop('minutes')
    debugs = g.pop('debugs')
    sh = g.pop('share')
    g['shareable'] = (True if sh == {True} else False if sh == {False} else None)  # None: varies or unknown
    unl = {k: v for k, v in g.pop('unlocks').items() if not (k[0] == g['title'] and k[1] == g['contractor'])}
    count = len(g.pop('unlock_count') - debugs)
    g.update(reputation=[{'faction': f, 'min': lo, 'max': hi} for f, (lo, hi) in g.pop('reps').items()],
             items=[{'name': n, 'amount': a, 'choice': ch} for (n, ch), a in g.pop('items').items()],
             difficulty={k: {'level': lv, 'words': w} for k, (lv, w) in g['diff'].items()},
             difficulty_min=round(min(g['scores']), 2) if g['scores'] else None,
             difficulty_max=round(max(g.pop('scores')), 2) if g['scores'] else None,
             opens=[{'title': t, 'contractor': co, 'count': n} for (t, co), n in sorted(unl.items(), key=lambda x: (-x[1], x[0][0]))][:12],
             opens_total=count)
    g.pop('diff')
    g.update(systems=sorted(g['systems']), chain=('intro' if g['chain'] == {'once'} else 'chain' if 'follow-up' in g['chain'] else None),
             reward_min=min(rw) if rw else None, reward_max=max(rw) if rw else None,
             minutes=round(sum(mins) / len(mins), 1) if mins else None,
             pools=[{'pool': p, 'chance': ch} for p, ch in sorted(g['pools'].items())])
    missions.append(g)
missions.sort(key=lambda m: (m['contractor'], m['title']))

# ---------------------------------------------------------------- every contract's pay (data/contracts.json)
cg = {}
for e in light:
    g = cg.setdefault((e['title'], e['contractor']), dict(title=e['title'], contractor=e['contractor'], pay=[], route=False, reps={}))
    if e['pay'] is not None:
        g['pay'].append(e['pay'])
    g['route'] |= e['route']
    for fac, amt in e['reps']:
        lo, hi = g['reps'].get(fac, (amt, amt))
        g['reps'][fac] = (min(lo, amt), max(hi, amt))
contracts = []
for g in sorted(cg.values(), key=lambda g: (g['contractor'], g['title'])):
    pay = g.pop('pay')
    g.update(reward_min=min(pay) if pay else None, reward_max=max(pay) if pay else None,
             reputation=[{'faction': f, 'min': lo, 'max': hi} for f, (lo, hi) in sorted(g.pop('reps').items())])
    contracts.append(g)
with open(os.path.join(os.path.dirname(os.path.abspath(out)), 'contracts.json'), 'w') as fh:
    json.dump({'contracts': contracts}, fh, separators=(',', ':'), ensure_ascii=False)
print(f'{len(light)} releasable contracts -> {len(contracts)} in contracts.json')

# blueprints from pools that no mission awards
used = {p['pool'] for m in missions for p in m['pools']}
notes = {}
for u, p in pools.items():
    if p in used:
        continue
    fam = p.split('/')[0]
    refd = any(u in open(f, errors='replace').read() for f in glob.glob(R('contracts', 'contractscenarios', '*.xml')))
    notes[p] = ('Event reward: ORS (ROX scenario progress)' if fam == 'ors' or refd else
                'Event reward: XenoThreat (no mission in this build)' if fam.startswith('xenothreat') else
                'Not offered by any mission in this build')

json.dump({'missions': missions, 'pool_notes': notes}, open(out, 'w'), ensure_ascii=False, indent=1)
print(f'{len(entries)} contracts -> {len(missions)} missions; {len(used)} pools from missions, {len(notes)} with a note; '
      f'{sum(1 for m in missions if not m["briefs"])} without a brief -> {out}')

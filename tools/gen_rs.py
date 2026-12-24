#!/usr/bin/env python3
"""Build data/rs.json: the resource signature (RS) a scan shows for each mineable rock, and how many
rocks a cluster can have (the mining card's RS list).

    python3 -I tools/gen_rs.py "<SCFORGE Data>/game_data/PTU/records"

A rock's RS is the 5th value of its entity's radar signatures (SSCSignatureSystemBaseSignatureParams);
a scan shows it times the rocks in the cluster. The cluster sizes come from the clustering preset the
places' harvestable providers give each rock (harvestable/providerpresets -> clusteringpresets): with
probabilityOfClustering % a cluster (its sizes weighted by relativeProbability, each min..max alike),
else a single rock.

Output: {"schema": 1,
         "ship":    {<mineral>: {"rs": 4255, "sizes": [[4, 60], [5, 30], [6, 10]]}},   (size, % chance)
         "vehicle": {"rs": 4000, "groups": {<mineral>: [10, 21]}},                    ROC deposits
         "hand":    {"rs": 3000, "groups": {<mineral>: [10, 25]}}}                    hand deposits
"""
import collections, json, os, re, sys

records = sys.argv[1]
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
out = sys.argv[2] if len(sys.argv) > 2 else os.path.join(here, 'data', 'rs.json')
GUID = r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'

def files(folder):
    for root, _, fs in os.walk(os.path.join(records, folder)):
        for f in fs:
            if f.endswith('.xml'):
                yield f[:-4], open(os.path.join(root, f), encoding='utf-8', errors='replace').read()

def ref(s):
    m = re.search(rf'__ref="({GUID})"', s[:4000])
    return m.group(1) if m else None

# rocks: entity -> (class, RS)
rocks = {}
for name, s in files('entities/mineable'):
    m = re.search(r'<signatures>(.*?)</signatures>', s, re.S)
    v = [float(x) for x in re.findall(r'value="([^"]+)"', m.group(1))] if m else []
    if ref(s) and len(v) > 4 and v[4] > 0:
        rocks[ref(s)] = (name, int(v[4]))
presets = {}
for name, s in files('harvestable/harvestablepresets'):
    m = re.search(rf'entityClass="({GUID})"', s)
    if ref(s) and m and m.group(1) in rocks:
        presets[ref(s)] = rocks[m.group(1)]
clusters = {}
for name, s in files('harvestable/clusteringpresets'):
    p = float(re.search(r'probabilityOfClustering="([^"]+)"', s).group(1))
    sizes = [(float(a), int(b), int(c)) for a, b, c in re.findall(r'relativeProbability="([^"]+)" minSize="(\d+)" maxSize="(\d+)"', s)]
    if ref(s):
        clusters[ref(s)] = (name, p, sizes)

def odds(cluster):
    """{rocks: % chance} for one clustering preset."""
    _, p, sizes = cluster
    chance = collections.Counter()
    if p < 100 or not sizes:
        chance[1] += 100 - min(p, 100) if sizes else 100
    total = sum(w for w, _, _ in sizes)
    for w, lo, hi in sizes:
        for n in range(lo, hi + 1):
            chance[n] += min(p, 100) * w / total / (hi - lo + 1)
    return chance

# which preset each rock gets, counted over the places that spawn it
used = collections.defaultdict(collections.Counter)
for name, s in files('harvestable/providerpresets'):
    for h, c in re.findall(rf'<HarvestableElement harvestable="({GUID})"[^>]*?clustering="({GUID})"', s):
        if h in presets and c in clusters:
            used[presets[h]][c] += 1

def mineral(cls):
    """mineablerock_asteroidcommon_iron -> Iron; mineablerock_fps_hadanite -> Hadanite"""
    return cls.split('_')[-1].capitalize()

ship, vehicle, hand = {}, {}, {}
for (cls, rs), presets_used in sorted(used.items()):
    c = clusters[presets_used.most_common(1)[0][0]]
    ch = odds(c)
    if re.match(r'mineablerock_(asteroid|surface)(common|uncommon|rare|epic|legendary)_', cls):
        sizes = [[n, round(v)] for n, v in sorted(ch.items()) if round(v) > 0]
        ship.setdefault(mineral(cls), {'rs': rs, 'sizes': sizes})
    elif cls.startswith('mineablerock_groundvehicle_'):
        vehicle[mineral(cls)] = [min(ch), max(ch)]
    elif cls.startswith('mineablerock_fps_'):
        hand[mineral(cls)] = [min(ch), max(ch)]

data = {'schema': 1, 'ship': dict(sorted(ship.items())), 'vehicle': {'rs': 4000, 'groups': vehicle}, 'hand': {'rs': 3000, 'groups': hand}}
with open(out, 'w', encoding='utf-8') as fh:
    json.dump(data, fh, ensure_ascii=False, indent=1)
print(f'{len(ship)} ship rocks, {len(vehicle)} ROC and {len(hand)} hand deposits -> {os.path.normpath(out)}')

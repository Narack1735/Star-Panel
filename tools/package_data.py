#!/usr/bin/env python3
"""Make the signed data pack: dist/star-panel-data-2.bin, data/pack.json and latest.json's data2 part.

    python3 -I tools/package_data.py --game "PTU 5.0.205.48001"   the data now comes from this build
    python3 -I tools/package_data.py                              same build (data corrected, or nothing new)
    python3 -I tools/package_data.py --make-key                   once: the signing key

Run the generators first (gen_blueprints, gen_missions, gen_crafting, gen_wikelo, gen_names,
gen_scorg_map, gen_vtol, gen_rides), and this before every build, so the built-in data and the
pack carry the same number. The number goes up only when the data changed.

Star-Panel 0.2.0 and 1.0.0 read an older kind with the whole map page in it: that's made too
(dist/star-panel-data.bin, latest.json's data part) until OLD is set to False.

A data-only update: generators, this, `cargo test --release`, then both .bin files and
latest.json to the site branch. No packages, no new version number.

The private key is ~/.config/star-panel-release/data-signing.key (or $STAR_PANEL_DATA_KEY): never
in the repository. Keep a copy somewhere safe: without it, installed programs accept no more data.
"""
import argparse, gzip, hashlib, json, os, re, subprocess, sys, tempfile

OLD = True   # still make the pack for 0.2.0 and 1.0.0
FORMAT = 2   # as FORMAT in src/datapack.rs
MAGIC = b'SPDATA1\n'
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
data = lambda n: os.path.join(here, 'data', n)
FILES = {n: data(n) for n in ('blueprints.tsv', 'missions.json', 'crafting.json', 'names.tsv', 'rides.tsv', 'vtol.tsv', 'map-data.json',
                              'map-refineries.js', 'scorg_ships.tsv', 'sc-refinery-data.json', 'sc-refinery-prices.json', 'wikelo.json', 'items.json', 'materials.json', 'rs.json', 'contracts.json', 'keybinds.json', 'qt.json', 'ships.json')}
MAP = os.path.join(here, '..', 'harvestables_report', 'harvestable_map.html')
key = os.environ.get('STAR_PANEL_DATA_KEY') or os.path.expanduser('~/.config/star-panel-release/data-signing.key')

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument('--game')
ap.add_argument('--make-key', action='store_true')
a = ap.parse_args()

def save(path, text):
    with open(path + '.tmp', 'wb') as f:
        f.write(text if isinstance(text, bytes) else text.encode())
    os.replace(path + '.tmp', path)

def openssl(*args):
    return subprocess.run(['openssl', *args], check=True, capture_output=True).stdout

def public():
    return openssl('pkey', '-in', key, '-pubout', '-outform', 'DER')[-32:].hex()

if a.make_key:
    if os.path.exists(key) or os.path.exists(data('data-key.pub')):
        sys.exit('there is a key already: a new one would lock out every installed program')
    os.makedirs(os.path.dirname(key), mode=0o700, exist_ok=True)
    os.umask(0o077)
    openssl('genpkey', '-algorithm', 'ed25519', '-out', key)
    os.umask(0o022)
    save(data('data-key.pub'), public() + '\n')
    print(f'private key: {key}\npublic key:  data/data-key.pub')
    sys.exit()

if not os.path.exists(key):
    sys.exit(f'no signing key at {key}')
if public() != open(data('data-key.pub')).read().strip():
    sys.exit('the signing key is not the one built into Star-Panel (data/data-key.pub)')

files = {n: open(p, encoding='utf-8', newline='').read() for n, p in FILES.items()}
digest = hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()
try:
    old = json.load(open(data('pack.json'), encoding='utf-8'))
except FileNotFoundError:
    old = {'pack': 0, 'game': '', 'sha256': ''}
game = a.game or old['game']
if not re.fullmatch(r'(LIVE|PTU|EPTU) \d+(\.\d+)+', game):
    sys.exit('say which game build the data is from: --game "PTU 5.0.205.48001"')
changed = (digest, game) != (old['sha256'], old['game'])
info = {'pack': old['pack'] + changed, 'game': game, 'sha256': digest}

def signed(fmt, files):
    z = gzip.compress(json.dumps({'format': fmt, 'pack': info['pack'], 'game': game, 'files': files}, ensure_ascii=False).encode(), 9, mtime=0)
    with tempfile.TemporaryDirectory() as t:
        m = os.path.join(t, 'm')
        open(m, 'wb').write(MAGIC + z)
        sig = openssl('pkeyutl', '-sign', '-rawin', '-inkey', key, '-in', m)
    assert len(sig) == 64
    return MAGIC + sig + z

os.makedirs(os.path.join(here, 'dist'), exist_ok=True)
pack = signed(FORMAT, files)
save(os.path.join(here, 'dist', 'star-panel-data-2.bin'), pack)
if OLD:
    tool = lambda *a: subprocess.run([sys.executable, '-I', *a], check=True, stdout=subprocess.DEVNULL)
    tool(os.path.join(here, 'tools', 'build_map.py'), MAP)
    with tempfile.TemporaryDirectory() as t:
        tool(os.path.join(here, 'tools', 'gen_resources.py'), os.path.join(t, 'r'))
        old_files = {n: v for n, v in files.items() if n != 'map-data.json'}
        old_files['resources.tsv'] = open(os.path.join(t, 'r'), encoding='utf-8').read()
        old_files['harvestable_map.html'] = open(MAP, encoding='utf-8', newline='').read()
    old_pack = signed(1, old_files)
    save(os.path.join(here, 'dist', 'star-panel-data.bin'), old_pack)
save(data('pack.json'), json.dumps(info, indent=2) + '\n')
lp = os.path.join(here, 'latest.json')
latest = json.load(open(lp, encoding='utf-8'))
latest.pop('data', None)
if OLD:
    latest['data'] = {'pack': info['pack'], 'format': 1, 'game': game, 'size': len(old_pack)}
latest['data2'] = {'pack': info['pack'], 'format': FORMAT, 'game': game, 'size': len(pack)}
save(lp, json.dumps(latest, indent=2, ensure_ascii=False) + '\n')
print(f"data pack {info['pack']} ({game}): {len(pack) / 1e6:.1f} MB, " + ('new' if changed else 'same data as before'))
print('check it with: cargo test --release datapack')

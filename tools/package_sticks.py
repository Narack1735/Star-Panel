#!/usr/bin/env python3
"""Make the signed stick-pictures pack: dist/stick-pictures.bin, data/sticks.json and latest.json's sticks part.

    python3 -I tools/package_sticks.py                       from ../stick-templates/<maker>/*.svg
    python3 -I tools/package_sticks.py --from <folder>       from another folder of maker folders

The pictures are an optional download (the Keybinds page offers it), not part of the program or
the data pack. Each file is made smaller on the way in: the drawing's own copy of the picture
(draw.io's `content`) is left out, keeping only the mark that says the file was made from the
maker's map, and the picture is stored as JPEG. The files in the folder are not changed.

The pack's number goes up only when a picture changed. Publish it like the data pack: the .bin
and latest.json to the site branch.

The file: MAGIC, a 64-byte Ed25519 signature of (MAGIC + the rest), then gzipped JSON
{"format", "pack", "files": {"<maker>/<name>.svg": text}}. Signed with the data key
(tools/package_data.py); src/stick_pack.rs reads it.
"""
import argparse, base64, glob, gzip, hashlib, io, json, os, re, subprocess, sys, tempfile

from PIL import Image

FORMAT = 1  # as FORMAT in src/stick_pack.rs
MAGIC = b'SPSTICK1\n'
QUALITY = 85
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
data = lambda n: os.path.join(here, 'data', n)
key = os.environ.get('STAR_PANEL_DATA_KEY') or os.path.expanduser('~/.config/star-panel-release/data-signing.key')
MARK = 'content="&lt;mxfile host=&quot;Star-Panel&quot; type=&quot;device&quot;&gt;&lt;/mxfile&gt;"'

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument('--from', dest='src', default=os.path.join(here, '..', 'stick-templates'))
a = ap.parse_args()


def save(path, text):
    with open(path + '.tmp', 'wb') as f:
        f.write(text if isinstance(text, bytes) else text.encode())
    os.replace(path + '.tmp', path)


def openssl(*args):
    return subprocess.run(['openssl', *args], check=True, capture_output=True).stdout


def jpeg(m):
    im = Image.open(io.BytesIO(base64.b64decode(m.group(1))))
    if im.mode in ('RGBA', 'LA', 'P'):
        im = im.convert('RGBA')
        back = Image.new('RGB', im.size, 'white')
        back.paste(im, mask=im.getchannel('A'))
        im = back
    out = io.BytesIO()
    im.convert('RGB').save(out, 'JPEG', quality=QUALITY, optimize=True, progressive=True)
    return 'data:image/jpeg;base64,' + base64.b64encode(out.getvalue()).decode()


def smaller(svg):
    c = re.search(r'\scontent="([^"]*)"', svg)
    made = c and ('host=&quot;Star-Panel&quot;' in c.group(1))
    if c:
        svg = svg[:c.start()] + (' ' + MARK if made else '') + svg[c.end():]
    return re.sub(r'data:image/png;base64,([A-Za-z0-9+/=]+)', jpeg, svg)


if not os.path.exists(key):
    sys.exit(f'no signing key at {key}')
if openssl('pkey', '-in', key, '-pubout', '-outform', 'DER')[-32:].hex() != open(data('data-key.pub')).read().strip():
    sys.exit('the signing key is not the one built into Star-Panel (data/data-key.pub)')

files = {}
for f in sorted(glob.glob(os.path.join(a.src, '*', '*.svg'))):
    maker = os.path.basename(os.path.dirname(f))
    if not re.fullmatch(r'[a-z0-9]+', maker):
        continue
    files[f'{maker}/{os.path.basename(f)}'] = smaller(open(f, encoding='utf-8').read())
if not files:
    sys.exit(f'no pictures in {a.src}/<maker>/')

digest = hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()
try:
    old = json.load(open(data('sticks.json'), encoding='utf-8'))
except FileNotFoundError:
    old = {'pack': 0, 'sha256': ''}
info = {'pack': old['pack'] + (digest != old['sha256']), 'count': len(files), 'sha256': digest}

z = gzip.compress(json.dumps({'format': FORMAT, 'pack': info['pack'], 'files': files}, ensure_ascii=False).encode(), 9, mtime=0)
with tempfile.TemporaryDirectory() as t:
    m = os.path.join(t, 'm')
    open(m, 'wb').write(MAGIC + z)
    sig = openssl('pkeyutl', '-sign', '-rawin', '-inkey', key, '-in', m)
assert len(sig) == 64
pack = MAGIC + sig + z

os.makedirs(os.path.join(here, 'dist'), exist_ok=True)
save(os.path.join(here, 'dist', 'stick-pictures.bin'), pack)
save(data('sticks.json'), json.dumps(info, indent=2) + '\n')
lp = os.path.join(here, 'latest.json')
latest = json.load(open(lp, encoding='utf-8'))
latest['sticks'] = {'pack': info['pack'], 'format': FORMAT, 'count': len(files), 'size': len(pack)}
save(lp, json.dumps(latest, indent=2, ensure_ascii=False) + '\n')
makers = sorted({n.split('/')[0] for n in files})
print(f"stick pictures {info['pack']}: {len(files)} pictures ({', '.join(makers)}), {len(pack) / 1e6:.1f} MB, "
      + ('new' if digest != old['sha256'] else 'same as before'))

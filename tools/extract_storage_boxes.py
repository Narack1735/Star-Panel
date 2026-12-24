#!/usr/bin/env python3
"""Export the Storage page's pictures: each material's 8 SCU commodity box with its commodity symbol
on the plain side (data/materials.json, from tools/gen_materials.py), for the renderer.

    python3 -I tools/extract_storage_boxes.py [--out DIR] [--redo]
    python3 -I tools/render_wikelo_rewards.py --rewards "<SCFORGE Data>/storage_boxes" \\
        --out "<SCFORGE Data>/storage_renders" --app --app-dir storage

Each box is exported once with StarBreaker; each material gets a symbol PNG: the game's own
(UI/SharedAssets/commodityLogos/Inv_Icon_<name>), else its kind's logo in white with a short name in
the corner, as the game's symbols have ("Agr"). <out>/manifest.json lists one picture per material
(id = its "picture" key), with "decal" (the symbol) and "turn" (-20: the box turned to show it), which
tools/render_wikelo_rewards.py passes to Blender.
"""
import argparse, glob, json, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
SCDATA = os.path.normpath(os.path.join(HERE, '..', '..'))
INSTALL = os.path.expanduser('~/Games/star-citizen/drive_c/Program Files/Roberts Space Industries/StarCitizen')
ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
ap.add_argument('--out', default=os.path.join(SCDATA, 'storage_boxes'))
ap.add_argument('--p4k', default=os.environ.get('SC_DATA_P4K') or os.path.join(INSTALL, 'LIVE', 'Data.p4k'))
ap.add_argument('--redo', action='store_true')
ap.add_argument('--starbreaker', default=os.path.join(SCDATA, '.starbreaker', '0.4.0', 'squashfs-root', 'usr', 'bin', 'starbreaker-cli'))
a = ap.parse_args()
sb = a.starbreaker
if not os.path.exists(sb):
    sys.exit(f'no StarBreaker command line at {sb} (run tools/extract_craft_items.py once to unpack it)')
env = dict(os.environ, SC_DATA_P4K=a.p4k)
mats = json.load(open(os.path.join(HERE, '..', 'data', 'materials.json'), encoding='utf-8'))['materials']
os.makedirs(os.path.join(a.out, 'symbols'), exist_ok=True)

from PIL import Image, ImageDraw, ImageFont

def decoded(name):
    """A game logo as PNG (decoded once)."""
    png = os.path.join(a.out, 'symbols', f'{name}.png')
    if not os.path.exists(png):
        subprocess.run([sb, 'dds', 'decode', f'Data/UI/SharedAssets/commodityLogos/{name}.dds', png], env=env, capture_output=True)
    return png if os.path.exists(png) else None

def short(name):
    """The game's style of short name: the first letter, then the next two consonants ("Gld", "Cpr")."""
    word = re.sub(r'[^A-Za-z]', '', name.split(' (')[0])
    rest = [c for c in word[1:] if c.lower() not in 'aeiou'] or list(word[1:])
    return (word[0].upper() + ''.join(rest[:2]).lower())[:3]

FONT = next((f for f in ('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf',) if os.path.exists(f)), None)

def symbol(name, info):
    """The symbol PNG for a material: the game's own, else its kind's logo in white with a short name."""
    if info['symbol'].startswith('Inv_Icon'):
        return decoded(info['symbol'])
    png = os.path.join(a.out, 'symbols', re.sub(r'[^a-z0-9]', '', name.lower()) + '.png')
    if os.path.exists(png) and not a.redo:
        return png
    logo = decoded(info['symbol'])
    if not logo:
        return None
    im = Image.open(logo).convert('RGBA')
    alpha = im.getchannel('A')
    white = Image.new('RGBA', im.size, (255, 255, 255, 255))
    white.putalpha(alpha)
    # the logo a little smaller and lower left, the short name top right (as Inv_Icon_Gold's "Gld")
    w, h = white.size
    canvas = Image.new('RGBA', (w, h), (0, 0, 0, 0))
    small = white.resize((int(w * 0.78), int(h * 0.78)), Image.LANCZOS)
    canvas.alpha_composite(small, (0, h - small.height))
    d = ImageDraw.Draw(canvas)
    font = ImageFont.truetype(FONT, int(h * 0.17)) if FONT else ImageFont.load_default()
    text = short(name)
    tw = d.textlength(text, font=font)
    d.text((w - tw - w * 0.04, h * 0.02), text, font=font, fill=(255, 255, 255, 255))
    canvas.save(png)
    return png

def made(folder):
    got = sorted(glob.glob(os.path.join(folder, 'Packages', '**', 'scene.blend'), recursive=True))
    return got[0] if got else None

manifest, exported, failed = [], {}, 0
for name, info in sorted(mats.items()):
    box = info['box']
    folder = os.path.join(a.out, box)
    if box not in exported:
        if a.redo or not made(folder):
            r = subprocess.run([sb, 'entity', 'export', box, folder, '--p4k', a.p4k, '--kind', 'decomposed', '--format', 'blend', '--mip', '2', '--lod', '0'],
                               env=env, capture_output=True, text=True)
            print(f'{box}: ' + ('exported' if made(folder) else 'FAILED ' + ' | '.join(r.stderr.strip().splitlines()[-2:])), flush=True)
        exported[box] = made(folder)
    sym = symbol(name, info)
    if not exported[box]:
        failed += 1
        continue
    manifest.append({'id': info['picture'], 'name': name, 'kind': 'item', 'group': 'Storage', 'status': 'ok',
                     'file': os.path.relpath(exported[box], a.out), 'decal': os.path.relpath(sym, a.out) if sym else None, 'turn': -20})
json.dump({'schema': 1, 'trades': manifest}, open(os.path.join(a.out, 'manifest.json'), 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
print(f'{len(manifest)} materials ready, {failed} failed, {len(exported)} boxes -> {a.out}')

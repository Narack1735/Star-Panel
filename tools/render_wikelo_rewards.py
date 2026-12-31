#!/usr/bin/env python3
"""Render a picture of every Wikelo reward for its trade card, from the packages that
tools/extract_wikelo_rewards.py exported.

    python3 -I tools/render_wikelo_rewards.py [--rewards DIR] [--out DIR] [--only TEXT] [--kind KIND] [--redo]
                                              [--size WxH] [--samples N] [--blender PATH]

        --rewards DIR    the exports and their manifest.json (default: <SCFORGE Data>/wikelo_rewards)
        --out DIR        where the pictures go (default: <SCFORGE Data>/wikelo_renders)
        --only TEXT      only trades whose name contains TEXT; repeatable
        --kind KIND      only vehicle, armour, weapon or item; repeatable
        --redo           render again where a picture is already there
        --size WxH       picture size (default 768x432)
        --samples N      Cycles samples (default 96)
        --jobs N         Blenders at once (default 3): loading a model keeps one CPU core busy while the
                         GPU waits, so several side by side render faster

One Blender (5.x, StarBreaker's add-on installed and enabled) per reward, run in the background
with tools/blender/render_wikelo_reward.py: the add-on rebuilds the materials, the model is framed
in a 3/4 view by what really shows, studio-lit, on a transparent background.

Armour is pictured from the front and from behind, side by side (the backpack shows).

Out: <out>/<trade id>.png (and .webp, smaller, for Star-Panel), named by the contract's GUID as
data/wikelo.json has it, and <out>/renders.json: trade id -> picture, name, kind. Trades that give
the same thing (four give a Wikelo Favor) share one render.
"""
import argparse, json, os, shutil, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
SCDATA = os.path.normpath(os.path.join(HERE, '..', '..'))
SCRIPT = os.path.join(HERE, 'blender', 'render_wikelo_reward.py')

ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
ap.add_argument('--rewards', default=os.path.join(SCDATA, 'wikelo_rewards'))
ap.add_argument('--out', default=os.path.join(SCDATA, 'wikelo_renders'))
ap.add_argument('--only', action='append', default=[])
ap.add_argument('--kind', action='append', default=[], choices=['vehicle', 'armour', 'weapon', 'item'])
ap.add_argument('--redo', action='store_true')
ap.add_argument('--id', action='append', default=[], help='only this trade id / item class; repeatable')
ap.add_argument('--group', action='append', default=[], help='only this group (crafted items: "Ship weapons"); repeatable')
ap.add_argument('--size', default='768x432')
ap.add_argument('--samples', default='96')
ap.add_argument('--jobs', type=int, default=3, help='Blenders at once (default 3; 1: one after another)')
ap.add_argument('--app', action='store_true', help="then copy every picture into the program's data/<--app-dir>/")
ap.add_argument('--app-dir', default='wikelo', help='wikelo (trades, the default) or craft (crafted items)')
ap.add_argument('--blender', default=shutil.which('blender') or 'blender')
a = ap.parse_args()

manifest = json.load(open(os.path.join(a.rewards, 'manifest.json'), encoding='utf-8'))
trades = [t for t in manifest['trades'] if t.get('status') == 'ok' and t.get('file')]
if a.group:
    trades = [t for t in trades if t.get('group') in a.group]
if a.id:
    trades = [t for t in trades if t['id'] in a.id]
if a.kind:
    trades = [t for t in trades if t['kind'] in a.kind]
if a.only:
    want = [w.lower() for w in a.only]
    trades = [t for t in trades if any(w in (t['name'] + ' ' + t.get('title', '')).lower() for w in want)]
skipped = [t['name'] for t in manifest['trades'] if t.get('status') != 'ok']

os.makedirs(a.out, exist_ok=True)
index_path = os.path.join(a.out, 'renders.json')
index = json.load(open(index_path, encoding='utf-8')) if os.path.exists(index_path) else {}
by_file = {}  # the export rendered -> its picture, for trades that give the same thing

def webp(png):
    try:
        from PIL import Image
        Image.open(png).save(png[:-4] + '.webp', 'WEBP', quality=88, method=6)
        return True
    except Exception as e:
        print('   (no WebP:', e, ')')
        return False

def side_by_side(files, png, size):
    """Each picture cut to what shows, scaled alike to fill its half, together on one picture."""
    from PIL import Image
    w, h = (int(x) for x in size.lower().split('x'))
    ims = [Image.open(f).convert('RGBA') for f in files]
    cut = [im.crop(im.getchannel('A').point(lambda v: 255 if v > 8 else 0).getbbox() or (0, 0) + im.size) for im in ims]
    half = w // len(cut)
    k = min(min(half * 0.94 / c.width, h * 0.92 / c.height) for c in cut)
    out = Image.new('RGBA', (w, h), (0, 0, 0, 0))
    for i, c in enumerate(cut):
        c = c.resize((max(1, round(c.width * k)), max(1, round(c.height * k))), Image.LANCZOS)
        out.alpha_composite(c, (i * half + (half - c.width) // 2, (h - c.height) // 2))
    out.save(png)


def glow(png):
    """A soft glow round a bright hologram (Wikelo's cubes), as the game's bloom."""
    import numpy as np
    from PIL import Image, ImageFilter
    m = np.asarray(Image.open(png).convert('RGBA')).astype(float) / 255
    a, c = m[..., 3:], m[..., :3] * m[..., 3:]
    top = c.max(-1, keepdims=True)
    colourful = (top - c.min(-1, keepdims=True)) / np.maximum(top, 1e-3)
    g = c * np.clip((top - .45) / .4, 0, 1) * np.clip(colourful * 1.6, 0, 1)
    def blur(r):
        return np.stack([np.asarray(Image.fromarray((g[..., i] * 255).astype('uint8')).filter(ImageFilter.GaussianBlur(r)))
                         for i in range(3)], -1) / 255
    b = .30 * blur(4) + .28 * blur(14)
    c = 1 - (1 - np.clip(c, 0, 1)) * (1 - np.clip(b, 0, 1))
    a = np.maximum(a, 1 - (1 - a) * (1 - b.max(-1, keepdims=True)))
    out = np.concatenate([np.clip(c / np.maximum(a, 1e-3), 0, 1), a], -1)
    Image.fromarray((out * 255).round().astype('uint8')).save(png)


def save_index():
    with open(index_path, 'w', encoding='utf-8') as fh:
        json.dump(index, fh, ensure_ascii=False, indent=1)


def done(t, png):
    index[t['id']] = {'png': os.path.basename(png), 'webp': t['id'] + '.webp', 'name': t['name'], 'kind': t['kind']}
    save_index()  # after each one: an interrupted run keeps what it did


# what to render: one job per export (trades that give the same thing share its picture)
jobs, later = {}, []
for k, t in enumerate(trades, 1):
    files = t['file'] if isinstance(t['file'], list) else [t['file']]
    files = [os.path.join(a.rewards, f) for f in files]
    png = os.path.join(a.out, t['id'] + '.png')
    key = tuple(files)
    label = f'[{k}/{len(trades)}] {t["kind"]:7} {t["name"]}'
    if key in jobs or (key in by_file and os.path.exists(by_file[key])):
        later.append((t, png, key, label))
    elif os.path.exists(png) and not a.redo:
        print(label, '- already there')
        by_file[key] = png
        done(t, png)
    else:
        if files[0].endswith('.glb'):  # a bundled GLB (where the package export failed): imported into an empty scene
            cmd = [a.blender, '-b', '--factory-startup', '-P', SCRIPT, '--', png, *files, '--size', a.size, '--samples', a.samples]
        else:
            cmd = [a.blender, '-b', files[0], '-P', SCRIPT, '--', png, *files[1:], '--size', a.size, '--samples', a.samples]
        # a symbol on the side and a turn of the view, where the export asks (the Storage page's boxes)
        if t.get('decal'):
            cmd += ['--decal', os.path.join(a.rewards, t['decal'])]
        if t.get('turn'):
            cmd += ['--turn', str(t['turn'])]
        views = [png]
        if t['kind'] == 'armour':
            # from the front and from behind (the backpack shows), in one Blender, side by side after
            views = [png[:-4] + '.front.png', png[:-4] + '.back.png']
            cmd = [views[0] if x == png else x for x in cmd] + ['--view', f'180:{views[1]}']
        jobs[key] = (t, png, cmd, views, label)


def unfit(png):
    """Why a picture can't be used: nothing on it, or the model cut off by its edge ('' if it can)."""
    from PIL import Image
    im = Image.open(png).convert('RGBA')
    box = im.getchannel('A').point(lambda v: 255 if v > 40 else 0).getbbox()
    if not box:
        return 'an empty picture'
    return 'cut off at the edge' if box[0] == 0 or box[1] == 0 or box[2] == im.width or box[3] == im.height else ''


def render(job):
    """Run one Blender; (ok, why, seconds)."""
    t, png, cmd, views, label = job
    t0 = time.time()
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=1800)
        ok = r.returncode == 0 and all(os.path.exists(v) for v in views)
        bad = next((b for b in map(unfit, views) if b), '') if ok else ''
        if ok and '[materials] not rebuilt' in r.stdout:  # an export from before StarBreaker 0.4.1: plain grey
            bad = 'no materials (an old export? export it again with --redo)'
        if bad:
            return False, bad, round(time.time() - t0)
        if ok and '[hologram]' in r.stdout:
            glow(png)
        why = '' if ok else ' | '.join([l for l in (r.stdout + r.stderr).splitlines() if 'rror' in l or l.startswith('nothing')][-3:])
    except subprocess.TimeoutExpired:
        ok, why = False, 'took over 30 minutes'
    return ok, why, round(time.time() - t0)


# several Blenders at once: much of each is loading and building materials (one CPU core), so the
# GPU waits; side by side they keep it busy (a.jobs; 1 = one after another)
failed = 0
from concurrent.futures import ThreadPoolExecutor, as_completed
with ThreadPoolExecutor(max_workers=max(1, a.jobs)) as pool:
    running = {pool.submit(render, job): (key, job) for key, job in jobs.items()}
    for f in as_completed(running):
        key, (t, png, cmd, views, label) = running[f]
        ok, why, secs = f.result()
        if ok and len(views) == 2:
            side_by_side(views, png, a.size)
            for v in views:
                os.remove(v)
        if not ok:
            failed += 1
            print(label, '- FAILED:', why, file=sys.stderr, flush=True)
            continue
        webp(png)
        print(f'{label}  ({secs} s)', flush=True)
        by_file[key] = png
        done(t, png)

for t, png, key, label in later:
    if key in by_file and os.path.exists(by_file[key]):
        shutil.copyfile(by_file[key], png)
        webp(png)
        print(label, '- same picture as', os.path.basename(by_file[key]))
        done(t, png)

print(f'{len(trades) - failed} pictures, {failed} failed -> {a.out}')
if skipped:
    print(f'{len(skipped)} trades not exported (see the exports\' manifest): ' + ', '.join(skipped))

if a.app:
    # the program's copy: data/<app dir>/<id>.webp for each one with a picture, nothing else
    app = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'data', a.app_dir))
    os.makedirs(app, exist_ok=True)
    want = {f"{tid}.webp" for tid, e in index.items() if os.path.exists(os.path.join(a.out, e['webp']))}
    for f in os.listdir(app):
        if f.endswith('.webp') and f not in want:
            os.remove(os.path.join(app, f))
    for f in want:
        shutil.copyfile(os.path.join(a.out, f), os.path.join(app, f))
    size = sum(os.path.getsize(os.path.join(app, f)) for f in want)
    print(f'{len(want)} pictures -> {app} ({size / 1e6:.1f} MB)')

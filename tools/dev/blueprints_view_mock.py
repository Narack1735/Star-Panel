"""Mock of the planned Refinery view (seated, C1 Spirit), numbers from refjob.json."""
import json, sys
from PIL import Image, ImageDraw, ImageFont

ROOT, JOB, OUT = sys.argv[1], sys.argv[2], sys.argv[3]
j = json.load(open(JOB))
U = '/usr/share/fonts/truetype/ubuntu/'
F = lambda n, s: ImageFont.truetype(U + n, s)
BG = (6, 9, 14); WELL = (14, 20, 28); TEXT = (216, 225, 236); DIM = (125, 140, 160); FAINT = (86, 101, 122)
OK = (61, 220, 151); WARN = (245, 185, 66); BAD = (255, 93, 108); BLUE = (127, 208, 255); VIOLET = (177, 140, 255)
LINE = (42, 58, 78); INSET = (10, 15, 22)
W, H = 1280, 900
im = Image.new('RGB', (W, H), BG); d = ImageDraw.Draw(im)
frame = Image.open(f'{ROOT}/data/steel/frame@2x.png').convert('RGBA')

def nine(w, h, e=36, de=18):
    out = Image.new('RGBA', (w, h)); sw = frame.width
    xs = [(0, e, 0, de), (e, sw - e, de, w - de), (sw - e, sw, w - de, w)]
    ys = [(0, e, 0, de), (e, sw - e, de, h - de), (sw - e, sw, h - de, h)]
    for sy0, sy1, dy0, dy1 in ys:
        for sx0, sx1, dx0, dx1 in xs:
            out.paste(frame.crop((sx0, sy0, sx1, sy1)).resize((dx1 - dx0, dy1 - dy0), Image.LANCZOS), (dx0, dy0))
    return out

def panel(x, y, w, h, title, right=None):
    d.rectangle([x + 14, y + 14, x + w - 14, y + h - 14], fill=WELL)
    im.paste(nine(w, h), (x, y), nine(w, h))
    f = F('UbuntuMono-B.ttf', 12)
    tw = d.textlength(title.upper(), font=f)
    d.rectangle([x + 28, y + 28, x + 28 + tw + 12, y + 44], fill=(196, 202, 210), outline=(120, 128, 138))
    d.text((x + 34, y + 29), title.upper(), font=f, fill=(30, 36, 44))
    if right:
        right(x + w - 28, y + 27)
    return x + 28, y + 56, x + w - 28

def pill(xr, y, s, col, fill=(18, 24, 32), size=12, xl=None):
    f = F('Ubuntu-R.ttf', size); tw = d.textlength(s, font=f)
    x0 = xl if xl is not None else xr - tw - 18
    d.rounded_rectangle([x0, y, x0 + tw + 18, y + 20], radius=10, fill=fill, outline=col)
    d.text((x0 + 9, y + 3), s, font=f, fill=col)
    return x0 + tw + 18

SYM = '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf'
def t(x, y, s, size=13, col=TEXT, font='Ubuntu-R.ttf', anchor='la'):
    fnt = ImageFont.truetype(SYM, size) if s in ('▾', '✕') else F(font, size)
    d.text((x, y), s, font=fnt, fill=col, anchor=anchor)

def label(x, y, s):
    t(x, y, s.upper(), 10, DIM, 'Ubuntu-M.ttf')

def field(x, y, w, s, col=TEXT, arrow=False):
    d.rounded_rectangle([x, y, x + w, y + 24], radius=4, fill=INSET, outline=LINE)
    t(x + 8, y + 5, s, 13, col)
    if arrow:
        t(x + w - 16, y + 5, '▾', 12, DIM)

def dur(s):
    s = int(s)
    if s >= 3600: return f'{s // 3600}h {s % 3600 // 60}m'
    return f'{s // 60}m {s % 60:02d}s' if s >= 60 else f'{s}s'

def money(v): return f'{int(v):,}'

# ======================================================== Blueprints view mock-up (uses the helpers above)
def humanize(pool):
    folder, name = pool.split('/', 1)
    n = name.replace('bp_rewards_', '').replace('bp_missionreward_', '').replace('bp_reward_', '')
    n = n.replace('_rpt2', ' (repeat)').replace('_', ' ')
    import re as _re
    m = _re.match(r'([a-z]+?)rank(\d)to(\d)', n.replace(' ', ''))
    if m:
        return f'{m.group(1).title()} rank {m.group(2)} to {m.group(3)}'
    if folder == 'blueprintmissionpools':
        return 'Missions: ' + n.title()
    return {'collectorwikelo': 'Wikelo collector', 'vanduulincursion': 'Vanduul incursion', 'ors': 'ORS', 'xenothreat2rewards': 'XenoThreat'}.get(folder, folder) + ': ' + n

bp = j  # the blueprint data (bpdata.json)
t(18, 14, 'MISC PROSPECTOR', 20, TEXT); t(18, 38, 'Musashi Industrial & Starflight Concern · Spaceship', 12, DIM)
x = 600
for s, c in [('Pilot', WARN), ('Calm', OK), ('Live · 16 fps', OK), ('Refinery', DIM), ('Blueprints', BLUE), ('Deck · Industrial', DIM), ('Sound', DIM), ('Auto size', OK)]:
    x = pill(0, 18, s, c, (14, 40, 60) if s == 'Blueprints' else (18, 24, 32), xl=x) + 8
d.line([(0, 58), (W, 58)], fill=(30, 40, 52))
L, R, G = 330, 330, 8
cx = 18 + L + G; cw = W - 36 - L - R - 2 * G; rx = W - 18 - R

# ---- left: search, totals, types
x0, y, x1 = panel(18, 68, L, 780, 'Blueprints')
field(x0, y, x1 - x0, 'Search all blueprints…', FAINT); y += 36
t(x0, y, f"{bp['total']} owned", 18, TEXT); t(x1, y + 4, f"of {sum(g['receivable'] for g in bp['groups'].values())} receivable", 12, DIM, anchor='ra'); y += 30
d.rounded_rectangle([x0, y, x0 + 14, y + 14], radius=3, outline=BLUE, fill=(14, 40, 60)); t(x0 + 3, y - 1, '✓', 11, BLUE)
t(x0 + 22, y, 'Receivable only (rewarded by missions or ranks)', 11, DIM); y += 28
for name, g in bp['groups'].items():
    sel = name.startswith('Mining')
    if sel:
        d.rounded_rectangle([x0 - 6, y - 4, x1 + 2, y + 34], radius=5, fill=(18, 34, 48), outline=BLUE)
    t(x0, y, name, 13, TEXT)
    t(x1 - 4, y, f"{g['owned']} / {g['receivable']}", 13, OK if g['owned'] else DIM, 'UbuntuMono-R.ttf', 'ra')
    frac = g['owned'] / max(1, g['receivable'])
    d.rectangle([x0, y + 21, x1 - 4, y + 25], fill=INSET); d.rectangle([x0, y + 21, x0 + (x1 - 4 - x0) * frac, y + 25], fill=OK)
    y += 44
    if sel:
        for sub, lbl in [('mininglaser', 'Mining lasers'), ('mining', 'Mining modules and pods'), ('salvage', 'Salvage'), ('tractorbeam', 'Tractor beams'), ('refuelling', 'Refuelling')]:
            own = sum(1 for o in bp['owned'] if (o[3].split('/')[1] if '/' in o[3] else o[3]) == sub)
            t(x0 + 16, y - 6, lbl, 12, BLUE if sub == 'mininglaser' else DIM)
            t(x1 - 4, y - 6, f"{own} / {bp['sub'].get(sub, 0)}", 12, DIM, 'UbuntuMono-R.ttf', 'ra')
            y += 22
        y += 8
y = 68 + 780 - 70
pill(0, y, 'Export list', DIM, xl=x0); pill(0, y, 'Import list', DIM, xl=x0 + 100)

# ---- centre: the list
x0, y, x1 = panel(cx, 68, cw, 780, 'Mining lasers')
xx = x0
for s, on in [('Owned 9', True), ('Missing 8', False), ('All 17', False)]:
    xx = pill(0, y, s, BLUE if on else DIM, (14, 40, 60) if on else (18, 24, 32), xl=xx) + 6
t(x1, y + 3, 'Newest first', 11, DIM, anchor='ra'); y += 34
for name, h_, a in [('Blueprint', x0, 'la'), ('Maker', x0 + 250, 'la'), ('Received', x1 - 8, 'ra')]:
    t(h_, y, name.upper(), 10, DIM, 'Ubuntu-M.ttf', a)
y += 20
lasers = [o for o in bp['owned'] if o[3].endswith('mininglaser')]
for k, (date, name, maker, typ, src) in enumerate(lasers):
    if k == 0:
        d.rounded_rectangle([x0 - 6, y - 4, x1 + 2, y + 22], radius=4, fill=(18, 34, 48), outline=BLUE)
    t(x0, y, name, 14); t(x0 + 250, y + 1, maker.replace(' & Starflight Concern', ''), 12, DIM)
    t(x1 - 70, y + 1, date[8:10] + ' ' + ['Jan','Feb','Mar','Apr','May','Jun','Jul','Aug','Sep','Oct','Nov','Dec'][int(date[5:7]) - 1] + ' ' + date[:4], 12, TEXT, 'UbuntuMono-R.ttf', 'ra')
    f = F('Ubuntu-R.ttf', 9); d.rounded_rectangle([x1 - 52, y + 1, x1 - 8, y + 15], radius=7, outline=FAINT); t(x1 - 30, y + 8, 'log', 9, DIM, anchor='mm')
    y += 30
y += 14
d.line([(x0, y), (x1, y)], fill=LINE); y += 12
label(x0, y, 'Missing view (Missing 8): tick, or click I own this'); y += 22
for k, (name, maker, typ) in enumerate([m for m in bp['missing'] if m[2].endswith('mininglaser')][:4]):
    on = k < 2
    d.rounded_rectangle([x0, y + 1, x0 + 14, y + 15], radius=3, outline=BLUE if on else FAINT, fill=(14, 40, 60) if on else INSET)
    if on: t(x0 + 3, y, '✓', 11, BLUE)
    t(x0 + 24, y, name, 14, DIM); t(x0 + 270, y + 1, maker.replace(' & Starflight Concern', ''), 12, FAINT)
    pill(0, y - 3, 'I own this', DIM, xl=x1 - 92)
    y += 30
y += 8
d.rounded_rectangle([x0 - 6, y, x1 + 2, y + 40], radius=6, fill=(14, 30, 24), outline=OK)
t(x0 + 4, y + 12, '2 selected', 13, TEXT); t(x0 + 100, y + 13, 'received', 11, DIM); field(x0 + 160, y + 8, 110, 'Nov 2026', TEXT, True)
t(x0 + 280, y + 13, '(optional)', 11, FAINT); pill(0, y + 10, 'Add selected', OK, (14, 40, 30), xl=x1 - 118)

# ---- right: details
x0, y, x1 = panel(rx, 68, R, 430, 'Blueprint')
date, name, maker, typ, src = lasers[0]
t(x0, y, name, 16); y += 28
for k_, v in [('Maker', maker), ('Type', 'Ship mining laser, size 1'), ('Received', f"{date[8:10]} Nov {date[:4]} · from your game log")]:
    label(x0, y, k_); t(x0, y + 14, v, 13); y += 42
label(x0, y, 'To craft it'); y += 18
for part in bp['detail']['recipe'].split(';'):
    slot, what = part.split('=', 1)
    t(x0, y, slot, 12, DIM); t(x1 - 4, y, what.replace(' x', ' ×'), 13, TEXT, anchor='ra'); y += 22
m_ = bp['detail']['time'] // 60
t(x0, y + 2, f'Craft time {m_} min', 12, DIM); y += 30
pill(0, y, 'Hide (if the log misread)', DIM, xl=x0)
x0, y, x1 = panel(rx, 506, R, 342, 'This type')
for k_, v, c in [('Owned', '9 of 17 mining lasers', OK), ('Newest', 'Klein-S1, 29 Nov 2026', TEXT), ('Added by you', '0', DIM), ('From your logs', '9', TEXT)]:
    label(x0, y, k_); t(x0, y + 14, v, 14, c); y += 46
t(x0, y + 6, 'Mock-up: real catalog and your 65 log blueprints.', 10, FAINT)
im.save(OUT)

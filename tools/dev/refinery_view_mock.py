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

# ---------------- top bar
t(18, 14, 'CRUSADER C1 SPIRIT', 20, TEXT)
t(18, 38, 'Crusader Industries · Spaceship', 12, DIM)
x = 600
for s, c in [('Pilot', WARN), ('Calm', OK), ('Live · 16 fps', OK), ('Refinery', BLUE), ('Deck: Industrial', DIM), ('Deck builder', DIM), ('Voice', DIM), ('Auto size', OK)]:
    fill = (14, 40, 60) if s == 'Refinery' else (18, 24, 32)
    x = pill(0, 18, s, c, fill, xl=x) + 8
d.line([(0, 58), (W, 58)], fill=(30, 40, 52))

q = {r['id']: r for r in j['q']}
sel = q['cormack']
L, R, G = 330, 330, 8
cx = 18 + L + G; cw = W - 36 - L - R - 2 * G; rx = W - 18 - R

# ---------------- left: job setup
x0, y, x1 = panel(18, 68, L, 520, 'Job setup')
label(x0, y, 'Station'); field(x0, y + 14, x1 - x0, 'ARC-L1  (arriving)', BLUE, True); y += 48
label(x0, y, 'Method'); field(x0, y + 14, x1 - x0, 'Cormack Method', TEXT, True); y += 48
label(x0, y, 'Add ore batch')
field(x0, y + 14, 150, 'Agricium', TEXT, True); field(x0 + 158, y + 14, 60, '10'); pill(0, y + 16, '+ Add', TEXT, xl=x0 + 226); y += 46
for ore, scu in [('Quartz', '12.40'), ('Iron', '6.10'), ('Laranite', '4.20')]:
    d.rounded_rectangle([x0, y, x1, y + 26], radius=4, fill=(18, 26, 36), outline=LINE)
    t(x0 + 10, y + 6, ore, 13); t(x1 - 60, y + 6, scu, 13, TEXT, 'UbuntuMono-R.ttf', 'ra'); t(x1 - 18, y + 5, '✕', 13, DIM)
    y += 30
y += 4
label(x0, y, 'Quick add: where you mined (Aaron Halo)')
xx = x0
for s in ['Quartz', 'Iron', 'Laranite', 'Agricium']:
    xx = pill(0, y + 14, s, DIM, xl=xx) + 6
y += 46
label(x0, y, 'Inert / idle in the load (SCU)'); field(x0, y + 14, 90, '1.20'); y += 46
label(x0, y, 'Station usage %'); field(x0, y + 14, 90, '80'); t(x0 + 100, y + 19, 'under 100 % halves the price', 11, DIM); y += 50
y -= 6
d.rounded_rectangle([x0, y, x1, y + 32], radius=6, fill=(16, 52, 40), outline=OK)
t((x0 + x1) / 2, y + 16, 'Start job', 15, OK, 'Ubuntu-M.ttf', 'mm')
t(x0, 68 + 520 - 50, 'Prices: UEX Corp (uexcorp.space),', 10, FAINT); t(x0, 68 + 520 - 37, 'community-reported averages · live 21:05', 10, FAINT)

# ---------------- centre: results, compare, breakdown
x0, y, x1 = panel(cx, 68, cw, 150, 'Results', lambda xr, yy: pill(xr, yy, 'Cormack Method', DIM))
rev = sel['rev']; yin = sum(l['scu'] for l in sel['lines'])
cells = [('Time', dur(sel['secs']), TEXT), ('Cost', f"{money(sel['cost'])} aUEC", TEXT), ('Yield', f"{sel['yld']:.2f} SCU", TEXT),
         ('Revenue', money(rev), TEXT), ('Profit', money(sel['profit']), OK)]
cwid = (x1 - x0) / 5
for k, (a, b, c) in enumerate(cells):
    label(x0 + k * cwid, y, a); t(x0 + k * cwid, y + 14, b, 20, c)
t(x0, y + 50, f"Average yield {sel['yld'] / yin * 100:.0f} %  ·  Ready ~21:09 if started now  ·  cost at 100 %+ usage: {money(sel['cost'] * 2)} aUEC (hover)", 11, DIM)

x0, y, x1 = panel(cx, 226, cw, 376, 'Compare all methods')
cols = [('Method', x0, 'la'), ('Time', x0 + 190, 'ra'), ('Cost', x0 + 270, 'ra'), ('Yield', x0 + 340, 'ra'), ('Profit', x0 + 430, 'ra'), ('Profit / h', x1 - 8, 'ra')]
for name, xx, an in cols:
    t(xx, y, name.upper(), 10, BLUE if name == 'Time' else DIM, 'Ubuntu-M.ttf', an)
y += 18
rows = sorted(j['q'], key=lambda r: r['secs'])
best = {'fast': min(rows, key=lambda r: r['secs'])['id'], 'cheap': min(rows, key=lambda r: (r['cost'], r['secs']))['id'],
        'yield': max(rows, key=lambda r: (r['yld'], -r['secs']))['id'], 'profit': max(rows, key=lambda r: r['profit'])['id'],
        'ph': max(rows, key=lambda r: r['profit'] / r['secs'])['id']}
tags = {'fast': 'Fastest', 'cheap': 'Cheapest', 'yield': 'Best yield', 'profit': 'Best profit', 'ph': 'Best /h'}
for r in rows:
    if r['id'] == 'cormack':
        d.rounded_rectangle([x0 - 6, y - 3, x1 + 2, y + 25], radius=4, fill=(18, 34, 48), outline=BLUE)
    name = r['m'].replace(' Method', '').replace(' Process', '').replace(' Reaction', '').replace(' Solventation', '').replace(' Exchange', '').replace(' Winnowing', '').replace(' Chromalysis', '').replace(' Deposition', '')
    t(x0, y + 4, name, 13)
    bx = x0 + d.textlength(name, font=F('Ubuntu-R.ttf', 13)) + 8
    for k, v in best.items():
        if v == r['id']:
            f = F('Ubuntu-R.ttf', 9); tw = d.textlength(tags[k], font=f)
            d.rounded_rectangle([bx, y + 4, bx + tw + 10, y + 18], radius=7, outline=OK, fill=(14, 36, 28)); t(bx + 5, y + 6, tags[k], 9, OK); bx += tw + 14
    t(x0 + 190, y + 4, dur(r['secs']), 13, TEXT, 'UbuntuMono-R.ttf', 'ra')
    t(x0 + 270, y + 4, money(r['cost']), 13, TEXT, 'UbuntuMono-R.ttf', 'ra')
    t(x0 + 340, y + 4, f"{r['yld']:.2f}", 13, TEXT, 'UbuntuMono-R.ttf', 'ra')
    t(x0 + 430, y + 4, money(r['profit']), 13, OK, 'UbuntuMono-R.ttf', 'ra')
    t(x1 - 8, y + 4, money(r['profit'] / r['secs'] * 3600), 13, DIM, 'UbuntuMono-R.ttf', 'ra')
    y += 30
t(x0, y + 2, 'Click a row to use that method. Click a header to sort.', 11, FAINT)

x0, y, x1 = panel(cx, 610, cw, 222, 'Breakdown · Cormack')
for name, xx, an in [('Ore', x0, 'la'), ('SCU in > out', x0 + 220, 'ra'), ('Bonus', x0 + 300, 'ra'), ('Time', x0 + 390, 'ra'), ('Revenue', x1 - 8, 'ra')]:
    t(xx, y, name.upper(), 10, DIM, 'Ubuntu-M.ttf', an)
y += 20
for l in sel['lines']:
    col = BAD if l['bonus'] < 0 else TEXT
    t(x0, y, l['ore'], 14, col)
    t(x0 + 220, y, f"{l['scu']:.2f} > {l['y']:.2f}", 13, TEXT, 'UbuntuMono-R.ttf', 'ra')
    b = l['bonus']; t(x0 + 300, y, (f'+{b}' if b > 0 else f'−{-b}' if b < 0 else '0') + ' %', 13, OK if b > 0 else BAD if b < 0 else DIM, 'UbuntuMono-R.ttf', 'ra')
    t(x0 + 390, y, dur(l['t']), 13, TEXT, 'UbuntuMono-R.ttf', 'ra')
    t(x1 - 8, y, money(l['rev']), 13, TEXT, 'UbuntuMono-R.ttf', 'ra')
    y += 26
d.line([(x0, y), (x1, y)], fill=LINE); y += 8
idle = sel['idle']; share = idle / (sel['noidle'] + idle) * 100
t(x0, y, f"Inert 1.20 SCU adds {dur(idle)} ({share:.1f} % of the time)", 12, DIM)

# ---------------- right: refinery card with jobs, best stations
def arriving(xr, yy): pill(xr, yy, 'Arriving · 42s', BLUE)
x0, y, x1 = panel(rx, 68, R, 430, 'Refinery', arriving)
t(x0, y, 'ARC-L1 Wide Forest Station', 15, TEXT); y += 28
batch = {'Quartz', 'Iron', 'Laranite'}
for ore, v in sorted(j['bon'].items(), key=lambda kv: -kv[1]):
    if ore in batch:
        d.rounded_rectangle([x0 - 6, y - 3, x1 + 2, y + 19], radius=4, outline=BLUE)
    t(x0, y, ore, 13, TEXT if ore in batch else DIM)
    t(x1 - 6, y, (f'+{v}' if v > 0 else f'−{-v}') + ' %', 12, OK if v > 0 else BAD, 'UbuntuMono-R.ttf', 'ra')
    y += 23
t(x0, y + 2, 'Other ores: no bonus', 10, FAINT); y += 26
d.line([(x0, y), (x1, y)], fill=LINE); y += 10
label(x0, y, 'Jobs'); y += 18
for st, left, ready in [('ARC-L1', '1h 12m', False), ('MIC-L1', 'ready', True)]:
    t(x0, y, st, 14); t(x1 - 26, y, left, 14, OK if ready else TEXT, 'Ubuntu-R.ttf', 'ra')
    if ready: t(x1 - 6, y, '✕', 13, DIM, anchor='ra')
    y += 24

x0, y, x1 = panel(rx, 506, R, 326, 'Best stations')
for ore, lst in j['perore'].items():
    label(x0, y, ore)
    t(x1 - 6, y - 2, ' · '.join(f"{n.replace(' Station', '').replace('Stanton - ', '').replace(' Gateway', ' GW')} +{b}" for b, n in lst), 11, TEXT, anchor='ra')
    y += 24
y += 2
d.rounded_rectangle([x0 - 6, y - 3, x1 + 2, y + 19], radius=4, outline=WARN)
t(x0, y, 'Levski boosts 3 of 3 batch ores', 12, WARN); y += 30
label(x0, y, 'Whole batch (Cormack)'); y += 18
for k, (p, n) in enumerate(j['best']):
    is_sel = n == 'ARC-L1'
    t(x0, y, n.replace(' Station', ''), 13, BLUE if is_sel else TEXT)
    delta = p - j['sel'][0]
    t(x1 - 80, y, money(p), 13, TEXT, 'UbuntuMono-R.ttf', 'ra')
    t(x1 - 6, y, 'selected' if is_sel else (f'+{money(delta)}' if delta > 0 else money(delta) if delta < 0 else '±0'), 12, DIM if is_sel or delta == 0 else OK if delta > 0 else BAD, 'Ubuntu-R.ttf', 'ra')
    y += 22
t(x0, y + 6, 'Click a station to select it.', 11, FAINT)

im.save(OUT)

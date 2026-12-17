"""Mock of the planned "Craft it" view for one blueprint (Klein-S1 Mining Laser, real PTU 5.0 data).
    python3 -I tools/dev/craft_view_mock.py . docs/craft-view-mockup.png
Numbers: recipe, ranges and quality bands from records/crafting; base stats from the laser's entity
record; ore places from data/map-data.json; refinery bonuses from data/sc-refinery-data.json;
quality odds from the resource's quality distribution (truncated normal)."""
import math, sys
from PIL import Image, ImageDraw, ImageFont

ROOT, OUT = sys.argv[1], sys.argv[2]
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
    n = nine(w, h); im.paste(n, (x, y), n)
    f = F('UbuntuMono-B.ttf', 12); tw = d.textlength(title.upper(), font=f)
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

def t(x, y, s, size=13, col=TEXT, font='Ubuntu-R.ttf', anchor='la'):
    d.text((x, y), s, font=F(font, size), fill=col, anchor=anchor)

def label(x, y, s):
    t(x, y, s.upper(), 10, DIM, 'Ubuntu-M.ttf')

def mono(x, y, s, col=TEXT, size=13, anchor='la'):
    t(x, y, s, size, col, 'UbuntuMono-R.ttf', anchor)

# ---- data (Klein-S1, PTU 5.0.204) ----
BANDS = {
    'Iron': [(0, 399, 325), (400, 599, 521), (600, 699, 664), (700, 799, 710), (800, 899, 874), (900, 949, 907), (950, 998, 970), (999, 1000, 1000)],
    'Copper': [(0, 399, 359), (400, 599, 593), (600, 699, 652), (700, 799, 742), (800, 899, 855), (900, 949, 917), (950, 998, 958), (999, 1000, 1000)],
    'Sadaryx': [(0, 399, 258), (400, 599, 510), (600, 699, 688), (700, 799, 797), (800, 899, 865), (900, 949, 940), (950, 998, 971), (999, 1000, 1000)],
}
def snap(mat, q):
    return next(v for a, b, v in BANDS[mat] if a <= q <= b)
def mod(q, a=0.8, b=1.2):
    return a + (b - a) * q / 1000

def odds(t_, lo, hi, mean, sd):
    Phi = lambda z: 0.5 * (1 + math.erf(z / math.sqrt(2)))
    c = lambda x: Phi((x - mean) / sd)
    if t_ <= lo: return 1.0
    return (c(hi) - c(t_)) / (c(hi) - c(lo))

SLOTS = [  # slot, material, amount, stat, chosen quality
    ('Frame', 'Iron', '0.36 SCU', 'Max health', 647),
    ('Emitter', 'Sadaryx', '× 7', 'Laser power', 618),
    ('Bus bars', 'Copper', '0.11 SCU', 'Laser power', 762),
]
BASE = {'Laser power': 3120, 'Max health': 8000}

# ---- top bar ----
t(18, 14, 'STAR-PANEL', 21); t(18, 37, 'Character', 12, DIM)
x = 1262
for s, c in [('Sound', DIM), ('Auto size', OK), ('Refinery', DIM), ('Blueprints', BLUE), ('Deck · Industrial', DIM), ('□ Game not running', DIM)]:
    f = F('Ubuntu-R.ttf', 12); tw = d.textlength(s, font=f)
    d.rounded_rectangle([x - tw - 30, 14, x, 50], radius=18, fill=(10, 14, 20), outline=c if c != DIM else LINE)
    t(x - tw - 15, 25, s, 12, c); x -= tw + 38
d.line([0, 56, W, 56], fill=LINE)

# ---- left: recipe ----
x0, y, xr = panel(18, 68, 470, 740, 'Craft', lambda xr, y: pill(xr, y, 'Back', DIM))
t(x0, y, 'Klein-S1 Mining Laser', 20); y += 28
t(x0, y, 'Shubin Interstellar · Mining laser · size 1', 12, DIM); y += 20
t(x0, y, 'You own this blueprint · 29 Nov 2026', 12, OK); y += 30
MAKE = 3
label(x0, y, 'Make')
d.rounded_rectangle([x0 + 44, y - 6, x0 + 128, y + 18], radius=4, fill=INSET, outline=LINE)
t(x0 + 54, y - 3, '−', 14, DIM); t(x0 + 86, y - 3, str(MAKE), 14, anchor='ma'); t(x0 + 110, y - 3, '+', 14, DIM)
t(x0 + 142, y - 2, f'Craft time {5 * MAKE} min  (5 min each)', 12, DIM)
y += 34
def amount(amt):
    if 'SCU' in amt:
        v = float(amt.split()[0]); return f'{v * MAKE:.2f} SCU', f'{v:.2f} SCU each'
    n = int(amt.split()[-1]); return f'× {n * MAKE}', f'{n} each'
for slot, mat, amt, stat, q in SLOTS:
    d.rounded_rectangle([x0, y, xr, y + 118], radius=6, fill=INSET, outline=LINE)
    label(x0 + 12, y + 12, slot)
    tot, each = amount(amt)
    t(x0 + 12, y + 28, f'{mat}  {tot}', 15)
    t(x0 + 12 + d.textlength(f'{mat}  {tot}', font=F('Ubuntu-R.ttf', 15)) + 10, y + 31, each, 11, FAINT)
    m = mod(snap(mat, q))
    t(xr - 12, y + 12, f'{stat} ×0.8 – ×1.2', 11, DIM, anchor='ra')
    pct = (m - 1) * 100
    t(xr - 12, y + 30, f'{stat} {pct:+.1f} %', 13, OK if pct >= 0 else BAD, 'Ubuntu-M.ttf', anchor='ra')
    # quality: typed field + slider with the 8 bands
    label(x0 + 12, y + 60, 'Quality')
    d.rounded_rectangle([x0 + 66, y + 54, x0 + 122, y + 78], radius=4, fill=(8, 12, 18), outline=BLUE)
    mono(x0 + 114, y + 59, str(q), TEXT, 14, 'ra')
    ba, bb = next((a, b) for a, b, v in BANDS[mat] if a <= q <= b)
    t(x0 + 134, y + 59, f'counts as {snap(mat, q)}  (band {ba}–{bb})', 12, DIM)
    sx0, sx1, sy = x0 + 12, xr - 12, y + 90
    for a, b, v in BANDS[mat]:
        bx0 = sx0 + (sx1 - sx0) * a / 1000; bx1 = sx0 + (sx1 - sx0) * (b + 1) / 1001
        d.rectangle([bx0 + 1, sy, max(bx1 - 1, bx0 + 2), sy + 8], fill=(46, 104, 140) if a <= q <= b else (28, 38, 52))
    mx = sx0 + (sx1 - sx0) * q / 1000
    d.ellipse([mx - 7, sy - 3, mx + 7, sy + 11], fill=BLUE, outline=(10, 15, 22))
    mono(sx0, sy + 13, '0', FAINT, 10); mono(sx1, sy + 13, '1000', FAINT, 10, 'ra')
    y += 130
d.rounded_rectangle([x0, y, xr, y + 62], radius=6, fill=(12, 26, 22), outline=(30, 80, 60))
t(x0 + 12, y + 10, 'Put your best material in Emitter or Bus bars:', 12, OK)
t(x0 + 12, y + 28, 'both move Laser power. Frame only moves Max health.', 12, TEXT)

# ---- middle: result ----
x1, y, xr1 = panel(498, 68, 370, 420, 'Result')
lp = BASE['Laser power'] * (1 + (mod(snap('Sadaryx', 618)) - 1) + (mod(snap('Copper', 762)) - 1))  # slots add (confirmed)
mh = BASE['Max health'] * mod(snap('Iron', 647))
for stat, base, val, lo, hi in [('Laser power', 3120, lp, 3120 * 0.6, 3120 * 1.4), ('Max health', 8000, mh, 6400, 9600)]:
    label(x1, y, stat); y += 16
    t(x1, y, f'{val:,.0f}', 24, TEXT); t(x1 + 110, y + 8, f'standard {base:,}', 12, DIM)
    t(xr1, y + 8, f'{(val / base - 1) * 100:+.1f} %', 14, OK, 'Ubuntu-M.ttf', anchor='ra'); y += 38
    d.rectangle([x1, y, xr1, y + 6], fill=(28, 38, 52))
    bx = lambda v: x1 + (xr1 - x1) * (v - lo) / (hi - lo)
    d.rectangle([x1, y, bx(val), y + 6], fill=(46, 160, 120))
    d.line([bx(base), y - 4, bx(base), y + 10], fill=DIM, width=2)
    mono(x1, y + 12, f'{lo:,.0f}', FAINT, 11); mono(xr1, y + 12, f'{hi:,.0f}', FAINT, 11, 'ra')
    t((x1 + xr1) / 2, y + 12, 'worst · standard · best', 10, FAINT, anchor='ma'); y += 44
d.line([x1, y, xr1, y], fill=LINE); y += 12
t(x1, y, 'Unchanged by materials', 11, DIM); y += 18
for k, v in [('Extraction power', '2,220'), ('Optimal range', '45 m'), ('Max range', '135 m')]:
    t(x1, y, k, 12, DIM); mono(xr1, y, v, TEXT, 13, 'ra'); y += 20
y += 8
t(x1, y, 'Two slots on one stat add their effects.', 11, DIM)

# ---- right: where to get it ----
x2, y, xr2 = panel(878, 68, 384, 740, 'Where to get it')
def mat_block(y, name, how, places, refine, q, dist_st, dist_py):
    t(x2, y, name, 16); t(xr2, y + 3, how, 11, DIM, anchor='ra'); y += 26
    label(x2, y, 'Richest places'); y += 16
    for p, s in places:
        t(x2, y, p, 12); mono(xr2, y, s, OK, 12, 'ra'); y += 18
    if refine:
        y += 4; label(x2, y, 'Refine at (yield bonus)'); y += 16
        t(x2, y, refine, 12, BLUE); y += 18
    y += 4; label(x2, y, f'Chance a rock is quality {q}+'); y += 16
    for where, dist in [x for x in (dist_st, dist_py) if x]:
        if dist:
            p = odds(q, *dist) * 100
            t(x2, y, where, 12, DIM); mono(xr2, y, f'{p:.0f} %', TEXT, 12, 'ra'); y += 18
    d.line([x2, y + 6, xr2, y + 6], fill=LINE)
    return y + 18
y = mat_block(y, 'Iron', 'ship mining, then refine', [('Adir (Pyro)', '43.5 %'), ('Vatra (Pyro)', '36 %'), ('Bloom (Pyro)', '35 %')],
              'MIC-L5 +8 %  ·  Levski +8 %', 647, ('Stanton', (501, 1000, 500, 143)), ('Pyro', (501, 1000, 500, 149)))
y = mat_block(y, 'Copper', 'ship mining, then refine', [('Clio (Stanton)', '40 %'), ('Euterpe (Stanton)', '40 %'), ('Lyria (Stanton)', '34.8 %')],
              'MIC-L5 +9 %  ·  Levski +8 %', 762, ('Stanton', (501, 1000, 500, 143)), ('Pyro', (501, 1000, 500, 149)))
y = mat_block(y, 'Sadaryx', 'hand mining', [('Rockcracker sites (Nyx)', 'only source')],
              None, 618, ('Anywhere', (201, 1000, 201, 298)), None)
t(x2, y, 'Share = how much of the rocks there are this ore.', 11, FAINT); y += 16
t(x2, y, 'Open on the map ›', 12, BLUE)

im.save(OUT)
print('wrote', OUT)

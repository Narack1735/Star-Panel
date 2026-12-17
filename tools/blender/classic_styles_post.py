"""The Industrial, Cockpit steel, Glass HUD and Retro CRT keys, from the same models as Modern.

    python3 tools/blender/classic_styles_post.py <colour renders> <hologram renders>

writes data/mfd, mfd_steel, mfd_hud and mfd_crt: 144 px, without the names (src/keyface.rs draws
those live, in each style's own lettering and the state's colour), and the empty faces (_blank.png).

Colour renders: modern_icons.py; holograms: modern_icons.py ... --holo. Each style has its own face,
its own light and its own lettering; the name and the line under it carry the state's colour.
"""
import math, os, sys
import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

W = 576
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.join(HERE, '..', '..')
STATE = dict(green=(61, 220, 151), yellow=(250, 200, 60), red=(255, 72, 84), off=(255, 72, 84))
F = '/usr/share/fonts/truetype/'
FONTS = dict(mfd=F + 'dejavu/DejaVuSans-Bold.ttf', steel=F + 'ubuntu/UbuntuSans[wdth,wght].ttf', hud=F + 'ubuntu/Ubuntu[wdth,wght].ttf', crt=F + 'ubuntu/UbuntuMono[wght].ttf')
rng = np.random.default_rng(5)

def font(style, size):
    f = ImageFont.truetype(FONTS[style], size)
    if style == 'steel': f.set_variation_by_axes([75, 700])
    if style == 'hud': f.set_variation_by_axes([82, 500])
    if style == 'crt': f.set_variation_by_axes([700])
    return f

def arr(im): return np.asarray(im.convert('RGB'), np.float32) / 255
def img(a): return Image.fromarray((np.clip(a, 0, 1) * 255).astype(np.uint8))
def rr(box, r):
    s = 2; m = Image.new('L', (W * s, W * s), 0); ImageDraw.Draw(m).rounded_rectangle([v * s for v in box], r * s, fill=255); return m.resize((W, W), Image.LANCZOS)
def blur(a, r):
    if a.ndim == 2: return np.asarray(Image.fromarray((np.clip(a, 0, 1) * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(r)), np.float32) / 255
    return arr(img(a).filter(ImageFilter.GaussianBlur(r)))
def over(base, top, mask): m = np.asarray(mask, np.float32)[..., None] / 255 if isinstance(mask, Image.Image) else mask[..., None]; return base * (1 - m) + top * m
def screen(a, b): return 1 - (1 - np.clip(a, 0, 1)) * (1 - np.clip(b, 0, 1))
def flat(c): return np.broadcast_to(np.array(c, np.float32) / 255, (W, W, 3)).copy()
def streaks(n, along=0.97):
    """Brushed metal: noise smeared sideways."""
    a = rng.normal(0, 1, (W, W)).astype(np.float32); a = np.asarray(Image.fromarray(a).resize((W // 40, W), Image.BOX).resize((W, W), Image.BICUBIC)); return a * n
YY, XX = np.mgrid[0:W, 0:W].astype(np.float32)

def picture(path, s, x, y):
    if not path: return np.zeros((W, W, 3), np.float32), np.zeros((W, W), np.float32)   # the empty face
    m = Image.open(path).convert('RGBA').resize((s, s), Image.LANCZOS); l = Image.new('RGBA', (W, W)); l.paste(m, (x, y)); a = np.asarray(l, np.float32) / 255; return a[..., :3], a[..., 3]

def name(k, style, t, cy, c, size, maxw, glow=0.0, dark=None):
    if t is None: return k   # for the plugin, which draws the name itself
    while font(style, size).getlength(t) > maxw: size -= 2
    m = Image.new('L', (W, W), 0); ImageDraw.Draw(m).text((W / 2, cy), t, font=font(style, size), fill=255, anchor='mm'); a = np.asarray(m, np.float32) / 255; c = np.array(c, np.float32) / 255
    if dark: k = over(k, flat((0, 0, 0)), np.roll(a, (-3, 0), (0, 1)) * 0.8)
    if glow: k = screen(k, blur(a, 9)[..., None] * c * glow)
    return over(k, np.broadcast_to(c, k.shape), a)

def lamp(k, c, cy, hw=92, hh=7, glow=0.8):
    m = np.asarray(rr((W / 2 - hw, cy - hh, W / 2 + hw, cy + hh), hh), np.float32) / 255; c = np.array(c, np.float32) / 255
    return over(screen(k, blur(m, 14)[..., None] * c * glow * 1.6), np.broadcast_to(c, k.shape), m)

def ramp(l, stops):
    """Brightness to colour, through (level, rgb) stops."""
    x = [s[0] for s in stops]; return np.stack([np.interp(l, x, [s[1][k] / 255 for s in stops]) for k in range(3)], -1)
lum = lambda a: a @ np.array([0.30, 0.59, 0.11], np.float32)
def marks(a):
    """How much of a pixel is a red or green mark (those keep their meaning in one-colour styles)."""
    r, g, b = a[..., 0], a[..., 1], a[..., 2]; red = np.clip((r - np.maximum(g, b) * 1.75 - 0.10) * 5, 0, 1); green = np.clip((g - np.maximum(r, b) * 1.28 - 0.10) * 5, 0, 1); return red, green

LIT = 0.45   # in the one-colour styles, how much a coloured light counts by its strength rather than its (dark) blue or red

# ---------------------------------------------------------------- Industrial
def industrial_face():
    k = flat((0, 0, 0)); edge = ramp(YY / W, [(0, (104, 110, 117)), (0.5, (62, 67, 73)), (1, (34, 37, 41))]); k = over(k, edge, rr((3, 3, W - 4, W - 4), 46))
    n = rng.normal(0, 1, (W, W)).astype(np.float32); n = blur((n * 0.12 + 0.5), 1.2) - 0.5
    band = ((XX + YY) % 104 < 52).astype(np.float32); band = blur(band, 0.9)
    stripe = over(flat((24, 24, 25)), flat((243, 128, 18)), band) * (1.10 - 0.30 * YY / W)[..., None]
    # paint worn through to metal along the edges and in scuffs
    big = np.asarray(Image.fromarray(rng.normal(0, 1, (36, 36)).astype(np.float32)).resize((W, W), Image.BICUBIC)); fine = np.asarray(Image.fromarray(rng.normal(0, 1, (190, 190)).astype(np.float32)).resize((W, W), Image.BICUBIC))
    wear = np.clip((big * 0.55 + fine * 0.75 - 1.15) * 2.6, 0, 1); stripe = over(stripe, flat((92, 95, 99)), wear * 0.85) + n[..., None] * 0.5
    k = over(k, stripe, rr((11, 11, W - 12, W - 12), 40)); k = over(k, flat((8, 8, 9)), rr((49, 49, W - 50, W - 50), 26))
    k = over(k, ramp(YY / W, [(0, (30, 32, 35)), (1, (92, 97, 104))]), rr((52, 52, W - 53, W - 53), 24)); k = over(k, flat((0, 0, 0)), rr((57, 57, W - 58, W - 58), 20))
    d = np.hypot((XX - W / 2) / 300, (YY - 225) / 260); well = ramp(np.clip(d, 0, 1.4), [(0, (58, 34, 14)), (0.7, (28, 17, 9)), (1.4, (10, 7, 5))]); well *= (0.93 + 0.07 * (YY % 8 < 4))[..., None]
    k = over(k, well, rr((60, 60, W - 61, W - 61), 18))
    for sx in (30, W - 31):   # corner screws
        for sy in (30, W - 31):
            r = np.hypot(XX - sx, YY - sy); k = over(k, flat((10, 10, 11)), np.clip(19 - r, 0, 1)); k = over(k, ramp(np.clip((YY - sy + 16) / 32, 0, 1), [(0, (178, 183, 190)), (1, (74, 78, 84))]), np.clip(16 - r, 0, 1)); a = math.radians(38 + sx % 50); u, v = (XX - sx) * math.cos(a) + (YY - sy) * math.sin(a), -(XX - sx) * math.sin(a) + (YY - sy) * math.cos(a); k = over(k, flat((22, 23, 25)), np.clip(11 - abs(u), 0, 1) * np.clip(2.6 - abs(v), 0, 1))
    return k
def industrial(c, h, t, s):
    k = industrial_face(); well = np.asarray(rr((60, 60, W - 61, W - 61), 18), np.float32) / 255; p, a = picture(c, 448, 64, 14)
    l = np.clip((lum(p) * (1 - LIT) + p.max(-1) * LIT) * 1.18, 0, 1) ** 0.82; amber = ramp(l, [(0, (12, 6, 2)), (0.22, (92, 42, 8)), (0.55, (232, 118, 20)), (0.8, (255, 178, 74)), (1, (255, 236, 196))]); red, green = marks(p); amber = amber * (1 - red - green)[..., None] + red[..., None] * np.array([1, .22, .18]) + green[..., None] * np.array([.30, .92, .50])
    if s == 'off': amber = amber * 0.38
    k = over(k, flat((0, 0, 0)), blur(np.roll(a, (10, 8), (0, 1)), 12) * 0.8 * well); k = over(k, amber, a * well)
    hot = np.clip(l - 0.80, 0, 1) * 5 * a * (0.3 if s == 'off' else 1); k = screen(k, blur(hot, 12)[..., None] * np.array([1, .50, .12]) * 0.55 * well[..., None])
    k = over(k, flat((9, 6, 4)), np.clip((YY - 408) / 26, 0, 1) * 0.90 * well); col = STATE.get(s, (255, 190, 110)); k = name(k, 'mfd', t, 450, col, 60, 424, 0.4)
    return lamp(k, col, 494, 92, 6) if s else k

# ---------------------------------------------------------------- Cockpit steel
def steel(c, h, t, s):
    k = arr(Image.open(os.path.join(HERE, 'assets', 'steel_frame.png')).convert('RGB').resize((W, W), Image.LANCZOS)); k = np.clip(k * 1.10, 0, 1); x0, x1 = 60, W - 61; wm = np.asarray(rr((x0, x0, x1, x1), 4), np.float32) / 255
    d = np.hypot((XX - 230) / 330, (YY - 170) / 300); w = ramp(np.clip(d, 0, 1.5), [(0, (84, 89, 96)), (0.6, (48, 51, 56)), (1.5, (20, 21, 24))]) * (1 + streaks(0.16))[..., None]; w *= (0.55 + 0.45 * np.clip((YY - x0) / 46, 0, 1))[..., None] * (0.75 + 0.25 * np.clip((XX - x0) / 30, 0, 1))[..., None]; k = over(k, w, wm)
    p, a = picture(c, 452, 62, 8); p = np.clip((p - 0.02) * 1.10, 0, 1) * np.array([1.04, 1.0, 0.95])
    if s == 'off': p = p * 0.40
    k = over(k, flat((0, 0, 0)), blur(np.roll(a, (16, 12), (0, 1)), 11) * 0.85 * wm); k = over(k, p, a * wm); r, g, b = p[..., 0], p[..., 1], p[..., 2]; hot = np.clip(p.max(-1) - 0.82, 0, 1) * 5 * np.clip((p.max(-1) - p.min(-1) - 0.25) * 3, 0, 1) * a; k = screen(k, blur(p * hot[..., None], 11) * 0.8 * wm[..., None])
    # the nameplate: black anodised, riveted on, its lettering lit from behind
    pl = (70, 412, W - 71, 506); k = over(k, flat((0, 0, 0)), blur(np.asarray(rr((70, 420, W - 71, 514), 10), np.float32) / 255, 6) * 0.8); k = over(k, ramp((YY - 412) / 94, [(0, (196, 201, 208)), (1, (92, 97, 104))]), rr(pl, 10)); k = over(k, ramp((YY - 412) / 94, [(0, (36, 38, 42)), (1, (20, 21, 24))]) * (1 + streaks(0.10))[..., None], rr((74, 416, W - 75, 502), 7))
    for x in (90, W - 91): r = np.hypot(XX - x, YY - 459); k = over(k, ramp(np.clip((YY - 450) / 18, 0, 1), [(0, (214, 218, 224)), (1, (96, 100, 106))]), np.clip(8 - r, 0, 1))
    col = STATE.get(s, (232, 236, 240)); k = name(k, 'steel', t, 449 if s else 459, col, 66 if s else 76, 352, 0.35, dark=True)
    return lamp(k, col, 490, 70, 4) if s else k

# ---------------------------------------------------------------- Glass HUD
def hud(c, h, t, s):
    d = np.hypot((XX - W / 2) / 340, (YY - 230) / 320); k = ramp(np.clip(d, 0, 1.4), [(0, (10, 34, 52)), (0.7, (5, 18, 30)), (1.4, (2, 8, 14))])
    grid = ((XX - 32) % 64 < 2) | ((YY - 32) % 64 < 2); k = screen(k, grid[..., None] * np.array([.05, .22, .34]) * 0.40 * np.clip(1.15 - d, 0, 1)[..., None]); m = np.asarray(rr((4, 4, W - 5, W - 5), 40), np.float32) / 255
    sheen = np.clip(1 - abs((XX * 0.8 + YY) - 260) / 120, 0, 1) * 0.055 + np.clip(1 - abs((XX * 0.8 + YY) - 470) / 34, 0, 1) * 0.04; p, a = picture(h, 500, 38, -8)
    e = np.clip(p * a[..., None], 0, 1); red, green = marks(p); warm = np.clip((e[..., 0] - e[..., 2] - 0.12) * 4, 0, 1) * (1 - np.clip(red + green, 0, 1)); m0 = e.max(-1); dense = blur(m0, 26); l = np.clip(m0 * (1.42 - 1.15 * np.clip(dense, 0, 0.75)), 0, 1) ** 0.86   # crowded models are held back
    if h and os.path.basename(h).startswith(('sh', 'qedsnare')):   # a ship inside its shell: the shell stands back, the solid render gives the ship
        q, qa = picture(c, 500, 38, -8); body = np.clip(lum(q) * 1.25 - 0.42, 0, 1) * qa * np.clip(1.25 - (q.max(-1) - q.min(-1)) * 3.2, 0, 1); 
        sat = q.max(-1) - q.min(-1); side = np.clip((q.max(-1) - 0.50) * 2.4, 0, 1) * np.clip(sat * 3 - 0.35, 0, 1) * qa   # the part of the shield that's meant
        l = np.maximum(np.maximum(l * 0.42, np.clip(body * 1.5, 0, 0.92)), blur(side, 2) * 0.80)
    key_ = os.path.basename(c)[:-4] if c else ''
    if key_ == 'coupled': q, qa = picture(c, 500, 38, -8); l = np.maximum(l * 0.8, np.clip(q.max(-1) * 1.05, 0, 1) * qa * np.where(q[..., 2] > q[..., 0], 0.62, 1.0))   # its horizon is paint, not shape
    if key_ in ('accept', 'reject'): q, qa = picture(c, 500, 38, -8); red, green = marks(q); red, green = red * qa, green * qa; l = np.maximum(l, (red + green) * 0.60); a = np.maximum(a, red + green)
    col = ramp(l, [(0, (0, 0, 0)), (0.35, (14, 92, 140)), (0.7, (60, 190, 245)), (1, (214, 246, 255))]); col = col * (1 - (red + green + warm) * a)[..., None] + (red * a * l)[..., None] * np.array([1, .28, .30]) + (green * a * l)[..., None] * np.array([.30, 1, .62]) + (warm * l)[..., None] * np.array([1, .74, .36])
    if s == 'off': col = col * 0.34
    k = screen(k, blur(col, 4) * 0.42); k = screen(k, blur(col, 18) * 0.34); k = screen(k, col); k = over(k, flat((3, 12, 20)), np.clip((YY - 424) / 26, 0, 1) * 0.82)
    st = STATE.get(s, (190, 238, 255)); k = name(k, 'hud', t, 474, st, 78, 470, 0.9); k = lamp(k, st, 525, 92, 5, 1.0) if s else k; k = screen(k, np.repeat(sheen[..., None], 3, 2) * np.array([.75, .9, 1]))
    rim = (np.asarray(rr((8, 8, W - 9, W - 9), 36), np.float32) - np.asarray(rr((12, 12, W - 13, W - 13), 32), np.float32)) / 255; k = screen(k, rim[..., None] * np.array([.16, .50, .70]) * 0.8); corner = rim * 0; 
    q = np.zeros((W, W), np.float32); z = np.minimum(XX, W - XX) < 92; y = np.minimum(YY, W - YY) < 92; q[z & y] = 1; th = (np.asarray(rr((7, 7, W - 8, W - 8), 37), np.float32) - np.asarray(rr((16, 16, W - 17, W - 17), 29), np.float32)) / 255 * q; k = screen(k, blur(th, 8)[..., None] * np.array([.2, .7, 1])); k = screen(k, th[..., None] * np.array([.45, .88, 1.0])); return k * m[..., None]

# ---------------------------------------------------------------- Retro CRT
PH = [(0, (1, 8, 3)), (0.25, (8, 66, 24)), (0.6, (44, 206, 84)), (0.85, (120, 255, 150)), (1, (222, 255, 226))]
def bulge(a, q=0.055):
    """The picture on a curved tube."""
    u, v = (XX - W / 2) / (W / 2), (YY - W / 2) / (W / 2); r2 = u * u + v * v; sx, sy = (u * (1 + q * r2)) * W / 2 + W / 2, (v * (1 + q * r2)) * W / 2 + W / 2; xi, yi = np.clip(sx.astype(int), 0, W - 1), np.clip(sy.astype(int), 0, W - 1); o = a[yi, xi]; o[(sx < 0) | (sx >= W) | (sy < 0) | (sy >= W)] = 0; return o
def crt(c, h, t, s):
    p, a = picture(c, 452, 62, 22); ph, ah = picture(h, 452, 62, 22); l = np.clip((lum(p) * (1 - LIT) + p.max(-1) * LIT) * 1.12, 0, 1) ** 0.95 * a * 0.86; edge = np.clip((ph * ah[..., None]).max(-1) * 1.5 - 0.15, 0, 1); l = np.clip(l + edge * 0.42, 0, 1); red, green = marks(p); red = red * a
    if s == 'off': l = l * 0.34; red = red * 0.34
    lo = np.clip((YY - 412) / 24, 0, 1) * 0.9; l = l * (1 - lo); col = ramp(l, PH) * (1 - red * (1 - lo))[..., None] + (red * (1 - lo))[..., None] * np.array([1, .30, .26])
    st = dict(green=(120, 255, 150), yellow=(255, 200, 84), red=(255, 92, 88), off=(255, 92, 88)).get(s, (190, 255, 200)); col = name(col, 'crt', t, 448, st, 78, 420); col = lamp(col, st, 498, 92, 5, 0.3) if s else col
    col = bulge(col); col = screen(col, blur(col, 4) * 0.6); col = screen(col, blur(col, 20) * 0.55); col *= (0.70 + 0.30 * (0.5 + 0.5 * np.cos(YY * 2 * math.pi / 8)))[..., None]
    d = np.hypot((XX - W / 2) / 360, (YY - W / 2) / 360); col *= np.clip(1.22 - 0.55 * d ** 2, 0, 1)[..., None]; col = screen(col, flat((10, 26, 15)) * np.clip(1.1 - d, 0, 1)[..., None])
    # a moulded bezel round the tube
    n = blur(rng.normal(0.5, 0.16, (W, W)).astype(np.float32), 0.8) - 0.5; k = flat((0, 0, 0)); body = ramp(YY / W, [(0, (96, 93, 84)), (0.12, (66, 64, 58)), (0.85, (48, 47, 43)), (1, (30, 29, 27))]) + n[..., None] * 0.10; k = over(k, body, rr((3, 3, W - 4, W - 4), 44)); k = over(k, ramp(YY / W, [(0, (10, 10, 9)), (1, (88, 86, 78))]), rr((32, 32, W - 33, W - 33), 74)); k = over(k, flat((0, 0, 0)), rr((40, 40, W - 41, W - 41), 68)); tube = np.asarray(rr((46, 46, W - 47, W - 47), 62), np.float32) / 255; k = over(k, col, tube)
    g = np.clip(1 - np.hypot((XX - 190) / 210, (YY - 96) / 62), 0, 1) ** 1.2 * 0.16; return screen(k, (g * tube)[..., None] * np.array([.85, 1, .9]))

STYLES = dict(mfd=industrial, steel=steel, hud=hud, crt=crt)

def export(job):
    style, key, c, h = job; global rng; rng = np.random.default_rng(5); d = os.path.join(ROOT, 'data', 'mfd' if style == 'mfd' else 'mfd_' + style)
    img(STYLES[style](c, h, None, None)).resize((144, 144), Image.LANCZOS).save(os.path.join(d, key + '.png'), optimize=True)

if __name__ == '__main__':
    from multiprocessing import Pool
    colour, holo = sys.argv[1:3]; keys = sorted(f[:-4] for f in os.listdir(colour) if f.endswith('.png')); missing = [k for k in keys if not os.path.exists(os.path.join(holo, k + '.png'))]
    if missing: sys.exit('no hologram render for: ' + ' '.join(missing))
    with Pool() as p: p.map(export, [(s, k, os.path.join(colour, k + '.png'), os.path.join(holo, k + '.png')) for s in STYLES for k in keys] + [(s, '_blank', None, None) for s in STYLES], chunksize=4)
    print(len(keys), 'keys in', len(STYLES), 'styles')

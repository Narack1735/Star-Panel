"""Mock-up: the LIGHTS key (on) in the current MFD style and three new styles."""
import sys, numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont, ImageChops

ROOT = sys.argv[1]
OUT = sys.argv[2]
S = 576          # draw at 4x, shown at 288 (2x a 144 px key) and 144 (real size)
U = '/usr/share/fonts/truetype/ubuntu/'

def font(name, size):
    return ImageFont.truetype(U + name, size)

def lamp(d, ox, oy, k, col, w):
    """Headlamp with five beams. Origin (ox, oy) is the lamp's left-middle, k scales it."""
    # lamp body: one closed D outline (flat back, round face) on a short stem
    import math
    pts = [(ox, oy + 34 * k), (ox, oy - 34 * k), (ox + 40 * k, oy - 34 * k)]
    pts += [(ox + 40 * k + 34 * k * math.cos(math.radians(a)), oy + 34 * k * math.sin(math.radians(a))) for a in range(-90, 91, 6)]
    pts += [(ox, oy + 34 * k)]
    d.line(pts, fill=col, width=w, joint='curve')
    d.line([(ox + 14 * k, oy + 34 * k), (ox + 14 * k, oy + 58 * k)], fill=col, width=w)
    for a in (-2, -1, 0, 1, 2):
        d.line([(ox + 90 * k, oy + a * 13 * k), (ox + 190 * k, oy + a * 30 * k)], fill=col, width=w)

def ctext(d, cx, cy, s, f, fill):
    b = d.textbbox((0, 0), s, font=f)
    d.text((cx - (b[2] - b[0]) / 2 - b[0], cy - (b[3] - b[1]) / 2 - b[1]), s, font=f, fill=fill)

def glow(layer, radius, gain):
    g = layer.filter(ImageFilter.GaussianBlur(radius))
    a = np.asarray(g).astype(np.float32)
    a[..., 3] = np.clip(a[..., 3] * gain, 0, 255)
    return Image.fromarray(a.astype(np.uint8))

# ---------------------------------------------------------------- 0: current MFD
def current():
    return Image.open(f'{ROOT}/data/mfd/lights.webp').convert('RGBA').resize((S, S), Image.LANCZOS)

# ---------------------------------------------------------------- 1: cockpit steel
def nine_slice(src, size, edge):
    w = src.width
    out = Image.new('RGBA', (size, size))
    e2 = edge
    parts = [(0, edge), (edge, w - edge), (w - edge, w)]
    dst = [(0, e2), (e2, size - e2), (size - e2, size)]
    for (sy0, sy1), (dy0, dy1) in zip(parts, dst):
        for (sx0, sx1), (dx0, dx1) in zip(parts, dst):
            piece = src.crop((sx0, sy0, sx1, sy1)).resize((dx1 - dx0, dy1 - dy0), Image.LANCZOS)
            out.paste(piece, (dx0, dy0))
    return out

def steel():
    frame = Image.open(f'{ROOT}/data/steel/frame@2x.png').convert('RGBA')
    im = Image.new('RGBA', (S, S), (20, 26, 34, 255))
    im = Image.alpha_composite(im, nine_slice(frame, S, 44))
    d = ImageDraw.Draw(im)
    # recessed dark well (like the window's panels)
    well = [70, 70, S - 70, S - 70]
    d.rounded_rectangle(well, radius=14, fill=(14, 20, 29, 255), outline=(60, 70, 84, 255), width=4)
    d.line([(74, 74), (S - 74, 74)], fill=(0, 0, 0, 255), width=6)  # inner shadow lip
    # nameplate (pale engraved plate with dark lettering, as in the window)
    f = font('UbuntuMono-B.ttf', 50)
    d.rounded_rectangle([118, 100, S - 118, 166], radius=6, fill=(196, 202, 210, 255), outline=(120, 128, 138, 255), width=3)
    ctext(d, S / 2, 133, 'LIGHTS', f, (30, 36, 44, 255))
    # glyph, backlit pale steel-blue
    gl = Image.new('RGBA', (S, S))
    lamp(ImageDraw.Draw(gl), 150, 300, 1.25, (216, 225, 236, 255), 11)
    im = Image.alpha_composite(im, glow(gl, 10, 0.6))
    im = Image.alpha_composite(im, gl)
    # status bar: green pip + ON, like the window's status pills
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([170, 420, S - 170, 476], radius=28, outline=(61, 220, 151, 255), width=4, fill=(18, 40, 32, 255))
    d.ellipse([196, 436, 220, 460], fill=(61, 220, 151, 255))
    ctext(d, S / 2 + 16, 447, 'ON', font('Ubuntu-M.ttf', 38), (61, 220, 151, 255))
    return im

# ---------------------------------------------------------------- 2: glass HUD
def glass():
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    r = np.hypot(xx - S * 0.5, yy - S * 0.38) / S
    base = np.zeros((S, S, 4), np.float32)
    base[..., 0] = 4 + 10 * np.clip(0.7 - r, 0, 1)
    base[..., 1] = 8 + 26 * np.clip(0.7 - r, 0, 1)
    base[..., 2] = 14 + 38 * np.clip(0.7 - r, 0, 1)
    base[..., 3] = 255
    im = Image.fromarray(base.astype(np.uint8))
    d = ImageDraw.Draw(im)
    # glass sheen: a soft diagonal highlight
    sheen = Image.new('RGBA', (S, S))
    ImageDraw.Draw(sheen).polygon([(0, 0), (S * 0.62, 0), (0, S * 0.5)], fill=(255, 255, 255, 14))
    im = Image.alpha_composite(im, sheen.filter(ImageFilter.GaussianBlur(30)))
    cyan = (90, 225, 255, 255)
    hud = Image.new('RGBA', (S, S))
    h = ImageDraw.Draw(hud)
    # corner brackets instead of a bezel
    L, m, w = 70, 36, 5
    for (x, y, sx, sy) in [(m, m, 1, 1), (S - m, m, -1, 1), (m, S - m, 1, -1), (S - m, S - m, -1, -1)]:
        h.line([(x, y), (x + sx * L, y)], fill=cyan, width=w)
        h.line([(x, y), (x, y + sy * L)], fill=cyan, width=w)
    # thin line glyph
    lamp(h, 150, 262, 1.25, cyan, 7)
    # label and a thin rule with tick marks
    ctext(h, S / 2, 430, 'LIGHTS', font('Ubuntu-L.ttf', 56), cyan)
    h.line([(120, 476), (S - 120, 476)], fill=(90, 225, 255, 120), width=2)
    for x in range(120, S - 119, 42):
        h.line([(x, 470), (x, 482)], fill=(90, 225, 255, 120), width=2)
    h.ellipse([S / 2 - 40, 500, S / 2 - 22, 518], fill=(120, 255, 200, 255))
    ctext(h, S / 2 + 12, 510, 'ON', font('Ubuntu-R.ttf', 30), (120, 255, 200, 255))
    im = Image.alpha_composite(im, glow(hud, 14, 1.4))
    im = Image.alpha_composite(im, hud)
    return im

# ---------------------------------------------------------------- 3: retro CRT
def crt():
    green = (80, 255, 120, 255)
    im = Image.new('RGBA', (S, S), (6, 10, 6, 255))
    # rounded tube face with dark surround
    tube = Image.new('L', (S, S), 0)
    ImageDraw.Draw(tube).rounded_rectangle([26, 26, S - 26, S - 26], radius=70, fill=255)
    face = Image.new('RGBA', (S, S), (8, 22, 10, 255))
    im.paste(face, (0, 0), tube)
    txt = Image.new('RGBA', (S, S))
    t = ImageDraw.Draw(txt)
    mono = font('UbuntuMono-B.ttf', 54)
    t.text((76, 74), '> LIGHTS', font=mono, fill=green)
    lamp(t, 130, 285, 1.15, green, 12)
    t.text((76, 430), '[ ON  ]', font=font('UbuntuMono-B.ttf', 64), fill=green)
    t.rectangle([336, 440, 368, 486], fill=green)   # block cursor
    im = Image.alpha_composite(im, glow(txt, 12, 1.6))
    im = Image.alpha_composite(im, txt)
    a = np.asarray(im).astype(np.float32)
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    # scan lines and a vignette
    a[..., :3] *= np.where((yy.astype(int) // 3) % 2 == 0, 1.0, 0.72)[..., None]
    v = 1 - 0.55 * (np.hypot(xx - S / 2, yy - S / 2) / (S * 0.72)) ** 2
    a[..., :3] *= np.clip(v, 0.25, 1)[..., None]
    im = Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))
    im.putalpha(255)
    # tube edge highlight
    ImageDraw.Draw(im).rounded_rectangle([26, 26, S - 26, S - 26], radius=70, outline=(40, 60, 42, 255), width=6)
    return im

styles = [('Current MFD', current()), ('Cockpit steel', steel()), ('Glass HUD', glass()), ('Retro CRT', crt())]
big, small, pad = 288, 144, 24
W = pad + len(styles) * (big + pad)
H = pad + 40 + big + pad + small + 40
sheet = Image.new('RGB', (W, H), (28, 30, 34))
d = ImageDraw.Draw(sheet)
lab = font('Ubuntu-M.ttf', 20)
for i, (name, im) in enumerate(styles):
    x = pad + i * (big + pad)
    ctext(d, x + big / 2, pad + 14, name, lab, (220, 226, 234))
    sheet.paste(im.resize((big, big), Image.LANCZOS).convert('RGB'), (x, pad + 40))
    sheet.paste(im.resize((small, small), Image.LANCZOS).convert('RGB'), (x + (big - small) // 2, pad + 40 + big + pad))
ctext(d, W / 2, H - 20, 'top: 2x size · bottom: real key size (144 px)', font('Ubuntu-R.ttf', 16), (150, 158, 170))
sheet.save(OUT)

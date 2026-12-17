"""Careful leg correction for the character cutout.

- Works in YCbCr so brightness (Y) and colour (Cb, Cr) are adjusted separately.
- A soft 'armour' weight picks the dark, low-saturation suit and leaves gold trim, the red
  visor and bright highlights alone.
- Brightness: per-band quantile (histogram) matching of the leg armour to the chest armour,
  with lookup tables interpolated between bands so there are no steps.
- Colour: per-band shift of the armour's Cb/Cr toward the chest's.
- Changes fade in over the hips; feathered edges and size as before, plus a light sharpen
  after downscaling.
"""
import sys
import numpy as np
from PIL import Image, ImageFilter, ImageChops

src, out_path, prev_path = sys.argv[1], sys.argv[2], sys.argv[3]
im = Image.open(src); im = im.crop(im.getbbox())
a = np.asarray(im).astype(np.float64); h, w = a.shape[:2]
rgb, al = a[..., :3], a[..., 3]

def to_ycc(x):
    r, g, b = x[..., 0], x[..., 1], x[..., 2]
    y = 0.299*r + 0.587*g + 0.114*b
    return y, (b - y) * 0.564, (r - y) * 0.713
def from_ycc(y, cb, cr):
    r = y + cr / 0.713; b = y + cb / 0.564; g = (y - 0.299*r - 0.114*b) / 0.587
    return np.stack([r, g, b], -1)

Y, Cb, Cr = to_ycc(rgb)
mx, mn = rgb.max(-1), rgb.min(-1)
sat = (mx - mn) / np.maximum(mx, 1)
# hue in degrees, for spotting gold (yellow-orange) and the red visor
hue = (np.degrees(np.arctan2(np.sqrt(3) * (rgb[..., 1] - rgb[..., 2]), 2*rgb[..., 0] - rgb[..., 1] - rgb[..., 2])) + 360) % 360
warm = ((hue < 70) | (hue > 330)) & (sat > 0.25)            # gold trim, red visor
armour = np.clip((0.42 - sat) / 0.14, 0, 1) * (~warm) * np.clip((185 - Y) / 40, 0, 1) * (al > 200)
armour = np.asarray(Image.fromarray((armour * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(1.0))) / 255.0
# fence off gold trim and the visor with a soft 2-3 px margin so their edges keep their colour
warm_soft = np.asarray(Image.fromarray((warm * 255).astype(np.uint8)).filter(ImageFilter.MaxFilter(5)).filter(ImageFilter.GaussianBlur(1.0))) / 255.0
armour = armour * (1 - warm_soft)
sel = armour > 0.85                                          # pixels used for measuring

rows = np.arange(h)
Q = np.array([1, 3, 5, 10, 15, 25, 35, 50, 65, 75, 85, 90, 95, 97, 99], float)
MID = int(np.where(Q == 50)[0][0])
MID_PULL = 0.0
MAX_GAIN = 1.9    # steepest allowed tone stretch
CLARITY_RADIUS = 8   # how far each band's middle tone moves toward the chest's (0 = keep, 1 = match)
def band(y0, y1):
    m = sel.copy(); m[:int(y0)] = False; m[int(y1):] = False
    return m
cm = band(.20*h, .42*h)
chest_q = np.percentile(Y[cm], Q); chest_cb, chest_cr = Cb[cm].mean(), Cr[cm].mean()

step = .035 * h
centres, lows, highs, mids, dcb, dcr = [], [], [], [], [], []
y0 = .44 * h
while y0 < h - step / 2:
    m = band(y0, y0 + step)
    if m.sum() > 300:
        centres.append(y0 + step / 2)
        p5, p50, p95 = np.percentile(Y[m], [5, 50, 95])
        lows.append(p5); highs.append(p95); mids.append(p50)
        dcb.append(chest_cb - Cb[m].mean()); dcr.append(chest_cr - Cr[m].mean())
    y0 += step
centres = np.array(centres)
c_p5, c_p50, c_p95 = np.percentile(Y[cm], [5, 50, 95])

# fade-in weight from the hips down
fade = np.clip((rows / h - 0.46) / 0.06, 0, 1)
fade = fade * fade * (3 - 2 * fade)                          # smoothstep

# Levels per row (parameters interpolated between bands):
#   black point -> the chest's, but never lifted (already-deep blacks stay deep)
#   white point -> the chest's
#   gamma       -> middle tone moves MID_PULL of the way toward the chest's
LO = np.interp(rows, centres, lows); HI = np.interp(rows, centres, highs); MD = np.interp(rows, centres, mids)
LO_T = np.minimum(LO, c_p5); HI_T = np.maximum(HI, np.minimum(c_p95, HI * 1.10))
gain = np.clip((HI_T - LO_T) / np.maximum(HI - LO, 1), 1.0, MAX_GAIN)
HI_T = LO_T + (HI - LO) * gain
t_mid = np.clip((MD - LO) / np.maximum(HI - LO, 1), 0.05, 0.95)
mid_target = MD + MID_PULL * (c_p50 - MD)
t_goal = np.clip((mid_target - LO_T) / np.maximum(HI_T - LO_T, 1), 0.05, 0.95)
gamma = np.clip(np.log(t_goal) / np.log(t_mid), 0.6, 1.6)
t = (Y - LO[:, None]) / np.maximum(HI - LO, 1)[:, None]
tc = np.clip(t, 0, 1)
curved = tc ** gamma[:, None] + (t - tc)                     # gamma inside [black, white], linear outside
Ynew = LO_T[:, None] + curved * (HI_T - LO_T)[:, None]
# beyond the measured range, follow the slope instead of clipping
CHROMA_SHIFT = 0.6   # fraction of the colour difference to remove (contrast already adds saturation)
DCB = np.interp(rows, centres, dcb) * CHROMA_SHIFT; DCR = np.interp(rows, centres, dcr) * CHROMA_SHIFT
wgt = armour * fade[:, None]
Yo = Y + (Ynew - Y) * wgt
Cbo = Cb + DCB[:, None] * wgt
Cro = Cr + DCR[:, None] * wgt
def sep_blur(img, kernel):
    k = kernel / kernel.sum(); r = len(k) // 2
    p = np.pad(img, ((r, r), (0, 0)), mode='edge')
    img = sum(k[i] * p[i:i + img.shape[0]] for i in range(len(k)))
    p = np.pad(img, ((0, 0), (r, r)), mode='edge')
    return sum(k[i] * p[:, i:i + img.shape[1]] for i in range(len(k)))
def gauss(img, sigma):
    r = int(3 * sigma); x = np.arange(-r, r + 1); return sep_blur(img, np.exp(-x * x / (2 * sigma * sigma)))
def local_std(img, mask=None):
    box = np.ones(9)
    m1 = sep_blur(img, box); m2 = sep_blur(img * img, box)
    return np.sqrt(np.maximum(m2 - m1 * m1, 0))
base = gauss(Yo, CLARITY_RADIUS)
detail = Yo - base
ls_after = local_std(Yo, sel)
chest_ls = np.median(ls_after[cm])
kc, kv = [], []
y0 = .44 * h
while y0 < h - step / 2:
    m = band(y0, y0 + step)
    if m.sum() > 300:
        kc.append(y0 + step / 2); kv.append(np.clip(chest_ls / max(np.median(ls_after[m]), 1e-3) - 1, -0.35, 0.7))
    y0 += step
K = np.interp(rows, kc, kv) * fade
Yo = Yo + detail * K[:, None] * armour
out = np.clip(from_ycc(Yo, Cbo, Cro), 0, 255)

fixed = Image.fromarray(np.dstack([out, al]).round().astype(np.uint8), 'RGBA')
r, g, b, aa = fixed.split()
aa = aa.filter(ImageFilter.MinFilter(3)).filter(ImageFilter.GaussianBlur(2.2))
aa = ImageChops.multiply(aa, fixed.split()[3])
soft = Image.merge('RGBA', (r, g, b, aa))
pad = 6
canvas = Image.new('RGBA', (soft.width + 2*pad, soft.height + 2*pad), (0, 0, 0, 0)); canvas.paste(soft, (pad, pad))
H = 820
canvas = canvas.resize((round(canvas.width * H / canvas.height), H), Image.LANCZOS)
rgbc = canvas.convert('RGB').filter(ImageFilter.UnsharpMask(radius=1.0, percent=35, threshold=2))
canvas = Image.merge('RGBA', (*rgbc.split(), canvas.split()[3]))
canvas.save(out_path, optimize=True)
dark = Image.new('RGB', canvas.size, (0x11, 0x1a, 0x25)); dark.paste(canvas, mask=canvas.split()[3]); dark.save(prev_path)

# report
def report(img_rgba, label):
    x = np.asarray(img_rgba).astype(np.float64); hh = x.shape[0]
    y, cb, cr = to_ycc(x[..., :3]); m_mx = x[..., :3].max(-1); s = (m_mx - x[..., :3].min(-1)) / np.maximum(m_mx, 1)
    hu = (np.degrees(np.arctan2(np.sqrt(3) * (x[..., 1] - x[..., 2]), 2*x[..., 0] - x[..., 1] - x[..., 2])) + 360) % 360
    arm = (s < 0.30) & ~(((hu < 70) | (hu > 330)) & (s > 0.25)) & (x[..., 3] > 250) & (y < 150)
    gold = (hu > 25) & (hu < 65) & (s > 0.40) & (x[..., 3] > 250)
    rr = np.arange(hh)[:, None]
    print(label)
    for n, y0, y1 in [('chest', .2, .42), ('hips', .45, .58), ('thighs', .6, .75), ('shins', .75, .92), ('boots', .92, 1)]:
        m = arm & (rr >= y0*hh) & (rr < y1*hh); g_ = gold & (rr >= y0*hh) & (rr < y1*hh)
        print(f'  {n:6s} armour Y p5/p50/p95 {np.percentile(y[m], [5, 50, 95]).round(0)}  Cb {cb[m].mean():5.1f} Cr {cr[m].mean():5.1f}   gold n={g_.sum():5d} Y {y[g_].mean() if g_.any() else 0:5.1f} Cr {cr[g_].mean() if g_.any() else 0:5.1f}')
report(Image.open(src).crop(Image.open(src).getbbox()).resize((round(Image.open(src).crop(Image.open(src).getbbox()).width*820/Image.open(src).crop(Image.open(src).getbbox()).height), 820)), 'original (no correction):')
report(canvas, 'new:')

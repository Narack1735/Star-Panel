#!/usr/bin/env python3
"""Cuts the rendered window frames (tools/blender/window_frames.py) into what src/steel.rs draws.

    blender -b -P tools/blender/window_frames.py -- target/window && python3 tools/window_frames.py

data/window/<style>.png, at 2x: the four corners side by side (top left, top right, bottom left,
bottom right), then four 1024 x 40 edges that repeat: top, bottom, left, right (the sides lying down,
outer side up). The corners are 40 px, the holographic ones 64. Needs numpy and Pillow.
"""
import os
import numpy as np
from PIL import Image
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'); src = os.path.join(here, 'target', 'window'); out = os.path.join(here, 'data', 'window')

def load(n):
    import subprocess
    i = Image.open(os.path.join(src, n + '.png')); a = np.asarray(i.convert('RGBA')).astype(float) / 255
    a[..., :3] *= a[..., 3:]; h = a.shape[0] // 2; return a.reshape(h, 2, h, 2, 4).mean((1, 3))          # half size, weighted by coverage

def blur(a, r):
    k = np.exp(-np.arange(-3 * r, 3 * r + 1) ** 2 / (2 * r * r)); k /= k.sum(); p = np.pad(a, ((3 * r,) * 2, (3 * r,) * 2, (0, 0)))
    p = np.apply_along_axis(lambda v: np.convolve(v, k, 'valid'), 0, p); return np.apply_along_axis(lambda v: np.convolve(v, k, 'valid'), 1, p)

def glow(a):
    """Light spilling over: the bright parts, spread wide and narrow, added as light."""
    lit = a[..., :3] * np.clip((a[..., :3].max(-1, keepdims=True) - .25) / .5, 0, 1); s = blur(lit, 2) * .55 + blur(lit, 5) * .75 + blur(lit, 11) * .75
    h = a.shape[0]; y, x = np.mgrid[0:h, 0:h]; d = np.minimum(np.minimum(y, x), np.minimum(h - 1 - y, h - 1 - x)); s *= np.clip(d / 10, 0, 1)[..., None]   # it ends before the picture does
    s = np.clip(s, 0, 1); o = a.copy(); o[..., :3] = np.clip(a[..., :3] + s * (1 - a[..., :3]), 0, 1); o[..., 3] = np.maximum(a[..., 3], np.clip(s.max(-1) * 1.05, 0, 1)); return o

def cut(n, c):
    a = load(n); a = glow(a) if n == 'holo' else a; h = a.shape[0]; e = h - 2 * c; assert e == 1024, h
    o = np.zeros((c + 160, 1024, 4))
    for k, (y, x) in enumerate(((0, 0), (0, h - c), (h - c, 0), (h - c, h - c))): o[:c, k * c:k * c + c] = a[y:y + c, x:x + c]
    s = a.transpose(1, 0, 2)
    for k, v in enumerate((a[:40, c:c + e], a[::-1][:40, c:c + e], s[:40, c:c + e], s[::-1][:40, c:c + e])): o[c + k * 40:c + k * 40 + 40] = v
    al = o[..., 3:]; o[..., :3] = np.where(al > 0, o[..., :3] / np.maximum(al, 1e-6), 0)
    os.makedirs(out, exist_ok=True); p = os.path.join(out, n + '.png'); Image.fromarray((o.clip(0, 1) * 255).round().astype('uint8'), 'RGBA').save(p, optimize=True); print(n, os.path.getsize(p) // 1024, 'KB')

def hexes():
    """A tile of thin hexagon outlines for the holographic glass: 84 x 146, repeats both ways."""
    w, h = 84, 146; K = 4; y, x = np.mgrid[0:h * K, 0:w * K] / K; s = 46 / np.sqrt(3); best = np.full(x.shape, 9e9); second = best.copy()
    for j in range(-1, 4):
        for i in range(-1, 3):
            d = np.hypot(x - (i * w + (j % 2) * w / 2), y - j * h / 2); second = np.minimum(second, np.maximum(best, d)); best = np.minimum(best, d)
    edge = np.clip(1.15 - (second - best) / 1.6, 0, 1).reshape(h, K, w, K).mean((1, 3))
    a = np.zeros((h, w, 4)); a[..., :3] = 1; a[..., 3] = edge
    p = os.path.join(out, 'hex.png'); Image.fromarray((a * 255).round().astype('uint8'), 'RGBA').save(p, optimize=True)

hexes()
for n, c in (('hazard', 40), ('holo', 64), ('carbon', 40)):
    if os.path.exists(os.path.join(src, n + '.png')): cut(n, c)

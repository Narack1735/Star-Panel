#!/usr/bin/env python3
"""Store the deck's key pictures as WebP (data/mfd*/): about a fifth of the size of PNG, and at
quality 95 the same to the eye on a key. Only Star-Panel reads these files (OpenDeck never does).

    python3 tools/keys_to_webp.py        every PNG in data/mfd*/ becomes a .webp, and the PNG goes

tools/make_key_pictures.sh runs this as its last step. Needs Pillow.
"""
import glob, os
from PIL import Image

here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'data')
n = before = after = 0
for png in sorted(glob.glob(os.path.join(here, 'mfd*', '*.png'))):
    webp = png[:-4] + '.webp'
    Image.open(png).convert('RGB').save(webp + '.tmp', 'WEBP', quality=95, method=6)
    os.replace(webp + '.tmp', webp)
    before += os.path.getsize(png); after += os.path.getsize(webp); n += 1
    os.remove(png)
print(f'{n} pictures: {before / 1e6:.1f} MB as PNG -> {after / 1e6:.1f} MB as WebP')

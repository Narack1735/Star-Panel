#!/usr/bin/env python3
"""Draw the README's deck-style sheets from the real key renderer (no hand-made images).

    python3 -I tools/dev/draw_style_sheets.py            # after cargo build --release

Runs `star-panel --opendeck-preview` into a temp folder and lays out, one row per deck style:
  docs/images/deck-keys-vitals.png   health, oxygen, food, water, body temp, outside, radiation, air, gravity, pressure
  docs/images/deck-keys-info.png     quantum, contract, location, wallet, threat, network, ping (gauge)
Re-run after any change to the key drawing or the deck styles.
"""
import os, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, '..', '..'))
exe = os.path.join(root, 'target', 'release', 'star-panel')
out = os.path.join(root, 'docs', 'images')
STYLES = [('mfd', 'Industrial'), ('steel', 'Cockpit steel'), ('hud', 'Glass HUD'), ('crt', 'Retro CRT')]
SHEETS = {
    'deck-keys-vitals.png': ['ve_{s}_v_health', 've_{s}_v_oxygen', 've_{s}_v_food', 've_{s}_v_water', 've_{s}_v_bodytemp',
                             've_{s}_e_outside', 've_{s}_e_radiation', 've_{s}_e_air', 've_{s}_e_gravity', 've_{s}_e_pressure'],
    'deck-keys-info.png': ['info_{s}_quantum', 'info_{s}_contract', 'info_{s}_location', 'info_{s}_wallet', 'info_{s}_threat',
                           'info_{s}_perf_net', 'info_{s}_perf_ping'],
}
K, PAD, LEFT = 144, 6, 110
font = ImageFont.truetype('/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf', 15)

with tempfile.TemporaryDirectory() as tmp:
    subprocess.run([exe, '--opendeck-preview', tmp], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for name, keys in SHEETS.items():
        sheet = Image.new('RGB', (LEFT + len(keys) * (K + PAD) + PAD, len(STYLES) * (K + PAD) + PAD), (24, 26, 30))
        d = ImageDraw.Draw(sheet)
        for r, (sid, label) in enumerate(STYLES):
            y = PAD + r * (K + PAD)
            d.text((8, y + K / 2), label, font=font, fill=(210, 216, 226), anchor='lm')
            for c, k in enumerate(keys):
                p = os.path.join(tmp, k.format(s=sid) + '.png')
                if not os.path.exists(p):
                    sys.exit(f'missing preview key {p}')
                im = Image.open(p).convert('RGBA').resize((K, K), Image.LANCZOS)
                sheet.paste(im, (LEFT + c * (K + PAD), y), im)
        sheet.save(os.path.join(out, name), optimize=True)
        print('wrote', os.path.join('docs', 'images', name), sheet.size)

#!/usr/bin/env python3
"""Redraw the README's deck pictures from the real key and strip renderer (run on every build).

    python3 -I tools/dev/readme_deck_pictures.py [star-panel binary]     default: target/release/star-panel

docs/images/deck-keys-buttons.png   function keys, one row per deck style
docs/images/deck-keys-combat.png    targeting, weapons and missile keys, one row per style
docs/images/deck-keys-info.png      status keys, one row per style
docs/images/deck-style-modern.png   fifty keys in the Modern style
docs/images/strip-presets.png       the touch strip presets (the style named in STRIP)
docs/images/strip-travel-landing-combat.png   five of them: travel, landing and combat warnings
"""
import os, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

root = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'))
exe = sys.argv[1] if len(sys.argv) > 1 else os.path.join(root, 'target', 'release', 'star-panel')
out = os.path.join(root, 'docs', 'images')
STYLES = [('mfd', 'Industrial'), ('steel', 'Cockpit steel'), ('hud', 'Glass HUD'), ('crt', 'Retro CRT'), ('modern', 'Modern')]
STRIP = 'mfd'   # Industrial
BG = (16, 18, 22)
ROWS = {
    'deck-keys-buttons.png': 'pos1_gear pos2_gear pos3_vtol ship_lights pos1_doors pos2_doorlocks ship_coupled ship_gimbals ship_engup ship_autoland foot_crouch ship_gboost',
    'deck-keys-combat.png': 'ship_hostiles ship_friendlies ship_pin1 ship_reticle ship_group1 ship_mslup ship_bombimpact ship_decoy ship_noise ship_emp ship_shfront ship_qedsnare',
    'deck-keys-info.png': 'info_vital_health_0 info_vital_water_0 info_vital_bodytemp_0 info_fuel_hydrogen_0 info_fuel_quantum_0 info_warning_radr_0 info_warning_hit_0 info_warning_misl_0 info_threat__50 info_location__50 info_wallet__0 info_perf_ping_gauge',
}
MODERN = '''pos1_gear pos3_vtol ship_lights pos1_doors pos1_doorlocks ship_coupled ship_gimbals ship_flightready ship_decoy ship_noise
ship_autoland ship_atc ship_dock ship_engup ship_wpnup ship_shdup ship_shfront ship_hostiles ship_emp ship_qedsnare
ship_laserup ship_firel ship_focusall ship_tracup ship_gyro ship_tnext ship_gboost ship_lockrot ship_camera ship_zoomin
foot_crouch foot_prone foot_primary foot_sidearm foot_reload foot_grenades foot_helmet foot_mobiglas foot_interact foot_rescue
info_vital_health_0 info_vital_water_0 info_fuel_hydrogen_0 info_fuel_quantum_0 info_warning_radr_0 info_warning_hit_0 info_warning_misl_0 info_threat__50 info_location__50 info_wallet__0'''
font = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 17)

with tempfile.TemporaryDirectory() as tmp:
    subprocess.run([exe, '--opendeck-preview', tmp], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run([exe, '--strip-preview', tmp], check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    key = lambda style, name: Image.open(os.path.join(tmp, f'{style}_{name}.png')).convert('RGB')
    for sheet, names in ROWS.items():
        names = names.split()
        o = Image.new('RGB', (12 + 156 * len(names), 12 + 182 * len(STYLES)), BG)
        d = ImageDraw.Draw(o)
        for r, (style, title) in enumerate(STYLES):
            y = 8 + 182 * r
            d.text((14, y + 4), title, font=font, fill=(200, 205, 212))
            for c, n in enumerate(names):
                o.paste(key(style, n), (12 + 156 * c, y + 30))
        o.save(os.path.join(out, sheet), optimize=True)
    rows = [r.split() for r in MODERN.splitlines()]
    o = Image.new('RGB', (16 + 160 * len(rows[0]), 16 + 160 * len(rows)), BG)
    for r, names in enumerate(rows):
        for c, n in enumerate(names):
            o.paste(key('modern', n), (16 + 160 * c, 16 + 160 * r))
    o.save(os.path.join(out, 'deck-style-modern.png'), optimize=True)
    strips = Image.open(os.path.join(tmp, f'strip_sheet_{STRIP}.png')).convert('RGB')
    strips.save(os.path.join(out, 'strip-presets.png'), optimize=True)
    # sections are 140 px from y = 42: travel (5, 6), landing (7, 8), combat warning lights (9)
    strips.crop((0, 42 + 5 * 140, strips.width, 42 + 10 * 140)).save(os.path.join(out, 'strip-travel-landing-combat.png'), optimize=True)
print('redrew the README deck pictures in docs/images')

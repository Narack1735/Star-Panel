#!/usr/bin/env python3
"""Draw the Deck builder's 32-key page layouts (src/deckbuild.rs PAGES_XL) as a labelled sheet.
    python3 tools/dev/draw_deck_layouts.py deckbuilder-32key-layouts.png
    python3 tools/dev/draw_deck_layouts.py --plusxl deckbuilder-plusxl-layouts.png   (9 x 4 + the dials)"""
import re, sys
from PIL import Image, ImageDraw, ImageFont
dk = open('src/deckbuild.rs').read()
PLUSXL = '--plusxl' in sys.argv
args = [a for a in sys.argv[1:] if a != '--plusxl']
xl = dk[dk.index('const PAGES_XL'):dk.index('const XL9_COLUMN')]
pages = re.findall(r'\("(\w+)", \[(.*?)\]\),', xl, re.S)
col9 = dict(re.findall(r'\("(\w+)", \[(.*?)\]\),', dk[dk.index('const XL9_COLUMN'):dk.index('enum Dl')], re.S))
# dials, from the source: page -> six (label, turn, press)
st = open('src/strip.rs').read()
pi = open('opendeck/com.scforge.netmon.sdPlugin/pi/dial.html').read()
funcs = {w: (t.capitalize(), (re.search(rf'value="{w}">[^(]*\(([^,)]*)', pi) or [0, ''])[1], lab or '—') for w, t, lab in re.findall(r'df\("(\w+)", "([^"]+)",.*?(?:None|Some\("\w+"\)), "([^"]*)"\)', st)}
ro = open('opendeck/com.scforge.netmon.sdPlugin/pi/readout.html').read()
reads = {g: (*l.replace('Travel: automatic (quantum jump, landing, else speed)', 'Travel: automatic').split(': ', 1), 'next readout') for g, l in re.findall(r'<option value="(\w+)">(.*?)</option>', ro)}
DIALS = {p: [funcs[a] if k == 'DF' else reads[a] if k == 'DR' else ('—', '', '') for k, a in re.findall(r'(DF|DR|DN)(?:\("(\w+)"\))?', row)]
         for p, row in re.findall(r'\("(\w+)", \[(.*?)\]\),', dk[dk.index('const DIALS'):dk.index('fn dials_for')])}
F = lambda s: ImageFont.truetype('/usr/share/fonts/truetype/ubuntu/Ubuntu-M.ttf', s)
names = {'pwr_ship': 'Ship power', 'pwr_engines': 'Engines', 'pwr_shields': 'Shields', 'pwr_weapons': 'Weapons', 'flightready': 'Flight ready',
         'doorlocks': 'Door locks', 'lightamp': 'Light amp', 'portlocks': 'Port locks', 'greset': 'G reset', 'ping': 'Radar ping', 'atc': 'Request landing',
         'shfront': 'Shield F', 'shback': 'Shield B', 'shleft': 'Shield L', 'shright': 'Shield R', 'shtop': 'Shield T', 'shbottom': 'Shield Btm',
         'shreset': 'Shield reset', 'decoyup': 'Decoy +', 'decoydown': 'Decoy −', 'mslup': 'Missile +', 'msldown': 'Missile −', 'group1': 'Group 1',
         'group2': 'Group 2', 'net': 'Network', 'link': 'Link', 'hydrogen': 'H2 fuel', 'quantum': 'Quantum', 'miningmode': 'Mining mode',
         'laserswitch': 'Laser switch', 'laserup': 'Laser +', 'laserdown': 'Laser −', 'beamhilo': 'Beam hi/lo', 'module1': 'Module 1', 'module2': 'Module 2',
         'module3': 'Module 3', 'salvagemode': 'Salvage mode', 'firel': 'Fire L', 'firer': 'Fire R', 'focusall': 'Focus all', 'focusl': 'Focus L',
         'focusr': 'Focus R', 'sgimbal': 'Gimbal', 'sgimreset': 'Gimbal reset', 'spacingup': 'Spacing +', 'spacingdown': 'Spacing −', 'modl': 'Mod L',
         'modr': 'Mod R', 'tposition': 'Position', 'tmouse': 'Mouse', 'tnext': 'Next turret', 'tprev': 'Prev turret', 'texit': 'Exit turret', 'tesp': 'T-ESP',
         'tlimiter': 'Limiter', 'tlimup': 'Limit +', 'tlimdown': 'Limit −', 'subtarget': 'Sub-target', 'vtol': 'VTOL', 'esp': 'ESP', 'prox': 'Prox',
         'qdrv': 'QDRV light', 'thr': 'THR light', 'pwr': 'PWR light', 'cool': 'COOL light', 'boost': 'BOOST light', 'misl': 'MISL light', 'hit': 'HIT light',
         'shld': 'SHLD light', 'wpn': 'WPN light', 'starmap': 'Map', 'mobiglas': 'mobiGlas', 'visorwipe': 'Visor wipe',
         'thirdperson': '3rd person', 'firemode': 'Fire mode', 'grenades': 'Throwables', 'bodytemp': 'Body temp', 'gboost': 'Boost',
         'autobrake': 'Auto brake', 'lockrot': 'Lock rotation', 'lookbehind': 'Look behind', 'zoomin': 'Zoom +', 'zoomout': 'Zoom −',
         'onfoot': 'On foot', 'lower': 'Lower weapon', 'missilemode': 'Missile mode', 'gunsmode': 'Guns mode',
         'mslreset': 'Missiles reset', 'mslnext': 'Next missile', 'reticle': 'Reticle lock', 'hostiles': 'Hostiles',
         'hostilenear': 'Nearest hostile', 'friendlies': 'Friendlies', 'subreset': 'Main target', 'pin1': 'Pin 1', 'pin2': 'Pin 2',
         'pin3': 'Pin 3', 'unpinall': 'Clear pins', 'emp': 'EMP', 'qedsnare': 'QED snare', 'qedjam': 'QED jammer'}
COL = {'ship': (255, 135, 22), 'status': (255, 93, 108), 'character': (61, 220, 151), 'info': (127, 208, 255), 'connection': (180, 160, 255),
       'foot': (255, 200, 120), 'auto': (220, 226, 234), 'go': (245, 185, 66)}
K, pad, gap = 86, 5, 26
NC = 9 if PLUSXL else 8
DH = 92 if PLUSXL else 0   # dial strip + knobs under each + XL page
W = NC * (K + pad) + pad; H = 4 * (K + pad) + pad + 28 + DH
sheet = Image.new('RGB', (2 * W + gap + 20, (len(pages) + 1) // 2 * (H + 12) + 40), (24, 26, 30)); d = ImageDraw.Draw(sheet)
d.text((10, 8), ('Stream Deck + XL pages (9 x 4 + 6 dials; ninth column outlined white)   ' if PLUSXL else '32-key pages (8 x 4)   ') + 'orange = ship function, light orange = on-foot function, red = ship status, green = character, blue = game info, violet = connection, amber = page switch',
       font=F(14), fill=(210, 216, 226))
for n, (pid, body) in enumerate(pages):
    pat = r'A\("(\w+)"\)|W\("(\w+)", "(\w+)"\)|Go\("(\w+)"\)|(Empty)'
    keys = re.findall(pat, body)
    if PLUSXL:
        extra = re.findall(pat, col9.get(pid, ''))
        keys = [k for r in range(4) for k in keys[r * 8:(r + 1) * 8] + [extra[r] if r < len(extra) else ('', '', '', '', 'Empty')]]
    ox = 10 + (n % 2) * (W + gap); oy = 40 + (n // 2) * (H + 12)
    d.text((ox, oy), 'SP ' + names.get(pid, pid.capitalize()), font=F(16), fill=(240, 244, 248))
    for i, (a, wa, ww, go, emp) in enumerate(keys):
        x = ox + pad + (i % NC) * (K + pad); y = oy + 26 + (i // NC) * (K + pad)
        if PLUSXL and i % NC == 8:
            d.rounded_rectangle([x - 3, y - 3, x + K + 3, y + K + 3], 10, outline=(235, 238, 244), width=1)
        if emp:
            d.rounded_rectangle([x, y, x + K, y + K], 8, outline=(50, 56, 66)); continue
        c = COL['auto' if a else ('go' if go else wa)]
        d.rounded_rectangle([x, y, x + K, y + K], 8, fill=(14, 18, 26), outline=c, width=2)
        lab = 'Auto profile' if a else ('Go: ' + names.get(go, go.capitalize()) if go else names.get(ww, ww.capitalize()))
        lines, cur = [], ''
        for w_ in lab.split(' '):
            t = (cur + ' ' + w_).strip()
            if d.textlength(t, font=F(13)) > K - 8 and cur:
                lines.append(cur); cur = w_
            else:
                cur = t
        lines.append(cur)
        for j, l in enumerate(lines):
            tw = d.textlength(l, font=F(13))
            d.text((x + (K - tw) / 2, y + K / 2 - 8 * len(lines) + 16 * j), l, font=F(13), fill=c)
    if PLUSXL:
        # touch strip (one 200 x 100 segment per dial, drawn to scale) and the dials under it
        sy = oy + 26 + 4 * (K + pad) + 2; sw = (W - 2 * pad) / 6
        for j, (lab, turn, press) in enumerate(DIALS.get(pid, [])):
            sx = ox + pad + j * sw
            d.rounded_rectangle([sx + 2, sy, sx + sw - 2, sy + 40], 5, fill=(10, 14, 20), outline=(70, 80, 96))
            d.text((sx + 8, sy + 3), lab, font=F(13), fill=(255, 135, 22) if press != 'next readout' else (127, 208, 255))
            while d.textlength(turn, font=F(11)) > sw - 14:
                turn = turn.rstrip('…').rsplit(' · ' if ' · ' in turn else ' ', 1)[0] + ' …'
            d.text((sx + 8, sy + 21), turn, font=F(11), fill=(170, 178, 190))
            cx = sx + sw / 2
            d.ellipse([cx - 13, sy + 45, cx + 13, sy + 71], fill=(40, 44, 52), outline=(120, 128, 140), width=2)
            if press and press != '—':
                t = 'press: ' + press
                d.text((cx - d.textlength(t, font=F(10)) / 2, sy + 74), t, font=F(10), fill=(140, 148, 160))
sheet.save(args[0] if args else 'deckbuilder-32key-layouts.png')

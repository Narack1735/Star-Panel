"""Put the modern_icons.py renders on a key face: dark anodised bezel, recessed backdrop, bloom
round the glowing parts, and the legend in cockpit lettering.

    python3 tools/blender/modern_icons_post.py <render dir> <out dir> [size]    key pictures to look at
    python3 tools/blender/modern_icons_post.py <render dir> --plugin            data/mfd_modern/ for the
        plugin: 144 px without the names (src/modern.rs draws those live, in the state's colour),
        the empty face as _blank.png, and the names in labels.tsv
"""
import os, sys
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

src, out, size = sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 288
PLUGIN = out == '--plugin'
if PLUGIN: out, size = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'data', 'mfd_modern'), 144
os.makedirs(out, exist_ok=True)
W = 576   # drawn at this size, then scaled down
LABEL = dict(
    landing='GEAR', gear_down='GEAR DOWN', gear_up='GEAR UP', gear_deploying='DEPLOYING', gear_retracting='RETRACTING',
    vtol='VTOL', vtol_on='VTOL ON', vtol_off='VTOL OFF', vtol_deploying='VTOL ON…', vtol_retracting='VTOL OFF…',
    config='CONFIG', lights='LIGHTS', coupled='COUPLED', ready='FLT READY', cruise='CRUISE', esp='ESP', prox='PROX', lightamp='LIGHT AMP', f_map='MAP', master='MASTER', limiter='LIMITER', greset='G RESET',
    doors='DOORS', doors_open='DOORS OPEN', doors_closed='DOORS SHUT', locks='LOCKS', locks_locked='LOCKED', locks_unlocked='UNLOCKED', accept='ACCEPT', reject='REJECT', atc='ATC', autoland='AUTOLAND', dock='DOCK', portlocks='PORT LOCK',
    power='POWER', engines='ENGINES', weapons='WEAPONS', throttleup='THROTTLE +', throttledown='THROTTLE −', pwrreset='PWR RESET', engup='ENGINES +', engdown='ENGINES −', wpnup='WEAPONS +', wpndown='WEAPONS −', shdup='SHIELDS +', shddown='SHIELDS −',
    shields='SHIELDS', shfront='FRONT', shback='BACK', shleft='LEFT', shright='RIGHT', shtop='TOP', shbottom='BOTTOM', shreset='SHLD RESET',
    missilemode='MISSILES', gunsmode='GUNS', decoy='DECOY', scan='SCAN', ping='RADAR PING', gimbals='GIMBALS', gimbals_locked='GIMBALS',
    hostiles='HOSTILES', hostilenear='NEAREST', friendlies='FRIENDLIES', attackers='ATTACKERS', subtarget='SUB-TARGET', subreset='MAIN TGT', reticle='RETICLE', unlock='UNLOCK', hail='HAIL', lookahead='LOOK AHEAD',
    pin1='PIN 1', pin2='PIN 2', pin3='PIN 3', unpinall='CLEAR PINS',
    piplag='LEAD / LAG', pipsingle='PIP / GUN', preclines='PREC LINES', pipfade='PIP FADE', magnify='MAGNIFY', convup='CONVERGE +', convdown='CONVERGE −', stagger='STAGGERED',
    group1='GROUP 1', group2='GROUP 2', group3='GROUP 3', group4='GROUP 4', mslup='MISSILES +', msldown='MISSILES −', mslnext='NEXT MSL', mslreset='MSL RESET',
    bombimpact='IMPACT PT', bombrangeup='RANGE +', bombrangedown='RANGE −', bombrangereset='RNG RESET',
    emp='EMP', qedjam='QED JAM', qedsnare='QED SNARE', noise='NOISE', decoyup='DECOY +', decoydown='DECOY −', panic='PANIC',
    miningmode='MINING', laserswitch='SWITCH LSR', laserup='LASER +', laserdown='LASER −', module1='MODULE 1', module2='MODULE 2', module3='MODULE 3', beamhilo='BEAM HI/LO', jettison='JETTISON',
    salvagemode='SALVAGE', firel='FIRE LEFT', firer='FIRE RIGHT', fracture='FRACTURE', disint='DISINTEGRATE', focusall='FOCUS ALL', focusl='FOCUS L', focusr='FOCUS R', sgimbal='GIMBAL', sgimreset='GIMB RESET',
    spacingup='SPACING +', spacingdown='SPACING −', modl='MODIFIER L', modr='MODIFIER R', tracup='TRACTOR +', tracdown='TRACTOR −', tracdetach='DETACH',
    gyro='GYRO', recenter='RECENTER', tposition='POSITION', tnext='NEXT TURRET', tprev='PREV TURRET', texit='EXIT TURRET', tmouse='MOUSE', tesp='TURRET ESP', tlimiter='TURN LIMIT', tlimup='TURN LIM +', tlimdown='TURN LIM −',
    g_horn='HORN', g_brake='BRAKE', g_autobrake='AUTO BRAKE', g_gboost='BOOST', g_lockrot='LOCK P / Y', g_camera='CAMERA', g_freelook='FREELOOK', g_lookbehind='LOOK BEHIND', g_zoomin='ZOOM +', g_zoomout='ZOOM −',
    f_mobiglas='MOBIGLAS', f_inventory='INVENTORY', f_flashlight='FLASHLIGHT', f_helmet='HELMET', f_visorwipe='VISOR WIPE', f_thirdperson='3RD PERSON', f_pit='PIT MENU', f_interact='INTERACT', f_emotes='EMOTES', f_recall='RECALL', f_corpse='CLR MARKER',
    f_crouch='CROUCH', f_prone='PRONE', f_walk='WALK', f_primary='PRIMARY', f_secondary='SECONDARY', f_sidearm='SIDEARM', f_melee='MELEE', f_gadget='GADGET', f_unarmed='UNARMED', f_reload='RELOAD', f_holster='HOLSTER', f_firemode='FIRE MODE', f_lower='LOWER WPN',
    f_underbarrel='UNDERBARREL', f_customize='CUSTOMIZE', f_zeroup='ZERO +', f_zerodown='ZERO −', f_repool='REPOOL', f_nextweapon='NEXT WPN', f_prevweapon='PREV WPN', f_inspect='INSPECT', f_drop='DROP', f_grenades='THROWABLES', f_consumables='CONSUMABLES', f_rescue='RESCUE',
    qdrive='QUANTUM', quantummode='QT MODE', flightmode='FLIGHT', refuelmode='REFUEL', modenext='MODE +', modeprev='MODE −', gsafe='G-SAFE', scannow='SCAN',
    scanfocusup='FOCUS +', scanfocusdown='FOCUS −', loadarea='LOAD AREA', turret1='TURRET 1', turret2='TURRET 2', turret3='TURRET 3', beamaxis='BEAM AXIS', headrecenter='HEAD CTR')
FONT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'data', 'fonts', 'modern-keys.ttf')   # as src/modern.rs

def vgrad(top, bottom, h=W, w=W):
    g = Image.linear_gradient('L').resize((w, h)); return Image.composite(Image.new('RGB', (w, h), bottom), Image.new('RGB', (w, h), top), g)

def rounded(box, r):
    m = Image.new('L', (W, W), 0); ImageDraw.Draw(m).rounded_rectangle(box, r, fill=255); return m

def face():
    """Bezel and backdrop."""
    k = Image.new('RGB', (W, W), (0, 0, 0))
    k.paste(vgrad((74, 79, 86), (26, 28, 32)), mask=rounded((4, 4, W - 5, W - 5), 58))          # lit upper edge
    k.paste(vgrad((46, 50, 55), (34, 37, 41)), mask=rounded((10, 10, W - 11, W - 11), 52))       # face
    noise = Image.effect_noise((W, W), 6).convert('L'); m = rounded((10, 10, W - 11, W - 11), 52)
    k = Image.composite(ImageChops.add(k, Image.merge('RGB', [noise] * 3), 1, -128), k, m)
    k.paste(vgrad((6, 7, 8), (70, 75, 82)), mask=rounded((28, 28, W - 29, W - 29), 38))          # step down
    k.paste((0, 0, 0), mask=rounded((32, 32, W - 33, W - 33), 34))
    bg = vgrad((26, 33, 41), (9, 11, 14)); spot = Image.new('L', (W, W), 0); ImageDraw.Draw(spot).ellipse((60, 10, W - 60, 420), fill=120)
    bg = Image.composite(Image.new('RGB', (W, W), (58, 74, 90)), bg, spot.filter(ImageFilter.GaussianBlur(80)))
    k.paste(bg, mask=rounded((35, 35, W - 36, W - 36), 31)); return k

LAMP = dict(green=(61, 220, 151), red=(255, 72, 84), yellow=(250, 200, 60), off=None)   # as mfd.rs

def key(name, lamp=None):
    """lamp: draw the state as the plugin will: the name and the line under it in the state's
    colour (None = the plain picture, as for keys that have no state)."""
    k = face(); well = rounded((35, 35, W - 36, W - 36), 31)
    m = Image.open(os.path.join(src, name + '.png')).convert('RGBA'); s = 506; m = m.resize((s, s), Image.LANCZOS)
    layer = Image.new('RGBA', (W, W)); layer.paste(m, ((W - s) // 2, -9))
    # soft shadow behind, so it stands clear of the backdrop
    sh = Image.new('L', (W, W), 0); sh.paste(layer.getchannel('A').point(lambda a: a * 0.75), (10, 16)); sh = sh.filter(ImageFilter.GaussianBlur(16))
    k = Image.composite(Image.new('RGB', (W, W), (2, 3, 4)), k, ImageChops.multiply(sh, well))
    k = Image.composite(Image.alpha_composite(k.convert('RGBA'), layer).convert('RGB'), k, well)
    # bloom: only the saturated, bright parts (flames, lamps, beams)
    rgb = Image.new('RGB', (W, W)); rgb.paste(layer.convert('RGB'), mask=layer.getchannel('A')); _, sat, val = rgb.convert('HSV').split()
    hot = ImageChops.multiply(sat.point(lambda v: 255 if v > 120 else max(0, (v - 70) * 5)), val.point(lambda v: max(0, (v - 205) * 5)))
    glow = Image.new('RGB', (W, W)); glow.paste(rgb, mask=hot)
    for r, a in ((9, 0.55), (30, 0.65)):
        k = Image.composite(ImageChops.screen(k, glow.filter(ImageFilter.GaussianBlur(r)).point(lambda v, a=a: int(v * a))), k, well)
    # legend strip
    strip = Image.new('L', (W, W), 0); ImageDraw.Draw(strip).rectangle((35, 438, W - 36, W - 36), fill=215); strip = ImageChops.multiply(strip.filter(ImageFilter.GaussianBlur(7)), well)
    k = Image.composite(Image.new('RGB', (W, W), (7, 9, 11)), k, strip)
    if lamp == 'off': k = Image.composite(k.point(lambda v: int(v * 0.42)), k, well)   # the picture dims, the name doesn't
    if PLUGIN: return k.convert('RGBA')
    d = ImageDraw.Draw(k); t = LABEL.get(name, name.upper()); fs = 76
    while ImageFont.truetype(FONT, fs).getlength(t) > W - 100: fs -= 2
    d.text((W / 2, 480), t, font=ImageFont.truetype(FONT, fs), fill=LAMP['red' if lamp == 'off' else lamp] if lamp else (236, 240, 238), anchor='mm')
    if lamp:
        bar = Image.new('L', (W, W), 0); ImageDraw.Draw(bar).rounded_rectangle((W / 2 - 92, 517, W / 2 + 92, 531), 7, fill=255); c = LAMP['red' if lamp == 'off' else lamp]
        k = ImageChops.screen(k, Image.composite(Image.new('RGB', (W, W), c), Image.new('RGB', (W, W)), bar.filter(ImageFilter.GaussianBlur(14)).point(lambda v: int(v * 0.8))))
        k.paste(c, mask=bar)
    a = rounded((4, 4, W - 5, W - 5), 58); k = k.convert('RGBA'); k.putalpha(a); return k

for f in sorted(os.listdir(src)) if __name__ == '__main__' else ():
    n = f[:-4]
    if f.endswith('.png') and n in LABEL:
        key(n).resize((size, size), Image.LANCZOS).save(os.path.join(out, f))
if __name__ == '__main__' and PLUGIN:
    well = rounded((35, 35, W - 36, W - 36), 31); strip = Image.new('L', (W, W), 0); ImageDraw.Draw(strip).rectangle((35, 438, W - 36, W - 36), fill=215)
    blank = Image.composite(Image.new('RGB', (W, W), (7, 9, 11)), face(), ImageChops.multiply(strip.filter(ImageFilter.GaussianBlur(7)), well))
    blank.resize((size, size), Image.LANCZOS).save(os.path.join(out, '_blank.png'))
    for f in os.listdir(out):
        if f.endswith('.png'): p = os.path.join(out, f); Image.open(p).convert('RGB').save(p, optimize=True)
    with open(os.path.join(out, 'labels.tsv'), 'w', encoding='utf-8') as fh: fh.writelines(f'{k}\t{v}\n' for k, v in LABEL.items())

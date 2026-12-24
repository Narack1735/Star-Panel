#!/usr/bin/env python3
"""Build data/keybinds.json: the game's control actions and their default bindings, in the game's
own words, for the Keybinds page (your actionmaps.xml is laid over them in the app).

    python3 -I tools/gen_keybinds.py "<StarCitizen>/PTU/Data.p4k" "<SCFORGE Data>/game_data/PTU/global.ini"

The defaults are Data/Libs/Config/defaultProfile.xml in Data.p4k (CryXML, read with StarBreaker):
  <actionmap name="spaceship_power" UILabel="@ui_CGSpaceFlightPower" UICategory="@ui_CCSpaceFlight">
    <action name="v_power_toggle" activationMode="press" keyboard="u" joystick=" " mouse=" "
            UILabel="@ui_CIPowerToggle" UIDescription="@ui_CIPowerToggleDesc"/>
Only actions with a label are kept: the rest don't appear in the game's controls menu either.
An input is written as the game writes rebinds: kb1_u, js1_button3, mo1_mouse1, gp1_a.

Output: {"schema": 1,
         "groups":  ["Flight - Power", …],                         game order; maps with one label are one group
         "actions": [{"map": …, "name": "v_power_toggle", "group": 19, "label": "Toggle Power - All",
                      "text": "…", "how": "tap" | "hold" | "double", "inputs": ["kb1_u"]}]}
"""
import glob, json, os, subprocess, sys, tempfile
import xml.etree.ElementTree as ET

p4k, ini_path = sys.argv[1], sys.argv[2]
here = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..')
out = sys.argv[3] if len(sys.argv) > 3 else os.path.join(here, 'data', 'keybinds.json')
cli = os.environ.get('STARBREAKER') or os.path.join(here, '..', '.starbreaker', '0.4.0', 'squashfs-root', 'usr', 'bin', 'starbreaker-cli')

loc = {}
with open(ini_path, encoding='utf-8-sig', errors='replace') as fh:
    for line in fh:
        k, sep, v = line.rstrip('\r\n').partition('=')
        if sep:
            loc[k.split(',')[0].lower()] = v

def L(key):
    if not key or not key.startswith('@'):
        return None
    v = loc.get(key[1:].lower())
    return v.replace('\xa0', ' ').replace('\\n', ' ').strip() if v and v.strip() and not v.startswith('@') else None

with tempfile.TemporaryDirectory() as tmp:
    subprocess.run([cli, 'p4k', 'extract', '--p4k', p4k, '-o', tmp, '--filter', 'Data/Libs/Config/defaultProfile.xml'], check=True, capture_output=True)
    raw = glob.glob(os.path.join(tmp, '**', 'defaultProfile.xml'), recursive=True)[0]
    subprocess.run([cli, 'cryxml', 'convert', raw, os.path.join(tmp, 'default.xml')], check=True, capture_output=True)
    root = ET.parse(os.path.join(tmp, 'default.xml')).getroot()

def how(mode, label):
    m, l = (mode or '').lower(), label.lower()
    if 'double' in m:
        return 'double'
    if any(w in m for w in ('hold', 'long', 'delayed')) or '(hold)' in l or 'long press' in l:
        return 'hold'
    return 'tap'

MODS = ('lshift', 'rshift', 'lctrl', 'rctrl', 'lalt', 'ralt')

def canon(dev, v):
    """kb1_lalt+f6 whichever way round the profile has it; a mouse button under "keyboard" is mo1_."""
    parts = [p.strip().lower() for p in v.split('+') if p.strip()]
    mods = [m for m in MODS if m in parts and len(parts) > 1]
    rest = [p for p in parts if p not in mods]
    if dev == 'kb1_' and rest and rest[-1].startswith(('mouse', 'mwheel', 'maxis')):
        dev = 'mo1_'
    return dev + '+'.join(mods + rest)

groups, actions, seen = [], [], set()
for am in root.iter('actionmap'):
    glabel = L(am.get('UILabel'))
    for a in am.findall('action'):
        label = L(a.get('UILabel'))
        if not label or (am.get('name'), a.get('name')) in seen:
            continue
        seen.add((am.get('name'), a.get('name')))
        inputs = []
        for attr, dev in (('keyboard', 'kb1_'), ('mouse', 'mo1_'), ('joystick', 'js1_'), ('gamepad', 'gp1_')):
            v = (a.get(attr) or '').strip()
            if v:
                inputs.append(canon(dev, v))
        glabel = glabel or am.get('name').replace('_', ' ').capitalize()
        if glabel not in groups:   # several action maps share a label ("On Foot - All"): one group
            groups.append(glabel)
        actions.append(dict(map=am.get('name'), name=a.get('name'), group=groups.index(glabel), label=label,
                            text=L(a.get('UIDescription')) or '', how=how(a.get('activationMode'), label), inputs=inputs))

with open(out, 'w', encoding='utf-8') as fh:
    json.dump({'schema': 1, 'groups': groups, 'actions': actions}, fh, ensure_ascii=False, separators=(',', ':'))
print(f'{len(actions)} actions in {len(groups)} groups -> {out}')

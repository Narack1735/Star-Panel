"""Model a VIRPIL Constellation ALPHA Prime grip in Blender and render it in the style of a technical
drawing (front and side, orthographic, light body with outlines), for Star-Panel's stick diagrams.

    blender -b -P tools/blender/model_vpc_alpha_prime.py -- <out_dir> [--left]

Star-Panel's own model, not VIRPIL's: the outlines come from landmarks measured on VIRPIL's published
dimension drawing (215 mm tall, 90 mm across the head, 70 mm mount), the controls' places from their
published button map. The body is the overlap of the front and side outlines, rounded off; hats,
ministick, triggers, brake lever, wheel and base are separate parts.

Axes: X forward (trigger side), Y to the pilot's left (the right-hand grip's thumb side), Z up; mm.
Writes <out_dir>/front.png, side.png and controls.json (each control's place in both pictures, in pixels).
"""
import bpy, bmesh, json, math, os, sys
from mathutils import Vector

argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
out = os.path.abspath(argv[0] if argv else 'target/sticks/vpc_alpha_prime')
LEFT = '--left' in argv
os.makedirs(out, exist_ok=True)

# ---------------------------------------------------------------- landmarks (drawing pixels -> mm)
# VIRPIL's dimension drawing: front view x 555..720, side view x 285..526, both y 195 (top) .. 575 (bottom)
MM = 215.0 / 380.0
def fz(py): return (575 - py) * MM                 # height above the bottom of the knob
def fy(px): return -(px - 664) * MM                # front view (from behind): across, 0 at the head's middle; the pilot's right is -Y
def sx(px): return (px - 410) * MM                 # side view: forward, 0 at the grip's back

def bez(p0, p1, p2, p3, n=16):
    return [((1-t)**3*p0[0]+3*(1-t)**2*t*p1[0]+3*(1-t)*t*t*p2[0]+t**3*p3[0], (1-t)**3*p0[1]+3*(1-t)**2*t*p1[1]+3*(1-t)*t*t*p2[1]+t**3*p3[1]) for t in [i/n for i in range(n)]]

def outline(segs):
    pts = []
    for s in segs:
        pts += s if isinstance(s, list) else [s]
    return pts

# front: head and body (without the side module), in drawing pixels
FRONT = outline([bez((608,238),(606,206),(640,196),(664,196)), bez((664,196),(696,196),(722,206),(720,238)),
                 bez((720,238),(720,268),(712,290),(704,306)), bez((704,306),(698,330),(700,380),(694,452)),
                 (694,462), (618,462), bez((618,452),(612,400),(626,340),(620,320)), bez((620,320),(612,300),(608,270),(608,238))])
# side: body with the hood over the trigger
SIDE = outline([bez((300,455),(296,400),(300,340),(340,305)), bez((340,305),(370,280),(392,262),(410,232)),
                bez((410,232),(424,200),(452,190),(478,206)), bez((478,206),(512,228),(526,300),(512,336)),
                bez((512,336),(504,352),(488,350),(478,336)), bez((478,336),(462,320),(452,330),(446,346)),
                bez((446,346),(430,376),(420,420),(412,455)), (412,462), (300,462)])

# ---------------------------------------------------------------- scene
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.unit_settings.scale_length = 0.001

def prism(name, pts2d, axis, half):
    """Extrude a closed outline: axis 'y' -> outline in X/Z, extruded along Y; 'x' -> outline in Y/Z."""
    bm = bmesh.new()
    verts = []
    for a, z in pts2d:
        co = (a, -half, z) if axis == 'y' else (-half, a, z)
        verts.append(bm.verts.new(co))
    face = bm.faces.new(verts)
    d = Vector((0, 2 * half, 0)) if axis == 'y' else Vector((2 * half, 0, 0))
    ext = bmesh.ops.extrude_face_region(bm, geom=[face])
    bmesh.ops.translate(bm, vec=d, verts=[v for v in ext['geom'] if isinstance(v, bmesh.types.BMVert)])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    scene.collection.objects.link(ob)
    return ob

def apply_all(ob):
    bpy.context.view_layer.objects.active = ob
    for m in list(ob.modifiers):
        bpy.ops.object.modifier_apply(modifier=m.name)

side = prism('body', [(sx(x), fz(y)) for x, y in SIDE], 'y', 60)
front = prism('cut', [(fy(x), fz(y)) for x, y in FRONT], 'x', 120)
b = side.modifiers.new('front', 'BOOLEAN'); b.operation = 'INTERSECT'; b.object = front; b.solver = 'EXACT'
apply_all(side)
bpy.data.objects.remove(front)
r = side.modifiers.new('round', 'REMESH'); r.mode = 'VOXEL'; r.voxel_size = 1.2
s = side.modifiers.new('smooth', 'LAPLACIANSMOOTH'); s.lambda_factor = 2.0; s.iterations = 12
apply_all(side)
body = side

# ---------------------------------------------------------------- materials (contrast for a light page)
def material(name, rgb, rough=0.5, metal=0.0, emit=None, strength=0.0):
    m = bpy.data.materials.new(name); m.use_nodes = True
    p = m.node_tree.nodes.get('Principled BSDF')
    p.inputs['Base Color'].default_value = (*rgb, 1)
    p.inputs['Roughness'].default_value = rough
    p.inputs['Metallic'].default_value = metal
    if emit:
        p.inputs['Emission Color'].default_value = (*emit, 1)
        p.inputs['Emission Strength'].default_value = strength
    return m

SHELL = material('shell', (0.70, 0.71, 0.73), 0.5)
DARK = material('controls', (0.07, 0.075, 0.085), 0.55)
RUBBER = material('panel', (0.16, 0.17, 0.19), 0.8)
METAL = material('metal', (0.42, 0.44, 0.47), 0.35, 0.85)
LIGHT_C = material('light_cyan', (0.2, 0.75, 0.95), 0.4, 0, (0.15, 0.7, 1.0), 4.0)
LIGHT_M = material('light_magenta', (0.95, 0.3, 0.75), 0.4, 0, (1.0, 0.25, 0.7), 4.0)
body.data.materials.append(SHELL)

def mat(ob, m):
    ob.data.materials.clear(); ob.data.materials.append(m)
    for poly in ob.data.polygons:
        poly.use_smooth = True
    return ob

def cyl(name, r, depth, loc, rot=(0, 0, 0), verts=48, m=DARK, bevel=0.25):
    bpy.ops.mesh.primitive_cylinder_add(vertices=verts, radius=r, depth=depth, location=loc, rotation=rot)
    ob = bpy.context.object; ob.name = name
    if bevel:
        bev = ob.modifiers.new('b', 'BEVEL'); bev.width = min(r, depth) * bevel; bev.segments = 3; bev.limit_method = 'ANGLE'
    return mat(ob, m)

def torus(name, R, r, loc, rot, m=DARK):
    bpy.ops.mesh.primitive_torus_add(major_radius=R, minor_radius=r, location=loc, rotation=rot, major_segments=48, minor_segments=12)
    ob = bpy.context.object; ob.name = name
    return mat(ob, m)

def box(name, size, loc, m=DARK, bevel=0.8, rot=(0, 0, 0)):
    bpy.ops.mesh.primitive_cube_add(size=1, location=loc, rotation=rot)
    ob = bpy.context.object; ob.name = name; ob.scale = size
    bpy.ops.object.transform_apply(scale=True)
    if bevel:
        bev = ob.modifiers.new('b', 'BEVEL'); bev.width = bevel; bev.segments = 3
    return mat(ob, m)

BACK = (0, math.pi / 2, 0)   # a part facing the pilot (axis along X)

# the thumb plate faces the pilot: up and back. Controls sit on the head's back surface; their places
# (drawing pixels, front view) and the head's back edge at that height give their 3D position
def back_px(py):
    """The grip's back edge at that height in the side outline (drawing pixels)."""
    best = None
    for (x0, y0), (x1, y1) in zip(SIDE, SIDE[1:] + SIDE[:1]):
        if (y0 - py) * (y1 - py) <= 0 and y0 != y1:
            x = x0 + (x1 - x0) * (py - y0) / (y1 - y0)
            best = x if best is None else min(best, x)
    return best if best is not None else 404

def on_plate(px, py, raise_mm=1.5):
    return Vector((sx(back_px(py)) - raise_mm, fy(px), fz(py)))

controls = {}

def hat(name, px, py, r_px):
    """A 4-way hat with push: bezel ring, dark cap, four direction nubs."""
    p = on_plate(px, py); r = r_px * MM
    torus(name + '_bezel', r * 1.05, 1.1, p + Vector((0.8, 0, 0)), BACK, METAL)
    cyl(name, r * 0.8, 7, p - Vector((2.2, 0, 0)), BACK, verts=8, m=DARK, bevel=0.18)
    for a in range(4):
        ang = a * math.pi / 2
        q = p - Vector((5.6, -math.cos(ang) * r * 0.48, -math.sin(ang) * r * 0.48))
        box(name + f'_nub{a}', (1.6, 2.2, 2.2), q, DARK, 0.5)
    cyl(name + '_centre', r * 0.22, 1.2, p - Vector((5.8, 0, 0)), BACK, m=METAL, bevel=0)
    controls[name] = p

def stick(name, px, py, r_px):
    """The analog ministick: a thumb cap on a short boot."""
    p = on_plate(px, py); r = r_px * MM
    torus(name + '_bezel', r * 1.05, 1.1, p + Vector((0.8, 0, 0)), BACK, METAL)
    cyl(name + '_boot', r * 0.55, 6, p - Vector((2, 0, 0)), BACK, m=RUBBER)
    cap = cyl(name, r * 0.85, 3.5, p - Vector((6, 0, 0)), BACK, verts=48, m=DARK, bevel=0.4)
    for k in range(12):  # grip ridges on the cap
        ang = k * math.pi / 6
        box(name + f'_rib{k}', (0.6, 0.8, r * 0.5), p - Vector((7.9, -math.cos(ang) * r * 0.5, -math.sin(ang) * r * 0.5)), METAL, 0, rot=(ang, 0, 0))
    controls[name] = p

def button(name, px, py, r_px, raise_mm=1.5):
    p = on_plate(px, py, raise_mm); r = r_px * MM
    torus(name + '_bezel', r * 1.15, 0.8, p + Vector((0.6, 0, 0)), BACK, METAL)
    cyl(name, r, 3.5, p - Vector((1.2, 0, 0)), BACK, m=DARK, bevel=0.35)
    controls[name] = p

# thumb cluster (VIRPIL's button map: ministick 6, top button 7, hats 8-12 and 14-18, button 13, rocker 19-22)
stick('ministick', 635, 228, 13)
hat('hat_top', 686, 228, 13)
button('button_13', 636, 266, 8)
hat('hat_right', 684, 266, 13)
button('button_top', 664, 213, 4.5)
# the lower rocker: an oval pointer with up / down and a two-stage press
rp = on_plate(650, 300)
box('rocker', (4, 9, 13), rp - Vector((1.5, 0, 0)), DARK, 2.5)
torus('rocker_bezel', 7, 0.8, rp + Vector((0.8, 0, 0)), BACK, METAL)
controls['rocker'] = rp

# side module (thumb side): a rounded housing off the head's side, its 5-way hat facing the pilot
mod_c = Vector((sx(back_px(257)) + 5, fy(584), fz(258)))
mod = box('side_module', (24, 30, 28), mod_c, SHELL, 7)
mod.modifiers.new('s', 'SUBSURF').levels = 2
hp = mod_c + Vector((-13.5, 2, 0))
torus('side_hat_bezel', 9.2, 1.2, hp + Vector((0.8, 0, 0)), BACK, METAL)
cyl('side_hat', 7.5, 7, hp - Vector((2.2, 0, 0)), BACK, verts=8, m=DARK, bevel=0.18)
for a in range(4):
    ang = a * math.pi / 2
    box(f'side_hat_nub{a}', (1.6, 2.4, 2.4), hp - Vector((5.6, -math.cos(ang) * 4.2, -math.sin(ang) * 4.2)), DARK, 0.5)
controls['side_hat'] = hp

# side wheel (28-30) on the pilot's right of the head: a knurled wheel in a ring
wp = Vector((sx(486), fy(720) - 2, fz(286)))
torus('wheel_ring', 8.6, 1.4, wp + Vector((0, 1.0, 0)), (math.pi / 2, 0, 0), METAL)
wheel = cyl('wheel', 7.0, 6, wp - Vector((0, 1.5, 0)), (math.pi / 2, 0, 0), verts=36, m=DARK, bevel=0.2)
for k in range(18):
    ang = k * math.tau / 18
    box(f'wheel_knurl{k}', (0.9, 6.2, 0.9), wp - Vector((-math.cos(ang) * 7.1, 1.5, -math.sin(ang) * 7.1)), DARK, 0, rot=(0, -ang, 0))
controls['wheel'] = wp

# light bar along the hood's top edge, and the grip panel's lighting slots (VIRPIL's RGB zones)
def curve_strip(name, pts_xz, y, radius, m):
    cd = bpy.data.curves.new(name, 'CURVE'); cd.dimensions = '3D'; cd.bevel_depth = radius; cd.bevel_resolution = 4
    sp = cd.splines.new('POLY'); sp.points.add(len(pts_xz) - 1)
    for k, (x, z) in enumerate(pts_xz):
        sp.points[k].co = (x, y, z, 1)
    ob = bpy.data.objects.new(name, cd); scene.collection.objects.link(ob)
    ob.data.materials.append(m)
    return ob
hood = bez((470,200),(490,206),(502,222),(508,240), 12) + bez((508,240),(520,268),(522,300),(514,330), 16)
for y in (-38 * 0.5, 38 * 0.5):
    curve_strip('light_bar', [(sx(x) + 0.3, fz(py) + 0.4) for x, py in hood], y, 1.1, LIGHT_C)
# grip panel: a dark, slightly raised panel on each side with slanted light slots
PANEL = [(326,330),(384,316),(388,436),(330,446)]
def front_edges(py):
    """The front outline's left and right edges at that height (drawing pixels)."""
    xs = []
    for (x0, y0), (x1, y1) in zip(FRONT, FRONT[1:] + FRONT[:1]):
        if (y0 - py) * (y1 - py) <= 0 and y0 != y1:
            xs.append(x0 + (x1 - x0) * (py - y0) / (y1 - y0))
    return min(xs), max(xs)
left_px, right_px = front_edges(390)
for side_y in (-1, 1):
    # on the body's side surface: the pilot's right (-Y) is the outline's right edge
    y = fy(right_px) - 0.4 if side_y < 0 else fy(left_px) + 0.4
    pob = prism('grip_panel', [(sx(x), fz(py)) for x, py in PANEL], 'y', 1.2)
    pob.location.y = y; mat(pob, RUBBER)
    pob.modifiers.new('b', 'BEVEL').width = 1.0
    for k in range(7):
        x0, z0 = sx(336), fz(338 + k * 14)
        x1, z1 = sx(376), fz(330 + k * 14)
        cx, cz = (x0 + x1) / 2, (z0 + z1) / 2
        ang = math.atan2(z1 - z0, x1 - x0)
        box('slot', (math.hypot(x1 - x0, z1 - z0) * (0.55 if k % 2 else 0.8), 0.8, 1.6), (cx, y + side_y * 1.4, cz), LIGHT_C if k < 4 else LIGHT_M, 0.3, rot=(0, -ang, 0))

# triggers: each starts inside the hood or body, so it hangs from it (flip 1-3, trigger 4-5, brake 32)
def blade(name, pts_px, thick, m=DARK):
    ob = prism(name, [(sx(x), fz(y)) for x, y in pts_px], 'y', thick / 2)
    bev = ob.modifiers.new('b', 'BEVEL'); bev.width = 1.4; bev.segments = 3
    return mat(ob, m)
FLIP = outline([(444,326), bez((452,330),(464,330),(472,342),(470,360)), (463,362), bez((462,352),(458,346),(448,344),(440,338))])
TRIG = outline([(462,346), bez((472,348),(488,356),(494,374),(486,396)), (479,394), bez((482,378),(478,366),(468,360),(458,356))])
BRAKE = outline([(404,452), bez((414,460),(444,468),(470,440),(476,410)), (485,412), bez((484,448),(448,486),(414,478),(402,466))])
blade('flip', FLIP, 11); controls['flip'] = Vector((sx(466), 0, fz(350)))
blade('trigger', TRIG, 13); controls['trigger'] = Vector((sx(486), 0, fz(378)))
blade('brake', BRAKE, 15); controls['brake'] = Vector((sx(472), 0, fz(428)))
cyl('brake_hinge', 5, 20, (sx(406), 0, fz(460)), (math.pi / 2, 0, 0), m=METAL)

# rear button (31), low on the back of the grip
rb = Vector((sx(back_px(430)) - 1.5, fy(650), fz(430)))
torus('rear_button_bezel', 5.2, 0.8, rb + Vector((0.6, 0, 0)), BACK, METAL)
cyl('rear_button', 4.4, 3.5, rb - Vector((1.0, 0, 0)), BACK, m=DARK, bevel=0.35)
controls['rear_button'] = rb

# wrist rest on its bracket, mount collar with screws, shaft and knurled knob
wr = box('wrist_rest', (54, 30, 5.5), (sx(340), fy(714), fz(458)), SHELL, 2.5)
box('wrist_bracket', (10, 6, 14), (sx(352), fy(700), fz(466)), METAL, 1)
cyl('collar', 31, 11, (sx(352), 0, fz(469)), m=METAL)
for k in range(4):
    ang = k * math.pi / 2 + math.pi / 4
    cyl('collar_screw', 2.0, 2, (sx(352) + math.cos(ang) * 25, math.sin(ang) * 25, fz(469) + 6.2), m=DARK, bevel=0)
cyl('shaft', 13, 38, (sx(352), 0, fz(503)), m=METAL)
for k in range(3):
    torus('shaft_ring', 13.2, 0.7, (sx(352), 0, fz(492) + k * 8), (0, 0, 0), DARK)
knob_z = fz(555)
cyl('knob', 15.5, 22, (sx(352), 0, knob_z), verts=64, m=METAL)
for k in range(40):
    ang = k * math.tau / 40
    box('knurl', (1.0, 1.0, 19), (sx(352) + math.cos(ang) * 15.6, math.sin(ang) * 15.6, knob_z), DARK, 0, rot=(0, 0, ang))

if LEFT:  # the left-hand grip is the mirror image
    for ob in scene.objects:
        if ob.type in ('MESH', 'CURVE'):
            ob.location.y = -ob.location.y
            ob.scale.y = -ob.scale.y
    controls = {k: Vector((v.x, -v.y, v.z)) for k, v in controls.items()}

# ---------------------------------------------------------------- render: Cycles with ink outlines
scene.render.engine = 'CYCLES'
try:
    prefs = bpy.context.preferences.addons['cycles'].preferences
    for kind in ('OPTIX', 'CUDA'):
        try:
            prefs.compute_device_type = kind
            prefs.get_devices()
            if any(d.type == kind for d in prefs.devices):
                for d in prefs.devices:
                    d.use = d.type == kind
                scene.cycles.device = 'GPU'
                break
        except TypeError:
            continue
except Exception:
    pass
scene.cycles.samples = 96
scene.cycles.use_denoising = True
scene.view_settings.view_transform = 'Standard'
scene.view_settings.look = 'Medium High Contrast' if 'Medium High Contrast' in [i.identifier for i in scene.view_settings.bl_rna.properties['look'].enum_items] else 'None'
scene.render.film_transparent = True
scene.render.use_freestyle = True
scene.render.line_thickness_mode = 'ABSOLUTE'
scene.render.line_thickness = 2.0
fs = scene.view_layers[0].freestyle_settings
ls = fs.linesets[0] if fs.linesets else fs.linesets.new('lines')
ls.select_by_visibility = True
ls.select_silhouette = True; ls.select_border = True; ls.select_crease = True
fs.crease_angle = math.radians(120)
if ls.linestyle is None:
    ls.linestyle = bpy.data.linestyles.new('ink')
ls.linestyle.color = (0.10, 0.11, 0.13)
scene.world = bpy.data.worlds.new('w'); scene.world.use_nodes = True
scene.world.node_tree.nodes['Background'].inputs['Color'].default_value = (1, 1, 1, 1)
scene.world.node_tree.nodes['Background'].inputs['Strength'].default_value = 0.22
# a key light from above and behind the pilot, a fill from the right, a rim from the front
for rot, energy in [((math.radians(50), 0, math.radians(-120)), 3.2), ((math.radians(70), 0, math.radians(40)), 1.4), ((math.radians(110), 0, math.radians(90)), 1.0)]:
    ld = bpy.data.lights.new('sun', 'SUN'); ld.energy = energy; ld.angle = math.radians(8)
    lo = bpy.data.objects.new('sun', ld); scene.collection.objects.link(lo)
    lo.rotation_euler = rot

W, H = 900, 1200
scene.render.resolution_x, scene.render.resolution_y = W, H
cam_d = bpy.data.cameras.new('cam'); cam_d.type = 'ORTHO'; cam_d.ortho_scale = 260
cam = bpy.data.objects.new('cam', cam_d); scene.collection.objects.link(cam); scene.camera = cam
CZ = 112  # the middle of what's framed, mm up

def project(p, view):
    """A 3D point's place in the picture (pixels from the top-left)."""
    scale = W / cam_d.ortho_scale if W >= H else H / cam_d.ortho_scale
    if view == 'front':   # looking forward (+X) from behind: the pilot's right (-Y) to the right
        u, v = -p.y, p.z
        cu = 0
    else:                 # from the pilot's right (left grip: from the left), forward to the right (left grip: left)
        u, v = (p.x if not LEFT else -p.x), p.z
        cu = sx(410) if not LEFT else -sx(410)
    return [round(W / 2 + (u - cu) * scale, 1), round(H / 2 - (v - CZ) * scale, 1)]

views = {}
for view in ('front', 'side'):
    if view == 'front':
        cam.location = (-400, 0, CZ); cam.rotation_euler = (math.pi / 2, 0, -math.pi / 2)
    else:
        cam.location = (sx(410), -400 if not LEFT else 400, CZ); cam.rotation_euler = (math.pi / 2, 0, 0 if not LEFT else math.pi)
    scene.render.filepath = os.path.join(out, view + '.png')
    bpy.ops.render.render(write_still=True)
    views[view] = {k: project(v, view) for k, v in controls.items()}

with open(os.path.join(out, 'controls.json'), 'w') as fh:
    json.dump({'size': [W, H], 'mm_per_px': round(cam_d.ortho_scale / max(W, H), 4), 'views': views}, fh, indent=1)
print('rendered', out)

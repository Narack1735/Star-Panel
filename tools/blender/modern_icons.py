"""The "Modern" deck-key style: pictures modelled on fighter-jet hardware, rendered in Blender (Cycles).

    blender -b -P tools/blender/modern_icons.py -- <out dir> [name ...]

Each function below builds one real object (landing gear leg, swivel nozzle, missile ...) out of
metal, rubber and glass, and returns where the camera stands. Renders <out>/<name>.png, 640 px,
transparent. modern_icons_post.py puts them on the key face with the label.
"""
import bmesh, bpy, math, os, random, sys
from mathutils import Matrix, Vector as V

args = sys.argv[sys.argv.index("--") + 1:]
HOLO = "--holo" in args   # see-through, lit at the edges: for the Glass HUD style
args = [a for a in args if a != "--holo"]
OUT, ONLY = args[0], args[1:]
os.makedirs(OUT, exist_ok=True)
pi, sin, cos, rad = math.pi, math.sin, math.cos, math.radians
G = [Matrix()]          # where new parts go (a stack of transforms)
MATS = {}
FONT = "/usr/share/fonts/truetype/liberation/LiberationSansNarrow-Bold.ttf"


# ---------------------------------------------------------------- materials
def mat(name, color, metal=0.0, rough=0.5, wear=0.0, grime=0.25, emit=0.0, coat=0.0, bump=0.0):
    """Painted or bare metal, rubber ...: uneven roughness, darker in the corners, and paint worn
    to bare metal on the edges (wear)."""
    if name in MATS:
        return MATS[name]
    m = MATS[name] = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree; L = nt.links.new; p = nt.nodes["Principled BSDF"]
    def n(kind, **kw):
        x = nt.nodes.new(kind)
        for k, v in kw.items():
            if k in x.inputs: x.inputs[k].default_value = v
            else: setattr(x, k, v)
        return x
    tc = n("ShaderNodeTexCoord")
    nz = n("ShaderNodeTexNoise", Scale=9.0, Detail=8.0, Roughness=0.65); L(tc.outputs["Object"], nz.inputs["Vector"])
    r = n("ShaderNodeMapRange", **{"To Min": max(rough - 0.12, 0.03), "To Max": rough + 0.14}); L(nz.outputs[0], r.inputs["Value"])
    L(r.outputs[0], p.inputs["Roughness"])
    # grime where surfaces meet
    ao = n("ShaderNodeAmbientOcclusion", Distance=0.22); ao.samples = 8
    g = n("ShaderNodeMapRange", **{"From Min": 0.25, "From Max": 0.95, "To Min": 1 - grime * 2.2, "To Max": 1.0}); L(ao.outputs["AO"], g.inputs["Value"])
    c = n("ShaderNodeMix", data_type="RGBA", blend_type="MULTIPLY", Factor=1.0); c.inputs[6].default_value = (*color, 1)
    cc = n("ShaderNodeCombineColor"); [L(g.outputs[0], cc.inputs[k]) for k in range(3)]; L(cc.outputs[0], c.inputs[7])
    col = c.outputs[2]
    if wear:
        bv = n("ShaderNodeBevel", Radius=0.018); bv.samples = 6
        geo = n("ShaderNodeNewGeometry")
        dot = n("ShaderNodeVectorMath", operation="DOT_PRODUCT"); L(bv.outputs[0], dot.inputs[0]); L(geo.outputs["Normal"], dot.inputs[1])
        e = n("ShaderNodeMapRange", **{"From Min": 0.995, "From Max": 0.90, "To Min": 0.0, "To Max": 1.0}); L(dot.outputs["Value"], e.inputs["Value"])
        nz2 = n("ShaderNodeTexNoise", Scale=22.0, Detail=6.0); L(tc.outputs["Object"], nz2.inputs["Vector"])
        s = n("ShaderNodeMapRange", **{"From Min": 0.42, "From Max": 0.62, "To Min": 0.0, "To Max": wear}); L(nz2.outputs[0], s.inputs["Value"])
        k = n("ShaderNodeMath", operation="MULTIPLY"); L(e.outputs[0], k.inputs[0]); L(s.outputs[0], k.inputs[1])
        w = n("ShaderNodeMix", data_type="RGBA"); L(k.outputs[0], w.inputs["Factor"]); L(col, w.inputs[6]); w.inputs[7].default_value = (0.62, 0.63, 0.66, 1)
        col = w.outputs[2]
        mm = n("ShaderNodeMapRange", **{"To Min": metal, "To Max": 1.0}); L(k.outputs[0], mm.inputs["Value"]); L(mm.outputs[0], p.inputs["Metallic"])
    else:
        p.inputs["Metallic"].default_value = metal
    L(col, p.inputs["Base Color"])
    if emit:
        p.inputs["Emission Color"].default_value = (*color, 1); p.inputs["Emission Strength"].default_value = emit
    p.inputs["Coat Weight"].default_value = coat
    b = n("ShaderNodeBump", Strength=0.06 + bump, Distance=0.02)
    nz3 = n("ShaderNodeTexNoise", Scale=60.0, Detail=4.0); L(tc.outputs["Object"], nz3.inputs["Vector"]); L(nz3.outputs[0], b.inputs["Height"]); L(b.outputs[0], p.inputs["Normal"])
    return m

ghost = lambda: mat("ghost", (0.34, 0.38, 0.42), 0.0, 0.42, wear=0.8)          # air superiority grey
white = lambda: mat("white", (0.72, 0.74, 0.74), 0.0, 0.35, wear=0.7)           # gear-bay white
dark = lambda: mat("dark", (0.035, 0.04, 0.045), 0.1, 0.42, wear=0.9)           # black anodised
steel = lambda: mat("steel", (0.46, 0.47, 0.49), 1.0, 0.30, grime=0.35)
chrome = lambda: mat("chrome", (0.86, 0.87, 0.90), 1.0, 0.09, grime=0.2)
titan = lambda: mat("titan", (0.23, 0.20, 0.185), 1.0, 0.36, grime=0.4)         # heat-stained petals
rubber = lambda: mat("rubber", (0.022, 0.022, 0.024), 0.0, 0.72, bump=0.2)
red = lambda: mat("red", (0.62, 0.02, 0.015), 0.0, 0.32, wear=0.7, coat=0.4)
yellow = lambda: mat("yellow", (0.85, 0.50, 0.02), 0.0, 0.4)
brass = lambda: mat("brass", (0.80, 0.52, 0.20), 1.0, 0.28)
orange_hose = lambda: mat("hose", (0.70, 0.20, 0.03), 0.0, 0.5)


def glow(name, color, strength, fade=None, edge=None):
    """Light: emission, fading to nothing along object Z from fade[0] to fade[1] (plumes, beams),
    or seen mostly at the edge (energy shell)."""
    m = bpy.data.materials.new(name); m.use_nodes = True
    nt = m.node_tree; L = nt.links.new; nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial"); em = nt.nodes.new("ShaderNodeEmission")
    em.inputs[0].default_value = (*color, 1); em.inputs[1].default_value = strength
    if not fade and not edge:
        L(em.outputs[0], out.inputs[0]); return m
    tr = nt.nodes.new("ShaderNodeBsdfTransparent"); mx = nt.nodes.new("ShaderNodeMixShader")
    L(tr.outputs[0], mx.inputs[1]); L(em.outputs[0], mx.inputs[2]); L(mx.outputs[0], out.inputs[0])
    lw = nt.nodes.new("ShaderNodeLayerWeight"); lw.inputs[0].default_value = 0.35
    if fade:
        tc = nt.nodes.new("ShaderNodeTexCoord"); sp = nt.nodes.new("ShaderNodeSeparateXYZ"); L(tc.outputs["Object"], sp.inputs[0])
        r = nt.nodes.new("ShaderNodeMapRange"); r.inputs["From Min"].default_value, r.inputs["From Max"].default_value = fade[1], fade[0]
        r.inputs["To Min"].default_value, r.inputs["To Max"].default_value = 0.0, 1.0
        L(sp.outputs[2], r.inputs["Value"])
        pw = nt.nodes.new("ShaderNodeMath"); pw.operation = "POWER"; pw.inputs[1].default_value = 1.7; L(r.outputs[0], pw.inputs[0])
        iv = nt.nodes.new("ShaderNodeMath"); iv.operation = "SUBTRACT"; iv.inputs[0].default_value = 1.0; L(lw.outputs["Facing"], iv.inputs[1])
        so = nt.nodes.new("ShaderNodeMath"); so.operation = "POWER"; so.inputs[1].default_value = 1.4; L(iv.outputs[0], so.inputs[0])
        k = nt.nodes.new("ShaderNodeMath"); k.operation = "MULTIPLY"; L(pw.outputs[0], k.inputs[0]); L(so.outputs[0], k.inputs[1])
        L(k.outputs[0], mx.inputs[0])
    else:
        r = nt.nodes.new("ShaderNodeMapRange"); r.inputs["To Min"].default_value, r.inputs["To Max"].default_value = edge
        pw = nt.nodes.new("ShaderNodeMath"); pw.operation = "POWER"; pw.inputs[1].default_value = 2.2; L(lw.outputs["Facing"], pw.inputs[0])
        L(pw.outputs[0], r.inputs["Value"]); L(r.outputs[0], mx.inputs[0])
    return m


def glass(name, color, rough=0.03, film=None, lit=0.0):
    m = bpy.data.materials.new(name); m.use_nodes = True
    p = m.node_tree.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = (*color, 1); p.inputs["Roughness"].default_value = rough
    p.inputs["Metallic"].default_value = 0.35; p.inputs["Coat Weight"].default_value = 1.0; p.inputs["Coat Roughness"].default_value = 0.02
    if film:   # anti-reflection coating: another colour seen from the side
        nt = m.node_tree; lw = nt.nodes.new("ShaderNodeLayerWeight"); lw.inputs[0].default_value = 0.4
        x = nt.nodes.new("ShaderNodeMix"); x.data_type = "RGBA"; x.inputs[6].default_value = (*color, 1); x.inputs[7].default_value = (*film, 1)
        nt.links.new(lw.outputs["Facing"], x.inputs["Factor"]); nt.links.new(x.outputs[2], p.inputs["Base Color"])
        nt.links.new(x.outputs[2], p.inputs["Emission Color"]); p.inputs["Emission Strength"].default_value = lit
    return m


# ---------------------------------------------------------------- shapes
def add(bm, material, local=Matrix(), bevel=0.0, seg=3, smooth=32):
    me = bpy.data.meshes.new("part")
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(me); bm.free()
    for f in me.polygons: f.use_smooth = True
    me.set_sharp_from_angle(angle=rad(smooth))
    o = bpy.data.objects.new("part", me); bpy.context.collection.objects.link(o)
    o.matrix_world = G[-1] @ local
    me.materials.append(material() if callable(material) else material)
    if bevel:
        b = o.modifiers.new("b", "BEVEL"); b.width = bevel; b.segments = seg; b.limit_method = "ANGLE"; b.angle_limit = rad(35); b.harden_normals = True
    return o

class at:
    """with at(matrix): parts inside are placed relative to it."""
    def __init__(self, *ms):
        self.m = Matrix()
        for m in ms: self.m = self.m @ m
    def __enter__(self): G.append(G[-1] @ self.m)
    def __exit__(self, *a): G.pop()

T = lambda x=0, y=0, z=0: Matrix.Translation((x, y, z))
R = lambda a, ax: Matrix.Rotation(rad(a), 4, ax)
def along(a, b):
    """Z axis from a towards b, origin at a."""
    a, b = V(a), V(b); return T(*a) @ (b - a).to_track_quat("Z", "Y").to_matrix().to_4x4()

def lathe(profile, material, local=Matrix(), seg=96, bevel=0.0, smooth=32):
    """Turn a profile of (radius, z) round Z."""
    bm = bmesh.new(); rings = []
    for r, z in profile:
        rings.append([bm.verts.new((0, 0, z))] if r < 1e-5 else [bm.verts.new((r * cos(2 * pi * k / seg), r * sin(2 * pi * k / seg), z)) for k in range(seg)])
    for a, b in zip(rings, rings[1:]):
        for k in range(seg):
            q = [a[k % len(a)], a[(k + 1) % len(a)], b[(k + 1) % len(b)], b[k % len(b)]]
            q = [v for i, v in enumerate(q) if v not in q[:i]]
            if len(q) > 2: bm.faces.new(q)
    return add(bm, material, local, bevel, smooth=smooth)

def cyl(a, b, r, material, r2=None, bevel=0.012, seg=48):
    h = (V(b) - V(a)).length; r2 = r if r2 is None else r2
    return lathe([(0, 0), (r, 0), (r2, h), (0, h)], material, along(a, b), seg, bevel)

def box(size, loc, material, rot=Matrix(), bevel=0.015):
    bm = bmesh.new(); bmesh.ops.create_cube(bm, size=1); bmesh.ops.scale(bm, vec=size, verts=bm.verts)
    return add(bm, material, T(*loc) @ rot, bevel)

def plate(points, thick, material, local=Matrix(), bevel=0.01):
    """A flat outline in XY, thickened along Z."""
    bm = bmesh.new(); a = [bm.verts.new((x, y, -thick / 2)) for x, y in points]; b = [bm.verts.new((x, y, thick / 2)) for x, y in points]
    bm.faces.new(a); bm.faces.new(b)
    for k in range(len(a)): bm.faces.new((a[k], a[k - 1], b[k - 1], b[k]))
    return add(bm, material, local, bevel)

def tube(points, r, material, res=10):
    c = bpy.data.curves.new("t", "CURVE"); c.dimensions = "3D"; c.bevel_depth = r; c.bevel_resolution = 5; c.resolution_u = res
    s = c.splines.new("NURBS"); s.points.add(len(points) - 1); s.use_endpoint_u = True; s.order_u = 3
    for p, q in zip(s.points, points): p.co = (*q, 1)
    o = bpy.data.objects.new("t", c); bpy.context.collection.objects.link(o); o.matrix_world = G[-1].copy()
    c.materials.append(material() if callable(material) else material); return o

def sweep(path, radii, material, seg=64):
    """A pipe of changing radius along a path in the XZ plane."""
    bm = bmesh.new(); rings = []
    for i, (p, r) in enumerate(zip(path, radii)):
        t = (V(path[min(i + 1, len(path) - 1)]) - V(path[max(i - 1, 0)])).normalized(); n = V((0, 1, 0)); b = t.cross(n)
        rings.append([bm.verts.new(V(p) + r * (cos(2 * pi * k / seg) * n + sin(2 * pi * k / seg) * b)) for k in range(seg)])
    for a, b in zip(rings, rings[1:]):
        for k in range(seg): bm.faces.new((a[k], a[(k + 1) % seg], b[(k + 1) % seg], b[k]))
    return add(bm, material)

def bolts(n, radius, z, size, material=steel, phase=0.0):
    for k in range(n):
        a = 2 * pi * k / n + phase
        lathe([(0, 0), (size, 0), (size, size * 0.8), (0, size * 0.8)], material, T(radius * cos(a), radius * sin(a), z), seg=6, bevel=size * 0.15)

def petals(n, r0, r1, length, material, z=0.0, gap=0.10, thick=0.022, bulge=0.04):
    """A ring of overlapping nozzle flaps from radius r0 at z to r1 at z + length."""
    for k in range(n):
        a0, w = 2 * pi * k / n, 2 * pi / n * (1 - gap); bm = bmesh.new(); grid = []
        for i in range(9):
            t = i / 8; r = r0 + (r1 - r0) * t + bulge * sin(pi * t); row = []
            for j in range(5):
                a = a0 + w * (j / 4 - 0.5); rr = r + 0.010 * cos(pi * (j / 4 - 0.5))
                row.append(bm.verts.new((rr * cos(a), rr * sin(a), z + length * t)))
            grid.append(row)
        for i in range(8):
            for j in range(4): bm.faces.new((grid[i][j], grid[i][j + 1], grid[i + 1][j + 1], grid[i + 1][j]))
        o = add(bm, material); s = o.modifiers.new("s", "SOLIDIFY"); s.thickness = thick; s.offset = -1
        b = o.modifiers.new("b", "BEVEL"); b.width = 0.006; b.segments = 2; b.limit_method = "ANGLE"

def plume(r, length, inner=(1.0, 0.55, 0.12), outer=(1.0, 0.16, 0.01), power=1.0):
    """Afterburner flame down +Z from the origin, with shock diamonds."""
    bulge = lambda t, s: s * r * (1 - t) ** 0.55 * (1 + 0.10 * sin(t * 18))
    lathe([(bulge(i / 40, 1.0), length * i / 40) for i in range(41)], glow("pl1", outer, 1.25 * power, fade=(0, length)), smooth=180)
    lathe([(bulge(i / 40, 0.62), length * 0.8 * i / 40) for i in range(41)], glow("pl2", inner, 1.1 * power, fade=(0, length * 0.8)), smooth=180)
    for k in range(3):
        z, s = length * (0.16 + 0.17 * k), r * (0.34 - 0.07 * k)
        lathe([(0, -s * 1.5), (s, 0), (0, s * 1.5)], glow("sd", (1.0, 0.85, 0.55), 1.5 * power / (k * 0.4 + 1)), T(0, 0, z), smooth=180)

def bulb(loc, color, energy, size=0.1):
    l = bpy.data.lights.new("l", "POINT"); l.color = color; l.energy = energy; l.shadow_soft_size = size
    o = bpy.data.objects.new("l", l); bpy.context.collection.objects.link(o); o.matrix_world = G[-1] @ T(*loc)


# ---------------------------------------------------------------- the objects
def gear(fold=0, way=0):
    """Main gear leg: oleo strut, torque links, drag brace, braked wheel, bay door."""
    if fold:   # the bay it folds into, and the brace from there to the leg
        box((2.5, 1.1, 0.07), (-0.35, 0.05, 1.30), ghost, bevel=0.02); [box((0.05, 1.0, 0.16), (x, 0.05, 1.20), dark, bevel=0.01) for x in (-1.3, -0.8, -0.3, 0.6)]
        box((1.5, 0.04, 0.46), (-0.70, 0.56, 1.06), ghost, bevel=0.012)
        q = R(fold, "Y") @ V((0.10, 0, -0.50)); cyl((q.x, 0, q.z + 0.97), (0.62, 0, 1.22), 0.05, white)
    with at(T(0, 0, 0.97), R(fold, "Y"), T(0, 0, -0.92)):
        cyl((0, 0, 0.02), (0, 0, 0.98), 0.145, white)
        for z in (0.05, 0.50, 0.80): cyl((0, 0, z), (0, 0, z + 0.07), 0.175, white)
        cyl((0, 0, -0.52), (0, 0, 0.05), 0.092, chrome)
        cyl((0, 0, -0.10), (0, 0, 0.02), 0.155, steel)
        cyl((0, -0.34, 0.92), (0, 0.34, 0.92), 0.10, steel)
        for s in (-1, 1): box((0.34, 0.06, 0.34), (0, 0.36 * s, 0.95), dark, bevel=0.03)
        # drag brace with its lock link
        if not fold: cyl((0.10, 0, 0.42), (0.80, 0, 0.98), 0.058, white); cyl((0.36, 0, 0.63), (0.56, 0, 0.79), 0.078, steel); cyl((0.12, 0, 0.74), (0.46, 0, 0.71), 0.034, steel)
        # torque links
        for a, b in (((-0.15, 0, 0.06), (-0.36, 0, -0.22)), ((-0.36, 0, -0.22), (-0.10, 0, -0.50))):
            for y in (-0.065, 0.065): cyl((a[0], y, a[2]), (b[0], y * 0.4, b[2]), 0.030, white)
        cyl((-0.36, -0.07, -0.22), (-0.36, 0.07, -0.22), 0.042, steel)
        # axle, brake, wheel
        cyl((0, 0.10, -0.55), (0, -0.46, -0.55), 0.075, steel); cyl((0, 0.13, -0.55), (0, -0.13, -0.55), 0.135, white)
        with at(T(0, -0.30, -0.55), R(90, "X")):
            w = 0.15
            lathe([(0.27, -w), (0.36, -w * 1.12), (0.45, -w * 0.96), (0.485, -w * 0.55), (0.49, 0), (0.485, w * 0.55), (0.45, w * 0.96), (0.36, w * 1.12), (0.27, w)], rubber, smooth=60)
            for z in (-0.06, -0.02, 0.02, 0.06): lathe([(0.480, z - 0.006), (0.497, z - 0.006), (0.497, z + 0.006), (0.480, z + 0.006)], rubber)
            lathe([(0.275, 0.13), (0.275, 0.155), (0.25, 0.155), (0.235, 0.09), (0.12, 0.07), (0.11, 0.16), (0, 0.16)], white, bevel=0.006)
            for k in range(9):
                a = 2 * pi * k / 9; cyl((0.178 * cos(a), 0.178 * sin(a), 0.07), (0.178 * cos(a), 0.178 * sin(a), 0.092), 0.034, dark, bevel=0.004)
            bolts(9, 0.075, 0.16, 0.014)
        tube([(0.13, -0.06, 0.85), (0.19, -0.13, 0.5), (0.17, -0.14, 0.1), (0.24, -0.15, -0.2), (0.12, -0.12, -0.45)], 0.018, dark)
        tube([(-0.10, -0.11, 0.85), (-0.17, -0.12, 0.45), (-0.16, -0.10, 0.12)], 0.014, orange_hose)
        # taxi light on the leg
        with at(T(-0.20, 0, 0.36), R(-90, "Y")):
            lathe([(0, -0.02), (0.08, 0.0), (0.105, 0.07), (0.105, 0.09), (0.09, 0.09)], dark); lathe([(0, 0.085), (0.088, 0.08)], glow("taxi", (1, 0.85, 0.55), 2.5))
        if not fold: plate([(-0.62, 0.1), (-0.50, 0.95), (0.30, 0.95), (0.42, 0.1), (0.2, -0.08), (-0.4, -0.08)], 0.03, ghost, T(0.05, 0.50, 0.05) @ R(90, "X"))
    if fold > 80: return dict(az=-112, el=-9, dist=6.0, aim=(-0.50, 0, 0.82), fit=1.02)
    if fold: return dict(az=-112, el=-6, dist=6.0, aim=(-0.42, 0, 0.50), fit=1.14, over=lambda: arrow(0.66, -0.15, way, 0.72))
    return dict(az=-118, el=4, dist=6.0, aim=(0.06, 0, -0.16), fit=1.04)

def vtol(bend=90, way=0):
    """F-35B style three-bearing swivel nozzle, turned down by `bend` degrees, lit."""
    with at(T(0.18, 0, 0.12)):
        path, rr, p, a = [], [], V((-0.55, 0, 0.42)), 0.0
        for i in range(8): path.append((-1.05 + 0.5 * i / 7, 0, 0.42)); rr.append(0.40)
        for i in range(1, 22):
            a = rad(bend) * (i - 0.5) / 21; p = p + V((cos(a), 0, -sin(a))) * (0.865 / 21); path.append(tuple(p)); rr.append(0.40 - 0.05 * i / 21)
        sweep(path, rr, ghost)
        def collar(i, r, m, w=0.045):
            p = V(path[i]); t = (V(path[min(i + 1, len(path) - 1)]) - V(path[i - 1])).normalized()
            with at(along(p, p + t)):
                lathe([(r - 0.03, -w), (r, -w), (r, w), (r - 0.03, w)], m, bevel=0.008); bolts(22, r - 0.004, -w - 0.006, 0.013, steel) if m is dark else None
        collar(1, 0.455, steel, 0.06); collar(8, 0.45, dark); collar(15, 0.435, dark); collar(22, 0.415, dark); collar(27, 0.40, steel, 0.05)
        side = lambda i, y, up: (path[i][0] + up * 0.35 * sin(a), y, path[i][2] + up * 0.35)   # actuators along the outside
        cyl(side(6, -0.46, 0.3), side(17, -0.45, 0.2), 0.055, steel); cyl(side(16, -0.45, 0.2), side(22, -0.42, 0.1), 0.030, chrome)
        tube([(-0.95, -0.43, 0.55), side(8, -0.50, 0.75), side(15, -0.48, 0.7), side(23, -0.42, 0.6)], 0.020, orange_hose)
        e = V(path[-1]); d = V((cos(rad(bend)), 0, -sin(rad(bend))))
        with at(along(e, e + d)):
            lathe([(0.35, -0.0), (0.365, 0.03), (0.365, 0.09), (0.34, 0.11)], steel)
            petals(14, 0.350, 0.285, 0.36, titan, z=0.08); lathe([(0.30, 0.05), (0.25, 0.37)], glow("in", (1, 0.30, 0.04), 2.2))
            with at(T(0, 0, 0.33)): plume(0.25, 0.85)
            bulb((0, 0, 0.63), (1, 0.38, 0.08), 16)
    if bend < 20: return dict(az=-72, el=8, dist=6.0, aim=(0.46, 0, 0.50), fit=1.18)
    if bend < 80: return dict(az=-72, el=4, dist=6.0, aim=(0.20, 0, 0.22), fit=1.26, over=lambda: arrow(0.72, 0.30, way, 0.62))
    return dict(az=-72, el=2, dist=6.0, aim=(0.0, 0, -0.10), fit=1.16)

def engines():
    """Afterburning turbofan from behind: variable nozzle, flame holders, flame."""
    with at(R(90, "Y")):
        lathe([(0.76, -0.95), (0.80, -0.6), (0.79, -0.22), (0.75, -0.18)], ghost); lathe([(0.805, -0.62), (0.815, -0.60), (0.815, -0.54), (0.805, -0.52)], steel)
        bolts(40, 0.792, -0.30, 0.012)
        petals(18, 0.755, 0.585, 0.52, titan, z=-0.18, gap=0.07, bulge=0.07, thick=0.03)
        petals(18, 0.715, 0.545, 0.50, steel, z=-0.17, gap=-0.02, bulge=0.04, thick=0.012)
        lathe([(0.70, -0.17), (0.56, 0.16), (0.60, 0.30)], mat("liner", (0.20, 0.13, 0.10), 0.8, 0.5))
        lathe([(0, -0.62), (0.66, -0.62), (0.69, -0.2)], mat("deep", (0.10, 0.05, 0.03), 0.4, 0.6))
        for r in (0.20, 0.38, 0.54): lathe([(r - 0.028, -0.50), (r, -0.55), (r + 0.028, -0.50), (r, -0.485), (r - 0.028, -0.50)], glow("fh", (1.0, 0.45, 0.10), 3.0))
        for k in range(12):
            a = 2 * pi * k / 12; cyl((0.08 * cos(a), 0.08 * sin(a), -0.52), (0.64 * cos(a), 0.64 * sin(a), -0.52), 0.013, steel)
        lathe([(0, -0.28), (0.07, -0.36), (0.11, -0.52)], steel)
        with at(T(0, 0, -0.45)): plume(0.46, 2.0, power=0.75)
        bulb((0, 0, -0.1), (1, 0.30, 0.05), 20, 0.2)
    return dict(az=38, el=13, dist=6.4, aim=(0.10, 0, 0), fit=1.16)

def missile_body():
    z0 = -1.25
    lathe([(0.0, 1.30), (0.030, 1.27), (0.066, 1.14), (0.095, 0.98), (0.112, 0.80)], mat("radome", (0.80, 0.79, 0.74), 0, 0.3, coat=0.5))
    lathe([(0.112, 0.80), (0.1155, 0.79), (0.1155, z0), (0.10, z0 - 0.02)], mat("msl", (0.58, 0.61, 0.63), 0, 0.36, wear=0.4))
    for z, m, w in ((0.50, yellow, 0.035), (-0.22, mat("brown", (0.25, 0.09, 0.03), 0, 0.4), 0.035)): lathe([(0.1162, z), (0.1172, z), (0.1172, z + w), (0.1162, z + w)], m)
    for z in (0.79, 0.30, -0.05, -0.75): lathe([(0.113, z), (0.1185, z), (0.1185, z + 0.014), (0.113, z + 0.014)], steel)
    lathe([(0.10, z0 - 0.02), (0.075, z0 + 0.05), (0.04, z0 + 0.12)], titan)
    for k in range(4):
        with at(R(45 + 90 * k, "Z"), R(90, "X")):
            plate([(0.10, 0.10), (0.10, -0.26), (0.34, -0.26), (0.36, -0.20)], 0.016, mat("fin", (0.40, 0.43, 0.46), 0, 0.4, wear=0.9))
            plate([(0.10, -0.92), (0.10, -1.16), (0.40, -1.22), (0.40, -1.10)], 0.018, mat("fin", (0.4, 0.43, 0.46)))
            cyl((0.10, -1.05, 0), (0.135, -1.05, 0), 0.035, steel)

def missiles():
    """Medium-range air-to-air missiles leaving the rail."""
    with at(R(47, "Y"), R(20, "Z")):
        with at(T(0.20, -0.30, 0.16), Matrix.Scale(0.98, 4)):
            missile_body()
            with at(T(0, 0, -1.22), R(180, "X")): plume(0.10, 0.62, power=1.3)
        with at(T(-0.36, 0.70, 0.10), Matrix.Scale(0.98, 4)): missile_body()
    return dict(az=-72, el=12, dist=6.5, aim=(0.0, 0, 0.0), fit=1.36)

def guns():
    """Six-barrel rotary cannon."""
    with at(R(90, "Y"), T(0, 0, -0.25)):
        for k in range(6):
            a = 2 * pi * (k + 0.5) / 6; x, y = 0.205 * cos(a), 0.205 * sin(a)
            lathe([(0.052, -0.6), (0.074, -0.6), (0.070, 0.2), (0.062, 1.24), (0.070, 1.25), (0.070, 1.36), (0.040, 1.36), (0.038, 1.0)], mat("barrel", (0.70, 0.71, 0.74), 1.0, 0.26, grime=0.3), T(x, y, 0), seg=40, bevel=0.004)
            lathe([(0, 1.1), (0.039, 1.1)], mat("bore", (0.004, 0.004, 0.004), 0, 1), T(x, y, 0))
        for z, r, h in ((1.08, 0.315, 0.07), (0.52, 0.315, 0.06), (0.0, 0.33, 0.08)):
            lathe([(0.10, z), (r, z), (r, z + h), (0.10, z + h)], dark, bevel=0.012); bolts(12, r - 0.03, z + h, 0.015)
        cyl((0, 0, -0.6), (0, 0, 1.15), 0.085, dark)
        lathe([(0.30, -0.10), (0.40, -0.16), (0.42, -0.24), (0.42, -0.72), (0.36, -0.80), (0, -0.80)], ghost, bevel=0.01)
        for k in range(48):
            a = 2 * pi * k / 48; box((0.030, 0.022, 0.06), (0.43 * cos(a), 0.43 * sin(a), -0.28), steel, R(math.degrees(a), "Z"), bevel=0.004)
        lathe([(0.425, -0.40), (0.44, -0.40), (0.44, -0.46), (0.425, -0.46)], yellow)
        box((0.36, 0.30, 0.46), (-0.48, 0, -0.52), dark, bevel=0.03); cyl((-0.48, 0, -0.30), (-0.48, 0, -0.05), 0.11, steel)
        bulb((0.2, -0.5, 1.5), (1.0, 0.62, 0.30), 10); bulb((-0.9, -1.1, 1.0), (0.9, 0.95, 1.0), 60, 0.4)
    return dict(az=-40, el=14, dist=6.2, aim=(0.02, 0, 0.04), fit=1.0)

def decoy():
    """Countermeasure dispenser firing flares."""
    with at(T(0, 0.1, -0.62), R(0, "Z")):
        box((1.56, 1.10, 0.10), (0, 0, 0.20), ghost, bevel=0.03); box((1.40, 0.94, 0.36), (0, 0, 0.04), dark, bevel=0.03)
        fired = {(1, 1), (3, 2), (4, 0)}
        for i in range(6):
            for j in range(4):
                x, y = -0.55 + 0.22 * i, -0.33 + 0.22 * j
                box((0.195, 0.195, 0.05), (x, y, 0.255), dark, bevel=0.012)
                if (i, j) in fired: box((0.155, 0.155, 0.02), (x, y, 0.278), glow("hot", (1, 0.22, 0.01), 1.1), bevel=0.01)
                else:
                    box((0.160, 0.160, 0.03), (x, y, 0.285), brass, bevel=0.012); cyl((x, y, 0.30), (x, y, 0.306), 0.035, red, bevel=0.002)
        for sx in (-1, 1):
            for sy in (-1, 1): bolts_at = lathe([(0, 0), (0.035, 0), (0.035, 0.02), (0, 0.02)], steel, T(0.73 * sx, 0.50 * sy, 0.25), seg=24, bevel=0.005)
        for (x, y), top, s in (((-0.33, -0.11), (-0.80, -0.35, 1.18), 0.105), ((0.11, 0.11), (0.08, -0.10, 1.48), 0.13), ((0.33, -0.33), (0.86, -0.45, 1.02), 0.095)):
            a = V((x, y, 0.30)); b = V(top); h = (b - a).length
            with at(along(b, a)):
                lathe([(0, -s * 1.1), (s * 0.7, -s * 0.8), (s, 0), (s * 0.75, h * 0.18), (s * 0.40, h * 0.5), (s * 0.15, h)], glow("trail", (1.0, 0.18, 0.01), 1.5, fade=(-s, h)), smooth=180)
                lathe([(0, -s * 0.8), (s * 0.5, -s * 0.5), (s * 0.62, 0), (s * 0.3, h * 0.2), (0, h * 0.4)], glow("core", (1.0, 0.72, 0.22), 1.15), smooth=180)
            bulb(top, (1, 0.45, 0.12), 24)
    return dict(az=-66, el=24, dist=6.4, aim=(0, 0, 0.18), fit=1.10)

def radar():
    """AESA radar: the array face in its nose mount, the beam crossing it."""
    with at(R(90, "Y"), R(-12, "X")):
        lathe([(0.86, -0.10), (0.93, -0.08), (0.95, 0.0), (0.93, 0.05), (0.865, 0.06), (0.86, 0.0), (0, 0.0)], ghost, bevel=0.008); bolts(28, 0.905, 0.052, 0.018)
        cyl((0, 0, -0.35), (0, 0, -0.08), 0.70, dark)
        s, rows = 0.092, 20
        for i in range(-rows // 2, rows // 2 + 1):
            for j in range(-11, 12):
                x, y = i * s * 0.866, (j + 0.5 * (i % 2)) * s
                d = math.hypot(x, y)
                if d > 0.80: continue
                u = y * 0.85 + x * 0.45; k = math.exp(-((u - 0.12) / 0.15) ** 2)   # where the beam is now
                box((0.066, 0.080, 0.030), (x, y, 0.012), dark, bevel=0.006)
                if k > 0.10: box((0.034, 0.060, 0.012), (x, y, 0.030), glow("tr", (0.02, 0.62, 1.0), 0.5 + 1.7 * k), bevel=0.002)
                else: box((0.034, 0.060, 0.012), (x, y, 0.030), brass, bevel=0.002)
        for a in (40, 160, 280):
            with at(R(a, "Z")): box((0.16, 0.16, 0.30), (0.90, 0, -0.18), steel, bevel=0.02)
    return dict(az=30, el=12, dist=6.4, aim=(-0.04, 0, 0), fit=1.04)

def ready():
    """Guarded toggle switch, guard up, switch on."""
    box((1.75, 1.75, 0.12), (0, 0, -0.06), mat("panel", (0.06, 0.065, 0.07), 0, 0.55, wear=0.5), bevel=0.03)
    for sx in (-1, 1):
        for sy in (-1, 1):
            lathe([(0, 0), (0.085, 0), (0.085, 0.025), (0, 0.04)], steel, T(0.72 * sx, 0.72 * sy, 0), seg=40, bevel=0.01); box((0.13, 0.022, 0.012), (0.72 * sx, 0.72 * sy, 0.040), dark, R(30 * sx + 10, "Z"), bevel=0.002)
    for x in (-0.46, 0.46): box((0.06, 0.62, 0.012), (x, -0.16, 0.004), yellow, bevel=0.002)
    # switch body, nut, lever
    lathe([(0.0, 0), (0.25, 0), (0.25, 0.05), (0, 0.05)], steel, T(0, -0.12, 0), seg=6, bevel=0.015); lathe([(0, 0), (0.16, 0), (0.16, 0.16), (0.10, 0.20), (0, 0.20)], chrome, T(0, -0.12, 0), bevel=0.01)
    for k in range(4): lathe([(0.158, z := 0.07 + 0.022 * k), (0.170, z + 0.006), (0.158, z + 0.012)], chrome, T(0, -0.12, 0))
    with at(T(0, -0.12, 0.17), R(-20, "X")):
        lathe([(0.052, 0), (0.060, 0.10), (0.082, 0.42), (0.088, 0.56), (0.070, 0.63), (0, 0.65)], chrome, smooth=60)
    # the red guard, swung up and back on its hinge
    with at(T(0, 0.36, 0.10), R(74, "X")):
        for x in (-0.27, 0.27):
            plate([(-0.02, -0.08), (0.98, -0.05), (1.06, 0.08), (1.04, 0.24), (0.22, 0.26), (0.02, 0.12)], 0.045, red, T(x, 0, 0) @ R(90, "Z") @ R(90, "X") @ R(180, "X"), bevel=0.012)
        box((0.585, 0.90, 0.045), (0, 0.57, -0.24), red, bevel=0.018); box((0.585, 0.045, 0.26), (0, 1.03, -0.12), red, bevel=0.018)
    cyl((-0.36, 0.36, 0.10), (0.36, 0.36, 0.10), 0.055, steel); [box((0.09, 0.20, 0.16), (x, 0.38, 0.06), dark, bevel=0.015) for x in (-0.38, 0.38)]
    # lit lamp in front
    lathe([(0.10, 0), (0.145, 0), (0.145, 0.05), (0.11, 0.06)], steel, T(0, -0.64, 0), bevel=0.006); lathe([(0.108, 0.045), (0.08, 0.085), (0, 0.10)], glow("lamp", (0.03, 0.95, 0.20), 1.6), T(0, -0.64, 0), smooth=180); bulb((0, -0.64, 0.2), (0.1, 1, 0.35), 4)
    return dict(az=-60, el=32, dist=6.4, aim=(0.02, 0.10, 0.34), fit=1.02)

def adi_texture():
    """Attitude ball: sky over earth with pitch marks (equirectangular)."""
    import numpy as np
    w, h = 2048, 1024; a = np.zeros((h, w, 4), np.float32); a[..., 3] = 1
    yy = np.linspace(-90, 90, h)[:, None]; xx = np.linspace(-180, 180, w)[None, :]
    a[..., :3] = np.where((yy > 0)[..., None], np.array([0.06, 0.30, 0.66]), np.array([0.22, 0.095, 0.035]))
    line = np.zeros((h, w), bool); line |= np.abs(yy) < 0.9
    for d in range(10, 90, 10):
        for s in (-1, 1): line |= (np.abs(yy - s * d) < 0.55) & (np.abs(((xx + 45) % 90) - 45) < (14 if d % 20 else 24) / np.maximum(np.cos(np.radians(d)), 0.3))
    for d in range(5, 45, 10):
        for s in (-1, 1): line |= (np.abs(yy - s * d) < 0.40) & (np.abs(((xx + 45) % 90) - 45) < 7)
    a[line, :3] = 0.92
    img = bpy.data.images.new("adi", w, h, float_buffer=False); img.pixels.foreach_set(a.ravel()); return img

def coupled():
    """Attitude indicator: the ball behind its bezel and the aircraft mark."""
    m = bpy.data.materials.new("ball"); m.use_nodes = True; p = m.node_tree.nodes["Principled BSDF"]
    t = m.node_tree.nodes.new("ShaderNodeTexImage"); t.image = adi_texture(); m.node_tree.links.new(t.outputs[0], p.inputs["Base Color"]); m.node_tree.links.new(t.outputs[0], p.inputs["Emission Color"])
    p.inputs["Emission Strength"].default_value = 0.55; p.inputs["Roughness"].default_value = 0.45
    bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=0.74); uv = bm.loops.layers.uv.new()
    for f in bm.faces:
        us = [math.atan2(l.vert.co.y, l.vert.co.x) / (2 * pi) + 0.5 for l in f.loops]
        if max(us) - min(us) > 0.5: us = [u + 1 if u < 0.5 else u for u in us]
        for l, u in zip(f.loops, us): l[uv].uv = (u, math.asin(max(-1, min(1, l.vert.co.z / 0.74))) / pi + 0.5)
    o = add(bm, m, R(-17, "X") @ R(-5, "Y"), smooth=180)
    with at(R(90, "Y")):
        pts = 0.97
        lathe([(0.735, 0.30), (0.76, 0.46), (0.80, 0.50), (0.93, 0.50), (pts, 0.44), (pts, 0.0), (0.80, 0.0)], dark, bevel=0.012)
        for k in range(-6, 7):
            a = rad(180 + k * 10); L = 0.07 if k % 3 == 0 else 0.045
            with at(R(math.degrees(a), "Z")): box((L, 0.016 if k % 3 else 0.026, 0.008), (0.765 + L / 2, 0, 0.502), mat("mark", (0.9, 0.9, 0.88), 0, 0.4, emit=0.5), bevel=0.001)
        for a in (45, 135, 225, 315):
            with at(R(a, "Z")): lathe([(0, 0), (0.045, 0), (0.045, 0.012), (0, 0.02)], steel, T(0.885, 0, 0.50), seg=32, bevel=0.004)
    ym = mat("wing", (1.0, 0.62, 0.04), 0, 0.35, emit=0.9)
    for s in (-1, 1): box((0.03, 0.34, 0.055), (0.80, 0.40 * s, 0), ym, bevel=0.008); box((0.03, 0.05, 0.12), (0.80, 0.245 * s, -0.045), ym, bevel=0.008)
    lathe([(0, 0), (0.04, 0), (0.04, 0.03), (0, 0.03)], ym, T(0.79, 0, 0) @ R(90, "Y"), bevel=0.006)
    plate([(-0.055, 0.0), (0.055, 0.0), (0, 0.10)], 0.02, ym, T(0.52, 0, 0.655) @ R(90, "Z") @ R(90, "X"))
    return dict(az=10, el=6, dist=6.8, aim=(0.2, 0.0, 0), fit=1.02)

def gimbals(free=True):
    """A gun on its gimbal mount, with the arc it can swing through. (In Star Citizen gimbals aim
    the ship's weapons.)"""
    cy = lambda: mat("cyan", (0.02, 0.55, 1.0), 0, 0.4, emit=1.5)
    # mount: base ring with its bearing teeth, turntable, yoke
    with at(T(-0.22, 0, -0.80)):
        lathe([(0, 0), (0.62, 0), (0.62, 0.09), (0.55, 0.12), (0, 0.12)], dark, bevel=0.012); bolts(16, 0.585, 0.095, 0.022)
        for k in range(44):
            a = 2 * pi * k / 44; box((0.035, 0.026, 0.06), (0.53 * cos(a), 0.53 * sin(a), 0.145), steel, R(math.degrees(a), "Z"), bevel=0.004)
        lathe([(0, 0.12), (0.49, 0.12), (0.49, 0.20), (0.44, 0.23), (0, 0.23)], ghost, bevel=0.01); lathe([(0.492, 0.15), (0.498, 0.15), (0.498, 0.175), (0.492, 0.175)], yellow)
        for s in (-1, 1):
            plate([(-0.30, 0.20), (0.30, 0.20), (0.17, 0.72), (0.12, 0.90), (-0.12, 0.90), (-0.17, 0.72)], 0.085, ghost, T(0, 0.30 * s, 0) @ R(90, "X"), bevel=0.02)
            with at(T(0, 0.34 * s, 0.76), R(-90 * s, "X")): lathe([(0, 0), (0.125, 0), (0.125, 0.06), (0.09, 0.085), (0, 0.085)], steel, bevel=0.01); bolts(6, 0.092, 0.068, 0.017, dark)
        tube([(-0.35, 0.1, 0.2), (-0.62, 0.12, 0.42), (-0.60, 0.06, 0.70), (-0.42, 0.0, 0.80)], 0.030, orange_hose)
    with at(T(-0.22, 0, -0.04)):
        cyl((0.16, -0.16, -0.50), (0.36, -0.16, 0.02), 0.052, steel); cyl((0.30, -0.16, -0.14), (0.42, -0.16, 0.17), 0.030, chrome)   # elevation jack
        with at(R(-14 if free else 0, "Y")):   # the gun, nose up
            box((0.86, 0.40, 0.36), (-0.12, 0, 0.02), dark, bevel=0.045); box((0.50, 0.30, 0.07), (-0.16, 0, 0.225), ghost, bevel=0.02)
            for k in range(5): box((0.035, 0.22, 0.02), (-0.32 + 0.08 * k, 0, 0.265), dark, bevel=0.005)
            box((0.20, 0.415, 0.20), (-0.44, 0, 0.02), ghost, bevel=0.02)
            with at(T(0.30, 0, 0.02), R(90, "Y")):
                b = lambda: mat("barrel", (0.66, 0.67, 0.70), 1.0, 0.27, grime=0.3)
                lathe([(0, 0), (0.165, 0), (0.165, 0.07), (0.135, 0.10), (0.135, 0.44), (0.115, 0.48), (0, 0.48)], ghost, bevel=0.008)
                for i in range(4):
                    for j in range(8):
                        a = 2 * pi * j / 8; box((0.02, 0.045, 0.055), (0.130 * cos(a), 0.130 * sin(a), 0.15 + 0.085 * i), dark, R(math.degrees(a), "Z"), bevel=0.006)
                lathe([(0.075, 0.46), (0.068, 0.92), (0.10, 0.93), (0.10, 1.12), (0.055, 1.12), (0.050, 0.9)], b, bevel=0.006)
                lathe([(0.102, 0.965), (0.104, 0.965), (0.104, 0.985), (0.102, 0.985)], dark); lathe([(0.102, 1.04), (0.104, 1.04), (0.104, 1.06), (0.102, 1.06)], dark); lathe([(0, 1.0), (0.052, 1.0)], mat("bore", (0.004, 0.004, 0.004), 0, 1))
        # how far it swings: a lit arc with end arrows, and the barrel's place at either end
        if free:
          with at(R(90, "X")):
            arc = lambda r, a: (r * cos(rad(a)), r * sin(rad(a))); lo, hi = -24, 52
            plate([arc(1.30, lo + (hi - lo) * k / 40) for k in range(41)] + [arc(1.255, hi - (hi - lo) * k / 40) for k in range(41)], 0.02, cy, bevel=0.0)
            for a in range(lo + 4, hi, 9):
                if abs(a - 14) > 7: plate([arc(1.255, a - 0.9), arc(1.255, a + 0.9), arc(1.17, a + 0.9), arc(1.17, a - 0.9)], 0.02, cy, bevel=0.0)
            for a, s in ((lo, -1), (hi, 1)): plate([arc(1.40, a), arc(1.155, a), arc(1.28, a + 11 * s)], 0.02, cy, bevel=0.0)
        for a in (-24, 52) if free else ():
            with at(R(-a, "Y"), T(0.45, 0, 0), R(90, "Y")): lathe([(0.0, 0), (0.12, 0), (0.12, 0.28), (0.07, 0.30), (0.07, 0.66), (0, 0.66)], glow("ghostgun", (0.03, 0.45, 1.0), 0.9, edge=(0.03, 0.75)), smooth=40)
    return dict(az=-74, el=13, dist=6.6, aim=(0.14, 0, 0.06) if free else (0.16, 0, -0.10), fit=1.22 if free else 1.10)

def sensor():
    """Targeting pod: the sensor ball in its yoke."""
    with at(T(0, 0, 0.05)):
        for s in (-1, 1):
            plate([(-0.34, 0.95), (0.34, 0.95), (0.30, 0.25), (0.22, -0.14), (0.0, -0.24), (-0.22, -0.14), (-0.30, 0.25)], 0.12, ghost, T(0, 0.74 * s, 0) @ R(90, "X"), bevel=0.03)
            with at(T(0, 0.80 * s, 0), R(-90 * s, "X")): lathe([(0, 0), (0.17, 0), (0.17, 0.05), (0.12, 0.07), (0, 0.07)], steel, bevel=0.01); bolts(8, 0.135, 0.052, 0.018, dark)
        lathe([(0, 0.78), (0.88, 0.78), (0.92, 0.82), (0.92, 1.02), (0.86, 1.06), (0, 1.06)], ghost, bevel=0.015); lathe([(0.925, 0.88), (0.935, 0.88), (0.935, 0.93), (0.925, 0.93)], dark); bolts(30, 0.89, 0.772, 0.016)
        with at(R(20, "Z"), R(6, "Y")):
            bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=0.66); add(bm, mat("podskin", (0.16, 0.18, 0.20), 0.1, 0.36, wear=0.3), smooth=180)
            def window(y, z, r, g):
                d = V((1, y, z)).normalized()
                with at(along((0, 0, 0), d)):
                    e = 0.645; lathe([(r + 0.045, math.sqrt(0.66 ** 2 - (r + 0.045) ** 2) - 0.03), (r + 0.045, e + 0.05), (r, e + 0.06), (r, e - 0.02)], steel, bevel=0.008); lathe([(0, e + 0.030), (r * 0.6, e + 0.022), (r, e + 0.005)], g, smooth=180)   # in front of the ball
                    lathe([(r * 0.55, e + 0.026), (r * 0.60, e + 0.030), (r * 0.65, e + 0.020)], dark); bolts(12, r + 0.023, e + 0.052, 0.010, dark)
            window(0.36, 0.06, 0.34, glass("g1", (0.80, 0.22, 0.015), film=(0.25, 0.10, 0.85), lit=0.35)); window(-0.86, 0.34, 0.14, glass("g2", (0.03, 0.25, 0.80), film=(0.4, 0.8, 1.0), lit=0.35)); window(-0.62, -0.42, 0.11, glass("g3", (0.02, 0.55, 0.28), film=(0.3, 0.9, 0.6), lit=0.35))
            with at(along((0, 0, 0), V((1, -0.16, -0.62)).normalized())): lathe([(0.075, 0.60), (0.075, 0.69), (0.05, 0.69)], steel); lathe([(0, 0.672), (0.052, 0.668)], glow("las", (1, 0.02, 0.01), 4))
    return dict(az=10, el=-3, dist=6.6, aim=(0, 0, 0.20), fit=1.06)

def jet(wings=None):
    """A stealth fighter, nose along +X."""
    skin = lambda: mat("skin", (0.30, 0.335, 0.37), 0.15, 0.40, wear=0.5, grime=0.15)
    secs = [(1.42, .004, .004, .004, 0), (1.20, .075, .045, .035, .0), (0.95, .135, .085, .065, .0), (0.65, .190, .135, .085, .0), (0.35, .300, .150, .115, .0), (0.0, .340, .150, .125, .0), (-0.5, .330, .135, .120, .0), (-0.85, .290, .100, .100, .0), (-1.02, .250, .070, .075, .0)]
    bm = bmesh.new(); rings = []
    for x, hw, up, dn, _ in secs:
        rings.append([bm.verts.new((x, y * hw, z)) for y, z in ((1, 0), (.62, up * .62), (.25, up), (-.25, up), (-.62, up * .62), (-1, 0), (-.66, -dn * .85), (-.3, -dn), (.3, -dn), (.66, -dn * .85))])
    for a, b in zip(rings, rings[1:]):
        for k in range(10): bm.faces.new((a[k], a[(k + 1) % 10], b[(k + 1) % 10], b[k]))
    bm.faces.new(rings[-1]); add(bm, skin, bevel=0.006, smooth=24)
    for s in (-1, 1):
        if wings: wings(s, skin)
        else: plate([(0.42, 0.26 * s), (-0.36, 1.04 * s), (-0.58, 1.04 * s), (-0.66, 0.60 * s), (-0.72, 0.26 * s)], 0.034, skin, bevel=0.012)
        plate([(-0.70, 0.24 * s), (-1.06, 0.62 * s), (-1.24, 0.60 * s), (-1.26, 0.42 * s), (-1.00, 0.22 * s)], 0.026, skin, bevel=0.010)
        with at(T(0, 0.25 * s, 0.07), R(-28 * s, "X")): plate([(-0.42, 0.0), (-0.78, 0.46), (-1.02, 0.46), (-1.00, 0.0)], 0.028, skin, R(90, "X"), bevel=0.010)
        box((0.20, 0.14, 0.11), (-1.06, 0.125 * s, 0.0), titan, bevel=0.015); box((0.02, 0.11, 0.07), (-1.165, 0.125 * s, 0), glow("ab", (1.0, 0.45, 0.10), 4), bevel=0.01)
        box((0.16, 0.05, 0.14), (0.44, 0.27 * s, -0.01), dark, R(-18 * s, "Z"), bevel=0.01)
    bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=48, v_segments=32, radius=1); bmesh.ops.scale(bm, vec=(0.31, 0.088, 0.115), verts=bm.verts)
    add(bm, glass("canopy", (0.42, 0.22, 0.04), film=(0.9, 0.6, 0.2)), T(0.66, 0, 0.115), smooth=180)

def dome(hit, reach, faint=0.55, fill=0.0):
    """The shield: a shell of hexagons, brightest round `hit` (a direction), out to `reach`."""
    shades = (((0.70, 0.92, 1), 3.0), ((0.15, 0.62, 1), 2.4), ((0.04, 0.36, 1), 1.5), ((0.03, 0.26, 0.9), faint))
    bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=1.0); add(bm, glow("shell", (0.04, 0.34, 1.0), 1.5, edge=(0.02, 0.85)), smooth=180)
    ico = bmesh.new(); bmesh.ops.create_icosphere(ico, subdivisions=4, radius=1.0); ico.faces.ensure_lookup_table(); hit = V(hit).normalized()
    c = {f.index: f.calc_center_median().normalized() for f in ico.faces}; levels = [bmesh.new() for _ in range(4)]
    for e in ico.edges:
        a, b = (c[f.index] for f in e.link_faces); d = ((a + b) / 2 - hit).length / reach
        lv = 0 if d < 0.35 else 1 if d < 0.62 else 2 if d < 1.0 else 3
        bmx = levels[lv]; w = 0.0055 if lv < 3 else 0.003; m = (a + b).normalized(); side = (b - a).cross(m).normalized() * w
        bmx.faces.new([bmx.verts.new(p * 1.002) for p in (a - side, a + side, b + side, b - side)])
    for bmx, (col, k) in zip(levels, shades): add(bmx, glow("hex", col, k))
    if fill:   # the part that's meant, as solid light
        bmx = bmesh.new()
        for v in ico.verts:
            if (v.co.normalized() - hit).length < reach * 0.92:
                n = v.co.normalized(); u = n.orthogonal().normalized(); w = n.cross(u)
                ring = sorted((c[f.index] for f in v.link_faces), key=lambda p: math.atan2(p.dot(w), p.dot(u))); mid = sum(ring, V()) / len(ring)
                bmx.faces.new([bmx.verts.new((mid + (p - mid) * 0.86) * 1.0) for p in ring])
        add(bmx, glow("fill", (0.10, 0.60, 1.0), fill, edge=(0.55, 0.9)))
    ico.free()

def shields():
    """The fighter inside its shield, taking a hit."""
    with at(R(-8, "Z"), T(0.0, 0, -0.06), R(-12, "Y"), R(24, "X"), Matrix.Scale(0.78, 4)): jet()
    dome((0.80, -0.10, 0.62), 0.8); bulb(V((0.80, -0.10, 0.62)).normalized() * 0.86, (0.2, 0.6, 1), 16)
    return dict(az=-48, el=30, dist=6.6, aim=(0, 0, 0), fit=1.08)

def face_of(direction):
    """One face of the shield lit, seen from behind and above: front is up, left is left."""
    def build():
        with at(T(-0.02, 0, -0.04), Matrix.Scale(0.62, 4)): jet()
        dome(direction, 0.78, faint=0.22, fill=1.15); bulb(V(direction) * 0.8, (0.2, 0.6, 1), 14)
        return dict(az=180, el=70, dist=6.6, aim=(0, 0, 0), fit=1.10)
    return build

def shield_reset():
    with at(T(-0.02, 0, -0.04), Matrix.Scale(0.62, 4)): jet()
    dome((0, 0, 1), 2.2, faint=1.0)
    return dict(az=180, el=70, dist=6.6, aim=(0, 0, -0.04), fit=1.52, over=lambda: turn_back(0, 0.03, 0.70))

def lights():
    """Landing light, lit."""
    with at(R(90, "Y"), R(0, "Z")):
        lathe([(0, -0.62), (0.20, -0.60), (0.34, -0.50), (0.58, -0.16), (0.74, 0.02), (0.80, 0.06), (0.80, 0.18), (0.74, 0.20), (0.70, 0.16)], dark, bevel=0.01)
        for k in range(7): lathe([(r := 0.30 + 0.055 * k, z := -0.53 + 0.066 * k), (r + 0.10, z + 0.005), (r + 0.10, z + 0.022), (r + 0.02, z + 0.028)], dark, bevel=0.004)
        lathe([(0.71, 0.16), (0.60, 0.02), (0.42, -0.16), (0.20, -0.30), (0, -0.34)], chrome, smooth=180); bolts(12, 0.77, 0.20, 0.022)
        lathe([(0, 0.02), (0.10, 0.0), (0.12, -0.08), (0.09, -0.26), (0, -0.30)], glow("bulb", (1.0, 0.82, 0.50), 6), smooth=180)
        for k in range(1, 8): lathe([(0.09 * k - 0.012, 0.135), (0.09 * k, 0.155), (0.09 * k + 0.012, 0.135)], glow("fres", (1.0, 0.78, 0.45), 0.8))
        with at(T(0, 0, 0.12)): lathe([(0.66 + 0.30 * i / 20, 1.7 * i / 20) for i in range(21)], glow("beam", (1.0, 0.80, 0.48), 0.8, fade=(0, 1.7)), smooth=180)
        bulb((0, 0, 0.12), (1, 0.80, 0.5), 26, 0.2)
    for s in (-1, 1): plate([(-0.10, 0.10), (0.10, 0.10), (0.16, -0.95), (-0.16, -0.95)], 0.06, steel, T(-0.02, 0.86 * s, 0) @ R(90, "X"), bevel=0.015); cyl((-0.02, 0.80 * s, 0), (-0.02, 0.96 * s, 0), 0.085, dark)
    box((0.36, 1.80, 0.07), (-0.02, 0, -0.95), steel, bevel=0.02); tube([(-0.6, 0, 0), (-0.85, 0.1, -0.15), (-0.7, 0.25, -0.6), (-0.3, 0.3, -0.92)], 0.04, orange_hose)
    return dict(az=-40, el=6, dist=6.8, aim=(0.16, -0.05, -0.08), fit=1.16)


# ---------------------------------------------------------------- lit marks in front of an object
# (drawn in the picture's plane: x from -1 to 1 across the key, y from 0.80 down to the label at -0.74)
cyan = lambda: mat("cyan", (0.02, 0.55, 1.0), 0, 0.4, emit=1.5)
def arrow(x, y, way, size, m=cyan):
    """way: 1 up, -1 down."""
    with at(T(x, y, 0), Matrix.Scale(size, 4), R(0 if way > 0 else 180, "Z")):
        plate([(-0.10, -0.5), (0.10, -0.5), (0.10, 0.06), (0.27, 0.06), (0, 0.5), (-0.27, 0.06), (-0.10, 0.06)], 0.05, m, bevel=0.012)

def turn_back(x, y, r, w=0.045, m=cyan):
    """A reset arrow: most of a circle, with its head."""
    p = lambda q, a: (x + q * cos(rad(a)), y + q * sin(rad(a))); lo, hi = 62, 385
    plate([p(r + w, lo + (hi - lo) * k / 70) for k in range(71)] + [p(r - w, hi - (hi - lo) * k / 70) for k in range(71)], 0.04, m, bevel=0.008)
    plate([p(r + w * 3.4, lo), p(r - w * 3.4, lo), p(r, lo - 24)], 0.04, m, bevel=0.008)

def level(x, n, way):
    """Six power segments, n lit, and which way the key moves them."""
    on = mat("segon", (0.02, 0.75, 1.0), 0, 0.35, emit=1.3); off = mat("segoff", (0.02, 0.05, 0.07), 0, 0.4)
    plate([(x - 0.17, -0.66), (x + 0.17, -0.66), (x + 0.17, 0.34), (x - 0.17, 0.34)], 0.03, dark, T(0, 0, -0.03), bevel=0.012)
    for k in range(6): box((0.25, 0.115, 0.04), (x, -0.565 + 0.155 * k, 0), on if k < n else off, bevel=0.012)
    arrow(x, 0.57, way, 0.40)

def letters(t, loc, size, m, rot=Matrix(), depth=0.01):
    c = bpy.data.curves.new("txt", "FONT"); c.body = t; c.size = size; c.align_x = "CENTER"; c.align_y = "CENTER"; c.extrude = depth
    c.font = bpy.data.fonts.load(FONT); o = bpy.data.objects.new("txt", c); bpy.context.collection.objects.link(o); o.matrix_world = G[-1] @ T(*loc) @ rot; c.materials.append(m() if callable(m) else m)

paintw = lambda: mat("mark", (0.9, 0.9, 0.88), 0, 0.4, emit=0.5)

def powered(build, n, way):
    """An object with the power level beside it."""
    def go():
        v = dict(build()); v["fit"] *= 1.22; v["shift"] = 0.27; v["over"] = lambda: level(0.74, n, way); return v
    return go

def config():
    """Swing wings: changing the ship's shape."""
    def wing(s, m, a=22):
        with at(T(0.02, 0.27 * s, 0.0), R(-a * s, "Z")): plate([(0.16, -0.06 * s), (0.10, 1.02 * s), (-0.08, 1.06 * s), (-0.26, 0.0)], 0.036, m, bevel=0.012)
    with at(R(0, "Z"), Matrix.Scale(0.92, 4)):
        jet(lambda s, m: wing(s, m, 14))
        g = glow("ghostwing", (0.03, 0.45, 1.0), 0.9, edge=(0.12, 0.85))
        for s in (-1, 1):
            wing(s, g, 58); p = lambda q, a: (0.02 + q * sin(rad(90 - a)) * 0 + q * cos(rad(90 + a)), s * (0.27 + q * sin(rad(90 + a))))
            plate([p(1.20, 16 + 36 * k / 20) for k in range(21)] + [p(1.15, 52 - 36 * k / 20) for k in range(21)], 0.02, cyan, bevel=0.0)
            plate([p(1.27, 52), p(1.08, 52), p(1.175, 64)], 0.02, cyan, bevel=0.0)
    return dict(az=180, el=62, dist=6.6, aim=(-0.04, 0, 0), fit=1.22)

def doors(gap=0.22):
    """A pressure door in the hull: two leaves sliding apart."""
    with at(R(90, "Z"), R(90, "X")):   # X across, Y up, Z towards the viewer
        for x in (-1, 1): box((0.26, 1.90, 0.22), (0.86 * x, 0, 0.02), ghost, bevel=0.03); [lathe([(0, 0), (0.035, 0), (0.035, 0.02), (0, 0.03)], steel, T(0.90 * x, y, 0.13), seg=24, bevel=0.004) for y in (-0.75, -0.45, -0.15, 0.15, 0.45, 0.75)]
        for y in (-1, 1): box((1.98, 0.24, 0.22), (0, 0.90 * y, 0.02), ghost, bevel=0.03)
        box((0.40, 0.05, 0.03), (0, 0.88, 0.14), glow("strip", (0.05, 0.9, 0.35) if gap > 0.3 else (1, 0.5, 0.05), 1.4), bevel=0.008)
        if gap: box((1.5, 1.6, 0.02), (0, 0, -0.55), mat("inside", (0.30, 0.31, 0.33), 0, 0.5)); [box((0.05, 1.6, 0.5), (0.70 * x, 0, -0.3), steel) for x in (-1, 1)]; box((1.5, 0.05, 0.6), (0, -0.78, -0.25), steel); bulb((0, 0.2, -0.22), (1, 0.70, 0.36), 9); [box((0.10, 0.30, 0.03), (q, 0.45, -0.52), glow("tubelight", (1.0, 0.80, 0.48), 1.6), bevel=0.01) for q in (-0.28, 0.28)]; [box((1.4, 0.035, 0.05), (0, -0.55 + 0.3 * q, -0.53), dark, bevel=0.006) for q in range(4)]
        for x in (-1, 1):
            wide = min(0.72, 0.86 - gap)   # the rest has slid into the frame
            with at(T(x * (gap + 0.005 + wide / 2), 0, -0.03)):
                box((wide, 1.60, 0.09), (0, 0, 0), dark, bevel=0.015)
                if wide < 0.5: box((0.05, 0.36, 0.05), (-(wide / 2 - 0.09) * x, 0.02, 0.07), chrome, bevel=0.015); [box((wide * 0.5, 0.035, 0.03), (0.05 * x, 0.5 - 0.09 * k, 0.05), steel, bevel=0.006) for k in range(3)]; continue
                box((0.50, 0.50, 0.03), (0.03 * x, 0.42, 0.05), steel, bevel=0.03); box((0.40, 0.40, 0.02), (0.03 * x, 0.42, 0.062), glass("port", (0.03, 0.10, 0.16), film=(0.2, 0.5, 0.8)), bevel=0.03)
                for k in range(3): box((0.46, 0.035, 0.03), (0.03 * x, -0.02 - 0.09 * k, 0.05), steel, bevel=0.006)
                for k in range(7):
                    y = -0.70 + 0.07 * k; plate([(-0.33 * x, y), (-0.33 * x, y + 0.035), (-0.24 * x, y + 0.075), (-0.24 * x, y + 0.04)], 0.012, yellow, T(0, 0, 0.048), bevel=0.0)
                box((0.05, 0.36, 0.05), (-0.25 * x, 0.02, 0.07), chrome, bevel=0.015)
    return dict(az=14, el=6, dist=6.8, aim=(0, 0, 0.06), fit=1.06)

def locks(bolts_out=True, lamp=None):
    """Hatch wheel driving its locking bolts."""
    with at(R(90, "Z"), R(90, "X")):
        lathe([(0.80, -0.05), (0.80, 0.10), (0.84, 0.14), (1.06, 0.14), (1.10, 0.10), (1.10, -0.05)], ghost, bevel=0.015); bolts(20, 0.95, 0.14, 0.032)
        lathe([(0, 0.02), (0.74, 0.02), (0.77, -0.02), (0.77, -0.1)], dark, bevel=0.01); lathe([(0.52, 0.02), (0.56, 0.045), (0.60, 0.02)], steel)
        for k in range(4):
            with at(R(45 + 90 * k, "Z")):
                box((0.34, 0.20, 0.09), (0.50, 0, 0.07), ghost, bevel=0.02); cyl((0.40, 0, 0.09), (0.93 if bolts_out else 0.62, 0, 0.09), 0.062, chrome); box((0.10, 0.22, 0.12), (0.88, 0, 0.15), steel, bevel=0.015)
        with at(T(0, 0, 0.30), R(0 if bolts_out else 60, "Z")):
            bm = bmesh.new(); ring = []
            for i in range(72):
                a = 2 * pi * i / 72; ring.append([bm.verts.new(((0.42 + 0.052 * cos(2 * pi * j / 16)) * cos(a), (0.42 + 0.052 * cos(2 * pi * j / 16)) * sin(a), 0.052 * sin(2 * pi * j / 16))) for j in range(16)])
            for i in range(72):
                for j in range(16): bm.faces.new((ring[i][j], ring[(i + 1) % 72][j], ring[(i + 1) % 72][(j + 1) % 16], ring[i][(j + 1) % 16]))
            add(bm, red, smooth=180)
            for k in range(3): cyl((0, 0, 0), (0.42 * cos(2 * pi * k / 3 + pi / 2), 0.42 * sin(2 * pi * k / 3 + pi / 2), 0), 0.036, red)
            lathe([(0, -0.22), (0.10, -0.22), (0.10, 0.03), (0.07, 0.06), (0, 0.06)], steel, bevel=0.01)
        col = (0.03, 0.95, 0.25) if bolts_out else (1.0, 0.50, 0.03)
        if lamp: lathe([(0.635, 0.03), (0.665, 0.055), (0.695, 0.03)], glow("lkring", col, 1.5), smooth=180); [lathe([(0, 0), (0.05, 0), (0.04, 0.03), (0, 0.04)], glow("lk", col, 1.6), T(0.95 * cos(rad(a)), 0.95 * sin(rad(a)), 0.15), smooth=180) for a in (0, 90, 180, 270)]
    return dict(az=20, el=10, dist=6.8, aim=(0.05, 0, 0.04), fit=1.14)

def gauge(numbers, needle, red_from, unit, over=None, sweep=(225, -45)):
    """A round instrument: numbers round the dial, a red zone and the needle."""
    def build():
        n = len(numbers); ang = lambda t: sweep[0] + (sweep[1] - sweep[0]) * t
        with at(R(90, "Z"), R(90, "X")):
            lathe([(0.80, 0.02), (0.83, 0.16), (0.87, 0.19), (0.97, 0.19), (1.01, 0.14), (1.01, -0.2)], dark, bevel=0.012); lathe([(0, 0), (0.82, 0)], mat("dial", (0.012, 0.013, 0.015), 0, 0.6))
            for a in (45, 135, 225, 315): lathe([(0, 0), (0.042, 0), (0.042, 0.012), (0, 0.02)], steel, T(0.915 * cos(rad(a)), 0.915 * sin(rad(a)), 0.19), seg=32, bevel=0.004)
            for k in range((n - 1) * 5 + 1):
                t = k / ((n - 1) * 5); L = 0.13 if k % 5 == 0 else 0.07
                with at(R(ang(t), "Z")): box((L, 0.028 if k % 5 == 0 else 0.014, 0.008), (0.775 - L / 2, 0, 0.01), mat("redm", (1, 0.03, 0.02), 0, 0.4, emit=0.9) if t > red_from + 1e-6 else paintw, bevel=0.0)
            for k, x in enumerate(numbers): letters(x, (0.53 * cos(rad(ang(k / (n - 1)))), 0.53 * sin(rad(ang(k / (n - 1)))), 0.01), 0.20, paintw)
            q = lambda rr, a: (rr * cos(rad(a)), rr * sin(rad(a))); A, B = ang(red_from), ang(1.0)
            plate([q(0.81, A + (B - A) * k / 30) for k in range(31)] + [q(0.785, B + (A - B) * k / 30) for k in range(31)], 0.012, mat("redm", (1, 0.03, 0.02), 0, 0.4, emit=0.9), T(0, 0, 0.012), bevel=0.0)
            letters(unit, (0, -0.30, 0.01), 0.15, paintw)
            with at(R(ang(needle), "Z"), T(0, 0, 0.05)): plate([(-0.20, 0.032), (-0.20, -0.032), (0.48, -0.026), (0.72, 0), (0.48, 0.026)], 0.018, mat("needle", (1.0, 0.45, 0.02), 0, 0.35, emit=0.9), bevel=0.004)
            lathe([(0, 0.02), (0.10, 0.02), (0.10, 0.085), (0.07, 0.10), (0, 0.10)], dark, bevel=0.008)
        v = dict(az=10, el=6, dist=6.8, aim=(0.1, 0, 0), fit=1.06)
        if over: v["over"] = over; v["fit"] = 1.62
        return v
    return build

def stick():
    """Side-stick grip, with fine movement marks."""
    with at(T(0, 0, -0.12)):
        for k in range(5): lathe([(0.44 - 0.05 * k, -0.74 + 0.075 * k), (0.47 - 0.05 * k, -0.705 + 0.075 * k), (0.40 - 0.05 * k, -0.665 + 0.075 * k)], rubber, smooth=60)
        lathe([(0, -0.78), (0.62, -0.78), (0.62, -0.72), (0.50, -0.70), (0, -0.70)], ghost, bevel=0.012); bolts(8, 0.56, -0.72, 0.028)
        with at(R(6, "Y")):
            cyl((0, 0, -0.45), (0, 0, -0.10), 0.085, steel)
            with at(Matrix.Diagonal((1.12, 0.82, 1, 1))): sweep([(0.00, 0, -0.22), (0.02, 0, -0.12), (0.03, 0, 0.05), (0.01, 0, 0.25), (-0.02, 0, 0.45), (-0.03, 0, 0.62), (0.01, 0, 0.76)], [0.20, 0.225, 0.195, 0.20, 0.19, 0.215, 0.24], mat("grip", (0.045, 0.048, 0.05), 0, 0.55, bump=0.15))
            with at(T(0.05, 0, 0.82), R(-12, "Y")):
                box((0.60, 0.46, 0.26), (0, 0, 0), mat("grip", (0.045, 0.048, 0.05)), bevel=0.085)
                for y, m in ((0.12, red), (-0.12, steel)): lathe([(0, 0), (0.070, 0), (0.066, 0.05), (0, 0.065)], m, T(-0.12, y, 0.125), bevel=0.008)
                lathe([(0.10, 0), (0.10, 0.03), (0.05, 0.035), (0.045, 0.10), (0.085, 0.12), (0.07, 0.15), (0, 0.15)], dark, T(0.13, 0, 0.12), bevel=0.006); box((0.12, 0.10, 0.10), (-0.34, 0, 0.02), yellow, bevel=0.02)
            with at(T(0.24, 0, 0.50), R(20, "Y")): box((0.07, 0.13, 0.26), (0, 0, 0), red, bevel=0.03)
            for k in range(4): box((0.40, 0.36, 0.012), (0.0, 0, 0.02 + 0.12 * k), dark, bevel=0.004)
    def over():
        for s in (-1, 1):
            with at(T(0.64 * s, 0.50, 0), R(-90 * s, "Z")): arrow(0, 0, 1, 0.34)
            for k in range(3): box((0.016, 0.09 + 0.03 * (k % 2), 0.02), (0.40 * s + 0.05 * s * k, 0.50, 0), cyan, bevel=0.0)
    return dict(az=-58, el=14, dist=6.6, aim=(0, 0, 0.06), fit=1.04, over=over)

def goggles():
    """Night-vision binocular."""
    with at(R(0, "Z")):
        for s in (-1, 1):
            with at(T(0, 0.40 * s, -0.04), R(90, "Y")):
                lathe([(0.0, -0.75), (0.24, -0.75), (0.26, -0.70), (0.26, -0.50), (0.21, -0.46), (0.21, -0.20), (0.29, -0.12), (0.30, 0.25), (0.345, 0.30), (0.345, 0.56), (0.31, 0.60), (0.285, 0.60), (0.27, 0.50)], mat("nvg", (0.05, 0.06, 0.05), 0.1, 0.45, wear=0.7), bevel=0.008)
                for k in range(24): box((0.02, 0.03, 0.22), (0.348 * cos(2 * pi * k / 24), 0.348 * sin(2 * pi * k / 24), 0.43), dark, R(15 * k, "Z"), bevel=0.005)
                lathe([(0, 0.55), (0.15, 0.54), (0.275, 0.50)], glow("phos", (0.04, 0.95, 0.18), 0.9), smooth=180); lathe([(0.10, 0.555), (0.13, 0.565), (0.16, 0.55)], glow("phos2", (0.5, 1.0, 0.5), 1.4)); lathe([(0.275, 0.54), (0.20, 0.575), (0, 0.59)], glow("lens", (0.3, 1.0, 0.5), 0.6, edge=(0.0, 0.5)), smooth=180)
            bulb((0.75, 0.40 * s, -0.04), (0.1, 1, 0.3), 5)
        box((0.46, 0.56, 0.16), (-0.02, 0, 0.16), dark, bevel=0.04); box((0.34, 0.24, 0.40), (-0.08, 0, 0.40), ghost, bevel=0.04); cyl((-0.06, -0.20, 0.46), (-0.06, 0.20, 0.46), 0.085, steel); box((0.12, 0.40, 0.46), (-0.22, 0, 0.62), dark, bevel=0.03)
    return dict(az=24, el=8, dist=6.6, aim=(0, 0, 0.12), fit=1.02)

def cruise():
    """Holding speed: the fighter in level flight, trails behind it."""
    with at(R(0, "Z")):
        with at(T(0.12, 0, 0), Matrix.Scale(0.86, 4)): jet()
        for y in (-0.80, 0.80): lathe([(0.0, 0), (0.016, 0.02), (0.035, 0.7), (0.07, 1.8)], glow("trail", (0.75, 0.88, 1.0), 0.75, fade=(0, 1.8)), T(-0.40, y, 0) @ R(-90, "Y"), smooth=180)
        for y in (-0.11, 0.11): lathe([(0.0, 0), (0.05, 0.02), (0.035, 0.5), (0.0, 1.1)], glow("burn", (0.25, 0.60, 1.0), 1.4, fade=(0, 1.1)), T(-0.90, y, 0) @ R(-90, "Y"), smooth=180)
        for y, z, x, L in ((-1.15, 0.25, 0.5, 0.9), (1.2, -0.2, 0.7, 1.0), (-1.5, -0.35, -0.2, 0.8), (0.75, 0.5, 0.9, 0.7), (1.6, 0.35, -0.3, 0.9), (-0.7, -0.5, 1.1, 0.8)): cyl((x, y, z), (x - L, y, z), 0.011, glow("streak", (0.35, 0.65, 1.0), 0.55), bevel=0)
    return dict(az=-142, el=26, dist=6.6, aim=(-0.22, 0, 0), fit=1.12)

def throttle(way):
    def build():
        with at(T(0, 0, -0.30)):
            box((1.75, 0.95, 0.40), (0, 0, -0.35), dark, bevel=0.04); box((1.62, 0.82, 0.03), (0, 0, -0.14), mat("panel", (0.06, 0.065, 0.07), 0, 0.55, wear=0.5), bevel=0.01)
            for y in (-0.17, 0.17): box((1.30, 0.07, 0.012), (0, y, -0.122), mat("slot", (0.003, 0.003, 0.003), 0, 1), bevel=0.0)
            for k in range(9): box((0.018, 0.10 if k % 4 else 0.16, 0.008), (-0.60 + 0.15 * k, -0.33, -0.122), paintw, bevel=0.0)
            x = 0.34 * way
            with at(T(x * 0.4, 0, -0.45), R(24 * way, "Y")):
                for y in (-0.17, 0.17): box((0.10, 0.05, 0.95), (0, y, 0.45), steel, bevel=0.015)
                with at(T(0, 0, 1.02)):
                    with at(R(90, "X")): lathe([(0, -0.44), (0.19, -0.44), (0.215, -0.40), (0.20, -0.15), (0.185, 0.0), (0.20, 0.20), (0.22, 0.40), (0.19, 0.44), (0, 0.44)], mat("grip", (0.045, 0.048, 0.05), 0, 0.5, bump=0.15), bevel=0.01)
                    box((0.26, 0.60, 0.14), (0.02, 0, 0.14), mat("grip", (0.045, 0.048, 0.05)), bevel=0.05); lathe([(0, 0), (0.06, 0), (0.055, 0.04), (0, 0.05)], red, T(0.0, -0.18, 0.205)); lathe([(0.08, 0), (0.08, 0.03), (0.04, 0.035), (0.04, 0.09), (0.07, 0.11), (0, 0.12)], steel, T(0.0, 0.06, 0.205))
                    box((0.05, 0.12, 0.10), (-0.20, -0.2, 0.02), steel, bevel=0.012)
        return dict(az=-62, el=22, dist=6.6, aim=(0.05, 0, 0.02), fit=1.12, shift=0.16, over=lambda: arrow(0.72, 0.12, way, 0.72))
    return build

def starmap():
    """Holographic planet over its projector."""
    with at(T(0, 0, 0.10)):
        bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=0.56); add(bm, glow("planet", (0.03, 0.38, 1.0), 1.3, edge=(0.22, 0.95)), smooth=180)
        ring = lambda r, w, m, rot=Matrix(): lathe([(r - w, 0), (r, w), (r + w, 0), (r, -w), (r - w, 0)], m, rot, smooth=180)
        thin = glow("grid", (0.10, 0.62, 1.0), 1.1)
        for lat in (-50, -25, 0, 25, 50): ring(0.565 * cos(rad(lat)), 0.005, thin, T(0, 0, 0.565 * sin(rad(lat))))
        for k in range(6): ring(0.565, 0.005, thin, R(30 * k, "Z") @ R(90, "X"))
        tilt = R(18, "X") @ R(-10, "Y")
        for r, m in ((0.80, glow("orb1", (1.0, 0.55, 0.08), 1.1)), (1.02, glow("orb2", (0.25, 0.75, 1.0), 0.9))): ring(r, 0.008, m, tilt)
        for r, a, q, c in ((0.80, -50, 0.085, (0.75, 0.30, 0.08)), (1.02, 25, 0.065, (0.45, 0.60, 0.70)), (1.02, 190, 0.095, (0.10, 0.45, 0.30))):
            with at(tilt, T(r * cos(rad(a)), r * sin(rad(a)), 0)): bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=40, v_segments=24, radius=q); add(bm, mat("moon%d" % a, c, 0, 0.5, emit=0.25), smooth=180)
    with at(T(0, 0, -0.95)):
        lathe([(0, 0), (0.62, 0), (0.62, 0.08), (0.50, 0.16), (0.42, 0.16), (0.38, 0.12), (0, 0.12)], dark, bevel=0.012); lathe([(0.395, 0.135), (0.44, 0.165)], glow("proj", (0.1, 0.6, 1.0), 1.8)); lathe([(0.30, 0.13), (0.62, 0.75)], glow("ray", (0.05, 0.45, 1.0), 0.45, fade=(0.1, 0.75)), smooth=180)
    return dict(az=-60, el=16, dist=6.6, aim=(0, 0, -0.06), fit=1.12)

def button(yes):
    """A lit annunciator push-button in its metal guard."""
    def build():
        col = (0.02, 0.80, 0.20) if yes else (0.95, 0.03, 0.02)
        with at(R(90, "Z"), R(90, "X")):
            box((1.80, 1.80, 0.14), (0, 0, -0.10), mat("panel", (0.06, 0.065, 0.07), 0, 0.55, wear=0.5), bevel=0.04)
            for x in (-0.78, 0.78):
                for y in (-0.78, 0.78): lathe([(0, 0), (0.07, 0), (0.07, 0.02), (0, 0.03)], steel, T(x, y, -0.03), seg=32, bevel=0.006)
            for x, y, w, h in ((0.66, 0, 0.12, 1.44), (-0.66, 0, 0.12, 1.44), (0, 0.66, 1.44, 0.12), (0, -0.66, 1.44, 0.12)): box((w, h, 0.34), (x, y, 0.10), steel, bevel=0.03)
            box((1.16, 1.16, 0.26), (0, 0, 0.10), dark, bevel=0.06)
            box((1.02, 1.02, 0.05), (0, 0, 0.235), mat("cap%d" % yes, tuple(c * 0.45 for c in col), 0, 0.25, emit=0.35, coat=1.0, grime=0.1), bevel=0.05)
            m = glow("sign", (0.75, 1.0, 0.80) if yes else (1.0, 0.82, 0.78), 1.25)
            if yes: plate([(-0.36, 0.02), (-0.25, 0.13), (-0.10, -0.03), (0.27, 0.33), (0.38, 0.22), (-0.10, -0.26)], 0.03, m, T(0, 0, 0.27), bevel=0.006)
            else: [box((0.80, 0.155, 0.03), (0, 0, 0.27), m, R(a, "Z"), bevel=0.006) for a in (45, -45)]
            bulb((0, 0, 0.9), col, 14, 0.3)
        return dict(az=24, el=20, dist=6.8, aim=(0.08, 0, 0.0), fit=1.06)
    return build

def master():
    """Mode selector: NAV or SCM."""
    with at(R(90, "Z"), R(90, "X")):
        box((1.95, 1.95, 0.12), (0, 0, -0.06), mat("panel", (0.06, 0.065, 0.07), 0, 0.55, wear=0.5), bevel=0.03)
        for x in (-0.85, 0.85):
            for y in (-0.85, 0.85): lathe([(0, 0), (0.06, 0), (0.06, 0.02), (0, 0.03)], steel, T(x, y, 0), seg=32, bevel=0.006)
        letters("NAV", (-0.56, 0.66, 0.005), 0.34, paintw); letters("SCM", (0.56, 0.66, 0.005), 0.34, mat("amb", (0.02, 0.60, 1.0), 0, 0.4, emit=1.6))
        for a in (130, 50): 
            with at(R(a, "Z")): box((0.13, 0.04, 0.008), (0.62, 0, 0.004), paintw, bevel=0.0)
        with at(T(0, -0.14, 0)):
            lathe([(0, 0), (0.50, 0), (0.50, 0.05), (0.44, 0.08), (0, 0.08)], steel, bevel=0.01)
            for k in range(28): box((0.05, 0.05, 0.24), (0.395 * cos(2 * pi * k / 28), 0.395 * sin(2 * pi * k / 28), 0.20), dark, R(360 * k / 28, "Z"), bevel=0.012)
            lathe([(0, 0.06), (0.39, 0.06), (0.39, 0.34), (0.35, 0.38), (0, 0.38)], dark, bevel=0.01)
            with at(R(52, "Z")): box((0.84, 0.17, 0.20), (0.03, 0, 0.44), dark, bevel=0.04); box((0.36, 0.04, 0.012), (0.24, 0, 0.545), paintw, bevel=0.0)
    return dict(az=22, el=22, dist=6.8, aim=(0.1, 0, 0.0), fit=1.08)

def tower():
    """The control tower, cab lit."""
    with at(T(0, 0, -0.22)):
        lathe([(0, -0.95), (0.95, -0.95), (0.95, -0.80), (0, -0.80)], dark, seg=8, bevel=0.02); lathe([(0.34, -0.80), (0.24, -0.45), (0.215, 0.20), (0.34, 0.36)], white, seg=8, smooth=20)
        for k in range(8):
            with at(R(45 * k + 22.5, "Z")): box((0.02, 0.07, 0.12), (0.215, 0, -0.25), dark, bevel=0.004); box((0.02, 0.07, 0.12), (0.205, 0, 0.02), dark, bevel=0.004)
        lathe([(0.34, 0.34), (0.60, 0.40), (0.62, 0.46), (0.56, 0.50), (0, 0.50)], ghost, seg=8, smooth=20, bevel=0.01)
        lathe([(0.50, 0.49), (0.66, 0.86)], glow("cab", (1.0, 0.66, 0.24), 0.85), seg=8, smooth=20)
        for k in range(8):
            a = 2 * pi * k / 8; cyl((0.505 * cos(a), 0.505 * sin(a), 0.49), (0.67 * cos(a), 0.67 * sin(a), 0.87), 0.024, dark)
        lathe([(0, 0.86), (0.76, 0.86), (0.76, 0.93), (0.60, 0.99), (0, 1.02)], ghost, seg=8, smooth=20, bevel=0.012)
        lathe([(0.60, 0.50), (0.61, 0.60), (0.60, 0.61)], steel, seg=8)
        cyl((0.10, 0.10, 1.0), (0.10, 0.10, 1.42), 0.018, steel); lathe([(0, 0), (0.05, 0.03), (0.05, 0.08), (0, 0.11)], glow("beacon", (1.0, 0.03, 0.02), 2.2), T(0.10, 0.10, 1.40), smooth=180); cyl((-0.20, -0.1, 1.0), (-0.20, -0.1, 1.25), 0.014, steel); box((0.34, 0.05, 0.10), (-0.20, -0.1, 1.27), steel, R(30, "Z"), bevel=0.01)
        bulb((0, 0, 0.7), (1, 0.7, 0.3), 12)
    def over():
        for s in (-1, 1):
            for r in (0.30, 0.44): plate([(s * (0.46 + r * cos(rad(a))), 0.62 + r * sin(rad(a))) for a in range(-42, 43, 4)] + [(s * (0.46 + (r - 0.045) * cos(rad(a))), 0.62 + (r - 0.045) * sin(rad(a))) for a in range(42, -43, -4)], 0.02, cyan, bevel=0.0)
    return dict(az=-70, el=4, dist=6.8, aim=(0, 0, 0.12), fit=1.16, over=over)

def autoland():
    """Guided down to the runway lights."""
    with at(T(0, 0, -0.55)):
        plate([(-1.5, -0.46), (5.5, -0.46), (5.5, 0.46), (-1.5, 0.46)], 0.03, mat("tarmac", (0.035, 0.037, 0.04), 0, 0.8), bevel=0.0)
        for k in range(9): box((0.34, 0.035, 0.006), (-0.9 + 0.75 * k, 0, 0.02), paintw, bevel=0.0)
        for k in range(6): box((0.36, 0.045, 0.006), (-1.15, -0.32 + 0.128 * k, 0.02), paintw, bevel=0.0)
        for k in range(13):
            for s in (-1, 1): lathe([(0, 0), (0.030, 0), (0.026, 0.035), (0, 0.045)], glow("edge", (1.0, 0.75, 0.30), 2.0), T(-1.35 + 0.5 * k, 0.52 * s, 0.01), seg=16, smooth=180)
        for k in range(6): lathe([(0, 0), (0.028, 0), (0.024, 0.03), (0, 0.04)], glow("thr", (0.05, 1.0, 0.3), 2.0), T(-1.45, -0.42 + 0.168 * k, 0.01), seg=16, smooth=180)
    with at(T(-0.35, 0, 0.46), R(5, "Y"), Matrix.Scale(0.60, 4)): jet()
    def over():
        for k in range(3): plate([(-0.13, 0.05), (0, -0.05), (0.13, 0.05), (0.13, -0.02), (0, -0.12), (-0.13, -0.02)], 0.02, cyan, T(0.16, 0.02 - 0.15 * k, 0) @ Matrix.Scale(1 - 0.16 * k, 4), bevel=0.004)
    return dict(az=180 - 14, el=19, dist=6.4, aim=(0.0, 0.05, -0.04), fit=1.06, over=over)

def collar(shut=None, z=0):
    """A docking port: ring, guide petals, hooks."""
    lathe([(0.60, -0.50), (0.94, -0.50), (0.98, -0.45), (0.98, -0.12), (0.90, -0.04), (0.90, 0.0), (0.66, 0.0), (0.64, -0.04), (0.60, -0.08)], ghost, bevel=0.012); bolts(24, 0.94, -0.085, 0.022); lathe([(0.985, -0.34), (0.99, -0.34), (0.99, -0.26), (0.985, -0.26)], yellow)
    lathe([(0.60, -0.50), (0.60, -0.08)], steel); lathe([(0.70, 0.0), (0.72, 0.018), (0.74, 0.0)], rubber); lathe([(0.82, 0.0), (0.84, 0.018), (0.86, 0.0)], rubber)
    for k in range(12): lathe([(0, 0), (0.03, 0), (0.03, 0.015), (0, 0.02)], glow("pl", (0.1, 0.65, 1.0), 1.6), T(0.78 * cos(2 * pi * k / 12), 0.78 * sin(2 * pi * k / 12), 0.0), seg=20)
    for k in range(3 if shut is None else 0):
        with at(R(120 * k + 90, "Z")): plate([(0.50, -0.20), (0.50, 0.20), (0.40, 0.12), (0.40, -0.12)], 0.04, steel, T(0.06, 0, 0.14) @ R(-62, "Y"), bevel=0.01); box((0.10, 0.34, 0.16), (0.60, 0, 0.06), steel, bevel=0.015)

def dock():
    with at(R(90, "Y")):
        with at(T(0, 0, -0.34)): collar()
        with at(T(0, 0, 0.62), R(180, "X")): collar()
    return dict(az=-64, el=12, dist=6.8, aim=(0.14, 0, 0), fit=1.30)

def portlocks():
    with at(R(90, "Y")):
        collar(True); lathe([(0, -0.30), (0.60, -0.30)], dark); lathe([(0.0, -0.28), (0.40, -0.28), (0.42, -0.24), (0.36, -0.22), (0, -0.22)], steel, bevel=0.01); box((0.10, 0.62, 0.05), (0, 0, -0.19), red, R(45, "Z"), bevel=0.015)
        for k in range(8):
            with at(R(45 * k, "Z")): box((0.44, 0.19, 0.10), (0.80, 0, 0.075), red, bevel=0.025); cyl((0.96, -0.13, 0.08), (0.96, 0.13, 0.08), 0.05, steel); box((0.12, 0.13, 0.16), (0.60, 0, 0.02), steel, bevel=0.015)
    return dict(az=28, el=12, dist=6.8, aim=(0, 0, 0), fit=1.10)

def reactor():
    """The power plant: a glowing core in its coils."""
    with at(R(0, "Z")):
        for z, s in ((-0.78, 1), (0.78, -1)): lathe([(0, 0), (0.80, 0), (0.80, 0.10 * s), (0.66, 0.18 * s), (0.42, 0.22 * s), (0, 0.22 * s)], ghost, T(0, 0, z), bevel=0.015); bolts(18, 0.74, z + (0.10 if s > 0 else -0.125), 0.028)
        core = glow("core", (0.10, 0.65, 1.0), 1.7); lathe([(0.24, -0.6), (0.30, -0.3), (0.33, 0), (0.30, 0.3), (0.24, 0.6)], core, smooth=180); lathe([(0.10, -0.6), (0.16, 0), (0.10, 0.6)], glow("heart", (0.75, 0.95, 1.0), 3.0), smooth=180); lathe([(0.38, -0.56), (0.45, 0), (0.38, 0.56)], glow("halo", (0.05, 0.45, 1.0), 0.7, edge=(0.05, 0.6)), smooth=180)
        for z in (-0.38, -0.13, 0.13, 0.38): lathe([(0.52, z - 0.055), (0.66, z - 0.055), (0.68, z), (0.66, z + 0.055), (0.52, z + 0.055), (0.52, z - 0.055)], mat("copper", (0.78, 0.33, 0.14), 1.0, 0.28), bevel=0.01)
        for k in range(6):
            a = 2 * pi * k / 6 + 0.3; cyl((0.72 * cos(a), 0.72 * sin(a), -0.68), (0.72 * cos(a), 0.72 * sin(a), 0.68), 0.045, dark); [cyl((0.72 * cos(a), 0.72 * sin(a), z - 0.07), (0.72 * cos(a), 0.72 * sin(a), z + 0.07), 0.068, steel) for z in (-0.38, 0.38)]
        bulb((0.5, -0.5, 0), (0.2, 0.6, 1), 14, 0.2); bulb((-0.5, -0.5, 0), (0.2, 0.6, 1), 14, 0.2); tube([(0.5, -0.5, 0.9), (0.9, -0.4, 0.8), (1.0, -0.2, 0.2), (0.85, 0, -0.5)], 0.035, orange_hose)
    return dict(az=-74, el=16, dist=6.6, aim=(0.02, 0, 0), fit=1.10)

def cannon():
    """An energy cannon, charged."""
    with at(R(-10, "Y")):
        box((0.80, 0.50, 0.46), (-0.62, 0, 0), ghost, bevel=0.05); box((0.50, 0.30, 0.10), (-0.60, 0, 0.26), dark, bevel=0.02); box((0.60, 0.52, 0.10), (-0.60, 0, 0.0), dark, bevel=0.01); box((0.40, 0.535, 0.03), (-0.60, 0, 0.0), glow("slit", (1.0, 0.34, 0.03), 1.5), bevel=0.0)
        for k in range(5): box((0.03, 0.30, 0.10), (-0.98 + 0.0, 0, -0.1 + 0.05 * k), steel, bevel=0.004)
        with at(T(-0.22, 0, 0), R(90, "Y")):
            lathe([(0, 0), (0.22, 0), (0.22, 0.10), (0.17, 0.14), (0, 0.14)], dark, bevel=0.01); lathe([(0.10, 0.1), (0.10, 1.15)], glow("charge", (1.0, 0.36, 0.04), 1.5))
            for k in range(6): lathe([(0.11, 0.18 + 0.155 * k), (0.185, 0.18 + 0.155 * k), (0.185, 0.265 + 0.155 * k), (0.11, 0.265 + 0.155 * k)], mat("barrel", (0.66, 0.67, 0.70), 1.0, 0.27, grime=0.3), bevel=0.01)
            for a in (0, 120, 240):
                with at(R(a + 90, "Z")): box((0.045, 0.07, 1.0), (0.195, 0, 0.62), dark, bevel=0.012)
            lathe([(0.11, 1.10), (0.20, 1.10), (0.22, 1.16), (0.22, 1.34), (0.17, 1.38), (0.115, 1.38), (0.10, 1.2)], dark, bevel=0.01); lathe([(0, 1.24), (0.112, 1.24)], glow("mz", (1.0, 0.55, 0.12), 2.4)); bulb((0, 0, 1.5), (1, 0.45, 0.1), 8)
        box((0.30, 0.20, 0.30), (-0.62, 0, -0.34), dark, bevel=0.03); box((0.60, 0.40, 0.08), (-0.62, 0, -0.52), steel, bevel=0.02)
        tube([(-0.98, 0.1, 0.1), (-1.15, 0.1, 0.0), (-1.05, 0.1, -0.3), (-0.75, 0.1, -0.45)], 0.04, orange_hose)
    return dict(az=-58, el=15, dist=6.6, aim=(0.06, 0, 0.0), fit=1.06)

def power_reset():
    """Weapons, engines and shields back to even."""
    with at(R(90, "Z"), R(90, "X")):
        box((1.70, 1.60, 0.14), (0, 0, -0.08), mat("panel", (0.06, 0.065, 0.07), 0, 0.55, wear=0.5), bevel=0.04)
        for k, t in enumerate("WES"):
            x = -0.50 + 0.50 * k; box((0.36, 1.06, 0.03), (x, 0.12, 0.0), mat("slot", (0.003, 0.003, 0.003), 0, 1), bevel=0.01); letters(t, (x, -0.60, 0.0), 0.28, paintw)
            for j in range(6): box((0.29, 0.125, 0.05), (x, -0.30 + 0.168 * j, 0.02), mat("segon", (0.02, 0.75, 1.0), 0, 0.35, emit=1.3) if j < 3 else mat("segoff", (0.02, 0.05, 0.07), 0, 0.4), bevel=0.014)
        for x in (-0.77, 0.77):
            for y in (-0.72, 0.72): lathe([(0, 0), (0.05, 0), (0.05, 0.02), (0, 0.03)], steel, T(x, y, 0), seg=32, bevel=0.006)
    return dict(az=12, el=8, dist=6.8, aim=(0, 0, 0), fit=1.72, over=lambda: turn_back(0, 0.03, 0.70))

def proximity():
    """Sensing the ground or a wall close by."""
    with at(T(-0.42, 0, 0.06), Matrix.Scale(0.66, 4)): jet()
    with at(T(1.02, 0, -0.04)):
        box((0.12, 1.80, 1.30), (0.06, 0, 0), dark, bevel=0.02)
        for k in range(-5, 6): plate([(0.17 * k - 0.05, -0.62), (0.17 * k + 0.035, -0.62), (0.17 * k + 0.135, -0.44), (0.17 * k + 0.05, -0.44)], 0.012, yellow, T(-0.005, 0, 0) @ R(90, "Z") @ R(90, "X"), bevel=0.0)
        for y in (-0.6, 0, 0.6): box((0.03, 0.50, 0.70), (0.0, y, 0.10), ghost, bevel=0.015)
    for k, r in enumerate((0.26, 0.42, 0.58)):
        with at(T(0.30, 0, 0.30)): plate([(r * cos(rad(a)), r * sin(rad(a)) * 1.15) for a in range(-48, 49, 4)] + [((r - 0.045) * cos(rad(a)), (r - 0.045) * sin(rad(a)) * 1.15) for a in range(48, -49, -4)], 0.02, mat("warn%d" % k, ((0.02, 0.55, 1.0), (1.0, 0.55, 0.03), (1.0, 0.06, 0.03))[k], 0, 0.4, emit=1.5), bevel=0.0)
    return dict(az=-104, el=46, dist=6.6, aim=(0.08, 0, 0.04), fit=1.26)

# ---------------------------------------------------------------- targeting, weapons, countermeasures
lit = lambda n, c, e=1.5: (lambda: mat(n, c, 0, 0.4, emit=e))
foe, friend, amber, hudg, violet = lit("foe", (1.0, 0.012, 0.010), 0.95), lit("friend", (0.03, 0.95, 0.25)), lit("amberm", (1.0, 0.50, 0.03)), lit("hudg", (0.04, 1.0, 0.22), 1.3), lit("violet", (0.50, 0.10, 1.0), 1.8)

def line2(a, b, w, m):
    a, b = V((*a, 0)), V((*b, 0)); n = (b - a).normalized().cross(V((0, 0, 1))) * w / 2
    plate([tuple(p[:2]) for p in (a - n, a + n, b + n, b - n)], 0.02, m, bevel=0.0)

def arc2(x, y, r, a0, a1, w, m):
    k = max(6, int(abs(a1 - a0) / 5)); p = lambda q, t: (x + q * cos(rad(a0 + (a1 - a0) * t / k)), y + q * sin(rad(a0 + (a1 - a0) * t / k)))
    if abs(a1 - a0) >= 360:
        for h in (0, 180): arc2(x, y, r, a0 + h, a0 + h + 181, w, m)
    else: plate([p(r + w / 2, t) for t in range(k + 1)] + [p(r - w / 2, k - t) for t in range(k + 1)], 0.02, m, bevel=0.0)

def bracket(x, y, w, h, m, t=0.045, part=0.32, out=0.0):
    """Targeting corners."""
    for sx in (-1, 1):
        for sy in (-1, 1):
            cx, cy = x + sx * (w / 2 + out), y + sy * (h / 2 + out); L = min(w, h) * part
            line2((cx + sx * t / 2, cy), (cx - sx * L, cy), t, m); line2((cx, cy + sy * t / 2), (cx, cy - sy * L), t, m)

def chevrons(x, y, m=cyan, s=0.20):
    for k in range(2): plate([(x + k * s * 0.8, y + s), (x + s * 0.75 + k * s * 0.8, y), (x + k * s * 0.8, y - s), (x - s * 0.42 + k * s * 0.8, y - s), (x + s * 0.33 + k * s * 0.8, y), (x - s * 0.42 + k * s * 0.8, y + s)], 0.03, m, bevel=0.006)

def chevrons_left(x, y):
    with at(T(x, y, 0), R(180, "Z")): chevrons(0, 0)

def tile(x, y, n, size=0.46, m=cyan):
    """A lit number plate."""
    box((size, size * 1.15, 0.06), (x, y, -0.02), dark, bevel=0.03); letters(str(n), (x, y, 0.02), size * 1.12, m, depth=0.008)

def flying(yaw=0, roll=0, pitch=0, scale=0.8, loc=(0, 0, 0)):
    with at(T(*loc), R(yaw, "Z"), R(-pitch, "Y"), R(roll, "X"), Matrix.Scale(scale, 4)): jet()

def hostiles(colour=None, mark="box"):
    def build():
        col = colour or foe
        flying(150, 22, 6, 0.74, (0.02, 0, -0.16)); flying(150, 22, 6, 0.30, (-0.56, -0.16, 0.66))
        def over():
            if mark == "box": bracket(0.0, -0.17, 1.44, 0.82, col, 0.055); bracket(-0.48, 0.51, 0.62, 0.38, col, 0.04)
            else:
                [line2(a, b, 0.055, col) for a, b in (((-0.80, -0.17), (0, 0.27)), ((0, 0.27), (0.80, -0.17)), ((0.80, -0.17), (0, -0.61)), ((0, -0.61), (-0.80, -0.17)))]; [line2(a, b, 0.04, col) for a, b in (((-0.82, 0.53), (-0.48, 0.74)), ((-0.48, 0.74), (-0.14, 0.53)), ((-0.14, 0.53), (-0.48, 0.32)), ((-0.48, 0.32), (-0.82, 0.53)))]
            chevrons(0.50, 0.53)
        return dict(az=-74, el=14, dist=6.8, aim=(0, 0, 0.04), fit=1.10, over=over)
    return build

def nearest():
    """The closest hostile, the others further off."""
    flying(205, -16, -4, 0.82, (0.0, 0, -0.14)); flying(150, 22, 6, 0.20, (-0.62, -0.18, 0.72)); flying(150, 22, 6, 0.17, (0.58, 0.17, 0.74))
    def over():
        bracket(0.0, -0.13, 1.62, 0.98, foe, 0.07)
        for a in (0, 90, 180, 270): line2((0.10 * cos(rad(a)), -0.13 + 0.10 * sin(rad(a))), (0.24 * cos(rad(a)), -0.13 + 0.24 * sin(rad(a))), 0.035, foe)
    return dict(az=-70, el=24, dist=6.8, aim=(0.0, 0, 0.0), fit=1.14, over=over)

def attackers():
    """One coming at you, firing."""
    flying(0, 14, 4, 0.92, (0, 0, 0.12))
    fl = glow("flash", (1.0, 0.62, 0.14), 2.2)
    for y in (-0.52, 0.52):
        with at(T(0.05, y, 0.12 + y * 0.24)):
            for k in range(4): box((0.10, 0.30 - 0.05 * (k % 2), 0.045), (0.12, 0, 0), fl, R(45 * k, "X"), bevel=0.0)
            for k in range(3): cyl((0.5 + 0.75 * k, y * 0.16 * (k + 1), -0.10 * (k + 1)), (0.95 + 0.75 * k, y * 0.22 * (k + 1), -0.15 * (k + 1)), 0.022, glow("tracer", (1.0, 0.50, 0.08), 2.0), bevel=0)
    def over(): bracket(0.0, 0.20, 1.70, 0.86, foe, 0.06); chevrons(0.56, -0.52)
    return dict(az=8, el=6, dist=6.8, aim=(0, 0, 0.02), fit=1.08, over=over)

def subtarget():
    """One part of the target picked out."""
    with at(R(150, "Z"), R(-4, "Y"), R(20, "X"), Matrix.Scale(0.96, 4)):
        base = G[-1]; first = len(bpy.data.objects); jet()
        ghostly = glow("xray", (0.04, 0.42, 1.0), 0.95, edge=(0.06, 0.85))
        for o in list(bpy.data.objects)[:]:
            if o.type == "MESH": o.data.materials.clear(); o.data.materials.append(ghostly)
        for y in (-0.125, 0.125): lathe([(0, -0.30), (0.085, -0.30), (0.10, -0.12), (0.10, 0.14), (0.075, 0.28), (0, 0.28)], lit("hotpart", (1.0, 0.10, 0.03), 1.5), T(-0.78, y, 0.01) @ R(90, "Y"), smooth=60)
    def over(): bracket(0.46, -0.14, 0.62, 0.46, foe, 0.05); chevrons(-0.72, -0.52)
    return dict(az=-74, el=26, dist=6.8, aim=(0.0, 0, 0), fit=1.10, over=over)

def main_target():
    flying(150, 20, 4, 0.78)
    def over(): turn_back(0, 0.03, 0.70); bracket(0, 0.03, 0.98, 0.62, foe, 0.045)
    return dict(az=-74, el=22, dist=6.8, aim=(0, 0, 0), fit=1.34, over=over)

def let_go():
    """The lock coming off."""
    flying(150, 20, 4, 0.86)
    def over():
        for sx, sy, a in ((-1, 1, 24), (1, 1, -38), (1, -1, 28), (-1, -1, -20)):   # the corners knocked loose
            with at(T(sx * 0.70, 0.03 + sy * 0.47, 0), R(a, "Z")): line2((sx * 0.03, 0), (-sx * 0.30, 0), 0.06, amber); line2((0, sy * 0.03), (0, -sy * 0.30), 0.06, amber)
    return dict(az=-74, el=22, dist=6.8, aim=(0, 0, 0), fit=1.24, over=over)

def pinned(n):
    def build():
        flying(150, 20, 4, 0.90)
        def over(): bracket(0.0, -0.22, 1.40, 0.76, foe, 0.06); tile(-0.56, 0.50, n, 0.48)
        return dict(az=-74, el=22, dist=6.8, aim=(0.02, 0, 0.24), fit=1.24, over=over)
    return build

def unpin():
    flying(150, 20, 4, 0.80)
    def over():
        for k in range(3): tile(-0.56 + 0.56 * k, 0.48, k + 1, 0.42)
        for a in (28, -28): line2((-0.84 * cos(rad(a)), 0.48 - 0.60 * sin(rad(a))), (0.84 * cos(rad(a)), 0.48 + 0.60 * sin(rad(a))), 0.075, foe)
    return dict(az=-74, el=22, dist=6.8, aim=(0.0, 0, 0.30), fit=1.26, over=over)

def hud(symbols):
    """The head-up display: projector and combiner glass, with its symbols."""
    def build():
        with at(R(90, "Z"), R(90, "X")):
            with at(T(0, 0.10, 0), R(-10, "X")):
                w, h, c = 0.92, 0.74, 0.20
                out = lambda g: [(-w - g, -h - g), (w + g, -h - g), (w + g, h - c), (w - c, h + g), (-w + c, h + g), (-w - g, h - c)]
                o = plate(out(0.0), 0.03, glow("combiner", (0.10, 0.42, 0.50), 0.5, edge=(0.16, 0.6)), bevel=0.0)
                pts = out(0.02)
                for a, b in zip(pts, pts[1:] + pts[:1]): cyl((*a, 0), (*b, 0), 0.030, steel)
                with at(T(0, 0.02, 0.05)): symbols()
            box((1.70, 0.26, 0.60), (0, -0.82, -0.05), dark, bevel=0.05); lathe([(0, 0), (0.22, 0), (0.22, 0.03), (0, 0.05)], glass("proj", (0.02, 0.20, 0.08), film=(0.1, 0.8, 0.4), lit=0.4), T(0, -0.68, 0) @ R(-90, "X")); [box((0.09, 0.40, 0.14), (0.93 * x, -0.62, 0), dark, bevel=0.02) for x in (-1, 1)]
            for x in (-0.6, -0.3, 0.3, 0.6): lathe([(0, 0), (0.05, 0), (0.05, 0.03), (0, 0.035)], steel, T(x, -0.84, 0.25), seg=24, bevel=0.005)
        return dict(az=8, el=5, dist=6.8, aim=(0, 0, -0.02), fit=1.02)
    return build

def bandit(x, y, s, m=None):
    """A fighter head-on, as the HUD sees it."""
    q = [(0, .16), (.07, .10), (.10, .02), (.62, -.04), (.62, -.08), (.12, -.10), (.05, -.16)]; pts = q + [(-a, b) for a, b in reversed(q) if a]
    plate([(x + a * s, y + b * s) for a, b in pts], 0.02, m or hudg, bevel=0.0)
    for k in (-1, 1): plate([(x + s * a * k, y + s * b) for a, b in ((.10, .02), (.24, .26), (.28, .26), (.17, .01))], 0.02, m or hudg, bevel=0.0)

pip = lambda x, y, r=0.11, m=None: (arc2(x, y, r, 0, 360, 0.04, m or hudg), arc2(x, y, 0.018, 0, 360, 0.036, m or hudg))

def sym_reticle():
    bandit(0, 0, 0.55); arc2(0, 0, 0.50, 0, 360, 0.05, hudg)
    for a in (0, 90, 180, 270): line2((0.40 * cos(rad(a)), 0.40 * sin(rad(a))), (0.64 * cos(rad(a)), 0.64 * sin(rad(a))), 0.05, hudg)
def sym_lag():
    bandit(0.0, 0.18, 0.62); pip(0.56, 0.38, 0.15, amber); pip(-0.52, -0.30, 0.15); line2((-0.40, -0.21), (-0.12, 0.04), 0.03, hudg); line2((0.16, 0.22), (0.42, 0.33), 0.03, amber)
def sym_single():
    bandit(0, 0.36, 0.50)
    for x in (-0.52, 0.0, 0.52): pip(x, -0.28, 0.17)
def sym_lines():
    bandit(0, 0.26, 0.55); pip(0, 0.26, 0.16, amber)
    for x in (-0.78, -0.40, 0.40, 0.78): line2((x, -0.62), (x * 0.20, 0.14), 0.035, hudg)
def sym_fade():
    for k, e in enumerate((1.0, 0.30, 0.10, 0.035)): m = lit("fade%d" % k, (0.04 * e, e, 0.22 * e), 1.3); x = -0.60 + 0.40 * k; arc2(x, 0.0, 0.16, 0, 360, 0.05, m); arc2(x, 0.0, 0.02, 0, 360, 0.04, m)
    line2((-0.70, -0.40), (0.50, -0.40), 0.03, hudg); plate([(0.50, -0.31), (0.68, -0.40), (0.50, -0.49)], 0.02, hudg, bevel=0.0)

def magnify():
    """A lens over the gunsight."""
    with at(R(90, "Z"), R(90, "X")):
        with at(T(-0.12, 0.16, 0)):
            lathe([(0.62, -0.08), (0.74, -0.08), (0.76, -0.04), (0.76, 0.06), (0.74, 0.10), (0.62, 0.10), (0.62, -0.08)], steel, bevel=0.012); lathe([(0.765, -0.03), (0.775, -0.03), (0.775, 0.03), (0.765, 0.03)], dark)
            lathe([(0, 0.06), (0.40, 0.04), (0.62, -0.02)], glow("lensg", (0.06, 0.30, 0.42), 0.5, edge=(0.22, 0.7)), smooth=180)
            with at(T(0, 0, 0.09)):
                bandit(0, 0, 0.72); arc2(0, 0, 0.44, 15, 75, 0.05, hudg); arc2(0, 0, 0.44, 105, 165, 0.05, hudg); arc2(0, 0, 0.44, 195, 255, 0.05, hudg); arc2(0, 0, 0.44, 285, 345, 0.05, hudg)
            with at(R(-45, "Z"), R(90, "Y")): lathe([(0.07, 0.74), (0.07, 0.90), (0.11, 0.94), (0.12, 1.45), (0.10, 1.52), (0, 1.52)], dark, bevel=0.012); lathe([(0.075, 0.76), (0.09, 0.78), (0.09, 0.86), (0.075, 0.88)], brass)
    return dict(az=14, el=8, dist=6.8, aim=(0, 0, 0.02), fit=1.04)

def converge(far):
    """Both guns meeting at one point, nearer or further out."""
    def build():
        x = 1.30 if far else 0.55
        with at(T(-0.95, 0, 0), Matrix.Scale(0.62, 4)): jet()
        beam = glow("beam", (1.0, 0.42, 0.05), 1.6)
        for y in (-0.40, 0.40): cyl((-0.85, y, 0.02), (x, 0, 0.02), 0.020, beam, bevel=0); cyl((x, 0, 0.02), (x + 0.45, -y * 0.45 / (x + 0.85), 0.02), 0.010, glow("beam2", (1.0, 0.42, 0.05), 0.5), bevel=0)
        with at(T(x, 0, 0.04)): lathe([(0, -0.07), (0.07, 0), (0, 0.07)], glow("meet", (1.0, 0.80, 0.35), 2.6), smooth=180); arc2(0, 0, 0.17, 0, 360, 0.035, amber)
        return dict(az=180, el=66, dist=6.8, aim=(0.10, 0, 0), fit=1.36, shift=0.16, over=lambda: arrow(0.70, 0.10, 1 if far else -1, 0.66))
    return build

def stagger():
    """Two guns firing in turn."""
    b = lambda: mat("barrel", (0.66, 0.67, 0.70), 1.0, 0.27, grime=0.3)
    for k, y in enumerate((0.34, -0.34)):
        with at(T(-0.55, y, 0.0)):
            box((0.62, 0.36, 0.36), (-0.36, 0, 0), ghost, bevel=0.045); box((0.40, 0.20, 0.06), (-0.36, 0, 0.20), dark, bevel=0.015)
            with at(R(90, "Y")): lathe([(0, -0.06), (0.14, -0.06), (0.14, 0.30), (0.11, 0.34), (0.075, 0.34), (0.068, 0.78), (0.095, 0.80), (0.095, 0.98), (0.05, 0.98), (0.05, 0.8)], b, bevel=0.006)
            for j in range(3): box((0.05, 0.30, 0.03), (0.02 + 0.09 * j, 0, 0.0), dark, bevel=0.008)
            t = glow("shell", (1.0, 0.45, 0.06), 2.0)
            for j in range(2):
                x = 1.16 + 0.62 * j + (0.0 if k else 0.31)
                if x < 2.1: cyl((x, 0, 0), (x + 0.24, 0, 0), 0.040, t, r2=0.018, bevel=0)
            if k:
                for j in range(4): box((0.14, 0.34 - 0.10 * (j % 2), 0.05), (1.05, 0, 0), glow("flash", (1.0, 0.62, 0.14), 2.0), R(45 * j, "X"), bevel=0)
                bulb((1.2, 0, 0.1), (1, 0.5, 0.15), 10)
    return dict(az=-52, el=26, dist=6.8, aim=(0.06, 0, 0), fit=1.30)

def group(n):
    def build():
        v = cannon(); v["fit"] *= 1.16; v["aim"] = (0.06, 0, 0.16); v["over"] = lambda: tile(-0.56, 0.48, n, 0.54); return v
    return build

def one_missile():
    with at(R(47, "Y"), R(20, "Z")): missile_body()
    return dict(az=-72, el=12, dist=6.5, aim=(-0.02, 0, 0.0), fit=1.20)

def next_missile():
    """The rack: the next one slid out and marked."""
    with at(T(-0.02, 0, 0.0), R(90, "Y"), R(0, "Z")):
        for k, y in enumerate((0.62, 0.0, -0.62)):
            with at(T(0, y, 0.46 if k == 2 else -0.16), Matrix.Scale(0.84, 4)):
                missile_body()
                if k == 2: [lathe([(0.125, z), (0.175, z), (0.175, z + 0.06), (0.125, z + 0.06)], cyan) for z in (0.62, 0.12, -0.42)]
            box((0.07, 0.10, 1.3), (0.16, y, -0.25), dark, bevel=0.015)
        for z in (-0.65, 0.20): box((0.09, 1.60, 0.16), (0.24, 0, z), dark, bevel=0.02)
    def over(): chevrons(0.56, 0.56, cyan, 0.18)
    return dict(az=-50, el=34, dist=6.8, aim=(0.06, 0, 0), fit=1.26, over=over)

def missile_reset():
    v = one_missile(); v["fit"] = 1.72; v["over"] = lambda: turn_back(0, 0.03, 0.70); return v

def bomb_body():
    ol = lambda: mat("olive", (0.14, 0.17, 0.08), 0, 0.42, wear=0.5)
    lathe([(0, 1.0), (0.035, 0.99), (0.05, 0.92), (0.12, 0.78), (0.20, 0.52), (0.235, 0.20), (0.235, -0.10), (0.19, -0.46), (0.12, -0.72), (0.10, -1.0), (0, -1.0)], ol, smooth=60)
    for z, r in ((0.56, 0.193), (0.64, 0.170)): lathe([(r, z), (r + 0.006, z), (r - 0.004, z + 0.045), (r - 0.010, z + 0.045)], yellow)
    lathe([(0, 1.06), (0.03, 1.05), (0.05, 0.99), (0.05, 0.90)], steel)
    for k in range(4):
        with at(R(45 + 90 * k, "Z"), R(90, "X")): plate([(0.10, -0.50), (0.10, -1.0), (0.36, -1.06), (0.36, -0.82)], 0.022, ol, bevel=0.006)
    for z in (0.12, -0.14): box((0.05, 0.10, 0.05), (0.245, 0, z), steel, bevel=0.015)

def impact():
    """Where the bomb will land."""
    with at(T(0.10, 0.0, 0.46), R(160, "Y"), Matrix.Scale(0.62, 4)): bomb_body()
    with at(T(-0.12, 0, -0.62)):
        lathe([(0, -0.03), (1.15, -0.03), (1.15, 0.0), (0, 0.0)], mat("ground", (0.10, 0.085, 0.065), 0, 0.85, bump=0.5), bevel=0.01)
        with at(T(0, 0, 0.02)):
            for r, m in ((0.78, foe), (0.44, foe)): arc2(0, 0, r, 0, 360, 0.055, m)
            for a in (0, 90, 180, 270): line2((0.12 * cos(rad(a)), 0.12 * sin(rad(a))), (0.98 * cos(rad(a)), 0.98 * sin(rad(a))), 0.045, foe)
        for k in range(4): box((0.025, 0.025, 0.075), (0.02 + 0.015 * k, 0, 0.10 + 0.13 * k), amber, bevel=0)
    return dict(az=-72, el=24, dist=6.8, aim=(-0.02, 0, -0.02), fit=1.16)

def bomb_range(way):
    def build():
        with at(T(0, 0, 0.14), R(142, "Y"), Matrix.Scale(0.86, 4)): bomb_body()
        v = dict(az=-72, el=10, dist=6.8, aim=(0, 0, 0.06), fit=1.20)
        if way: v["shift"] = 0.22; v["over"] = lambda: (arrow(0.66, 0.16, way, 0.62), [line2((0.42 + 0.0, -0.50 + 0.0), (0.90, -0.50), 0.035, cyan), [line2((0.42 + 0.12 * k, -0.50), (0.42 + 0.12 * k, -0.40 if k % 2 else -0.34), 0.03, cyan) for k in range(5)]])
        else: v["fit"] = 1.62; v["over"] = lambda: turn_back(0, 0.03, 0.70)
        return v
    return build

def bolt(a, b, r, m, seed):
    rnd = random.Random(seed); a, b = V(a), V(b); n = 8; L = (b - a).length; pts = [a + (b - a) * k / n + (V([rnd.uniform(-1, 1) for _ in range(3)]) * L * 0.07 if 0 < k < n else V()) for k in range(n + 1)]
    for p, q in zip(pts, pts[1:]): cyl(p, q, r, m, bevel=0, seg=8)
    return pts

def emp():
    """The pulse generator going off."""
    el = glow("elec", (0.35, 0.72, 1.0), 2.4); el2 = glow("elec2", (0.12, 0.45, 1.0), 1.6)
    lathe([(0, -0.80), (0.46, -0.80), (0.46, -0.70), (0.34, -0.62), (0.24, -0.60), (0.24, 0.30), (0, 0.30)], dark, bevel=0.012); bolts(12, 0.40, -0.70, 0.025)
    for k in range(11): lathe([(0.24, -0.54 + 0.072 * k), (0.31, -0.54 + 0.072 * k), (0.325, -0.515 + 0.072 * k), (0.31, -0.49 + 0.072 * k), (0.24, -0.49 + 0.072 * k)], mat("copper", (0.78, 0.33, 0.14), 1.0, 0.28), bevel=0.006)
    lathe([(0.20, 0.30), (0.40, 0.33), (0.52, 0.43), (0.52, 0.51), (0.40, 0.61), (0.20, 0.64), (0, 0.64)], chrome, smooth=180); lathe([(0, 0.64), (0.10, 0.64), (0.07, 0.72), (0, 0.74)], el)
    for k in range(9):
        a = 2 * pi * k / 9 + 0.2; p = bolt((0.50 * cos(a), 0.50 * sin(a), 0.47), (1.10 * cos(a), 1.10 * sin(a), 0.47 + 0.55 * sin(k * 2.1)), 0.016, el, k)
        bolt(p[4], p[4] + V((0.30 * cos(a + 0.8), 0.30 * sin(a + 0.8), 0.22 * cos(k))), 0.009, el2, k + 50)
    lathe([(0.98, 0.45), (1.02, 0.47), (0.98, 0.49), (0.94, 0.47), (0.98, 0.45)], glow("pulse", (0.10, 0.50, 1.0), 1.3)); bulb((0, -0.9, 0.5), (0.3, 0.65, 1), 24); bulb((0, 0, 0.95), (0.3, 0.65, 1), 12)
    return dict(az=-70, el=20, dist=6.8, aim=(0, 0, 0.06), fit=1.16)

def jammer():
    """Quantum jammer: the emitter and its field."""
    with at(R(0, "Z")):
        for z, s in ((-0.62, 1), (0.62, -1)): lathe([(0, 0), (0.50, 0), (0.50, 0.12 * s), (0.36, 0.24 * s), (0, 0.24 * s)], ghost, T(0, 0, z), seg=8, smooth=20, bevel=0.015)
        for k in range(8): a = 2 * pi * (k + 0.5) / 8; cyl((0.40 * cos(a), 0.40 * sin(a), -0.44), (0.40 * cos(a), 0.40 * sin(a), 0.44), 0.030, steel)
        lathe([(0, -0.36), (0.16, -0.24), (0.22, 0), (0.16, 0.24), (0, 0.36)], glow("qcore", (0.62, 0.20, 1.0), 2.2), smooth=180); bulb((0.5, -0.6, 0), (0.6, 0.2, 1), 20, 0.2); bulb((-0.6, -0.5, 0), (0.6, 0.2, 1), 14, 0.2)
        for k, (r, e) in enumerate(((0.66, 1.9), (0.86, 1.3), (1.06, 0.8))): lathe([(r, -0.022), (r + 0.022, 0), (r, 0.022), (r - 0.022, 0), (r, -0.022)], glow("wave%d" % k, (0.50, 0.12, 1.0), e), smooth=180)
    return dict(az=-70, el=24, dist=6.8, aim=(0, 0, 0), fit=1.14)

def snare():
    """A ship caught in the snare's rings."""
    flying(-35, 0, 10, 0.70)
    for k, a in enumerate((0, 60, 120)): lathe([(0.93, -0.028), (0.958, 0), (0.93, 0.028), (0.902, 0), (0.93, -0.028)], glow("ring%d" % k, (0.52, 0.12, 1.0), 1.9), R(a, "Z") @ R(72, "X"), smooth=180)
    lathe([(0.93, -0.028), (0.958, 0), (0.93, 0.028), (0.902, 0), (0.93, -0.028)], glow("ringh", (0.75, 0.35, 1.0), 2.0), smooth=180)
    bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=0.92); add(bm, glow("qs", (0.35, 0.08, 1.0), 1.0, edge=(0.02, 0.6)), smooth=180)
    return dict(az=-60, el=24, dist=6.8, aim=(0, 0, -0.02), fit=1.18)

def chaff():
    """A chaff cartridge bursting: a cloud of foil."""
    with at(T(-0.50, 0, -0.60), R(34, "Y")):
        lathe([(0, -0.42), (0.20, -0.42), (0.20, 0.36), (0.17, 0.40), (0.15, 0.36), (0.15, 0.1), (0, 0.1)], mat("case", (0.62, 0.64, 0.66), 0.9, 0.3, grime=0.3), bevel=0.01); lathe([(0.203, -0.10), (0.206, -0.10), (0.206, 0.0), (0.203, 0.0)], lit("blueband", (0.04, 0.25, 0.9), 0.2)); lathe([(0.19, -0.42), (0.225, -0.42), (0.225, -0.36), (0.19, -0.36)], brass)
    rnd = random.Random(5); foil = lambda: mat("foil", (0.90, 0.92, 0.95), 1.0, 0.12, grime=0.0); bright = glow("glint", (0.80, 0.92, 1.0), 1.1)
    for k in range(260):
        t = rnd.random() ** 0.7; c = V((-0.22, 0, -0.22)) + V((0.75, 0, 0.78)) * t * 1.25; spread = 0.10 + 0.55 * t; p = c + V([rnd.gauss(0, 1) for _ in range(3)]) * spread * 0.55
        box((0.012, 0.030, 0.13), p, bright if k % 5 == 0 else foil, R(rnd.uniform(0, 360), "Z") @ R(rnd.uniform(0, 180), "X"), bevel=0)
    return dict(az=-84, el=10, dist=6.8, aim=(0.02, 0, 0.06), fit=1.12)

def salvo():
    """Everything out at once."""
    with at(T(0.10, 0, 0.30), Matrix.Scale(0.62, 4)): jet()
    for k in range(6):
        for s in (-1, 1):
            t = (k + 1) / 6; a = V((-0.25, 0.10 * s, 0.22)); b = V((-0.55 - 0.16 * k, s * (0.22 + 0.95 * sin(t * 1.9)), 0.25 - 0.95 * t ** 1.25)); r = 0.075 - 0.004 * k; h = (b - a).length * 0.55
            with at(along(b, a)): lathe([(0, -r * 1.1), (r * 0.7, -r * 0.8), (r, 0), (r * 0.7, h * 0.2), (r * 0.35, h * 0.55), (0, h)], glow("trail%d" % k, (1.0, 0.20, 0.01), 1.4, fade=(-r, h)), smooth=180); lathe([(0, -r * 0.8), (r * 0.6, 0), (0, h * 0.3)], glow("fcore", (1.0, 0.74, 0.25), 1.3), smooth=180)
    bulb((-0.9, 0, -0.1), (1, 0.45, 0.1), 40, 0.3)
    return dict(az=176, el=24, dist=6.8, aim=(-0.2, 0, -0.02), fit=1.12)

def headset():
    """Aviation headset with its boom microphone."""
    gr = lambda: mat("cup", (0.10, 0.12, 0.10), 0, 0.45, wear=0.4)
    with at(T(0, 0, -0.18)):
        for s in (-1, 1):
            with at(T(0, 0.62 * s, 0), R(-90 * s, "X")): 
                with at(Matrix.Diagonal((0.82, 1.08, 1, 1))): lathe([(0.20, -0.22), (0.34, -0.22), (0.38, -0.14), (0.34, -0.06)], rubber, smooth=60); lathe([(0.34, -0.06), (0.36, -0.04), (0.36, 0.10), (0.28, 0.19), (0, 0.21)], gr, bevel=0.012); lathe([(0.0, 0.212), (0.17, 0.205), (0.17, 0.19)], steel); lathe([(0.365, 0.0), (0.372, 0.0), (0.372, 0.03), (0.365, 0.03)], brass)
            cyl((0, 0.80 * s, 0.10), (0, 0.72 * s, 0.62), 0.030, steel)
        for x, r, m in ((0.0, 0.065, dark),): tube([(x, 0.74 * cos(rad(a)), 0.42 + 0.66 * sin(rad(a))) for a in range(8, 173, 12)], r, m)
        tube([(0.0, -0.80, -0.10), (0.30, -0.86, -0.30), (0.66, -0.62, -0.46), (0.82, -0.26, -0.50)], 0.026, steel)
        with at(T(0.84, -0.20, -0.50), R(90, "X")): lathe([(0, -0.13), (0.08, -0.11), (0.095, 0), (0.08, 0.11), (0, 0.13)], rubber, smooth=180)
    def over():
        for r in (0.22, 0.36): arc2(0.50, 0.30, r, -38, 62, 0.05, cyan)
    return dict(az=26, el=8, dist=6.8, aim=(0.1, -0.02, 0.10), fit=1.18, over=over)

def helmet():
    """Helmet with its sight: look where you want to see."""
    shell = lambda: mat("shell", (0.30, 0.33, 0.35), 0, 0.34, wear=0.2, coat=0.5)
    with at(T(-0.08, 0, 0.10), Matrix.Diagonal((1.0, 0.84, 0.96, 1))):
        bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=0.80); bmesh.ops.delete(bm, geom=[v for v in bm.verts if v.co.z < -0.52 or (v.co.x > 0.30 and v.co.z < 0.12)], context="VERTS"); o = add(bm, shell, smooth=180); m = o.modifiers.new("s", "SOLIDIFY"); m.thickness = 0.06; m.offset = -1
        bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=0.835); bmesh.ops.delete(bm, geom=[v for v in bm.verts if v.co.x < 0.10 or not -0.24 < v.co.z < 0.46 - 0.12 * (0.8 - v.co.x)], context="VERTS"); o = add(bm, glass("visor", (0.55, 0.20, 0.02), film=(0.10, 0.45, 0.35), lit=0.16), smooth=180); m = o.modifiers.new("s", "SOLIDIFY"); m.thickness = 0.03
        box((0.36, 0.30, 0.16), (0.50, 0, 0.66), dark, R(32, "Y"), bevel=0.05); box((0.60, 0.05, 0.03), (-0.05, 0, 0.815), dark, bevel=0.01)
        for s in (-1, 1): lathe([(0, 0), (0.16, 0), (0.14, 0.06), (0, 0.08)], dark, T(0.02, 0.79 * s, -0.04) @ R(-90 * s, "X"), bevel=0.01)
    with at(T(0.56, 0, -0.40), R(112, "Y")): lathe([(0.34, -0.16), (0.33, 0.02), (0.22, 0.20), (0.14, 0.24), (0, 0.25)], mat("mask", (0.05, 0.055, 0.06), 0, 0.55), bevel=0.01); lathe([(0.10, 0.24), (0.11, 0.30), (0, 0.31)], steel)
    for k in range(11): a = k / 10; lathe([(0.075, -0.03), (0.092, 0), (0.075, 0.03)], rubber, T(0.62 - 0.30 * a, -0.06 - 0.16 * a, -0.62 - 0.44 * a) @ R(30, "Y"))
    def over():
        for s in (-1, 1):
            with at(T(0.76 * s, 0.44, 0), R(-90 * s, "Z")): arrow(0, 0, 1, 0.34)
    return dict(az=-38, el=6, dist=6.8, aim=(0.04, 0, -0.04), fit=1.26, over=over)

# ---------------------------------------------------------------- mining, salvage, tractor, turret
MINE, SALV, TRAC = (1.0, 0.30, 0.02), (0.10, 1.0, 0.22), (0.06, 0.50, 1.0)

def rock(loc, r, hot=None, seed=1, cracks=0):
    """A lump of ore; `hot` = the direction the beam heats it from."""
    from mathutils import noise
    bm = bmesh.new(); bmesh.ops.create_icosphere(bm, subdivisions=5, radius=1.0)
    for v in bm.verts:
        n = v.co.normalized(); o = V((seed * 7.1, seed * 3.3, 0)); k = 1 + 0.34 * noise.noise(n * 1.4 + o) + 0.16 * noise.noise(n * 3.2 + o) + 0.05 * noise.noise(n * 9 + o); v.co = n * k * r
    add(bm, mat("rock", (0.17, 0.145, 0.125), 0, 0.85, grime=0.4, bump=0.9), T(*loc), smooth=40)
    rnd = random.Random(seed); from_ = V(loc)
    for k in range(7):   # crystals
        d = V([rnd.uniform(-1, 1) for _ in range(3)]).normalized(); p = from_ + d * r * 0.92
        lathe([(0.05 * r, 0), (0.07 * r, 0.16 * r), (0, 0.30 * r)], mat("crystal", (0.30, 0.10, 0.55), 0.1, 0.12, emit=0.25, coat=1.0), along(p, p + d), seg=6, smooth=10)
    if hot:
        d = V(hot).normalized(); p = from_ + d * r * 1.02
        with at(along(p, p + d)): lathe([(0, 0.10 * r), (0.20 * r, 0.07 * r), (0.34 * r, -0.10 * r)], glow("spot", (1.0, 0.55, 0.12), 2.2), smooth=180); lathe([(0.30 * r, -0.02 * r), (0.46 * r, -0.16 * r)], glow("spot2", (1.0, 0.18, 0.01), 1.2), smooth=180)
        bulb(p + d * 0.16, (1, 0.4, 0.08), 16)

def emitter(colour, on=True, name="em", fat=1.0):
    """A beam head pointing down -Z from the origin (its arm goes up)."""
    cyl((0, 0, 0.50), (0, 0, 1.2), 0.07, steel); lathe([(0, 0.62), (0.13, 0.62), (0.15, 0.58), (0.15, 0.48), (0, 0.48)], dark, bevel=0.01)
    lathe([(0, 0.50), (0.20, 0.50), (0.25, 0.42), (0.25, 0.14), (0.20, 0.08), (0.13, 0.06), (0.13, 0.02)], ghost, bevel=0.01); lathe([(0.252, 0.30), (0.258, 0.30), (0.258, 0.35), (0.252, 0.35)], yellow)
    for k in range(4):
        with at(R(90 * k + 45, "Z")): plate([(0.19, 0.34), (0.29, 0.28), (0.27, 0.0), (0.17, -0.16), (0.14, -0.14), (0.20, 0.06)], 0.06, dark, R(90, "X"), bevel=0.012)
    lathe([(0, -0.02), (0.11, 0.0), (0.13, 0.05)], glow(name + "l", colour, 2.0 if on else 0.06), smooth=180)
    if not on: lathe([(0, -0.025), (0.11, -0.005)], mat("deadlens", (0.02, 0.025, 0.03), 0, 0.1, coat=1.0), smooth=180)
    tube([(0.12, 0, 0.5), (0.30, 0, 0.62), (0.28, 0, 0.85), (0.08, 0, 1.0)], 0.022, orange_hose)

def beam(a, b, colour, r=0.035, name="bm", e=2.0):
    cyl(a, b, r * 0.45, glow(name + "c", tuple(min(1, c * 0.5 + 0.5) for c in colour), 2.0), bevel=0, seg=24); cyl(a, b, r, glow(name, colour, e, edge=(0.75, 0.0)), bevel=0, seg=24)

def mining(fat=0.045, thin=None):
    """The mining laser on a rock."""
    h = V((-0.46, -0.06, 0.50)); c = V((0.34, 0.05, -0.36)); d = (c - h).normalized(); t = c - d * 0.50
    with at(along(h, h - d)): emitter(MINE)
    rock(c, 0.56, seed=2); beam(h, t, MINE, fat)
    with at(T(*t)): lathe([(0, -0.10), (0.10, 0), (0, 0.10)], glow("spot", (1.0, 0.66, 0.20), 2.6), smooth=180); lathe([(0, -0.20), (0.15, -0.12), (0.20, 0), (0.15, 0.12), (0, 0.20)], glow("spot2", (1.0, 0.24, 0.02), 1.3, edge=(0.75, 0.0)), smooth=180)
    rnd = random.Random(3); sp = glow("spark", (1.0, 0.50, 0.10), 2.0)
    for k in range(9): q = (V([rnd.uniform(-1, 1) for _ in range(3)]) - d * 1.1).normalized(); cyl(t + q * 0.20, t + q * rnd.uniform(0.28, 0.46), 0.011, sp, bevel=0, seg=8)
    bulb(t - d * 0.12, (1, 0.40, 0.08), 22)
    return dict(az=-78, el=10, dist=6.8, aim=(0.02, 0, 0.08), fit=1.02)

def laser_switch():
    """Two mining heads, one in use."""
    for x, on in ((-0.46, True), (0.46, False)):
        with at(T(x, 0, 0.10), Matrix.Scale(1.15, 4)): emitter(MINE, on, "em%d" % on)
    beam((-0.46, 0, 0.08), (-0.46, 0, -0.75), MINE, 0.05)
    def over():
        plate([(-0.10, -0.26), (0.30, -0.26), (0.30, -0.16), (0.52, -0.34), (0.30, -0.52), (0.30, -0.42), (-0.10, -0.42)], 0.03, cyan, bevel=0.008)
    return dict(az=-80, el=6, dist=6.8, aim=(0.0, 0, 0.22), fit=1.06, over=over)

def module(n):
    """A mining module: a cartridge with its charge showing."""
    def build():
        with at(T(0.16, 0, -0.16), R(24, "Y"), Matrix.Scale(0.95, 4)):
            lathe([(0, -0.72), (0.30, -0.72), (0.34, -0.66), (0.34, -0.40), (0.30, -0.36)], ghost, bevel=0.01); lathe([(0.30, 0.36), (0.34, 0.40), (0.34, 0.60), (0.28, 0.68), (0.16, 0.70), (0.16, 0.78), (0, 0.78)], ghost, bevel=0.01)
            lathe([(0.24, -0.38), (0.26, 0.0), (0.24, 0.38)], glow("charge", MINE, 1.4), smooth=180); lathe([(0.10, -0.38), (0.10, 0.38)], glow("chargec", (1.0, 0.75, 0.35), 2.2), smooth=180)
            for k in range(6): a = 2 * pi * k / 6; cyl((0.30 * cos(a), 0.30 * sin(a), -0.42), (0.30 * cos(a), 0.30 * sin(a), 0.42), 0.034, dark)
            lathe([(0.345, -0.56), (0.352, -0.56), (0.352, -0.50), (0.345, -0.50)], yellow); lathe([(0.26, -0.02), (0.325, -0.02), (0.325, 0.04), (0.26, 0.04)], dark)
            tube([(-0.16, 0, 0.72), (-0.16, 0, 0.98), (0.16, 0, 0.98), (0.16, 0, 0.72)], 0.035, steel); bulb((0, -0.6, 0), (1, 0.4, 0.08), 8)
        return dict(az=-74, el=14, dist=6.8, aim=(0.02, 0, 0.02), fit=1.16, over=lambda: tile(-0.56, 0.48, n, 0.54))
    return build

def hi_lo():
    """Full and low beam."""
    for x, r, e in ((-0.42, 0.11, 2.2), (0.42, 0.022, 1.6)):
        with at(T(x, 0, 0.26), Matrix.Scale(0.95, 4)): emitter(MINE, True, "em%d" % (r * 100))
        beam((x, 0, 0.24), (x, 0, -0.85), MINE, r, "b%d" % (r * 100), e)
    return dict(az=-80, el=6, dist=6.8, aim=(0, 0, 0.16), fit=1.06)

def crate(size=0.62, tag=yellow):
    """A cargo container."""
    s = size; box((s, s, s), (0, 0, 0), ghost, bevel=0.03)
    for x in (-1, 1):
        for y in (-1, 1): box((0.11 * s, 0.11 * s, 1.05 * s), (0.485 * s * x, 0.485 * s * y, 0), dark, bevel=0.012); box((1.05 * s, 0.11 * s, 0.11 * s), (0, 0.485 * s * x, 0.485 * s * y), dark, bevel=0.012); box((0.11 * s, 1.05 * s, 0.11 * s), (0.485 * s * x, 0, 0.485 * s * y), dark, bevel=0.012)
    for k in range(-2, 3): box((0.035 * s, 0.02, 0.70 * s), (0.15 * s * k, -0.505 * s, 0), steel, bevel=0.004)
    box((0.50 * s, 0.02, 0.17 * s), (0, -0.525 * s, 0.12 * s), tag, bevel=0.005); box((0.02, 0.50 * s, 0.17 * s), (0.505 * s, 0, 0.12 * s), tag, bevel=0.005)

def jettison():
    """Cargo going out of the bay."""
    with at(T(-0.02, 0, 0.72)):
        box((1.9, 1.1, 0.12), (0, 0, 0.14), ghost, bevel=0.02); box((1.16, 0.80, 0.03), (0, 0, 0.075), mat("slot", (0.003, 0.003, 0.003), 0, 1))
        for s in (-1, 1): box((0.05, 0.80, 0.46), (0.62 * s, 0, -0.14), ghost, R(-14 * s, "Y"), bevel=0.012); [plate([(x, 0), (x + 0.07, 0), (x + 0.12, 0.10), (x + 0.05, 0.10)], 0.01, yellow, T(0, -0.555, 0.09) @ R(90, "X"), bevel=0) for x in (-0.9, -0.75, 0.62, 0.77)]
    with at(T(-0.20, 0, 0.02), R(12, "Y"), R(20, "Z")): crate(0.56)
    with at(T(0.16, -0.1, -0.62), R(-24, "Y"), R(38, "Z"), R(14, "X")): crate(0.50)
    return dict(az=-70, el=-4, dist=6.8, aim=(0.02, 0, 0.0), fit=1.18, over=lambda: arrow(0.76, -0.06, -1, 0.60))

def wreck(strip=0.5, z=-0.72):
    """A piece of hull, part of its skin already taken off."""
    box((2.3, 1.1, 0.10), (0, 0, z), mat("bare", (0.30, 0.31, 0.33), 1.0, 0.38, grime=0.35), bevel=0.01)
    for k in range(6): box((0.03, 1.1, 0.02), (-0.95 + 0.38 * k, 0, z + 0.055), dark, bevel=0.004)
    if strip < 1: w = 2.3 * (1 - strip); box((w, 1.12, 0.05), (1.15 - w / 2, 0, z + 0.075), mat("hullp", (0.10, 0.20, 0.30), 0, 0.4, wear=0.9), bevel=0.01); box((0.06, 0.40, 0.012), (1.15 - w * 0.4, -0.2, z + 0.106), yellow)

def heads(left=True, right=True, gap=0.50, meet=False, mark=(), hull=True):
    """The two salvage heads over a hull."""
    def build():
        if hull: wreck(0.5)
        for s, on in ((-1, left), (1, right)):
            x = gap * s; tip = V((0.0 if meet else x, 0, -0.64)); h = V((x, 0, 0.16)); d = (tip - h).normalized()
            with at(along(h, h - d), Matrix.Scale(0.95, 4)): emitter(SALV, on, "em%d" % on)
            if on: beam(h, tip, SALV, 0.050); 
            if on:
                with at(T(*tip)): lathe([(0, 0.03), (0.10, 0.02), (0.17, -0.01)], glow("sp", (0.55, 1.0, 0.55), 2.2), smooth=180); lathe([(0.14, 0.0), (0.26, -0.02)], glow("sp2", SALV, 1.0), smooth=180)
                bulb(tip + V((0, -0.1, 0.16)), (0.2, 1, 0.3), 10)
        def over():
            for s in mark: bracket(0.43 * gap / 0.5 * s * 1.0, 0.18, 0.60, 0.66, cyan, 0.05)
        return dict(az=-84, el=10, dist=6.8, aim=(0, 0, 0.06), fit=1.08, over=over)
    return build

def salvage():
    """The salvage beam taking the skin off a hull."""
    wreck(0.46, -0.50); h = V((0.30, -0.02, 0.48)); t = V((-0.09, 0, -0.42)); d = (t - h).normalized()
    with at(along(h, h - d), Matrix.Scale(1.15, 4)): emitter(SALV)
    cone = glow("fan", SALV, 1.2, fade=(-0.1, 1.3))
    with at(along(h, t)): lathe([(0.10, 0.0), (0.16, 0.4), (0.24, 0.96)], cone, smooth=180)
    for y in (-0.36, -0.18, 0, 0.18, 0.36): beam(h, t + V((0, y, 0)), SALV, 0.018, "b%d" % int(y * 100 + 50), 1.5)
    box((0.05, 0.95, 0.03), (-0.09, 0, -0.41), glow("cut", (0.60, 1.0, 0.55), 2.4), bevel=0); bulb((-0.1, -0.2, -0.2), (0.2, 1, 0.3), 16)
    return dict(az=-62, el=24, dist=6.8, aim=(0, 0, -0.02), fit=1.10)

def fracture():
    """The hull breaking into pieces."""
    rnd = random.Random(4); hot = glow("crack", SALV, 1.8)
    for i in range(4):
        for j in range(3):
            x, y = (i - 1.5) * 0.50, (j - 1) * 0.48; q = 1.0 + 0.28 * abs(i - 1.5)
            with at(T(x * q, y * q, rnd.uniform(-0.14, 0.14)), R(rnd.uniform(-18, 18), "X"), R(rnd.uniform(-18, 18), "Y"), R(rnd.uniform(-8, 8), "Z")):
                e = [(rnd.uniform(0.19, 0.25) * sx, rnd.uniform(0.18, 0.24) * sy) for sx, sy in ((-1, -1), (0.1, -1.1), (1, -1), (1.1, 0.1), (1, 1), (-1, 1))]
                plate(e, 0.10, mat("hullp", (0.10, 0.20, 0.30), 0, 0.4, wear=0.9), T(0, 0, 0.05), bevel=0.012); plate([(a * 0.98, b * 0.98) for a, b in e], 0.06, hot, T(0, 0, -0.02), bevel=0); plate(e, 0.05, steel, T(0, 0, -0.07), bevel=0.01)
    bulb((0, 0, -0.4), (0.2, 1, 0.3), 30, 0.4)
    return dict(az=-68, el=42, dist=6.8, aim=(0, 0, 0), fit=1.20)

def disintegrate():
    """A plate going to dust."""
    rnd = random.Random(9); skin = mat("hullp", (0.10, 0.20, 0.30), 0, 0.4, wear=0.6); g = glow("dust", SALV, 1.9)
    for i in range(16):
        for j in range(12):
            t = i / 15; p = V((-0.95 + 0.115 * i, 0, -0.66 + 0.115 * j)); gone = max(0, t - 0.36 - 0.10 * rnd.random()) / 0.64
            if rnd.random() < gone ** 1.2 * 1.15: continue
            k = gone ** 1.3; p += V((0.55 * k * rnd.random(), rnd.uniform(-0.6, 0.6) * k, rnd.uniform(-0.2, 0.5) * k)); size = 0.108 * (1 - 0.62 * gone)
            box((size, size * 0.8, size), p, g if gone > 0.12 and rnd.random() < 0.25 + gone * 0.5 else skin, R(rnd.uniform(-90, 90) * gone, "Y") @ R(rnd.uniform(-90, 90) * gone, "Z"), bevel=0.008)
    bulb((0.4, -0.6, 0), (0.2, 1, 0.3), 12, 0.3)
    return dict(az=-66, el=12, dist=6.8, aim=(0.10, 0, -0.02), fit=1.12)

def salvage_gimbal(reset=False):
    def build():
        with at(T(-0.04, 0, 0.16), R(-18, "Y"), Matrix.Scale(1.05, 4)): emitter(SALV)
        a = rad(-90 + 18); beam((-0.04, 0, 0.14), (-0.04 + 0.62 * cos(a) , 0, 0.14 + 0.62 * sin(a)), SALV, 0.045)
        if reset: return dict(az=-84, el=8, dist=6.8, aim=(0.02, 0, 0.16), fit=1.56, over=lambda: turn_back(0, 0.03, 0.70))
        def over():
            arc2(-0.03, 0.10, 0.74, -142, -38, 0.045, cyan)
            for a, t in ((-142, 1), (-38, -1)): x, y = -0.03 + 0.74 * cos(rad(a)), 0.10 + 0.74 * sin(rad(a)); d = a - 90 * t; plate([(x + 0.13 * cos(rad(d + q)), y + 0.13 * sin(rad(d + q))) for q in (0, 125, 235)], 0.02, cyan, bevel=0)
            for a in range(-132, -44, 11): line2((-0.03 + 0.70 * cos(rad(a)), 0.10 + 0.70 * sin(rad(a))), (-0.03 + 0.64 * cos(rad(a)), 0.10 + 0.64 * sin(rad(a))), 0.02, cyan)
        return dict(az=-84, el=8, dist=6.8, aim=(0.0, 0, 0.10), fit=1.10, over=over)
    return build

def spacing(way):
    def build():
        g = 0.62 if way > 0 else 0.30; v = heads(True, True, g)()
        def over():
            for s in (-1, 1):
                with at(T((0.22 if way > 0 else 0.62) * s, -0.16, 0), R(-90 * s * way, "Z")): arrow(0, 0, 1, 0.32 if way > 0 else 0.36)
        v["over"] = over; return v
    return build

def modifier(way):
    """The salvage head's drum of modifiers, turned one step."""
    def build():
        with at(T(0.0, 0, 0.0), R(90, "X")):
            lathe([(0, -0.30), (0.74, -0.30), (0.80, -0.24), (0.80, 0.02), (0.74, 0.08), (0, 0.08)], ghost, bevel=0.015); bolts(18, 0.755, 0.05, 0.02)
            for k, c in enumerate((SALV, (1.0, 0.45, 0.03), (0.06, 0.45, 1.0), (0.70, 0.12, 1.0))):
                a = 90 + 90 * k; on = k == 0
                with at(R(a, "Z"), T(0.44, 0, 0.08)): lathe([(0.17, 0), (0.235, 0), (0.235, 0.14), (0.19, 0.20), (0.17, 0.16)], steel if on else dark, bevel=0.01); lathe([(0, 0.13), (0.10, 0.12), (0.175, 0.08)], glow("lens%d" % k, c, 1.9 if on else 0.35), smooth=180)
            lathe([(0, 0.08), (0.13, 0.08), (0.13, 0.20), (0.09, 0.24), (0, 0.24)], steel, bevel=0.01)
        def over():
            with at(T(0.72 * way, -0.44, 0), R(-90 * way, "Z")): arrow(0, 0, 1, 0.42)
        return dict(az=-80, el=10, dist=6.8, aim=(0.0, 0, 0.0), fit=1.16, over=over)
    return build

def tractor(far=None, loose=False):
    """The tractor beam holding a container."""
    def build():
        x = 0.62 if far else 0.36
        with at(T(-0.86, 0, -0.06), R(90, "Y")):
            lathe([(0, -0.40), (0.26, -0.40), (0.32, -0.32), (0.32, 0.0), (0.26, 0.06), (0, 0.06)], ghost, bevel=0.012); lathe([(0.20, 0.05), (0.30, 0.10), (0.34, 0.22), (0.30, 0.24), (0.18, 0.10)], dark, bevel=0.008); lathe([(0, 0.10), (0.12, 0.09), (0.19, 0.06)], glow("tl", TRAC, 2.2), smooth=180)
            for k in range(6):
                with at(R(60 * k, "Z")): box((0.06, 0.05, 0.22), (0.33, 0, 0.14), steel, R(10, "Y"), bevel=0.01)
            tube([(-0.2, 0, -0.35), (-0.5, 0, -0.3), (-0.5, 0, 0.0)], 0.03, orange_hose)
        s = 0.50 if far else 0.62
        with at(T(x + (0.10 if loose else 0), 0, 0.02 + (0.10 if loose else 0)), R(26 if loose else 8, "Y"), R(24, "Z")): crate(s)
        L = x + 0.86 - s * 0.4; n = 7
        for k in range(n):
            t = (k + 0.5) / n
            if loose and t > 0.36: continue
            lathe([(r := 0.18 + 0.22 * t, -0.016), (r + 0.016, 0), (r, 0.016), (r - 0.016, 0), (r, -0.016)], glow("tr%d" % k, TRAC, 1.9), T(-0.78 + L * t, 0, -0.06 + 0.08 * t) @ R(90, "Y"), smooth=180)
        if not loose:
            with at(T(-0.78, 0, -0.06), R(86, "Y")): lathe([(0.17, 0), (0.40, L)], glow("tcone", TRAC, 0.8, fade=(L * 1.3, 0)), smooth=180)
            bulb((x - s * 0.7, -0.2, 0.1), (0.2, 0.6, 1), 10)
        v = dict(az=-66, el=14, dist=6.8, aim=(0.02, 0, 0.0), fit=1.14)
        if far is not None:
            def over():
                with at(T(0.0, -0.56, 0), R(-90 if far else 90, "Z")): arrow(0, 0, 1, 0.50)
            v["over"] = over
        if loose: v["over"] = lambda: [line2((0.02 + a * 0.12, -0.02 + b * 0.18), (0.02 + a * 0.20, -0.02 + b * 0.32), 0.04, amber) for a, b in ((-1, 1), (0, 1.1), (1, 1), (-1, -1), (0, -1.1), (1, -1))]
        return v
    return build

def turret(yaw=0, where=(0, 0, -0.10), size=1.0):
    """A twin-gun ball turret."""
    b = lambda: mat("barrel", (0.66, 0.67, 0.70), 1.0, 0.27, grime=0.3)
    with at(T(*where), Matrix.Scale(size, 4)):
        lathe([(0, -0.62), (0.92, -0.62), (0.92, -0.52), (0.84, -0.46), (0, -0.46)], dark, bevel=0.012); bolts(20, 0.87, -0.50, 0.024); lathe([(0.60, -0.46), (0.74, -0.46), (0.74, -0.38), (0.60, -0.36)], steel)
        with at(R(yaw, "Z")):
            lathe([(0, -0.40), (0.70, -0.40), (0.72, -0.34), (0.66, -0.10), (0, -0.10)], ghost, bevel=0.015)
            bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=72, v_segments=48, radius=0.46); add(bm, glass("bubble", (0.04, 0.10, 0.14), film=(0.12, 0.42, 0.60), lit=0.10), T(0.04, 0, 0.06), smooth=180)
            for a in (-40, 0, 40): tube([(0.04 + 0.47 * cos(rad(t)) * cos(rad(a)), 0.47 * cos(rad(t)) * sin(rad(a)), 0.06 + 0.47 * sin(rad(t))) for t in range(-10, 91, 20)], 0.020, dark)
            lathe([(0.455, 0), (0.485, 0), (0.485, 0.03), (0.455, 0.03)], dark, T(0.04, 0, 0.06)); box((0.50, 0.36, 0.40), (-0.36, 0, 0.12), ghost, bevel=0.06)
            for s in (-1, 1):
                box((0.62, 0.22, 0.34), (-0.02, 0.60 * s, 0.04), ghost, bevel=0.045); box((0.30, 0.10, 0.05), (-0.02, 0.60 * s, 0.22), dark, bevel=0.01)
                with at(T(0.28, 0.60 * s, 0.04), R(90, "Y")): lathe([(0, 0), (0.095, 0), (0.095, 0.20), (0.075, 0.24), (0.050, 0.24), (0.046, 0.72), (0.072, 0.74), (0.072, 0.90), (0.03, 0.90), (0.03, 0.7)], b, bevel=0.005)

def gun_turret(over=None, fit=1.12, shift=0, yaw=0):
    def build():
        turret(yaw); v = dict(az=-46, el=20, dist=6.8, aim=(0.10, 0, -0.04), fit=fit, shift=shift)
        if over: v["over"] = over
        return v
    return build

def turret_move():
    """Another place for the turret."""
    turret(0, (-0.52, 0.0, -0.10), 0.62); g = glow("ghostt", (0.03, 0.45, 1.0), 0.9, edge=(0.06, 0.8))
    with at(T(0.80, 0.0, -0.10), Matrix.Scale(0.62, 4)): lathe([(0, -0.62), (0.92, -0.62), (0.92, -0.46), (0.74, -0.46), (0.70, -0.40), (0.66, -0.10), (0.46, -0.08), (0.46, 0.06), (0.33, 0.39), (0, 0.52)], g, smooth=30); [box((0.9, 0.22, 0.30), (0.2, 0.6 * s, 0.04), g, bevel=0.04) for s in (-1, 1)]
    def over():
        with at(T(0.02, 0.48, 0), R(-90, "Z")): arrow(0, 0, 1, 0.56)
    return dict(az=-78, el=22, dist=6.8, aim=(0.10, 0, 0.06), fit=1.14, over=over)

def way_out():
    """The turret hatch open, ladder down."""
    with at(R(90, "Z"), R(90, "X")):
        lathe([(0.58, -0.10), (0.58, 0.06), (0.62, 0.10), (0.84, 0.10), (0.90, 0.04), (0.90, -0.10)], ghost, T(0.14, 0.02, 0), bevel=0.015); bolts_ = [lathe([(0, 0), (0.035, 0), (0.035, 0.02), (0, 0.03)], steel, T(0.14 + 0.73 * cos(2 * pi * k / 16), 0.02 + 0.73 * sin(2 * pi * k / 16), 0.10), seg=6) for k in range(16)]
        lathe([(0, -0.5), (0.58, -0.5), (0.58, 0.0)], mat("shaft", (0.16, 0.17, 0.18), 0.3, 0.5), T(0.14, 0.02, 0)); bulb((0.14, 0.2, -0.2), (1.0, 0.72, 0.4), 10)
        for x in (-0.22, 0.22): cyl((0.14 + x, -0.56, -0.16), (0.14 + x, 0.56, -0.16), 0.032, steel)
        for k in range(6): cyl((-0.08, -0.46 + 0.18 * k, -0.16), (0.36, -0.46 + 0.18 * k, -0.16), 0.024, yellow)
        with at(T(-0.60, 0.02, 0.12), R(-62, "Y"), T(-0.60, 0, 0)): lathe([(0, -0.05), (0.60, -0.05), (0.62, 0.0), (0.56, 0.06), (0, 0.08)], dark, bevel=0.012); lathe([(0.20, 0.10), (0.23, 0.13), (0.26, 0.10), (0.23, 0.07), (0.20, 0.10)], red, smooth=180)
        cyl((-0.66, -0.20, 0.08), (-0.66, 0.24, 0.08), 0.05, steel)
    return dict(az=12, el=8, dist=6.8, aim=(0, 0.0, 0.02), fit=1.16, over=lambda: arrow(0.14, 0.02, 1, 0.62))

def gyroscope():
    """Gyro stabilisation."""
    ring = lambda r, w, m, rot: lathe([(r, -w), (r + 0.05, -w), (r + 0.05, w), (r, w), (r, -w)], m, rot, bevel=0.008)
    with at(T(0, 0, 0.12)):
        ring(0.80, 0.055, steel, R(90, "X") @ R(0, "Y")); ring(0.66, 0.05, brass, R(62, "Y") @ R(18, "X"))
        for s in (-1, 1): lathe([(0, 0), (0.07, 0), (0.05, 0.10), (0, 0.10)], dark, T(0.80 * s, 0, 0) @ R(-90 * s, "Y")); 
        with at(R(22, "Y"), R(14, "X")):
            lathe([(0.0, -0.05), (0.30, -0.05), (0.34, -0.12), (0.50, -0.12), (0.54, -0.07), (0.54, 0.07), (0.50, 0.12), (0.34, 0.12), (0.30, 0.05), (0, 0.05)], chrome, bevel=0.012); cyl((0, 0, -0.64), (0, 0, 0.64), 0.035, steel); lathe([(0.545, -0.03), (0.552, -0.03), (0.552, 0.03), (0.545, 0.03)], glow("spin", (0.05, 0.55, 1.0), 1.8))
            for k in range(6): a = 2 * pi * k / 6; lathe([(0, 0.05), (0.05, 0.05), (0.05, 0.056)], dark, T(0.20 * cos(a), 0.20 * sin(a), 0))
    cyl((0, 0, -0.98), (0, 0, -0.70), 0.07, steel); lathe([(0, -1.0), (0.46, -1.0), (0.46, -0.94), (0.16, -0.88), (0, -0.88)], dark, bevel=0.012)
    return dict(az=-70, el=14, dist=6.8, aim=(0, 0, 0.02), fit=1.14)

def mouse():
    """Aiming with the mouse."""
    with at(R(-98, "Z"), T(0, 0, -0.18)):
        body = lambda: mat("mousebody", (0.05, 0.055, 0.06), 0, 0.38, coat=0.3)
        bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=1.0)
        for v in bm.verts:
            x, y, z = v.co; v.co = V((x * 0.86, y * (0.50 - 0.05 * cos(x * 2.4)), (z if z > 0 else z * 0.25) * (0.40 - 0.10 * x)))
        add(bm, body, smooth=180)
        box((0.66, 0.014, 0.5), (0.46, 0, 0.16), mat("slot", (0.003, 0.003, 0.003), 0, 1), bevel=0)
        with at(T(0.40, 0, 0.27), R(90, "X")): lathe([(0, -0.05), (0.13, -0.05), (0.14, 0), (0.13, 0.05), (0, 0.05)], rubber); lathe([(0.138, -0.02), (0.146, -0.02), (0.146, 0.02), (0.138, 0.02)], glow("wheel", (0.03, 0.55, 1.0), 1.8))
        for y in (-1, 1): tube([(0.5, 0.47 * y, -0.02), (0.1, 0.545 * y, -0.02), (-0.5, 0.45 * y, -0.02)], 0.012, glow("stripe", (0.03, 0.55, 1.0), 1.8))
        tube([(0.84, 0, 0.0), (1.15, 0.05, 0.0), (1.35, 0.25, 0.0), (1.7, 0.3, 0.0)], 0.030, dark)
    def over():
        arc2(-0.50, 0.46, 0.20, 0, 360, 0.04, hudg); [line2((-0.50 + 0.12 * cos(rad(a)), 0.46 + 0.12 * sin(rad(a))), (-0.50 + 0.30 * cos(rad(a)), 0.46 + 0.30 * sin(rad(a))), 0.04, hudg) for a in (0, 90, 180, 270)]
    return dict(az=-58, el=44, dist=6.8, aim=(0.0, -0.10, 0.06), fit=1.06, over=over)

def fine_marks():
    for s in (-1, 1):
        with at(T(0.70 * s, 0.52, 0), R(-90 * s, "Z")): arrow(0, 0, 1, 0.32)
        for k in range(3): line2((s * (0.46 - 0.07 * k), 0.47), (s * (0.46 - 0.07 * k), 0.57), 0.02, cyan)

def stops():
    """The turret's turn held between two stops."""
    arc2(0, -0.10, 0.76, 38, 142, 0.05, cyan)
    for a in (32, 148): line2((0.64 * cos(rad(a)), -0.10 + 0.64 * sin(rad(a))), (0.90 * cos(rad(a)), -0.10 + 0.90 * sin(rad(a))), 0.085, foe)
    for a in range(50, 140, 10): line2((0.70 * cos(rad(a)), -0.10 + 0.70 * sin(rad(a))), (0.64 * cos(rad(a)), -0.10 + 0.64 * sin(rad(a))), 0.02, cyan)

# ---------------------------------------------------------------- ground vehicles: tank and anti-air hardware, crew symbols
army = lambda: mat("army", (0.125, 0.150, 0.085), 0, 0.50, wear=0.45, grime=0.35)
army2 = lambda: mat("army2", (0.075, 0.090, 0.055), 0, 0.55, wear=0.45, grime=0.35)

def loft(low, high, z0, z1, m, bevel=0.015):
    """A solid between two outlines of the same number of points."""
    bm = bmesh.new(); a = [bm.verts.new((x, y, z0)) for x, y in low]; b = [bm.verts.new((x, y, z1)) for x, y in high]
    bm.faces.new(a); bm.faces.new(b)
    for k in range(len(a)): bm.faces.new((a[k], a[k - 1], b[k - 1], b[k]))
    return add(bm, m, bevel=bevel, smooth=25)

mirror = lambda half: half + [(x, -y) for x, y in reversed(half)]

def wheel(x, y, z, r, w, hub=army2, tyre=rubber):
    with at(T(x, y, z), R(90, "X")):
        lathe([(r * 0.62, -w), (r * 0.94, -w), (r, -w * 0.7), (r, w * 0.7), (r * 0.94, w), (r * 0.62, w)], tyre, seg=48); lathe([(0, -w * 0.8), (r * 0.64, -w * 0.8), (r * 0.64, w * 0.8), (r * 0.5, w * 0.5), (r * 0.25, w * 0.55), (r * 0.22, w * 0.95), (0, w * 0.95)], hub, seg=48, bevel=0.004)
        lathe([(0, -w * 0.95), (r * 0.22, -w * 0.95), (r * 0.25, -w * 0.55), (r * 0.5, -w * 0.5), (r * 0.64, -w * 0.8)], hub, seg=48); [bolts(6, r * 0.38, z2, r * 0.05) for z2 in (w * 0.52,)]

def tank(yaw=0):
    """A modern main battle tank, gun along +X."""
    side = [(1.02, 0.20), (0.80, 0.34), (-1.02, 0.36), (-1.06, 0.10), (-0.92, -0.02), (0.82, -0.02)]
    plate(side, 0.62, army, R(90, "X"), bevel=0.015)
    for y in (-1, 1):
        box((2.06, 0.22, 0.05), (-0.02, 0.42 * y, 0.335), army, bevel=0.012)
        for k in range(6): box((0.31, 0.025, 0.20), (0.80 - 0.325 * k, 0.535 * y, 0.235), army, bevel=0.012)
        for k in range(7): wheel(0.70 - 0.235 * k, 0.42 * y, -0.02, 0.115, 0.075)
        wheel(0.94, 0.42 * y, 0.09, 0.10, 0.07); wheel(-0.97, 0.42 * y, 0.10, 0.11, 0.07, steel, steel)
        # the track: a belt of links round the wheels
        loop = [(0.80 - 0.0725 * k, -0.155) for k in range(22)] + [(-0.86 - 0.21 * sin(rad(a)), 0.075 - 0.22 * cos(rad(a)) + 0.015) for a in range(20, 170, 22)] + [(-0.80 + 0.085 * k, 0.225) for k in range(20)] + [(0.90 + 0.18 * sin(rad(a)), 0.06 + 0.16 * cos(rad(a))) for a in range(10, 150, 24)]
        for p, q in zip(loop, loop[1:] + loop[:1]):
            d = V((q[0] - p[0], 0, q[1] - p[1])); box((min(d.length, 0.09) * 0.86, 0.20, 0.030), (p[0] + d.x / 2, 0.42 * y, p[1] + d.z / 2), dark, R(-math.degrees(math.atan2(d.z, d.x)), "Y"), bevel=0.006)
        lathe([(0, 0), (0.045, 0), (0.045, 0.02), (0, 0.025)], glow("hl", (1.0, 0.85, 0.55), 1.6), T(0.93, 0.30 * y, 0.29) @ R(62, "Y"), seg=20)
    for k in range(7): box((0.05, 0.50, 0.015), (-0.62 - 0.055 * k, 0, 0.365), dark, bevel=0.004)
    with at(T(-0.02, 0, 0.36), R(yaw, "Z")):
        lathe([(0, 0), (0.42, 0), (0.42, 0.03), (0, 0.03)], dark)
        loft(mirror([(0.62, 0.10), (0.38, 0.45), (-0.60, 0.44), (-0.74, 0.34)]), mirror([(0.44, 0.10), (0.24, 0.36), (-0.60, 0.38), (-0.72, 0.30)]), 0.03, 0.27, army, bevel=0.018)
        box((0.22, 0.20, 0.15), (0.54, 0, 0.14), army2, bevel=0.02)
        with at(T(0.60, 0, 0.145), R(90, "Y")): lathe([(0, 0), (0.060, 0), (0.060, 0.10), (0.046, 0.12), (0.042, 0.46), (0.066, 0.48), (0.066, 0.66), (0.042, 0.68), (0.038, 1.06), (0.048, 1.07), (0.048, 1.13), (0.026, 1.13), (0.024, 0.9)], army2, bevel=0.004, seg=40)
        for x, y in ((-0.12, 0.17), (-0.18, -0.17)): lathe([(0, 0), (0.125, 0), (0.125, 0.04), (0.10, 0.055), (0, 0.06)], army2, T(x, y, 0.27), bevel=0.006)
        box((0.13, 0.13, 0.12), (0.18, -0.22, 0.33), army2, bevel=0.015); box((0.01, 0.10, 0.07), (0.248, -0.22, 0.335), glass("sight", (0.35, 0.10, 0.02), film=(0.6, 0.25, 0.1), lit=0.3), bevel=0.004)
        lathe([(0, 0), (0.07, 0), (0.07, 0.15), (0.05, 0.17), (0, 0.17)], army2, T(-0.02, 0.20, 0.30), bevel=0.006); box((0.02, 0.08, 0.07), (0.05, 0.20, 0.40), glass("sight2", (0.02, 0.15, 0.30), film=(0.1, 0.5, 0.8), lit=0.3), bevel=0.004)
        for y in (-1, 1):
            for k in range(4): cyl((0.10 - 0.07 * k, 0.43 * y, 0.14), (0.14 - 0.07 * k, 0.53 * y, 0.21), 0.026, dark, bevel=0.003, seg=20)
        for k in range(5): box((0.012, 0.62, 0.012), (-0.80, 0, 0.06 + 0.045 * k), steel, bevel=0)
        for y in (-0.31, 0.31): cyl((-0.62, y, 0.27), (-0.72, y, 0.78), 0.008, dark, bevel=0, seg=8)

def air_defence(yaw=0, pitch=24):
    """A wheeled anti-air vehicle: twin autocannon, missiles and search radar."""
    plate([(1.02, 0.12), (0.72, 0.36), (-1.00, 0.36), (-1.04, 0.0), (0.88, -0.04)], 0.80, army, R(90, "X"), bevel=0.02)
    for y in (-1, 1):
        for x in (0.74, 0.28, -0.28, -0.74): wheel(x, 0.43 * y, -0.06, 0.19, 0.075, army2)
        box((1.9, 0.03, 0.10), (-0.02, 0.41 * y, 0.20), army2, bevel=0.01); lathe([(0, 0), (0.04, 0), (0.04, 0.02), (0, 0.025)], glow("hl", (1.0, 0.85, 0.55), 1.6), T(0.94, 0.28 * y, 0.22) @ R(50, "Y"), seg=20)
    with at(T(-0.18, 0, 0.36), R(yaw, "Z")):
        lathe([(0, 0), (0.36, 0), (0.36, 0.04), (0, 0.04)], dark)
        loft(mirror([(0.34, 0.14), (0.20, 0.27), (-0.40, 0.27), (-0.46, 0.20)]), mirror([(0.24, 0.12), (0.12, 0.22), (-0.38, 0.22), (-0.44, 0.17)]), 0.04, 0.40, army, bevel=0.018)
        with at(T(0.30, 0, 0.26), R(90, "Y"), R(0, "X")): lathe([(0, 0), (0.12, 0.0), (0.14, 0.05), (0.10, 0.09), (0, 0.11)], white, smooth=180)
        for y in (-1, 1):
            with at(T(-0.04, 0.34 * y, 0.24), R(-pitch, "Y")):
                box((0.46, 0.12, 0.18), (0, 0, 0), army2, bevel=0.02)
                with at(T(0.22, 0, -0.02), R(90, "Y")): lathe([(0, 0), (0.040, 0), (0.040, 0.16), (0.026, 0.18), (0.022, 0.72), (0.036, 0.73), (0.036, 0.86), (0.016, 0.86)], steel, seg=28, bevel=0.003)
                for k in range(2):
                    with at(T(-0.20, 0.0, 0.135 + 0.085 * k), R(90, "Y")): lathe([(0, 0), (0.040, 0), (0.040, 0.56), (0.030, 0.56), (0.030, 0.5)], army, seg=28, bevel=0.003); lathe([(0, 0.54), (0.028, 0.54)], foe, seg=20)
        with at(T(-0.34, 0, 0.40)): cyl((0, 0, 0), (0, 0, 0.16), 0.05, steel); box((0.06, 0.56, 0.22), (0, 0, 0.27), army2, R(-10, "Y") @ R(0, "Z"), bevel=0.015); [box((0.012, 0.50, 0.018), (0.036, 0, 0.20 + 0.035 * k), steel, R(-10, "Y"), bevel=0.002) for k in range(5)]

def horns():
    """Twin air horns."""
    for y, L, z in ((-0.26, 1.22, 0.16), (0.28, 0.98, -0.20)):
        with at(T(-0.66, y, z), R(90, "Y")):
            lathe([(0, -0.10), (0.15, -0.10), (0.16, -0.06), (0.16, 0.04), (0.12, 0.08), (0.055, 0.10), (0.050, 0.16), (0.062, L * 0.45), (0.10, L * 0.72), (0.19, L * 0.92), (0.30, L), (0.315, L + 0.01), (0.30, L + 0.015), (0.18, L * 0.92), (0.09, L * 0.72), (0.0, L * 0.6)], brass if y < 0 else chrome, smooth=180); bolts(6, 0.12, -0.115, 0.018)
    box((0.16, 0.90, 0.10), (-0.52, 0, -0.44), army2, bevel=0.02); box((0.12, 0.10, 0.50), (-0.52, -0.26, -0.18), army2, bevel=0.015); box((0.12, 0.10, 0.20), (-0.52, 0.28, -0.36), army2, bevel=0.015)
    tube([(-0.80, -0.26, 0.16), (-0.98, -0.2, 0.1), (-0.98, 0.1, -0.1), (-0.80, 0.28, -0.20)], 0.03, orange_hose)
    def over():
        for r in (0.26, 0.42, 0.58): arc2(0.30, 0.16, r, -34, 40, 0.055, cyan)
    return dict(az=-52, el=14, dist=6.8, aim=(0.06, 0, -0.06), fit=1.10, shift=0.12, over=over)

def brake_disc():
    with at(R(90, "X")):
        lathe([(0.34, -0.09), (0.78, -0.09), (0.78, -0.03), (0.34, -0.03)], steel); lathe([(0.34, 0.03), (0.78, 0.03), (0.78, 0.09), (0.34, 0.09)], steel); lathe([(0.36, -0.03), (0.70, -0.03), (0.70, 0.03)], dark)
        for k in range(36): box((0.38, 0.018, 0.06), (0.575 * cos(2 * pi * k / 36), 0.575 * sin(2 * pi * k / 36), 0), steel, R(10 * k + 12, "Z"), bevel=0)
        for k in range(30): a = 2 * pi * k / 30; q = 0.50 + 0.10 * (k % 3); lathe([(0, 0.088), (0.022, 0.088), (0.022, 0.093)], mat("bore", (0.004, 0.004, 0.004), 0, 1), T(q * cos(a), q * sin(a), 0), seg=16)
        lathe([(0, 0.16), (0.14, 0.16), (0.16, 0.12), (0.34, 0.12), (0.38, 0.08), (0.38, -0.05)], army2, bevel=0.01); bolts(8, 0.25, 0.12, 0.035); lathe([(0, 0.16), (0.10, 0.16), (0.10, 0.22), (0.07, 0.25), (0, 0.25)], steel, bevel=0.006)
        with at(R(52, "Z"), T(0.64, 0, 0)):
            plate([(-0.18, -0.30), (0.20, -0.36), (0.26, 0), (0.20, 0.36), (-0.18, 0.30), (-0.13, 0)], 0.40, red, bevel=0.03); [lathe([(0, 0), (0.085, 0), (0.085, 0.03), (0, 0.04)], steel, T(0.02, y, 0.20), seg=32, bevel=0.006) for y in (-0.16, 0.16)]

def brake(auto=False):
    """Disc and caliper, with the dashboard's brake light round it."""
    def build():
        brake_disc(); v = dict(az=-72, el=10, dist=6.8, aim=(0, 0, -0.02), fit=1.34)
        def over():
            m = amber if auto else foe
            for a in (0, 180): arc2(0, 0.03, 0.74, a - 46, a + 46, 0.075, m)
            if auto: lathe([(0, 0), (0.30, 0), (0.30, 0.03), (0, 0.03)], mat("badge", (0.02, 0.022, 0.025), 0, 0.5), T(0, 0.03, 0)); arc2(0, 0.03, 0.30, 0, 360, 0.04, amber); letters("A", (0, 0.04, 0.05), 0.56, amber)
        v["over"] = over
        if auto: v["aim"] = (0.0, 0, 0.02)
        return v
    return build

def boost():
    """The tank at full throttle."""
    with at(T(0.10, 0, -0.18), R(-5, "Y"), Matrix.Scale(0.82, 4)):
        tank()
        for y in (-0.16, 0.16):
            with at(T(-1.04, y, 0.24), R(-90, "Y")): plume(0.085, 0.80, power=1.1)
        rnd = random.Random(2)
        for k in range(60):
            t = rnd.random(); lathe([(0, -1), (0.7, -0.6), (1, 0), (0.7, 0.6), (0, 1)], glow("dust%d" % (k % 3), (0.42, 0.34, 0.24), 0.20 + 0.06 * (k % 3), edge=(0.35, 0.0)), T(-0.9 - 0.9 * t, rnd.choice((-0.42, 0.42)) + rnd.gauss(0, 0.10), -0.10 + 0.34 * t * rnd.random()) @ Matrix.Scale(0.06 + 0.12 * t, 4), seg=20, smooth=180)
        bulb((-1.3, 0, 0.3), (1, 0.4, 0.1), 8)
    def over():
        for k in range(3): plate([(-0.20, 0.0), (0, 0.15), (0.20, 0.0), (0.20, -0.09), (0, 0.06), (-0.20, -0.09)], 0.03, amber, T(0.42 + 0.17 * k, 0.62, 0) @ R(-90, "Z") @ Matrix.Scale(0.8, 4), bevel=0.006)
    return dict(az=-48, el=16, dist=6.8, aim=(0.06, 0, 0.12), fit=1.16, over=over)

def padlock(x, y, s, m):
    with at(T(x, y, 0.02), Matrix.Scale(s, 4)):
        plate([(-0.26, -0.30), (0.26, -0.30), (0.26, 0.10), (-0.26, 0.10)], 0.05, m, bevel=0.03); arc2(0, 0.12, 0.16, 0, 180, 0.075, m); [line2((a, 0.06), (a, 0.14), 0.075, m) for a in (-0.16, 0.16)]
        line2((0, -0.18), (0, -0.04), 0.06, dark)

def lock_turret():
    """The anti-air guns held still: bearing and height scales, locked."""
    with at(T(0, 0, -0.40), R(0, "Z"), Matrix.Scale(0.80, 4)): air_defence(0, 26)
    def over():
        arc2(0.0, -0.10, 0.80, 20, 92, 0.045, cyan)
        for a in range(24, 92, 9): line2((0.76 * cos(rad(a)), -0.10 + 0.76 * sin(rad(a))), ((0.66 if a % 2 else 0.70) * cos(rad(a)), -0.10 + (0.66 if a % 2 else 0.70) * sin(rad(a))), 0.025, cyan)
        padlock(-0.64, 0.56, 0.62, amber)
    return dict(az=-62, el=14, dist=6.8, aim=(0.04, 0, 0.04), fit=1.10, over=over)

def sight_head():
    """The commander's panoramic sight."""
    lathe([(0, -0.95), (0.62, -0.95), (0.62, -0.84), (0.50, -0.78), (0, -0.78)], army, bevel=0.012); bolts(14, 0.56, -0.84, 0.028); lathe([(0.40, -0.80), (0.44, -0.74), (0.44, -0.52), (0.40, -0.48), (0, -0.48)], army2, bevel=0.01); lathe([(0.445, -0.66), (0.452, -0.66), (0.452, -0.61), (0.445, -0.61)], yellow)
    lathe([(0, -0.48), (0.47, -0.48), (0.50, -0.44), (0.50, 0.46), (0.46, 0.54), (0.36, 0.60), (0, 0.62)], army, bevel=0.012)
    with at(T(0.40, 0, 0.06)):
        box((0.28, 0.74, 0.80), (0, 0, 0), army, bevel=0.045); box((0.05, 0.60, 0.66), (0.135, 0, 0), dark, bevel=0.02)
        box((0.03, 0.50, 0.30), (0.155, 0, 0.13), glass("therm", (0.55, 0.12, 0.02), film=(0.75, 0.30, 0.65), lit=0.35), bevel=0.02); box((0.03, 0.20, 0.17), (0.155, -0.14, -0.17), glass("day", (0.02, 0.15, 0.40), film=(0.2, 0.6, 0.9), lit=0.35), bevel=0.02); lathe([(0, 0), (0.075, 0), (0.07, 0.015)], glass("las2", (0.02, 0.35, 0.20), film=(0.2, 0.9, 0.5), lit=0.35), T(0.152, 0.13, -0.17) @ R(90, "Y"), seg=32)
        box((0.22, 0.80, 0.04), (0.10, 0, 0.42), army2, bevel=0.012); box((0.02, 0.025, 0.56), (0.175, 0.27, 0.02), steel, bevel=0)

def vehicle_camera():
    sight_head(); return dict(az=-32, el=12, dist=6.8, aim=(0.06, 0, -0.14), fit=1.10, over=lambda: chevrons(0.58, 0.54))

def free_look():
    """Looking round while the vehicle goes its own way."""
    sight_head()
    g = cyan
    with at(T(0, 0, -0.34)):
        pts = lambda r: [(r * cos(rad(a)), r * sin(rad(a))) for a in range(-120, 61, 5)]
        plate(pts(1.02) + pts(0.93)[::-1], 0.03, g, bevel=0)
        for a, t in ((60, 1), (-120, -1)):
            x, y = 0.975 * cos(rad(a)), 0.975 * sin(rad(a)); d = a + 90 * t; plate([(x + 0.24 * cos(rad(d)), y + 0.24 * sin(rad(d))), (x + 0.17 * cos(rad(d + 115)), y + 0.17 * sin(rad(d + 115))), (x + 0.17 * cos(rad(d - 115)), y + 0.17 * sin(rad(d - 115)))], 0.03, g, bevel=0)
    return dict(az=-32, el=24, dist=6.8, aim=(0.06, 0, -0.18), fit=1.22)

def look_behind():
    """Driver's display: the view out of the back."""
    with at(T(0.30, 0, 0), Matrix.Scale(0.72, 4)): tank()
    cone = lambda n, r, e: plate([(0, 0)] + [(r * cos(rad(a)), r * sin(rad(a))) for a in range(146, 215, 4)], 0.01, glow(n, (0.03, 0.50, 1.0), e, edge=(0.45, 0.45)), T(-0.40, 0, 0.10), bevel=0)
    cone("view", 1.00, 0.9)
    with at(T(-0.40, 0, 0.13)):
        for r in (0.45, 0.75, 1.05): arc2(0, 0, r, 146, 214, 0.025, cyan)
        for a in (146, 214): line2((0, 0), (1.05 * cos(rad(a)), 1.05 * sin(rad(a))), 0.03, cyan)
        plate([(-1.02, 0), (-0.78, 0.13), (-0.78, -0.13)], 0.02, amber, T(0, 0, 0.02), bevel=0)
    return dict(az=180, el=66, dist=6.8, aim=(-0.20, 0, 0.10), fit=1.46)

def tank_mark(x, y, s, m):
    """A tank as the thermal sight shows it, side on."""
    with at(T(x, y, 0), Matrix.Scale(s, 4)):
        plate([(-0.95, -0.12), (-0.80, -0.36), (0.72, -0.36), (0.95, -0.12), (0.98, 0.02), (0.70, 0.10), (-0.92, 0.10)], 0.02, m, bevel=0); plate([(-0.62, 0.12), (-0.56, 0.36), (0.14, 0.38), (0.40, 0.14)], 0.02, m, bevel=0); line2((0.25, 0.26), (1.28, 0.30), 0.065, m); line2((-0.20, 0.38), (-0.20, 0.48), 0.12, m)
        for k in range(6): arc2(-0.62 + 0.25 * k, -0.24, 0.05, 0, 360, 0.07, dark)

def gun_sight(close):
    """The gunner's eyepiece: the target near or far, reticle and range marks."""
    def build():
        hot = lit("thermal", (0.75, 1.0, 0.80), 1.1); g = hudg
        with at(R(90, "Z"), R(90, "X")):
            lathe([(0.82, -0.2), (0.82, 0.10), (0.88, 0.20), (0.97, 0.22), (1.04, 0.16), (1.06, 0.0), (1.06, -0.2)], rubber, smooth=60); lathe([(0.80, 0.0), (0.83, 0.0), (0.83, 0.12), (0.80, 0.12)], steel); lathe([(0, 0), (0.81, 0)], mat("screen", (0.004, 0.05, 0.018), 0, 0.5, emit=0.6))
            with at(T(0, 0, 0.02)):
                for k in range(5): line2((-0.76 + 0.06 * k, -0.30 - 0.085 * k), (0.76 - 0.06 * k, -0.30 - 0.085 * k), 0.012, lit("gnd", (0.02, 0.28, 0.09), 0.7))
                tank_mark(-0.02, 0.02, 0.56 if close else 0.20, hot)
            with at(T(0, 0, 0.05)):
                for a, r0, r1 in ((0, 0.16, 0.72), (180, 0.16, 0.72), (270, 0.14, 0.60), (90, 0.14, 0.40)): line2((r0 * cos(rad(a)), r0 * sin(rad(a))), (r1 * cos(rad(a)), r1 * sin(rad(a))), 0.022, g)
                arc2(0, 0, 0.018, 0, 360, 0.03, g)
                for k in range(1, 4): line2((-0.10 + 0.02 * k, -0.14 * k - 0.04), (0.10 - 0.02 * k, -0.14 * k - 0.04), 0.022, g)
                for x in (0.36, 0.54, -0.36, -0.54): line2((x, -0.045), (x, 0.045), 0.02, g)
                letters("10x" if close else "3x", (0, 0.58, 0), 0.26, amber)
        return dict(az=7, el=5, dist=6.8, aim=(0.1, 0, 0), fit=1.10)
    return build

# ---------------------------------------------------------------- on foot: infantry kit, hand signals, field symbols
tan = lambda: mat("tan", (0.36, 0.26, 0.155), 0, 0.62, wear=0.25, grime=0.35)
tan2 = lambda: mat("tan2", (0.20, 0.145, 0.085), 0, 0.68, wear=0.15, grime=0.4)
cloth = lambda: mat("cloth", (0.17, 0.155, 0.105), 0, 0.85, grime=0.4, bump=0.5)
gunm = lambda: mat("gunm", (0.115, 0.122, 0.135), 0.55, 0.36, wear=0.7)
poly = lambda: mat("poly", (0.085, 0.088, 0.092), 0, 0.50, wear=0.3)
medic = lit("medic", (0.04, 0.90, 0.30), 1.4)

def side(points, width, m, y=0, bevel=0.006):
    """An outline seen from the side (X forward, Z up), `width` thick."""
    return plate(points, width, m, T(0, y, 0) @ R(90, "X"), bevel=bevel)

def rail(x0, x1, z, w=0.022):
    box((x1 - x0, w, 0.010), ((x0 + x1) / 2, 0, z), gunm, bevel=0.001); n = int((x1 - x0) / 0.018)
    for k in range(n): box((0.009, w * 1.1, 0.008), (x0 + (k + 0.5) * (x1 - x0) / n, 0, z + 0.008), gunm, bevel=0.001)

def optic(x, z):
    lathe([(0, 0), (0.022, 0), (0.026, 0.01), (0.026, 0.04), (0.019, 0.05), (0.019, 0.09), (0.030, 0.11), (0.030, 0.145), (0.026, 0.145), (0.025, 0.13)], gunm, T(x, 0, z) @ R(90, "Y"), seg=40, bevel=0.001); lathe([(0, 0.138), (0.025, 0.132)], glass("obj", (0.55, 0.14, 0.02), film=(0.2, 0.3, 0.9), lit=0.4), T(x, 0, z) @ R(90, "Y"), seg=40)
    box((0.07, 0.03, 0.03), (x + 0.07, 0, z - 0.03), gunm, bevel=0.003); lathe([(0, 0), (0.014, 0), (0.014, 0.02), (0, 0.022)], gunm, T(x + 0.07, 0, z + 0.018), seg=20)

def magazine(m=None): side([(-0.030, 0.0), (0.032, 0.0), (0.038, -0.07), (0.060, -0.165), (0.000, -0.180), (-0.022, -0.08)], 0.024, m or poly, bevel=0.004); [side([(-0.020 + 0.004 * k, -0.045 - 0.032 * k), (0.030 + 0.007 * k, -0.040 - 0.032 * k), (0.031 + 0.007 * k, -0.047 - 0.032 * k), (-0.019 + 0.004 * k, -0.052 - 0.032 * k)], 0.028, m or poly, bevel=0.001) for k in range(4)]

def rifle(mag=(0, 0), launcher=None, part=None):
    """A modern assault rifle, muzzle along +X, grip at the origin. `part` moves pieces apart."""
    off = part or {}; w = lambda k: T(*off.get(k, (0, 0, 0)))
    with at(w("body")):
        side([(-0.085, 0.075), (0.155, 0.075), (0.155, 0.045), (0.110, 0.030), (0.045, 0.028), (0.040, 0.018), (-0.030, 0.012), (-0.085, 0.030)], 0.030, gunm); box((0.265, 0.034, 0.036), (0.035, 0, 0.092), gunm, bevel=0.005); rail(-0.09, 0.165, 0.114)
        box((0.055, 0.002, 0.016), (0.055, -0.0178, 0.094), mat("port2", (0.01, 0.01, 0.01), 0.4, 0.4), bevel=0.001); lathe([(0, 0), (0.008, 0), (0.008, 0.006), (0, 0.007)], steel, T(-0.02, -0.015, 0.045) @ R(90, "X"), seg=20); box((0.022, 0.004, 0.006), (-0.014, -0.019, 0.045), steel, bevel=0.001)
        side([(-0.030, 0.020), (0.012, 0.022), (-0.012, -0.095), (-0.058, -0.088)], 0.028, poly, bevel=0.007); tube([(0.012, 0, 0.018), (0.016, 0, -0.016), (0.050, 0, -0.018), (0.058, 0, 0.026)], 0.0035, gunm); side([(0.026, 0.022), (0.032, 0.022), (0.036, -0.004), (0.030, -0.006)], 0.006, steel, bevel=0.001)
    with at(w("front")):
        box((0.215, 0.040, 0.050), (0.268, 0, 0.086), tan, bevel=0.007); rail(0.165, 0.372, 0.114)
        for y in (-1, 1):
            for k in range(6): box((0.022, 0.002, 0.012), (0.185 + 0.034 * k, 0.0205 * y, 0.090), dark, bevel=0.001)
    with at(w("barrel")): cyl((0.37, 0, 0.086), (0.44, 0, 0.086), 0.0085, gunm, bevel=0.001, seg=24); lathe([(0, 0), (0.019, 0), (0.0205, 0.006), (0.0205, 0.135), (0.017, 0.142), (0.006, 0.142)], poly, T(0.435, 0, 0.086) @ R(90, "Y"), seg=32, bevel=0.001); [lathe([(0.0207, z), (0.0213, z), (0.0213, z + 0.004), (0.0207, z + 0.004)], gunm, T(0.435, 0, 0.086) @ R(90, "Y"), seg=32) for z in (0.02, 0.04, 0.10, 0.12)]
    with at(w("stock")): cyl((-0.20, 0, 0.072), (-0.085, 0, 0.072), 0.014, gunm, bevel=0.001, seg=24); side([(-0.135, 0.092), (-0.285, 0.094), (-0.300, 0.080), (-0.296, -0.025), (-0.272, -0.028), (-0.235, 0.022), (-0.150, 0.050)], 0.034, tan, bevel=0.008)
    with at(w("sight")): optic(0.0, 0.158)
    with at(T(0.095 + mag[0], 0, 0.034 + mag[1]), w("mag")): magazine(tan)
    if launcher:
        with at(T(0.0, 0, 0.0)): lathe([(0, 0), (0.030, 0), (0.030, 0.20), (0.026, 0.21), (0.022, 0.21), (0.021, 0.1)], launcher, T(0.185, 0, 0.030) @ R(90, "Y"), seg=40, bevel=0.002); side([(0.185, 0.020), (0.225, 0.020), (0.215, -0.030), (0.200, -0.032)], 0.016, launcher, bevel=0.003); [lathe([(0.0305, z), (0.033, z), (0.033, z + 0.008), (0.0305, z + 0.008)], gunm, T(0.185, 0, 0.030) @ R(90, "Y"), seg=40) for z in (0.06, 0.09, 0.12)]
    elif not part: side([(0.285, 0.060), (0.315, 0.060), (0.308, -0.018), (0.290, -0.018)], 0.022, poly, bevel=0.005)

def marksman():
    """A scoped long rifle on its bipod."""
    side([(-0.10, 0.075), (0.20, 0.078), (0.34, 0.070), (0.34, 0.046), (0.05, 0.026), (-0.02, 0.016), (-0.10, 0.030)], 0.040, tan); box((0.28, 0.030, 0.030), (0.04, 0, 0.088), gunm, bevel=0.005); cyl((0.18, 0, 0.088), (0.62, 0, 0.088), 0.011, gunm, r2=0.009, bevel=0.001, seg=28); lathe([(0.009, 0), (0.017, 0), (0.017, 0.05), (0.006, 0.05)], gunm, T(0.62, 0, 0.088) @ R(90, "Y"), seg=28, bevel=0.001)
    side([(-0.035, 0.022), (0.006, 0.024), (-0.015, -0.085), (-0.060, -0.078)], 0.030, tan2, bevel=0.007); side([(-0.10, 0.080), (-0.32, 0.086), (-0.33, -0.045), (-0.295, -0.048), (-0.25, 0.010), (-0.10, 0.030)], 0.036, tan, bevel=0.008); box((0.12, 0.030, 0.024), (-0.21, 0, 0.102), tan2, bevel=0.006); box((0.07, 0.026, 0.06), (0.085, 0, 0.010), gunm, bevel=0.004); cyl((-0.04, -0.015, 0.085), (-0.055, -0.065, 0.060), 0.005, steel, bevel=0.001, seg=16); lathe([(0, -0.011), (0.009, -0.006), (0.009, 0.006), (0, 0.011)], gunm, T(-0.055, -0.068, 0.058), seg=20, smooth=180)
    with at(T(-0.06, 0, 0.150), R(90, "Y")): lathe([(0, 0), (0.021, 0), (0.023, 0.01), (0.023, 0.05), (0.015, 0.07), (0.015, 0.17), (0.028, 0.215), (0.028, 0.265), (0.024, 0.265), (0.023, 0.25)], gunm, seg=40, bevel=0.001); lathe([(0, 0.257), (0.023, 0.250)], glass("obj", (0.55, 0.14, 0.02), film=(0.2, 0.3, 0.9), lit=0.4), seg=40)
    for x in (0.02, 0.08): box((0.016, 0.028, 0.050), (x, 0, 0.122), gunm, bevel=0.003)
    for d in ((0, 1, 0), (0, -1, 0)): lathe([(0, 0), (0.012, 0), (0.012, 0.026), (0, 0.028)], gunm, along((0.05, 0, 0.150), (0.05 + 0, d[1], 0.150 + 0.3)), seg=24)
    for y in (-1, 1): cyl((0.32, 0.012 * y, 0.048), (0.355, 0.075 * y, -0.105), 0.006, gunm, bevel=0.001, seg=16); lathe([(0, -0.008), (0.010, -0.004), (0.010, 0.006), (0, 0.010)], rubber, T(0.356, 0.077 * y, -0.108), seg=20, smooth=180)

def pistol():
    """A service pistol with its light."""
    side([(-0.075, 0.058), (-0.085, 0.048), (-0.078, 0.028), (0.112, 0.028), (0.112, 0.062), (-0.070, 0.064)], 0.026, gunm, bevel=0.004); [box((0.0035, 0.0275, 0.026), (-0.062 + 0.008 * k, 0, 0.046), dark, R(12, "Y"), bevel=0.0005) for k in range(6)]; [box((0.0035, 0.0275, 0.022), (0.072 + 0.008 * k, 0, 0.046), dark, R(12, "Y"), bevel=0.0005) for k in range(4)]
    side([(-0.072, 0.028), (0.104, 0.028), (0.104, 0.012), (0.040, 0.012), (0.012, 0.004), (-0.010, 0.0), (-0.038, -0.092), (-0.086, -0.084), (-0.058, 0.010)], 0.026, tan, bevel=0.005); tube([(0.044, 0, 0.012), (0.046, 0, -0.022), (0.010, 0, -0.026), (-0.004, 0, -0.012)], 0.0035, tan); side([(0.014, 0.010), (0.020, 0.010), (0.018, -0.016), (0.012, -0.018)], 0.006, gunm, bevel=0.001)
    box((0.036, 0.001, 0.014), (0.022, -0.0135, 0.052), steel, bevel=0); lathe([(0.0, 0), (0.0085, 0), (0.0085, 0.006), (0.005, 0.006), (0.005, 0)], steel, T(0.110, 0, 0.047) @ R(90, "Y"), seg=24); box((0.008, 0.005, 0.007), (0.100, 0, 0.067), medic, bevel=0.001); box((0.010, 0.018, 0.008), (-0.064, 0, 0.067), gunm, bevel=0.001)
    side([(-0.037, -0.092), (-0.087, -0.084), (-0.090, -0.094), (-0.039, -0.103)], 0.029, poly, bevel=0.002); [box((0.034, 0.0275, 0.0035), (-0.040 - 0.0045 * k, 0, -0.018 - 0.014 * k), tan2, R(16, "Y"), bevel=0.0005) for k in range(5)]
    box((0.046, 0.022, 0.018), (0.080, 0, 0.002), gunm, bevel=0.004); lathe([(0, 0), (0.0085, 0.0), (0.0085, 0.003)], glow("wl", (1.0, 0.92, 0.75), 1.8), T(0.1035, 0, 0.002) @ R(90, "Y"), seg=24)

def shown(build, size, tilt=0, loc=(0, 0, 0), **v):
    """One piece of kit filling the key."""
    def go():
        with at(T(*loc), R(-tilt, "Y"), Matrix.Scale(size, 4)): build()
        d = dict(az=-76, el=10, dist=6.8, aim=(0, 0, 0), fit=1.10); d.update(v); return d
    return go

# a soldier, from where the joints are (metres; facing +X, +Y is the left side)
STAND = dict(p=(0, 0, .95), c=(0.02, 0, 1.45), h=(0.05, 0, 1.63), e=((.04, .27, 1.16), (.04, -.27, 1.16)), w=((.20, .22, 1.02), (.20, -.22, 1.02)), k=((.04, .11, .50), (.04, -.11, .50)), f=((0, .12, .08), (0, -.12, .08)), look=0)

def limb(a, b, ra, rb, m):
    h = (V(b) - V(a)).length; n = 6
    lathe([(ra * sin(pi / 2 * k / n), -ra * cos(pi / 2 * k / n)) for k in range(n + 1)] + [(rb * cos(pi / 2 * k / n), h + rb * sin(pi / 2 * k / n)) for k in range(n + 1)], m, along(a, b), seg=24, smooth=180)

def frame(o, up):
    z = V(up).normalized(); y = V((0, 1, 0)); x = y.cross(z).normalized(); y = z.cross(x); m = Matrix((x, y, z)).transposed().to_4x4(); m.translation = V(o); return m

def soldier(pose, gun=None, pack=True, m=None):
    """Helmet, plate carrier, pack, kneepads, boots. `gun`: where the rifle's grip is and its pitch."""
    q = dict(STAND); q.update(pose); P, C, H = V(q["p"]), V(q["c"]), V(q["h"]); cl, kit, kit2 = (m, m, m) if m else (cloth, tan, tan2); L = (C - P).length
    with at(frame(P, C - P)):
        with at(Matrix.Diagonal((0.72, 1.0, 1.0, 1))): lathe([(0, -0.10), (0.145, -0.08), (0.165, 0.02), (0.150, 0.12), (0.185, L * 0.62), (0.195, L * 0.86), (0.13, L + 0.03), (0.06, L + 0.08), (0, L + 0.08)], cl, smooth=180)
        box((0.085, 0.29, 0.34), (0.125, 0, L * 0.62), kit, bevel=0.03); box((0.075, 0.29, 0.34), (-0.125, 0, L * 0.62), kit, bevel=0.03); lathe([(0.150, 0.02), (0.172, 0.02), (0.172, 0.075), (0.150, 0.075)], kit2, Matrix.Diagonal((0.80, 1.0, 1.0, 1)), bevel=0.004)
        for y in (-0.092, 0, 0.092): box((0.05, 0.078, 0.14), (0.185, y, L * 0.50), kit2, bevel=0.014)
        box((0.04, 0.12, 0.075), (0.18, 0.06, L * 0.83), kit2, bevel=0.012); [box((0.28, 0.05, 0.03), (0, 0.10 * s, L * 0.98), kit, bevel=0.012) for s in (-1, 1)]; [box((0.10, 0.06, 0.10), (0.02, 0.185 * s, 0.03), kit2, bevel=0.014) for s in (-1, 1)]
        if pack: box((0.17, 0.30, 0.40), (-0.245, 0, L * 0.62), kit2, bevel=0.05); box((0.07, 0.22, 0.17), (-0.345, 0, L * 0.50), kit, bevel=0.03); cyl((-0.22, -0.15, L * 0.62 + 0.25), (-0.22, 0.15, L * 0.62 + 0.25), 0.055, kit); cyl((-0.25, 0.12, L * 0.9), (-0.30, 0.12, L * 0.9 + 0.36), 0.006, dark if not m else m, bevel=0, seg=8)
    with at(T(*H), R(-q["look"], "Y")):
        limb((-0.02, 0, -0.16), (0, 0, -0.04), 0.062, 0.062, cl); lathe([(0, -0.135), (0.065, -0.12), (0.088, -0.04), (0.092, 0.03), (0, 0.08)], m or mat("face", (0.10, 0.095, 0.08), 0, 0.7), smooth=180)
        with at(Matrix.Diagonal((1.14, 1.0, 1.0, 1))): bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=48, v_segments=32, radius=0.128); bmesh.ops.delete(bm, geom=[v for v in bm.verts if v.co.z < (0.02 if v.co.x > 0.03 else -0.045)], context="VERTS"); o = add(bm, kit, smooth=180); md = o.modifiers.new("s", "SOLIDIFY"); md.thickness = 0.014
        if not m: box((0.05, 0.155, 0.055), (0.098, 0, 0.0), glass("gog", (0.30, 0.12, 0.02), film=(0.15, 0.5, 0.4), lit=0.2), bevel=0.018)
        box((0.030, 0.045, 0.050), (0.145, 0, 0.062), dark if not m else m, bevel=0.008); [lathe([(0, 0), (0.045, 0), (0.042, 0.022), (0, 0.028)], dark if not m else m, T(0.0, 0.118 * s, -0.030) @ R(-90 * s, "X"), seg=24) for s in (-1, 1)]; [box((0.12, 0.012, 0.022), (-0.01, 0.126 * s, 0.028), dark if not m else m, bevel=0.003) for s in (-1, 1)]
    with at(frame(P, C - P)): sh = [G[-1] @ V((0.0, s * 0.215, L * 0.90)) for s in (1, -1)]; hp = [G[-1] @ V((0, s * 0.095, -0.02)) for s in (1, -1)]
    inv = G[-1].inverted()
    for i in range(2):
        a, e, w = inv @ sh[i], V(q["e"][i]), V(q["w"][i]); limb(a, e, 0.072, 0.054, cl); limb(e, w, 0.054, 0.040, cl); limb(w, w + (w - e).normalized() * 0.07, 0.046, 0.040, m or tan2); limb(e - (w - e) * 0.05, e + (w - e) * 0.10, 0.062, 0.062, kit)
        h, k, f = inv @ hp[i], V(q["k"][i]), V(q["f"][i]); limb(h, k, 0.102, 0.070, cl); limb(k, f, 0.068, 0.052, cl); fd = (k - f).normalized(); limb(k + fd * 0.03, k - fd * 0.10, 0.076, 0.072, kit); limb(f + fd * 0.12, f, 0.062, 0.060, m or tan2)
        toe = V(q["toe"][i]) if "toe" in q else V((1, 0, 0)); limb(f - fd * 0.02 - toe * 0.03, f - fd * 0.03 + toe * 0.15, 0.054, 0.046, m or tan2)
    if gun:
        with at(T(*gun[0]), R(-gun[1], "Y")): rifle()

READY = dict(e=((.22, .20, 1.17), (.02, -.31, 1.20)), w=((.40, .06, 1.27), (.16, -.12, 1.25)))
def posed(pose, gun, size, loc, over=None, yaw=0, pack=True, **v):
    def build():
        with at(T(*loc), R(yaw, "Z"), Matrix.Scale(size, 4)): soldier(pose, gun, pack)
        d = dict(az=-72, el=10, dist=6.8, aim=(0, 0, 0), fit=1.10); d.update(v)
        if over: d["over"] = over
        return d
    return build
CROUCH = dict(p=(0, 0, .48), c=(.16, 0, .94), h=(.24, 0, 1.12), e=((.40, .18, .68), (.16, -.30, .70)), w=((.58, .05, .80), (.32, -.11, .77)), k=((.36, .13, .46), (.06, -.15, .10)), f=((.32, .13, .08), (-.34, -.15, .09)), toe=((1, 0, 0), (0.3, 0, -0.8)))
PRONE = dict(p=(-.10, 0, .17), c=(.36, 0, .28), h=(.52, 0, .41), e=((.62, .24, .07), (.52, -.26, .07)), w=((.84, .06, .20), (.62, -.10, .20)), k=((-.52, .20, .09), (-.50, -.24, .09)), f=((-.92, .26, .09), (-.88, -.34, .09)), toe=((-.5, .6, 0), (-.5, -.6, 0)), look=0)
WALK = dict(p=(0, 0, .93), c=(.05, 0, 1.43), h=(.10, 0, 1.61), e=((.20, .24, 1.12), (.00, -.31, 1.12)), w=((.40, .08, 1.10), (.16, -.12, 1.04)), k=((.24, .10, .56), (-.06, -.10, .50)), f=((.30, .10, .10), (-.36, -.10, .20)), toe=((1, 0, .2), (.75, 0, -.6)))
LOWR = dict(e=((.16, .24, 1.10), (-.02, -.32, 1.14)), w=((.34, .10, .92), (.10, -.13, 1.04)))
DOWNED = dict(p=(0, 0, .16), c=(-.48, 0, .17), h=(-.68, 0, .20), e=((-.20, .42, .08), (-.62, -.26, .40)), w=((.04, .50, .08), (-.60, -.22, .68)), k=((.40, .16, .34), (.46, -.14, .10)), f=((.60, .18, .08), (.90, -.18, .09)), toe=((.6, 0, .5), (.3, -.2, .8)), look=80)

def hand(curl=(0, 0, 0, 0), thumb=(20, 35), spread=4, cuff=True):
    """A gloved hand, fingers up, palm away from the viewer (back of the hand towards -X... seen from +X)."""
    glove, hard = tan, lambda: mat("knuckle", (0.05, 0.05, 0.052), 0, 0.45, wear=0.4)
    with at(Matrix.Diagonal((0.42, 1.0, 1.0, 1))): lathe([(0, -0.46), (0.25, -0.44), (0.33, -0.20), (0.37, 0.12), (0.35, 0.30), (0.20, 0.37), (0, 0.38)], glove, smooth=180)
    box((0.10, 0.60, 0.15), (0.145, 0, 0.235), hard, bevel=0.045); box((0.05, 0.34, 0.26), (0.15, 0, -0.06), tan2, bevel=0.03)
    for i, c in enumerate(curl):
        y = 0.255 - 0.17 * i; L = (0.27, 0.31, 0.29, 0.23)[i]; r = 0.082 - 0.006 * (i == 3)
        with at(T(0.0, y, 0.30), R(spread * (1.5 - i) * -1, "X")):
            for j, (f, t) in enumerate(((1.0, 0.95), (0.72, 1.12), (0.55, 0.75))):
                G.append(G[-1] @ R(-c * t, "Y")); limb((0, 0, 0), (0, 0, L * f), r * (1 - 0.06 * j), r * (0.95 - 0.07 * j), glove)
                if j < 2: box((0.05, 0.10, L * f * 0.5), (r * 0.72, 0, L * f * 0.5), hard if j == 0 else tan2, bevel=0.018)
                G.append(G[-1] @ T(0, 0, L * f))
            for _ in range(6): G.pop()
    with at(T(0.0, 0.27, -0.20), R(-thumb[0], "X"), R(-thumb[1], "Y")): limb((0, 0, 0), (0, 0.06, 0.26), 0.105, 0.085, glove); limb((0, 0.06, 0.26), (-0.04, 0.04, 0.48), 0.085, 0.070, glove)
    if cuff: lathe([(0.21, -0.44), (0.27, -0.46), (0.28, -0.62), (0.23, -0.64)], tan2, Matrix.Diagonal((0.62, 1, 1, 1)), bevel=0.015); lathe([(0.20, -0.60), (0.22, -1.1), (0.0, -1.1)], cloth, Matrix.Diagonal((0.72, 1, 1, 1)), smooth=180); box((0.06, 0.16, 0.09), (0.17, 0.06, -0.54), dark, bevel=0.015)

def hand_key(over=None, loc=(0, 0, -0.10), size=0.92, yaw=0, tilt=0, v=None, **k):
    def build():
        with at(T(*loc), R(yaw, "Z"), R(tilt, "X"), Matrix.Scale(size, 4)): hand(**k)
        d = dict(az=14, el=6, dist=6.8, aim=(0, 0, 0), fit=1.16); d.update(v or {})
        if over: d["over"] = over
        return d
    return build

def wave():
    for s in (-1, 1): arc2(0.0, 0.06, 0.74, 90 - s * 58, 90 - s * 22, 0.05, cyan); arc2(0, 0.06, 0.60, 90 - s * 56, 90 - s * 30, 0.04, cyan)

def press():
    """A finger on a lit control."""
    with at(T(0.0, -0.30, -0.02), R(0, "Z")):
        with at(T(0.28, 0.62, -0.12), R(66, "X"), Matrix.Scale(0.92, 4)): hand(curl=(0, 78, 82, 84), thumb=(10, 60), spread=1)
    def over():
        for r, w in ((0.10, 0.05), (0.21, 0.04), (0.32, 0.03)): arc2(-0.50, 0.30, r, 0, 360, w, cyan)
    return dict(az=14, el=8, dist=6.8, aim=(0, -0.1, 0), fit=1.22, over=over)

def knife():
    side([(-0.02, 0.10), (0.62, 0.10), (0.80, 0.07), (0.98, -0.06), (0.80, -0.095), (0.30, -0.10), (0.16, -0.075), (-0.02, -0.075)], 0.035, mat("blade", (0.30, 0.31, 0.33), 1.0, 0.24, grime=0.2), bevel=0.012); side([(0.28, -0.07), (0.80, -0.068), (0.95, -0.058), (0.80, -0.094), (0.30, -0.099)], 0.040, chrome, bevel=0.003); side([(0.08, 0.045), (0.56, 0.045), (0.62, 0.030), (0.56, 0.015), (0.08, 0.015)], 0.039, dark, bevel=0.002); [side([(0.06 + 0.055 * k, 0.10), (0.085 + 0.055 * k, 0.125), (0.11 + 0.055 * k, 0.10)], 0.030, gunm, bevel=0.002) for k in range(6)]
    side([(-0.06, 0.17), (-0.01, 0.17), (0.0, -0.17), (-0.05, -0.19)], 0.14, gunm, bevel=0.015); side([(-0.06, 0.080), (-0.50, 0.085), (-0.62, 0.065), (-0.66, -0.06), (-0.60, -0.10), (-0.46, -0.075), (-0.30, -0.095), (-0.16, -0.075), (-0.06, -0.085)], 0.13, tan, bevel=0.035)
    for k in range(6): side([(-0.14 - 0.068 * k, 0.078), (-0.115 - 0.068 * k, 0.078), (-0.115 - 0.068 * k, -0.074), (-0.14 - 0.068 * k, -0.074)], 0.142, tan2, bevel=0.006)
    lathe([(0.018, -0.07), (0.034, -0.07), (0.034, 0.07), (0.018, 0.07)], steel, T(-0.60, 0, -0.01) @ R(90, "X"), seg=24)

def designator():
    """A hand-held field device: sensor, screen, aerial."""
    box((0.62, 0.30, 0.80), (0, 0, 0), tan, bevel=0.06); box((0.50, 0.02, 0.44), (0, -0.155, 0.12), dark, bevel=0.02)
    box((0.44, 0.01, 0.38), (0, -0.168, 0.12), mat("scr", (0.006, 0.05, 0.09), 0, 0.3, emit=0.6), bevel=0.006)
    with at(T(0, -0.178, 0.12), R(90, "X")): arc2(0, 0, 0.13, 0, 360, 0.018, hudg); arc2(0, 0, 0.07, 0, 360, 0.012, hudg); line2((0, 0), (0.10, 0.09), 0.02, hudg); [arc2(x, y, 0.012, 0, 360, 0.02, foe) for x, y in ((0.06, -0.05), (-0.07, 0.04))]; line2((-0.18, 0), (0.18, 0), 0.006, hudg); line2((0, -0.17), (0, 0.17), 0.006, hudg)
    for k in range(3): box((0.11, 0.03, 0.08), (-0.16 + 0.16 * k, -0.16, -0.22), dark if k != 1 else orange_hose, bevel=0.015)
    cyl((0.22, 0, 0.40), (0.22, 0, 0.95), 0.024, dark, r2=0.012); lathe([(0, 0), (0.11, 0), (0.12, 0.04), (0.12, 0.16), (0.10, 0.18), (0.09, 0.15)], gunm, T(-0.14, 0, 0.39), bevel=0.008); lathe([(0, 0.165), (0.09, 0.155)], glass("obj2", (0.55, 0.14, 0.02), film=(0.2, 0.3, 0.9), lit=0.4), T(-0.14, 0, 0.39)); [box((0.05, 0.33, 0.60), (0.32 * s, 0, -0.02), tan2, bevel=0.02) for s in (-1, 1)]

def wrist():
    """The wrist computer and its projected screen."""
    with at(T(0, 0, -0.52), R(78, "Y"), R(0, "Z")):
        lathe([(0, -1.3), (0.25, -1.25), (0.23, -0.2), (0.19, 0.55), (0.17, 0.7), (0, 0.72)], cloth, smooth=180); lathe([(0.255, -0.36), (0.285, -0.34), (0.270, 0.30), (0.235, 0.32)], tan, bevel=0.01); lathe([(0.19, 0.54), (0.225, 0.56), (0.21, 0.72), (0.16, 0.76)], tan2, bevel=0.01)
    with at(T(-0.02, 0, -0.26), R(-12, "Y")): box((0.50, 0.36, 0.09), (0, 0, 0), dark, bevel=0.03); box((0.40, 0.26, 0.02), (0, 0, 0.048), glow("pjl", (0.06, 0.55, 1.0), 1.4), bevel=0.01); [box((0.05, 0.40, 0.06), (0.27 * s, 0, -0.01), steel, bevel=0.012) for s in (-1, 1)]
    with at(T(0.02, 0, 0.34), R(-74, "Z") @ R(0, "X"), R(90, "Z") @ R(90, "X")):
        plate([(-0.66, -0.36), (0.66, -0.36), (0.66, 0.36), (-0.66, 0.36)], 0.006, glow("holo", (0.02, 0.28, 0.75), 0.5, edge=(0.34, 0.34)), bevel=0); b = cyan
        for p, q in (((-0.66, -0.36), (0.66, -0.36)), ((0.66, -0.36), (0.66, 0.36)), ((0.66, 0.36), (-0.66, 0.36)), ((-0.66, 0.36), (-0.66, -0.36))): line2(p, q, 0.022, b)
        arc2(-0.36, 0.02, 0.19, 0, 360, 0.025, b); arc2(-0.36, 0.02, 0.10, 0, 250, 0.05, amber); [line2((0.0, 0.19 - 0.14 * k), (0.52 - 0.12 * (k % 2), 0.19 - 0.14 * k), 0.045, b) for k in range(4)]
    with at(T(0, 0, -0.22)): lathe([(0.12, 0), (0.52, 0.26)], glow("pjray", (0.05, 0.45, 1.0), 0.5, fade=(0, 0.3)), smooth=180)
    return dict(az=-74, el=12, dist=6.8, aim=(0, 0, 0), fit=1.10)

def backpack():
    box((0.72, 0.62, 1.16), (0, 0, -0.02), tan, bevel=0.14); box((0.76, 0.66, 0.26), (0, 0, 0.50), tan2, bevel=0.11); box((0.52, 0.16, 0.42), (0, -0.36, -0.26), tan2, bevel=0.06); box((0.50, 0.04, 0.10), (0, -0.44, -0.11), tan, bevel=0.02)
    for s in (-1, 1): box((0.17, 0.40, 0.50), (0.44 * s, -0.02, -0.28), tan2, bevel=0.06); box((0.05, 0.03, 0.92), (0.21 * s, -0.325, 0.06), dark, bevel=0.008); box((0.09, 0.04, 0.06), (0.21 * s, -0.345, 0.20), gunm, bevel=0.01)
    for k in range(4): box((0.56, 0.02, 0.035), (0, -0.318, 0.06 + 0.075 * k), tan2, bevel=0.004)
    cyl((-0.40, 0, 0.74), (0.40, 0, 0.74), 0.115, cloth, bevel=0.03); [lathe([(0.112, -0.02), (0.124, -0.02), (0.124, 0.02), (0.112, 0.02)], dark, T(0.22 * s, 0, 0.74) @ R(90, "Y")) for s in (-1, 1)]
    with at(T(0.0, -0.445, -0.30), R(90, "X")): nato(0.20, 0.13, 0.012)
    tube([(-0.12, 0, 0.64), (-0.12, 0, 0.93), (0.12, 0, 0.93), (0.12, 0, 0.64)], 0.022, dark)

def nato(w, h, t, m=None, fill=True):
    """The friendly infantry marker: a blue frame with crossed lines (APP-6)."""
    m = m or cyan
    if fill: plate([(-w, -h), (w, -h), (w, h), (-w, h)], 0.008, mat("natob", (0.02, 0.10, 0.20), 0, 0.5, emit=0.3), bevel=0)
    for a, b in (((-w, -h), (w, -h)), ((w, -h), (w, h)), ((w, h), (-w, h)), ((-w, h), (-w, -h)), ((-w, -h), (w, h)), ((-w, h), (w, -h))): line2(a, b, t * 1.6, m)

def torch():
    with at(T(-0.22, 0, 0.06), R(90, "Y"), R(0, "X")):
        lathe([(0, -0.62), (0.12, -0.62), (0.14, -0.58), (0.14, -0.48), (0.125, -0.44), (0.125, 0.10), (0.20, 0.26), (0.21, 0.30), (0.21, 0.44), (0.19, 0.46), (0.17, 0.42)], gunm, bevel=0.006); [lathe([(0.126, -0.38 + 0.05 * k), (0.136, -0.375 + 0.05 * k), (0.126, -0.35 + 0.05 * k)], dark) for k in range(9)]; [box((0.03, 0.05, 0.10), (0.212 * cos(a), 0.212 * sin(a), 0.36), gunm, R(math.degrees(a), "Z"), bevel=0.008) for a in [2 * pi * k / 10 for k in range(10)]]
        lathe([(0, 0.36), (0.10, 0.38), (0.175, 0.42)], glow("tl", (1.0, 0.88, 0.62), 3.0), smooth=180); lathe([(0, -0.64), (0.07, -0.64), (0.07, -0.60)], orange_hose, bevel=0.004)
        with at(T(0, 0, 0.42)): lathe([(0.17, 0), (0.58, 1.15)], glow("tb", (1.0, 0.82, 0.50), 1.1, fade=(0, 1.15)), smooth=180); bulb((0, 0, 0.1), (1, 0.85, 0.6), 14)
    box((0.30, 0.10, 0.05), (-0.36, 0, 0.20), gunm, bevel=0.012)
    return dict(az=-64, el=12, dist=6.8, aim=(0.10, 0, 0), fit=1.10)

def combat_helmet():
    """A high-cut helmet with rails and the night-vision mount."""
    with at(T(-0.04, 0, 0.0), Matrix.Scale(1.0, 4)):
        bm = bmesh.new(); bmesh.ops.create_uvsphere(bm, u_segments=96, v_segments=64, radius=0.80)
        for v in bm.verts: v.co.x *= 1.13; v.co.y *= 0.90
        bmesh.ops.delete(bm, geom=[v for v in bm.verts if v.co.z < (-0.04 if v.co.x > 0.42 else 0.06 if v.co.x > -0.34 else -0.34)], context="VERTS"); o = add(bm, tan, smooth=180); md = o.modifiers.new("s", "SOLIDIFY"); md.thickness = 0.06
        for s in (-1, 1):
            plate([(-0.50, 0.02), (0.46, 0.02), (0.46, 0.13), (0.20, 0.20), (-0.40, 0.20), (-0.50, 0.12)], 0.05, dark, T(0, 0.725 * s, 0.06) @ R(90, "X"), bevel=0.012); [box((0.05, 0.02, 0.09), (-0.34 + 0.13 * k, 0.755 * s, 0.17), gunm, bevel=0.004) for k in range(6)]
            lathe([(0, 0), (0.24, 0), (0.26, 0.05), (0.24, 0.15), (0.15, 0.20), (0, 0.21)], poly, T(-0.06, 0.60 * s, -0.22) @ R(-90 * s, "X"), bevel=0.01); tube([(0.30, 0.66 * s, 0.02), (0.22, 0.52 * s, -0.40), (0.20, 0.10 * s, -0.66)], 0.026, tan2); tube([(-0.60, 0.50 * s, -0.10), (-0.16, 0.52 * s, -0.48), (0.18, 0.12 * s, -0.66)], 0.026, tan2)
        box((0.10, 0.26, 0.30), (0.80, 0, 0.26), dark, R(-22, "Y"), bevel=0.025); box((0.14, 0.14, 0.12), (0.89, 0, 0.30), gunm, R(-22, "Y"), bevel=0.02); box((0.34, 0.20, 0.02), (0.06, 0, 0.815), tan2, bevel=0.005); [box((0.02, 0.36, 0.14), (-0.83 + 0.02 * k, 0, 0.30), tan2, R(20, "Y"), bevel=0.006) for k in range(1)]; box((0.10, 0.20, 0.06), (0.20, 0, -0.67), tan2, bevel=0.02)

def helmet_fit():
    combat_helmet(); return dict(az=-42, el=10, dist=6.8, aim=(0, 0, 0.06), fit=1.12)

def visor():
    """Ballistic goggles being wiped clean."""
    with at(R(0, "Z")):
        bm = bmesh.new(); arc = [rad(a) for a in range(-74, 75, 4)]; hi = [0.40 - 0.10 * abs(sin(a)) ** 3 for a in arc]; lo = [-0.40 + 0.10 * abs(sin(a)) ** 2 + 0.20 * max(0, 1 - abs(a) / 0.28) for a in arc]
        col = [(0.62 * cos(a), 0.98 * sin(a)) for a in arc]; A = [bm.verts.new((x, y, z)) for (x, y), z in zip(col, hi)]; B = [bm.verts.new((x, y, z)) for (x, y), z in zip(col, lo)]; [bm.faces.new((A[k], A[k + 1], B[k + 1], B[k])) for k in range(len(A) - 1)]
        o = add(bm, glass("lensv", (0.45, 0.16, 0.02), film=(0.10, 0.45, 0.40), lit=0.22), smooth=180); md = o.modifiers.new("s", "SOLIDIFY"); md.thickness = 0.03
        rim = [(x * 1.02, y * 1.02, z) for (x, y), z in zip(col, hi)] + [(x * 1.02, y * 1.02, z) for (x, y), z in list(zip(col, lo))[::-1]]; tube(rim + rim[:2], 0.062, tan, res=4)
        for s in (-1, 1): box((0.36, 0.05, 0.28), (0.04, 0.98 * s, 0.0), tan2, bevel=0.015)
    def over():
        arc2(0.0, -0.62, 0.98, 62, 118, 0.045, cyan); arc2(0.0, -0.62, 0.80, 66, 114, 0.03, cyan)
        a = 60; x, y = 0.98 * cos(rad(a)), -0.62 + 0.98 * sin(rad(a)); plate([(x + 0.15 * cos(rad(a - 90)), y + 0.15 * sin(rad(a - 90))), (x + 0.12 * cos(rad(a + 20)), y + 0.12 * sin(rad(a + 20))), (x + 0.12 * cos(rad(a + 200)), y + 0.12 * sin(rad(a + 200)))], 0.02, cyan, bevel=0)
    return dict(az=12, el=6, dist=6.8, aim=(0, 0, 0.04), fit=1.16, over=over)

def menu_wheel():
    """The quick menu: a ring of choices round the soldier."""
    with at(T(0, 0, -0.56), R(0, "Z"), Matrix.Scale(0.62, 4)): soldier(dict(READY), ((.16, -.12, 1.25), 2))
    def over():
        for k in range(6):
            a = 90 + 60 * k; m = cyan if k != 5 else amber
            p = lambda r, t: (r * cos(rad(t)), 0.03 + r * sin(rad(t))); plate([p(0.74, a - 26 + 4 * j) for j in range(14)] + [p(0.56, a + 26 - 4 * j) for j in range(14)], 0.02, m if k == 5 else mat("seg", (0.015, 0.10, 0.17), 0, 0.5, emit=0.9), bevel=0.004); arc2(0, 0.03, 0.76, a - 26, a + 26, 0.022, m)
    return dict(az=-40, el=8, dist=6.8, aim=(0, 0, 0), fit=1.46, over=over)

def third_person():
    """The camera behind and above the soldier."""
    with at(T(0.16, 0, -0.92), Matrix.Scale(0.98, 4)): soldier(dict(READY), ((.16, -.12, 1.25), 2))
    def over(): bracket(0, 0.03, 1.40, 1.44, cyan, 0.05, 0.22); arc2(0.60, 0.62, 0.035, 0, 360, 0.07, foe)
    return dict(az=158, el=16, dist=6.8, aim=(0, 0, -0.04), fit=1.12, over=over)

def recall():
    """The ship called to where you stand."""
    with at(T(-0.10, 0.1, 0.42), R(18, "Z"), R(8, "Y"), Matrix.Scale(0.66, 4)): jet()
    with at(T(0.40, -0.2, -0.80), Matrix.Scale(0.46, 4)): soldier(dict(e=((.04, .27, 1.16), (.10, -.34, 1.60)), w=((.20, .22, 1.02), (.16, -.34, 1.92))), None)
    def over():
        for r in (0.14, 0.26): arc2(0.36, 0.10, r, 100, 175, 0.035, cyan)
        with at(T(-0.36, -0.26, 0)): arrow(0, 0, -1, 0.52)
    return dict(az=-66, el=12, dist=6.8, aim=(0, 0, 0), fit=1.08, over=over)

def marker():
    """A unit marker struck off the map."""
    with at(T(0, 0, -0.74)): lathe([(0, -0.03), (0.78, -0.03), (0.78, 0.0), (0, 0.0)], mat("ground", (0.10, 0.085, 0.065), 0, 0.85, bump=0.5), bevel=0.01); [lathe([(r, 0.002), (r + 0.02, 0.006), (r + 0.04, 0.002)], cyan) for r in (0.25, 0.50)]
    cyl((0, 0, -0.74), (0, 0, 0.0), 0.028, steel)
    with at(T(0, 0, 0.26), R(90, "Z"), R(90, "X")): nato(0.66, 0.44, 0.034)
    def over(): line2((-0.66, -0.36), (0.66, 0.66), 0.10, foe)
    return dict(az=12, el=14, dist=6.8, aim=(0, 0, -0.02), fit=1.10, over=over)

def selector():
    """The fire selector: safe, single, automatic."""
    with at(R(90, "Z"), R(90, "X")):
        box((2.1, 1.9, 0.16), (0, 0, -0.08), gunm, bevel=0.05); box((2.1, 0.10, 0.05), (0, 0.80, 0.02), dark, bevel=0.01)
        for a, t, m in ((155, "SAFE", paintw), (90, "SEMI", paintw), (25, "AUTO", foe)): letters(t, (0.72 * cos(rad(a)), 0.60 * sin(rad(a)) + 0.02, 0.005), 0.25, m); arc2(0.45 * cos(rad(a)), -0.10 + 0.45 * sin(rad(a)), 0.025, 0, 360, 0.045, m)
        with at(T(0, -0.12, 0)):
            lathe([(0, 0), (0.27, 0), (0.27, 0.07), (0.23, 0.11), (0, 0.11)], steel, bevel=0.01)
            with at(R(90, "Z")): plate([(-0.14, -0.11), (0.34, -0.085), (0.44, 0), (0.34, 0.085), (-0.14, 0.11)], 0.12, dark, T(0, 0, 0.16), bevel=0.03); [box((0.02, 0.15, 0.02), (0.20 + 0.05 * k, 0, 0.225), steel, bevel=0.004) for k in range(4)]; box((0.10, 0.03, 0.01), (0.08, 0, 0.222), paintw, bevel=0)
        lathe([(0, 0), (0.07, 0), (0.07, 0.03), (0, 0.04)], steel, T(0.80, -0.62, 0), seg=32, bevel=0.006); lathe([(0, 0), (0.07, 0), (0.07, 0.03), (0, 0.04)], steel, T(-0.80, -0.62, 0), seg=32, bevel=0.006)
    return dict(az=12, el=10, dist=6.8, aim=(0, 0, 0.06), fit=1.06)

def holstered():
    """Pistol going home."""
    with at(T(0.02, 0, 0.18), R(64, "Y"), Matrix.Scale(5.6, 4)): pistol()
    with at(T(0.16, 0.02, -0.32), R(-26, "Y")): box((0.66, 0.30, 0.98), (-0.0, 0, 0), poly, bevel=0.08); box((0.58, 0.34, 0.10), (0, 0, 0.30), tan2, bevel=0.02); box((0.12, 0.10, 0.52), (-0.34, -0.10, 0.16), dark, bevel=0.03); [lathe([(0, 0), (0.035, 0), (0.035, 0.015), (0, 0.02)], steel, T(0.18 * s, -0.152, z) @ R(90, "X"), seg=20) for s in (-1, 1) for z in (-0.32, 0.12)]
    return dict(az=-78, el=10, dist=6.8, aim=(-0.02, 0, 0.02), fit=1.12, over=lambda: arrow(0.72, 0.18, -1, 0.60))

def reload():
    with at(T(-0.16, 0, 0.16), R(-8, "Y"), Matrix.Scale(2.55, 4)): rifle(mag=(0.035, -0.135))
    return dict(az=-78, el=8, dist=6.8, aim=(0, 0, 0.02), fit=1.10, over=lambda: arrow(0.52, -0.40, 1, 0.50))

def apart():
    """The rifle in its parts."""
    with at(T(-0.14, 0, 0.0), R(-8, "Y"), Matrix.Scale(2.3, 4)): rifle(part=dict(front=(0.045, 0, 0.0), barrel=(0.09, 0, 0.0), stock=(-0.055, 0, 0), sight=(0.02, 0, 0.085), mag=(0.03, 0, -0.085)))
    def over():
        for a, b in (((-0.22, 0.28), (-0.22, 0.38)), ((0.06, -0.24), (0.06, -0.32))): line2(a, b, 0.022, cyan)
        bracket(0.0, 0.03, 1.80, 1.30, cyan, 0.035, 0.14)
    return dict(az=-78, el=8, dist=6.8, aim=(0.06, 0, 0.02), fit=1.18, over=over)

def zero(up):
    """The sight's range setting, up or down."""
    def build():
        with at(R(90, "Z"), R(90, "X")):
            lathe([(0.82, -0.2), (0.82, 0.10), (0.88, 0.18), (0.97, 0.19), (1.02, 0.13), (1.03, -0.2)], tan, smooth=60); lathe([(0, 0), (0.83, 0)], glow("day", (0.10, 0.16, 0.20), 0.6)); m = lit("ret", (1.0, 0.05, 0.02), 1.0); b = mat("blk", (0.004, 0.004, 0.004), 0, 1)
            with at(T(0, 0, 0.03)):
                line2((-0.80, 0.20), (-0.14, 0.20), 0.035, b); line2((0.14, 0.20), (0.80, 0.20), 0.035, b); line2((0, 0.80), (0, 0.36), 0.035, b); plate([(0, 0.21), (0.07, 0.10), (0.03, 0.10), (0, 0.15), (-0.03, 0.10), (-0.07, 0.10)], 0.02, m, bevel=0); line2((0, 0.06), (0, -0.76), 0.018, b)
                for k, t in enumerate("468"): y = -0.10 - 0.22 * k; w = 0.20 - 0.04 * k; line2((-w, y), (w, y), 0.026, m if (k == 2) == up and (k == 0) != up else b); letters(t, (w + 0.11, y, 0), 0.19, m if (k == 2) == up and (k == 0) != up else b)
        return dict(az=7, el=5, dist=6.8, aim=(0.05, 0, 0), fit=1.30, shift=0.20, over=lambda: arrow(0.76, 0.05, 1 if up else -1, 0.62))
    return build

def repool():
    """Loose rounds gathered into full magazines."""
    for k, x in enumerate((-0.42, 0.0, 0.42)):
        with at(T(x - 0.05, 0, 0.34 - 0.02 * k), Matrix.Scale(4.3, 4)):
            magazine(tan)
            cyl((-0.016, 0, 0.004), (0.016, 0, 0.004), 0.0075, brass, bevel=0.0005, seg=16); lathe([(0.0075, 0), (0.006, 0.006), (0, 0.016)], mat("copper", (0.78, 0.33, 0.14), 1.0, 0.28), T(0.016, 0, 0.004) @ R(90, "Y"), seg=16, smooth=180)
    return dict(az=-80, el=12, dist=6.8, aim=(0.0, 0, 0.0), fit=1.44, over=lambda: turn_back(0, 0.03, 0.70))

def swap(way):
    def build():
        with at(T(-0.10, 0.2, -0.06), R(-10, "Y"), Matrix.Scale(2.3, 4)): rifle()
        with at(T(-0.36 if way < 0 else 0.30, -0.5, -0.52), R(-10, "Y"), Matrix.Scale(2.6, 4)): pistol()
        return dict(az=-78, el=8, dist=6.8, aim=(0, 0, 0.0), fit=1.16, over=(lambda: chevrons(0.46, 0.56)) if way > 0 else (lambda: chevrons_left(-0.46, 0.56)))
    return build

def inspect():
    with at(T(-0.06, 0, -0.02), R(-16, "Y"), R(-22, "Z"), Matrix.Scale(2.4, 4)): rifle()
    def over():
        for s in (-1, 1): arc2(0, 0.03, 0.72, 90 + s * 90 - 34, 90 + s * 90 + 34, 0.05, cyan); a = 90 + s * 90 + 40; x, y = 0.72 * cos(rad(a)), 0.03 + 0.72 * sin(rad(a)); plate([(x + 0.13 * cos(rad(a + 90)), y + 0.13 * sin(rad(a + 90))), (x + 0.12 * cos(rad(a + 200)), y + 0.12 * sin(rad(a + 200))), (x + 0.12 * cos(rad(a - 20)), y + 0.12 * sin(rad(a - 20)))], 0.02, cyan, bevel=0)
    return dict(az=-76, el=10, dist=6.8, aim=(0, 0, 0), fit=1.30, over=over)

def dropped():
    with at(T(-0.12, 0, 0.18), R(38, "Y"), R(20, "X"), Matrix.Scale(2.2, 4)): rifle()
    with at(T(-0.08, 0, -0.80)): lathe([(0, -0.02), (0.80, -0.02), (0.80, 0), (0, 0)], mat("ground", (0.10, 0.085, 0.065), 0, 0.85, bump=0.5), bevel=0.01)
    return dict(az=-74, el=14, dist=6.8, aim=(0, 0, -0.06), fit=1.12, over=lambda: arrow(0.70, 0.12, -1, 0.66))

def grenade():
    body = lambda: mat("frag", (0.13, 0.16, 0.08), 0, 0.5, wear=0.5)
    with at(T(-0.04, 0, -0.18), R(8, "Y")):
        lathe([(0, -0.58), (0.20, -0.56), (0.42, -0.40), (0.54, -0.14), (0.55, 0.06), (0.46, 0.30), (0.26, 0.46), (0.18, 0.48), (0.18, 0.54), (0, 0.54)], body, smooth=60); [lathe([(r - 0.004, z - 0.012), (r + 0.010, z), (r - 0.004, z + 0.012)], body) for r, z in ((0.552, -0.04), (0.50, 0.22), (0.46, -0.34))]; lathe([(0.532, 0.10), (0.540, 0.10), (0.528, 0.15), (0.520, 0.15)], yellow)
        lathe([(0, 0.54), (0.17, 0.54), (0.17, 0.68), (0.13, 0.74), (0, 0.76)], steel, bevel=0.01); side([(-0.12, 0.70), (0.10, 0.80), (0.24, 0.78), (0.60, 0.36), (0.68, -0.06), (0.63, -0.07), (0.54, 0.32), (0.22, 0.70), (0.10, 0.72), (-0.10, 0.63)], 0.14, gunm, bevel=0.012)
        cyl((-0.06, -0.22, 0.62), (-0.06, 0.20, 0.62), 0.020, steel); lathe([(0.17, -0.016), (0.205, -0.016), (0.205, 0.016), (0.17, 0.016), (0.17, -0.016)], steel, T(-0.22, -0.26, 0.56) @ R(82, "X") @ R(0, "Y"), smooth=180)

def supplies():
    """Injector, ration and water."""
    with at(T(0.36, -0.2, 0.0), R(16, "Y")):
        lathe([(0, -0.66), (0.10, -0.66), (0.12, -0.60), (0.12, 0.20), (0.10, 0.26), (0.10, 0.46), (0.07, 0.50), (0, 0.50)], white, bevel=0.01); lathe([(0.122, -0.36), (0.126, -0.36), (0.126, 0.06), (0.122, 0.06)], medic); lathe([(0, 0.50), (0.06, 0.50), (0.06, 0.60), (0, 0.61)], orange_hose, bevel=0.006); lathe([(0, -0.80), (0.012, -0.78), (0.012, -0.66)], steel)
    with at(T(-0.36, 0.10, -0.12)):
        lathe([(0, -0.56), (0.32, -0.56), (0.35, -0.50), (0.35, 0.26), (0.28, 0.40), (0.14, 0.46), (0.14, 0.52), (0, 0.52)], tan, Matrix.Diagonal((1, 0.62, 1, 1)), bevel=0.02); lathe([(0, 0.52), (0.165, 0.52), (0.165, 0.68), (0.14, 0.71), (0, 0.72)], dark, bevel=0.012); box((0.72, 0.46, 0.07), (0, 0, 0.06), tan2, bevel=0.015); tube([(-0.10, -0.2, 0.46), (-0.28, -0.2, 0.60), (-0.16, -0.1, 0.72), (0, 0, 0.73)], 0.018, dark)
    with at(T(0.04, -0.46, -0.50), R(-8, "Y"), R(10, "Z")): box((0.62, 0.10, 0.36), (0, 0, 0), tan2, bevel=0.03); box((0.64, 0.06, 0.03), (0, 0, 0.17), tan, bevel=0.008); letters("RATION", (0, -0.055, 0.0), 0.15, paintw, R(90, "X"), depth=0.002)
    return dict(az=-84, el=10, dist=6.8, aim=(0, 0, -0.04), fit=1.06)

def rescue():
    """Man down: marker smoke and a call for help."""
    with at(T(0.0, 0, -0.62), Matrix.Scale(0.92, 4)): soldier(DOWNED, None, pack=False)
    rnd = random.Random(8)
    with at(T(0.86, 0.35, -0.60)):
        cyl((0, 0, 0), (0, 0, 0.22), 0.06, gunm)
        for k in range(26): t = k / 25; lathe([(0, -1), (0.7, -0.6), (1, 0), (0.7, 0.6), (0, 1)], glow("smk%d" % (k % 3), (0.05, 0.50 + 0.1 * (k % 3), 0.16), 0.55, edge=(0.55, 0.0)), T(-0.30 * t + rnd.gauss(0, 0.07 + 0.08 * t), rnd.gauss(0, 0.08), 0.26 + 1.15 * t) @ Matrix.Scale(0.10 + 0.17 * t, 4), seg=20, smooth=180)
    def over():
        with at(T(-0.48, 0.46, 0)): plate([(-0.07, 0.20), (0.07, 0.20), (0.07, 0.07), (0.20, 0.07), (0.20, -0.07), (0.07, -0.07), (0.07, -0.20), (-0.07, -0.20), (-0.07, -0.07), (-0.20, -0.07), (-0.20, 0.07), (-0.07, 0.07)], 0.04, medic, bevel=0.01); arc2(0, 0, 0.32, 0, 360, 0.04, medic)
    return dict(az=-66, el=16, dist=6.8, aim=(0.04, 0, -0.02), fit=1.10, over=over)

def paces():
    for k in range(3): line2((-0.66 + 0.16 * k, -0.62), (-0.56 + 0.16 * k, -0.62), 0.04, cyan)
    plate([(-0.14, -0.54), (0.02, -0.62), (-0.14, -0.70)], 0.02, cyan, bevel=0)

# ---------------------------------------------------------------- game actions (5.0): quantum, operator modes, scanning, loading, head tracking
QT = (0.30, 0.58, 1.0)

def curved(x, y, r, a0, a1, m=cyan, w=0.055):
    """An arc with its head at a1: a turn one way or the other."""
    arc2(x, y, r, a0, a1, w, m); d = 1 if a1 > a0 else -1; e = rad(a1); t = V((-sin(e) * d, cos(e) * d, 0))
    c = V((x + r * cos(e), y + r * sin(e), 0)); n = V((cos(e), sin(e), 0)); h = 0.16
    plate([tuple((c + n * h * 0.75)[:2]), tuple((c - n * h * 0.75)[:2]), tuple((c + t * h * 1.2)[:2])], 0.04, m, bevel=0.006)

def qt_housing(lit):
    """The quantum drive along X: housing, three field coils, the emitter at the front."""
    with at(R(90, "Y")):
        lathe([(0, -0.98), (0.26, -0.98), (0.34, -0.90), (0.34, -0.62), (0.28, -0.56), (0.28, 0.52), (0.34, 0.58), (0.34, 0.80), (0.24, 0.92), (0, 0.94)], ghost, bevel=0.012)
        bolts(16, 0.31, 0.80, 0.018); bolts(16, 0.31, -0.905, 0.018)
        for k, z in enumerate((-0.38, -0.08, 0.22)):
            lathe([(0.28, z - 0.07), (0.50, z - 0.055), (0.55, z), (0.50, z + 0.055), (0.28, z + 0.07)], dark, bevel=0.008)
            lathe([(0.50, z - 0.040), (0.565, z - 0.034), (0.565, z + 0.034), (0.50, z + 0.040)], glow("coil%d" % k, QT, 3.4 if lit else 0.35), smooth=180)
            for j in range(10):
                with at(R(36 * j, "Z")): box((0.05, 0.03, 0.10), (0.53, 0, z), steel, bevel=0.006)
        lathe([(0, 0.95), (0.16, 0.945), (0.22, 0.92)], glow("qlens", (0.60, 0.82, 1.0), 2.8 if lit else 0.6), smooth=180)
        lathe([(0.20, 0.90), (0.25, 0.93), (0.25, 0.97), (0.20, 0.97)], steel)
        for s in (-1, 1): tube([(0.30 * s, 0.10, -0.70), (0.44 * s, 0.22, -0.45), (0.40 * s, 0.20, -0.18)], 0.026, orange_hose)
        box((0.20, 0.40, 0.30), (0, -0.33, -0.70), dark, bevel=0.03); box((0.04, 0.30, 0.06), (0, -0.44, -0.62), yellow, bevel=0.005)
    if lit: bulb((1.15, 0, 0), (0.4, 0.65, 1.0), 30, 0.3)

def qdrive():
    """Quantum drive engaged: the coils lit and space drawn out ahead of it."""
    with at(T(-0.42, 0, -0.04), Matrix.Scale(0.80, 4)): qt_housing(True)
    with at(T(0.36, 0, -0.04), R(90, "Y")):
        for k in range(3): lathe([(r := 0.22 + 0.13 * k, -0.016), (r + 0.022, 0), (r, 0.016), (r - 0.022, 0), (r, -0.016)], glow("qring%d" % k, QT, 2.6 - 0.5 * k), T(0, 0, 0.10 + 0.20 * k), smooth=180)
        lathe([(0.14, 0), (0.50, 0.62)], glow("qcone", QT, 0.8, fade=(0, 0.7)), smooth=180)
    for y, z, x, L in ((-0.80, 0.42, 0.75, 0.42), (0.85, -0.30, 0.85, 0.36), (-0.62, -0.50, 0.95, 0.30), (0.62, 0.52, 0.80, 0.40), (0.0, 0.74, 0.70, 0.34), (0.15, -0.74, 0.75, 0.36)): cyl((x, y, z), (x + L, y * 1.10, z * 1.10), 0.013, glow("qstreak", (0.55, 0.78, 1.0), 1.4), bevel=0)
    return dict(az=-58, el=16, dist=6.6, aim=(0.08, 0, 0.0), fit=1.16)

def quantum_mode():
    """The quantum drive, ready: the operator mode it's used from."""
    with at(Matrix.Scale(1.0, 4)): qt_housing(False)
    return dict(az=-58, el=16, dist=6.6, aim=(0.0, 0, 0.0), fit=1.10)

def flight_mode():
    flying(150, 18, 4, 1.0)
    return dict(az=-74, el=22, dist=6.8, aim=(0, 0, 0.04), fit=1.12)

def refuel():
    """Probe and drogue: the hose's basket, and the probe meeting it, fuel flowing."""
    with at(T(-0.66, 0, 0.14), R(90, "Y"), R(-6, "X")):
        lathe([(0, -0.30), (0.12, -0.30), (0.16, -0.20), (0.16, 0.02), (0.12, 0.08), (0, 0.08)], ghost, bevel=0.01); lathe([(0.162, -0.16), (0.168, -0.16), (0.168, -0.10), (0.162, -0.10)], yellow)
        petals(16, 0.15, 0.62, 0.62, mat("drogue", (0.10, 0.11, 0.12), 0.2, 0.5, wear=0.5), z=0.06, gap=0.16, thick=0.018, bulge=0.02)
        lathe([(0.60, 0.66), (0.66, 0.68), (0.66, 0.74), (0.60, 0.72)], mat("rimw", (0.80, 0.80, 0.78), 0, 0.4), bevel=0.004)
        tube([(0, 0, -0.28), (0, 0.02, -0.70), (0.06, 0.20, -1.20), (0.10, 0.50, -1.70)], 0.06, rubber)
    with at(T(1.08, 0.02, 0.10), R(-90, "Y"), R(4, "X")):
        lathe([(0, -0.10), (0.075, -0.10), (0.075, 0.70), (0.10, 0.74), (0.10, 0.84), (0.05, 0.92), (0, 0.93)], chrome, bevel=0.004)
        lathe([(0.15, -0.10), (0.15, -0.40), (0.0, -0.42)], ghost, bevel=0.01)
        lathe([(0, 0.90), (0.06, 0.88), (0.10, 0.82)], glow("fuelflow", (0.25, 0.75, 1.0), 2.4), smooth=180)
    bulb((0.2, 0.2, -0.05), (0.3, 0.7, 1.0), 14)
    return dict(az=-62, el=14, dist=6.8, aim=(-0.06, 0, -0.04), fit=1.36)

def mode_knob(way):
    """The operator mode selector turned one step: its lamps, the next one lit."""
    def build():
        with at(R(90, "Z"), R(90, "X")):
            box((1.95, 1.95, 0.12), (0, 0, -0.06), mat("panel", (0.06, 0.065, 0.07), 0, 0.55, wear=0.5), bevel=0.03)
            for x in (-0.85, 0.85):
                for y in (-0.85, 0.85): lathe([(0, 0), (0.06, 0), (0.06, 0.02), (0, 0.03)], steel, T(x, y, 0), seg=32, bevel=0.006)
            lit_at = 2 + way
            for k in range(5):
                a = 150 - 30 * k; on = k == lit_at
                with at(T(0.64 * cos(rad(a)), -0.14 + 0.64 * sin(rad(a)), 0)):
                    lathe([(0.09, 0), (0.11, 0), (0.11, 0.04), (0.09, 0.05)], steel, bevel=0.004); lathe([(0, 0.06), (0.09, 0.045)], glow("mlamp%d" % k, (0.02, 0.62, 1.0), 2.4) if on else mat("mlampoff", (0.02, 0.05, 0.07), 0, 0.3), smooth=180)
            with at(T(0, -0.14, 0)):
                lathe([(0, 0), (0.42, 0), (0.42, 0.05), (0.38, 0.08), (0, 0.08)], steel, bevel=0.01)
                for k in range(24): box((0.05, 0.05, 0.22), (0.335 * cos(2 * pi * k / 24), 0.335 * sin(2 * pi * k / 24), 0.19), dark, R(360 * k / 24, "Z"), bevel=0.012)
                lathe([(0, 0.06), (0.33, 0.06), (0.33, 0.32), (0.29, 0.36), (0, 0.36)], dark, bevel=0.01)
                with at(R(90 - 30 * way, "Z")): box((0.70, 0.15, 0.18), (0.08, 0, 0.42), dark, bevel=0.04); box((0.30, 0.04, 0.012), (0.24, 0, 0.515), paintw, bevel=0.0)
        def over():
            curved(0.0, -0.18, 0.86, 90 + 34 * way, 90 - 34 * way)   # clockwise: the next mode
        return dict(az=22, el=22, dist=6.8, aim=(0.1, 0, 0.0), fit=1.20, over=over)
    return build

def gsafe():
    """The G meter held short of the red: the G-force safety."""
    v = gauge(("-4", "0", "4", "8", "12"), 0.70, 0.80, "G")(); v["fit"] = 1.30; v["shift"] = 0.10
    v["over"] = lambda: padlock(0.66, 0.56, 0.62, amber); return v

def loading_area():
    """A cargo pad, marked and lit, a container waiting on it; the call going out."""
    with at(T(0, 0, -0.60)):
        box((2.10, 2.10, 0.08), (0, 0, -0.04), mat("padm", (0.07, 0.075, 0.08), 0.2, 0.6, wear=0.5), bevel=0.02)
        for x, y, w, h in ((0, 0.92, 1.90, 0.07), (0, -0.92, 1.90, 0.07), (0.92, 0, 0.07, 1.90), (-0.92, 0, 0.07, 1.90)): box((w, h, 0.012), (x, y, 0.006), yellow, bevel=0.0)
        for k in range(8): box((0.20, 0.06, 0.012), (-0.70 + 0.20 * k, -0.70 + 0.20 * k, 0.006), yellow, R(45, "Z"), bevel=0.0)
        for x in (-1, 1):
            for y in (-1, 1): lathe([(0, 0), (0.05, 0), (0.045, 0.05), (0, 0.06)], glow("padl", (1.0, 0.62, 0.20), 2.2), T(1.0 * x, 1.0 * y, 0.0), seg=16, smooth=180)
        with at(T(0.0, 0.0, 0.42), R(22, "Z")): crate(0.80)
    bulb((0.6, -0.8, 0.4), (1.0, 0.7, 0.4), 10)
    def over():
        for r in (0.18, 0.31): arc2(0.48, 0.42, r, 20, 110, 0.05, cyan)
    return dict(az=-60, el=30, dist=6.8, aim=(0, 0, -0.04), fit=1.16, over=over)

def turret_n(n):
    def build():
        v = gun_turret(yaw=-20)(); v["fit"] *= 1.16; v["aim"] = (0.16, 0, 0.10); v["over"] = lambda: tile(-0.56, 0.48, n, 0.54); return v
    return build

def beam_axis():
    """The salvage beams' spacing turned to the other axis."""
    v = heads(True, True, 0.50)(); v["fit"] = 1.28; v["aim"] = (0, 0, 0.20)
    def over():
        line2((-0.86, 0.58), (-0.36, 0.58), 0.05, cyan); [plate([(x, 0.58), (x - 0.13 * s, 0.67), (x - 0.13 * s, 0.49)], 0.04, cyan, bevel=0.005) for x, s in ((-0.90, -1), (-0.32, 1))]
        line2((0.62, 0.30), (0.62, 0.80), 0.05, cyan); [plate([(0.62, y), (0.53, y - 0.13 * s), (0.71, y - 0.13 * s)], 0.04, cyan, bevel=0.005) for y, s in ((0.84, 1), (0.26, -1))]
        curved(-0.02, 0.26, 0.36, 150, 72)
    v["over"] = over; return v

def head_recenter():
    """The head tracker sent back to the centre."""
    v = helmet(); v["fit"] = 1.62; v["over"] = lambda: turn_back(0, 0.03, 0.72); return v

def part(f, **kw): return lambda: f(**kw)

ICONS = dict(
    # flight
    landing=gear, gear_down=gear, gear_up=part(gear, fold=88), gear_deploying=part(gear, fold=42, way=-1), gear_retracting=part(gear, fold=50, way=1),
    vtol=vtol, vtol_on=vtol, vtol_off=part(vtol, bend=0), vtol_deploying=part(vtol, bend=42, way=-1), vtol_retracting=part(vtol, bend=48, way=1),
    config=config, lights=lights, coupled=coupled, ready=ready, cruise=cruise, esp=stick, prox=proximity, lightamp=goggles, f_map=starmap, master=master,
    limiter=gauge(("0", "2", "4", "6", "8"), 0.62, 0.64, "M/S x100"), greset=gauge(("-4", "0", "4", "8", "12"), 0.30, 0.80, "G", over=lambda: turn_back(0, 0.03, 0.70)),
    doors=part(doors, gap=0.20), doors_open=part(doors, gap=0.52), doors_closed=part(doors, gap=0.0), locks=locks, locks_locked=part(locks, lamp=True), locks_unlocked=part(locks, bolts_out=False, lamp=True),
    accept=button(True), reject=button(False), atc=tower, autoland=autoland, dock=dock, portlocks=portlocks,
    # power
    power=reactor, engines=engines, weapons=cannon, throttleup=throttle(1), throttledown=throttle(-1), pwrreset=power_reset,
    engup=powered(engines, 5, 1), engdown=powered(engines, 2, -1), wpnup=powered(cannon, 5, 1), wpndown=powered(cannon, 2, -1), shdup=powered(shields, 5, 1), shddown=powered(shields, 2, -1),
    # shields
    shields=shields, shfront=face_of((1, 0, 0)), shback=face_of((-1, 0, 0)), shleft=face_of((0, 1, 0)), shright=face_of((0, -1, 0)), shtop=face_of((0, 0, 1)), shbottom=face_of((0, 0, -1)), shreset=shield_reset,
    # weapons and sensors
    missilemode=missiles, gunsmode=guns, decoy=decoy, scan=sensor, ping=radar, gimbals=gimbals, gimbals_locked=part(gimbals, free=False),
    # targeting
    hostiles=hostiles(), hostilenear=nearest, friendlies=hostiles(friend, "ring"), attackers=attackers, subtarget=subtarget, subreset=main_target, reticle=hud(sym_reticle), unlock=let_go, hail=headset, lookahead=helmet,
    pin1=pinned(1), pin2=pinned(2), pin3=pinned(3), unpinall=unpin,
    # aiming
    piplag=hud(sym_lag), pipsingle=hud(sym_single), preclines=hud(sym_lines), pipfade=hud(sym_fade), magnify=magnify, convup=converge(True), convdown=converge(False), stagger=stagger,
    # weapon groups, missiles, bombs
    group1=group(1), group2=group(2), group3=group(3), group4=group(4), mslup=powered(one_missile, 5, 1), msldown=powered(one_missile, 2, -1), mslnext=next_missile, mslreset=missile_reset,
    bombimpact=impact, bombrangeup=bomb_range(1), bombrangedown=bomb_range(-1), bombrangereset=bomb_range(0),
    # electronic warfare, countermeasures
    emp=emp, qedjam=jammer, qedsnare=snare, noise=chaff, decoyup=powered(decoy, 5, 1), decoydown=powered(decoy, 2, -1), panic=salvo,
    # mining
    miningmode=mining, laserswitch=laser_switch, laserup=powered(mining, 5, 1), laserdown=powered(mining, 2, -1), module1=module(1), module2=module(2), module3=module(3), beamhilo=hi_lo, jettison=jettison,
    # salvage
    salvagemode=salvage, firel=heads(True, False), firer=heads(False, True), fracture=fracture, disint=disintegrate, focusall=heads(meet=True, gap=0.56), focusl=heads(True, False, mark=(-1,)), focusr=heads(False, True, mark=(1,)),
    sgimbal=salvage_gimbal(), sgimreset=salvage_gimbal(True), spacingup=spacing(1), spacingdown=spacing(-1), modl=modifier(-1), modr=modifier(1),
    # tractor beam
    tracup=tractor(True), tracdown=tractor(False), tracdetach=tractor(loose=True),
    # turret
    gyro=gyroscope, recenter=gun_turret(lambda: turn_back(0, 0.03, 0.70), fit=1.66), tposition=turret_move, tnext=gun_turret(lambda: chevrons(0.56, 0.56), yaw=-6), tprev=gun_turret(lambda: [chevrons_left(-0.56, 0.56)], yaw=14),
    texit=way_out, tmouse=mouse, tesp=gun_turret(fine_marks, fit=1.18, yaw=-44), tlimiter=gun_turret(stops, fit=1.46, yaw=-44), tlimup=powered(gun_turret(yaw=-20), 5, 1), tlimdown=powered(gun_turret(yaw=-20), 2, -1),
    # ground vehicles
    g_horn=horns, g_brake=brake(), g_autobrake=brake(True), g_gboost=boost, g_lockrot=lock_turret, g_camera=vehicle_camera, g_freelook=free_look, g_lookbehind=look_behind, g_zoomin=gun_sight(True), g_zoomout=gun_sight(False),
    # on foot
    f_mobiglas=wrist, f_inventory=shown(backpack, 1.0, aim=(0, 0, 0.10), fit=1.14, az=-62), f_flashlight=torch, f_helmet=helmet_fit, f_visorwipe=visor, f_thirdperson=third_person, f_pit=menu_wheel, f_interact=press, f_emotes=hand_key(wave, spread=9), f_recall=recall, f_corpse=marker,
    f_crouch=posed(CROUCH, ((.32, -.11, .77), 0), 1.42, (-0.16, 0, -0.80), lambda: arrow(-0.72, 0.34, -1, 0.50)), f_prone=posed(PRONE, ((.62, -.10, .20), 2), 1.05, (0.0, 0, -0.34), el=16, fit=1.06), f_walk=posed(WALK, ((.16, -.12, 1.04), -14), 1.0, (0.0, 0, -0.86), paces, fit=1.08),
    f_primary=shown(rifle, 2.75, 14, (-0.36, 0, -0.26), fit=1.14, over=lambda: tile(-0.60, 0.53, 1, 0.42)), f_secondary=shown(marksman, 2.35, 14, (-0.30, 0, -0.24), fit=1.14, over=lambda: tile(-0.60, 0.53, 2, 0.42)), f_sidearm=shown(pistol, 7.6, 10, (-0.04, 0, 0.12), az=-66), f_melee=shown(knife, 1.30, 38, (-0.16, 0, -0.10)), f_gadget=shown(designator, 1.14, 0, (0, 0, -0.12), az=-68, fit=1.12),
    f_unarmed=hand_key(loc=(0, 0, 0.14), size=1.12, curl=(88, 90, 90, 92), thumb=(-8, 74), spread=0),
    f_reload=reload, f_holster=holstered, f_firemode=selector, f_lower=posed(LOWR, ((.10, -.13, 1.04), -42), 1.10, (-0.06, 0, -1.10), lambda: arrow(0.66, -0.10, -1, 0.56), fit=1.0), f_underbarrel=shown(lambda: rifle(launcher=lit("gl", (1.0, 0.42, 0.03), 0.55)), 2.75, 14, (-0.36, 0, -0.16), fit=1.12),
    f_customize=apart, f_zeroup=zero(True), f_zerodown=zero(False), f_repool=repool, f_nextweapon=swap(1), f_prevweapon=swap(-1), f_inspect=inspect, f_drop=dropped,
    f_grenades=shown(grenade, 1.16, 0, (0, 0, -0.06), az=-70, fit=1.10), f_consumables=supplies, f_rescue=rescue,
    # game actions (5.0)
    qdrive=qdrive, quantummode=quantum_mode, flightmode=flight_mode, refuelmode=refuel, modenext=mode_knob(1), modeprev=mode_knob(-1), gsafe=gsafe,
    scannow=lambda: {**sensor(), "fit": 1.40, "aim": (0, 0, 0.0), "over": lambda: [arc2(0.0, -0.05, r, 32, 148, 0.05, cyan) for r in (0.74, 0.88)]},
    scanfocusup=powered(sensor, 5, 1), scanfocusdown=powered(sensor, 2, -1), loadarea=loading_area, turret1=turret_n(1), turret2=turret_n(2), turret3=turret_n(3), beamaxis=beam_axis, headrecenter=head_recenter)


# ---------------------------------------------------------------- studio
def softbox(direction, size, energy, color):
    d = V(direction).normalized() * 5; l = bpy.data.lights.new("s", "AREA"); l.energy = energy; l.size = size; l.color = color
    o = bpy.data.objects.new("s", l); bpy.context.collection.objects.link(o); o.matrix_world = T(*d) @ (-d).to_track_quat("-Z", "Y").to_matrix().to_4x4()

def shines(m):
    """Lit marks, flames, beams: these stay as they are in a hologram."""
    if any(n.type == "EMISSION" for n in m.node_tree.nodes): return True
    p = m.node_tree.nodes.get("Principled BSDF"); return bool(p) and p.inputs["Emission Strength"].default_value >= 0.9

def hologram():
    """Light at the silhouette and the creases, nearly nothing face on, every layer showing through."""
    m = bpy.data.materials.new("holo"); m.use_nodes = True; nt = m.node_tree; L = nt.links.new; nt.nodes.clear(); n = nt.nodes.new
    out = n("ShaderNodeOutputMaterial"); mx = n("ShaderNodeMixShader"); tr = n("ShaderNodeBsdfTransparent"); em = n("ShaderNodeEmission"); em.inputs[0].default_value = (0.10, 0.62, 1.0, 1)
    lw = n("ShaderNodeLayerWeight"); lw.inputs[0].default_value = 0.42; pw = n("ShaderNodeMath"); pw.operation = "POWER"; pw.inputs[1].default_value = 2.6; L(lw.outputs["Facing"], pw.inputs[0])
    bv = n("ShaderNodeBevel"); bv.inputs["Radius"].default_value = 0.012; bv.samples = 8; geo = n("ShaderNodeNewGeometry"); dot = n("ShaderNodeVectorMath"); dot.operation = "DOT_PRODUCT"; L(bv.outputs[0], dot.inputs[0]); L(geo.outputs["Normal"], dot.inputs[1])
    cr = n("ShaderNodeMapRange"); cr.inputs["From Min"].default_value, cr.inputs["From Max"].default_value = 0.995, 0.86; cr.inputs["To Min"].default_value, cr.inputs["To Max"].default_value = 0.0, 1.0; L(dot.outputs["Value"], cr.inputs["Value"])
    add_ = n("ShaderNodeMath"); add_.operation = "MAXIMUM"; L(pw.outputs[0], add_.inputs[0]); L(cr.outputs[0], add_.inputs[1])
    ba = n("ShaderNodeMath"); ba.operation = "ADD"; ba.inputs[1].default_value = 0.035; L(add_.outputs[0], ba.inputs[0]); ba.use_clamp = True
    back = n("ShaderNodeMath"); back.operation = "MULTIPLY"; inv = n("ShaderNodeMapRange"); inv.inputs["To Min"].default_value, inv.inputs["To Max"].default_value = 1.0, 0.22; L(geo.outputs["Backfacing"], inv.inputs["Value"]); L(ba.outputs[0], back.inputs[0]); L(inv.outputs[0], back.inputs[1])
    em.inputs[1].default_value = 1.15; L(back.outputs[0], mx.inputs[0]); L(tr.outputs[0], mx.inputs[1]); L(em.outputs[0], mx.inputs[2]); L(mx.outputs[0], out.inputs[0]); return m

def render(name, build):
    global MATS
    bpy.ops.wm.read_factory_settings(use_empty=True); MATS = {}; random.seed(3)
    sc = bpy.context.scene
    v = build(); bpy.context.view_layer.update()
    az, el = rad(v["az"]), rad(v["el"]); d = V((cos(az) * cos(el), sin(az) * cos(el), sin(el))); aim = V(v["aim"])
    cam = bpy.data.cameras.new("c"); co = bpy.data.objects.new("c", cam); bpy.context.collection.objects.link(co)
    co.matrix_world = T(*(aim + d * v["dist"])) @ (-d).to_track_quat("-Z", "Y").to_matrix().to_4x4()
    cam.angle = 2 * math.atan(1.12 * v["fit"] / v["dist"]); sc.camera = co
    right = co.matrix_world.to_3x3() @ V((1, 0, 0))
    if v.get("shift"): co.matrix_world = T(*(right * v["shift"] * v["fit"])) @ co.matrix_world
    if v.get("over"):   # marks in front: units are half the key's width
        near = 1.9; sc_ = 1.12 * v["fit"] * (v["dist"] - near) / v["dist"]
        with at(co.matrix_world.copy(), T(0, 0, near - v["dist"]), Matrix.Scale(sc_, 4)): v["over"]()
    up = co.matrix_world.to_3x3() @ V((0, 1, 0))
    softbox(d * 0.8 - right * 0.9 + up * 1.1, 2.6, 420, (1.0, 0.96, 0.90))      # key, upper left
    softbox(-d * 0.8 + right * 1.3 + up * 0.5, 1.6, 620, (0.45, 0.72, 1.0))     # cool rim, right
    softbox(-d * 0.9 - right * 1.2 + up * 0.7, 1.4, 420, (0.75, 0.86, 1.0))     # rim, left
    softbox(d * 0.9 + right * 1.0 - up * 0.5, 3.0, 70, (0.75, 0.85, 1.0))       # fill
    w = bpy.data.worlds.new("w"); sc.world = w; w.use_nodes = True; w.node_tree.nodes["Background"].inputs[0].default_value = (0.10, 0.13, 0.17, 1); w.node_tree.nodes["Background"].inputs[1].default_value = 0.5
    if HOLO:
        holo = hologram()
        for o in bpy.data.objects:
            if o.type in ("MESH", "CURVE", "FONT"):
                for sl in o.material_slots:
                    if sl.material and not shines(sl.material): sl.material = holo
    sc.render.engine = "CYCLES"; sc.cycles.samples = 110; sc.cycles.use_denoising = True; sc.cycles.transparent_max_bounces = 64 if HOLO else 24
    try:
        pr = bpy.context.preferences.addons["cycles"].preferences; pr.compute_device_type = "OPTIX"; pr.get_devices()
        for x in pr.devices: x.use = True
        sc.cycles.device = "GPU"
    except Exception as e: print("CPU:", e)
    sc.render.film_transparent = True; sc.render.resolution_x = sc.render.resolution_y = 640
    sc.view_settings.view_transform = "Khronos PBR Neutral"; sc.view_settings.exposure = 0.15
    sc.render.image_settings.file_format = "PNG"; sc.render.image_settings.color_mode = "RGBA"; sc.render.filepath = os.path.join(OUT, name + ".png")
    bpy.ops.render.render(write_still=True); print("[done]", name, flush=True)

for n, f in ICONS.items():
    if not ONLY or n in ONLY:
        try: render(n, f)
        except Exception:
            import traceback; traceback.print_exc()

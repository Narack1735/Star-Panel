"""The window's panel frames (src/steel.rs): hazard tape, holographic, carbon fibre.

Each is one whole frame, seen straight from above: an edge 1024 px long between its corners, at 4x
the size on screen. tools/window_frames.py cuts it into corners and repeating edges. All light comes
from the surroundings (none from lamps), so an edge looks the same along its length and can repeat.

    blender -b -P tools/blender/window_frames.py -- target/window [hazard|holo|carbon ...] [samples]

Everything that varies along an edge has a period of 64 px, or goes round once in 1024.
"""
import bpy, bmesh, math, os, sys
from mathutils import Vector

args = sys.argv[sys.argv.index("--") + 1:]
OUT = os.path.abspath(args[0]); WHICH = [a for a in args[1:] if a.isalpha()] or ["hazard", "holo", "carbon"]
SAMPLES = next((int(a) for a in args[1:] if a.isdigit()), 192)
U = 100.0            # px to a unit
EDGE = 1024

def start(corner):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    s = bpy.context.scene; size = EDGE + 2 * corner
    s.render.engine = "CYCLES"; s.cycles.device = "CPU"; s.cycles.shading_system = True      # OSL: the weave and the wear
    s.cycles.samples = SAMPLES; s.cycles.use_denoising = False; s.cycles.max_bounces = 6
    s.render.resolution_x = s.render.resolution_y = size * 2; s.render.film_transparent = True
    s.render.image_settings.file_format = "PNG"; s.render.image_settings.color_mode = "RGBA"; s.render.image_settings.color_depth = "16"
    s.view_settings.view_transform = "Standard"; s.render.filter_size = 1.4
    c = bpy.data.cameras.new("cam"); c.type = "ORTHO"; c.ortho_scale = size / U; c.clip_end = 50
    o = bpy.data.objects.new("cam", c); o.location = (size / 2 / U, -size / 2 / U, 10); s.collection.objects.link(o); s.camera = o
    return s, size

def osl(nt, name, code):
    t = bpy.data.texts.new(name + ".osl"); t.write(code)
    n = nt.nodes.new("ShaderNodeScript"); n.mode = "INTERNAL"; n.script = t; n.update()
    if not n.outputs: sys.exit("shader " + name + " doesn't compile")
    return n

def world(s, code):
    """Surroundings by direction: what a surface reflects depends only on how it's tilted."""
    w = bpy.data.worlds.new("w"); s.world = w; w.use_nodes = True; nt = w.node_tree; nt.nodes.clear()
    n = osl(nt, "studio", code); b = nt.nodes.new("ShaderNodeBackground"); o = nt.nodes.new("ShaderNodeOutputWorld")
    g = nt.nodes.new("ShaderNodeNewGeometry"); nt.links.new(g.outputs["Incoming"], n.inputs["I_in"])
    nt.links.new(n.outputs["Col"], b.inputs["Color"]); nt.links.new(b.outputs[0], o.inputs[0])

STUDIO = """
float box(float v, float a, float b, float soft) { return smoothstep(a - soft, a + soft, v) * (1 - smoothstep(b - soft, b + soft, v)); }
shader studio(vector I_in = 0, output color Col = 0) {
    vector d = -normalize(I_in);
    float up = max(d[2], 0);
    Col = color(%(amb)s) * (0.35 + 0.65 * up);
    // a long strip light across the top, its twin on the left, and a dim one opposite
    Col += color(1, 1.02, 1.06) * %(strip)s * box(d[1], %(a)s, %(b)s, 0.018) * step(0, d[2]);
    Col += color(1, 1.02, 1.06) * %(strip)s * 0.55 * box(-d[0], %(a)s, %(b)s, 0.018) * step(0, d[2]);
    Col += color(0.8, 0.9, 1.1) * %(strip)s * 0.14 * (box(-d[1], 0.30, 0.48, 0.03) + box(d[0], 0.30, 0.48, 0.03));
    // big soft boxes for the bevels
    Col += color(1, 1, 1.03) * %(soft)s * smoothstep(0.45, 0.95, d[1]) + color(0.9, 0.95, 1.05) * %(soft)s * 0.5 * smoothstep(0.45, 0.95, -d[0]);
}
"""

def principled(name, **v):
    m = bpy.data.materials.new(name); m.use_nodes = True; p = m.node_tree.nodes["Principled BSDF"]
    for k, x in v.items(): p.inputs[k.replace("_", " ")].default_value = x
    return m, m.node_tree, p

def sweep(name, size, profile, mat, radius=0, only=None):
    """A moulding round the square: profile = [(px from the outer edge, height in px)]. radius rounds the
    outer corners; with 0 they're mitred. only = sides to make (0 top, 1 right, 2 bottom, 3 left)."""
    me = bpy.data.meshes.new(name); bm = bmesh.new()
    def ring(d):
        if radius <= 0:
            return [(d, d), (size - d, d), (size - d, size - d), (d, size - d)]
        r = max(radius - d, 2.0); pts = []
        for cx, cy, a0 in ((d + r, d + r, 180), (size - d - r, d + r, 270), (size - d - r, size - d - r, 0), (d + r, size - d - r, 90)):
            for k in range(17):
                a = math.radians(a0 + 90 * k / 16); pts.append((cx + r * math.cos(a), cy + r * math.sin(a)))
        return pts
    rings = [[(x / U, -y / U, z / U) for x, y in ring(d)] for d, z in profile]; n = len(rings[0])
    for s in range(n):
        if only is not None and s not in only: continue
        shared = radius > 0
        col = [[bm.verts.new(r[s]), bm.verts.new(r[(s + 1) % n])] for r in rings]
        for a, b in zip(col, col[1:]): bm.faces.new((a[0], b[0], b[1], a[1]))
    if radius > 0: bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    for f in bm.faces:
        f.smooth = True
        if f.normal.z < 0: f.normal_flip()
    bm.to_mesh(me); bm.free(); me.materials.append(mat); o = bpy.data.objects.new(name, me); bpy.context.scene.collection.objects.link(o); return o

def rounded(pts, r=2.2, k=5):
    """A profile with its corners rounded, so they catch the light."""
    out = [pts[0]]
    for a, b, c in zip(pts, pts[1:], pts[2:]):
        a, b, c = map(Vector, (a, b, c)); u, v = (a - b), (c - b); t = min(r, u.length / 2, v.length / 2); p, q = b + u.normalized() * t, b + v.normalized() * t
        out += [tuple((1 - i / k) ** 2 * p + 2 * (1 - i / k) * (i / k) * b + (i / k) ** 2 * q) for i in range(k + 1)]
    return out + [pts[-1]]

def solid(name, poly, z0, z1, bevel, mat):
    """A flat shape with some thickness and a bevel. poly in px, y down."""
    me = bpy.data.meshes.new(name); bm = bmesh.new(); f = bm.faces.new([bm.verts.new((x / U, -y / U, z0 / U)) for x, y in poly])
    if f.normal.z > 0 or True:
        f.normal_update()
        if f.normal.z < 0: f.normal_flip()
    e = bmesh.ops.extrude_face_region(bm, geom=[f]); bmesh.ops.translate(bm, vec=(0, 0, (z1 - z0) / U), verts=[v for v in e["geom"] if isinstance(v, bmesh.types.BMVert)])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces); bm.to_mesh(me); bm.free(); me.materials.append(mat)
    o = bpy.data.objects.new(name, me); bpy.context.scene.collection.objects.link(o)
    if bevel:
        b = o.modifiers.new("b", "BEVEL"); b.width = bevel / U; b.segments = 4; b.limit_method = "ANGLE"
        for p in me.polygons: p.use_smooth = True
        w = o.modifiers.new("n", "WEIGHTED_NORMAL"); w.keep_sharp = True
    return o

def render(s, name):
    os.makedirs(OUT, exist_ok=True); s.render.filepath = os.path.join(OUT, name + ".png"); bpy.ops.render.render(write_still=True); print("rendered", name)

# ---------------------------------------------------------------- carbon fibre
def carbon():
    s, size = start(40); world(s, STUDIO % dict(amb="0.20,0.208,0.225", strip="7.5", a="0.135", b="0.205", soft="1.8"))
    m, nt, p = principled("carbon", Metallic=1.0, Roughness=.46, Anisotropic=.75, Coat_Weight=1.0, Coat_Roughness=.015, Coat_IOR=1.62)
    w = osl(nt, "weave", """
// One flat sheet of 2 x 2 twill, cut into the frame: the weave runs on round the corners.
shader weave(float Tow = 8, output color Col = 0, output float Height = 0, output vector Tangent = vector(1, 0, 0)) {
    point q = transform("object", P) * 100; float x = q[0], y = -q[1];
    float cx = floor(x / Tow), cy = floor(y / Tow), a = x / Tow - cx - 0.5, b = y / Tow - cy - 0.5;
    int over = mod(cx - cy, 4) < 2;                                  // the upright tow is on top
    float across = over ? a : b;
    // how far along its two cells on top: the tow rises from under its neighbour and dips again
    float k = over ? mod(cy - cx + 3 + 4, 4) : mod(cx - cy + 1 + 4, 4);
    float along = ((k < 2 ? k : 3 - k) + (over ? b : a) + 0.5) / 2;
    float crown = sqrt(max(1 - 3.4 * across * across, 0)), rise = sin(M_PI * clamp(along, 0.04, 0.96));
    Height = crown * (0.35 + 0.65 * rise);
    float fibre = 0.5 + 0.5 * sin((over ? x : y) * M_2PI / 1.6);     // the threads in a tow
    float gap = smoothstep(0.5, 0.40, abs(across));
    Col = color(0.250, 0.258, 0.275) * (over ? 1.0 : 0.26) * (0.86 + 0.14 * fibre) * (0.12 + 0.88 * gap) * (0.72 + 0.28 * rise);
    Tangent = over ? transform("object", "world", vector(0, 1, 0)) : transform("object", "world", vector(1, 0, 0));
}""")
    b = nt.nodes.new("ShaderNodeBump"); b.inputs["Strength"].default_value = .25; b.inputs["Distance"].default_value = 1.2 / U
    nt.links.new(w.outputs["Height"], b.inputs["Height"]); nt.links.new(b.outputs[0], p.inputs["Normal"]); nt.links.new(w.outputs["Col"], p.inputs["Base Color"]); nt.links.new(w.outputs["Tangent"], p.inputs["Tangent"])
    # under the clear coat the sheet is a smooth, slightly domed moulding
    prof = [(0.6, 0)] + [(0.6 + 6 * (1 - math.cos(a)), 6 * math.sin(a)) for a in (i * math.pi / 2 / 9 for i in range(1, 9))]
    prof += [(6.6 + 22.5 * t, 6 + 1.15 * math.sin(math.pi * (.10 + .80 * t))) for t in (i / 16 for i in range(17))] + [(29.1 + 2.4 * math.sin(a), 6.3 - 2.4 * (1 - math.cos(a))) for a in (i * math.pi / 2 / 6 for i in range(1, 7))] + [(31.6, 0)]
    sweep("sheet", size, prof, m, radius=15)
    lip, _, _ = principled("lip", Base_Color=(.36, .37, .39, 1), Metallic=1.0, Roughness=.16)
    sweep("lip", size, rounded([(31.8, 0), (31.8, 3.4), (34.6, 3.4), (36.2, 0)], 1.0), lip, radius=33)
    render(s, "carbon")

# ---------------------------------------------------------------- hazard tape
NOISE = """
// noise that closes on itself after 1024 px along the edge
float ring(float s, float t, float scale, float seed) { float a = s * M_2PI / 1024, r = 1024 / M_2PI / scale; return noise("perlin", point(r * cos(a), r * sin(a), t / scale + seed), seed) * 0.5 + 0.5; }
float fbm(float s, float t, float scale, float seed) { float v = 0, a = 0.5, k = scale; for (int i = 0; i < 5; i++) { v += a * ring(s, t, k, seed + i * 7.3); a *= 0.5; k *= 0.5; } return v / 0.97; }
"""
def hazard():
    s, size = start(40); world(s, STUDIO % dict(amb="0.10,0.098,0.094", strip="1.0", a="0.16", b="0.34", soft="3.0"))
    m, nt, p = principled("tape", IOR=1.38, Coat_Weight=.0)
    w = osl(nt, "tape", NOISE + """
// Vinyl tape on a steel bar: printed stripes, dirt in the folds, print worn through on the edges.
shader tape(output color Col = 0, output float Rough = 0.5, output float Height = 0, output float Metal = 0) {
    point q = transform("object", P) * 100; float s = q[0] - 40, t = -q[1];
    float wob = (fbm(s, t, 40, 3) - 0.5) * 1.2, z = mod(s + t + wob, 64) / 64 * 2, d = min(abs(z - 1), min(z, 2 - z)) * 32;
    color yellow = color(0.600, 0.315, 0.012), black = color(0.0035, 0.0034, 0.0034);
    color ink = mix(black, yellow, z < 1 ? smoothstep(0, 1.1, d) : 0);
    float big = fbm(s, t, 130, 11), mid = fbm(s, t, 34, 23), fine = ring(s, t, 2.2, 31);
    ink *= 0.80 + 0.34 * big; ink *= 0.94 + 0.12 * fine;
    float dirt = smoothstep(0.50, 0.74, mid) * 0.5 + 0.55 * exp(-(34 - t) / 4) + 0.30 * exp(-t / 3.5);      // grime
    ink = mix(ink, color(0.022, 0.018, 0.012), clamp(dirt, 0, 0.85));
    float edge = exp(-abs(t - 2.5) / 2.0) * 0.20 + exp(-abs(t - 33) / 2.2) * 0.14;
    float worn = smoothstep(0.715, 0.765, fbm(s, t * 1.4, 20, 47) + edge);
    float line = smoothstep(0.83, 0.87, ring(s + t * 7, t * 1.0, 9, 61) * ring(s * 1.0, t * 5, 60, 67) * 1.75);  // scratches
    float bare = max(worn, line * 0.8);
    Col = mix(ink, color(0.40, 0.39, 0.37) * (0.8 + 0.4 * fine), bare); Metal = worn; Rough = mix(0.46 + 0.16 * mid, 0.38, bare);
    float fold = fbm(s * 1.0, t * 0.35, 26, 83);
    Height = fold * 0.9 - bare * 0.35 + fine * 0.04;
}""")
    b = nt.nodes.new("ShaderNodeBump"); b.inputs["Strength"].default_value = .5; b.inputs["Distance"].default_value = 3.0 / U
    for a, c in (("Col", "Base Color"), ("Rough", "Roughness"), ("Metal", "Metallic")): nt.links.new(w.outputs[a], p.inputs[c])
    nt.links.new(w.outputs["Height"], b.inputs["Height"]); nt.links.new(b.outputs[0], p.inputs["Normal"])
    st, n2, p2 = principled("paint", IOR=1.36)
    w2 = osl(n2, "paint", NOISE + """
// Dark painted steel, chipped where hands and boots get to it.
shader paint(output color Col = 0, output float Rough = 0.5, output float Height = 0, output float Metal = 0) {
    point q = transform("object", P) * 100; float W = 1104, x = q[0], y = -q[1], lf = x, rt = W - x, m = min(min(lf, rt), min(y, W - y));
    float s = (m == lf || m == rt) ? y - 40 : x - 40, t = m, k = (m == lf) ? 0 : (m == rt) ? 100 : 200;
    float mid = fbm(s, t, 44, 5 + k), fine = ring(s, t, 2.0, 9 + k), rim = exp(-t / 1.8) * 0.17 + exp(-abs(t - 33) / 1.8) * 0.11;
    float chip = smoothstep(0.70, 0.725, fbm(s, t, 17, 19 + k) + rim);
    Col = mix(color(0.018, 0.018, 0.0172) * (0.70 + 0.5 * mid) * (0.9 + 0.2 * fine), color(0.40, 0.385, 0.36), chip);
    Rough = mix(0.50 + 0.16 * mid, 0.34, chip); Metal = chip; Height = fine * 0.16 - chip * 0.5;
}""")
    b2 = n2.nodes.new("ShaderNodeBump"); b2.inputs["Strength"].default_value = .45; b2.inputs["Distance"].default_value = 1.2 / U
    for a, c in (("Col", "Base Color"), ("Rough", "Roughness"), ("Metal", "Metallic")): n2.links.new(w2.outputs[a], p2.inputs[c])
    n2.links.new(w2.outputs["Height"], b2.inputs["Height"]); n2.links.new(b2.outputs[0], p2.inputs["Normal"])
    bar = rounded([(0.5, 0), (0.5, 7), (35.4, 7), (35.4, 0)], 2.4)
    sweep("tape", size, bar, m, only=[0]); sweep("bar", size, bar, st, only=[1, 2, 3])
    bolt, _, _ = principled("bolt", Base_Color=(.30, .29, .27, 1), Metallic=1.0, Roughness=.30); hole, _, _ = principled("hole", Base_Color=(.004, .004, .004, 1), Roughness=.9)
    for cx, cy in ((0, 0), (1, 0), (0, 1), (1, 1)):
        x0, y0 = (0.4 if not cx else size - 36.6), (0.4 if not cy else size - 36.6)
        solid("plate", [(x0 + 3, y0), (x0 + 33.2, y0), (x0 + 36.2, y0 + 3), (x0 + 36.2, y0 + 33.2), (x0 + 33.2, y0 + 36.2), (x0 + 3, y0 + 36.2), (x0, y0 + 33.2), (x0, y0 + 3)], 0, 10, 1.6, st)
        x, y = x0 + 18.1, y0 + 18.1; circ = lambda r, n, a=0: [(x + r * math.cos(a + i * 2 * math.pi / n), y - r * math.sin(a + i * 2 * math.pi / n)) for i in range(n)]
        solid("washer", circ(10.4, 48), 9, 11.2, .7, bolt); solid("head", circ(7.6, 6, .35 + cx * .5 + cy * .9), 11, 16.5, 1.1, bolt); solid("socket", circ(3.2, 6, .2), 16.4, 16.62, 0, hole)
    render(s, "hazard")

# ---------------------------------------------------------------- holographic
def holo():
    C = 64; s, size = start(C); world(s, STUDIO % dict(amb="0.02,0.05,0.07", strip="2.4", a="0.12", b="0.40", soft="1.8")); s.cycles.max_bounces = 12
    def light(name, power, tint=1.0):
        """Glow whose colour goes from cyan at the top and left to violet at the bottom and right; only
        the corners change, so the edges can repeat."""
        m = bpy.data.materials.new(name); m.use_nodes = True; nt = m.node_tree; nt.nodes.clear()
        n = osl(nt, "glow_" + name, """
shader glow(output color Col = 0) {
    point q = transform("object", P) * 100; float W = %d, C = %d, x = q[0], y = -q[1];
    float down = smoothstep(0, C, y), along = smoothstep(0, C, x);
    float shift = max(x > W - C ? down : 0, y > W - C ? along : 0);
    Col = mix(color(0.10, 0.74, 1.0), color(0.46, 0.30, 1.0), shift);
}""" % (size, C))
        e = nt.nodes.new("ShaderNodeEmission"); e.inputs["Strength"].default_value = power; o = nt.nodes.new("ShaderNodeOutputMaterial"); nt.links.new(n.outputs[0], e.inputs["Color"]); nt.links.new(e.outputs[0], o.inputs[0]); return m
    main, thin, faint = light("main", 2.2), light("thin", .9), light("faint", .42)
    # an outline with two big cut corners (top left, bottom right) and two small ones
    def outline(d, big, small):
        W = size; return [(d + big, d), (W - d - small, d), (W - d, d + small), (W - d, W - d - big), (W - d - big, W - d), (d + small, W - d), (d, W - d - small), (d, d + big)]
    def tube(name, pts, r, mat, z=6, closed=True):
        c = bpy.data.curves.new(name, "CURVE"); c.dimensions = "3D"; c.bevel_depth = r / U; c.bevel_resolution = 4; sp = c.splines.new("POLY"); sp.points.add(len(pts) - 1)
        for p, (x, y) in zip(sp.points, pts): p.co = (x / U, -y / U, z / U, 1)
        sp.use_cyclic_u = closed; c.materials.append(mat); o = bpy.data.objects.new(name, c); s.collection.objects.link(o)
    tube("line", outline(16, 30, 12), .95, main); tube("inner", outline(24, 27, 9), .38, faint, 5)
    glass, _, _ = principled("glass", Base_Color=(.30, .80, 1, 1), Roughness=.05, IOR=1.45, Transmission_Weight=.75, Thin_Film_Thickness=430, Thin_Film_IOR=1.7, Emission_Color=(.10, .55, .85, 1), Emission_Strength=.26)
    violet, _, _ = principled("glass2", Base_Color=(.55, .45, 1, 1), Roughness=.05, IOR=1.45, Transmission_Weight=.75, Thin_Film_Thickness=520, Thin_Film_IOR=1.7, Emission_Color=(.34, .22, .9, 1), Emission_Strength=.30)
    W = size
    def blade(flip):
        # an angled glass piece hugging the big cut corner, with a lit edge, and a spar beside it
        f = (lambda pts: [(W - x, W - y) for x, y in pts]) if flip else (lambda pts: pts)
        g = violet if flip else glass
        solid("blade", f([(7, 46), (7, 38), (38, 7), (62, 7), (56, 13), (41, 13), (13, 41), (13, 52)]), 5, 10, 1.1, g)
        solid("spar", f([(4, 60), (4, 54), (9, 58), (9, 64), (4, 64)][:4]), 5, 8, .5, g)
        tube("bladeline", f([(6, 50), (6, 37.4), (37.4, 6), (63.9, 6)]), .55, thin, 10, False)
        tube("tri", f([(27, 33), (33, 27), (33, 33)]), .5, thin, 7)
    blade(False); blade(True)
    for f in (lambda x, y: (W - x, y), lambda x, y: (x, W - y)):          # the small corners: a hook and a node
        tube("hook", [f(40, 9), f(21, 9), f(9, 21), f(9, 40)], .6, thin, 8, False); tube("node", [f(29, 31), f(31, 29), f(33, 31), f(31, 33)], .55, thin, 7)
    # along the edges, every 64 px: a tick; every 256 a raised dash outside the line
    for k in range(EDGE // 64):
        a = C + k * 64 + 32
        for f in (lambda x, y: (x, y), lambda x, y: (x, W - y), lambda x, y: (y, x), lambda x, y: (W - y, x)):
            tube("tick", [f(a, 20), f(a, 23.5 if k % 4 else 28)], .42, faint if k % 4 else thin, 6, False)
            if k % 4 == 1: tube("dash", [f(a - 26, 10), f(a + 38, 10)], .75, thin, 7, False); tube("dash2", [f(a + 44, 10), f(a + 50, 10)], .75, thin, 7, False)
    render(s, "holo")

for n in WHICH: globals()[n]()

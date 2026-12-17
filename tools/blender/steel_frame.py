"""Star-Panel steel frame (9-slice source for the window's panels).

Brushed steel with minor imperfections: fine anisotropic brushing, duller handling smudges,
faint hairline scratches, tiny pits, brighter worn edges, countersunk hex bolts. Rendered
straight on with a transparent centre, at 2x: 512 x 512 px, bezel 36 px (18 pt on screen).

    blender -b -P steel_frame.py -- <output.png>
"""
import bpy, math, random, sys

out = sys.argv[sys.argv.index("--") + 1] if "--" in sys.argv else "steel_frame.png"
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
random.seed(7)

PX = 128.0          # px per unit
W = H = 4.0         # 512 px
T = 0.14
BEZ = 36 / PX


def node(nt, kind, **inputs):
    n = nt.nodes.new(kind)
    for k, v in inputs.items():
        if k in n.inputs:
            n.inputs[k].default_value = v
        else:
            setattr(n, k, v)
    return n


def brushed_steel(name, base=0.6, rough=0.22, wear=True):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    L = nt.links.new
    p = nt.nodes["Principled BSDF"]
    p.inputs["Metallic"].default_value = 1.0
    p.inputs["Anisotropic"].default_value = 0.85
    tg = node(nt, "ShaderNodeTangent", direction_type="UV_MAP")
    L(tg.outputs["Tangent"], p.inputs["Tangent"])
    tc = node(nt, "ShaderNodeTexCoord")

    # fine brushing along X (very stretched noise), two scales
    def streaks(sx, sy, detail):
        mp = node(nt, "ShaderNodeMapping")
        mp.inputs["Scale"].default_value = (sx, sy, 1.0)
        L(tc.outputs["Object"], mp.inputs["Vector"])
        nz = node(nt, "ShaderNodeTexNoise", Scale=1.0, Detail=detail, Roughness=0.7)
        L(mp.outputs["Vector"], nz.inputs["Vector"])
        return nz.outputs["Fac"]
    fine = streaks(0.6, 1100.0, 15.0)     # long, very fine brushing
    coarse = streaks(0.35, 160.0, 6.0)

    # handling smudges: soft large patches
    smudge = node(nt, "ShaderNodeTexNoise", Scale=2.2, Detail=6.0, Roughness=0.55)
    L(tc.outputs["Object"], smudge.inputs["Vector"])
    smr = node(nt, "ShaderNodeMapRange", **{"From Min": 0.56, "From Max": 0.75, "To Min": 0.0, "To Max": 0.6})
    L(smudge.outputs["Fac"], smr.inputs["Value"])

    # hairline scratches: thin voronoi edges, stretched at two angles
    def scratches(rot, sx, scale, width):
        mp = node(nt, "ShaderNodeMapping")
        mp.inputs["Rotation"].default_value = (0, 0, math.radians(rot))
        mp.inputs["Scale"].default_value = (sx, 1.0, 1.0)
        L(tc.outputs["Object"], mp.inputs["Vector"])
        vo = node(nt, "ShaderNodeTexVoronoi", Scale=scale, feature="DISTANCE_TO_EDGE")
        L(mp.outputs["Vector"], vo.inputs["Vector"])
        mr = node(nt, "ShaderNodeMapRange", **{"From Min": 0.0, "From Max": width, "To Min": 1.0, "To Max": 0.0})
        L(vo.outputs["Distance"], mr.inputs["Value"])
        return mr.outputs["Result"]
    s1 = scratches(17, 0.06, 7.0, 0.006)
    s2 = scratches(-38, 0.05, 5.0, 0.004)
    sc = node(nt, "ShaderNodeMath", operation="MAXIMUM")
    L(s1, sc.inputs[0]); L(s2, sc.inputs[1])
    scm = node(nt, "ShaderNodeMath", operation="MULTIPLY")   # only some scratches show
    L(sc.outputs[0], scm.inputs[0])
    patch = node(nt, "ShaderNodeTexNoise", Scale=3.0, Detail=2.0)
    L(tc.outputs["Object"], patch.inputs["Vector"])
    pmr = node(nt, "ShaderNodeMapRange", **{"From Min": 0.52, "From Max": 0.62, "To Min": 0.0, "To Max": 0.7})
    L(patch.outputs["Fac"], pmr.inputs["Value"])
    L(pmr.outputs["Result"], scm.inputs[1])

    # tiny pits
    pits = node(nt, "ShaderNodeTexNoise", Scale=260.0, Detail=1.0)
    L(tc.outputs["Object"], pits.inputs["Vector"])
    pmr2 = node(nt, "ShaderNodeMapRange", **{"From Min": 0.71, "From Max": 0.76})
    L(pits.outputs["Fac"], pmr2.inputs["Value"])

    # roughness: base + brushing + smudges, scratches slightly rougher
    r_brush = node(nt, "ShaderNodeMapRange", **{"To Min": rough - 0.08, "To Max": rough + 0.1})
    L(fine, r_brush.inputs["Value"])
    r_mix = node(nt, "ShaderNodeMix", data_type="FLOAT", Factor=0.0)
    L(smr.outputs["Result"], r_mix.inputs["Factor"])
    L(r_brush.outputs["Result"], r_mix.inputs["A"])
    r_mix.inputs["B"].default_value = rough + 0.1
    r_add = node(nt, "ShaderNodeMath", operation="MULTIPLY_ADD")
    L(scm.outputs[0], r_add.inputs[0]); r_add.inputs[1].default_value = 0.06; L(r_mix.outputs["Result"], r_add.inputs[2])
    L(r_add.outputs[0], p.inputs["Roughness"])

    # colour: slight variation, darker pits, brighter worn edges
    col = node(nt, "ShaderNodeMapRange", **{"To Min": base - 0.05, "To Max": base + 0.05})
    L(coarse, col.inputs["Value"])
    dark = node(nt, "ShaderNodeMath", operation="MULTIPLY_ADD")
    L(pmr2.outputs["Result"], dark.inputs[0]); dark.inputs[1].default_value = -0.35; L(col.outputs["Result"], dark.inputs[2])
    final = dark.outputs[0]
    if wear:
        geo = node(nt, "ShaderNodeNewGeometry")
        wr = node(nt, "ShaderNodeMapRange", **{"From Min": 0.5, "From Max": 0.56, "To Min": 0.0, "To Max": 0.12})
        L(geo.outputs["Pointiness"], wr.inputs["Value"])
        wa = node(nt, "ShaderNodeMath", operation="ADD")
        L(final, wa.inputs[0]); L(wr.outputs["Result"], wa.inputs[1])
        final = wa.outputs[0]
    tint = node(nt, "ShaderNodeCombineColor")
    L(final, tint.inputs[0]); L(final, tint.inputs[1])
    blue = node(nt, "ShaderNodeMath", operation="ADD"); L(final, blue.inputs[0]); blue.inputs[1].default_value = 0.025
    L(blue.outputs[0], tint.inputs[2])
    L(tint.outputs["Color"], p.inputs["Base Color"])

    # bump: brushing grooves, scratches cut in, pits
    hb = node(nt, "ShaderNodeMath", operation="MULTIPLY_ADD")
    L(scm.outputs[0], hb.inputs[0]); hb.inputs[1].default_value = -0.35; L(fine, hb.inputs[2])
    hb2 = node(nt, "ShaderNodeMath", operation="MULTIPLY_ADD")
    L(pmr2.outputs["Result"], hb2.inputs[0]); hb2.inputs[1].default_value = -0.8; L(hb.outputs[0], hb2.inputs[2])
    bump = node(nt, "ShaderNodeBump", Strength=0.09, Distance=0.02)
    L(hb2.outputs[0], bump.inputs["Height"])
    L(bump.outputs["Normal"], p.inputs["Normal"])
    return m


def plain(name, color, metallic, rough):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    p = m.node_tree.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = (*color, 1)
    p.inputs["Metallic"].default_value = metallic
    p.inputs["Roughness"].default_value = rough
    return m


STEEL = brushed_steel("steel", base=0.6, rough=0.2)
BOLT = brushed_steel("bolt", base=0.7, rough=0.16, wear=False)
SOCKET = plain("socket", (0.035, 0.038, 0.042), 0.8, 0.5)


def add_box(name, size, loc, material, bevel=0.0, seg=3):
    bpy.ops.mesh.primitive_cube_add(size=1, location=loc)
    o = bpy.context.active_object
    o.name = name
    o.scale = size
    bpy.ops.object.transform_apply(scale=True)
    if bevel:
        b = o.modifiers.new("bevel", "BEVEL")
        b.width = bevel
        b.segments = seg
        b.limit_method = "ANGLE"
    o.data.materials.append(material)
    for poly in o.data.polygons:
        poly.use_smooth = True
    return o


# ---------------------------------------------------------------- frame: plate with a hole
plate = add_box("plate", (W, H, T), (0, 0, 0), STEEL, bevel=0.035, seg=4)
bpy.ops.object.modifier_add(type="SUBSURF")  # gives Pointiness something to work with on edges
plate.modifiers["Subdivision"].levels = 0
plate.modifiers["Subdivision"].render_levels = 0
cut = add_box("cut", (W - 2 * BEZ, H - 2 * BEZ, T * 3), (0, 0, 0), STEEL)
boo = plate.modifiers.new("hole", "BOOLEAN")
boo.operation = "DIFFERENCE"
boo.object = cut
lip = plate.modifiers.new("lip", "BEVEL")
lip.width = 0.024
lip.segments = 5
lip.limit_method = "ANGLE"
cut.hide_render = True
cut.hide_viewport = True


def bolt(x, y):
    z = T / 2
    bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=0.088, depth=0.012, location=(x, y, z - 0.004))
    bpy.context.active_object.data.materials.append(SOCKET)
    bpy.ops.mesh.primitive_cylinder_add(vertices=64, radius=0.07, depth=0.03, location=(x, y, z + 0.008))
    head = bpy.context.active_object
    b = head.modifiers.new("bevel", "BEVEL"); b.width = 0.012; b.segments = 5
    head.data.materials.append(BOLT)
    for p in head.data.polygons:
        p.use_smooth = True
    bpy.ops.mesh.primitive_cylinder_add(vertices=6, radius=0.029, depth=0.03, location=(x, y, z + 0.016))
    s = bpy.context.active_object
    s.rotation_euler[2] = math.radians(random.uniform(0, 60))  # each bolt tightened differently
    s.data.materials.append(SOCKET)


k = BEZ / 2
for sx in (-1, 1):
    for sy in (-1, 1):
        bolt(sx * (W / 2 - k), sy * (H / 2 - k))

# ---------------------------------------------------------------- light: a lit hangar
world = bpy.data.worlds.new("w")
scene.world = world
world.use_nodes = True
wt = world.node_tree
bg = wt.nodes["Background"]
tc = wt.nodes.new("ShaderNodeTexCoord")
grad = wt.nodes.new("ShaderNodeTexGradient")
ramp = wt.nodes.new("ShaderNodeValToRGB")
ramp.color_ramp.elements[0].color = (0.015, 0.017, 0.02, 1)
ramp.color_ramp.elements[1].color = (0.75, 0.78, 0.82, 1)
e = ramp.color_ramp.elements.new(0.55)
e.color = (0.08, 0.085, 0.09, 1)
wt.links.new(tc.outputs["Generated"], grad.inputs["Vector"])
wt.links.new(grad.outputs["Fac"], ramp.inputs["Fac"])
wt.links.new(ramp.outputs["Color"], bg.inputs["Color"])
bg.inputs["Strength"].default_value = 0.6


def area(loc, rot, size, energy, color=(1, 1, 1), shape="RECTANGLE", sy=None):
    bpy.ops.object.light_add(type="AREA", location=loc, rotation=[math.radians(a) for a in rot])
    l = bpy.context.active_object
    l.data.shape = shape
    l.data.size = size
    if sy:
        l.data.size_y = sy
    l.data.energy = energy
    l.data.color = color
    return l


area((-8.0, 8.0, 9.0), (-38, -38, 0), 30.0, 6500)                                 # key, top-left: huge so the light is even along every edge
area((8.0, -8.0, 8.0), (38, 38, 0), 30.0, 1700, color=(0.85, 0.9, 1.0))             # cool fill, equally broad
area((0.0, 7.0, 3.2), (-65, 0, 0), 40.0, 1500, shape="RECTANGLE", sy=0.8)           # long strip: even streak highlight on horizontal edges
area((-7.0, 0.0, 2.6), (0, -70, 0), 0.8, 1000, shape="RECTANGLE", sy=40.0)          # long side strip: even highlight on vertical edges

bpy.ops.object.camera_add(location=(0, 0, 10))
cam = bpy.context.active_object
cam.data.type = "ORTHO"
cam.data.ortho_scale = W
scene.camera = cam

# ---------------------------------------------------------------- render
scene.render.engine = "CYCLES"
scene.cycles.samples = 768
scene.cycles.use_denoising = True
try:
    prefs = bpy.context.preferences.addons["cycles"].preferences
    for kind in ("OPTIX", "CUDA"):
        try:
            prefs.compute_device_type = kind
            prefs.get_devices()
            if any(d.type == kind for d in prefs.devices):
                for d in prefs.devices:
                    d.use = d.type == kind
                scene.cycles.device = "GPU"
                print("render device:", kind)
                break
        except Exception:
            pass
except Exception as ex:
    print("GPU setup failed, using CPU:", ex)
scene.render.resolution_x = 512
scene.render.resolution_y = 512
scene.render.film_transparent = True
scene.view_settings.view_transform = "Standard"
scene.view_settings.look = "Medium High Contrast" if "Medium High Contrast" in [l.name for l in []] else "None"
scene.render.filepath = out
bpy.ops.render.render(write_still=True)
print("wrote", out)

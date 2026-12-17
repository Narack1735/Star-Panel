"""Star-Panel test render: a polished brushed-steel plate with a recessed well, four hex bolts
and an engraved nameplate, seen straight on (orthographic) like a UI panel.

    blender -b -P steel_test.py -- <output.png>
"""
import bpy, bmesh, math, sys

out = sys.argv[sys.argv.index("--") + 1] if "--" in sys.argv else "/tmp/steel_test.png"

# ---------------------------------------------------------------- clean scene
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene

def mat(name, color, metallic, rough, aniso=0.0, brushed=False, emit=None):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nt = m.node_tree
    p = nt.nodes["Principled BSDF"]
    p.inputs["Base Color"].default_value = (*color, 1)
    p.inputs["Metallic"].default_value = metallic
    p.inputs["Roughness"].default_value = rough
    if "Anisotropic" in p.inputs:
        p.inputs["Anisotropic"].default_value = aniso
    if brushed:
        # fine brushing along X: noise stretched along X drives roughness and a light bump
        tc = nt.nodes.new("ShaderNodeTexCoord")
        mp = nt.nodes.new("ShaderNodeMapping")
        mp.inputs["Scale"].default_value = (3.0, 420.0, 1.0)
        nz = nt.nodes.new("ShaderNodeTexNoise")
        nz.inputs["Scale"].default_value = 3.0
        nz.inputs["Detail"].default_value = 12.0
        ramp = nt.nodes.new("ShaderNodeMapRange")
        ramp.inputs["To Min"].default_value = rough - 0.07
        ramp.inputs["To Max"].default_value = rough + 0.09
        bump = nt.nodes.new("ShaderNodeBump")
        bump.inputs["Strength"].default_value = 0.06
        nt.links.new(tc.outputs["Object"], mp.inputs["Vector"])
        nt.links.new(mp.outputs["Vector"], nz.inputs["Vector"])
        nt.links.new(nz.outputs["Fac"], ramp.inputs["Value"])
        nt.links.new(ramp.outputs["Result"], p.inputs["Roughness"])
        nt.links.new(nz.outputs["Fac"], bump.inputs["Height"])
        nt.links.new(bump.outputs["Normal"], p.inputs["Normal"])
        # tangent along X so the anisotropic highlight stretches along the brushing
        tg = nt.nodes.new("ShaderNodeTangent")
        tg.direction_type = "UV_MAP"  # along the plate's X: straight streaks like real brushing
        if "Tangent" in p.inputs:
            nt.links.new(tg.outputs["Tangent"], p.inputs["Tangent"])
    if emit:
        p.inputs["Emission Color"].default_value = (*emit[0], 1)
        p.inputs["Emission Strength"].default_value = emit[1]
    return m

STEEL = mat("steel", (0.62, 0.64, 0.67), 1.0, 0.24, aniso=0.7, brushed=True)
BOLT = mat("bolt", (0.80, 0.82, 0.85), 1.0, 0.2)
SOCKET = mat("socket", (0.05, 0.055, 0.06), 0.8, 0.5)
WELL = mat("well", (0.003, 0.0035, 0.0045), 0.0, 0.45)  # near-black glass: readings stay readable
TAG = mat("tag", (0.86, 0.87, 0.88), 1.0, 0.32, brushed=True)
INK = mat("ink", (0.035, 0.04, 0.045), 0.3, 0.6)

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

# ---------------------------------------------------------------- plate with a recessed well
W, H, T = 4.0, 2.6, 0.14
plate = add_box("plate", (W, H, T), (0, 0, 0), STEEL, bevel=0.035)
bez = 0.24  # steel border around the well
cut = add_box("cut", (W - 2 * bez, H - 2 * bez, T), (0, 0, T / 2 - 0.035 + T / 2), STEEL)
boo = plate.modifiers.new("well", "BOOLEAN")
boo.operation = "DIFFERENCE"
boo.object = cut
# bevel the outer edges first, then cut: the well keeps a crisp machined lip
cut.hide_render = True
cut.hide_viewport = True
# well floor: glass-black
add_box("floor", (W - 2 * bez + 0.01, H - 2 * bez + 0.01, 0.006), (0, 0, T / 2 - 0.035 + 0.003), WELL)

# ---------------------------------------------------------------- hex bolts in the corners
def bolt(x, y):
    z = T / 2
    bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=0.098, depth=0.012, location=(x, y, z - 0.004))
    seat = bpy.context.active_object
    seat.data.materials.append(SOCKET)  # countersink shadow ring
    bpy.ops.mesh.primitive_cylinder_add(vertices=48, radius=0.08, depth=0.03, location=(x, y, z + 0.008))
    head = bpy.context.active_object
    b = head.modifiers.new("bevel", "BEVEL"); b.width = 0.012; b.segments = 4
    head.data.materials.append(BOLT)
    for p in head.data.polygons:
        p.use_smooth = True
    bpy.ops.mesh.primitive_cylinder_add(vertices=6, radius=0.034, depth=0.03, location=(x, y, z + 0.016))
    sock = bpy.context.active_object
    sock.rotation_euler[2] = math.radians(15)
    sock.data.materials.append(SOCKET)

k = bez / 2
for sx in (-1, 1):
    for sy in (-1, 1):
        bolt(sx * (W / 2 - k), sy * (H / 2 - k))

# ---------------------------------------------------------------- engraved nameplate in the well
floor_z = T / 2 - 0.035 + 0.006
tag = add_box("tag", (0.62, 0.16, 0.014), (-W / 2 + bez + 0.42, H / 2 - bez - 0.18, floor_z + 0.007), TAG, bevel=0.006)
bpy.ops.object.text_add(location=(-W / 2 + bez + 0.42, H / 2 - bez - 0.18, floor_z + 0.0142))
txt = bpy.context.active_object
txt.data.body = "BODY"
txt.data.size = 0.1
txt.data.extrude = 0.0008
txt.data.align_x = "CENTER"
txt.data.align_y = "CENTER"
txt.data.space_character = 1.35
txt.data.materials.append(INK)

# ---------------------------------------------------------------- light and camera
world = bpy.data.worlds.new("w")
scene.world = world
world.use_nodes = True
bg = world.node_tree.nodes["Background"]
sky = world.node_tree.nodes.new("ShaderNodeTexGradient")
tc = world.node_tree.nodes.new("ShaderNodeTexCoord")
ramp = world.node_tree.nodes.new("ShaderNodeValToRGB")
ramp.color_ramp.elements[0].color = (0.02, 0.022, 0.026, 1)
ramp.color_ramp.elements[1].color = (0.55, 0.58, 0.62, 1)
world.node_tree.links.new(tc.outputs["Generated"], sky.inputs["Vector"])
world.node_tree.links.new(sky.outputs["Fac"], ramp.inputs["Fac"])
world.node_tree.links.new(ramp.outputs["Color"], bg.inputs["Color"])
bg.inputs["Strength"].default_value = 0.6

def area(name, loc, rot, size, energy):
    bpy.ops.object.light_add(type="AREA", location=loc, rotation=[math.radians(a) for a in rot])
    l = bpy.context.active_object
    l.name = name
    l.data.size = size
    l.data.energy = energy
    return l

area("key", (-3.5, 3.0, 4.5), (-35, -38, 0), 3.0, 900)     # top-left key, like the UI bevels
area("fill", (3.5, -2.0, 4.0), (30, 35, 0), 4.0, 180)
area("strip", (0.0, 4.5, 2.2), (-62, 0, 0), 6.0, 350)       # long strip: highlight across the brushing

bpy.ops.object.camera_add(location=(0, 0, 10))
cam = bpy.context.active_object
cam.data.type = "ORTHO"
cam.data.ortho_scale = W * 1.04
scene.camera = cam

# ---------------------------------------------------------------- render
scene.render.engine = "CYCLES"
scene.cycles.samples = 160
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
except Exception as e:
    print("GPU setup failed, using CPU:", e)
scene.render.resolution_x = 1400
scene.render.resolution_y = int(1400 * H / (W * 1.04)) + 1
scene.render.film_transparent = True
scene.view_settings.view_transform = "Standard"
scene.view_settings.look = "None"
scene.render.filepath = out
bpy.ops.render.render(write_still=True)
print("wrote", out)

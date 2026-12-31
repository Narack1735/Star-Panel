"""Render one Wikelo reward for its trade card: a StarBreaker package's scene.blend, its materials
rebuilt by StarBreaker's add-on, framed in a 3/4 view, studio-lit, on a transparent background.

    blender -b <scene.blend> -P tools/blender/render_wikelo_reward.py -- <out.png> [more.blend ...] [--size WxH] [--samples N]
                                                                         [--turn DEG] [--view DEG:FILE ...]

A .glb (StarBreaker's bundled export, where the package export failed) is imported instead; then
Blender is started with --factory-startup and no file. More .blend files (the other pieces of an armour set) are loaded into the same scene: the pieces
are modelled in the body's rest pose, so together they make the suit. Run by
tools/render_wikelo_rewards.py, one Blender per reward.
"""
import math, os, sys
import bpy
from mathutils import Vector

args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
size, samples, out, more, turn, views, decal, decal_colour = (768, 432), 96, None, [], 0.0, [], None, (0.85, 0.86, 0.84)
it = iter(args)
for x in it:
    if x == "--size":
        w, h = next(it).lower().split("x"); size = (int(w), int(h))
    elif x == "--samples":
        samples = int(next(it))
    elif x == "--turn":  # turn the camera round the model, in degrees (180: from behind)
        turn = float(next(it))
    elif x == "--decal":  # PNG: a symbol on the model's side that faces the camera (a cargo box's commodity)
        decal = next(it)
    elif x == "--decal-colour":  # its paint, "r,g,b" 0..1 (default off-white)
        decal_colour = tuple(float(v) for v in next(it).split(","))
    elif x == "--view":  # DEG:FILE, repeatable: more pictures from this one session (armour's back)
        deg, _, file = next(it).partition(":")
        views.append((float(deg), file))
    elif out is None:
        out = x
    else:
        more.append(x)
if not out:
    sys.exit("usage: ... -- <out.png> [more.blend ...]")

# ---------------------------------------------------------------- the other pieces into this scene
scene = bpy.context.scene
ROOT = "starbreaker_package_root"

def export_root(blend):
    """The export a package's scene.blend belongs to: the folder that holds its Packages/."""
    parts = os.path.abspath(blend).split(os.sep)
    return os.sep.join(parts[: len(parts) - 1 - parts[::-1].index("Packages")]) if "Packages" in parts else os.path.dirname(blend)

# the first file's own roots know their export; the others are told theirs
if not bpy.data.filepath:  # the factory scene: its cube, camera and lamp go
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o)
for o in bpy.data.objects:
    if o.get(ROOT) and not o.get("starbreaker_export_root"):
        o["starbreaker_export_root"] = export_root(bpy.data.filepath)
for path in [m for m in more if m.lower().endswith(".glb")]:
    bpy.ops.import_scene.gltf(filepath=path)
    # the GLB's materials multiply the base colour (and alpha) by the vertex colours, which the game
    # uses for blend masks, not colour: unhook them (white, opaque) so the textures show as they are
    for m in bpy.data.materials:
        if not m.use_nodes:
            continue
        for n in m.node_tree.nodes:
            if n.type != "ATTRIBUTE":
                continue
            for out in n.outputs:
                for l in list(out.links):
                    sock = l.to_socket
                    m.node_tree.links.remove(l)
                    v = sock.default_value
                    if hasattr(v, "__len__"):
                        sock.default_value = (1.0,) * len(v)
                    else:
                        sock.default_value = 1.0
more = [m for m in more if not m.lower().endswith(".glb")]
for path in more:
    with bpy.data.libraries.load(path, link=False) as (src, dst):
        dst.objects = list(src.objects)
    for o in dst.objects:
        if o is None:
            continue
        if o.name not in scene.collection.all_objects:
            scene.collection.objects.link(o)
        if o.get(ROOT):
            o["starbreaker_export_root"] = export_root(path)

# ---------------------------------------------------------------- hang the rigid pieces on the suit
# A backpack is modelled on its own, round its "<name>_loc" helper; the core armour carries the
# bone it hangs from, "<name>_override" (as the game's item port pairs them). Move the backpack's
# whole export so the two meet.
def top(o):
    while o.parent:
        o = o.parent
    return o

def bone_world(arm, name):
    pb = arm.pose.bones.get(name)
    return arm.matrix_world @ pb.matrix if pb else None

def ancestors(o):
    while o:
        yield o
        o = o.parent


def hang_on_back(arm, loc):
    """A suit whose core has no backpack bone (the Chiron): where the others carry it, facing away,
    1.47 m up, on the back's surface."""
    from mathutils import Matrix
    dg, z, back = bpy.context.evaluated_depsgraph_get(), 1.47, []
    for o in scene.objects:
        if o.type != "MESH" or top(o) is top(arm) or not o.data.polygons:
            continue
        inv = o.matrix_world.inverted()
        hit, at, *_ = o.ray_cast(inv @ Vector((0, -2, z)), inv.to_3x3() @ Vector((0, 1, 0)), depsgraph=dg)
        if hit:
            back.append((o.matrix_world @ at).y)
    if back:  # (a backpack on its own stays as it is)
        root = top(arm)
        root.matrix_world = Matrix.Translation((0, min(back), z)) @ Matrix.Rotation(math.pi, 4, "Z") @ bone_world(arm, loc).inverted() @ root.matrix_world
        bpy.context.view_layer.update()
        print(f"[attach] {root.name} on the back, at y {min(back):.3f}")

arms = [o for o in scene.objects if o.type == "ARMATURE"]
bpy.context.view_layer.update()
for arm in arms:
    for b in arm.data.bones:
        if not b.name.endswith("_loc"):
            continue
        want = b.name[:-4] + "_override"
        host = next((h for h in arms if h is not arm and top(h) is not top(arm) and want in h.data.bones), None)
        if not host:
            if b.name == "backpack_attach_1_loc":
                hang_on_back(arm, b.name)
            continue
        root = top(arm)
        move = bone_world(host, want) @ bone_world(arm, b.name).inverted()
        root.matrix_world = move @ root.matrix_world
        bpy.context.view_layer.update()
        print(f"[attach] {root.name} on {host.name}:{want}")
        break

# a skinned part of a helmet (the Deadhead's mohawk) is modelled on a whole body, but the export hangs
# it on the helmet's head as well: a head's height out of place. Its head goes on the helmet's.
for arm in arms:
    host = next((h for h in arms if h is not arm and top(h) is top(arm) and arm.parent and h.parent in ancestors(arm.parent)), None)
    if host and "Head" in arm.data.bones and "Head" in host.data.bones:
        move = bone_world(host, "Head") @ bone_world(arm, "Head").inverted()
        if move.translation.length > 0.2:
            arm.parent.matrix_world = move @ arm.parent.matrix_world
            bpy.context.view_layer.update()
            print(f"[attach] {arm.name}'s head on {host.name}'s")

# ---------------------------------------------------------------- strays on posed rigs
# A rigged part can follow a bone that doesn't move with the model's own parts (the ATLS's emblem
# decals): it then floats beside the model. The loose pieces of a rigged mesh are grouped (pieces
# whose boxes meet); a group none of whose points comes within 5 cm of another object's surface
# is dropped.
import bmesh
from mathutils.bvhtree import BVHTree
SKIP_STRAY = ("shield", "probe", "collision", "proxy", "nodraw", "occluder")
rigged = {o.name for o in scene.objects if o.type == "MESH" and any(m.type == "ARMATURE" and m.object for m in o.modifiers)}
if rigged:
    bpy.context.view_layer.update()
    dg = bpy.context.evaluated_depsgraph_get()
    geo = {}  # object name -> [(world vertices, polygons)], every instance
    for inst in dg.object_instances:
        ob = inst.object
        if ob.type != "MESH" or any(k in ob.name.lower() for k in SKIP_STRAY):
            continue
        me = ob.to_mesh()
        mw = inst.matrix_world.copy()
        geo.setdefault(ob.original.name, []).append(([mw @ v.co for v in me.vertices], [tuple(p.vertices) for p in me.polygons],
                                                     [tuple(e.vertices) for e in me.edges], inst.is_instance))
        ob.to_mesh_clear()

    def grown(points, g=0.05):
        return ([min(p[i] for p in points) - g for i in range(3)], [max(p[i] for p in points) + g for i in range(3)])

    def meet(a, b):
        return all(a[0][i] <= b[1][i] and b[0][i] <= a[1][i] for i in range(3))

    for name in rigged:
        mine = [x for x in geo.get(name, []) if not x[3]]
        if len(mine) != 1 or len(mine[0][0]) != len(scene.objects[name].data.vertices):
            continue
        vs, _, edges, _ = mine[0]
        ov, of = [], []
        for other, lst in geo.items():
            if other == name:
                continue
            for v2, f2, _, _ in lst:
                base = len(ov)
                ov += v2
                of += [tuple(base + i for i in f) for f in f2]
        if not of:
            continue
        tree = BVHTree.FromPolygons(ov, of)
        # pieces (connected vertices), then groups of pieces whose boxes meet
        nbr = [[] for _ in vs]
        for i, j in edges:
            nbr[i].append(j); nbr[j].append(i)
        seen, isles = set(), []
        for s0 in range(len(vs)):
            if s0 in seen:
                continue
            isl, stack = [], [s0]
            seen.add(s0)
            while stack:
                x = stack.pop()
                isl.append(x)
                for y in nbr[x]:
                    if y not in seen:
                        seen.add(y); stack.append(y)
            isles.append((isl, grown([vs[i] for i in isl])))
        group = list(range(len(isles)))
        def root(i):
            while group[i] != i:
                group[i] = group[group[i]]; i = group[i]
            return i
        for i in range(len(isles)):
            for j in range(i + 1, len(isles)):
                if meet(isles[i][1], isles[j][1]):
                    group[root(i)] = root(j)
        groups = {}
        for i, (isl, _) in enumerate(isles):
            groups.setdefault(root(i), []).extend(isl)
        drop = []
        for pts in groups.values():
            if not any(tree.find_nearest(vs[i], 0.05)[0] is not None for i in pts):
                drop += pts
        o = scene.objects[name]
        if drop and len(drop) < len(o.data.vertices):
            bm = bmesh.new()
            bm.from_mesh(o.data)
            bm.verts.ensure_lookup_table()
            bmesh.ops.delete(bm, geom=[bm.verts[i] for i in drop], context="VERTS")
            bm.to_mesh(o.data)
            bm.free()
            print(f"[rig] {name}: {len(drop)} stray vertices dropped")

# ---------------------------------------------------------------- materials, as the add-on builds them
NEUTRAL = "palette/wikelo_neutral"

def scene_palette(root):
    """The palette scene.json gives the package (a paint variant's, "Black01"), where the root has none
    set: StarBreaker 0.4.0 writes it there but leaves the Blender root's palette empty."""
    import json
    base, scene_path = root.get("starbreaker_export_root"), root.get("starbreaker_scene_path")
    try:
        return json.load(open(os.path.join(base, scene_path)))["root_entity"].get("palette_id") or None
    except Exception:
        return None

def neutral_palette(root):
    """Armour and helmets export with no palette, but a helmet's shell and visor read one (the game
    tints them from the wearer). The add-on then refuses them (pink). Give such a package a neutral
    palette, white tints and clear glass, as the materials' own authored tints are, and use it."""
    scene_path = root.get("starbreaker_scene_path")
    base = root.get("starbreaker_export_root")
    if not scene_path or not base:
        return None
    path = os.path.join(base, os.path.dirname(scene_path), "palettes.json")
    try:
        import json
        data = json.load(open(path)) if os.path.exists(path) else {"palettes": [], "version": 1}
        others = [p for p in data.get("palettes", []) if p.get("id") != NEUTRAL]
        if others:
            return None  # it has palettes of its own: leave it as it is
        white = [1.0, 1.0, 1.0]
        finish = {"glossiness": 0.7, "specular": [0.04, 0.04, 0.04]}  # a plain dielectric
        data["palettes"] = [{
            "id": NEUTRAL, "source_name": "wikelo_neutral", "display_name": None,
            "primary": white, "secondary": white, "tertiary": white, "glass": white,
            "finish": {k: dict(finish) for k in ("primary", "secondary", "tertiary", "glass")},
            "decal": {"red": white, "green": white, "blue": white, "export_path": None, "source_path": None},
        }]
        json.dump(data, open(path, "w"), indent=1)
        return NEUTRAL
    except Exception as e:
        print("[materials] no neutral palette:", e)
        return None

def finished(root):
    """StarBreaker 0.4.1 and later: the export has made the materials, nothing to rebuild."""
    import json
    try:
        return bool(json.loads(root.get("starbreaker_ready") or "{}").get("materials"))
    except Exception:
        return False

def wear_variant(root):
    """A paint variant (Inquisitor Black): StarBreaker 0.4.1 makes its materials but leaves the parts on
    the base paint's. Put each part's own variant material on it."""
    import json
    try:
        base = root.get("starbreaker_export_root") or export_root(bpy.data.filepath)
        ent = json.load(open(os.path.join(base, root["starbreaker_scene_path"])))["root_entity"]
    except Exception as e:
        print("[materials] no scene.json for the paint:", e)
        return
    mtl, side = ent.get("material_path") or "", ent.get("material_sidecar") or ""
    want = mtl[:-4].lower() + "_tex"
    if not mtl.lower().endswith(".mtl") or side.lower().startswith(want):
        return
    sub = lambda m: m.name.split(":", 1)[-1].split(".")[0]
    of = lambda m: str(m.get("starbreaker_material_sidecar", "")).replace("\\", "/").lower()
    paint = {sub(m): m for m in bpy.data.materials if m.get("starbreaker_material_writer") and of(m).startswith(want)}
    moved = 0
    for o in root.children_recursive:
        for slot in getattr(o, "material_slots", []):
            m = slot.material
            if m and of(m) == side.lower() and sub(m) in paint:
                slot.material = paint[sub(m)]
                moved += 1
    print(f"[materials] paint variant {os.path.basename(mtl)}: {moved} slots")

HOLO = 0  # Wikelo's cubes: their hologram, rebuilt here (the add-on can't), with its own light and view
try:
    packages = [o for o in bpy.data.objects if o.get(ROOT)]
    roots = [o for o in packages if not finished(o)]
    for o in packages:
        if o not in roots:
            wear_variant(o)
    if len(roots) < len(packages):
        print(f"[materials] {len(packages) - len(roots)} package(s) with the export's own")
    if roots:  # an older export: only an add-on up to 0.4.0 can build these
        import addon_utils
        addon_utils.enable("starbreaker_addon", default_set=True, persistent=False)
        from starbreaker_addon.runtime.package_ops import refresh_materials_for_package_root
    # a paint variant (a weapon's geometryTags, "engraved01"): StarBreaker 0.4.0 names the variant's
    # material in scene.json but leaves its objects on the base material's sidecar; point them at the
    # variant's, so the add-on builds its paint
    import json
    for r in roots:
        base_dir = r.get("starbreaker_export_root")
        scene_path = r.get("starbreaker_scene_path")
        if not base_dir or not scene_path:
            continue
        try:
            ent = json.load(open(os.path.join(base_dir, scene_path)))["root_entity"]
        except Exception:
            continue
        mtl, old_side = ent.get("material_path") or "", ent.get("material_sidecar") or ""
        if not mtl.lower().endswith(".mtl") or not old_side:
            continue
        new_side = mtl[:-4] + "_TEX2.materials.json"
        if new_side.lower() == old_side.lower() or not os.path.exists(os.path.join(base_dir, new_side)):
            continue
        # a newer StarBreaker paints some variants itself (the ATLS suits): the base file then repeats the
        # variant's material names after its own, and the parts use those; swapping would lose them
        def names(f):
            return [x.get("submaterial_name") for x in json.load(open(os.path.join(base_dir, f)))["submaterials"]]
        try:
            base_names, variant_names = names(old_side), names(new_side)
        except Exception:
            continue
        if set(base_names[len(variant_names):]) & set(variant_names):
            continue
        moved = 0
        for x in list(bpy.data.objects) + list(bpy.data.materials):
            if str(x.get("starbreaker_material_sidecar", "")).lower() == old_side.lower():
                x["starbreaker_material_sidecar"] = new_side
                moved += 1
        print(f"[materials] paint variant {os.path.basename(mtl)}: {moved} parts")
    for r in roots:
        pal = r.get("starbreaker_palette_id", "") or scene_palette(r) or neutral_palette(r)
        refresh_materials_for_package_root(bpy.context, r, pal if isinstance(pal, str) else None)
    print(f"[materials] rebuilt for {len(roots)} package(s)")
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    sys.dont_write_bytecode = True
    from wikelo_hologram import holo
    HOLO = holo()
    # what the add-on can't build would show the missing-data pink (a sight's lens and the Wikelo Favor's
    # glowing faces read values the game sets while you play; some exports lack a layer): a plain stand-in,
    # clear glass for glass, else a neutral grey (near black where the material is named black)
    for m in bpy.data.materials:
        if m.get("starbreaker_material_source") != "missing_data" or m.get("wikelo_hologram"):
            continue
        glass = "glass" in str(m.get("starbreaker_shader_family", "")).lower() or "glass" in m.name.lower()
        dark = "black" in m.name.lower()
        m.use_nodes = True
        nt = m.node_tree
        nt.nodes.clear()
        node_out = nt.nodes.new("ShaderNodeOutputMaterial")
        bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
        if glass:
            bsdf.inputs["Base Color"].default_value = (0.06, 0.08, 0.09, 1.0)
            bsdf.inputs["Roughness"].default_value = 0.04
            bsdf.inputs["IOR"].default_value = 1.5
            for name in ("Transmission Weight", "Transmission"):
                if name in bsdf.inputs:
                    bsdf.inputs[name].default_value = 0.85
                    break
        else:
            g = 0.025 if dark else 0.18
            bsdf.inputs["Base Color"].default_value = (g, g, g, 1.0)
            bsdf.inputs["Roughness"].default_value = 0.45
            bsdf.inputs["Metallic"].default_value = 0.6
        nt.links.new(bsdf.outputs[0], node_out.inputs[0])
        print(f"[materials] {m.name}: plain {'glass' if glass else 'stand-in'} (missing data)")
except Exception as e:
    print("[materials] not rebuilt:", e)

# ---------------------------------------------------------------- what to frame
# the meshes that render, instances included (packages place their parts as collection instances),
# minus the add-on's helpers (shield, probe, collision ...)
SKIP = ("shield", "probe", "collision", "proxy", "nodraw", "occluder", "decal_proj")  # (not "light_": light armour is named so)
for o in scene.objects:
    if o.type == "LIGHT":
        o.hide_render = True  # the model's own lamps: the studio lights it
deps = bpy.context.evaluated_depsgraph_get()
pts, meshes = [], 0
for inst in deps.object_instances:
    ob = inst.object
    if ob.type != "MESH" or any(k in ob.name.lower() for k in SKIP):
        continue
    meshes += 1
    m = inst.matrix_world.copy()
    pts += [m @ Vector(c) for c in ob.bound_box]
if not pts:
    sys.exit("nothing to render")
lo = Vector((min(p.x for p in pts), min(p.y for p in pts), min(p.z for p in pts)))
hi = Vector((max(p.x for p in pts), max(p.y for p in pts), max(p.z for p in pts)))
centre, extent = (lo + hi) / 2, hi - lo
radius = max(extent.length / 2, 0.05)

# ---------------------------------------------------------------- a symbol on the side (--decal)
# on the -X side's flat square (a cargo box's plain panel, the side the 3/4 view sees on its right):
# rays find the panel's face and how far it stays flat around the middle; the symbol fills 80% of it
if decal and os.path.exists(decal):
    bpy.context.view_layer.update()
    dg = bpy.context.evaluated_depsgraph_get()
    def depth(y, z):
        hit, loc, *_ = scene.ray_cast(dg, Vector((lo.x - 1.0, y, z)), Vector((1.0, 0.0, 0.0)))
        return loc.x if hit else None
    x0 = depth(centre.y, centre.z)
    if x0 is not None:
        step = min(extent.y, extent.z) / 200
        def reach(dy, dz):
            n = 0
            while n < 100:
                x = depth(centre.y + dy * step * (n + 1), centre.z + dz * step * (n + 1))
                if x is None or abs(x - x0) > 0.004:
                    break
                n += 1
            return n * step
        half = min(reach(1, 0), reach(-1, 0), reach(0, 1), reach(0, -1))
        cy = centre.y + (reach(1, 0) - reach(-1, 0)) / 2
        cz = centre.z + (reach(0, 1) - reach(0, -1)) / 2
        side_size = max(half * 2 * 0.8, 0.05)
        img = bpy.data.images.load(os.path.abspath(decal))
        bpy.ops.mesh.primitive_plane_add(size=side_size, location=(x0 - 0.003, cy, cz))
        plane = bpy.context.active_object
        plane.rotation_euler = (math.radians(90), 0, math.radians(-90))  # facing -X, upright
        m = bpy.data.materials.new("commodity_symbol")
        m.use_nodes = True
        nt = m.node_tree
        nt.nodes.clear()
        o = nt.nodes.new("ShaderNodeOutputMaterial")
        tex = nt.nodes.new("ShaderNodeTexImage"); tex.image = img
        bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
        bsdf.inputs["Base Color"].default_value = (*decal_colour, 1.0)
        bsdf.inputs["Roughness"].default_value = 0.5
        mix = nt.nodes.new("ShaderNodeMixShader")
        clear = nt.nodes.new("ShaderNodeBsdfTransparent")
        nt.links.new(tex.outputs["Alpha"], mix.inputs[0])
        nt.links.new(clear.outputs[0], mix.inputs[1])
        nt.links.new(bsdf.outputs[0], mix.inputs[2])
        nt.links.new(mix.outputs[0], o.inputs[0])
        plane.data.materials.append(m)
        print(f"[decal] {os.path.basename(decal)} on the -X square: {half * 2:.2f} m, symbol {side_size:.2f} m")
    else:
        print("[decal] no -X face found")

# ---------------------------------------------------------------- one view: camera, light, framing, render
cam = bpy.data.objects.new("wikelo_cam", bpy.data.cameras.new("wikelo_cam"))
scene.collection.objects.link(cam)
scene.camera = cam
lamps, seen = [], {}
target = out

def shoot(view_turn, target_file):
    """The model from this side (degrees round from the 3/4 front view) into target_file."""
    global target
    target = target_file
    for o in lamps:
        bpy.data.objects.remove(o)
    lamps.clear()
    # a 3/4 view from the front left, a little above
    # Star Citizen ships face +Y; an upright model (armour, a suit) is taller than it is long
    upright = extent.z > max(extent.x, extent.y) * 1.2
    az, el = (math.radians(-35), math.radians(8)) if upright else (math.radians(-38), math.radians(30 if HOLO else 22))
    az += math.radians(view_turn + (18 if HOLO else 0))
    d = Vector((math.sin(az) * math.cos(el), math.cos(az) * math.cos(el), math.sin(el)))
    cam_data = cam.data
    cam_data.lens, cam_data.shift_x, cam_data.shift_y = 70, 0.0, 0.0
    aspect = size[0] / size[1]
    half_fov = math.atan(cam_data.sensor_width / 2 / cam_data.lens) / max(1.0, 1.0 / aspect)
    dist = radius / math.sin(half_fov) * (1.05 if upright else 0.98)
    cam.location = centre + d * dist
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    cam_data.clip_start, cam_data.clip_end = dist / 1000, dist + radius * 4

    # studio light, scaled to the model
    def area(name, direction, power, colour, scale):
        ld = bpy.data.lights.new(name, "AREA")
        ld.energy = power * radius * radius * (4 if HOLO else 1)
        ld.size = radius * scale
        ld.color = (1.0, 0.93, 0.85) if HOLO else colour
        o = bpy.data.objects.new(name, ld)
        scene.collection.objects.link(o)
        lamps.append(o)
        v = Vector(direction).normalized()
        o.location = centre + v * radius * 4
        o.rotation_euler = (-v).to_track_quat("-Z", "Y").to_euler()

    side = Vector((math.cos(az), -math.sin(az), 0))  # the camera's right, on the ground
    area("key", d * 0.6 - side * 0.8 + Vector((0, 0, 0.9)), 110, (1.0, 0.96, 0.90), 1.6)
    area("rim", -d * 0.9 + side * 0.7 + Vector((0, 0, 0.5)), 80, (0.55, 0.75, 1.0), 1.0)
    area("fill", d * 0.8 + side * 0.9 - Vector((0, 0, 0.2)), 35, (0.80, 0.88, 1.0), 2.4)


    seen.clear()
    scene.view_settings.exposure = 0.0
    big = max(size)
    for _ in range(8):
        box = visible_box()
        if not box:
            break
        x0, x1, y0, y1 = box
        if min(x0, y0) < 0.01 or max(x1, y1) > 0.99:  # cut off: its real size isn't known yet, so step back first
            cam_data.lens *= 0.7
            cam_data.shift_x *= 0.7
            cam_data.shift_y *= 0.7
            continue
        cam_data.shift_x += ((x0 + x1) / 2 - 0.5) * size[0] / big
        cam_data.shift_y += ((y0 + y1) / 2 - 0.5) * size[1] / big
        zoom = min(0.86 / max(x1 - x0, 1e-3), 0.86 / max(y1 - y0, 1e-3))
        cam_data.lens *= zoom
        cam_data.shift_x *= zoom
        cam_data.shift_y *= zoom
        if abs(zoom - 1) < 0.03 and abs((x0 + x1) / 2 - 0.5) < 0.02 and abs((y0 + y1) / 2 - 0.5) < 0.02:
            break

    # exposure: a dark model (black guns) brightened towards a median of 0.2, at most 2 stops; a bright one left
    if seen.get("light") and not HOLO:
        scene.view_settings.exposure = max(0.0, min(2.0, math.log2(0.20 / max(seen["light"], 1e-3))))
        print(f"[light] median {seen['light']:.3f}, exposure {scene.view_settings.exposure:+.2f}")

    r.filepath = target
    bpy.ops.render.render(write_still=True)
    if HOLO:
        print("[hologram]", flush=True)  # render_wikelo_rewards.py adds its glow
    print(f"[done] {target}  ({meshes} meshes, {extent.x:.1f} x {extent.y:.1f} x {extent.z:.1f} m)", flush=True)


world = bpy.data.worlds.new("wikelo_world")
world.use_nodes = True
bg = world.node_tree.nodes.get("Background")
bg.inputs[0].default_value = (0.09, 0.11, 0.14, 1)
bg.inputs[1].default_value = 0.6
scene.world = world

# ---------------------------------------------------------------- render
r = scene.render
r.engine = "CYCLES"
r.resolution_x, r.resolution_y, r.resolution_percentage = size[0], size[1], 100
r.film_transparent = True
r.image_settings.file_format = "PNG"
r.image_settings.color_mode = "RGBA"
r.filepath = out
scene.cycles.samples = samples
scene.cycles.use_denoising = True
scene.view_settings.view_transform = "AgX"
scene.view_settings.look = "AgX - Medium High Contrast"
if HOLO:  # the hologram's own colours, not toned down
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"
try:
    prefs = bpy.context.preferences.addons["cycles"].preferences
    prefs.compute_device_type = "OPTIX"
    prefs.get_devices()
    for dev in prefs.devices:
        dev.use = True
    scene.cycles.device = "GPU"
except Exception as e:
    print("[render] on the CPU:", e)
os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)


# ---------------------------------------------------------------- framing, from what really shows
# Boxes can't be trusted (a model carries invisible helpers far out), so: a tiny quick render,
# the box of its visible pixels, then the view moved onto it and zoomed to fill 86% (twice).
def visible_box():
    keep = (r.resolution_percentage, scene.cycles.samples, scene.cycles.use_denoising, r.filepath)
    r.resolution_percentage, scene.cycles.samples, scene.cycles.use_denoising = 25, 6, False
    tmp = os.path.abspath(target) + ".trial.png"
    r.filepath = tmp
    bpy.ops.render.render(write_still=True)
    r.resolution_percentage, scene.cycles.samples, scene.cycles.use_denoising, r.filepath = keep
    img = bpy.data.images.load(tmp)
    w, h = img.size
    px = img.pixels[:]
    bpy.data.images.remove(img)
    os.remove(tmp)
    xs, ys, light = [], [], []
    for y in range(h):
        row = y * w * 4
        for x in range(w):
            if px[row + x * 4 + 3] > 0.03:
                xs.append(x); ys.append(y)
                i = row + x * 4
                light.append(0.2126 * px[i] + 0.7152 * px[i + 1] + 0.0722 * px[i + 2])
    if not xs:
        return None
    seen["light"] = sorted(light)[len(light) // 2]  # the model's median brightness, as shown
    return min(xs) / w, (max(xs) + 1) / w, min(ys) / h, (max(ys) + 1) / h


shoot(turn, out)
for deg, file in views:
    shoot(deg, file)

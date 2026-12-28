"""The hologram on Wikelo's cubes (Illum %HOLOGRAPHIC_PROJECTION), which StarBreaker can't translate: rebuilt from the
material's own texture, tint (Diffuse) and HoloDevice* values. The look (scan lines, brightness) is matched by eye to an in-game picture."""
import bpy, json, os
def holo(strength=1.45, lines=48.0):
    n = 0
    for m in bpy.data.materials:
        kind = 'pom' if ':decal_pom' in m.name else 'lamp' if ':decal_diffuse' in m.name else None
        if 'puzzle_cube_1' not in m.name or not kind: continue
        side = m.get('starbreaker_material_sidecar'); root = next(o for o in bpy.data.objects if o.get('starbreaker_export_root'))['starbreaker_export_root']
        sub = {s['submaterial_name']: s for s in json.load(open(os.path.join(root, side)))['submaterials']}['decal_pom' if kind == 'pom' else 'decal_diffuse']
        tint = [float(x) for x in next(a['value'] for a in sub['authored_attributes'] if a['name'] == 'Diffuse').split(',')]
        tint = [0.76 * x / max(tint) + 0.24 for x in tint] if tint[2] else [1.5, 0.13, 0.09]; p = sub['public_params']
        img = bpy.data.images.load(os.path.join(root, sub['texture_slots'][0]['export_path']), check_existing=True)
        m.use_nodes = True; nt = m.node_tree; nt.nodes.clear(); N = nt.nodes.new; L = nt.links.new
        def math(op, a, b=None, clamp=False):
            x = N('ShaderNodeMath'); x.operation = op; x.use_clamp = clamp
            for i, v in enumerate((a, b)):
                if v is None: continue
                if isinstance(v, (int, float)): x.inputs[i].default_value = v
                else: L(v, x.inputs[i])
            return x.outputs[0]
        out = N('ShaderNodeOutputMaterial'); tex = N('ShaderNodeTexImage'); tex.image = img; tex.extension = 'EXTEND'
        em = N('ShaderNodeEmission'); mix = N('ShaderNodeMixShader'); clear = N('ShaderNodeBsdfTransparent')
        mul = N('ShaderNodeMix'); mul.data_type = 'RGBA'; mul.blend_type = 'MULTIPLY'; mul.inputs['Factor'].default_value = 1
        cs = [s for s in mul.inputs if s.type == 'RGBA']; L(tex.outputs['Color'], cs[0]); cs[1].default_value = (*tint, 1)
        L([s for s in mul.outputs if s.type == 'RGBA'][0], em.inputs[0]); alpha = tex.outputs['Alpha']
        if kind == 'pom':
            uv = N('ShaderNodeUVMap'); sep = N('ShaderNodeSeparateXYZ'); L(uv.outputs[0], sep.inputs[0])
            wave = math('SINE', math('MULTIPLY', sep.outputs[1], lines * 6.2832))
            amt = p["HoloDeviceInterferenceAmount"] * 0.7
            scan = math('ADD', math('MULTIPLY', wave, amt / 2), 1 - amt / 2)      # 1-amount .. 1
            L(math('MULTIPLY', scan, strength), em.inputs[1])
            a = math('MULTIPLY', alpha, p['HoloDeviceOpacity'], clamp=True)
            lw = N('ShaderNodeLayerWeight'); lw.inputs[0].default_value = 0.5   # fades edge-on
            edge = math('SUBTRACT', 1.0, math('POWER', lw.outputs['Facing'], p['HoloDeviceEdgeTransparency']))
            alpha = math('MULTIPLY', a, edge, clamp=True)
        else:
            em.inputs[1].default_value = strength * 1.5
        L(alpha, mix.inputs[0]); L(clear.outputs[0], mix.inputs[1]); L(em.outputs[0], mix.inputs[2]); L(mix.outputs[0], out.inputs[0]); n += 1
        m['wikelo_hologram'] = True
        print('[holo]', m.name, kind, [round(x, 2) for x in tint])
    return n

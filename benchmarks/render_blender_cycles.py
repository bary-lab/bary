"""
Official Blender 5.3.1 Cycles (Apple Silicon Metal GPU) A/B Benchmark Renderer.
Loads the EXACT SAME .glb geometry + physical camera/lights/materials JSON manifest
exported by Bary Studio v2.0 Cinema Engine, renders on the exact same Apple M1 GPU with
Cycles Metal + OpenImageDenoise + AgX Punchy, and logs fair wall-clock timings!

Usage:
  blender --background --python benchmarks/render_blender_cycles.py -- all
  blender --background --python benchmarks/render_blender_cycles.py -- case_a_perfume
"""
import bpy
import json
import math
import os
import sys
import time
from mathutils import Vector, Matrix


def p2b_point(p):
    """Convert Bary Studio / glTF Y-up point (x, y, z) -> Blender Z-up point (x, -z, y)."""
    return Vector((float(p[0]), -float(p[2]), float(p[1])))


def p2b_dir(d):
    """Convert Bary Studio / glTF Y-up direction -> Blender Z-up direction."""
    return Vector((float(d[0]), -float(d[2]), float(d[1]))).normalized()


def srgb_to_lin(c):
    return pow(max(0.0, min(1.0, float(c))), 2.2)


def configure_cycles_metal(scene, width, height, samples, max_bounces, exposure):
    scene.render.engine = 'CYCLES'
    prefs = bpy.context.preferences.addons['cycles'].preferences
    prefs.compute_device_type = 'METAL'
    prefs.get_devices()
    gpu_names = []
    for dev in prefs.devices:
        if dev.type == 'METAL':
            dev.use = True
            gpu_names.append(dev.name)
        else:
            dev.use = False
    scene.cycles.device = 'GPU' if gpu_names else 'CPU'
    scene.cycles.samples = int(samples)
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = True
    scene.cycles.denoiser = 'OPENIMAGEDENOISE'
    scene.cycles.max_bounces = int(max_bounces)
    scene.cycles.diffuse_bounces = min(4, int(max_bounces))
    scene.cycles.glossy_bounces = min(4, int(max_bounces))
    scene.cycles.transmission_bounces = max(6, int(max_bounces))
    scene.cycles.volume_bounces = 1
    scene.cycles.sample_clamp_indirect = 10.0

    scene.render.resolution_x = int(width)
    scene.render.resolution_y = int(height)
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGBA'

    # Blender AgX Punchy color management (matching Bary Studio v2.0 AgX Punchy!)
    scene.view_settings.view_transform = 'AgX'
    try:
        scene.view_settings.look = 'AgX - Punchy'
    except Exception:
        scene.view_settings.look = 'None'
    # Convert linear multiplier to photographic EV stops
    scene.view_settings.exposure = math.log2(max(float(exposure), 0.05))
    return gpu_names


def set_input_safe(node, names, value):
    for n in names:
        if n in node.inputs:
            node.inputs[n].default_value = value
            return node.inputs[n]
    return None


def build_blender_material(mdef):
    mat = bpy.data.materials.new(name=mdef["name"])
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new('ShaderNodeOutputMaterial')
    bsdf = nt.nodes.new('ShaderNodeBsdfPrincipled')
    nt.links.new(bsdf.outputs['BSDF'], out.inputs['Surface'])

    bc = [srgb_to_lin(c) for c in mdef["base_color"][:3]] + [1.0]
    set_input_safe(bsdf, ['Base Color'], bc)
    set_input_safe(bsdf, ['Metallic'], float(mdef["metallic"]))
    set_input_safe(bsdf, ['Roughness'], float(mdef["roughness"]))
    set_input_safe(bsdf, ['IOR'], float(mdef["ior"]))
    set_input_safe(bsdf, ['Transmission Weight', 'Transmission'], float(mdef["transmission"]))
    set_input_safe(bsdf, ['Coat Weight', 'Clearcoat'], float(mdef["clearcoat"]))
    set_input_safe(bsdf, ['Coat Roughness', 'Clearcoat Roughness'], float(mdef["clearcoat_roughness"]))
    set_input_safe(bsdf, ['Anisotropic'], float(mdef["anisotropy"]))
    set_input_safe(bsdf, ['Sheen Weight', 'Sheen'], float(mdef["sheen"]))

    if float(mdef.get("subsurface", 0.0)) > 0.01:
        set_input_safe(bsdf, ['Subsurface Weight', 'Subsurface'], float(mdef["subsurface"]))
        set_input_safe(bsdf, ['Subsurface Scale'], 0.06)
        sr = mdef.get("subsurface_radius", [1.0, 0.35, 0.18])
        set_input_safe(bsdf, ['Subsurface Radius'], (float(sr[0]), float(sr[1]), float(sr[2])))

    # Beer-Lambert Volume Absorption for colored perfume liquid & crystal glass!
    if float(mdef["transmission"]) > 0.5:
        ac = [srgb_to_lin(c) for c in mdef.get("absorption_color", [1.0, 1.0, 1.0])]
        ad = max(float(mdef.get("absorption_distance", 1.0)), 0.02)
        if min(ac) < 0.98:
            vol = nt.nodes.new('ShaderNodeVolumeAbsorption')
            vol.inputs['Color'].default_value = (ac[0], ac[1], ac[2], 1.0)
            vol.inputs['Density'].default_value = 1.0 / ad
            nt.links.new(vol.outputs['Volume'], out.inputs['Volume'])

    # Matching Procedural 3D Micro-Surface Nodes (Marble, Oak Wood, Brushed Metal, Wet Asphalt, Plaster, Fabric)
    proc = mdef.get("procedural_surface", {"type": "none"})
    ptype = proc.get("type", "none") if isinstance(proc, dict) else "none"
    if ptype != "none":
        tc = nt.nodes.new('ShaderNodeTexCoord')
        coord_out = tc.outputs['Object']
        if ptype == "marble_veins":
            wave = nt.nodes.new('ShaderNodeTexWave')
            wave.wave_type = 'BANDS'
            wave.inputs['Scale'].default_value = float(proc.get("scale", 2.2)) * 0.75
            wave.inputs['Distortion'].default_value = float(proc.get("detail", 4.5)) * 1.4
            wave.inputs['Detail'].default_value = 6.0
            nt.links.new(coord_out, wave.inputs['Vector'])
            ramp = nt.nodes.new('ShaderNodeValToRGB')
            ramp.color_ramp.elements[0].position = 0.0
            ramp.color_ramp.elements[0].color = (0.0, 0.0, 0.0, 1.0)
            ramp.color_ramp.elements[1].position = 0.28
            ramp.color_ramp.elements[1].color = (1.0, 1.0, 1.0, 1.0)
            nt.links.new(wave.outputs['Fac'], ramp.inputs['Fac'])
            mix = nt.nodes.new('ShaderNodeMix')
            mix.data_type = 'RGBA'
            sec = [srgb_to_lin(c) for c in proc.get("secondary_color", [0.4, 0.4, 0.4])] + [1.0]
            mix.inputs['A'].default_value = sec
            mix.inputs['B'].default_value = bc
            nt.links.new(ramp.outputs['Color'], mix.inputs['Factor'])
            nt.links.new(mix.outputs['Result'], bsdf.inputs['Base Color'])
            bump = nt.nodes.new('ShaderNodeBump')
            bump.inputs['Strength'].default_value = float(proc.get("bump_strength", 0.05))
            nt.links.new(wave.outputs['Fac'], bump.inputs['Height'])
            nt.links.new(bump.outputs['Normal'], bsdf.inputs['Normal'])
        elif ptype == "oak_wood":
            mapping = nt.nodes.new('ShaderNodeMapping')
            mapping.inputs['Scale'].default_value = (4.5, 0.8, 1.0)
            nt.links.new(coord_out, mapping.inputs['Vector'])
            noise = nt.nodes.new('ShaderNodeTexNoise')
            noise.inputs['Scale'].default_value = float(proc.get("scale", 3.8)) * 1.4
            noise.inputs['Detail'].default_value = 8.0
            noise.inputs['Distortion'].default_value = 1.6
            nt.links.new(mapping.outputs['Vector'], noise.inputs['Vector'])
            mix = nt.nodes.new('ShaderNodeMix')
            mix.data_type = 'RGBA'
            sec = [srgb_to_lin(c) for c in proc.get("secondary_color", [0.3, 0.2, 0.1])] + [1.0]
            mix.inputs['A'].default_value = sec
            mix.inputs['B'].default_value = bc
            nt.links.new(noise.outputs['Fac'], mix.inputs['Factor'])
            nt.links.new(mix.outputs['Result'], bsdf.inputs['Base Color'])
            bump = nt.nodes.new('ShaderNodeBump')
            bump.inputs['Strength'].default_value = float(proc.get("bump_strength", 0.1))
            nt.links.new(noise.outputs['Fac'], bump.inputs['Height'])
            nt.links.new(bump.outputs['Normal'], bsdf.inputs['Normal'])
        elif ptype == "wet_asphalt":
            # Large rain puddles (smooth mirror) + bumpy dark asphalt gravel!
            puddle_n = nt.nodes.new('ShaderNodeTexNoise')
            puddle_n.inputs['Scale'].default_value = 0.55
            puddle_n.inputs['Detail'].default_value = 5.0
            nt.links.new(tc.outputs['Object'], puddle_n.inputs['Vector'])
            ramp = nt.nodes.new('ShaderNodeValToRGB')
            t = float(proc.get("puddle_threshold", 0.45))
            ramp.color_ramp.elements[0].position = max(0.05, t - 0.06)
            ramp.color_ramp.elements[0].color = (0.48, 0.48, 0.48, 1.0)
            ramp.color_ramp.elements[1].position = min(0.95, t + 0.06)
            ramp.color_ramp.elements[1].color = (0.012, 0.012, 0.012, 1.0)
            nt.links.new(puddle_n.outputs['Fac'], ramp.inputs['Fac'])
            nt.links.new(ramp.outputs['Color'], bsdf.inputs['Roughness'])
            grain = nt.nodes.new('ShaderNodeTexNoise')
            grain.inputs['Scale'].default_value = float(proc.get("grain_scale", 16.0))
            grain.inputs['Detail'].default_value = 8.0
            nt.links.new(tc.outputs['Object'], grain.inputs['Vector'])
            bump = nt.nodes.new('ShaderNodeBump')
            bump.inputs['Strength'].default_value = float(proc.get("bump_strength", 0.22)) * 0.5
            nt.links.new(grain.outputs['Fac'], bump.inputs['Height'])
            nt.links.new(bump.outputs['Normal'], bsdf.inputs['Normal'])
        elif ptype in ("plaster_stucco", "fabric_weave", "brushed_metal", "micro_scratches"):
            noise = nt.nodes.new('ShaderNodeTexNoise')
            noise.inputs['Scale'].default_value = float(proc.get("scale", proc.get("streak_scale", 6.0)))
            noise.inputs['Detail'].default_value = 6.0
            nt.links.new(coord_out, noise.inputs['Vector'])
            bump = nt.nodes.new('ShaderNodeBump')
            bump.inputs['Strength'].default_value = float(proc.get("bump_strength", 0.06))
            nt.links.new(noise.outputs['Fac'], bump.inputs['Height'])
            nt.links.new(bump.outputs['Normal'], bsdf.inputs['Normal'])
            if "secondary_color" in proc:
                mix = nt.nodes.new('ShaderNodeMix')
                mix.data_type = 'RGBA'
                sec = [srgb_to_lin(c) for c in proc["secondary_color"]] + [1.0]
                mix.inputs['A'].default_value = sec
                mix.inputs['B'].default_value = bc
                nt.links.new(noise.outputs['Fac'], mix.inputs['Factor'])
                nt.links.new(mix.outputs['Result'], bsdf.inputs['Base Color'])
    return mat


def setup_world(scene, env):
    world = bpy.data.worlds.new("CinemaWorld")
    scene.world = world
    world.use_nodes = True
    nt = world.node_tree
    nt.nodes.clear()
    out = nt.nodes.new('ShaderNodeOutputWorld')
    bg = nt.nodes.new('ShaderNodeBackground')
    nt.links.new(bg.outputs['Background'], out.inputs['Surface'])

    sky_model = env.get("sky_model", "studio_gradient")
    if sky_model == "nishita_physical":
        sky = nt.nodes.new('ShaderNodeTexSky')
        # Blender 5.3 renamed NISHITA -> MULTIPLE_SCATTERING
        try:
            sky.sky_type = 'MULTIPLE_SCATTERING'
        except Exception:
            sky.sky_type = 'NISHITA'
        sky.sun_disc = True
        sky.sun_elevation = math.radians(float(env.get("sun_elevation_deg", 21.0)))
        az = float(env.get("sun_azimuth_deg", 165.0))
        sky.sun_rotation = math.radians(az - 90.0)
        if hasattr(sky, "air_density"):
            sky.air_density = 1.2
        if hasattr(sky, "dust_density"):
            sky.dust_density = float(env.get("turbidity", 3.0)) * 0.5
        if hasattr(sky, "ozone_density"):
            sky.ozone_density = 1.2
        nt.links.new(sky.outputs['Color'], bg.inputs['Color'])
        bg.inputs['Strength'].default_value = 0.65
    elif sky_model == "night_city_glow":
        bg.inputs['Color'].default_value = (0.012, 0.02, 0.045, 1.0)
        bg.inputs['Strength'].default_value = 0.35
    else:
        bg.inputs['Color'].default_value = (0.025, 0.028, 0.035, 1.0)
        bg.inputs['Strength'].default_value = float(env.get("ambient_intensity", 0.2)) * 1.2

    # Subtle bounded atmospheric volume box if fog_density > 0 (Cycles world volume is infinite!)
    fog_d = float(env.get("fog_density", 0.0))
    if fog_d > 0.0001:
        bpy.ops.mesh.primitive_cube_add(size=44.0, location=(0.0, 5.0, 4.0))
        fog_obj = bpy.context.active_object
        fog_obj.name = "AtmosphereVolumeBox"
        vmat = bpy.data.materials.new("AtmosphereVolume")
        vmat.use_nodes = True
        vnt = vmat.node_tree
        vnt.nodes.clear()
        vout = vnt.nodes.new('ShaderNodeOutputMaterial')
        vscat = vnt.nodes.new('ShaderNodeVolumeScatter')
        fa = [srgb_to_lin(c) for c in env.get("fog_albedo", [0.9, 0.9, 0.95])]
        vscat.inputs['Color'].default_value = (fa[0], fa[1], fa[2], 1.0)
        vscat.inputs['Density'].default_value = fog_d * 0.55
        vscat.inputs['Anisotropy'].default_value = float(env.get("fog_anisotropy", 0.65))
        vnt.links.new(vscat.outputs['Volume'], vout.inputs['Volume'])
        fog_obj.data.materials.append(vmat)


def add_light(scene, ldef):
    kind = ldef["kind"]
    pos = p2b_point(ldef["position"])
    direction = p2b_dir(ldef["direction"])
    col = [srgb_to_lin(c) for c in ldef["color"]]
    intensity = float(ldef["intensity"])

    if kind == "directional":
        ldata = bpy.data.lights.new(name=ldef["name"], type='SUN')
        ldata.energy = intensity * 0.7
        ldata.angle = math.radians(0.75)
    elif kind in ("rect_area", "disk_area"):
        ldata = bpy.data.lights.new(name=ldef["name"], type='AREA')
        w, h = float(ldef["size"][0]), float(ldef["size"][1])
        if kind == "disk_area":
            ldata.shape = 'DISK'
            ldata.size = w
            area = math.pi * (w * 0.5) ** 2
        else:
            ldata.shape = 'RECTANGLE'
            ldata.size = w
            ldata.size_y = h
            area = w * h
        # Convert radiance (W/sr/m²) -> Blender Cycles radiant flux (Watts = L * pi * area)
        ldata.energy = intensity * math.pi * area * 2.2
        if hasattr(ldata, "spread"):
            ldata.spread = math.radians(float(ldef.get("spread_deg", 150.0)))
    else:
        ldata = bpy.data.lights.new(name=ldef["name"], type='POINT')
        ldata.energy = intensity * 12.0

    ldata.color = (col[0], col[1], col[2])
    lobj = bpy.data.objects.new(name=ldef["name"], object_data=ldata)
    scene.collection.objects.link(lobj)
    lobj.location = pos
    # Blender lights shine along local -Z
    rot_quat = direction.to_track_quat('-Z', 'Y')
    lobj.rotation_euler = rot_quat.to_euler()
    if kind in ("rect_area", "disk_area"):
        lobj.visible_camera = bool(ldef.get("visible_to_camera", False))
    return lobj


def setup_camera(scene, cam_def):
    cdata = bpy.data.cameras.new("BenchmarkCamera")
    cdata.lens_unit = 'FOV'
    # Match vertical FOV exactly: Blender HORIZONTAL/VERTICAL sensor fit
    cdata.sensor_fit = 'VERTICAL'
    cdata.angle = math.radians(float(cam_def["fov_y_deg"]))
    ap = float(cam_def.get("aperture", 0.0))
    if ap > 0.0005:
        cdata.dof.use_dof = True
        cdata.dof.focus_distance = float(cam_def.get("focus_distance", 4.0))
        # f_stop ≈ focal_length / (2 * aperture_radius * 1000)
        cdata.dof.aperture_fstop = max(1.4, min(11.0, 0.055 / max(ap, 0.005)))
        cdata.dof.aperture_blades = 6

    cobj = bpy.data.objects.new("BenchmarkCamera", cdata)
    scene.collection.objects.link(cobj)
    pos = p2b_point(cam_def["position"])
    tgt = p2b_point(cam_def["target"])
    cobj.location = pos
    cobj.rotation_euler = (tgt - pos).to_track_quat('-Z', 'Y').to_euler()
    scene.camera = cobj
    return cobj


def run_case(out_dir, case_name, render_video_frames=0):
    manifest_path = os.path.join(out_dir, f"{case_name}_manifest.json")
    with open(manifest_path, "r") as f:
        m = json.load(f)

    t_setup0 = time.perf_counter()
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    gpus = configure_cycles_metal(
        scene, m["width"], m["height"], m["samples"], m["max_bounces"], m["environment"]["exposure"]
    )

    glb_path = os.path.join(out_dir, m["glb_path"])
    bpy.ops.import_scene.gltf(filepath=glb_path)

    # Replace imported basic glTF materials with full Cycles Principled BSDF v2 + Procedural Nodes!
    mat_by_name = {}
    for mdef in m["materials"]:
        mat_by_name[mdef["name"]] = build_blender_material(mdef)
    ent_mat_map = {e["name"]: e["material_name"] for e in m["entities"] if e.get("material_name")}

    for obj in scene.objects:
        if obj.type == 'MESH':
            mname = ent_mat_map.get(obj.name)
            if not mname:
                # Match prefix if glTF added numeric suffix
                for k, v in ent_mat_map.items():
                    if obj.name.startswith(k):
                        mname = v
                        break
            if mname and mname in mat_by_name:
                obj.data.materials.clear()
                obj.data.materials.append(mat_by_name[mname])

    setup_world(scene, m["environment"])
    for ldef in m["lights"]:
        add_light(scene, ldef)
    cam_obj = setup_camera(scene, m["camera"])
    setup_ms = (time.perf_counter() - t_setup0) * 1000.0

    # Render Hero Still
    out_png = os.path.join(out_dir, f"{case_name}_blender_cycles.png")
    scene.render.filepath = out_png
    t_r0 = time.perf_counter()
    bpy.ops.render.render(write_still=True)
    render_ms = (time.perf_counter() - t_r0) * 1000.0

    print(
        f"  [Blender 5.3 Cycles {scene.cycles.device} {gpus}] {case_name} "
        f"{m['width']}x{m['height']} @ {m['samples']} SPP: render_ms={render_ms:.1f} ms (setup={setup_ms:.1f} ms)"
    )

    video_metrics = None
    if render_video_frames > 0 and m.get("video_cameras"):
        vid_dir = os.path.join(out_dir, f"{case_name}_blender_frames")
        os.makedirs(vid_dir, exist_ok=True)
        # Match Bary Studio's 24 SPP video sample budget cleanly for apples-to-apples speed & noise comparison!
        scene.cycles.samples = 24
        cams = m["video_cameras"][:render_video_frames]
        vt0 = time.perf_counter()
        frame_times = []
        for vc in cams:
            fidx = int(vc["frame"])
            pos = p2b_point(vc["position"])
            tgt = p2b_point(vc["target"])
            cam_obj.location = pos
            cam_obj.rotation_euler = (tgt - pos).to_track_quat('-Z', 'Y').to_euler()
            scene.render.filepath = os.path.join(vid_dir, f"frame_{fidx:04d}.png")
            ft0 = time.perf_counter()
            bpy.ops.render.render(write_still=True)
            frame_times.append((time.perf_counter() - ft0) * 1000.0)
        tot_s = time.perf_counter() - vt0
        avg_ms = sum(frame_times) / max(len(frame_times), 1)
        print(
            f"  [Blender 5.3 Cycles] {case_name} Video ({len(cams)} frames @ 24 SPP): "
            f"{tot_s:.2f}s ({avg_ms:.1f} ms/frame, extrapolated 60f = {avg_ms * 60 / 1000.0:.2f}s)"
        )
        video_metrics = {
            "frames_rendered": len(cams),
            "samples_per_frame": 24,
            "total_seconds_rendered": tot_s,
            "avg_ms_per_frame": avg_ms,
            "extrapolated_60f_seconds": avg_ms * 60.0 / 1000.0,
        }

    return {
        "blender_version": bpy.app.version_string,
        "device": scene.cycles.device,
        "gpu_names": gpus,
        "width": m["width"],
        "height": m["height"],
        "samples": m["samples"],
        "setup_ms": setup_ms,
        "render_ms": render_ms,
        "total_ms": setup_ms + render_ms,
        "video": video_metrics,
    }


def main():
    argv = sys.argv
    args = argv[argv.index("--") + 1:] if "--" in argv else ["all"]
    target = args[0] if args else "all"
    vid_frames = int(args[1]) if len(args) > 1 else 60

    out_dir = os.path.abspath("benchmarks/out")
    cases = ["case_a_perfume", "case_b_archviz", "case_c_cyberpunk"] if target == "all" else [target]
    results = {}
    for c in cases:
        vf = vid_frames if c == "case_c_cyberpunk" else 0
        results[c] = run_case(out_dir, c, render_video_frames=vf)

    out_json = os.path.join(out_dir, "blender_cycles_metrics.json")
    with open(out_json, "w") as f:
        json.dump(results, f, indent=2)
    print(f"\nSaved Blender Cycles Metal metrics -> {out_json}")


if __name__ == "__main__":
    main()

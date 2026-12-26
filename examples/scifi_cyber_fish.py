#!/usr/bin/env python3
"""
Bary Studio v2.3.8+ Sci-Fi Showcase #1:
"AURELIA-IX" — Precision Articulated Mechanical Cyber-Fish (100% Pure-Native Bary MCP + bary-pro OIDN 2.5.1)

Generates a seamless looping animated WebP (`docs/assets/v24_cyber_fish_pro.webp`) demonstrating:
  - 14 articulated spline-lofted aerospace-titanium & carbon-fiber armored spine segments
  - Exposed rose-gold machined spine hubs, involute micro-gears & glowing cyan lateral-line reactors
  - Sweeping dispersive sapphire-glass dorsal, pectoral & forked caudal hydrofoil fins
  - Real-time sinusoidal swimming kinematics (traveling wave + yaw + banking roll + fin feathering)
  - Zero-BLAS-rebuild per-frame TLAS refit on Apple Metal GPU + Intel OIDN 2.5.1 + Blender 5.3.1 AgX Punchy
"""

import json
import math
import shutil
import subprocess
import sys
import time
from pathlib import Path

BARY_REPO = Path("/Users/shuai/Desktop/FE/WorkSpace/bary")


class DirectMcpClient:
    def __init__(self, binary: Path):
        self.proc = subprocess.Popen(
            [str(binary), "mcp", "--stdio", "--full-tools"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        self.req_id = 0
        self._rpc("initialize", {})

    def _rpc(self, method: str, params: dict):
        self.req_id += 1
        msg = {"jsonrpc": "2.0", "id": self.req_id, "method": method, "params": params}
        assert self.proc.stdin and self.proc.stdout
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            err = self.proc.stderr.read() if self.proc.stderr else ""
            raise RuntimeError(f"MCP closed unexpectedly: {err}")
        resp = json.loads(line)
        if resp.get("error"):
            raise RuntimeError(f"RPC error: {resp['error']}")
        return resp["result"]

    def call(self, name: str, arguments: dict):
        res = self._rpc("tools/call", {"name": name, "arguments": arguments})
        if res.get("isError"):
            raise RuntimeError(f"Tool '{name}' failed: {res['content']}")
        return json.loads(res["content"][0]["text"])

    def close(self):
        if self.proc.stdin:
            self.proc.stdin.close()
        self.proc.wait(timeout=15)


def fish_body_profile(u: float):
    """Return (half_width_z, half_height_y, dorsal_bias_y) for normalized body coord u in [0=nose, 1=tail_peduncle]."""
    # Sleek predatory biomechanical Koi / Barracuda fuselage envelope
    if u < 0.28:
        t = u / 0.28
        w = 0.04 + 0.24 * (math.sin(t * math.pi * 0.5) ** 0.78)
        h = 0.05 + 0.30 * (math.sin(t * math.pi * 0.5) ** 0.72)
    else:
        t = (u - 0.28) / 0.72
        w = 0.28 * ((1.0 - t) ** 1.25) + 0.032
        h = 0.35 * ((1.0 - t) ** 1.12) + 0.045
    bias_y = 0.04 * math.sin(u * math.pi)
    return w, h, bias_y


def make_armor_ring_stations(length: float, w0: float, h0: float, w1: float, h1: float, y_bias: float, dorsal_only: bool = False):
    """Build a beveled aerospace armor shell cross-section loft along local X in [-length/2, +length/2]."""
    n_ring = 16
    stations = []
    # 4 longitudinal stations for crisp chamfered front/rear armor lip
    specs = [
        (-length * 0.50, 0.90, 0.90),
        (-length * 0.36, 1.00, 1.00),
        (length * 0.36, 1.02, 1.02),
        (length * 0.50, 0.93, 0.93),
    ]
    for lx, sw, sh in specs:
        t = (lx / length) + 0.5  # 0 at rear (-x), 1 at front (+x)
        cw = (w1 + (w0 - w1) * t) * sw
        ch = (h1 + (h0 - h1) * t) * sh
        ring = []
        for k in range(n_ring):
            phi = (k / float(n_ring)) * math.tau
            cz = math.cos(phi)
            sy = math.sin(phi)
            # Crisp faceted biomechanical superellipse cross-section
            pz = cw * math.copysign(abs(cz) ** 0.78, cz)
            py = ch * math.copysign(abs(sy) ** 0.82, sy)
            if dorsal_only:
                py = max(py, -ch * 0.18) + y_bias
            else:
                py += y_bias
            ring.append([round(lx, 5), round(py, 5), round(pz, 5)])
        stations.append(ring)
    return stations


def make_head_stations(head_len: float = 0.56):
    """Aerodynamic sculpted cyber-fish head fairing (+X is nose tip)."""
    # From rear collar (-head_len/2) to sharp hydrodynamic prow (+head_len/2)
    slices = [
        (-head_len * 0.50, 0.255, 0.315, 0.025),
        (-head_len * 0.22, 0.242, 0.290, 0.022),
        (head_len * 0.12, 0.195, 0.225, 0.012),
        (head_len * 0.38, 0.115, 0.128, -0.005),
        (head_len * 0.50, 0.028, 0.036, -0.018),
    ]
    n_ring = 18
    stations = []
    for lx, cw, ch, yb in slices:
        ring = []
        for k in range(n_ring):
            phi = (k / float(n_ring)) * math.tau
            cz, sy = math.cos(phi), math.sin(phi)
            pz = cw * math.copysign(abs(cz) ** 0.72, cz)
            py = ch * math.copysign(abs(sy) ** 0.76, sy) + yb
            ring.append([round(lx, 5), round(py, 5), round(pz, 5)])
        stations.append(ring)
    return stations


def make_fin_blade_stations(span: float, root_chord: float, tip_chord: float, sweep_back: float, thickness: float, mirror_z: float = 1.0):
    """Swept hydrofoil fin extending along +Z*mirror_z with leading edge toward +X."""
    n_ring = 10
    stations = []
    for i, frac in enumerate([0.0, 0.32, 0.72, 1.0]):
        z = frac * span * mirror_z
        chord = root_chord * (1.0 - frac) + tip_chord * frac
        x_center = -sweep_back * (frac ** 1.25)
        th = thickness * (1.0 - 0.72 * frac)
        y_arch = -0.05 * span * (frac ** 1.4)
        ring = []
        for k in range(n_ring):
            phi = (k / float(n_ring)) * math.tau
            cx = math.cos(phi)
            sy = math.sin(phi)
            # NACA-like sharp trailing foil section
            px = x_center + cx * chord * 0.5
            py = y_arch + sy * th * 0.5 * (0.65 + 0.35 * cx)
            ring.append([round(px, 5), round(py, 5), round(z, 5)])
        stations.append(ring)
    return stations


def make_caudal_lobe_stations(sign_y: float = 1.0):
    """Dramatic swept crescent caudal fin lobe extending rearward (-X) and vertically (sign_y * Y)."""
    n_ring = 10
    stations = []
    # Root at (0,0,0), sweeping dramatically back to (-0.92, sign_y*0.68, 0)
    ctrl = [
        (0.00, sign_y * 0.03, 0.14, 0.022),
        (-0.24, sign_y * 0.22, 0.24, 0.016),
        (-0.56, sign_y * 0.46, 0.20, 0.011),
        (-0.88, sign_y * 0.66, 0.07, 0.006),
    ]
    for cx, cy, chord, thick in ctrl:
        ring = []
        for k in range(n_ring):
            phi = (k / float(n_ring)) * math.tau
            px = cx + math.cos(phi) * chord * 0.5
            py = cy + math.cos(phi) * sign_y * chord * 0.18
            pz = math.sin(phi) * thick
            ring.append([round(px, 5), round(py, 5), round(pz, 5)])
        stations.append(ring)
    return stations


def make_dorsal_sail_stations():
    """Swept futuristic dorsal fin sail along +Y."""
    n_ring = 10
    stations = []
    ctrl = [
        (0.10, 0.00, 0.72, 0.022),
        (-0.08, 0.18, 0.62, 0.015),
        (-0.30, 0.36, 0.44, 0.010),
        (-0.52, 0.48, 0.16, 0.005),
    ]
    for cx, cy, chord, thick in ctrl:
        ring = []
        for k in range(n_ring):
            phi = (k / float(n_ring)) * math.tau
            px = cx + math.cos(phi) * chord * 0.5
            py = cy
            pz = math.sin(phi) * thick
            ring.append([round(px, 5), round(py, 5), round(pz, 5)])
        stations.append(ring)
    return stations


def swim_kinematics(x_rest: float, phase: float):
    """
    Carangiform biomechanical traveling swimming wave for x_rest in [-1.45 (tail), +1.25 (head)].
    Returns (z_offset, y_bob, yaw_deg, roll_deg).
    """
    # u = 0 at nose (+1.25), u = 1 at tail peduncle (-1.35)
    u = max(0.0, min(1.35, (1.25 - x_rest) / 2.60))
    amp = 0.032 + 0.245 * (u ** 1.75)
    k = 3.85
    theta = phase - k * u
    z_off = amp * math.sin(theta)
    # Analytical spatial derivative dz/dx for natural articulated yaw alignment
    du_dx = -1.0 / 2.60
    damp_du = 0.245 * 1.75 * (max(u, 1e-4) ** 0.75)
    dz_du = damp_du * math.sin(theta) - amp * k * math.cos(theta)
    dz_dx = dz_du * du_dx
    # Rotation around +Y: positive yaw turns +X toward -Z, so yaw = -atan(dz_dx)
    yaw_deg = math.degrees(math.atan2(-dz_dx, 1.0))
    y_bob = 0.045 * math.sin(phase - 0.6 * u)
    roll_deg = 4.5 * math.cos(phase - 1.5 * u) * (0.35 + 0.65 * u)
    return z_off, y_bob, yaw_deg, roll_deg


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "full"
    bin_path = BARY_REPO / "target" / "release-lite" / "bary-pro"
    if not bin_path.exists():
        bin_path = BARY_REPO / "target" / "release-lite" / "bary"
    use_neural = "bary-pro" in bin_path.name

    out_webp = BARY_REPO / "docs" / "assets" / "v24_cyber_fish_pro.webp"
    out_preview = BARY_REPO / "docs" / "assets" / "v24_cyber_fish_preview.png"
    tmp_dir = Path("/Users/shuai/.gemini/antigravity/brain/7c8d2b0e-0b1e-4fc4-a3d6-b925a81f30c0/scratch/cyber_fish_frames")
    if tmp_dir.exists():
        shutil.rmtree(tmp_dir)
    tmp_dir.mkdir(parents=True, exist_ok=True)

    c = DirectMcpClient(bin_path)
    t_start = time.perf_counter()
    try:
        c.call("scene_clear", {"reset_studio": False})

        # 1. Materials — Sci-Fi Haute-Horlogerie Cybernetics
        mat_specs = [
            {
                "name": "BrushedTitaniumArmor",
                "base_color": [0.76, 0.81, 0.87, 1.0],
                "metallic": 0.96,
                "roughness": 0.17,
                "anisotropy": 0.65,
                "clearcoat": 0.35,
                "clearcoat_roughness": 0.05,
                "procedural_surface": {
                    "type": "brushed_metal",
                    "direction_angle": 0.0,
                    "streak_scale": 28.0,
                    "bump_strength": 0.025,
                    "roughness_variation": 0.08,
                },
            },
            {
                "name": "DarkGunmetalChassis",
                "base_color": [0.14, 0.17, 0.22, 1.0],
                "metallic": 0.92,
                "roughness": 0.24,
                "clearcoat": 0.45,
                "clearcoat_roughness": 0.06,
            },
            {
                "name": "CarbonUnderbelly",
                "base_color": [0.06, 0.07, 0.09, 1.0],
                "metallic": 0.18,
                "roughness": 0.22,
                "clearcoat": 0.90,
                "clearcoat_roughness": 0.03,
                "procedural_surface": {
                    "type": "carbon_fiber",
                    "scale": 42.0,
                    "bump_strength": 0.05,
                    "roughness_variation": 0.12,
                },
            },
            {
                "name": "RoseGoldMechanism",
                "base_color": [0.96, 0.68, 0.44, 1.0],
                "metallic": 1.0,
                "roughness": 0.11,
                "anisotropy": 0.50,
                "procedural_surface": {
                    "type": "geneva_stripes",
                    "scale": 24.0,
                    "bump_strength": 0.02,
                    "roughness_variation": 0.06,
                },
            },
            {
                "name": "SapphireHydrofoil",
                "base_color": [0.58, 0.94, 1.0, 1.0],
                "metallic": 0.0,
                "roughness": 0.018,
                "ior": 1.72,
                "transmission": 0.90,
                "dispersion": 0.042,
                "clearcoat": 1.0,
                "clearcoat_roughness": 0.01,
                "absorption_color": [0.08, 0.72, 0.96],
                "absorption_distance": 0.35,
            },
            {
                "name": "CyanPlasmaCore",
                "base_color": [0.22, 0.96, 1.0, 1.0],
                "metallic": 0.0,
                "roughness": 0.08,
                "emissive": [0.16, 0.92, 1.0],
                "emissive_strength": 18.0,
            },
            {
                "name": "AmberSensorAccent",
                "base_color": [1.0, 0.58, 0.14, 1.0],
                "metallic": 0.0,
                "roughness": 0.10,
                "emissive": [1.0, 0.48, 0.08],
                "emissive_strength": 15.0,
            },
            {
                "name": "ObsidianPupil",
                "base_color": [0.015, 0.018, 0.024, 1.0],
                "metallic": 0.1,
                "roughness": 0.04,
                "clearcoat": 1.0,
                "clearcoat_roughness": 0.01,
            },
            {
                "name": "AbyssalWetFloor",
                "base_color": [0.022, 0.036, 0.052, 1.0],
                "metallic": 0.08,
                "roughness": 0.10,
                "clearcoat": 0.92,
                "clearcoat_roughness": 0.02,
                "procedural_surface": {
                    "type": "wet_asphalt",
                    "puddle_threshold": 0.36,
                    "grain_scale": 12.0,
                    "bump_strength": 0.09,
                },
            },
            {
                "name": "CyberTankBackdrop",
                "base_color": [0.035, 0.058, 0.085, 1.0],
                "metallic": 0.35,
                "roughness": 0.42,
                "procedural_surface": {
                    "type": "brushed_metal",
                    "direction_angle": 1.57,
                    "streak_scale": 8.0,
                    "bump_strength": 0.04,
                    "roughness_variation": 0.10,
                },
            },
            {
                "name": "BubbleGlass",
                "base_color": [0.82, 0.97, 1.0, 1.0],
                "metallic": 0.0,
                "roughness": 0.01,
                "ior": 1.38,
                "transmission": 0.94,
                "emissive": [0.20, 0.85, 1.0],
                "emissive_strength": 1.4,
            },
        ]
        mat_ids = {}
        for ms in mat_specs:
            r = c.call("cinema_create_material", ms)
            mat_ids[ms["name"]] = r["material_id"]

        def add_asset(name, asset_args, mat_name, pos=(0, 0, 0), rot=(0, 0, 0), scale=(1, 1, 1)):
            r = c.call("cinema_create_asset", {
                "name": name,
                "asset": asset_args,
                "translation": list(pos),
                "rotation_deg": list(rot),
                "scale": list(scale),
                "material_id": mat_ids[mat_name],
            })
            return r["entity_id"]

        def add_prim(name, prim_kind, prim_params, mat_name, pos=(0, 0, 0), rot=(0, 0, 0), scale=(1, 1, 1)):
            r = c.call("entity_create_primitive", {
                "name": name,
                "primitive": {"kind": prim_kind, **prim_params},
                "translation": list(pos),
                "rotation_deg": list(rot),
                "scale": list(scale),
                "material_id": mat_ids[mat_name],
            })
            return r["entity_id"]

        # 2. Cyber-Aquarium Lab Stage
        add_prim("AbyssalFloor", "plane", {"width": 28.0, "depth": 22.0}, "AbyssalWetFloor", pos=(0.0, -0.86, 0.0))
        add_asset("CyberBackWall", {"asset": "fluted_backdrop", "width": 30.0, "height": 8.0, "depth": 0.25, "flutes": 68}, "CyberTankBackdrop", pos=(-1.0, -1.05, -3.9))
        # Flanking neon energy columns framing the cyber-fish cleanly with lush wet-floor reflections
        for ci, (cx, mat_n) in enumerate([(-4.6, "CyanPlasmaCore"), (-2.6, "AmberSensorAccent"), (2.3, "CyanPlasmaCore"), (4.4, "AmberSensorAccent")]):
            add_prim(f"BgNeonPillar_{ci}", "cylinder", {"radius": 0.028, "height": 6.0, "segments": 16}, mat_n, pos=(cx, 1.95, -3.65))

        # 3. Build Articulated Cyber-Fish Rig ("AURELIA-IX")
        # Track animated parts with their rest coordinates and kinematic attachment rules
        rig_parts = []  # list of dicts: {eid, kind, x_rest, local_off, base_rot, ...}

        # 3a. Head Assembly (x_rest = +1.08)
        head_x = 1.06
        e_head = add_asset(
            "CyberHeadFairing",
            {"asset": "spline_loft", "stations": make_head_stations(0.62), "subdiv_u": 2, "subdiv_v": 2, "closed_loop": True, "cap_ends": True},
            "BrushedTitaniumArmor",
            pos=(head_x, 0.05, 0.0),
        )
        rig_parts.append({"eid": e_head, "x_rest": head_x, "off": (0.0, 0.05, 0.0), "rot": (0.0, 0.0, 0.0)})

        # Brow sensor crest + lower carbon mandible
        e_crest = add_asset("HeadCrest", {"asset": "beveled_box", "size": [0.34, 0.05, 0.06], "bevel": 0.012, "segments": 2}, "RoseGoldMechanism", pos=(head_x - 0.02, 0.25, 0.0))
        rig_parts.append({"eid": e_crest, "x_rest": head_x, "off": (-0.02, 0.25, 0.0), "rot": (0.0, 0.0, -14.0)})
        e_jaw = add_asset("HeadMandible", {"asset": "beveled_box", "size": [0.40, 0.075, 0.22], "bevel": 0.018, "segments": 2}, "CarbonUnderbelly", pos=(head_x + 0.02, -0.14, 0.0))
        rig_parts.append({"eid": e_jaw, "x_rest": head_x, "off": (0.02, -0.14, 0.0), "rot": (0.0, 0.0, 12.0)})

        # Twin Optical Sensor Eyes (Left +Z, Right -Z, flush-mounted on cheek fairing!)
        for side_s, sname in [(1.0, "L"), (-1.0, "R")]:
            e_bezel = add_prim(f"EyeBezel_{sname}", "torus", {"major_radius": 0.062, "minor_radius": 0.014, "major_segments": 32, "minor_segments": 14}, "RoseGoldMechanism", pos=(head_x + 0.06, 0.08, side_s * 0.212))
            rig_parts.append({"eid": e_bezel, "x_rest": head_x, "off": (0.06, 0.08, side_s * 0.212), "rot": (90.0, 14.0 * side_s, 0.0)})
            e_iris = add_prim(f"EyeIris_{sname}", "torus", {"major_radius": 0.043, "minor_radius": 0.011, "major_segments": 28, "minor_segments": 12}, "CyanPlasmaCore", pos=(head_x + 0.06, 0.08, side_s * 0.219))
            rig_parts.append({"eid": e_iris, "x_rest": head_x, "off": (0.06, 0.08, side_s * 0.219), "rot": (90.0, 14.0 * side_s, 0.0)})
            e_pupil = add_prim(f"EyePupil_{sname}", "uv_sphere", {"radius": 0.032, "segments": 20, "rings": 12}, "ObsidianPupil", pos=(head_x + 0.06, 0.08, side_s * 0.212))
            rig_parts.append({"eid": e_pupil, "x_rest": head_x, "off": (0.06, 0.08, side_s * 0.212), "rot": (0.0, 0.0, 0.0)})
            e_lens = add_prim(f"EyeLens_{sname}", "uv_sphere", {"radius": 0.056, "segments": 24, "rings": 14}, "SapphireHydrofoil", pos=(head_x + 0.06, 0.08, side_s * 0.220), scale=(1.0, 1.0, 0.45))
            rig_parts.append({"eid": e_lens, "x_rest": head_x, "off": (0.06, 0.08, side_s * 0.220), "rot": (0.0, 14.0 * side_s, 0.0)})
            # 3 glowing Amber/Cyan gill vents behind the head cheek
            for gi in range(3):
                gx = -0.17 - gi * 0.052
                e_gill = add_asset(f"GillSlit_{sname}_{gi}", {"asset": "beveled_box", "size": [0.014, 0.15 - gi * 0.015, 0.025], "bevel": 0.003, "segments": 1}, "AmberSensorAccent" if gi == 1 else "CyanPlasmaCore", pos=(head_x + gx, 0.01, side_s * 0.242))
                rig_parts.append({"eid": e_gill, "x_rest": head_x, "off": (gx, 0.01, side_s * 0.242), "rot": (0.0, 0.0, -14.0)})

        # 3b. 13 Articulated Armored Body Vertebrae from x=+0.72 back to x=-1.26
        n_segs = 13
        x_start, x_end = 0.72, -1.26
        seg_step = (x_start - x_end) / float(n_segs - 1)
        for i in range(n_segs):
            sx = x_start - i * seg_step
            u_front = max(0.0, min(1.0, (1.25 - (sx + seg_step * 0.45)) / 2.60))
            u_rear = max(0.0, min(1.0, (1.25 - (sx - seg_step * 0.45)) / 2.60))
            w0, h0, yb0 = fish_body_profile(u_front)
            w1, h1, yb1 = fish_body_profile(u_rear)
            yb = 0.5 * (yb0 + yb1)
            seg_len = seg_step * 0.86

            # Outer sculpted titanium dorsal armor plate
            e_armor = add_asset(
                f"ArmorSeg_{i:02d}",
                {"asset": "spline_loft", "stations": make_armor_ring_stations(seg_len, w0, h0, w1, h1, yb, dorsal_only=True), "subdiv_u": 1, "subdiv_v": 2, "closed_loop": True, "cap_ends": True},
                "BrushedTitaniumArmor" if i % 2 == 0 else "DarkGunmetalChassis",
                pos=(sx, 0.0, 0.0),
            )
            rig_parts.append({"eid": e_armor, "x_rest": sx, "off": (0.0, 0.0, 0.0), "rot": (0.0, 0.0, 0.0)})

            # Carbon-fiber lower hull cradle
            e_belly = add_asset(
                f"BellySeg_{i:02d}",
                {"asset": "spline_loft", "stations": make_armor_ring_stations(seg_len * 0.90, w0 * 0.92, h0 * 0.90, w1 * 0.92, h1 * 0.90, yb - 0.015, dorsal_only=False), "subdiv_u": 1, "subdiv_v": 1, "closed_loop": True, "cap_ends": True},
                "CarbonUnderbelly",
                pos=(sx, 0.0, 0.0),
            )
            rig_parts.append({"eid": e_belly, "x_rest": sx, "off": (0.0, 0.0, 0.0), "rot": (0.0, 0.0, 0.0)})

            # Exposed Rose-Gold Machined Spine Ring + Involute Micro-Gear between segments
            wm = 0.5 * (w0 + w1)
            hm = 0.5 * (h0 + h1)
            e_hub = add_prim(f"SpineHub_{i:02d}", "cylinder", {"radius": max(0.032, wm * 0.68), "height": seg_step * 0.38, "segments": 24}, "RoseGoldMechanism", pos=(sx - seg_step * 0.48, yb, 0.0), rot=(0.0, 0.0, 90.0))
            rig_parts.append({"eid": e_hub, "x_rest": sx - seg_step * 0.48, "off": (0.0, yb, 0.0), "rot": (0.0, 0.0, 90.0)})

            if i in (1, 3, 5, 7, 9, 11):
                # Visible precision clockwork rose-gold involute micro-gear peeking from lateral armor slot!
                g_rad = max(0.052, hm * 0.44)
                e_gear = add_asset(
                    f"SpineGear_{i:02d}",
                    {
                        "asset": "involute_gear",
                        "teeth": 18,
                        "pitch_radius": g_rad,
                        "thickness": wm * 2.08,
                        "spokes": 5,
                        "bore_radius": g_rad * 0.26,
                        "rim_width": g_rad * 0.22,
                        "spoke_width": g_rad * 0.13,
                        "bevel": 0.0025,
                    },
                    "RoseGoldMechanism",
                    pos=(sx, yb + hm * 0.06, 0.0),
                )
                rig_parts.append({"eid": e_gear, "x_rest": sx, "off": (0.0, yb + hm * 0.06, 0.0), "rot": (90.0, 0.0, 0.0), "spin_gear": (1.0 if i % 4 == 1 else -1.0)})

            # Glowing Cyan Lateral-Line Reactor Node on Left (+Z) and Right (-Z) flanks
            for side_s, sname in [(1.0, "L"), (-1.0, "R")]:
                e_node = add_asset(
                    f"LatCore_{i:02d}_{sname}",
                    {"asset": "beveled_box", "size": [seg_len * 0.62, max(0.016, hm * 0.085), 0.016], "bevel": 0.003, "segments": 1},
                    "CyanPlasmaCore" if i % 3 != 2 else "AmberSensorAccent",
                    pos=(sx, yb + 0.02, side_s * (wm * 0.99)),
                )
                rig_parts.append({"eid": e_node, "x_rest": sx, "off": (0.0, yb + 0.02, side_s * (wm * 0.99)), "rot": (0.0, 0.0, 0.0)})

            # Dorsal Titanium Fin Spines along top crest (i = 2..8)
            if 2 <= i <= 8:
                sp_h = 0.36 * math.sin(((i - 1.4) / 7.5) * math.pi) + 0.10
                e_sp = add_prim(f"DorsalRay_{i:02d}", "cylinder", {"radius": 0.0085, "height": sp_h, "segments": 12}, "RoseGoldMechanism", pos=(sx - 0.04, yb + hm + sp_h * 0.42, 0.0))
                rig_parts.append({"eid": e_sp, "x_rest": sx, "off": (-0.04, yb + hm + sp_h * 0.42, 0.0), "rot": (0.0, 0.0, 26.0)})

        # 3c. Sweeping Dispersive Sapphire Dorsal Fin Sail (anchored around x = +0.18)
        e_dorsal = add_asset(
            "DorsalSapphireSail",
            {"asset": "spline_loft", "stations": make_dorsal_sail_stations(), "subdiv_u": 2, "subdiv_v": 2, "closed_loop": True, "cap_ends": True},
            "SapphireHydrofoil",
            pos=(0.14, 0.33, 0.0),
        )
        rig_parts.append({"eid": e_dorsal, "x_rest": 0.14, "off": (0.0, 0.33, 0.0), "rot": (0.0, 0.0, 0.0)})

        # 3d. Paired Articulated Pectoral Hydrofoil Wings (Left +Z, Right -Z, anchored at x = +0.58)
        pec_x = 0.58
        for side_s, sname in [(1.0, "L"), (-1.0, "R")]:
            e_gimbal = add_prim(f"PecGimbal_{sname}", "uv_sphere", {"radius": 0.052, "segments": 20, "rings": 12}, "RoseGoldMechanism", pos=(pec_x, -0.09, side_s * 0.25))
            rig_parts.append({"eid": e_gimbal, "x_rest": pec_x, "off": (0.0, -0.09, side_s * 0.25), "rot": (0.0, 0.0, 0.0)})

            e_foil = add_asset(
                f"PecSapphireWing_{sname}",
                {"asset": "spline_loft", "stations": make_fin_blade_stations(0.76, 0.28, 0.07, 0.46, 0.022, mirror_z=side_s), "subdiv_u": 2, "subdiv_v": 2, "closed_loop": True, "cap_ends": True},
                "SapphireHydrofoil",
                pos=(pec_x, -0.09, side_s * 0.26),
            )
            rig_parts.append({"eid": e_foil, "x_rest": pec_x, "off": (0.0, -0.09, side_s * 0.26), "rot": (0.0, 0.0, 0.0), "pec_side": side_s})

            e_spar = add_asset(
                f"PecTiSpar_{sname}",
                {"asset": "spline_loft", "stations": make_fin_blade_stations(0.72, 0.055, 0.018, 0.38, 0.028, mirror_z=side_s), "subdiv_u": 1, "subdiv_v": 1, "closed_loop": True, "cap_ends": True},
                "BrushedTitaniumArmor",
                pos=(pec_x + 0.09, -0.085, side_s * 0.26),
            )
            rig_parts.append({"eid": e_spar, "x_rest": pec_x, "off": (0.09, -0.085, side_s * 0.26), "rot": (0.0, 0.0, 0.0), "pec_side": side_s})

            # Smaller pelvic stabilizer fins (x = -0.18)
            e_pelv = add_asset(
                f"PelvicFin_{sname}",
                {"asset": "spline_loft", "stations": make_fin_blade_stations(0.34, 0.16, 0.04, 0.24, 0.015, mirror_z=side_s), "subdiv_u": 1, "subdiv_v": 1, "closed_loop": True, "cap_ends": True},
                "SapphireHydrofoil",
                pos=(-0.18, -0.22, side_s * 0.14),
            )
            rig_parts.append({"eid": e_pelv, "x_rest": -0.18, "off": (0.0, -0.22, side_s * 0.14), "rot": (18.0 * side_s, 0.0, 0.0), "pec_side": side_s * 0.5})

        # 3e. Forked Caudal Tail Assembly (anchored at tail peduncle x = -1.36)
        tail_x = -1.36
        e_thub = add_asset(
            "TailDriveGear",
            {
                "asset": "involute_gear",
                "teeth": 16,
                "pitch_radius": 0.072,
                "thickness": 0.088,
                "spokes": 4,
                "bore_radius": 0.022,
                "rim_width": 0.016,
                "spoke_width": 0.010,
                "bevel": 0.0025,
            },
            "RoseGoldMechanism",
            pos=(tail_x, 0.0, 0.0),
        )
        rig_parts.append({"eid": e_thub, "x_rest": tail_x, "off": (0.0, 0.0, 0.0), "rot": (90.0, 0.0, 0.0), "spin_gear": 1.5})

        for sign_y, lname in [(1.0, "Upper"), (-1.0, "Lower")]:
            e_tlobe = add_asset(
                f"CaudalSapphire_{lname}",
                {"asset": "spline_loft", "stations": make_caudal_lobe_stations(sign_y), "subdiv_u": 2, "subdiv_v": 2, "closed_loop": True, "cap_ends": True},
                "SapphireHydrofoil",
                pos=(tail_x, 0.0, 0.0),
            )
            rig_parts.append({"eid": e_tlobe, "x_rest": tail_x, "off": (0.0, 0.0, 0.0), "rot": (0.0, 0.0, 0.0), "tail_whip": 1.0})

            e_tspar = add_prim(
                f"CaudalTiSpar_{lname}",
                "cylinder",
                {"radius": 0.011, "height": 0.94, "segments": 14},
                "BrushedTitaniumArmor",
                pos=(tail_x - 0.36, sign_y * 0.28, 0.0),
            )
            rig_parts.append({"eid": e_tspar, "x_rest": tail_x, "off": (-0.36, sign_y * 0.28, 0.0), "rot": (0.0, 0.0, 52.0 * sign_y), "tail_whip": 1.0})

            e_tglow = add_prim(
                f"CaudalGlowEdge_{lname}",
                "cylinder",
                {"radius": 0.0055, "height": 0.80, "segments": 10},
                "CyanPlasmaCore",
                pos=(tail_x - 0.42, sign_y * 0.32, 0.0),
            )
            rig_parts.append({"eid": e_tglow, "x_rest": tail_x, "off": (-0.42, sign_y * 0.32, 0.0), "rot": (0.0, 0.0, 52.0 * sign_y), "tail_whip": 1.0})

        # 3f. 14 Floating Bioluminescent Micro-Bubbles & Data-Spores (framed cleanly behind/around fish!)
        bubbles = []
        for bi in range(14):
            bx = -2.6 + ((bi * 0.73) % 5.2)
            bz = -2.1 + (((bi * 0.87) % 1.4)) if bi % 2 == 0 else 0.75 + (((bi * 0.41) % 0.8))
            by0 = -0.68 + ((bi * 0.39) % 2.0)
            rad = 0.014 + (bi % 4) * 0.007
            mat_b = "BubbleGlass" if bi % 3 != 0 else ("CyanPlasmaCore" if bi % 2 == 0 else "AmberSensorAccent")
            eb = add_prim(f"BioBubble_{bi:02d}", "uv_sphere", {"radius": rad, "segments": 14, "rings": 10}, mat_b, pos=(bx, by0, bz))
            bubbles.append((eb, bx, by0, bz, bi))

        # 4. Dramatic Abyssal Cyberpunk Lighting + Volumetric Light Shafts
        c.call("cinema_set_environment", {
            "sky_model": "night_city_glow",
            "ambient_intensity": 0.28,
            "fog_density": 0.016,
            "fog_height_falloff": 0.14,
            "fog_anisotropy": 0.68,
            "fog_albedo": [0.22, 0.78, 1.0],
            "tone_mapper": "agx_punchy",
            "exposure": 1.18,
            "bloom_intensity": 0.14,
            "bloom_threshold": 1.05,
            "vignette": 0.18,
            "chromatic_aberration": 0.0012,
            "film_grain": 0.0,
        })
        lights = [
            {"name": "CyanCausticKey", "is_disk": False, "position": [1.8, 3.4, 2.2], "target": [0.1, 0.0, 0.0], "size": [1.6, 0.9], "color": [0.48, 0.92, 1.0], "intensity": 28.0, "spread_deg": 48.0, "visible_to_camera": False},
            {"name": "WarmGoldRim", "is_disk": False, "position": [-2.2, 2.3, -1.8], "target": [0.0, 0.0, 0.0], "size": [1.8, 1.1], "color": [1.0, 0.66, 0.28], "intensity": 34.0, "spread_deg": 55.0, "visible_to_camera": False},
            {"name": "OverheadCyanShaft", "is_disk": True, "position": [-0.3, 3.8, 0.4], "target": [-0.2, -0.9, 0.0], "size": [1.0, 1.0], "color": [0.32, 0.88, 1.0], "intensity": 22.0, "spread_deg": 38.0, "visible_to_camera": False},
            {"name": "SoftFrontFill", "is_disk": False, "position": [2.8, 0.4, 2.8], "target": [0.2, 0.0, 0.0], "size": [2.4, 1.6], "color": [0.85, 0.94, 1.0], "intensity": 7.5, "spread_deg": 110.0, "visible_to_camera": False},
        ]
        for ldef in lights:
            c.call("cinema_add_area_light", ldef)

        summary = c.call("scene_summary", {})
        print(f"[Cyber-Fish AURELIA-IX] Built {len(summary['entities'])} articulated parts ({summary['total_triangles']} tris) in {(time.perf_counter()-t_start)*1000:.0f} ms")

        def pose_frame(f_idx: int, total_f: int):
            t_norm = f_idx / float(total_f)
            phase = t_norm * math.tau
            cmds = []
            for p in rig_parts:
                xr = p["x_rest"]
                z_off, y_bob, yaw_deg, roll_deg = swim_kinematics(xr, phase)
                ox, oy, oz = p["off"]
                yaw_r = math.radians(yaw_deg)
                cy, sy = math.cos(yaw_r), math.sin(yaw_r)
                # Rotate local offset around Y by segment yaw (Bary Y-up right-handed: x' = x*cos + z*sin, z' = -x*sin + z*cos)
                wx = xr + ox * cy + oz * sy
                wy = oy + y_bob
                wz = z_off - ox * sy + oz * cy

                rx, ry, rz = p["rot"]
                ry += yaw_deg
                rx += roll_deg
                if "pec_side" in p:
                    # Graceful pectoral hydrofoil paddling stroke
                    s = p["pec_side"]
                    flap = math.sin(phase - 0.8) * 14.0 * s
                    feather = math.cos(phase - 0.8) * 9.0
                    rx += flap
                    rz += feather
                if "tail_whip" in p:
                    ry += math.sin(phase - 4.4) * 14.0
                if "spin_gear" in p:
                    # Continuous 360-deg clockwork rotation synced to loop!
                    ry += t_norm * 360.0 * p["spin_gear"]

                cmds.append({
                    "op": "transform_entity",
                    "entity_id": p["eid"],
                    "translation": [round(wx, 5), round(wy, 5), round(wz, 5)],
                    "rotation_deg": [round(rx, 3), round(ry, 3), round(rz, 3)],
                })

            for eb, bx, by0, bz, bi in bubbles:
                # Seamless periodic rise + gentle lateral sway
                by = -0.78 + ((by0 + 0.78 + t_norm * 2.15) % 2.15)
                sway_x = bx + 0.06 * math.sin(phase + bi * 0.9)
                sway_z = bz + 0.05 * math.cos(phase + bi * 1.3)
                cmds.append({
                    "op": "transform_entity",
                    "entity_id": eb,
                    "translation": [round(sway_x, 4), round(by, 4), round(sway_z, 4)],
                })

            c.call("scene_batch", {"label": f"Pose CyberFish f{f_idx}", "commands": cmds})
            # Subtle graceful cinematic camera drift (100% seamless loop!)
            cam_x = 1.92 + 0.22 * math.sin(phase)
            cam_y = 0.56 + 0.07 * math.cos(phase)
            cam_z = 3.22 + 0.14 * math.cos(phase)
            return [round(cam_x, 4), round(cam_y, 4), round(cam_z, 4)], [-0.22, -0.05, 0.0]

        if mode == "preview":
            cpos, ctgt = pose_frame(4, 36)
            c.call("camera_update", {"position": cpos, "target": ctgt, "fov_y_deg": 37.0})
            t0 = time.perf_counter()
            r = c.call("pathtrace_render", {
                "width": 720, "height": 405, "samples": 40, "max_bounces": 8,
                "denoise": True, "neural_denoiser": use_neural,
                "aperture": 0.008, "focus_distance": 3.70,
                "camera_position": cpos, "camera_target": ctgt,
                "save_path": str(out_preview), "include_image": False,
            })
            print(f"[Preview] {r.get('render_ms', (time.perf_counter()-t0)*1000):.1f} ms -> {out_preview}")
            return

        # Full 36-frame seamless loop @ 720x405, 36 SPP + Intel OIDN 2.5.1!
        n_frames = 36
        # Warmup once
        cpos0, ctgt0 = pose_frame(0, n_frames)
        c.call("camera_update", {"position": cpos0, "target": ctgt0, "fov_y_deg": 37.0})
        c.call("pathtrace_render", {
            "width": 256, "height": 144, "samples": 4, "max_bounces": 4,
            "denoise": True, "neural_denoiser": use_neural, "include_image": False,
        })

        t_seq0 = time.perf_counter()
        frame_paths = []
        for fi in range(n_frames):
            cpos, ctgt = pose_frame(fi, n_frames)
            c.call("camera_update", {"position": cpos, "target": ctgt, "fov_y_deg": 37.0})
            fp = tmp_dir / f"frame_{fi:03d}.png"
            r = c.call("pathtrace_render", {
                "width": 720, "height": 405, "samples": 36, "max_bounces": 8,
                "denoise": True, "neural_denoiser": use_neural,
                "aperture": 0.008, "focus_distance": 3.70,
                "frame_index": fi,
                "camera_position": cpos, "camera_target": ctgt,
                "save_path": str(fp), "include_image": False,
            })
            frame_paths.append(fp)
            if fi in (0, 9, 18, 27, 35):
                print(f"  frame {fi:02d}/{n_frames}: {r.get('render_ms', 0):.0f} ms (lum={r.get('mean_luminance', 0):.3f})")

        seq_s = time.perf_counter() - t_seq0
        print(f"[Cyber-Fish] Rendered {n_frames} frames in {seq_s:.1f}s ({seq_s/n_frames:.2f}s/frame)")

        # Copy 1 crisp still frame for visual QA & encode smooth 20 FPS animated WebP!
        shutil.copy2(frame_paths[4], out_preview)
        cmd = ["/opt/homebrew/bin/img2webp", "-loop", "0", "-mixed", "-q", "82", "-m", "4"]
        for fp in frame_paths:
            cmd += ["-d", "50", str(fp)]
        cmd += ["-o", str(out_webp)]
        subprocess.run(cmd, check=True)
        sz_kb = out_webp.stat().st_size / 1024.0
        print(f"[Cyber-Fish] Encoded animated WebP: {out_webp} ({sz_kb:.1f} KiB)")
    finally:
        c.close()
        if mode != "preview" and tmp_dir.exists():
            shutil.rmtree(tmp_dir)


if __name__ == "__main__":
    main()

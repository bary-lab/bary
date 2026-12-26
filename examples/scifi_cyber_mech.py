#!/usr/bin/env python3
"""
Bary Studio v2.3.9+ Sci-Fi Showcase #2:
"VALKYRIE-07" — Precision Articulated Cyberpunk Recon Mecha (100% Pure-Native Bary MCP + bary-pro OIDN 2.5.1)

Generates a seamless looping animated WebP (`docs/assets/v24_cyber_mech_pro.webp`) demonstrating:
  - ~110 articulated aerospace-titanium, forged-carbon & rose-gold horological CAD mecha parts
  - Counter-rotating dual involute-gear gyro chest reactor + pulsing cyan plasma core
  - Scanning armored stealth head with glowing panoramic crimson-amber visor & twin sensor fins
  - Twin-rail electromagnetic plasma cannon (right arm) & dispersive sapphire energy shield (left arm)
  - Rain-slicked neon cyber-corridor with mirror-wet asphalt reflections & volumetric mist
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


def make_torso_armor_stations():
    """Sculpted V-tapered cyberpunk exo-armor chest carapace along Y in [-0.28, +0.30]."""
    specs = [
        (-0.28, 0.21, 0.15),
        (-0.08, 0.27, 0.19),
        (0.14, 0.36, 0.23),
        (0.30, 0.31, 0.17),
    ]
    n_ring = 14
    stations = []
    for ly, wx, dz in specs:
        ring = []
        for k in range(n_ring):
            phi = (k / float(n_ring)) * math.tau
            cx, sz = math.cos(phi), math.sin(phi)
            px = wx * math.copysign(abs(cx) ** 0.65, cx)
            pz = dz * math.copysign(abs(sz) ** 0.72, sz)
            # Slight forward chest protrusion on +Z
            if pz > 0:
                pz *= 1.15
            ring.append([round(px, 5), round(ly, 5), round(pz, 5)])
        stations.append(ring)
    return stations


def make_helmet_stations():
    """Angular cyberpunk stealth visor helmet along Y in [-0.14, +0.18]."""
    specs = [
        (-0.14, 0.105, 0.135, 0.015),
        (-0.02, 0.132, 0.168, 0.020),
        (0.10, 0.118, 0.152, -0.010),
        (0.18, 0.068, 0.092, -0.032),
    ]
    n_ring = 12
    stations = []
    for ly, wx, dz, z_off in specs:
        ring = []
        for k in range(n_ring):
            phi = (k / float(n_ring)) * math.tau
            cx, sz = math.cos(phi), math.sin(phi)
            px = wx * math.copysign(abs(cx) ** 0.62, cx)
            pz = dz * math.copysign(abs(sz) ** 0.68, sz) + z_off
            ring.append([round(px, 5), round(ly, 5), round(pz, 5)])
        stations.append(ring)
    return stations


def make_hex_shield_stations(radius: float = 0.38, thick: float = 0.026):
    """Faceted hexagonal translucent energy buckler shield (normal along +Z)."""
    stations = []
    for lz, s in [(-thick * 0.5, 0.90), (-thick * 0.2, 1.0), (thick * 0.2, 1.0), (thick * 0.5, 0.90)]:
        ring = []
        for k in range(6):
            ang = k * (math.tau / 6.0) + math.pi / 6.0
            rx = radius * s * math.cos(ang) * 0.85
            ry = radius * s * math.sin(ang) * 1.18
            ring.append([round(rx, 5), round(ry, 5), round(lz, 5)])
        stations.append(ring)
    return stations


def rot_y(v, deg):
    r = math.radians(deg)
    c, s = math.cos(r), math.sin(r)
    return (v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c)


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "full"
    bin_path = BARY_REPO / "target" / "release-lite" / "bary-pro"
    if not bin_path.exists():
        bin_path = BARY_REPO / "target" / "release-lite" / "bary"
    use_neural = "bary-pro" in bin_path.name

    out_webp = BARY_REPO / "docs" / "assets" / "v24_cyber_mech_pro.webp"
    out_preview = BARY_REPO / "docs" / "assets" / "v24_cyber_mech_preview.png"
    tmp_dir = Path("/Users/shuai/.gemini/antigravity/brain/7c8d2b0e-0b1e-4fc4-a3d6-b925a81f30c0/scratch/cyber_mech_frames")
    if tmp_dir.exists():
        shutil.rmtree(tmp_dir)
    tmp_dir.mkdir(parents=True, exist_ok=True)

    c = DirectMcpClient(bin_path)
    t_start = time.perf_counter()
    try:
        c.call("scene_clear", {"reset_studio": False})

        # 1. Cyberpunk Military-Haute Materials
        mat_specs = [
            {
                "name": "PearlCeramicArmor",
                "base_color": [0.78, 0.82, 0.88, 1.0],
                "metallic": 0.84,
                "roughness": 0.16,
                "clearcoat": 0.88,
                "clearcoat_roughness": 0.03,
                "procedural_surface": {
                    "type": "brushed_metal",
                    "direction_angle": 0.0,
                    "streak_scale": 24.0,
                    "bump_strength": 0.02,
                    "roughness_variation": 0.06,
                },
            },
            {
                "name": "StealthGunmetal",
                "base_color": [0.14, 0.16, 0.21, 1.0],
                "metallic": 0.94,
                "roughness": 0.24,
                "clearcoat": 0.40,
                "clearcoat_roughness": 0.06,
            },
            {
                "name": "CarbonExoFrame",
                "base_color": [0.055, 0.062, 0.078, 1.0],
                "metallic": 0.16,
                "roughness": 0.22,
                "clearcoat": 0.88,
                "clearcoat_roughness": 0.03,
                "procedural_surface": {
                    "type": "carbon_fiber",
                    "scale": 44.0,
                    "bump_strength": 0.05,
                    "roughness_variation": 0.12,
                },
            },
            {
                "name": "RoseGoldHydraulic",
                "base_color": [0.98, 0.70, 0.44, 1.0],
                "metallic": 1.0,
                "roughness": 0.10,
                "anisotropy": 0.50,
            },
            {
                "name": "CyanReactorPlasma",
                "base_color": [0.22, 0.96, 1.0, 1.0],
                "metallic": 0.0,
                "roughness": 0.08,
                "emissive": [0.16, 0.92, 1.0],
                "emissive_strength": 22.0,
            },
            {
                "name": "CrimsonNeonVisor",
                "base_color": [1.0, 0.14, 0.36, 1.0],
                "metallic": 0.0,
                "roughness": 0.06,
                "emissive": [1.0, 0.10, 0.32],
                "emissive_strength": 24.0,
            },
            {
                "name": "AmberHazardNeon",
                "base_color": [1.0, 0.62, 0.14, 1.0],
                "metallic": 0.0,
                "roughness": 0.08,
                "emissive": [1.0, 0.54, 0.10],
                "emissive_strength": 16.0,
            },
            {
                "name": "SapphireEnergyShield",
                "base_color": [0.46, 0.90, 1.0, 1.0],
                "metallic": 0.0,
                "roughness": 0.015,
                "ior": 1.68,
                "transmission": 0.88,
                "dispersion": 0.048,
                "clearcoat": 1.0,
                "clearcoat_roughness": 0.01,
                "absorption_color": [0.10, 0.68, 1.0],
                "absorption_distance": 0.25,
                "emissive": [0.06, 0.35, 0.55],
                "emissive_strength": 0.9,
            },
            {
                "name": "NeonRainAsphalt",
                "base_color": [0.024, 0.028, 0.036, 1.0],
                "metallic": 0.06,
                "roughness": 0.11,
                "clearcoat": 0.90,
                "clearcoat_roughness": 0.02,
                "procedural_surface": {
                    "type": "wet_asphalt",
                    "puddle_threshold": 0.38,
                    "grain_scale": 14.0,
                    "bump_strength": 0.10,
                },
            },
            {
                "name": "CorridorWallMetal",
                "base_color": [0.055, 0.065, 0.085, 1.0],
                "metallic": 0.42,
                "roughness": 0.42,
                "procedural_surface": {
                    "type": "brushed_metal",
                    "direction_angle": 1.57,
                    "streak_scale": 6.0,
                    "bump_strength": 0.04,
                    "roughness_variation": 0.10,
                },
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

        # 2. Rain-Slicked Cyberpunk Neon Corridor Stage
        add_prim("WetRoadFloor", "plane", {"width": 26.0, "depth": 26.0}, "NeonRainAsphalt", pos=(0.0, 0.0, 0.0))
        add_asset("CorridorBackWall", {"asset": "fluted_backdrop", "width": 24.0, "height": 7.5, "depth": 0.25, "flutes": 56}, "CorridorWallMetal", pos=(0.0, 0.0, -4.6))
        # Structural cyber corridor ribs + alternating Cyan / Crimson / Amber neon strips
        for idx, z_rib in enumerate([-4.1, -2.5, -0.9]):
            for sx in (-3.2, 3.2):
                add_asset(f"Pillar_{idx}_{sx}", {"asset": "beveled_box", "size": [0.36, 5.2, 0.36], "bevel": 0.03, "segments": 2}, "CorridorWallMetal", pos=(sx, 2.6, z_rib))
                m_n = "CyanReactorPlasma" if (idx + (0 if sx < 0 else 1)) % 2 == 0 else ("CrimsonNeonVisor" if idx == 1 else "AmberHazardNeon")
                add_asset(f"PillarNeon_{idx}_{sx}", {"asset": "beveled_box", "size": [0.045, 4.2, 0.045], "bevel": 0.008, "segments": 1}, m_n, pos=(sx * 0.93, 2.25, z_rib + 0.18))
            # Overhead neon beam
            add_asset(f"OverheadBeam_{idx}", {"asset": "beveled_box", "size": [6.4, 0.055, 0.055], "bevel": 0.01, "segments": 1}, "CyanReactorPlasma" if idx % 2 == 0 else "AmberHazardNeon", pos=(0.0, 4.45, z_rib))
        # Glowing hexagonal containment ring pad under the Mecha feet
        add_prim("LaunchPadBase", "cylinder", {"radius": 1.15, "height": 0.035, "segments": 6}, "StealthGunmetal", pos=(0.0, 0.018, 0.0))
        add_prim("LaunchPadRing", "torus", {"major_radius": 1.06, "minor_radius": 0.016, "major_segments": 48, "minor_segments": 12}, "CyanReactorPlasma", pos=(0.0, 0.038, 0.0))

        # 3. Grounded Articulated Lower Legs & Pelvis (Heroic Combat Stance)
        for side_s, sn in [(-1.0, "R"), (1.0, "L")]:
            foot_x = side_s * 0.34
            foot_z = 0.08 if side_s < 0 else -0.06
            yaw_f = -12.0 if side_s < 0 else 14.0
            # Multi-plated boot
            add_asset(f"FootSole_{sn}", {"asset": "beveled_box", "size": [0.22, 0.08, 0.38], "bevel": 0.015, "segments": 2}, "CarbonExoFrame", pos=(foot_x, 0.075, foot_z + 0.04), rot=(0, yaw_f, 0))
            add_asset(f"FootToeArmor_{sn}", {"asset": "beveled_box", "size": [0.20, 0.07, 0.20], "bevel": 0.016, "segments": 2}, "PearlCeramicArmor", pos=(foot_x + side_s * 0.02, 0.11, foot_z + 0.14), rot=(12, yaw_f, 0))
            # Ankle gimbal + dual rose-gold hydraulic pistons
            add_prim(f"AnkleJoint_{sn}", "uv_sphere", {"radius": 0.078, "segments": 20, "rings": 12}, "RoseGoldHydraulic", pos=(foot_x, 0.17, foot_z - 0.02))
            add_prim(f"AnklePiston_{sn}", "cylinder", {"radius": 0.022, "height": 0.34, "segments": 14}, "RoseGoldHydraulic", pos=(foot_x - side_s * 0.05, 0.34, foot_z - 0.07), rot=(10, 0, -4 * side_s))
            # Armored Shin Greave + glowing tactical cyan light strip
            add_asset(f"ShinCore_{sn}", {"asset": "beveled_box", "size": [0.15, 0.50, 0.17], "bevel": 0.022, "segments": 2}, "StealthGunmetal", pos=(foot_x * 0.94, 0.44, foot_z - 0.01), rot=(-5, yaw_f * 0.6, -4 * side_s))
            add_asset(f"ShinPlate_{sn}", {"asset": "beveled_box", "size": [0.17, 0.42, 0.075], "bevel": 0.016, "segments": 2}, "PearlCeramicArmor", pos=(foot_x * 0.94, 0.45, foot_z + 0.085), rot=(-6, yaw_f * 0.6, -4 * side_s))
            add_asset(f"ShinGlow_{sn}", {"asset": "beveled_box", "size": [0.022, 0.28, 0.018], "bevel": 0.004, "segments": 1}, "CyanReactorPlasma", pos=(foot_x * 0.94 + side_s * 0.085, 0.45, foot_z + 0.04), rot=(-5, yaw_f * 0.6, -4 * side_s))
            # Knee joint with exposed rose-gold involute micro-gear!
            knee_x, knee_y, knee_z = foot_x * 0.88, 0.72, foot_z + 0.03
            add_asset(
                f"KneeGear_{sn}",
                {"asset": "involute_gear", "teeth": 16, "pitch_radius": 0.072, "thickness": 0.18, "spokes": 5, "bore_radius": 0.022, "rim_width": 0.016, "spoke_width": 0.010, "bevel": 0.0025},
                "RoseGoldHydraulic",
                pos=(knee_x, knee_y, knee_z),
                rot=(0.0, 0.0, 90.0),
            )
            add_asset(f"KneeCap_{sn}", {"asset": "beveled_box", "size": [0.16, 0.14, 0.09], "bevel": 0.02, "segments": 2}, "PearlCeramicArmor", pos=(knee_x, knee_y + 0.02, knee_z + 0.09), rot=(14, yaw_f * 0.5, 0))
            # Armored Thigh
            thigh_x, thigh_y, thigh_z = foot_x * 0.72, 0.98, foot_z * 0.5
            add_asset(f"ThighFrame_{sn}", {"asset": "beveled_box", "size": [0.18, 0.46, 0.20], "bevel": 0.028, "segments": 2}, "CarbonExoFrame", pos=(thigh_x, thigh_y, thigh_z), rot=(7, yaw_f * 0.3, 6 * side_s))
            add_asset(f"ThighArmor_{sn}", {"asset": "beveled_box", "size": [0.19, 0.36, 0.11], "bevel": 0.022, "segments": 2}, "PearlCeramicArmor", pos=(thigh_x + side_s * 0.04, thigh_y + 0.01, thigh_z + 0.075), rot=(7, yaw_f * 0.3, 6 * side_s))

        # Pelvic Core & Waist Actuator
        add_asset("PelvisCore", {"asset": "beveled_box", "size": [0.44, 0.20, 0.28], "bevel": 0.03, "segments": 2}, "StealthGunmetal", pos=(0.0, 1.18, 0.01))
        add_asset("PelvisCodpiece", {"asset": "beveled_box", "size": [0.16, 0.24, 0.16], "bevel": 0.024, "segments": 2}, "PearlCeramicArmor", pos=(0.0, 1.15, 0.11), rot=(-10, 0, 0))
        add_prim("WaistSpine", "cylinder", {"radius": 0.125, "height": 0.24, "segments": 24}, "CarbonExoFrame", pos=(0.0, 1.33, 0.0))
        for wx in (-0.13, 0.13):
            add_prim(f"WaistPiston_{wx}", "cylinder", {"radius": 0.024, "height": 0.26, "segments": 14}, "RoseGoldHydraulic", pos=(wx, 1.33, 0.08), rot=(-8, 0, 12 if wx > 0 else -12))

        # 4. Articulated Upper Body Rig (breathing torso sway + spinning chest gears + scanning head + armed arms!)
        upper_parts = []  # {eid, off (from torso pivot (0,1.62,0)), rot, group}
        torso_pivot = (0.0, 1.62, 0.0)

        def reg_upper(eid, off, rot=(0, 0, 0), group="torso", extra=None):
            upper_parts.append({"eid": eid, "off": off, "rot": rot, "group": group, "extra": extra or {}})

        # Main sculpted V-tapered torso carapace
        reg_upper(
            add_asset("TorsoCarapace", {"asset": "spline_loft", "stations": make_torso_armor_stations(), "subdiv_u": 2, "subdiv_v": 2, "closed_loop": True, "cap_ends": True}, "PearlCeramicArmor"),
            (0.0, 0.02, 0.0),
        )
        # Split chest vents & carbon collar
        for sx in (-0.21, 0.21):
            reg_upper(
                add_asset(f"ChestWingPlate_{sx}", {"asset": "beveled_box", "size": [0.22, 0.28, 0.12], "bevel": 0.02, "segments": 2}, "StealthGunmetal"),
                (sx, 0.07, 0.17), (8, -18 if sx > 0 else 18, 0),
            )
            reg_upper(
                add_asset(f"ChestAccentGlow_{sx}", {"asset": "beveled_box", "size": [0.12, 0.024, 0.025], "bevel": 0.004, "segments": 1}, "AmberHazardNeon"),
                (sx * 1.08, 0.18, 0.22), (0, -18 if sx > 0 else 18, 12 if sx > 0 else -12),
            )

        # Counter-rotating Dual Gyro Reactor Chest Core!
        reg_upper(add_prim("ReactorBezel", "torus", {"major_radius": 0.135, "minor_radius": 0.024, "major_segments": 36, "minor_segments": 14}, "RoseGoldHydraulic"), (0.0, 0.06, 0.245), (90, 0, 0))
        reg_upper(
            add_asset("ReactorOuterGear", {"asset": "involute_gear", "teeth": 24, "pitch_radius": 0.118, "thickness": 0.024, "spokes": 6, "bore_radius": 0.078, "rim_width": 0.020, "spoke_width": 0.011, "bevel": 0.002}, "RoseGoldHydraulic"),
            (0.0, 0.06, 0.256), (90, 0, 0), group="gear_cw",
        )
        reg_upper(
            add_asset("ReactorInnerGear", {"asset": "involute_gear", "teeth": 14, "pitch_radius": 0.068, "thickness": 0.026, "spokes": 4, "bore_radius": 0.032, "rim_width": 0.014, "spoke_width": 0.009, "bevel": 0.002}, "PearlCeramicArmor"),
            (0.0, 0.06, 0.265), (90, 0, 0), group="gear_ccw",
        )
        reg_upper(add_prim("ReactorPlasmaOrb", "uv_sphere", {"radius": 0.058, "segments": 24, "rings": 14}, "CyanReactorPlasma"), (0.0, 0.06, 0.238))
        reg_upper(add_prim("ReactorLens", "uv_sphere", {"radius": 0.105, "segments": 24, "rings": 14}, "SapphireEnergyShield", scale=(1.0, 1.0, 0.35)), (0.0, 0.06, 0.272))

        # Dorsal Jet Thruster Backpack + Dramatic Swept Mecha Wing-Blades
        reg_upper(add_asset("JetPackBody", {"asset": "beveled_box", "size": [0.44, 0.48, 0.26], "bevel": 0.03, "segments": 2}, "CarbonExoFrame"), (0.0, 0.10, -0.27))
        for sx in (-1.0, 1.0):
            reg_upper(add_prim(f"ThrusterPod_{sx}", "cylinder", {"radius": 0.085, "height": 0.36, "segments": 22}, "StealthGunmetal"), (sx * 0.19, 0.04, -0.36), (18, 0, sx * 8))
            reg_upper(add_prim(f"ThrusterGlow_{sx}", "uv_sphere", {"radius": 0.055, "segments": 16, "rings": 10}, "AmberHazardNeon"), (sx * 0.20, -0.11, -0.41))
            # Dramatic swept dual-tier cyber-wings framing the mecha silhouette!
            reg_upper(add_asset(f"BackWingMain_{sx}", {"asset": "beveled_box", "size": [0.76, 0.042, 0.18], "bevel": 0.008, "segments": 2}, "PearlCeramicArmor"), (sx * 0.56, 0.48, -0.32), (16, -22 * sx, 44 * sx))
            reg_upper(add_asset(f"BackWingEdge_{sx}", {"asset": "beveled_box", "size": [0.72, 0.015, 0.022], "bevel": 0.003, "segments": 1}, "CyanReactorPlasma"), (sx * 0.58, 0.51, -0.25), (16, -22 * sx, 44 * sx))
            reg_upper(add_asset(f"BackWingSub_{sx}", {"asset": "beveled_box", "size": [0.54, 0.034, 0.13], "bevel": 0.007, "segments": 2}, "StealthGunmetal"), (sx * 0.52, 0.24, -0.36), (10, -18 * sx, 22 * sx))

        # Articulated Stealth Helmet & Predatory Crimson Panoramic Visor (group="head")
        reg_upper(add_prim("NeckColumn", "cylinder", {"radius": 0.068, "height": 0.15, "segments": 20}, "RoseGoldHydraulic"), (0.0, 0.34, 0.01))
        reg_upper(add_asset("StealthHelmet", {"asset": "spline_loft", "stations": make_helmet_stations(), "subdiv_u": 2, "subdiv_v": 2, "closed_loop": True, "cap_ends": True}, "StealthGunmetal"), (0.0, 0.47, 0.03), group="head")
        reg_upper(add_asset("HelmetCrownPlate", {"asset": "beveled_box", "size": [0.22, 0.11, 0.26], "bevel": 0.022, "segments": 2}, "PearlCeramicArmor"), (0.0, 0.55, 0.02), (10, 0, 0), group="head")
        reg_upper(add_asset("HelmetCrest", {"asset": "beveled_box", "size": [0.042, 0.11, 0.28], "bevel": 0.010, "segments": 2}, "RoseGoldHydraulic"), (0.0, 0.63, 0.00), (14, 0, 0), group="head")
        reg_upper(add_asset("HelmetChinGuard", {"asset": "beveled_box", "size": [0.16, 0.075, 0.15], "bevel": 0.015, "segments": 2}, "PearlCeramicArmor"), (0.0, 0.39, 0.105), (-12, 0, 0), group="head")
        # Razor-sharp predatory crimson panoramic cyber-visor!
        reg_upper(add_asset("PanoramicVisor", {"asset": "beveled_box", "size": [0.23, 0.038, 0.11], "bevel": 0.008, "segments": 2}, "CrimsonNeonVisor"), (0.0, 0.485, 0.158), (-6, 0, 0), group="head")
        for sx in (-1.0, 1.0):
            reg_upper(add_prim(f"HeadAntenna_{sx}", "cylinder", {"radius": 0.008, "height": 0.32, "segments": 12}, "RoseGoldHydraulic"), (sx * 0.14, 0.58, -0.05), (-28, 0, -22 * sx), group="head")

        # Heavy Layered Multi-Tier Shoulder Pauldrons
        for sx, sn in [(-1.0, "R"), (1.0, "L")]:
            reg_upper(add_prim(f"ShoulderBall_{sn}", "uv_sphere", {"radius": 0.105, "segments": 22, "rings": 14}, "RoseGoldHydraulic"), (sx * 0.43, 0.18, 0.0))
            reg_upper(add_asset(f"PauldronOuter_{sn}", {"asset": "beveled_box", "size": [0.30, 0.24, 0.34], "bevel": 0.035, "segments": 2}, "PearlCeramicArmor"), (sx * 0.54, 0.26, 0.0), (0, 0, -22 * sx))
            reg_upper(add_asset(f"PauldronFin_{sn}", {"asset": "beveled_box", "size": [0.24, 0.045, 0.28], "bevel": 0.008, "segments": 2}, "StealthGunmetal"), (sx * 0.62, 0.36, -0.02), (0, 0, -32 * sx))
            reg_upper(add_asset(f"PauldronTrim_{sn}", {"asset": "beveled_box", "size": [0.22, 0.022, 0.26], "bevel": 0.004, "segments": 1}, "AmberHazardNeon" if sx < 0 else "CyanReactorPlasma"), (sx * 0.61, 0.30, 0.03), (0, 0, -22 * sx))

        # RIGHT ARM (x < 0): Articulated Arm + Electromagnetic Twin-Rail Plasma Cannon (group="arm_r")
        reg_upper(add_asset("UpperArm_R", {"asset": "beveled_box", "size": [0.13, 0.34, 0.14], "bevel": 0.02, "segments": 2}, "CarbonExoFrame"), (-0.50, -0.02, 0.05), (-22, 0, -10), group="arm_r")
        reg_upper(
            add_asset("ElbowGear_R", {"asset": "involute_gear", "teeth": 14, "pitch_radius": 0.062, "thickness": 0.14, "spokes": 4, "bore_radius": 0.018, "rim_width": 0.014, "spoke_width": 0.009, "bevel": 0.002}, "RoseGoldHydraulic"),
            (-0.54, -0.18, 0.14), (0, 0, 90), group="arm_r",
        )
        reg_upper(add_asset("Forearm_R", {"asset": "beveled_box", "size": [0.15, 0.16, 0.36], "bevel": 0.02, "segments": 2}, "PearlCeramicArmor"), (-0.54, -0.16, 0.36), (-4, 8, 0), group="arm_r")
        # Twin-Rail Electromagnetic Pulse Cannon
        reg_upper(add_asset("RailChassis", {"asset": "beveled_box", "size": [0.13, 0.16, 0.62], "bevel": 0.018, "segments": 2}, "StealthGunmetal"), (-0.51, -0.13, 0.72), (-4, 8, 0), group="arm_r")
        for ry in (-0.055, 0.055):
            reg_upper(add_asset(f"RailBlade_{ry}", {"asset": "beveled_box", "size": [0.042, 0.038, 0.78], "bevel": 0.006, "segments": 1}, "PearlCeramicArmor"), (-0.49, -0.13 + ry, 0.88), (-4, 8, 0), group="arm_r")
        for ci in range(4):
            reg_upper(add_prim(f"RailCoil_{ci}", "torus", {"major_radius": 0.052, "minor_radius": 0.011, "major_segments": 24, "minor_segments": 10}, "CyanReactorPlasma"), (-0.49 + ci * 0.012, -0.125 + ci * 0.008, 0.68 + ci * 0.14), (90, 8, 0), group="arm_r")
        reg_upper(add_prim("RailCoreBeam", "cylinder", {"radius": 0.016, "height": 0.68, "segments": 12}, "CyanReactorPlasma"), (-0.48, -0.12, 0.90), (86, 8, 0), group="arm_r")

        # LEFT ARM (x > 0): Articulated Arm + Dispersive Sapphire Hexagonal Energy Buckler Shield (group="arm_l")
        reg_upper(add_asset("UpperArm_L", {"asset": "beveled_box", "size": [0.13, 0.34, 0.14], "bevel": 0.02, "segments": 2}, "CarbonExoFrame"), (0.50, -0.02, 0.06), (-28, 0, 12), group="arm_l")
        reg_upper(
            add_asset("ElbowGear_L", {"asset": "involute_gear", "teeth": 14, "pitch_radius": 0.062, "thickness": 0.14, "spokes": 4, "bore_radius": 0.018, "rim_width": 0.014, "spoke_width": 0.009, "bevel": 0.002}, "RoseGoldHydraulic"),
            (0.55, -0.17, 0.16), (0, 0, 90), group="arm_l",
        )
        reg_upper(add_asset("Forearm_L", {"asset": "beveled_box", "size": [0.15, 0.16, 0.36], "bevel": 0.02, "segments": 2}, "PearlCeramicArmor"), (0.54, -0.10, 0.36), (-18, -14, 0), group="arm_l")
        # Dispersive Sapphire Hex Energy Shield + Titanium Frame + Glowing Cyan Emitter Hub
        reg_upper(
            add_asset("SapphireBuckler", {"asset": "spline_loft", "stations": make_hex_shield_stations(0.42, 0.028), "subdiv_u": 1, "subdiv_v": 1, "closed_loop": True, "cap_ends": True}, "SapphireEnergyShield"),
            (0.64, -0.02, 0.44), (-6, 36, -8), group="arm_l",
        )
        reg_upper(add_prim("ShieldEmitterHub", "torus", {"major_radius": 0.11, "minor_radius": 0.016, "major_segments": 28, "minor_segments": 12}, "CyanReactorPlasma"), (0.66, -0.02, 0.46), (84, 36, -8), group="arm_l")
        reg_upper(add_prim("ShieldCenterCap", "cylinder", {"radius": 0.072, "height": 0.045, "segments": 6}, "RoseGoldHydraulic"), (0.65, -0.02, 0.45), (84, 36, -8), group="arm_l")

        # 5. Cinematic Cyberpunk Atmosphere & Lighting
        c.call("cinema_set_environment", {
            "sky_model": "night_city_glow",
            "ambient_intensity": 0.24,
            "fog_density": 0.014,
            "fog_height_falloff": 0.16,
            "fog_anisotropy": 0.70,
            "fog_albedo": [0.35, 0.75, 1.0],
            "tone_mapper": "agx_punchy",
            "exposure": 1.12,
            "bloom_intensity": 0.085,
            "bloom_threshold": 1.15,
            "vignette": 0.20,
            "chromatic_aberration": 0.0014,
            "film_grain": 0.0,
        })
        lights = [
            {"name": "HeroCyanKey", "is_disk": False, "position": [-2.4, 3.6, 2.8], "target": [0.0, 1.35, 0.0], "size": [1.8, 1.4], "color": [0.58, 0.92, 1.0], "intensity": 26.0, "spread_deg": 58.0, "visible_to_camera": False},
            {"name": "WarmAmberRim", "is_disk": False, "position": [2.8, 3.0, -2.2], "target": [0.0, 1.45, 0.0], "size": [1.8, 1.2], "color": [1.0, 0.60, 0.22], "intensity": 38.0, "spread_deg": 52.0, "visible_to_camera": False},
            {"name": "CrimsonBackEdge", "is_disk": False, "position": [-2.6, 2.4, -2.5], "target": [0.0, 1.3, 0.0], "size": [1.4, 1.8], "color": [1.0, 0.20, 0.46], "intensity": 24.0, "spread_deg": 55.0, "visible_to_camera": False},
            {"name": "SoftHeroFill", "is_disk": False, "position": [2.2, 1.4, 3.4], "target": [0.0, 1.25, 0.0], "size": [2.2, 1.8], "color": [0.85, 0.93, 1.0], "intensity": 8.5, "spread_deg": 115.0, "visible_to_camera": False},
        ]
        for ldef in lights:
            c.call("cinema_add_area_light", ldef)

        summary = c.call("scene_summary", {})
        print(f"[Cyber-Mech VALKYRIE-07] Built {len(summary['entities'])} parts ({summary['total_triangles']} tris) in {(time.perf_counter()-t_start)*1000:.0f} ms")

        def pose_frame(f_idx: int, total_f: int):
            t_norm = f_idx / float(total_f)
            phase = t_norm * math.tau
            torso_bob = 0.028 * math.sin(phase)
            torso_yaw = 7.5 * math.sin(phase)
            head_scan = 24.0 * math.sin(phase - 0.5)
            arm_r_lift = 0.032 * math.sin(phase + 0.4)
            arm_l_lift = 0.026 * math.cos(phase)

            cmds = []
            for p in upper_parts:
                grp = p["group"]
                ox, oy, oz = p["off"]
                rx, ry, rz = p["rot"]

                if grp == "head":
                    # Head rotates smoothly around neck pivot (0, 0.40, 0.02)
                    hx, hy, hz = ox, oy - 0.40, oz - 0.02
                    hx, hy, hz = rot_y((hx, hy, hz), head_scan)
                    ox, oy, oz = hx, hy + 0.40, hz + 0.02
                    ry += head_scan
                elif grp == "arm_r":
                    oy += arm_r_lift
                    rx -= 4.0 * math.sin(phase + 0.4)
                elif grp == "arm_l":
                    oy += arm_l_lift
                    ry -= 6.0 * math.cos(phase)
                elif grp == "gear_cw":
                    # Gear lies in XY after rot=(90,0,0), so spin around Z (world Z -> local Y!)
                    ry += t_norm * 360.0
                elif grp == "gear_ccw":
                    ry -= t_norm * 360.0 * 2.0

                # Apply upper-torso twist + breathing bob
                ox, oy, oz = rot_y((ox, oy, oz), torso_yaw)
                wx = torso_pivot[0] + ox
                wy = torso_pivot[1] + oy + torso_bob
                wz = torso_pivot[2] + oz
                if grp not in ("gear_cw", "gear_ccw"):
                    ry += torso_yaw

                cmds.append({
                    "op": "transform_entity",
                    "entity_id": p["eid"],
                    "translation": [round(wx, 5), round(wy, 5), round(wz, 5)],
                    "rotation_deg": [round(rx, 3), round(ry, 3), round(rz, 3)],
                })

            c.call("scene_batch", {"label": f"Pose CyberMech f{f_idx}", "commands": cmds})

            # Dramatic 3/4 Hero Low-Angle Orbital Camera Sweep (seamless loop!)
            orbit_deg = -24.0 + 24.0 * math.sin(phase)
            r_cam = 3.70
            rad = math.radians(orbit_deg)
            cam_x = r_cam * math.sin(rad)
            cam_z = r_cam * math.cos(rad)
            cam_y = 1.16 + 0.10 * math.cos(phase)
            return [round(cam_x, 4), round(cam_y, 4), round(cam_z, 4)], [0.0, 1.18, 0.08]

        if mode == "preview":
            cpos, ctgt = pose_frame(6, 36)
            c.call("camera_update", {"position": cpos, "target": ctgt, "fov_y_deg": 40.0})
            t0 = time.perf_counter()
            r = c.call("pathtrace_render", {
                "width": 720, "height": 405, "samples": 40, "max_bounces": 8,
                "denoise": True, "neural_denoiser": use_neural,
                "aperture": 0.008, "focus_distance": 3.95,
                "camera_position": cpos, "camera_target": ctgt,
                "save_path": str(out_preview), "include_image": False,
            })
            print(f"[Preview] {r.get('render_ms', (time.perf_counter()-t0)*1000):.1f} ms -> {out_preview}")
            return

        # Full 36-frame seamless loop @ 720x405, 36 SPP + Intel OIDN 2.5.1!
        n_frames = 36
        cpos0, ctgt0 = pose_frame(0, n_frames)
        c.call("camera_update", {"position": cpos0, "target": ctgt0, "fov_y_deg": 40.0})
        c.call("pathtrace_render", {
            "width": 256, "height": 144, "samples": 4, "max_bounces": 4,
            "denoise": True, "neural_denoiser": use_neural, "include_image": False,
        })

        t_seq0 = time.perf_counter()
        frame_paths = []
        for fi in range(n_frames):
            cpos, ctgt = pose_frame(fi, n_frames)
            c.call("camera_update", {"position": cpos, "target": ctgt, "fov_y_deg": 40.0})
            fp = tmp_dir / f"frame_{fi:03d}.png"
            r = c.call("pathtrace_render", {
                "width": 720, "height": 405, "samples": 36, "max_bounces": 8,
                "denoise": True, "neural_denoiser": use_neural,
                "aperture": 0.008, "focus_distance": 3.95,
                "frame_index": fi,
                "camera_position": cpos, "camera_target": ctgt,
                "save_path": str(fp), "include_image": False,
            })
            frame_paths.append(fp)
            if fi in (0, 9, 18, 27, 35):
                print(f"  frame {fi:02d}/{n_frames}: {r.get('render_ms', 0):.0f} ms (lum={r.get('mean_luminance', 0):.3f})")

        seq_s = time.perf_counter() - t_seq0
        print(f"[Cyber-Mech] Rendered {n_frames} frames in {seq_s:.1f}s ({seq_s/n_frames:.2f}s/frame)")

        shutil.copy2(frame_paths[6], out_preview)
        cmd = ["/opt/homebrew/bin/img2webp", "-loop", "0", "-mixed", "-q", "82", "-m", "4"]
        for fp in frame_paths:
            cmd += ["-d", "50", str(fp)]
        cmd += ["-o", str(out_webp)]
        subprocess.run(cmd, check=True)
        sz_kb = out_webp.stat().st_size / 1024.0
        print(f"[Cyber-Mech] Encoded animated WebP: {out_webp} ({sz_kb:.1f} KiB)")
    finally:
        c.close()
        if mode != "preview" and tmp_dir.exists():
            shutil.rmtree(tmp_dir)


if __name__ == "__main__":
    main()

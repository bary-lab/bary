#!/usr/bin/env python3
"""
Example 02: Live AI Director driving a running native Bary Studio Desktop Workbench!

Usage:
  1. Launch native Bary Studio desktop app:
       `./target/release/bary-studio --mcp-port 3721`
     (Optionally add `--record-dir recordings/raw_live --record-fps 24` to capture lossless video!)
  2. Run this script:
       `python3 examples/02_live_workbench_director.py`

Demonstrates ALL 4 PHASES LIVE inside the native macOS Metal + egui_dock Workbench:
  - Live AI MCP Command Log streaming every tool call
  - Procedural Geometry Nodes Radial Temple + Visual Node Graph canvas
  - Half-Edge Inset + Bevel Pedestal Modeling + 3D Gizmo Selection
  - CSG Boolean Difference spherical carve
  - High-Poly X-Symmetry Sculpting
  - Live Viewport Shading Modes (PBR -> Wireframe -> Normals -> GPU Compute ★ PathTrace!)
  - Live XPBD Crimson Silk Cloth draping & bouncing Rigid Bodies in Timeline & Physics!
"""

import json
import math
import sys
import time
import urllib.request
from mcp_client import BaryLiveClient


def ui_cmd(base_url: str, **payload) -> None:
    req = urllib.request.Request(
        f"{base_url}/ui",
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=5):
            pass
    except Exception:
        pass


def main() -> None:
    base_url = sys.argv[1].rstrip("/") if len(sys.argv) > 1 else "http://127.0.0.1:3721"
    client = BaryLiveClient(f"{base_url}/mcp")
    print(f"Connected LIVE to {client.server_info['name']} @ {base_url}/mcp")

    # Scene 1: Show initial Studio default & AI MCP Command Log
    ui_cmd(base_url, shading="pbr", focus_tab="ai", mode="object")
    client.call("scene_clear", reset_studio=True)
    time.sleep(1.2)

    # Clear hero props to build the live 4-Phase AI showcase step-by-step
    summary, _ = client.call("scene_summary")
    for ent in summary["entities"]:
        if "hero" in ent["tags"]:
            client.call("entity_delete", entity_id=ent["entity_id"])
    client.call("camera_update", position=[4.8, 3.3, 6.2], target=[0.0, 1.0, -0.3], fov_y_deg=44.0)
    time.sleep(0.5)

    # Scene 2: Procedural Geometry Nodes Radial Temple + Visual Node Canvas!
    m_marble = client.call("material_create", name="CarraraMarble", base_color=[0.92, 0.90, 0.86, 1.0], roughness=0.25)[0]["material_id"]
    client.call("shader_graph_preset", material_id=m_marble, preset="marble", resolution=256)
    temple = client.call(
        "entity_create_primitive",
        name="AI_RadialTemple",
        primitive={"kind": "cube"},
        translation=[0.0, 1.1, -2.5],
        material_id=m_marble,
        tags=["architecture"],
    )[0]["entity_id"]
    ui_cmd(base_url, selected_entity=temple, focus_tab="geo_nodes")
    time.sleep(0.5)
    client.call("geo_node_graph_preset", entity_id=temple, preset="radial_temple")
    time.sleep(1.8)

    # Scene 3: Half-Edge Pedestal Modeling (Cube -> Inset -> Bevel) with Live Gizmo!
    ui_cmd(base_url, focus_tab="ai", mode="edit")
    m_gold = client.call("material_create", name="PolishedGold", base_color=[0.98, 0.72, 0.25, 1.0], metallic=0.96, roughness=0.16)[0]["material_id"]
    ped = client.call(
        "entity_create_primitive",
        name="AI_BeveledPedestal",
        primitive={"kind": "cube", "size": [1.3, 0.7, 1.3]},
        translation=[-2.1, 0.35, 0.9],
        material_id=m_gold,
    )[0]["entity_id"]
    ui_cmd(base_url, selected_entity=ped)
    time.sleep(0.6)
    client.call("mesh_inset_faces", entity_id=ped, normal_filter=[0, 1, 0], thickness=0.30, depth=0.52)
    time.sleep(0.6)
    client.call("mesh_bevel", entity_id=ped, width=0.08, segments=1)
    time.sleep(0.9)

    # Scene 4: CSG Boolean Difference Sculpture
    m_cobalt = client.call("material_create", name="CobaltCeramic", base_color=[0.16, 0.50, 0.96, 1.0], metallic=0.22, roughness=0.18, clearcoat=0.85)[0]["material_id"]
    block = client.call(
        "entity_create_primitive",
        name="AI_CsgSculpture",
        primitive={"kind": "cube", "size": [1.25, 1.25, 1.25]},
        translation=[0.0, 0.63, 0.9],
        material_id=m_cobalt,
    )[0]["entity_id"]
    cutter = client.call(
        "entity_create_primitive",
        name="BooleanCutter",
        primitive={"kind": "ico_sphere", "radius": 0.78, "subdivisions": 2},
        translation=[0.40, 0.98, 1.32],
    )[0]["entity_id"]
    ui_cmd(base_url, selected_entity=block)
    time.sleep(0.7)
    client.call("mesh_boolean", target_entity_id=block, cutter_entity_id=cutter, op="difference", delete_cutter=True)
    time.sleep(0.9)

    # Scene 5: High-Poly Symmetric Sculpting (switch UI to Sculpt Mode!)
    m_clay = client.call("material_create", name="TerracottaClay", base_color=[0.90, 0.36, 0.24, 1.0], metallic=0.05, roughness=0.42)[0]["material_id"]
    orb = client.call(
        "entity_create_primitive",
        name="AI_SculptedBust",
        primitive={"kind": "ico_sphere", "radius": 0.68, "subdivisions": 4},
        translation=[2.1, 0.70, 0.9],
        material_id=m_clay,
    )[0]["entity_id"]
    ui_cmd(base_url, selected_entity=orb, mode="sculpt")
    time.sleep(0.5)
    for step_s in [0.08, 0.08, 0.08]:
        client.call(
            "sculpt_stroke",
            entity_id=orb,
            stroke={
                "brush": "draw",
                "points": [[0.42, 0.44, 0.28], [0.52, 0.58, 0.26]],
                "radius": 0.30,
                "strength": step_s,
                "symmetry_x": True,
            },
        )
        time.sleep(0.35)
    client.call(
        "sculpt_stroke",
        entity_id=orb,
        stroke={
            "brush": "crease",
            "points": [[0.0, 0.08, 0.68], [0.20, 0.04, 0.64]],
            "radius": 0.24,
            "strength": 0.14,
            "symmetry_x": True,
        },
    )
    time.sleep(0.8)

    # Scene 6: Live Shading Modes Showcase (Wireframe -> Normals -> Cycles-Class ★ PathTrace!)
    ui_cmd(base_url, selected_entity=0, mode="object", focus_tab="ai")
    client.call("camera_update", position=[0.6, 2.7, 6.2], target=[0.0, 0.9, -0.3], fov_y_deg=42.0)
    ui_cmd(base_url, shading="wireframe")
    time.sleep(1.0)
    ui_cmd(base_url, shading="normals")
    time.sleep(1.0)
    # Add a crystal glass orb + glowing lamp before toggling live GPU PathTrace!
    m_glass = client.call("material_create", name="CrystalGlass", base_color=[0.90, 0.98, 1.0, 1.0], roughness=0.03, ior=1.52, transmission=0.95)[0]["material_id"]
    m_lamp = client.call("material_create", name="WarmLamp", base_color=[1.0, 0.72, 0.3, 1.0], emissive=[1.0, 0.5, 0.16], emissive_strength=9.0)[0]["material_id"]
    glass_id = client.call("entity_create_primitive", name="CrystalOrb", primitive={"kind": "uv_sphere", "radius": 0.48, "segments": 40, "rings": 20}, translation=[0.0, 4.0, 0.0], material_id=m_glass)[0]["entity_id"]
    client.call("spatial_place_relative", entity_id=glass_id, target_id=ped, relation="on_top_of", gap=0.01)
    client.call("entity_create_primitive", name="StudioLamp", primitive={"kind": "uv_sphere", "radius": 0.30, "segments": 24, "rings": 12}, translation=[0.0, 2.55, -0.8], material_id=m_lamp, tags=["floating", "light"])
    ui_cmd(base_url, shading="path_trace")
    time.sleep(2.6)  # Let Metal Compute GPU Path Tracer progressively converge live in the viewport!

    # Scene 7: Back to Realtime PBR + Timeline & Physics (Live XPBD Silk Cloth + Rigid Balls!)
    ui_cmd(base_url, shading="pbr", focus_tab="timeline")
    m_silk = client.call("material_create", name="CrimsonSilk", base_color=[0.90, 0.16, 0.28, 1.0], metallic=0.08, roughness=0.42)[0]["material_id"]
    cloth = client.call(
        "entity_create_primitive",
        name="AI_SilkCloth",
        primitive={"kind": "plane", "width": 2.4, "depth": 2.4, "subdivisions_x": 16, "subdivisions_z": 16},
        translation=[0.0, 2.35, 0.9],
        material_id=m_silk,
        tags=["cloth"],
    )[0]["entity_id"]
    client.call("physics_attach_cloth", entity_id=cloth, stiffness=0.92, wind=[0.4, 0.0, 0.2])

    m_chrome = client.call("material_create", name="ChromeBall", base_color=[0.96, 0.97, 0.99, 1.0], metallic=1.0, roughness=0.08)[0]["material_id"]
    for idx, bx in enumerate([-1.1, 1.1]):
        b_id = client.call(
            "entity_create_primitive",
            name=f"PhysBall_{idx+1}",
            primitive={"kind": "uv_sphere", "radius": 0.36, "segments": 28, "rings": 14},
            translation=[bx, 3.6 + idx * 0.6, 1.7],
            material_id=m_chrome,
        )[0]["entity_id"]
        client.call(
            "physics_set_rigid_body",
            entity_id=b_id,
            body={"motion": "dynamic", "collider": {"shape": "sphere", "radius": 0.36}, "mass": 1.0, "restitution": 0.72, "friction": 0.3},
        )

    # Smooth orbit + live physics stepping for 45 frames
    for i in range(45):
        client.call("physics_step", steps=2, dt=1.0 / 60.0)
        angle = 0.2 + (i / 45.0) * math.pi * 0.65
        cx = math.sin(angle) * 6.4
        cz = math.cos(angle) * 6.4
        cy = 2.9 + math.sin(i * 0.12) * 0.35
        client.call("camera_update", position=[cx, cy, cz], target=[0.0, 0.9, -0.1])
        time.sleep(0.05)

    audit, _ = client.call("ai_audit_scene", check_render_exposure=False)
    print(f"Live AI Director complete! Audit score = {audit['quality_score']}/100")


if __name__ == "__main__":
    main()

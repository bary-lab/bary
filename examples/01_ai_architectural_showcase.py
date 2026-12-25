#!/usr/bin/env python3
"""
Example 01: Full AI-Driven 3D Production Pipeline over Headless Metal GPU MCP.

Demonstrates how an AI Agent uses Bary Studio's native MCP tools across all 4 phases:
  1. Atomic `scene_batch` material & geometry setup
  2. Procedural Geometry Nodes (`radial_temple`) + Half-Edge Bevel + CSG Boolean + High-Poly Sculpt
  3. Procedural PBR Shader Nodes (Marble / CyberGrid) + Crystal Glass & Mirror Chrome
  4. Zero-clipping semantic placement (`spatial_place_relative`) & autonomous QA (`ai_audit_scene`)
  5. Cycles-class 64 SPP GPU Compute Path Tracing + À-Trous Denoising
  6. Multi-format industrial export (`.glb`, `.usda` OpenUSD, `.barys`)
"""

from pathlib import Path
from mcp_client import BaryStdioClient


def main() -> None:
    out_dir = Path(__file__).resolve().parent.parent / "recordings" / "examples_out"
    out_dir.mkdir(parents=True, exist_ok=True)

    with BaryStdioClient() as client:
        tools = client.list_tools()
        print(f"Connected to {client.server_info['name']} v{client.server_info['version']} ({len(tools)} MCP tools)")

        # Start clean from Studio preset and remove default hero props
        client.call("scene_clear", reset_studio=True)
        summary, _ = client.call("scene_summary")
        for ent in summary["entities"]:
            if "hero" in ent["tags"]:
                client.call("entity_delete", entity_id=ent["entity_id"])

        # 1. Atomic batch: create studio PBR materials in a single Undo-able transaction
        batch_res, _ = client.call(
            "scene_batch",
            label="Create Showcase Materials",
            commands=[
                {"op": "create_material", "name": "CarraraMarble", "base_color": [0.92, 0.90, 0.86, 1.0], "metallic": 0.02, "roughness": 0.25},
                {"op": "create_material", "name": "CrystalGlass", "base_color": [0.90, 0.98, 1.0, 1.0], "metallic": 0.0, "roughness": 0.03, "ior": 1.52, "transmission": 0.95},
                {"op": "create_material", "name": "MirrorChrome", "base_color": [0.96, 0.97, 0.99, 1.0], "metallic": 1.0, "roughness": 0.05},
                {"op": "create_material", "name": "PolishedGold", "base_color": [0.98, 0.74, 0.28, 1.0], "metallic": 0.98, "roughness": 0.14},
                {"op": "create_material", "name": "CobaltCarved", "base_color": [0.12, 0.45, 0.95, 1.0], "metallic": 0.15, "roughness": 0.20, "clearcoat": 0.85},
                {"op": "create_material", "name": "AmberSunLamp", "base_color": [1.0, 0.75, 0.35, 1.0], "metallic": 0.0, "roughness": 0.2, "emissive": [1.0, 0.52, 0.18], "emissive_strength": 9.0},
            ],
        )
        m_marble, m_glass, m_chrome, m_gold, m_cobalt, m_lamp = [
            r["material_id"] for r in batch_res["results"]
        ]
        # Bake real procedural Carrara Marble textures (Albedo + Normal + MR)
        client.call("shader_graph_preset", material_id=m_marble, preset="marble", resolution=256)

        # 2. Procedural Geometry Nodes Radial Pavilion (placed cleanly behind hero props)
        pav, _ = client.call(
            "entity_create_primitive",
            name="MarblePavilion",
            primitive={"kind": "cube"},
            translation=[0.0, 1.1, -2.8],
            material_id=m_marble,
            tags=["architecture"],
        )
        client.call("geo_node_graph_preset", entity_id=pav["entity_id"], preset="radial_temple")

        # 3. Half-Edge Modeled Beveled Pedestal + Glass Crystal Sphere placed declaratively ON TOP!
        ped, _ = client.call(
            "entity_create_primitive",
            name="GoldPedestal",
            primitive={"kind": "cube", "size": [1.25, 0.65, 1.25]},
            translation=[0.0, 0.325, 0.7],
            material_id=m_gold,
            tags=["hero"],
        )
        client.call("mesh_inset_faces", entity_id=ped["entity_id"], normal_filter=[0, 1, 0], thickness=0.25, depth=0.35)
        client.call("mesh_bevel", entity_id=ped["entity_id"], width=0.07, segments=1)

        orb, _ = client.call(
            "entity_create_primitive",
            name="CrystalOrb",
            primitive={"kind": "uv_sphere", "radius": 0.56, "segments": 48, "rings": 24},
            translation=[5.0, 5.0, 5.0],  # Intentionally arbitrary — spatial solver will align it!
            material_id=m_glass,
            tags=["hero"],
        )
        # Declarative semantic placement: zero floating, zero clipping!
        client.call(
            "spatial_place_relative",
            entity_id=orb["entity_id"],
            target_id=ped["entity_id"],
            relation="on_top_of",
            gap=0.005,
        )

        # 4. Left: CSG Boolean Carved Cobalt Monolith
        mono, _ = client.call(
            "entity_create_primitive",
            name="CarvedMonolith",
            primitive={"kind": "cube", "size": [1.1, 1.1, 1.1]},
            translation=[-1.85, 0.55, 0.65],
            rotation_deg=[0.0, 20.0, 0.0],
            material_id=m_cobalt,
            tags=["hero"],
        )
        cut, _ = client.call(
            "entity_create_primitive",
            name="Cutter",
            primitive={"kind": "ico_sphere", "radius": 0.68, "subdivisions": 2},
            translation=[-1.48, 0.90, 1.02],
        )
        client.call(
            "mesh_boolean",
            target_entity_id=mono["entity_id"],
            cutter_entity_id=cut["entity_id"],
            op="difference",
            delete_cutter=True,
        )

        # 5. Right: Mirror Chrome Sphere + Overhead Warm Emissive Lamp
        client.call(
            "entity_create_primitive",
            name="ChromeOrb",
            primitive={"kind": "uv_sphere", "radius": 0.62, "segments": 48, "rings": 24},
            translation=[1.85, 0.62, 0.65],
            material_id=m_chrome,
            tags=["hero"],
        )
        client.call(
            "entity_create_primitive",
            name="EmissiveLamp",
            primitive={"kind": "uv_sphere", "radius": 0.32, "segments": 32, "rings": 16},
            translation=[0.0, 2.55, -0.4],
            material_id=m_lamp,
            tags=["light", "floating"],
        )

        client.call("camera_update", position=[0.4, 2.6, 6.2], target=[0.0, 0.95, -0.1], fov_y_deg=42.0)

        # 6. Autonomous AI Scene Quality Audit
        audit, _ = client.call("ai_audit_scene", check_render_exposure=True)
        print(f"AI Scene Quality Audit: score={audit['quality_score']}/100, issues={audit['issue_count']}, lum={audit['mean_luminance']:.3f}")

        # 7. Render BOTH Realtime PBR Quad-View & Cycles-Class 64 SPP GPU Path Trace!
        pbr_meta, _ = client.call(
            "viewport_render",
            width=1024,
            height=640,
            shading="pbr",
            quad_view=True,
            save_path=str(out_dir / "01_pavilion_quad_pbr.png"),
            include_image=False,
        )
        print(f"Realtime PBR Quad-View: {pbr_meta['render_ms']:.2f} ms ({pbr_meta['triangles']} tris)")

        pt_meta, _ = client.call(
            "pathtrace_render",
            width=1024,
            height=640,
            samples=64,
            max_bounces=6,
            denoise=True,
            save_path=str(out_dir / "01_pavilion_pathtrace_64spp.png"),
            include_image=False,
        )
        print(f"GPU Compute PathTrace (64 SPP + Denoise): {pt_meta['render_ms']:.1f} ms")

        # 8. Export to .barys, glTF 2.0 (.glb), and Pixar OpenUSD (.usda)
        client.call("scene_save", path=str(out_dir / "01_pavilion.barys"))
        client.call("io_export", path=str(out_dir / "01_pavilion.glb"))
        client.call("io_export", path=str(out_dir / "01_pavilion.usda"))
        print(f"Saved project, GLB, OpenUSD, and renders into {out_dir}")


if __name__ == "__main__":
    main()

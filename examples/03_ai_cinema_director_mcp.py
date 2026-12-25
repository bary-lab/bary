#!/usr/bin/env python3
"""
Bary Studio v2.0 Cinema Engine — AI Cinema Director MCP Example
Demonstrates why Bary Studio's 68-tool native Cinema MCP beats Blender bpy scripts:
  1. Zero fragile Python scripting — pure deterministic JSON-RPC tool calls
  2. One-click Principled BSDF v2 presets (crystal_glass + dispersion, amber_perfume + Beer-Lambert,
     nero_marble, brushed_gold) & micro-beveled procedural cinema assets
  3. Physical RectArea / DiskArea softboxes + Blender AgX Punchy color management + Hex Bokeh DoF
  4. Single-call `cinema_render_aov` returning Beauty PNG + full pixel-aligned AOVs
     (Albedo / Normal / Depth / MotionFlow / EntityID) + automatic exposure self-critique!
"""
import os
from mcp_client import BaryStdioClient


def main():
    out_dir = os.path.abspath("recordings/examples_out/03_ai_cinema_aov")
    os.makedirs(out_dir, exist_ok=True)

    with BaryStdioClient() as mcp:
        tools = mcp.list_tools()
        print(f"Connected to Bary Studio v2.0 Cinema MCP ({len(tools)} native tools)")

        mcp.call("scene_clear", reset_studio=False)

        # 1. Create cinema-grade Principled BSDF v2 materials (with GPU 3D micro-surfaces & optics)
        m_cyc, _ = mcp.call(
            "cinema_create_material",
            name="DarkCyclorama", preset="plaster",
            base_color=[0.10, 0.11, 0.13, 1.0], roughness=0.60,
        )
        m_marble, _ = mcp.call("cinema_create_material", name="NeroMarble", preset="nero_marble")
        m_glass, _ = mcp.call("cinema_create_material", name="Crystal", preset="crystal_glass")
        m_amber, _ = mcp.call("cinema_create_material", name="Amber", preset="amber_perfume")
        m_gold, _ = mcp.call("cinema_create_material", name="Gold", preset="brushed_gold")

        # 2. Compose micro-beveled luxury commercial product scene
        mcp.call(
            "cinema_create_asset",
            name="Cyclorama", asset={"asset": "studio_cyclorama"},
            translation=[0.0, 0.0, -0.5], material_id=m_cyc["material_id"],
        )
        mcp.call(
            "cinema_create_asset",
            name="Plinth",
            asset={"asset": "beveled_box", "size": [1.6, 0.24, 1.2], "bevel": 0.02, "segments": 4},
            translation=[0.0, 0.12, 0.0], material_id=m_marble["material_id"],
        )
        for part, mat in [
            ("perfume_flacon_glass", m_glass["material_id"]),
            ("perfume_flacon_liquid", m_amber["material_id"]),
            ("perfume_flacon_collar", m_gold["material_id"]),
        ]:
            mcp.call(
                "cinema_create_asset",
                name=part, asset={"asset": part, "scale": 1.05},
                translation=[0.0, 0.24, 0.0], rotation_deg=[0.0, -16.0, 0.0],
                material_id=mat,
            )

        # 3. Apply one-click Luxury Studio physical area-light rig + AgX Punchy + Hex Bokeh!
        mcp.call("cinema_apply_lighting_rig", preset="luxury_studio", target=[0.0, 0.65, 0.0])
        mcp.call(
            "cinema_set_environment",
            tone_mapper="agx_punchy", exposure=1.12,
            bloom_intensity=0.07, vignette=0.15, bokeh_blades=6,
        )
        mcp.call(
            "camera_update",
            position=[0.65, 1.05, 2.85], target=[0.0, 0.62, 0.0], fov_y_deg=32.0,
        )

        # 4. Single-call Cinema Render + 6-Channel AOV Suite + AI Exposure Diagnostics!
        res, _ = mcp.call(
            "cinema_render_aov",
            output_dir=out_dir,
            width=960, height=540, samples=48, max_bounces=7,
            aperture=0.024, focus_distance=2.95, include_image=False,
        )
        print(
            f"Rendered Cinema AOV bundle in {res['render_ms']:.1f} ms "
            f"(lum={res['diagnostics']['mean_luminance']:.3f}, "
            f"clipped={res['diagnostics']['clipped_highlight_ratio']*100:.2f}%) -> {out_dir}"
        )


if __name__ == "__main__":
    main()

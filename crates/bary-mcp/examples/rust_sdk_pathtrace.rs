//! Example 03: Programmatic Rust SDK — Scene Construction, Half-Edge Modeling,
//! XPBD Cloth Simulation, High-Poly Sculpt Benchmark & Native Metal GPU Path Tracing.
//!
//! Run with: `cargo run --release --example rust_sdk_pathtrace`

use bary_command::{Command, CommandEngine, CommandSource};
use bary_geo::{BrushFalloff, PrimitiveSpec, SculptBrushKind, SculptStroke, apply_sculpt_stroke};
use bary_render::{
    GpuContext, GpuPathTracer, OffscreenRenderRequest, PathTraceConfig, BaryRenderer, ShadingMode,
};
use bary_scene::SpatialRelation;
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let mut engine = CommandEngine::studio_default();

    // 1. Create a Glass sphere and declaratively stack it on HeroCube via Command Bus
    let glass = engine
        .execute(
            Command::CreateMaterial {
                name: "SapphireGlass".into(),
                base_color: [0.65, 0.92, 1.0, 1.0],
                metallic: 0.0,
                roughness: 0.03,
                emissive: [0.0; 3],
                emissive_strength: 0.0,
                ior: 1.52,
                transmission: 0.95,
                clearcoat: 0.9,
            },
            CommandSource::Script,
        )?
        .material_id
        .unwrap();

    let hero_cube = engine
        .scene()
        .find_entity_by_name("HeroCube")
        .expect("HeroCube exists");
    engine.execute(
        Command::MeshBevel {
            entity_id: hero_cube,
            width: 0.10,
            segments: 1,
        },
        CommandSource::Script,
    )?;

    let sphere = engine
        .execute(
            Command::CreatePrimitive {
                name: "SapphireOrb".into(),
                primitive: PrimitiveSpec::UvSphere {
                    radius: 0.52,
                    segments: 48,
                    rings: 24,
                },
                translation: [0.0, 4.0, 0.0],
                rotation_deg: [0.0; 3],
                scale: [1.0; 3],
                material_id: Some(glass),
                parent: None,
                tags: vec!["sdk_demo".into()],
                metadata: serde_json::Value::Null,
            },
            CommandSource::Script,
        )?
        .entity_id
        .unwrap();

    engine.execute(
        Command::PlaceRelative {
            entity_id: sphere,
            target_id: Some(hero_cube),
            relation: SpatialRelation::OnTopOf,
            gap: 0.005,
        },
        CommandSource::Script,
    )?;

    // 2. Benchmark High-Poly Sculpting (327,680 triangles / 163,842 vertices!)
    let mut dense = PrimitiveSpec::IcoSphere {
        radius: 1.0,
        subdivisions: 7,
    }
    .build();
    let sculpt_res = apply_sculpt_stroke(
        &mut dense,
        &SculptStroke {
            brush: SculptBrushKind::Draw,
            points: vec![[0.98, 0.0, 0.0]],
            radius: 0.25,
            strength: 0.1,
            falloff: BrushFalloff::Smooth,
            symmetry_x: true,
            symmetry_y: false,
            symmetry_z: false,
            color: None,
        },
    );
    println!(
        "[Benchmark] High-Poly Sculpt ({} tris / {} verts): {} verts updated in {:.2} ms",
        dense.triangle_count(),
        dense.vertex_count(),
        sculpt_res.affected_vertices,
        sculpt_res.stroke_ms
    );

    // 3. Benchmark Realtime Metal PBR (100k+ triangles)
    let ctx = GpuContext::new_headless()?;
    println!(
        "[GPU] {} ({})",
        ctx.adapter_name, ctx.backend_name
    );
    let mut raster = BaryRenderer::new(ctx.clone());
    let mut bench_scene = engine.scene().clone();
    bench_scene.add_mesh("BenchDense", dense);
    let pbr_frame = raster.render_offscreen(
        engine.scene(),
        &OffscreenRenderRequest {
            width: 1280,
            height: 720,
            shading: ShadingMode::Pbr,
            ..Default::default()
        },
    )?;
    pbr_frame
        .save_png("recordings/examples_out/03_rust_sdk_pbr.png")
        .map_err(|e| anyhow::anyhow!(e))?;
    println!(
        "[Benchmark] Metal 4x MSAA PBR 1280x720 (incl. PNG readback): {:.2} ms",
        pbr_frame.render_ms
    );

    // 4. Native WGSL Compute GPU Path Tracer (64 SPP + À-Trous Denoise)
    let mut pt = GpuPathTracer::new(ctx);
    let t0 = Instant::now();
    let pt_frame = pt.render_offline(
        engine.scene(),
        &PathTraceConfig {
            width: 1024,
            height: 640,
            samples: 64,
            max_bounces: 6,
            denoise: true,
            ..Default::default()
        },
    )?;
    pt_frame
        .save_png("recordings/examples_out/03_rust_sdk_pathtrace.png")
        .map_err(|e| anyhow::anyhow!(e))?;
    println!(
        "[Benchmark] Metal Compute PathTrace 1024x640 @ 64 SPP + Denoise: {:.1} ms (total {:.1} ms)",
        pt_frame.render_ms,
        t0.elapsed().as_secs_f64() * 1000.0
    );

    Ok(())
}

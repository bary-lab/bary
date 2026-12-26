//! Bary Studio v1.0.0 — Reproducible 30-Second Killer Demo
//!
//! End-to-end deterministic pipeline:
//! 1. Programmatically constructs an Industrial Robotic Display Pedestal scene via `CommandEngine`
//!    with two intentional defects: an overlapping inspection collar + a floating calibration block.
//! 2. Runs `ai_audit_scene` (verifies both `overlap` and `floating` issues are detected).
//! 3. Runs `ai_autofix_scene` (verifies both defects are resolved & quality score improves).
//! 4. Renders a real headless GPU 1280×720 4× MSAA PBR frame via `BaryRenderer`.
//! 5. Exports canonical `bary.scene.v1` JSON, binary glTF 2.0 `.glb`, and a single-file
//!    interactive Bary Web HTML showcase (`< 40 KB`).
//!
//! Run:
//!   cargo run --release --example killer_demo_30s
//!   cargo run --release --example killer_demo_30s -- --out /tmp/bary_demo

use bary_command::{Command, CommandEngine, CommandSource};
use bary_geo::PrimitiveSpec;
use bary_io::{
    BARY_SCENE_IR_SCHEMA, BarySceneIR, export_asset, export_bary_ir_json,
    export_scene_to_bary_web_html, import_bary_ir_json,
};
use bary_mcp::{
    AutofixOptions, GpuViewportBackend, SharedEngine, run_scene_audit, run_scene_autofix,
};
use bary_render::{BaryRenderer, GpuContext, OffscreenRenderRequest, ShadingMode};
use bary_scene::{LightKind, Scene};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn parse_out_dir() -> PathBuf {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--out"
            && let Some(dir) = args.next()
        {
            return PathBuf::from(dir);
        }
        if let Some(dir) = arg.strip_prefix("--out=") {
            return PathBuf::from(dir);
        }
    }
    std::env::temp_dir().join("bary_studio_killer_demo_30s")
}

fn exec(engine: &mut CommandEngine, cmd: Command) -> anyhow::Result<bary_command::CommandResult> {
    engine
        .execute(cmd, CommandSource::Script)
        .map_err(|e| anyhow::anyhow!("{e}"))
}

fn build_industrial_pedestal_scene() -> anyhow::Result<CommandEngine> {
    let mut engine = CommandEngine::new(Scene::new_empty("IndustrialRoboticPedestal"));

    // Studio environment & lighting
    exec(
        &mut engine,
        Command::UpdateEnvironment {
            sky_zenith: Some([0.14, 0.17, 0.23]),
            sky_horizon: Some([0.06, 0.07, 0.10]),
            ground_color: Some([0.03, 0.035, 0.045]),
            sun_direction: Some([-0.52, -0.78, -0.35]),
            sun_color: Some([1.0, 0.96, 0.90]),
            ambient_intensity: Some(0.32),
            exposure: Some(1.08),
            show_grid: Some(false),
        },
    )?;

    exec(
        &mut engine,
        Command::CreateLight {
            name: "StudioKeySun".into(),
            kind: LightKind::Directional,
            position: [4.0, 6.0, 4.0],
            direction: [-0.55, -0.76, -0.34],
            color: [1.0, 0.96, 0.90],
            intensity: 3.4,
            range: 40.0,
            cast_shadows: true,
        },
    )?;
    exec(
        &mut engine,
        Command::CreateLight {
            name: "CyanRimFill".into(),
            kind: LightKind::Point,
            position: [-3.2, 2.8, -2.4],
            direction: [0.0, -1.0, 0.0],
            color: [0.35, 0.85, 1.0],
            intensity: 14.0,
            range: 18.0,
            cast_shadows: false,
        },
    )?;

    // Industrial PBR Materials
    let mat_floor = exec(
        &mut engine,
        Command::CreateMaterial {
            name: "AnodizedSlateFloor".into(),
            base_color: [0.16, 0.18, 0.21, 1.0],
            metallic: 0.10,
            roughness: 0.58,
            emissive: [0.0; 3],
            emissive_strength: 0.0,
            ior: 1.5,
            transmission: 0.0,
            clearcoat: 0.0,
        },
    )?
    .material_id
    .unwrap();

    let mat_titanium = exec(
        &mut engine,
        Command::CreateMaterial {
            name: "BrushedTitanium".into(),
            base_color: [0.70, 0.74, 0.79, 1.0],
            metallic: 0.88,
            roughness: 0.24,
            emissive: [0.0; 3],
            emissive_strength: 0.0,
            ior: 1.5,
            transmission: 0.0,
            clearcoat: 0.25,
        },
    )?
    .material_id
    .unwrap();

    let mat_graphite = exec(
        &mut engine,
        Command::CreateMaterial {
            name: "CarbonGraphite".into(),
            base_color: [0.14, 0.15, 0.17, 1.0],
            metallic: 0.35,
            roughness: 0.38,
            emissive: [0.0; 3],
            emissive_strength: 0.0,
            ior: 1.5,
            transmission: 0.0,
            clearcoat: 0.35,
        },
    )?
    .material_id
    .unwrap();

    let mat_amber = exec(
        &mut engine,
        Command::CreateMaterial {
            name: "SafetyAmberAlloy".into(),
            base_color: [0.95, 0.52, 0.08, 1.0],
            metallic: 0.22,
            roughness: 0.32,
            emissive: [0.0; 3],
            emissive_strength: 0.0,
            ior: 1.5,
            transmission: 0.0,
            clearcoat: 0.5,
        },
    )?
    .material_id
    .unwrap();

    let mat_cyan_glow = exec(
        &mut engine,
        Command::CreateMaterial {
            name: "DiagnosticCyanRing".into(),
            base_color: [0.12, 0.90, 1.0, 1.0],
            metallic: 0.1,
            roughness: 0.15,
            emissive: [0.10, 0.88, 1.0],
            emissive_strength: 4.5,
            ior: 1.5,
            transmission: 0.0,
            clearcoat: 0.8,
        },
    )?
    .material_id
    .unwrap();

    let mat_optic = exec(
        &mut engine,
        Command::CreateMaterial {
            name: "SapphireOpticCore".into(),
            base_color: [0.45, 0.86, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.05,
            emissive: [0.05, 0.22, 0.35],
            emissive_strength: 0.8,
            ior: 1.54,
            transmission: 0.85,
            clearcoat: 1.0,
        },
    )?
    .material_id
    .unwrap();

    // Floor plane (tagged as floor/environment so it stays grounded reference)
    exec(
        &mut engine,
        Command::CreatePrimitive {
            name: "StudioFloor".into(),
            primitive: PrimitiveSpec::Plane {
                width: 14.0,
                depth: 14.0,
                subdivisions_x: 4,
                subdivisions_z: 4,
            },
            translation: [0.0, 0.0, 0.0],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: Some(mat_floor),
            parent: None,
            tags: vec!["floor".into(), "environment".into()],
            metadata: serde_json::Value::Null,
        },
    )?;

    // Industrial Robotic Display Pedestal Stack (touching cleanly without penetration)
    exec(
        &mut engine,
        Command::CreatePrimitive {
            name: "PedestalPlinth".into(),
            primitive: PrimitiveSpec::Cylinder {
                radius: 1.15,
                height: 0.26,
                segments: 32,
            },
            translation: [0.0, 0.13, 0.0],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: Some(mat_graphite),
            parent: None,
            tags: vec!["pedestal".into(), "hero".into()],
            metadata: serde_json::Value::Null,
        },
    )?;

    exec(
        &mut engine,
        Command::CreatePrimitive {
            name: "TurretCore".into(),
            primitive: PrimitiveSpec::Cylinder {
                radius: 0.56,
                height: 0.50,
                segments: 28,
            },
            translation: [0.0, 0.515, 0.0],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: Some(mat_titanium),
            parent: None,
            tags: vec!["robotics".into(), "hero".into()],
            metadata: serde_json::Value::Null,
        },
    )?;

    exec(
        &mut engine,
        Command::CreatePrimitive {
            name: "SensorRing".into(),
            primitive: PrimitiveSpec::Torus {
                major_radius: 0.60,
                minor_radius: 0.045,
                major_segments: 32,
                minor_segments: 12,
            },
            translation: [0.0, 0.815, 0.0],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: Some(mat_cyan_glow),
            parent: None,
            tags: vec!["robotics".into(), "hero".into()],
            metadata: serde_json::Value::Null,
        },
    )?;

    exec(
        &mut engine,
        Command::CreatePrimitive {
            name: "ActuatorColumn".into(),
            primitive: PrimitiveSpec::Cube {
                size: [0.36, 0.78, 0.36],
            },
            translation: [0.0, 1.255, 0.0],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: Some(mat_titanium),
            parent: None,
            tags: vec!["robotics".into(), "hero".into()],
            metadata: serde_json::Value::Null,
        },
    )?;

    exec(
        &mut engine,
        Command::CreatePrimitive {
            name: "OpticPayloadOrb".into(),
            primitive: PrimitiveSpec::UvSphere {
                radius: 0.28,
                segments: 24,
                rings: 14,
            },
            translation: [0.0, 1.93, 0.0],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: Some(mat_optic),
            parent: None,
            tags: vec!["robotics".into(), "hero".into()],
            metadata: serde_json::Value::Null,
        },
    )?;

    // INTENTIONAL DEFECT #1: Penetrating Inspection Housing intersecting TurretCore!
    exec(
        &mut engine,
        Command::CreatePrimitive {
            name: "InspectionHousing".into(),
            primitive: PrimitiveSpec::Cube {
                size: [0.58, 0.44, 0.58],
            },
            translation: [0.55, 0.48, 0.0], // deeply overlaps TurretCore along +X!
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: Some(mat_amber),
            parent: None,
            tags: vec!["robotics".into(), "defect_overlap".into()],
            metadata: serde_json::Value::Null,
        },
    )?;

    // INTENTIONAL DEFECT #2: Floating Calibration Block suspended high in mid-air!
    exec(
        &mut engine,
        Command::CreatePrimitive {
            name: "CalibrationBlock".into(),
            primitive: PrimitiveSpec::Cube {
                size: [0.38, 0.38, 0.38],
            },
            translation: [-1.55, 2.55, 0.35], // floating >2.3m above studio floor!
            rotation_deg: [0.0, 20.0, 0.0],
            scale: [1.0; 3],
            material_id: Some(mat_amber),
            parent: None,
            tags: vec!["calibration".into(), "defect_floating".into()],
            metadata: serde_json::Value::Null,
        },
    )?;

    // Hero studio camera
    exec(
        &mut engine,
        Command::UpdateCamera {
            camera_id: None,
            position: Some([3.6, 2.35, 4.1]),
            target: Some([0.0, 0.95, 0.0]),
            fov_y_deg: Some(42.0),
            near: None,
            far: None,
            shift_x: None,
            shift_y: None,
            set_active: true,
        },
    )?;

    Ok(engine)
}

fn main() -> anyhow::Result<()> {
    let total_t0 = Instant::now();
    let out_dir = parse_out_dir();
    std::fs::create_dir_all(&out_dir)?;

    println!("==================================================================");
    println!(" Bary Studio v1.0.0 — Reproducible 30-Second Killer Demo");
    println!(" Output dir: {}", out_dir.display());
    println!("==================================================================");

    // Step 1: Build industrial robotic display pedestal scene with intentional defects
    let t_build = Instant::now();
    let engine = build_industrial_pedestal_scene()?;
    let build_ms = t_build.elapsed().as_secs_f64() * 1000.0;
    let entity_count = engine.scene().entities.len();
    let tri_count = engine.scene().total_triangles();
    println!(
        "[1/5] Built Industrial Robotic Display Pedestal ({entity_count} entities, {tri_count} tris) in {build_ms:.2} ms"
    );

    // Step 2: Initialize headless GPU context & shared MCP engine
    let t_gpu = Instant::now();
    let gpu_ctx = GpuContext::new_headless()?;
    let adapter_name = gpu_ctx.adapter_name.clone();
    let backend_name = gpu_ctx.backend_name.clone();
    let viewport_backend = Arc::new(GpuViewportBackend::from_context(gpu_ctx.clone()));
    let engine_arc = Arc::new(Mutex::new(engine));
    let shared = SharedEngine::new(engine_arc.clone(), viewport_backend, None);
    let gpu_init_ms = t_gpu.elapsed().as_secs_f64() * 1000.0;
    println!("[GPU] {adapter_name} ({backend_name}) ready in {gpu_init_ms:.2} ms");

    // Step 3: Run ai_audit_scene -> verify both intentional defects caught
    let t_audit = Instant::now();
    let audit_before = run_scene_audit(&shared, false).map_err(|e| anyhow::anyhow!(e))?;
    let audit_ms = t_audit.elapsed().as_secs_f64() * 1000.0;
    let score_before = audit_before["quality_score"].as_i64().unwrap_or(0);
    let issues_before = audit_before["issues"].as_array().cloned().unwrap_or_default();
    let cats_before: Vec<&str> = issues_before
        .iter()
        .filter_map(|i| i["category"].as_str())
        .collect();
    anyhow::ensure!(
        cats_before.contains(&"overlap"),
        "expected ai_audit_scene to catch intentional penetration, got: {cats_before:?}"
    );
    anyhow::ensure!(
        cats_before.contains(&"floating"),
        "expected ai_audit_scene to catch floating calibration block, got: {cats_before:?}"
    );
    println!(
        "[2/5] ai_audit_scene caught {} issue(s) {:?} | score={score_before}/100 ({audit_ms:.2} ms)",
        issues_before.len(),
        cats_before
    );

    // Step 4: Run ai_autofix_scene -> verify defects resolved & score improves
    let t_fix = Instant::now();
    let autofix = run_scene_autofix(&shared, AutofixOptions::default())
        .map_err(|e| anyhow::anyhow!(e))?;
    let fix_ms = t_fix.elapsed().as_secs_f64() * 1000.0;
    let fix_count = autofix["fix_count"].as_u64().unwrap_or(0);
    let score_after = autofix["score_after"].as_i64().unwrap_or(0);
    let cats_after: Vec<String> = autofix["audit_after"]["issues"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|i| i["category"].as_str().map(str::to_string))
        .collect();
    anyhow::ensure!(
        score_after > score_before,
        "expected quality score improvement: before={score_before}, after={score_after}"
    );
    anyhow::ensure!(
        !cats_after.iter().any(|c| c == "overlap"),
        "expected overlap resolved after autofix, remaining: {cats_after:?}"
    );
    anyhow::ensure!(
        !cats_after.iter().any(|c| c == "floating"),
        "expected floating block grounded after autofix, remaining: {cats_after:?}"
    );
    println!(
        "[3/5] ai_autofix_scene applied {fix_count} fix(es) | score {score_before} -> {score_after}/100 (delta +{}) ({fix_ms:.2} ms)",
        score_after - score_before
    );

    // Snapshot fixed scene for rendering & multi-format export
    let fixed_scene = engine_arc
        .lock()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .scene()
        .clone();

    // Step 5: Render real headless GPU 1280×720 4× MSAA PBR frame via BaryRenderer
    let t_render = Instant::now();
    let mut renderer = BaryRenderer::new(gpu_ctx);
    let frame = renderer.render_offscreen(
        &fixed_scene,
        &OffscreenRenderRequest {
            width: 1280,
            height: 720,
            shading: ShadingMode::Pbr,
            ..Default::default()
        },
    )?;
    let png_path = out_dir.join("pedestal_render_1280x720.png");
    frame
        .save_png(&png_path)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let png_bytes = std::fs::metadata(&png_path)?.len();
    let render_total_ms = t_render.elapsed().as_secs_f64() * 1000.0;
    anyhow::ensure!(
        frame.rgba.chunks_exact(4).any(|px| px[0] > 16 || px[1] > 16 || px[2] > 16),
        "rendered GPU frame must contain non-black pixel data"
    );
    println!(
        "[4/5] BaryRenderer GPU PBR 1280x720 (4x MSAA): {:.2} ms render ({render_total_ms:.2} ms incl. PNG) -> {} ({:.1} KB)",
        frame.render_ms,
        png_path.display(),
        png_bytes as f64 / 1024.0
    );

    // Step 6: Export canonical bary.scene.v1 JSON + binary .glb + single-file Bary Web HTML (< 40 KB)
    let t_export = Instant::now();

    let ir_path = out_dir.join("pedestal_scene.bary.json");
    let ir_json = export_bary_ir_json(&fixed_scene)?;
    let ir_parsed: BarySceneIR = serde_json::from_str(&ir_json)?;
    anyhow::ensure!(ir_parsed.schema == BARY_SCENE_IR_SCHEMA);
    let _ir_roundtrip = import_bary_ir_json(&ir_json)?;
    std::fs::write(&ir_path, &ir_json)?;
    let ir_bytes = ir_json.len();

    let glb_path = out_dir.join("pedestal_scene.glb");
    export_asset(&fixed_scene, &glb_path)?;
    let glb_bytes = std::fs::metadata(&glb_path)?.len() as usize;
    let glb_header = std::fs::read(&glb_path)?;
    anyhow::ensure!(glb_header.starts_with(b"glTF"), "invalid GLB magic header");

    let html_path = out_dir.join("pedestal_showcase.html");
    let html = export_scene_to_bary_web_html(&fixed_scene, "Industrial Robotic Display Pedestal")?;
    let html_bytes = html.len();
    anyhow::ensure!(
        html_bytes < 40_960,
        "Bary Web HTML exceeded 40 KB budget: {html_bytes} bytes"
    );
    std::fs::write(&html_path, &html)?;
    let export_ms = t_export.elapsed().as_secs_f64() * 1000.0;

    let total_ms = total_t0.elapsed().as_secs_f64() * 1000.0;
    println!("[5/5] Multi-format exports completed in {export_ms:.2} ms:");
    println!(
        "      - bary.scene.v1 JSON : {:>7} bytes ({:.2} KB) -> {}",
        ir_bytes,
        ir_bytes as f64 / 1024.0,
        ir_path.display()
    );
    println!(
        "      - Binary glTF (.glb) : {:>7} bytes ({:.2} KB) -> {}",
        glb_bytes,
        glb_bytes as f64 / 1024.0,
        glb_path.display()
    );
    println!(
        "      - Bary Web HTML      : {:>7} bytes ({:.2} KB, < 40 KB budget OK) -> {}",
        html_bytes,
        html_bytes as f64 / 1024.0,
        html_path.display()
    );
    println!("==================================================================");
    println!(
        " TOTAL END-TO-END WALL TIME: {:.2} ms ({:.3} s)  [PASS]",
        total_ms,
        total_ms / 1000.0
    );
    println!("==================================================================");

    Ok(())
}

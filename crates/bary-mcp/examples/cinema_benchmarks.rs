//! Bary Studio v2.0 "Cinema Engine" — 3 Cinematic Photorealism & Speed Benchmark Scenes
//! Exports identical `.glb` geometry + physical camera/light/material JSON manifests so
//! official Blender 5.3.1 Cycles (Apple Silicon Metal GPU) renders the exact same scenes A/B!
//!
//! Run:
//!   cargo run --release -p bary-app --example cinema_benchmarks -- all

use bary_command::{Command, CommandEngine, CommandSource};
use bary_geo::{CinemaAssetSpec, PrimitiveSpec};
use bary_io::export_asset;
use bary_math::Vec3;
use bary_render::{GpuContext, GpuPathTracer, PathTraceConfig, RenderFrameOutput};
use bary_scene::{LightKind, ProceduralSurface, Scene, SkyModel, ToneMapper};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let out_dir = PathBuf::from("benchmarks/out");
    std::fs::create_dir_all(&out_dir)?;

    let ctx = GpuContext::new_headless()?;
    println!("Bary Studio v2.0 Cinema Engine GPU: {} ({})", ctx.adapter_name, ctx.backend_name);
    let mut pt = GpuPathTracer::new(ctx);

    let mut summary = serde_json::Map::new();

    if mode == "all" || mode == "case_a" {
        let res = run_case_a_perfume_studio(&mut pt, &out_dir)?;
        summary.insert("case_a_perfume_studio".into(), res);
    }
    if mode == "all" || mode == "case_b" {
        let res = run_case_b_archviz_interior(&mut pt, &out_dir)?;
        summary.insert("case_b_archviz_interior".into(), res);
    }
    if mode == "all" || mode == "case_c" || mode == "case_c_video" {
        let do_video = mode == "all" || mode == "case_c_video";
        let res = run_case_c_cyberpunk_alley(&mut pt, &out_dir, do_video)?;
        summary.insert("case_c_cyberpunk_alley".into(), res);
    }

    std::fs::write(
        out_dir.join("bary_studio_metrics.json"),
        serde_json::to_string_pretty(&summary)?,
    )?;
    println!("\nSaved Bary Studio v2.0 benchmark metrics -> benchmarks/out/bary_studio_metrics.json");
    Ok(())
}

fn exec(engine: &mut CommandEngine, cmd: Command) -> bary_command::CommandResult {
    engine.execute(cmd, CommandSource::Script).expect("command ok")
}

struct BlenderExportOpts<'a> {
    case_name: &'a str,
    aperture: f32,
    focus_distance: f32,
    samples: u32,
    max_bounces: u32,
    video_cameras: Option<Vec<serde_json::Value>>,
}

/// Export identical geometry (.glb) + complete camera/light/material/environment manifest for Blender Cycles!
fn export_for_blender(
    scene: &Scene,
    out_dir: &Path,
    opts: BlenderExportOpts<'_>,
) -> anyhow::Result<()> {
    let BlenderExportOpts {
        case_name,
        aperture,
        focus_distance,
        samples,
        max_bounces,
        video_cameras,
    } = opts;
    let glb_path = out_dir.join(format!("{case_name}.glb"));
    export_asset(scene, &glb_path)?;

    let cam = scene.active_camera();
    let entities: Vec<_> = scene
        .entities
        .values()
        .map(|e| {
            json!({
                "name": e.name,
                "material_name": e.material_id.and_then(|mid| scene.materials.get(&mid)).map(|m| m.name.clone()),
            })
        })
        .collect();
    let materials: Vec<_> = scene
        .materials
        .values()
        .map(|m| {
            json!({
                "name": m.name,
                "base_color": m.base_color,
                "metallic": m.metallic,
                "roughness": m.roughness,
                "emissive": m.emissive,
                "emissive_strength": m.emissive_strength,
                "ior": m.ior,
                "transmission": m.transmission,
                "clearcoat": m.clearcoat,
                "clearcoat_roughness": m.clearcoat_roughness,
                "subsurface": m.subsurface,
                "subsurface_color": m.subsurface_color,
                "subsurface_radius": m.subsurface_radius,
                "anisotropy": m.anisotropy,
                "sheen": m.sheen,
                "sheen_tint": m.sheen_tint,
                "absorption_color": m.absorption_color,
                "absorption_distance": m.absorption_distance,
                "dispersion": m.dispersion,
                "procedural_surface": m.procedural_surface,
            })
        })
        .collect();
    let lights: Vec<_> = scene
        .lights
        .values()
        .filter(|l| l.enabled)
        .map(|l| {
            json!({
                "name": l.name,
                "kind": l.kind,
                "position": l.position.to_array(),
                "direction": l.direction.to_array(),
                "up": l.up.to_array(),
                "color": l.color,
                "intensity": l.intensity,
                "size": l.size,
                "spread_deg": l.spread_deg,
                "visible_to_camera": l.visible_to_camera,
            })
        })
        .collect();

    let manifest = json!({
        "case_name": case_name,
        "glb_path": glb_path.file_name().unwrap().to_string_lossy(),
        "width": 1280,
        "height": 720,
        "samples": samples,
        "max_bounces": max_bounces,
        "camera": {
            "position": cam.position.to_array(),
            "target": cam.target.to_array(),
            "fov_y_deg": cam.fov_y_deg,
            "aperture": aperture,
            "focus_distance": focus_distance,
        },
        "environment": {
            "sky_model": scene.environment.sky_model,
            "sky_zenith": scene.environment.sky_zenith,
            "sky_horizon": scene.environment.sky_horizon,
            "ground_color": scene.environment.ground_color,
            "sun_elevation_deg": scene.environment.sun_elevation_deg,
            "sun_azimuth_deg": scene.environment.sun_azimuth_deg,
            "turbidity": scene.environment.turbidity,
            "ambient_intensity": scene.environment.ambient_intensity,
            "fog_density": scene.environment.fog_density,
            "fog_height_falloff": scene.environment.fog_height_falloff,
            "fog_anisotropy": scene.environment.fog_anisotropy,
            "fog_albedo": scene.environment.fog_albedo,
            "exposure": scene.environment.exposure,
            "bloom_intensity": scene.environment.bloom_intensity,
            "shutter_angle": scene.environment.shutter_angle,
        },
        "entities": entities,
        "materials": materials,
        "lights": lights,
        "video_cameras": video_cameras,
    });
    std::fs::write(
        out_dir.join(format!("{case_name}_manifest.json")),
        serde_json::to_string_pretty(&manifest)?,
    )?;
    Ok(())
}

fn save_aovs(out_dir: &Path, case_name: &str, aovs: &bary_render::CinemaAovOutput) -> anyhow::Result<()> {
    let dir = out_dir.join(format!("{case_name}_aovs"));
    std::fs::create_dir_all(&dir)?;
    aovs.beauty
        .save_png(out_dir.join(format!("{case_name}_bary_studio.png")))
        .map_err(|e| anyhow::anyhow!(e))?;
    aovs.beauty
        .save_png(dir.join("beauty.png"))
        .map_err(|e| anyhow::anyhow!(e))?;
    let w = aovs.beauty.width;
    let h = aovs.beauty.height;
    for (fname, buf) in [
        ("albedo.png", &aovs.albedo_rgba),
        ("normal.png", &aovs.normal_rgba),
        ("depth.png", &aovs.depth_rgba),
        ("motion.png", &aovs.motion_rgba),
        ("entity_id.png", &aovs.entity_id_rgba),
    ] {
        RenderFrameOutput {
            width: w,
            height: h,
            rgba: buf.clone(),
            render_ms: 0.0,
            draw_calls: 0,
            triangles: 0,
        }
        .save_png(dir.join(fname))
        .map_err(|e| anyhow::anyhow!(e))?;
    }
    Ok(())
}

// ============================================================================
// CASE A: Luxury Haute-Parfumerie Studio Product Shot
// Tests: Double-wall Crystal Glass Refraction + Beer-Lambert Amber Liquid +
//        Spectral RGB Dispersion + Anisotropic Brushed Gold + Veined Marble +
//        4 Physical Softbox Area Lights + Shallow DoF Hex Bokeh + AgX Punchy
// ============================================================================
fn run_case_a_perfume_studio(
    pt: &mut GpuPathTracer,
    out_dir: &Path,
) -> anyhow::Result<serde_json::Value> {
    println!("\n=== CASE A: Luxury Haute-Parfumerie Studio (1280x720 @ 96 SPP) ===");
    let mut engine = CommandEngine::new(Scene::new_empty("CaseA_PerfumeStudio"));

    // Materials
    let m_cyc = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "CharcoalCyclorama".into(),
        preset: Some("plaster".into()),
        base_color: Some([0.11, 0.115, 0.13, 1.0]),
        metallic: None,
        roughness: Some(0.62),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None,
        procedural_surface: Some(ProceduralSurface::PlasterStucco {
            secondary_color: [0.08, 0.085, 0.095],
            scale: 2.2,
            bump_strength: 0.05,
            roughness_variation: 0.12,
        }),
    }).material_id;

    let m_nero = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "NeroMarquinaMarble".into(),
        preset: Some("nero_marble".into()),
        base_color: None, metallic: None, roughness: Some(0.11),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.55), clearcoat_roughness: Some(0.04), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_carrara = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "CarraraMarble".into(),
        preset: Some("carrara_marble".into()),
        base_color: None, metallic: None, roughness: Some(0.15),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.4), clearcoat_roughness: Some(0.06), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_travertine = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "WarmTravertine".into(),
        preset: Some("travertine".into()),
        base_color: Some([0.46, 0.41, 0.35, 1.0]),
        metallic: None, roughness: Some(0.55),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_glass = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "CrystalGlass".into(),
        preset: Some("crystal_glass".into()),
        base_color: None, metallic: None, roughness: Some(0.015),
        emissive: None, emissive_strength: None, ior: Some(1.54), transmission: Some(0.98),
        clearcoat: Some(0.35), clearcoat_roughness: Some(0.01), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None,
        absorption_color: Some([0.96, 0.98, 1.0]), absorption_distance: Some(0.55),
        dispersion: Some(0.045), procedural_surface: None,
    }).material_id;

    let m_amber = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "AmberPerfumeLiquid".into(),
        preset: Some("amber_perfume".into()),
        base_color: Some([0.99, 0.72, 0.30, 1.0]),
        metallic: None, roughness: Some(0.02),
        emissive: None, emissive_strength: None, ior: Some(1.38), transmission: Some(0.96),
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None,
        absorption_color: Some([0.85, 0.36, 0.06]), absorption_distance: Some(0.18),
        dispersion: Some(0.012), procedural_surface: None,
    }).material_id;

    let m_rose = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "RosePerfumeLiquid".into(),
        preset: Some("rose_perfume".into()),
        base_color: None, metallic: None, roughness: None,
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_gold = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "BrushedChampagneGold".into(),
        preset: Some("brushed_gold".into()),
        base_color: None, metallic: None, roughness: Some(0.17),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: Some(0.70),
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_obsidian = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "PolishedObsidian".into(),
        preset: Some("obsidian".into()),
        base_color: None, metallic: None, roughness: Some(0.08),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.90), clearcoat_roughness: Some(0.03), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    // Studio Cyclorama & Architectural Fluted Backdrop
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "StudioCyclorama".into(),
        asset: CinemaAssetSpec::StudioCyclorama { width: 12.0, depth: 8.5, height: 6.0, curve_radius: 2.0 },
        translation: [0.0, 0.0, -0.5], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_cyc, parent: None, tags: vec!["studio".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "FlutedBackdrop".into(),
        asset: CinemaAssetSpec::FlutedBackdrop { width: 3.6, height: 3.0, depth: 0.28, flutes: 22 },
        translation: [0.25, 0.0, -1.65], rotation_deg: [0.0, -8.0, 0.0], scale: [1.0; 3],
        material_id: m_travertine, parent: None, tags: vec!["backdrop".into()],
    });

    // Stepped Luxury Marble Plinths (Nero Marquina primary + Carrara accent riser)
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "NeroMainPlinth".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [1.85, 0.24, 1.35], bevel: 0.018, segments: 4 },
        translation: [0.0, 0.12, 0.0], rotation_deg: [0.0, 8.0, 0.0], scale: [1.0; 3],
        material_id: m_nero, parent: None, tags: vec!["plinth".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "CarraraHeroRiser".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [0.96, 0.14, 0.82], bevel: 0.016, segments: 4 },
        translation: [-0.08, 0.31, 0.04], rotation_deg: [0.0, -4.0, 0.0], scale: [1.0; 3],
        material_id: m_carrara, parent: None, tags: vec!["plinth".into()],
    });

    // Hero Haute-Parfumerie Crystal Bottle sitting cleanly on CarraraHeroRiser (top y = 0.38)
    let hero_pos = [-0.08, 0.38, 0.06];
    let hero_rot = [0.0, -16.0, 0.0];
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "HeroFlaconGlass".into(),
        asset: CinemaAssetSpec::PerfumeFlaconGlass { scale: 1.05 },
        translation: hero_pos, rotation_deg: hero_rot, scale: [1.0; 3],
        material_id: m_glass, parent: None, tags: vec!["hero".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "HeroFlaconLiquid".into(),
        asset: CinemaAssetSpec::PerfumeFlaconLiquid { scale: 1.05 },
        translation: hero_pos, rotation_deg: hero_rot, scale: [1.0; 3],
        material_id: m_amber, parent: None, tags: vec!["hero".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "HeroFlaconCollar".into(),
        asset: CinemaAssetSpec::PerfumeFlaconCollar { scale: 1.05 },
        translation: hero_pos, rotation_deg: hero_rot, scale: [1.0; 3],
        material_id: m_gold, parent: None, tags: vec!["hero".into()],
    });
    // Heavy Obsidian Cap resting artfully beside the hero bottle on NeroMainPlinth (top y = 0.24)
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "HeroObsidianCap".into(),
        asset: CinemaAssetSpec::PerfumeFlaconCap { scale: 0.92 },
        translation: [0.58, 0.24, 0.22], rotation_deg: [0.0, 28.0, 0.0], scale: [1.0; 3],
        material_id: m_obsidian, parent: None, tags: vec!["hero".into()],
    });
    // Brushed gold sculptural accent ring on Nero marble plinth (cleanly clear of Carrara riser!)
    exec(&mut engine, Command::CreatePrimitive {
        name: "GoldAccentRing".into(),
        primitive: PrimitiveSpec::Torus { major_radius: 0.16, minor_radius: 0.032, major_segments: 48, minor_segments: 24 },
        translation: [-0.74, 0.272, 0.34], rotation_deg: [0.0, 0.0, 0.0], scale: [1.0; 3],
        material_id: m_gold, parent: None, tags: vec!["prop".into()], metadata: serde_json::Value::Null,
    });

    // Secondary Rose Perfume Bottle softly out-of-focus in rear left for depth & bokeh!
    let bg_pos = [-0.95, 0.0, -0.78];
    let bg_rot = [0.0, 22.0, 0.0];
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "RearFlaconGlass".into(),
        asset: CinemaAssetSpec::PerfumeFlaconGlass { scale: 0.88 },
        translation: bg_pos, rotation_deg: bg_rot, scale: [1.0; 3],
        material_id: m_glass, parent: None, tags: vec!["prop".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "RearFlaconLiquid".into(),
        asset: CinemaAssetSpec::PerfumeFlaconLiquid { scale: 0.88 },
        translation: bg_pos, rotation_deg: bg_rot, scale: [1.0; 3],
        material_id: m_rose, parent: None, tags: vec!["prop".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "RearFlaconCollar".into(),
        asset: CinemaAssetSpec::PerfumeFlaconCollar { scale: 0.88 },
        translation: bg_pos, rotation_deg: bg_rot, scale: [1.0; 3],
        material_id: m_gold, parent: None, tags: vec!["prop".into()],
    });

    // Studio Environment + 4 Precision Physical Softbox Area Lights
    exec(&mut engine, Command::SetCinemaEnvironment {
        sky_model: Some(SkyModel::StudioSoftboxDome),
        sun_elevation_deg: None, sun_azimuth_deg: None, turbidity: None, ozone: None, hdri_path: None,
        fog_density: Some(0.0), fog_height_falloff: None, fog_anisotropy: None, fog_albedo: None,
        tone_mapper: Some(ToneMapper::AgxPunchy),
        exposure: Some(1.12), ambient_intensity: Some(0.16),
        bloom_intensity: Some(0.08), bloom_threshold: Some(1.35),
        vignette: Some(0.16), chromatic_aberration: Some(0.0005), film_grain: Some(0.008),
        bokeh_blades: Some(6), shutter_angle: Some(0.0),
    });
    engine.scene_mut().environment.sky_zenith = [0.14, 0.15, 0.18];
    engine.scene_mut().environment.sky_horizon = [0.05, 0.055, 0.065];
    engine.scene_mut().environment.ground_color = [0.02, 0.02, 0.025];

    exec(&mut engine, Command::CreateAreaLight {
        name: "KeySoftboxLeft".into(), is_disk: false,
        position: [-2.15, 1.85, 1.55], target: [-0.05, 0.72, 0.05],
        size: [1.25, 2.2], color: [1.0, 0.95, 0.88], intensity: 14.0,
        spread_deg: 115.0, visible_to_camera: false,
    });
    exec(&mut engine, Command::CreateAreaLight {
        name: "RimStripRight".into(), is_disk: false,
        position: [2.10, 1.50, -0.55], target: [0.0, 0.65, 0.05],
        size: [0.55, 2.5], color: [0.80, 0.89, 1.0], intensity: 22.0,
        spread_deg: 105.0, visible_to_camera: false,
    });
    exec(&mut engine, Command::CreateAreaLight {
        name: "AmberBackKicker".into(), is_disk: true,
        position: [-0.20, 0.78, -1.10], target: [-0.08, 0.68, 0.08],
        size: [0.68, 0.68], color: [1.0, 0.74, 0.36], intensity: 34.0,
        spread_deg: 85.0, visible_to_camera: false,
    });
    exec(&mut engine, Command::CreateAreaLight {
        name: "OverheadBeautyDish".into(), is_disk: true,
        position: [0.15, 3.05, 0.45], target: [0.0, 0.45, 0.05],
        size: [1.8, 1.8], color: [1.0, 0.97, 0.94], intensity: 6.5,
        spread_deg: 130.0, visible_to_camera: false,
    });

    // 70mm Commercial Telephoto Camera with clean headroom above gold spray nozzle!
    let cam_pos = [0.72, 1.18, 3.18];
    let cam_tgt = [0.02, 0.72, 0.04];
    let focus_dist = (Vec3::from_array(cam_pos) - Vec3::from_array(cam_tgt)).length();
    exec(&mut engine, Command::UpdateCamera {
        camera_id: None,
        position: Some(cam_pos),
        target: Some(cam_tgt),
        fov_y_deg: Some(31.0),
        near: None,
        far: None,
        shift_x: None,
        shift_y: None,
        set_active: true,
    });

    let samples = 96;
    let max_bounces = 7;
    let aperture = 0.026;
    export_for_blender(
        engine.scene(),
        out_dir,
        BlenderExportOpts {
            case_name: "case_a_perfume",
            aperture,
            focus_distance: focus_dist,
            samples,
            max_bounces,
            video_cameras: None,
        },
    )?;

    pt.reset_temporal_history();
    let t0 = Instant::now();
    let aovs = pt.render_offline_aovs(
        engine.scene(),
        &PathTraceConfig {
            width: 1280,
            height: 720,
            samples,
            max_bounces,
            denoise: true,
            aperture,
            focus_distance: focus_dist,
            ..Default::default()
        },
    )?;
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    save_aovs(out_dir, "case_a_perfume", &aovs)?;
    println!(
        "  [Bary Studio v2.0] Case A 1280x720 @ {} SPP ({} bounces): render_ms={:.1} ms, total={:.1} ms, tris={}, lum={:.3}, clip={:.2}%",
        samples, max_bounces, aovs.beauty.render_ms, wall_ms, aovs.beauty.triangles, aovs.mean_luminance, aovs.clipped_highlight_ratio * 100.0
    );

    Ok(json!({
        "width": 1280,
        "height": 720,
        "samples": samples,
        "max_bounces": max_bounces,
        "triangles": aovs.beauty.triangles,
        "lights": engine.scene().lights.len(),
        "render_ms": aovs.beauty.render_ms,
        "total_ms": wall_ms,
        "mean_luminance": aovs.mean_luminance,
        "clipped_highlight_ratio": aovs.clipped_highlight_ratio,
    }))
}

// ============================================================================
// CASE B: Sunlit Minimalist Architectural Gallery Interior
// Tests: Nishita Physical Golden-Hour Sky + Volumetric God Rays through Louvers +
//        Multi-Bounce Interior GI + Oak Plank Floor + Venetian Plaster +
//        Translucent Jade SSS Bowl + Terracotta SSS Vase + Pleated Linen Sheen
// ============================================================================
fn run_case_b_archviz_interior(
    pt: &mut GpuPathTracer,
    out_dir: &Path,
) -> anyhow::Result<serde_json::Value> {
    println!("\n=== CASE B: Sunlit Minimalist ArchViz Interior (1280x720 @ 96 SPP) ===");
    let mut engine = CommandEngine::new(Scene::new_empty("CaseB_ArchVizInterior"));

    let m_oak = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "NaturalOakFloor".into(), preset: Some("oak_wood".into()),
        base_color: None, metallic: None, roughness: Some(0.32),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.18), clearcoat_roughness: Some(0.24), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_plaster = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "VenetianPlaster".into(), preset: Some("plaster".into()),
        base_color: Some([0.87, 0.84, 0.79, 1.0]), metallic: None, roughness: Some(0.68),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_bronze = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "DarkBronzeMullion".into(), preset: Some("dark_bronze".into()),
        base_color: None, metallic: None, roughness: Some(0.28),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_trav = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "TravertineTable".into(), preset: Some("travertine".into()),
        base_color: None, metallic: None, roughness: Some(0.36),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.12), clearcoat_roughness: Some(0.22), subsurface: Some(0.12),
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_jade = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "TranslucentJadeSSS".into(), preset: Some("jade_sss".into()),
        base_color: Some([0.16, 0.44, 0.31, 1.0]), metallic: None, roughness: Some(0.12),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.55), clearcoat_roughness: Some(0.05), subsurface: Some(0.82),
        subsurface_color: Some([0.24, 0.78, 0.48]), subsurface_radius: Some([0.25, 0.95, 0.45]),
        anisotropy: None, sheen: None, sheen_tint: None, absorption_color: None,
        absorption_distance: None, dispersion: None, procedural_surface: None,
    }).material_id;

    let m_terra = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "TerracottaCeramic".into(), preset: Some("terracotta_sss".into()),
        base_color: Some([0.78, 0.40, 0.27, 1.0]), metallic: None, roughness: Some(0.40),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: Some(0.45),
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_linen = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "SheerLinenCurtain".into(), preset: Some("linen_fabric".into()),
        base_color: Some([0.90, 0.87, 0.82, 1.0]), metallic: None, roughness: Some(0.82),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: Some(0.35),
        subsurface_color: Some([1.0, 0.94, 0.84]), subsurface_radius: None, anisotropy: None,
        sheen: Some(0.65), sheen_tint: Some([1.0, 0.96, 0.90]), absorption_color: None,
        absorption_distance: None, dispersion: None, procedural_surface: None,
    }).material_id;

    let m_carrara = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "SculptCarraraMarble".into(), preset: Some("carrara_marble".into()),
        base_color: None, metallic: None, roughness: Some(0.14),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.40), clearcoat_roughness: Some(0.06), subsurface: Some(0.22),
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_gold = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "AccentBrass".into(), preset: Some("brushed_gold".into()),
        base_color: None, metallic: None, roughness: Some(0.22),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: Some(0.6),
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    // Room Shell: Oak Floor, Venetian Plaster Back Wall, Right Wall, Ceiling + Left 3-Bay Sunlit Window Wall!
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "OakPlankFloor".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [8.4, 0.16, 8.8], bevel: 0.01, segments: 2 },
        translation: [0.0, -0.08, 0.0], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_oak, parent: None, tags: vec!["architecture".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "GalleryCeiling".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [8.4, 0.20, 8.8], bevel: 0.01, segments: 2 },
        translation: [0.0, 3.90, 0.0], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_plaster, parent: None, tags: vec!["architecture".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "GalleryBackWall".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [8.4, 3.85, 0.24], bevel: 0.015, segments: 2 },
        translation: [0.0, 1.90, -3.90], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_plaster, parent: None, tags: vec!["architecture".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "GalleryRightWall".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [0.24, 3.85, 8.8], bevel: 0.015, segments: 2 },
        translation: [3.65, 1.90, 0.0], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_plaster, parent: None, tags: vec!["architecture".into()],
    });
    // Left Architectural Window Wall (rotated 90° so sunlight enters from -X through 3 tall bays!)
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "WindowWallLeft".into(),
        asset: CinemaAssetSpec::ArchWindowWall { width: 8.2, height: 3.8, thickness: 0.42 },
        translation: [-3.40, 0.0, 0.0], rotation_deg: [0.0, 90.0, 0.0], scale: [1.0; 3],
        material_id: m_plaster, parent: None, tags: vec!["architecture".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "WindowMullionsLeft".into(),
        asset: CinemaAssetSpec::ArchWindowMullions { width: 8.2, height: 3.8, thickness: 0.42 },
        translation: [-3.40, 0.0, 0.0], rotation_deg: [0.0, 90.0, 0.0], scale: [1.0; 3],
        material_id: m_bronze, parent: None, tags: vec!["architecture".into()],
    });
    // Fluted architectural accent panel on back wall catching grazing golden sunlight
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "BackWallFlutedPanel".into(),
        asset: CinemaAssetSpec::FlutedBackdrop { width: 2.8, height: 3.4, depth: 0.22, flutes: 20 },
        translation: [1.10, 0.0, -3.72], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_trav, parent: None, tags: vec!["architecture".into()],
    });
    // Pleated linen floor-to-ceiling curtain framing the far window corner
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "LinenCurtainLeft".into(),
        asset: CinemaAssetSpec::DrapedCurtain { width: 1.75, height: 3.65, folds: 9 },
        translation: [-2.95, 0.0, -2.85], rotation_deg: [0.0, 90.0, 0.0], scale: [1.0; 3],
        material_id: m_linen, parent: None, tags: vec!["fabric".into()],
    });

    // Sculptural Minimalist Travertine Coffee Table + Two Architectural Legs
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "TravertineTableTop".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [2.25, 0.14, 1.18], bevel: 0.022, segments: 4 },
        translation: [0.05, 0.46, -0.55], rotation_deg: [0.0, -6.0, 0.0], scale: [1.0; 3],
        material_id: m_trav, parent: None, tags: vec!["furniture".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "TableLegLeft".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [0.42, 0.39, 0.78], bevel: 0.02, segments: 3 },
        translation: [-0.62, 0.195, -0.48], rotation_deg: [0.0, -6.0, 0.0], scale: [1.0; 3],
        material_id: m_trav, parent: None, tags: vec!["furniture".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "TableLegRight".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [0.42, 0.39, 0.78], bevel: 0.02, segments: 3 },
        translation: [0.72, 0.195, -0.62], rotation_deg: [0.0, -6.0, 0.0], scale: [1.0; 3],
        material_id: m_trav, parent: None, tags: vec!["furniture".into()],
    });

    // Hero Still-Life on Travertine Table (top surface y = 0.53) catching direct golden sunbeams!
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "TerracottaTallVase".into(),
        asset: CinemaAssetSpec::SculptedVase { height: 0.68, radius: 0.19, segments: 56 },
        translation: [-0.46, 0.53, -0.62], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_terra, parent: None, tags: vec!["hero".into()],
    });
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "EmeraldJadeBowl".into(),
        asset: CinemaAssetSpec::JadeBowl { radius: 0.29, height: 0.145, segments: 56 },
        translation: [0.34, 0.53, -0.46], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_jade, parent: None, tags: vec!["hero".into()],
    });
    exec(&mut engine, Command::CreatePrimitive {
        name: "CarraraSculptOrb".into(),
        primitive: PrimitiveSpec::UvSphere { radius: 0.135, segments: 48, rings: 28 },
        translation: [-0.04, 0.665, -0.34], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_carrara, parent: None, tags: vec!["hero".into()], metadata: serde_json::Value::Null,
    });
    // Tall Gallery Pedestal + Sculpted Brass Sphere in background sunlight
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "GalleryRearPedestal".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [0.56, 1.15, 0.56], bevel: 0.02, segments: 3 },
        translation: [1.25, 0.575, -2.55], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_carrara, parent: None, tags: vec!["furniture".into()],
    });
    exec(&mut engine, Command::CreatePrimitive {
        name: "GalleryBrassSculpture".into(),
        primitive: PrimitiveSpec::Torus { major_radius: 0.20, minor_radius: 0.065, major_segments: 48, minor_segments: 24 },
        translation: [1.25, 1.40, -2.55], rotation_deg: [75.0, 25.0, 0.0], scale: [1.0; 3],
        material_id: m_gold, parent: None, tags: vec!["hero".into()], metadata: serde_json::Value::Null,
    });

    // Golden-Hour Nishita Physical Sky + Diagonal Sun Shafts through Left Windows + Volumetric God Rays!
    let sun_elev = 21.0f32;
    let sun_azim = 165.0f32; // Coming from -X / slight +Z through the left 3-bay window wall!
    let elev_r = sun_elev.to_radians();
    let azim_r = sun_azim.to_radians();
    let to_sun = Vec3::new(elev_r.cos() * azim_r.cos(), elev_r.sin(), elev_r.cos() * azim_r.sin()).normalize();

    exec(&mut engine, Command::SetCinemaEnvironment {
        sky_model: Some(SkyModel::NishitaPhysical),
        sun_elevation_deg: Some(sun_elev),
        sun_azimuth_deg: Some(sun_azim),
        turbidity: Some(3.1),
        ozone: Some(1.2),
        hdri_path: None,
        fog_density: Some(0.030),
        fog_height_falloff: Some(0.22),
        fog_anisotropy: Some(0.75),
        fog_albedo: Some([1.0, 0.92, 0.80]),
        tone_mapper: Some(ToneMapper::AgxPunchy),
        exposure: Some(1.15),
        ambient_intensity: Some(0.95),
        bloom_intensity: Some(0.09),
        bloom_threshold: Some(1.5),
        vignette: Some(0.12),
        chromatic_aberration: Some(0.0004),
        film_grain: Some(0.006),
        bokeh_blades: Some(6),
        shutter_angle: Some(0.0),
    });

    // Direct golden sunlight + soft cool sky window portal fill + warm gallery cove accent
    exec(&mut engine, Command::CreateLight {
        name: "GoldenHourSun".into(),
        kind: LightKind::Directional,
        position: (to_sun * 20.0).to_array(),
        direction: (-to_sun).to_array(),
        color: [1.0, 0.84, 0.62],
        intensity: 11.5,
        range: 100.0,
        cast_shadows: true,
    });
    exec(&mut engine, Command::CreateAreaLight {
        name: "WindowSkyPortal".into(), is_disk: false,
        position: [-3.05, 2.05, -0.35], target: [0.8, 1.15, -0.55],
        size: [5.4, 2.8], color: [0.76, 0.88, 1.0], intensity: 2.4,
        spread_deg: 165.0, visible_to_camera: false,
    });
    exec(&mut engine, Command::CreateAreaLight {
        name: "WarmCoveAccent".into(), is_disk: false,
        position: [1.10, 3.55, -3.35], target: [1.10, 1.2, -3.55],
        size: [2.6, 0.18], color: [1.0, 0.78, 0.52], intensity: 14.0,
        spread_deg: 120.0, visible_to_camera: false,
    });

    // Architectural Interior Camera framing windows on left, sunlit table hero in center, fluted gallery rear
    let cam_pos = [1.45, 1.42, 3.25];
    let cam_tgt = [-0.28, 0.92, -1.05];
    let focus_dist = (Vec3::from_array(cam_pos) - Vec3::from_array([0.05, 0.72, -0.55])).length();
    exec(&mut engine, Command::UpdateCamera {
        camera_id: None,
        position: Some(cam_pos),
        target: Some(cam_tgt),
        fov_y_deg: Some(40.0),
        near: None,
        far: None,
        shift_x: None,
        shift_y: None,
        set_active: true,
    });

    let samples = 96;
    let max_bounces = 6;
    let aperture = 0.016;
    export_for_blender(
        engine.scene(),
        out_dir,
        BlenderExportOpts {
            case_name: "case_b_archviz",
            aperture,
            focus_distance: focus_dist,
            samples,
            max_bounces,
            video_cameras: None,
        },
    )?;

    pt.reset_temporal_history();
    let t0 = Instant::now();
    let aovs = pt.render_offline_aovs(
        engine.scene(),
        &PathTraceConfig {
            width: 1280,
            height: 720,
            samples,
            max_bounces,
            denoise: true,
            aperture,
            focus_distance: focus_dist,
            sun_angular_deg: 0.75,
            ..Default::default()
        },
    )?;
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    save_aovs(out_dir, "case_b_archviz", &aovs)?;
    println!(
        "  [Bary Studio v2.0] Case B 1280x720 @ {} SPP ({} bounces): render_ms={:.1} ms, total={:.1} ms, tris={}, lum={:.3}, clip={:.2}%",
        samples, max_bounces, aovs.beauty.render_ms, wall_ms, aovs.beauty.triangles, aovs.mean_luminance, aovs.clipped_highlight_ratio * 100.0
    );

    Ok(json!({
        "width": 1280,
        "height": 720,
        "samples": samples,
        "max_bounces": max_bounces,
        "triangles": aovs.beauty.triangles,
        "lights": engine.scene().lights.len(),
        "render_ms": aovs.beauty.render_ms,
        "total_ms": wall_ms,
        "mean_luminance": aovs.mean_luminance,
        "clipped_highlight_ratio": aovs.clipped_highlight_ratio,
    }))
}

// ============================================================================
// CASE C: Rainy Cyberpunk 32-Neon-Area-Light Alley (Hero Still + 60-Frame 30fps Video!)
// Tests: 32 Physical Colored RectArea Lights (M=16 RIS Killer Stress Test!) +
//        Wet Asphalt Rain Puddles Mirror Reflections + Volumetric Neon Mist +
//        HDR Physical Bloom + TLAS Zero-Rebuild + SVGF Temporal Reuse + 180° Motion Blur!
// ============================================================================
fn run_case_c_cyberpunk_alley(
    pt: &mut GpuPathTracer,
    out_dir: &Path,
    render_video: bool,
) -> anyhow::Result<serde_json::Value> {
    println!("\n=== CASE C: Rainy Cyberpunk 32-Neon-Light Alley (Hero + 60f 30fps Video) ===");
    let mut engine = CommandEngine::new(Scene::new_empty("CaseC_CyberpunkAlley"));

    let m_asphalt = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "WetRainAsphalt".into(), preset: Some("wet_asphalt".into()),
        base_color: Some([0.08, 0.085, 0.095, 1.0]), metallic: None, roughness: Some(0.46),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.65), clearcoat_roughness: Some(0.02), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None,
        procedural_surface: Some(ProceduralSurface::WetAsphalt {
            puddle_threshold: 0.44,
            puddle_roughness: 0.012,
            grain_scale: 16.0,
            bump_strength: 0.24,
        }),
    }).material_id;

    let m_concrete = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "WetConcreteFacade".into(), preset: Some("wet_concrete".into()),
        base_color: Some([0.16, 0.17, 0.20, 1.0]), metallic: None, roughness: Some(0.42),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.25), clearcoat_roughness: Some(0.14), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_metal = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "BrushedTitanium".into(), preset: Some("brushed_titanium".into()),
        base_color: Some([0.48, 0.52, 0.58, 1.0]), metallic: Some(1.0), roughness: Some(0.16),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.4), clearcoat_roughness: Some(0.04), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: Some(0.65),
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_obsidian = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "CyberCarLacquer".into(), preset: Some("obsidian".into()),
        base_color: Some([0.04, 0.045, 0.06, 1.0]), metallic: Some(0.15), roughness: Some(0.07),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: Some(0.95), clearcoat_roughness: Some(0.02), subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: None,
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    let m_gold = exec(&mut engine, Command::CreateCinemaMaterial {
        name: "WarmCopperPipe".into(), preset: Some("brushed_gold".into()),
        base_color: Some([0.85, 0.56, 0.34, 1.0]), metallic: Some(1.0), roughness: Some(0.22),
        emissive: None, emissive_strength: None, ior: None, transmission: None,
        clearcoat: None, clearcoat_roughness: None, subsurface: None,
        subsurface_color: None, subsurface_radius: None, anisotropy: Some(0.5),
        sheen: None, sheen_tint: None, absorption_color: None, absorption_distance: None,
        dispersion: None, procedural_surface: None,
    }).material_id;

    // Rain-drenched wet asphalt canyon road + beveled concrete sidewalks
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "WetAsphaltRoad".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [12.0, 0.14, 34.0], bevel: 0.01, segments: 2 },
        translation: [0.0, -0.07, -8.0], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_asphalt, parent: None, tags: vec!["street".into()],
    });
    for (name, sx) in [("SidewalkLeft", -4.15f32), ("SidewalkRight", 4.15f32)] {
        exec(&mut engine, Command::CreateCinemaAsset {
            name: name.into(),
            asset: CinemaAssetSpec::BeveledBox { size: [2.2, 0.18, 34.0], bevel: 0.025, segments: 3 },
            translation: [sx, 0.09, -8.0], rotation_deg: [0.0; 3], scale: [1.0; 3],
            material_id: m_concrete, parent: None, tags: vec!["street".into()],
        });
    }

    // 8 Multi-Story Layered Cyberpunk Building Facades lining the canyon (-X and +X)
    for idx in 0..4u32 {
        let z = 2.0 - (idx as f32) * 5.2;
        exec(&mut engine, Command::CreateCinemaAsset {
            name: format!("FacadeLeft_{idx}"),
            asset: CinemaAssetSpec::CyberFacade { width: 4.9, height: 10.0 + (idx % 2) as f32 * 2.5, depth: 2.6, variant: idx },
            translation: [-5.4, 0.0, z], rotation_deg: [0.0, 90.0, 0.0], scale: [1.0; 3],
            material_id: m_concrete, parent: None, tags: vec!["building".into()],
        });
        exec(&mut engine, Command::CreateCinemaAsset {
            name: format!("FacadeRight_{idx}"),
            asset: CinemaAssetSpec::CyberFacade { width: 4.9, height: 11.0 - (idx % 2) as f32 * 1.8, depth: 2.6, variant: idx + 3 },
            translation: [5.4, 0.0, z], rotation_deg: [0.0, -90.0, 0.0], scale: [1.0; 3],
            material_id: m_concrete, parent: None, tags: vec!["building".into()],
        });
    }
    // Distant mega-tower closing the alley vanishing point
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "DistantMegaTower".into(),
        asset: CinemaAssetSpec::CyberFacade { width: 8.8, height: 18.0, depth: 3.0, variant: 7 },
        translation: [0.0, 0.0, -21.5], rotation_deg: [0.0; 3], scale: [1.0; 3],
        material_id: m_concrete, parent: None, tags: vec!["building".into()],
    });

    // Sleek Glossy Cyber-Monolith & Sculpted Metallic Speeder Orb catching 32 neon reflections!
    exec(&mut engine, Command::CreateCinemaAsset {
        name: "HeroCyberMonolith".into(),
        asset: CinemaAssetSpec::BeveledBox { size: [1.55, 0.82, 3.1], bevel: 0.16, segments: 6 },
        translation: [0.15, 0.56, -5.8], rotation_deg: [0.0, -10.0, 0.0], scale: [1.0; 3],
        material_id: m_obsidian, parent: None, tags: vec!["hero".into()],
    });
    exec(&mut engine, Command::CreatePrimitive {
        name: "HeroTitaniumDome".into(),
        primitive: PrimitiveSpec::UvSphere { radius: 0.58, segments: 48, rings: 28 },
        translation: [0.15, 1.05, -5.65], rotation_deg: [0.0; 3], scale: [1.05, 0.62, 1.55],
        material_id: m_metal, parent: None, tags: vec!["hero".into()], metadata: serde_json::Value::Null,
    });
    // Street bollards & rain-slick metallic sculptures along curbs
    for (i, z) in [1.5f32, -2.5, -6.5, -10.5].iter().enumerate() {
        for (side, sx) in [("L", -3.22f32), ("R", 3.22f32)] {
            exec(&mut engine, Command::CreatePrimitive {
                name: format!("Bollard_{side}_{i}"),
                primitive: PrimitiveSpec::Cylinder { radius: 0.075, height: 0.82, segments: 18 },
                translation: [sx, 0.58, *z], rotation_deg: [0.0; 3], scale: [1.0; 3],
                material_id: if i % 2 == 0 { m_metal } else { m_gold },
                parent: None, tags: vec!["prop".into()], metadata: serde_json::Value::Null,
            });
        }
    }

    // 32 PHYSICAL COLORED NEON RECT-AREA LIGHTS (Vertical Signboards, Shop Windows, Overhead Strips!)
    let palette: [[f32; 3]; 6] = [
        [0.06, 0.92, 1.00], // Electric Cyan
        [1.00, 0.10, 0.52], // Hot Tokyo Magenta
        [1.00, 0.56, 0.10], // Warm Street Amber
        [0.12, 1.00, 0.62], // Neon Jade
        [0.42, 0.22, 1.00], // Deep Electric Violet
        [1.00, 0.24, 0.18], // Crimson Ramen Glow
    ];
    let mut light_idx = 0usize;
    // 1) 16 Vertical Blade Neon Signs projecting into the alley (8 left, 8 right)
    for i in 0..8usize {
        let z = 2.8 - (i as f32) * 2.45;
        let y_l = 3.2 + ((i * 7) % 3) as f32 * 1.15;
        let y_r = 2.9 + ((i * 5 + 1) % 3) as f32 * 1.25;
        let col_l = palette[i % palette.len()];
        let col_r = palette[(i + 3) % palette.len()];

        // Left vertical blade facing toward camera/alley center
        exec(&mut engine, Command::CreateAreaLight {
            name: format!("NeonBladeL_{i}"), is_disk: false,
            position: [-3.35, y_l, z], target: [-0.8, y_l - 0.3, z + 1.8],
            size: [0.48, 1.85], color: col_l, intensity: 16.0,
            spread_deg: 155.0, visible_to_camera: true,
        });
        light_idx += 1;

        // Right vertical blade facing toward camera/alley center
        exec(&mut engine, Command::CreateAreaLight {
            name: format!("NeonBladeR_{i}"), is_disk: false,
            position: [3.35, y_r, z - 0.6], target: [0.8, y_r - 0.3, z + 1.2],
            size: [0.48, 1.95], color: col_r, intensity: 16.0,
            spread_deg: 155.0, visible_to_camera: true,
        });
        light_idx += 1;
    }
    // 2) 10 Ground-Floor Glowing Shopfront Lightboxes cleanly flush outside facade pilasters!
    for i in 0..5usize {
        let z = 1.6 - (i as f32) * 3.8;
        exec(&mut engine, Command::CreateAreaLight {
            name: format!("ShopWindowL_{i}"), is_disk: false,
            position: [-3.78, 1.35, z], target: [0.0, 0.8, z],
            size: [1.9, 1.1], color: palette[(i + 2) % palette.len()], intensity: 10.5,
            spread_deg: 150.0, visible_to_camera: true,
        });
        exec(&mut engine, Command::CreateAreaLight {
            name: format!("ShopWindowR_{i}"), is_disk: false,
            position: [3.78, 1.35, z - 1.2], target: [0.0, 0.8, z - 1.2],
            size: [1.9, 1.1], color: palette[(i + 5) % palette.len()], intensity: 10.5,
            spread_deg: 150.0, visible_to_camera: true,
        });
        light_idx += 2;
    }
    // 3) 4 Overhead Cyber Streetlight Bars + 2 Giant Distant Vanishing-Point Billboards (= 32 total lights!)
    for i in 0..4usize {
        let z = 0.5 - (i as f32) * 4.8;
        exec(&mut engine, Command::CreateAreaLight {
            name: format!("OverheadBar_{i}"), is_disk: false,
            position: [0.0, 6.2, z], target: [0.0, 0.0, z],
            size: [2.6, 0.24], color: if i % 2 == 0 { [0.55, 0.92, 1.0] } else { [1.0, 0.68, 0.38] },
            intensity: 13.0, spread_deg: 135.0, visible_to_camera: true,
        });
        light_idx += 1;
    }
    exec(&mut engine, Command::CreateAreaLight {
        name: "TowerBillboardMain".into(), is_disk: false,
        position: [0.0, 4.4, -19.2], target: [0.0, 3.0, 0.0],
        size: [4.6, 2.2], color: [1.0, 0.14, 0.52], intensity: 19.0,
        spread_deg: 165.0, visible_to_camera: true,
    });
    exec(&mut engine, Command::CreateAreaLight {
        name: "TowerBillboardUpper".into(), is_disk: false,
        position: [0.0, 8.1, -19.2], target: [0.0, 4.0, 0.0],
        size: [5.4, 1.4], color: [0.08, 0.90, 1.0], intensity: 18.0,
        spread_deg: 165.0, visible_to_camera: true,
    });
    light_idx += 2;
    assert_eq!(light_idx, 32);

    // Night City Environment + Rain Volumetric Mist + Cinema Bloom + 180° Shutter Motion Blur!
    exec(&mut engine, Command::SetCinemaEnvironment {
        sky_model: Some(SkyModel::NightCityGlow),
        sun_elevation_deg: None, sun_azimuth_deg: None, turbidity: None, ozone: None, hdri_path: None,
        fog_density: Some(0.022),
        fog_height_falloff: Some(0.16),
        fog_anisotropy: Some(0.64),
        fog_albedo: Some([0.75, 0.85, 1.0]),
        tone_mapper: Some(ToneMapper::AgxPunchy),
        exposure: Some(1.05),
        ambient_intensity: Some(0.18),
        bloom_intensity: Some(0.15),
        bloom_threshold: Some(1.15),
        vignette: Some(0.18),
        chromatic_aberration: Some(0.0009),
        film_grain: Some(0.010),
        bokeh_blades: Some(6),
        shutter_angle: Some(0.0), // 0 for static hero still, enabled during 60f dolly shot!
    });
    engine.scene_mut().environment.sky_zenith = [0.015, 0.025, 0.055];
    engine.scene_mut().environment.sky_horizon = [0.06, 0.09, 0.16];
    engine.scene_mut().environment.ground_color = [0.01, 0.015, 0.025];

    // Low dramatic anamorphic-feel street tracking camera
    let hero_cam_pos = [-0.55, 1.28, 3.65];
    let hero_cam_tgt = [0.08, 1.35, -7.5];
    let focus_dist = (Vec3::from_array(hero_cam_pos) - Vec3::from_array([0.15, 0.9, -5.8])).length();
    exec(&mut engine, Command::UpdateCamera {
        camera_id: None,
        position: Some(hero_cam_pos),
        target: Some(hero_cam_tgt),
        fov_y_deg: Some(42.0),
        near: None,
        far: None,
        shift_x: None,
        shift_y: None,
        set_active: true,
    });

    // Build 60-frame cinematic camera dolly path for both Bary Studio and Blender Cycles video comparison
    let video_frames = 60u32;
    let mut video_cams = Vec::with_capacity(video_frames as usize);
    for f in 0..video_frames {
        let u = f as f32 / (video_frames - 1) as f32;
        // Smooth S-curve forward dolly + gentle low cinematic sweep past rain puddles & neon monolith
        let ease = u * u * (3.0 - 2.0 * u);
        let pos = [
            -0.78 + 1.35 * ease,
            1.18 + 0.24 * (ease * std::f32::consts::PI).sin(),
            4.85 - 5.20 * ease,
        ];
        let tgt = [
            0.12 - 0.18 * ease,
            1.28 + 0.35 * ease,
            -6.5 - 4.5 * ease,
        ];
        video_cams.push(json!({ "frame": f, "position": pos, "target": tgt, "fov_y_deg": 42.0 }));
    }

    let hero_samples = 64;
    let max_bounces = 5;
    let aperture = 0.018;
    export_for_blender(
        engine.scene(),
        out_dir,
        BlenderExportOpts {
            case_name: "case_c_cyberpunk",
            aperture,
            focus_distance: focus_dist,
            samples: hero_samples,
            max_bounces,
            video_cameras: Some(video_cams.clone()),
        },
    )?;

    // 1. Render Hero Still (1280x720 @ 64 SPP + Full AOVs)
    pt.reset_temporal_history();
    let t0 = Instant::now();
    let aovs = pt.render_offline_aovs(
        engine.scene(),
        &PathTraceConfig {
            width: 1280,
            height: 720,
            samples: hero_samples,
            max_bounces,
            denoise: true,
            aperture,
            focus_distance: focus_dist,
            ..Default::default()
        },
    )?;
    let hero_wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    save_aovs(out_dir, "case_c_cyberpunk", &aovs)?;
    println!(
        "  [Bary Studio v2.0] Case C Hero Still 1280x720 @ {} SPP (32 lights!): render_ms={:.1} ms, total={:.1} ms, tris={}, lum={:.3}",
        hero_samples, aovs.beauty.render_ms, hero_wall_ms, aovs.beauty.triangles, aovs.mean_luminance
    );

    // 2. Render 60-Frame 30fps Cinematic Video Sequence (TLAS + M=16 RIS + SVGF Temporal + 180° Motion Blur!)
    let mut video_json = serde_json::Value::Null;
    if render_video {
        let vid_dir = out_dir.join("case_c_bary_studio_frames");
        std::fs::create_dir_all(&vid_dir)?;
        engine.scene_mut().environment.shutter_angle = 0.35;
        pt.reset_temporal_history();

        let vid_spp = 24u32;
        let vt0 = Instant::now();
        let mut sum_render_ms = 0.0;
        for (f, vc) in video_cams.iter().enumerate() {
            let p = vc["position"].as_array().unwrap();
            let t = vc["target"].as_array().unwrap();
            let mut cam = engine.scene().active_camera().clone();
            cam.position = Vec3::new(p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32, p[2].as_f64().unwrap() as f32);
            cam.target = Vec3::new(t[0].as_f64().unwrap() as f32, t[1].as_f64().unwrap() as f32, t[2].as_f64().unwrap() as f32);
            let f_dist = (cam.position - Vec3::new(0.15, 0.9, -5.8)).length().max(1.0);

            let frame = pt.render_offline(
                engine.scene(),
                &PathTraceConfig {
                    width: 1280,
                    height: 720,
                    samples: vid_spp,
                    max_bounces: 5,
                    denoise: true,
                    aperture: 0.015,
                    focus_distance: f_dist,
                    camera_override: Some(cam),
                    temporal_reuse: true,
                    frame_index: f as u32,
                    ..Default::default()
                },
            )?;
            sum_render_ms += frame.render_ms;
            frame
                .save_png(vid_dir.join(format!("frame_{f:04}.png")))
                .map_err(|e| anyhow::anyhow!(e))?;
        }
        let vid_wall_s = vt0.elapsed().as_secs_f64();
        let avg_ms = sum_render_ms / video_frames as f64;
        println!(
            "  [Bary Studio v2.0] Case C 60f Video 1280x720 @ {} SPP + SVGF Temporal: {:.2}s total ({:.1} ms/frame!)",
            vid_spp, vid_wall_s, avg_ms
        );
        video_json = json!({
            "frames": video_frames,
            "samples_per_frame": vid_spp,
            "temporal_svgf": true,
            "total_wall_seconds": vid_wall_s,
            "avg_render_ms_per_frame": avg_ms,
        });
    }

    Ok(json!({
        "width": 1280,
        "height": 720,
        "samples": hero_samples,
        "max_bounces": max_bounces,
        "triangles": aovs.beauty.triangles,
        "lights": engine.scene().lights.len(),
        "render_ms": aovs.beauty.render_ms,
        "total_ms": hero_wall_ms,
        "mean_luminance": aovs.mean_luminance,
        "clipped_highlight_ratio": aovs.clipped_highlight_ratio,
        "video": video_json,
    }))
}

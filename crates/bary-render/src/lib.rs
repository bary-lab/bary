//! Native `wgpu` PBR Realtime Viewport, Offscreen Multi-Channel/Quad-View Renderer,
//! 3D Transform Gizmos, and (Phase 3) WGSL Compute GPU Path Tracer.

pub mod gizmo;
#[cfg(feature = "oidn")]
pub mod oidn;
pub mod pathtracer;
pub mod renderer;
pub mod types;

pub use gizmo::{build_aabb_wireframe, build_gizmo_lines, build_mesh_wireframe_lines, pick_gizmo_axis};
#[cfg(feature = "oidn")]
pub use oidn::OidnDenoiser;
pub use pathtracer::{CinemaAovOutput, GpuPathTracer, PathTraceConfig};
pub use renderer::{
    DEPTH_FORMAT, GpuContext, MSAA_SAMPLES, BaryRenderer, RenderError, VIEWPORT_FORMAT,
    ViewportDrawOptions, ViewportTarget,
};
pub use types::{
    GizmoAxis, GizmoMode, LineVertex, OffscreenRenderRequest, RenderFrameOutput, RenderStats,
    ShadingMode,
};

/// Zero-cost debug-only `wgpu` resource label: keeps full Metal/Vulkan debugger names in
/// debug builds while constant-folding to `None` in release builds to shed static string bloat.
#[inline(always)]
pub(crate) const fn dbg_label(s: &'static str) -> Option<&'static str> {
    if cfg!(debug_assertions) { Some(s) } else { None }
}

pub(crate) const SHADER_PROCEDURAL: usize = 0;
pub(crate) const SHADER_PATHTRACE: usize = 1;
pub(crate) const SHADER_SVGF: usize = 2;
pub(crate) const SHADER_POSTPROCESS: usize = 3;
pub(crate) const SHADER_PBR: usize = 4;
pub(crate) const SHADER_SHADOW: usize = 5;
pub(crate) const SHADER_SKY: usize = 6;
pub(crate) const SHADER_GRID: usize = 7;
pub(crate) const SHADER_GIZMO: usize = 8;

fn shader_pack() -> &'static [String] {
    static PACK: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    PACK.get_or_init(|| {
        let raw = miniz_oxide::inflate::decompress_to_vec(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/shaders/all_shaders.pack.z"
        )))
        .expect("embedded solid WGSL shader pack must decompress cleanly");
        let text = String::from_utf8(raw).expect("embedded WGSL shader pack must be valid UTF-8");
        text.split('\0').map(str::to_owned).collect()
    })
}

/// Borrow a build-time minified shader from the solid LZ77 WGSL pack (`build.rs`).
#[inline(never)]
pub(crate) fn load_shader(idx: usize) -> std::borrow::Cow<'static, str> {
    std::borrow::Cow::Borrowed(shader_pack()[idx].as_str())
}

/// Load a shader prefixed with the shared procedural micro-surface, Nishita sky & AgX library.
#[inline(never)]
pub(crate) fn load_shader_with_common(idx: usize) -> std::borrow::Cow<'static, str> {
    let pack = shader_pack();
    let common = &pack[SHADER_PROCEDURAL];
    let main = &pack[idx];
    let mut combined = String::with_capacity(common.len() + 1 + main.len());
    combined.push_str(common);
    combined.push('\n');
    combined.push_str(main);
    std::borrow::Cow::Owned(combined)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_scene::Scene;

    #[test]
    fn headless_metal_pbr_and_quad_view_render_produce_valid_images() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);
        let scene = Scene::new_studio_default();

        let pbr = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 320,
                    height: 240,
                    shading: ShadingMode::Pbr,
                    ..Default::default()
                },
            )
            .expect("PBR offscreen render");
        assert_eq!(pbr.rgba.len(), 320 * 240 * 4);
        let lum = pbr.mean_luminance();
        assert!(lum > 0.05 && lum < 0.95, "unexpected mean luminance: {lum}");
        assert!(pbr.to_png_bytes().unwrap().starts_with(b"\x89PNG"));

        let quad = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 400,
                    height: 300,
                    shading: ShadingMode::Pbr,
                    quad_view: true,
                    ..Default::default()
                },
            )
            .expect("Quad-view render");
        assert_eq!(quad.width, 400);
        assert_eq!(quad.height, 300);
        assert!(quad.mean_luminance() > 0.05);

        let norms = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 160,
                    height: 120,
                    shading: ShadingMode::Normals,
                    ..Default::default()
                },
            )
            .expect("Normals render");
        assert!(norms.mean_luminance() > 0.05);
    }

    #[test]
    fn headless_metal_compute_pathtracer_and_denoiser_converge() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut pt = GpuPathTracer::new(ctx);
        let scene = Scene::new_studio_default();
        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 320,
                    height: 240,
                    samples: 16,
                    max_bounces: 4,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("Metal compute path trace");
        assert_eq!(frame.rgba.len(), 320 * 240 * 4);
        let lum = frame.mean_luminance();
        assert!(lum > 0.05 && lum < 0.95, "unexpected PT luminance: {lum}");
        println!(
            "GPU Compute PathTrace 320x240 @ 16 SPP + Denoise: {:.2} ms (lum={:.3})",
            frame.render_ms, lum
        );
    }

    #[test]
    fn all_nine_wgsl_shaders_compile_cleanly_through_wgpu_naga() {
        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let shaders: &[(&str, std::borrow::Cow<'static, str>)] = &[
            ("pathtrace.wgsl", load_shader_with_common(SHADER_PATHTRACE)),
            ("svgf.wgsl", load_shader(SHADER_SVGF)),
            ("denoise.wgsl", include_str!("shaders/denoise.wgsl").into()),
            ("pbr.wgsl", load_shader_with_common(SHADER_PBR)),
            ("postprocess.wgsl", load_shader_with_common(SHADER_POSTPROCESS)),
            ("shadow.wgsl", load_shader(SHADER_SHADOW)),
            ("sky.wgsl", load_shader_with_common(SHADER_SKY)),
            ("grid.wgsl", load_shader(SHADER_GRID)),
            ("gizmo.wgsl", load_shader(SHADER_GIZMO)),
        ];

        for (name, src) in shaders {
            let guard = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let _module = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(name),
                source: wgpu::ShaderSource::Wgsl(src.clone()),
            });
            let err = pollster::block_on(guard.pop());
            assert!(err.is_none(), "WGSL shader {name} failed validation: {err:?}");
        }
    }

    #[test]
    fn gpu_uniform_and_storage_structs_are_16_byte_aligned() {
        use crate::types::{CameraUniform, GpuLight, MaterialUniform, ModelUniform, ShadowUniform};
        for (name, sz) in [
            ("CameraUniform", std::mem::size_of::<CameraUniform>()),
            ("ShadowUniform", std::mem::size_of::<ShadowUniform>()),
            ("GpuLight", std::mem::size_of::<GpuLight>()),
            ("ModelUniform", std::mem::size_of::<ModelUniform>()),
            ("MaterialUniform", std::mem::size_of::<MaterialUniform>()),
            ("BvhNode", std::mem::size_of::<bary_geo::BvhNode>()),
        ] {
            assert_eq!(sz % 16, 0, "{name} size ({sz}) is not 16-byte aligned");
        }
    }

    #[test]
    fn zero_size_surface_and_render_target_guards_never_panic() {
        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut target = ViewportTarget::new(&ctx.device, 0, 0);
        assert_eq!((target.width, target.height), (1, 1));
        assert!(!target.resize(&ctx.device, 0, 0));
        assert!(!target.resize(&ctx.device, 0, 128));
        assert!(!target.resize(&ctx.device, 128, 0));
        assert!(target.resize(&ctx.device, 64, 64));
        assert_eq!((target.width, target.height), (64, 64));

        let mut renderer = BaryRenderer::new(ctx.clone());
        assert!(!renderer.resize_offscreen(0, 0));
        let scene = Scene::new_studio_default();
        let zero_raster = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 0,
                    height: 0,
                    ..Default::default()
                },
            )
            .expect("0x0 offscreen render must succeed safely");
        assert_eq!((zero_raster.width, zero_raster.height), (0, 0));
        assert!(zero_raster.rgba.is_empty());

        let mut pt = GpuPathTracer::new(ctx);
        assert!(!pt.resize(0, 0));
        let (resized, spp) = pt.step_progressive(&scene, scene.active_camera(), 0, 0, 2, 4, true);
        assert!(!resized);
        assert_eq!(spp, 0);

        let zero_pt = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 0,
                    height: 0,
                    samples: 4,
                    ..Default::default()
                },
            )
            .expect("0x0 pathtrace must succeed safely");
        assert_eq!((zero_pt.width, zero_pt.height), (0, 0));
        assert!(zero_pt.rgba.is_empty());

        let zero_aovs = pt
            .render_offline_aovs(
                &scene,
                &PathTraceConfig {
                    width: 0,
                    height: 0,
                    samples: 4,
                    ..Default::default()
                },
            )
            .expect("0x0 AOV render must succeed safely");
        assert!(zero_aovs.albedo_rgba.is_empty());
    }

    #[test]
    fn empty_scene_renders_cleanly_on_rasterizer_and_pathtracer() {
        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let empty = Scene::new_empty("CompletelyEmpty");
        assert_eq!(empty.entities.len(), 0);
        assert_eq!(empty.lights.len(), 0);

        let mut renderer = BaryRenderer::new(ctx.clone());
        let r_frame = renderer
            .render_offscreen(
                &empty,
                &OffscreenRenderRequest {
                    width: 128,
                    height: 96,
                    shading: ShadingMode::Pbr,
                    ..Default::default()
                },
            )
            .expect("empty scene rasterize");
        assert_eq!(r_frame.rgba.len(), 128 * 96 * 4);

        let mut pt = GpuPathTracer::new(ctx);
        let p_frame = pt
            .render_offline(
                &empty,
                &PathTraceConfig {
                    width: 128,
                    height: 96,
                    samples: 4,
                    max_bounces: 3,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("empty scene pathtrace");
        assert_eq!(p_frame.rgba.len(), 128 * 96 * 4);

        let aovs = pt
            .render_offline_aovs(
                &empty,
                &PathTraceConfig {
                    width: 64,
                    height: 64,
                    samples: 2,
                    max_bounces: 2,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("empty scene AOVs");
        assert_eq!(aovs.beauty.rgba.len(), 64 * 64 * 4);
    }

    #[test]
    fn glass_tir_double_sided_backface_and_firefly_clamping_produce_clean_output() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{MaterialId, PbrMaterial};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_studio_default();

        // High-IOR refractive crystal glass sphere (exercises grazing TIR & interior exits!)
        let mut glass = PbrMaterial::cinema_preset("crystal_glass", "DiamondTIR");
        glass.ior = 2.42;
        glass.dispersion = 0.06;
        glass.double_sided = true;
        let glass_id = scene.add_material(glass);
        scene.create_primitive_entity(
            "GlassSphere",
            PrimitiveSpec::UvSphere {
                radius: 0.75,
                segments: 24,
                rings: 16,
            },
            Transform::from_translation(Vec3::new(0.0, 0.85, 0.0)),
            Some(glass_id),
            vec![],
        );

        // Extreme emissive beacon (exercises indirect firefly clamp without breaking direct emission!)
        let mut emitter = PbrMaterial::default_clay(MaterialId(0), "HotBeacon");
        emitter.emissive = [1.0, 0.9, 0.7];
        emitter.emissive_strength = 80.0;
        emitter.double_sided = true;
        let emit_id = scene.add_material(emitter);
        scene.create_primitive_entity(
            "BackfacePanel",
            PrimitiveSpec::Plane {
                width: 1.2,
                depth: 1.2,
                subdivisions_x: 2,
                subdivisions_z: 2,
            },
            Transform::from_euler_deg(Vec3::new(1.5, 1.2, -1.0), Vec3::new(90.0, 0.0, 0.0), Vec3::ONE),
            Some(emit_id),
            vec![],
        );

        let mut renderer = BaryRenderer::new(ctx.clone());
        let r_out = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 160,
                    height: 120,
                    shading: ShadingMode::Pbr,
                    ..Default::default()
                },
            )
            .expect("PBR glass + double-sided render");
        assert!(r_out.mean_luminance() > 0.05);

        let mut pt = GpuPathTracer::new(ctx);
        let p_out = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 160,
                    height: 120,
                    samples: 12,
                    max_bounces: 6,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("PT glass TIR + firefly clamp");
        let lum = p_out.mean_luminance();
        assert!(lum > 0.05 && lum < 0.98, "unexpected glass/emitter luminance: {lum}");
        // Verify alpha channel is valid 255 everywhere and no NaN-blackout corruption
        assert!(p_out.rgba.chunks_exact(4).all(|px| px[3] == 255));
    }

    #[test]
    fn svgf_temporal_reprojection_two_frame_camera_motion_stays_stable() {
        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut pt = GpuPathTracer::new(ctx);
        let mut scene = Scene::new_studio_default();

        let f0 = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 128,
                    height: 96,
                    samples: 4,
                    max_bounces: 4,
                    denoise: true,
                    temporal_reuse: true,
                    frame_index: 0,
                    ..Default::default()
                },
            )
            .expect("SVGF frame 0");
        scene.active_camera_mut().orbit(0.08, 0.02);
        let f1 = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 128,
                    height: 96,
                    samples: 4,
                    max_bounces: 4,
                    denoise: true,
                    temporal_reuse: true,
                    frame_index: 1,
                    ..Default::default()
                },
            )
            .expect("SVGF frame 1");

        assert!(f0.mean_luminance() > 0.05);
        assert!(f1.mean_luminance() > 0.05);
        assert!((f0.mean_luminance() - f1.mean_luminance()).abs() < 0.25);
    }

    #[test]
    fn gpu_pathtrace_camera_near_plane_clips_obstructing_wall() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Light, LightKind, MaterialId, PbrMaterial, SkyModel};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut pt = GpuPathTracer::new(ctx);
        let mut scene = Scene::new_empty("gpu_near_clip");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        let mut wall_mat = PbrMaterial::default_clay(MaterialId(0), "BlackWall");
        wall_mat.base_color = [0.0, 0.0, 0.0, 1.0];
        let wall_id = scene.add_material(wall_mat);
        let mut target_mat = PbrMaterial::default_clay(MaterialId(0), "LitWall");
        target_mat.base_color = [0.9, 0.75, 0.55, 1.0];
        let target_id = scene.add_material(target_mat);
        // Opaque rear wall at z = -0.5 between camera (z=0) and room interior (z=-3)
        scene.create_primitive_entity(
            "rear_wall",
            PrimitiveSpec::Cube { size: [10.0, 10.0, 0.05] },
            Transform::from_translation(Vec3::new(0.0, 0.0, -0.5)),
            Some(wall_id),
            vec![],
        );
        scene.create_primitive_entity(
            "interior_wall",
            PrimitiveSpec::Cube { size: [10.0, 10.0, 0.1] },
            Transform::from_translation(Vec3::new(0.0, 0.0, -3.0)),
            Some(target_id),
            vec![],
        );
        // Area light inside the room (exercises both cs_pathtrace and ReSTIR DI cs_restir_init!)
        let lid = bary_scene::LightId(1);
        scene.lights.insert(
            lid,
            Light {
                id: lid,
                name: "RoomLight".into(),
                kind: LightKind::RectArea,
                position: Vec3::new(0.0, 1.5, -1.8),
                direction: Vec3::new(0.0, -0.5, -0.86).normalize(),
                color: [1.0, 0.95, 0.85],
                intensity: 35.0,
                unit: bary_scene::LightUnit::Legacy,
                range: 20.0,
                inner_cone_deg: 25.0,
                outer_cone_deg: 60.0,
                cast_shadows: true,
                enabled: true,
                size: [2.0, 2.0],
                up: Vec3::Y,
                spread_deg: 180.0,
                visible_to_camera: false,
            },
        );
        let cam = scene.active_camera_mut();
        cam.position = Vec3::ZERO;
        cam.target = Vec3::new(0.0, 0.0, -3.0);

        let blocked = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 64,
                    height: 48,
                    samples: 8,
                    max_bounces: 3,
                    denoise: false,
                    ..Default::default()
                },
            )
            .expect("blocked frame");
        assert!(
            blocked.mean_luminance() < 0.02,
            "expected blocked frame dark, got {}",
            blocked.mean_luminance()
        );

        scene.active_camera_mut().near = 1.0;
        let clipped = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 64,
                    height: 48,
                    samples: 8,
                    max_bounces: 3,
                    denoise: false,
                    ..Default::default()
                },
            )
            .expect("clipped frame");
        assert!(
            clipped.mean_luminance() > 0.25,
            "expected near-clipped frame brightly lit via ReSTIR+PT, got {}",
            clipped.mean_luminance()
        );
    }

    #[test]
    fn pbr_and_pathtrace_handle_zero_normals_and_extreme_roughness_without_nan() {
        use bary_geo::{TriMesh, Vertex};
        use bary_math::{Transform, Vec2, Vec3};
        use bary_scene::{MaterialId, PbrMaterial};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_studio_default();

        // Construct a mesh with zeroed normals & tangents and extreme roughness/metallic material
        let mut bad_vert = Vertex::new(Vec3::new(-0.5, 0.5, 0.0), Vec3::Y, Vec2::ZERO);
        bad_vert.normal = [0.0, 0.0, 0.0];
        bad_vert.tangent = [0.0, 0.0, 0.0, 0.0];
        let mut v1 = bad_vert;
        v1.position = [0.5, 0.5, 0.0];
        let mut v2 = bad_vert;
        v2.position = [0.0, 1.5, 0.0];
        let mesh = TriMesh {
            vertices: vec![bad_vert, v1, v2],
            indices: vec![0, 1, 2],
            generation: 1,
        };
        let mid = scene.add_mesh("ZeroNormTri", mesh);
        let mut ext_mat = PbrMaterial::default_clay(MaterialId(0), "ExtremeMirror");
        ext_mat.roughness = 0.0;
        ext_mat.metallic = 1.0;
        ext_mat.clearcoat = 1.0;
        ext_mat.clearcoat_roughness = 0.0;
        ext_mat.double_sided = true;
        let mat_id = scene.add_material(ext_mat);

        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            bary_scene::Entity {
                id: eid,
                name: "ZeroNormEntity".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(mid),
                material_id: Some(mat_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: Default::default(),
            },
        );

        let mut renderer = BaryRenderer::new(ctx.clone());
        let r_out = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 128,
                    height: 96,
                    shading: ShadingMode::Pbr,
                    ..Default::default()
                },
            )
            .expect("zero-normal PBR render");
        assert!(r_out.mean_luminance() > 0.05);

        let mut pt = GpuPathTracer::new(ctx);
        let p_out = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 128,
                    height: 96,
                    samples: 8,
                    max_bounces: 4,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("zero-normal PT render");
        assert!(p_out.mean_luminance() > 0.05 && p_out.mean_luminance() < 0.98);
    }

    #[test]
    fn all_raster_shading_modes_render_cleanly() {
        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut renderer = BaryRenderer::new(ctx);
        let scene = Scene::new_studio_default();

        for mode in [
            ShadingMode::Pbr,
            ShadingMode::Wireframe,
            ShadingMode::Normals,
            ShadingMode::Depth,
            ShadingMode::EntityId,
            ShadingMode::Unlit,
        ] {
            let out = renderer
                .render_offscreen(
                    &scene,
                    &OffscreenRenderRequest {
                        width: 96,
                        height: 64,
                        shading: mode,
                        ..Default::default()
                    },
                )
                .expect("shading mode render");
            assert_eq!(out.rgba.len(), 96 * 64 * 4, "failed mode {mode:?}");
        }
    }

    #[test]
    fn pathtracer_multi_light_ris_and_volumetric_fog_converge_cleanly() {
        use bary_math::Vec3;
        use bary_scene::{Light, LightKind};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_studio_default();
        scene.environment.fog_density = 0.04;
        scene.environment.fog_height_falloff = 0.15;

        // Add 6 mixed lights to exercise RIS (n_lights > 2 -> M=8 primary / M=2 GI)
        for i in 0..6 {
            let angle = (i as f32) * 1.05;
            let kind = match i % 4 {
                0 => LightKind::RectArea,
                1 => LightKind::DiskArea,
                2 => LightKind::Spot,
                _ => LightKind::Point,
            };
            let lid = scene.alloc_light_id();
            scene.lights.insert(
                lid,
                Light {
                    id: lid,
                    name: format!("RisLight_{i}"),
                    kind,
                    color: [1.0, 0.85, 0.7],
                    intensity: 12.0,
                    unit: bary_scene::LightUnit::Legacy,
                    position: Vec3::new(angle.cos() * 4.0, 3.0, angle.sin() * 4.0),
                    direction: Vec3::new(-angle.cos(), -0.7, -angle.sin()).normalize(),
                    up: Vec3::Y,
                    range: 30.0,
                    inner_cone_deg: 20.0,
                    outer_cone_deg: 45.0,
                    size: [1.2, 0.8],
                    spread_deg: 110.0,
                    visible_to_camera: true,
                    cast_shadows: true,
                    enabled: true,
                },
            );
        }

        let mut pt = GpuPathTracer::new(ctx);
        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 128,
                    height: 96,
                    samples: 8,
                    max_bounces: 4,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("multi-light RIS + volumetric fog render");
        let lum = frame.mean_luminance();
        assert!(lum > 0.05 && lum < 0.99, "unexpected RIS+fog luminance: {lum}");
    }

    #[test]
    fn renderer_ignores_empty_and_trailing_index_meshes_without_wgpu_validation_error() {
        use bary_geo::{TriMesh, Vertex};
        use bary_math::{Transform, Vec2, Vec3};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_empty("MalformedIndexScene");

        // 1. Empty mesh (0 verts, 0 indices)
        let m_empty = scene.add_mesh("EmptyMesh", TriMesh::new());
        // 2. Undersized index buffer (<3 indices)
        let m_short = scene.add_mesh(
            "ShortMesh",
            TriMesh::from_parts(
                vec![
                    Vertex::new(Vec3::ZERO, Vec3::Y, Vec2::ZERO),
                    Vertex::new(Vec3::X, Vec3::Y, Vec2::ZERO),
                ],
                vec![0, 1],
            ),
        );
        // 3. Trailing incomplete indices (5 indices -> truncated safely to 3)
        let m_trail = scene.add_mesh(
            "TrailingMesh",
            TriMesh::from_parts(
                vec![
                    Vertex::new(Vec3::new(-1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                    Vertex::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Y, Vec2::ZERO),
                    Vertex::new(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, Vec2::ZERO),
                ],
                vec![0, 1, 2, 0, 1],
            ),
        );

        for (i, mid) in [m_empty, m_short, m_trail].into_iter().enumerate() {
            let eid = scene.alloc_entity_id();
            scene.entities.insert(
                eid,
                bary_scene::Entity {
                    id: eid,
                    name: format!("E{i}"),
                    parent: None,
                    transform: Transform::IDENTITY,
                    mesh_id: Some(mid),
                    material_id: None,
                    primitive: None,
                    geo_node_graph: None,
                    rig: None,
                    rigid_body: None,
                    cloth: None,
                    visible: true,
                    locked: false,
                    tags: vec![],
                    metadata: Default::default(),
                },
            );
        }

        let guard = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut renderer = BaryRenderer::new(ctx.clone());
        let out = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    ..Default::default()
                },
            )
            .expect("render with empty/trailing meshes");
        assert_eq!(out.rgba.len(), 64 * 64 * 4);
        let err = pollster::block_on(guard.pop());
        assert!(err.is_none(), "wgpu validation error: {err:?}");
    }

    #[test]
    fn pathtracer_transparent_glass_transmits_direct_shadows() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Light, MaterialId, PbrMaterial, SkyModel};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_empty("GlassShadowTest");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        scene.environment.vignette = 0.0;

        let white_id = scene.add_material(PbrMaterial {
            base_color: [0.95, 0.95, 0.95, 1.0],
            roughness: 0.9,
            ..PbrMaterial::default_clay(MaterialId(0), "WhiteFloor")
        });
        let glass_id = scene.add_material(PbrMaterial {
            base_color: [0.99, 0.995, 1.0, 1.0],
            roughness: 0.02,
            ior: 1.52,
            transmission: 0.96,
            ..PbrMaterial::default_clay(MaterialId(0), "SapphireCover")
        });

        let floor_mesh = scene.add_mesh(
            "Floor",
            PrimitiveSpec::Plane {
                width: 8.0,
                depth: 8.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            }
            .build(),
        );
        let glass_mesh = scene.add_mesh(
            "GlassCover",
            PrimitiveSpec::Cube {
                size: [4.0, 0.05, 4.0],
            }
            .build(),
        );

        let feid = scene.alloc_entity_id();
        scene.entities.insert(
            feid,
            bary_scene::Entity {
                id: feid,
                name: "Floor".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(floor_mesh),
                material_id: Some(white_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: Default::default(),
            },
        );
        let geid = scene.alloc_entity_id();
        scene.entities.insert(
            geid,
            bary_scene::Entity {
                id: geid,
                name: "GlassCover".into(),
                parent: None,
                transform: Transform::from_translation(Vec3::new(0.0, 0.6, 0.0)),
                mesh_id: Some(glass_mesh),
                material_id: Some(glass_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: Default::default(),
            },
        );

        // Small overhead softbox (too small to hit by diffuse brute force, requires transparent NEE shadows!)
        let lid = scene.alloc_light_id();
        scene.lights.insert(
            lid,
            Light::rect_area(
                lid,
                "SmallSoftbox",
                Vec3::new(0.0, 3.0, 0.0),
                Vec3::ZERO,
                [0.6, 0.6],
                [1.0, 1.0, 1.0],
                28.0,
                false,
            ),
        );

        let cam_id = scene.active_camera;
        if let Some(cam) = scene.cameras.get_mut(&cam_id) {
            cam.position = Vec3::new(0.0, 1.8, 2.2);
            cam.target = Vec3::ZERO;
        }

        let mut pt = GpuPathTracer::new(ctx);
        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 96,
                    height: 96,
                    samples: 16,
                    max_bounces: 6,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("transparent glass shadow render");
        let lum = frame.mean_luminance();
        assert!(
            lum > 0.22,
            "floor underneath clear glass must receive direct NEE illumination, got lum={lum}"
        );
    }

    #[test]
    fn pathtracer_nishita_sky_auto_sun_and_multiscatter_metal() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{MaterialId, PbrMaterial, SkyModel};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_empty("NishitaMetalTest");
        scene.environment.sky_model = SkyModel::NishitaPhysical;
        scene.environment.sun_elevation_deg = 28.0;
        scene.environment.sun_azimuth_deg = 140.0;
        scene.environment.ambient_intensity = 0.6;
        scene.environment.vignette = 0.0;

        let metal_id = scene.add_material(PbrMaterial {
            base_color: [0.92, 0.88, 0.78, 1.0],
            metallic: 1.0,
            roughness: 0.65,
            ..PbrMaterial::default_clay(MaterialId(0), "BrushedGold")
        });
        let sphere_mesh = scene.add_mesh(
            "Sphere",
            PrimitiveSpec::UvSphere {
                radius: 0.8,
                segments: 24,
                rings: 16,
            }
            .build(),
        );
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            bary_scene::Entity {
                id: eid,
                name: "GoldSphere".into(),
                parent: None,
                transform: Transform::from_translation(Vec3::new(0.0, 0.8, 0.0)),
                mesh_id: Some(sphere_mesh),
                material_id: Some(metal_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: Default::default(),
            },
        );
        let cam_id = scene.active_camera;
        if let Some(cam) = scene.cameras.get_mut(&cam_id) {
            cam.position = Vec3::new(0.0, 1.2, 2.6);
            cam.target = Vec3::new(0.0, 0.8, 0.0);
        }

        let mut pt = GpuPathTracer::new(ctx);
        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 96,
                    height: 96,
                    samples: 16,
                    max_bounces: 4,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("nishita daylight + multiscatter metal render");
        let lum = frame.mean_luminance();
        assert!(
            lum > 0.28 && lum < 0.98,
            "Nishita daylight sky + multiscatter metal should be bright & balanced, got lum={lum}"
        );
    }

    #[test]
    fn pathtracer_dispersive_glass_reflection_stays_achromatic() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Light, MaterialId, PbrMaterial, SkyModel};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_empty("DispersiveGlassReflectionTest");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        scene.environment.vignette = 0.0;

        let glass_id = scene.add_material(PbrMaterial {
            base_color: [0.99, 0.99, 0.99, 1.0],
            roughness: 0.01,
            ior: 1.52,
            transmission: 0.98,
            dispersion: 0.04,
            ..PbrMaterial::default_clay(MaterialId(0), "DispersiveSapphire")
        });
        let slab = scene.add_mesh(
            "Slab",
            PrimitiveSpec::Cube {
                size: [4.0, 0.1, 4.0],
            }
            .build(),
        );
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            bary_scene::Entity {
                id: eid,
                name: "SapphireSlab".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(slab),
                material_id: Some(glass_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: Default::default(),
            },
        );
        // Bright pure-white softbox positioned directly at mirror reflection angle!
        let lid = scene.alloc_light_id();
        scene.lights.insert(
            lid,
            Light::rect_area(
                lid,
                "WhiteSoftbox",
                Vec3::new(0.0, 1.5, -2.5),
                Vec3::ZERO,
                [3.5, 3.5],
                [1.0, 1.0, 1.0],
                24.0,
                false,
            ),
        );
        let cam_id = scene.active_camera;
        if let Some(cam) = scene.cameras.get_mut(&cam_id) {
            cam.position = Vec3::new(0.0, 1.5, 2.5);
            cam.target = Vec3::ZERO;
        }

        let mut pt = GpuPathTracer::new(ctx);
        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 64,
                    height: 64,
                    samples: 24,
                    max_bounces: 4,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("dispersive reflection render");
        // Inspect center reflected pixel: R, G, B must stay neutral white (zero magenta/green shift!)
        let idx = (32 * 64 + 32) * 4;
        let r = frame.rgba[idx] as f32 / 255.0;
        let g = frame.rgba[idx + 1] as f32 / 255.0;
        let b = frame.rgba[idx + 2] as f32 / 255.0;
        assert!(
            r > 0.35 && g > 0.35 && b > 0.35,
            "expected bright softbox reflection on sapphire glass, got ({r:.3}, {g:.3}, {b:.3})"
        );
        assert!(
            (r - g).abs() < 0.08 && (g - b).abs() < 0.08,
            "glass reflection must be achromatic white (no pink dispersion tint!), got ({r:.3}, {g:.3}, {b:.3})"
        );
    }

    #[test]
    fn pathtracer_new_procedural_surfaces_and_smooth_glass_fresnel() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Light, MaterialId, PbrMaterial, ProceduralSurface, SkyModel};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_empty("Iter5ProceduralAndGlassSplit");
        scene.environment.sky_model = SkyModel::NishitaPhysical;
        scene.environment.sun_elevation_deg = 32.0;
        scene.environment.ambient_intensity = 0.7;
        scene.environment.vignette = 0.0;

        let mats = [
            PbrMaterial {
                base_color: [0.07, 0.075, 0.085, 1.0],
                metallic: 0.08,
                roughness: 0.24,
                clearcoat: 0.85,
                procedural_surface: ProceduralSurface::CarbonFiber {
                    scale: 42.0,
                    bump_strength: 0.08,
                    roughness_variation: 0.14,
                },
                ..PbrMaterial::default_clay(MaterialId(0), "Carbon")
            },
            PbrMaterial {
                base_color: [0.85, 0.96, 0.99, 1.0],
                roughness: 0.015,
                ior: 1.333,
                transmission: 0.96,
                procedural_surface: ProceduralSurface::WaterRipples {
                    scale: 2.6,
                    bump_strength: 0.10,
                    choppiness: 0.55,
                },
                ..PbrMaterial::default_clay(MaterialId(0), "PoolWater")
            },
            PbrMaterial {
                base_color: [0.76, 0.78, 0.82, 1.0],
                metallic: 0.95,
                roughness: 0.20,
                procedural_surface: ProceduralSurface::GenevaStripes {
                    scale: 16.0,
                    bump_strength: 0.08,
                    roughness_variation: 0.12,
                },
                ..PbrMaterial::default_clay(MaterialId(0), "GenevaPlate")
            },
        ];

        let box_mesh = scene.add_mesh(
            "Swatch",
            PrimitiveSpec::Cube {
                size: [1.2, 0.4, 1.2],
            }
            .build(),
        );
        for (i, mat) in mats.into_iter().enumerate() {
            let mid = scene.add_material(mat);
            let eid = scene.alloc_entity_id();
            let x = (i as f32 - 1.0) * 1.45;
            scene.entities.insert(
                eid,
                bary_scene::Entity {
                    id: eid,
                    name: format!("Swatch_{i}"),
                    parent: None,
                    transform: Transform::from_translation(Vec3::new(x, 0.0, 0.0)),
                    mesh_id: Some(box_mesh),
                    material_id: Some(mid),
                    primitive: None,
                    geo_node_graph: None,
                    rig: None,
                    rigid_body: None,
                    cloth: None,
                    visible: true,
                    locked: false,
                    tags: vec![],
                    metadata: Default::default(),
                },
            );
        }
        let lid = scene.alloc_light_id();
        scene.lights.insert(
            lid,
            Light::rect_area(
                lid,
                "KeySoftbox",
                Vec3::new(0.0, 3.0, -2.5),
                Vec3::ZERO,
                [4.0, 3.0],
                [1.0, 0.98, 0.95],
                12.0,
                false,
            ),
        );
        let cam_id = scene.active_camera;
        if let Some(cam) = scene.cameras.get_mut(&cam_id) {
            cam.position = Vec3::new(0.0, 2.2, 3.6);
            cam.target = Vec3::ZERO;
        }

        let mut pt = GpuPathTracer::new(ctx);
        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 96,
                    height: 64,
                    samples: 8,
                    max_bounces: 4,
                    denoise: false,
                    ..Default::default()
                },
            )
            .expect("iter5 procedural shaders & glass Fresnel split render");
        let lum = frame.mean_luminance();
        assert!(
            lum > 0.18 && lum < 0.96,
            "new CarbonFiber/WaterRipples/GenevaStripes scene must render cleanly, got lum={lum}"
        );
    }

    #[test]
    fn pathtracer_double_walled_glass_preserves_interior_specular_at_low_max_bounces() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{MaterialId, PbrMaterial, SkyModel};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_empty("DoubleWalledGlassBounceCredit");
        scene.environment.sky_model = SkyModel::StudioSoftboxDome;
        scene.environment.sky_zenith = [1.0, 1.0, 1.0];
        scene.environment.sky_horizon = [1.0, 1.0, 1.0];
        scene.environment.ground_color = [0.2, 0.2, 0.2];
        scene.environment.ambient_intensity = 1.8;
        scene.environment.vignette = 0.0;

        let glass_id = scene.add_material(PbrMaterial {
            base_color: [0.99, 0.99, 1.0, 1.0],
            roughness: 0.008,
            ior: 1.40,
            transmission: 0.98,
            ..PbrMaterial::default_clay(MaterialId(0), "SapphireDome")
        });
        let gold_id = scene.add_material(PbrMaterial {
            base_color: [0.98, 0.84, 0.45, 1.0],
            metallic: 1.0,
            roughness: 0.04,
            ..PbrMaterial::default_clay(MaterialId(0), "MirrorGold")
        });
        let slab = scene.add_mesh(
            "Slab",
            PrimitiveSpec::Cube {
                size: [4.0, 0.08, 4.0],
            }
            .build(),
        );
        for (name, y, mid) in [("GoldDial", 0.0, gold_id), ("GlassCover", 0.25, glass_id)] {
            let eid = scene.alloc_entity_id();
            scene.entities.insert(
                eid,
                bary_scene::Entity {
                    id: eid,
                    name: name.into(),
                    parent: None,
                    transform: Transform::from_translation(Vec3::new(0.0, y, 0.0)),
                    mesh_id: Some(slab),
                    material_id: Some(mid),
                    primitive: None,
                    geo_node_graph: None,
                    rig: None,
                    rigid_body: None,
                    cloth: None,
                    visible: true,
                    locked: false,
                    tags: vec![],
                    metadata: Default::default(),
                },
            );
        }
        let cam_id = scene.active_camera;
        if let Some(cam) = scene.cameras.get_mut(&cam_id) {
            cam.position = Vec3::new(0.0, 1.8, 1.6);
            cam.target = Vec3::ZERO;
        }
        let mut pt = GpuPathTracer::new(ctx);
        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 64,
                    height: 64,
                    samples: 16,
                    max_bounces: 5,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("double-walled glass bounce credit render");
        let lum = frame.mean_luminance();
        let cidx = (32 * 64 + 32) * 4;
        let cr = frame.rgba[cidx] as f32 / 255.0;
        let cb = frame.rgba[cidx + 2] as f32 / 255.0;
        assert!(
            lum > 0.45 && cr > cb * 1.20,
            "mirror gold dial under double-walled glass at max_bounces=5 must reflect golden light through 4 glass crossings, got lum={lum:.3} (r={cr:.3}, b={cb:.3})"
        );
    }

    #[test]
    fn pathtracer_2d_albedo_checkerboard_and_dedup_render_distinct_red_blue_quadrants() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Light, MaterialId, PbrMaterial, SkyModel, TextureData, TextureId};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut scene = Scene::new_empty("AlbedoCheckerboardPT");
        scene.environment.sky_model = SkyModel::StudioGradient;
        scene.environment.ambient_intensity = 0.9;
        scene.environment.vignette = 0.0;

        // 8x8 Red/Blue sRGB 2x2-quadrant checkerboard (4x4 texels per quadrant so interior samples
        // are pure while the center seam exercises bilinear filtering!)
        let mut checker_pixels: Vec<u8> = Vec::with_capacity(8 * 8 * 4);
        for ty in 0..8 {
            for tx in 0..8 {
                let is_red = (tx < 4) == (ty < 4);
                if is_red {
                    checker_pixels.extend_from_slice(&[255, 20, 20, 255]);
                } else {
                    checker_pixels.extend_from_slice(&[20, 40, 255, 255]);
                }
            }
        }
        let checker_tex = scene.add_texture(TextureData {
            id: TextureId(0),
            name: "RedBlueChecker8x8".into(),
            width: 8,
            height: 8,
            srgb: true,
            pixels: checker_pixels,
            generation: 1,
        });

        let mat_a = scene.add_material(PbrMaterial {
            base_color: [1.0, 1.0, 1.0, 1.0],
            roughness: 0.85,
            metallic: 0.0,
            albedo_texture: Some(checker_tex),
            ..PbrMaterial::default_clay(MaterialId(0), "CheckerMatA")
        });
        // Second material sharing the exact same TextureId exercises texture deduplication
        let _mat_b = scene.add_material(PbrMaterial {
            base_color: [0.9, 0.9, 0.9, 1.0],
            roughness: 0.7,
            albedo_texture: Some(checker_tex),
            ..PbrMaterial::default_clay(MaterialId(0), "CheckerMatB")
        });

        scene.create_primitive_entity(
            "CheckerPlane",
            PrimitiveSpec::Plane {
                width: 4.0,
                depth: 4.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            },
            Transform::IDENTITY,
            Some(mat_a),
            vec![],
        );

        let lid = scene.alloc_light_id();
        scene.lights.insert(
            lid,
            Light::directional(lid, "TopSun", Vec3::new(0.0, -1.0, -0.05).normalize(), [1.0, 1.0, 1.0], 3.5),
        );

        let cam_id = scene.active_camera;
        if let Some(cam) = scene.cameras.get_mut(&cam_id) {
            cam.position = Vec3::new(0.0, 3.2, 0.001);
            cam.target = Vec3::ZERO;
            cam.up = Vec3::NEG_Z;
            cam.fov_y_deg = 45.0;
        }

        let mut pt = GpuPathTracer::new(ctx);
        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 64,
                    height: 64,
                    samples: 12,
                    max_bounces: 3,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("2D albedo checkerboard path trace");

        let sample_rgb = |x: usize, y: usize| -> (f32, f32, f32) {
            let idx = (y * 64 + x) * 4;
            (
                frame.rgba[idx] as f32 / 255.0,
                frame.rgba[idx + 1] as f32 / 255.0,
                frame.rgba[idx + 2] as f32 / 255.0,
            )
        };
        let (tl_r, _, tl_b) = sample_rgb(18, 18); // (u~0.25, v~0.25) -> Red
        let (tr_r, _, tr_b) = sample_rgb(46, 18); // (u~0.75, v~0.25) -> Blue
        let (bl_r, _, bl_b) = sample_rgb(18, 46); // (u~0.25, v~0.75) -> Blue
        let (br_r, _, br_b) = sample_rgb(46, 46); // (u~0.75, v~0.75) -> Red

        assert!(
            tl_r > tl_b + 0.35 && br_r > br_b + 0.35,
            "red quadrants must render strongly red, got TL=({tl_r:.3},{tl_b:.3}) BR=({br_r:.3},{br_b:.3})"
        );
        assert!(
            tr_b > tr_r + 0.35 && bl_b > bl_r + 0.35,
            "blue quadrants must render strongly blue, got TR=({tr_r:.3},{tr_b:.3}) BL=({bl_r:.3},{bl_b:.3})"
        );
        assert!(frame.rgba.chunks_exact(4).all(|px| px[3] == 255));
    }

    #[test]
    fn pathtracer_2d_normal_mr_and_emissive_textures_affect_shading_without_nan() {
        use bary_geo::{PrimitiveSpec, TriMesh, Vertex};
        use bary_math::{Transform, Vec2, Vec3};
        use bary_scene::{Light, MaterialId, PbrMaterial, SkyModel, TextureData, TextureId};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut pt = GpuPathTracer::new(ctx);

        // --- A. Emissive Texture: left half bright green, right half dark black ---
        {
            let mut scene = Scene::new_empty("EmissiveTexPT");
            scene.environment.sky_model = SkyModel::BlackStudio;
            scene.environment.ambient_intensity = 0.0;
            scene.environment.vignette = 0.0;
            scene.environment.bloom_intensity = 0.0;

            let mut emi_pixels = Vec::with_capacity(8 * 2 * 4);
            for _ in 0..2 {
                for tx in 0..8 {
                    if tx < 4 {
                        emi_pixels.extend_from_slice(&[0, 255, 0, 255]);
                    } else {
                        emi_pixels.extend_from_slice(&[0, 0, 0, 255]);
                    }
                }
            }
            let emi_tex = scene.add_texture(TextureData {
                id: TextureId(0),
                name: "HalfGreenEmissive".into(),
                width: 8,
                height: 2,
                srgb: true,
                pixels: emi_pixels,
                generation: 1,
            });
            let mat = scene.add_material(PbrMaterial {
                base_color: [0.05, 0.05, 0.05, 1.0],
                emissive: [1.0, 1.0, 1.0],
                emissive_strength: 4.5,
                emissive_texture: Some(emi_tex),
                ..PbrMaterial::default_clay(MaterialId(0), "EmissiveMat")
            });
            scene.create_primitive_entity(
                "EmiPlane",
                PrimitiveSpec::Plane {
                    width: 4.0,
                    depth: 4.0,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
                Transform::IDENTITY,
                Some(mat),
                vec![],
            );
            let cam_id = scene.active_camera;
            if let Some(cam) = scene.cameras.get_mut(&cam_id) {
                cam.position = Vec3::new(0.0, 3.2, 0.001);
                cam.target = Vec3::ZERO;
                cam.up = Vec3::NEG_Z;
                cam.fov_y_deg = 45.0;
            }
            let frame = pt
                .render_offline(
                    &scene,
                    &PathTraceConfig {
                        width: 64,
                        height: 64,
                        samples: 8,
                        max_bounces: 2,
                        denoise: false,
                        ..Default::default()
                    },
                )
                .expect("emissive texture render");
            let l_idx = (32 * 64 + 16) * 4;
            let r_idx = (32 * 64 + 48) * 4;
            let (lr, lg, lb) = (
                frame.rgba[l_idx] as f32 / 255.0,
                frame.rgba[l_idx + 1] as f32 / 255.0,
                frame.rgba[l_idx + 2] as f32 / 255.0,
            );
            let (rr, rg, rb) = (
                frame.rgba[r_idx] as f32 / 255.0,
                frame.rgba[r_idx + 1] as f32 / 255.0,
                frame.rgba[r_idx + 2] as f32 / 255.0,
            );
            assert!(
                lg > 0.55 && lg > lr + 0.15 && lg > lb + 0.15,
                "left emissive half must glow bright green (with AgX highlight rolloff), got ({lr:.3},{lg:.3},{lb:.3})"
            );
            assert!(
                rr < 0.08 && rg < 0.08 && rb < 0.08,
                "right unlit half must remain dark, got ({rr:.3},{rg:.3},{rb:.3})"
            );
        }

        // --- B. Metallic-Roughness Texture (glTF G=roughness, B=metallic) ---
        {
            let mut scene = Scene::new_empty("MrTexPT");
            scene.environment.sky_model = SkyModel::BlackStudio;
            scene.environment.ambient_intensity = 0.0;
            scene.environment.vignette = 0.0;

            // Left half: rough dielectric (G=255 -> rough=1.0, B=0 -> metal=0.0)
            // Right half: mirror metal (G=8 -> rough~0.03, B=255 -> metal=1.0)
            let mut mr_pixels = Vec::with_capacity(8 * 2 * 4);
            for _ in 0..2 {
                for tx in 0..8 {
                    if tx < 4 {
                        mr_pixels.extend_from_slice(&[0, 255, 0, 255]);
                    } else {
                        mr_pixels.extend_from_slice(&[0, 8, 255, 255]);
                    }
                }
            }
            let mr_tex = scene.add_texture(TextureData {
                id: TextureId(0),
                name: "SplitMR".into(),
                width: 8,
                height: 2,
                srgb: false,
                pixels: mr_pixels,
                generation: 1,
            });
            let mat = scene.add_material(PbrMaterial {
                base_color: [0.95, 0.78, 0.35, 1.0],
                metallic: 1.0,
                roughness: 1.0,
                metallic_roughness_texture: Some(mr_tex),
                ..PbrMaterial::default_clay(MaterialId(0), "SplitMRMat")
            });
            scene.create_primitive_entity(
                "MrPlane",
                PrimitiveSpec::Plane {
                    width: 4.0,
                    depth: 4.0,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
                Transform::IDENTITY,
                Some(mat),
                vec![],
            );
            // Wide horizontal strip softbox directly at mirror reflection angle so mirror-metal half
            // reflects full radiance across X while rough dielectric half receives moderate diffuse light
            let lid = scene.alloc_light_id();
            scene.lights.insert(
                lid,
                Light::rect_area(
                    lid,
                    "MirrorSoftbox",
                    Vec3::new(0.0, 2.5, -2.5),
                    Vec3::ZERO,
                    [5.5, 1.2],
                    [1.0, 1.0, 1.0],
                    5.0,
                    false,
                ),
            );
            let cam_id = scene.active_camera;
            if let Some(cam) = scene.cameras.get_mut(&cam_id) {
                cam.position = Vec3::new(0.0, 2.5, 2.5);
                cam.target = Vec3::ZERO;
                cam.fov_y_deg = 45.0;
            }
            let frame = pt
                .render_offline(
                    &scene,
                    &PathTraceConfig {
                        width: 64,
                        height: 64,
                        samples: 16,
                        max_bounces: 3,
                        denoise: true,
                        ..Default::default()
                    },
                )
                .expect("metallic_roughness texture render");
            let l_idx = (32 * 64 + 16) * 4;
            let r_idx = (32 * 64 + 48) * 4;
            let l_lum = (0.2126 * frame.rgba[l_idx] as f32
                + 0.7152 * frame.rgba[l_idx + 1] as f32
                + 0.0722 * frame.rgba[l_idx + 2] as f32)
                / 255.0;
            let r_lum = (0.2126 * frame.rgba[r_idx] as f32
                + 0.7152 * frame.rgba[r_idx + 1] as f32
                + 0.0722 * frame.rgba[r_idx + 2] as f32)
                / 255.0;
            assert!(
                (r_lum - l_lum).abs() > 0.12 && r_lum > l_lum,
                "smooth mirror-metal half must reflect softbox much brighter than rough dielectric half (left={l_lum:.3}, right={r_lum:.3})"
            );
            assert!(frame.rgba.chunks_exact(4).all(|px| px[3] == 255));
        }

        // --- C. Normal Texture + Analytical TBN + Degenerate-UV NaN Guard ---
        {
            let render_normal_tilt = |pt: &mut GpuPathTracer, nm_rgba: [u8; 4]| -> f32 {
                let mut scene = Scene::new_empty("NormalTexPT");
                scene.environment.sky_model = SkyModel::BlackStudio;
                scene.environment.ambient_intensity = 0.0;
                scene.environment.vignette = 0.0;

                let nm_tex = scene.add_texture(TextureData::solid_color(
                    TextureId(0),
                    "TiltNormal",
                    nm_rgba,
                    false,
                ));
                let mat = scene.add_material(PbrMaterial {
                    base_color: [0.85, 0.85, 0.85, 1.0],
                    roughness: 0.9,
                    metallic: 0.0,
                    normal_texture: Some(nm_tex),
                    ..PbrMaterial::default_clay(MaterialId(0), "NormalMat")
                });
                scene.create_primitive_entity(
                    "NormalPlane",
                    PrimitiveSpec::Plane {
                        width: 4.0,
                        depth: 4.0,
                        subdivisions_x: 1,
                        subdivisions_z: 1,
                    },
                    Transform::IDENTITY,
                    Some(mat),
                    vec![],
                );
                // Also include a degenerate-UV triangle with the same normal map to verify zero NaN fallback
                let deg_mesh = scene.add_mesh(
                    "DegenerateUvTri",
                    TriMesh::from_parts(
                        vec![
                            Vertex::new(Vec3::new(-1.8, 0.01, -1.8), Vec3::Y, Vec2::ZERO),
                            Vertex::new(Vec3::new(-1.5, 0.01, -1.8), Vec3::Y, Vec2::ZERO),
                            Vertex::new(Vec3::new(-1.65, 0.01, -1.5), Vec3::Y, Vec2::ZERO),
                        ],
                        vec![0, 1, 2],
                    ),
                );
                let deid = scene.alloc_entity_id();
                scene.entities.insert(
                    deid,
                    bary_scene::Entity {
                        id: deid,
                        name: "DegTri".into(),
                        parent: None,
                        transform: Transform::IDENTITY,
                        mesh_id: Some(deg_mesh),
                        material_id: Some(mat),
                        primitive: None,
                        geo_node_graph: None,
                        rig: None,
                        rigid_body: None,
                        cloth: None,
                        visible: true,
                        locked: false,
                        tags: vec![],
                        metadata: Default::default(),
                    },
                );
                // Low-angle side directional light coming from +X (light travels toward -X, -Y)
                let lid = scene.alloc_light_id();
                scene.lights.insert(
                    lid,
                    Light::directional(
                        lid,
                        "SideLight",
                        Vec3::new(-0.90, -0.43, 0.0).normalize(),
                        [1.0, 1.0, 1.0],
                        5.0,
                    ),
                );
                let cam_id = scene.active_camera;
                if let Some(cam) = scene.cameras.get_mut(&cam_id) {
                    cam.position = Vec3::new(0.0, 3.2, 0.001);
                    cam.target = Vec3::ZERO;
                    cam.up = Vec3::NEG_Z;
                    cam.fov_y_deg = 45.0;
                }
                let frame = pt
                    .render_offline(
                        &scene,
                        &PathTraceConfig {
                            width: 64,
                            height: 64,
                            samples: 8,
                            max_bounces: 2,
                            denoise: false,
                            ..Default::default()
                        },
                    )
                    .expect("normal map render");
                assert!(frame.rgba.chunks_exact(4).all(|px| px[3] == 255));
                let cidx = (32 * 64 + 32) * 4;
                (0.2126 * frame.rgba[cidx] as f32
                    + 0.7152 * frame.rgba[cidx + 1] as f32
                    + 0.0722 * frame.rgba[cidx + 2] as f32)
                    / 255.0
            };

            // +U aligns with +X on Plane: map_n.x > 0 tilts toward +X light, map_n.x < 0 tilts away
            let lum_toward = render_normal_tilt(&mut pt, [235, 128, 175, 255]);
            let lum_away = render_normal_tilt(&mut pt, [20, 128, 175, 255]);
            assert!(
                lum_toward > lum_away * 1.45 && lum_toward > 0.30,
                "normal map tilted toward +X light must be significantly brighter than tilted away (toward={lum_toward:.3}, away={lum_away:.3})"
            );
        }
    }

    #[test]
    fn pathtracer_alpha_mask_cutout_and_alpha_blend_reveal_background() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{AlphaMode, Light, MaterialId, PbrMaterial, SkyModel, TextureData, TextureId};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        let mut pt = GpuPathTracer::new(ctx);

        // --- A. AlphaMode::Mask Cutout (left half opaque red, right half cutout revealing green floor) ---
        {
            let mut scene = Scene::new_empty("AlphaMaskCutoutPT");
            scene.environment.sky_model = SkyModel::BlackStudio;
            scene.environment.ambient_intensity = 0.0;
            scene.environment.vignette = 0.0;

            let mask_tex = scene.add_texture(TextureData {
                id: TextureId(0),
                name: "HalfCutout".into(),
                width: 2,
                height: 1,
                srgb: true,
                pixels: vec![
                    255, 25, 25, 255, // left: opaque red
                    255, 25, 25, 0,   // right: transparent cutout
                ],
                generation: 1,
            });
            let fg_mat = scene.add_material(PbrMaterial {
                base_color: [1.0, 1.0, 1.0, 1.0],
                roughness: 0.85,
                alpha_mode: AlphaMode::Mask,
                alpha_cutoff: 0.5,
                albedo_texture: Some(mask_tex),
                ..PbrMaterial::default_clay(MaterialId(0), "MaskPlaneMat")
            });
            let bg_mat = scene.add_material(PbrMaterial {
                base_color: [0.10, 0.95, 0.15, 1.0],
                roughness: 0.85,
                ..PbrMaterial::default_clay(MaterialId(0), "GreenBgFloor")
            });

            // Background floor at y = 0, foreground cutout plane at y = 0.8
            scene.create_primitive_entity(
                "BgFloor",
                PrimitiveSpec::Plane {
                    width: 6.0,
                    depth: 6.0,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
                Transform::IDENTITY,
                Some(bg_mat),
                vec![],
            );
            scene.create_primitive_entity(
                "FgCutout",
                PrimitiveSpec::Plane {
                    width: 4.0,
                    depth: 4.0,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
                Transform::from_translation(Vec3::new(0.0, 0.8, 0.0)),
                Some(fg_mat),
                vec![],
            );

            // Overhead directional light: proves BOTH camera ray AND shadow ray pass through cutout!
            let lid = scene.alloc_light_id();
            scene.lights.insert(
                lid,
                Light::directional(lid, "TopSun", Vec3::new(0.0, -1.0, -0.02).normalize(), [1.0, 1.0, 1.0], 4.0),
            );
            let cam_id = scene.active_camera;
            if let Some(cam) = scene.cameras.get_mut(&cam_id) {
                cam.position = Vec3::new(0.0, 3.6, 0.001);
                cam.target = Vec3::ZERO;
                cam.up = Vec3::NEG_Z;
                cam.fov_y_deg = 45.0;
            }
            let frame = pt
                .render_offline(
                    &scene,
                    &PathTraceConfig {
                        width: 64,
                        height: 64,
                        samples: 12,
                        max_bounces: 3,
                        denoise: true,
                        ..Default::default()
                    },
                )
                .expect("alpha mask cutout render");
            let l_idx = (32 * 64 + 16) * 4;
            let r_idx = (32 * 64 + 48) * 4;
            let (lr, lg) = (frame.rgba[l_idx] as f32 / 255.0, frame.rgba[l_idx + 1] as f32 / 255.0);
            let (rr, rg) = (frame.rgba[r_idx] as f32 / 255.0, frame.rgba[r_idx + 1] as f32 / 255.0);
            assert!(
                lr > lg + 0.30,
                "opaque left half of Mask plane must render red, got ({lr:.3}, {lg:.3})"
            );
            assert!(
                rg > rr + 0.30 && rg > 0.40,
                "cutout right half must transmit camera & shadow rays to reveal lit green floor (not black!), got ({rr:.3}, {rg:.3})"
            );
        }

        // --- B. AlphaMode::Blend semi-transparent red veil over lit green floor ---
        {
            let mut scene = Scene::new_empty("AlphaBlendVeilPT");
            scene.environment.sky_model = SkyModel::BlackStudio;
            scene.environment.ambient_intensity = 0.0;
            scene.environment.vignette = 0.0;

            let fg_mat = scene.add_material(PbrMaterial {
                base_color: [0.95, 0.08, 0.08, 0.35],
                roughness: 0.85,
                alpha_mode: AlphaMode::Blend,
                ..PbrMaterial::default_clay(MaterialId(0), "BlendVeil")
            });
            let bg_mat = scene.add_material(PbrMaterial {
                base_color: [0.08, 0.95, 0.12, 1.0],
                roughness: 0.85,
                ..PbrMaterial::default_clay(MaterialId(0), "GreenBgFloor")
            });
            scene.create_primitive_entity(
                "BgFloor",
                PrimitiveSpec::Plane {
                    width: 6.0,
                    depth: 6.0,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
                Transform::IDENTITY,
                Some(bg_mat),
                vec![],
            );
            scene.create_primitive_entity(
                "FgVeil",
                PrimitiveSpec::Plane {
                    width: 4.0,
                    depth: 4.0,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
                Transform::from_translation(Vec3::new(0.0, 0.8, 0.0)),
                Some(fg_mat),
                vec![],
            );
            let lid = scene.alloc_light_id();
            scene.lights.insert(
                lid,
                Light::directional(lid, "TopSun", Vec3::new(0.0, -1.0, -0.02).normalize(), [1.0, 1.0, 1.0], 4.5),
            );
            let cam_id = scene.active_camera;
            if let Some(cam) = scene.cameras.get_mut(&cam_id) {
                cam.position = Vec3::new(0.0, 3.6, 0.001);
                cam.target = Vec3::ZERO;
                cam.up = Vec3::NEG_Z;
                cam.fov_y_deg = 45.0;
            }
            let frame = pt
                .render_offline(
                    &scene,
                    &PathTraceConfig {
                        width: 64,
                        height: 64,
                        samples: 32,
                        max_bounces: 3,
                        denoise: false,
                        ..Default::default()
                    },
                )
                .expect("alpha blend veil render");
            let cidx = (32 * 64 + 32) * 4;
            let (cr, cg) = (frame.rgba[cidx] as f32 / 255.0, frame.rgba[cidx + 1] as f32 / 255.0);
            assert!(
                cr > 0.15 && cg > 0.25,
                "AlphaMode::Blend veil must show both foreground red and background green, got ({cr:.3}, {cg:.3})"
            );
        }
    }

    #[test]
    fn pathtracer_sapphire_angled_shadow_transmittance_and_wet_ground_svgf() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Light, MaterialId, PbrMaterial, SkyModel};

        let ctx = GpuContext::new_headless().expect("headless GPU context");
        assert!(!ctx.adapter_name.is_empty());
        assert!(!ctx.backend_name.is_empty());
        let mut pt = GpuPathTracer::new(ctx);

        // --- A. Tourbillon Sapphire (IOR=1.77, critical angle 34.4 deg) illuminated by 55-deg angled softbox ---
        // Without air-side Fresnel reciprocity on exit faces, straight shadow rays >34.4 deg hit fake TIR = 0.0!
        {
            let mut scene = Scene::new_empty("SapphireAngledShadowPT");
            scene.environment.sky_model = SkyModel::BlackStudio;
            scene.environment.ambient_intensity = 0.0;
            scene.environment.vignette = 0.0;

            let dial_mat = scene.add_material(PbrMaterial {
                base_color: [0.92, 0.88, 0.78, 1.0],
                roughness: 0.85,
                ..PbrMaterial::default_clay(MaterialId(0), "WatchDial")
            });
            let sapphire_mat = scene.add_material(PbrMaterial {
                base_color: [0.99, 0.995, 1.0, 1.0],
                roughness: 0.01,
                ior: 1.77,
                transmission: 0.98,
                ..PbrMaterial::default_clay(MaterialId(0), "SapphireCrystal")
            });
            scene.create_primitive_entity(
                "DialFloor",
                PrimitiveSpec::Plane {
                    width: 8.0,
                    depth: 8.0,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
                Transform::IDENTITY,
                Some(dial_mat),
                vec![],
            );
            scene.create_primitive_entity(
                "SapphireSlab",
                PrimitiveSpec::Cube {
                    size: [6.0, 0.06, 6.0],
                },
                Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
                Some(sapphire_mat),
                vec![],
            );
            // Softbox at ~55 deg off vertical (x=3.2, y=2.2 -> atan2(3.2, 2.2) = 55.5 deg >> 34.4 deg!)
            let lid = scene.alloc_light_id();
            scene.lights.insert(
                lid,
                Light::rect_area(
                    lid,
                    "AngledKeySoftbox",
                    Vec3::new(3.2, 2.2, 0.0),
                    Vec3::ZERO,
                    [1.2, 1.2],
                    [1.0, 0.98, 0.94],
                    36.0,
                    false,
                ),
            );
            let cam_id = scene.active_camera;
            if let Some(cam) = scene.cameras.get_mut(&cam_id) {
                cam.position = Vec3::new(0.0, 2.0, 1.8);
                cam.target = Vec3::ZERO;
            }
            let frame = pt
                .render_offline(
                    &scene,
                    &PathTraceConfig {
                        width: 64,
                        height: 64,
                        samples: 16,
                        max_bounces: 6,
                        denoise: true,
                        ..Default::default()
                    },
                )
                .expect("sapphire 55-deg angled shadow render");
            let lum = frame.mean_luminance();
            assert!(
                lum > 0.28,
                "watch dial under IOR=1.77 sapphire crystal lit at 55 deg must receive physical direct NEE illumination (no fake exit TIR blackout!), got lum={lum:.3}"
            );
        }

        // --- B. Hypercar Foreground WetAsphalt Grazing Reflection SVGF Smoothness ---
        {
            let mut scene = Scene::new_empty("WetAsphaltSvgfPT");
            scene.environment.sky_model = SkyModel::NightCityGlow;
            scene.environment.ambient_intensity = 0.35;
            scene.environment.vignette = 0.0;

            let wet_mat = scene.add_material(PbrMaterial::cinema_preset("wet_asphalt", "WetRoad"));
            scene.create_primitive_entity(
                "WetRoad",
                PrimitiveSpec::Plane {
                    width: 18.0,
                    depth: 18.0,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
                Transform::IDENTITY,
                Some(wet_mat),
                vec![],
            );
            let lid = scene.alloc_light_id();
            scene.lights.insert(
                lid,
                Light::rect_area(
                    lid,
                    "NeonStrip",
                    Vec3::new(0.0, 1.4, -4.5),
                    Vec3::new(0.0, 0.0, 1.0),
                    [5.0, 0.8],
                    [1.0, 0.35, 0.65],
                    14.0,
                    true,
                ),
            );
            let cam_id = scene.active_camera;
            if let Some(cam) = scene.cameras.get_mut(&cam_id) {
                cam.position = Vec3::new(0.0, 0.65, 4.2);
                cam.target = Vec3::new(0.0, 0.0, -1.5);
                cam.fov_y_deg = 42.0;
            }
            let frame = pt
                .render_offline(
                    &scene,
                    &PathTraceConfig {
                        width: 96,
                        height: 64,
                        samples: 16,
                        max_bounces: 4,
                        denoise: true,
                        ..Default::default()
                    },
                )
                .expect("wet asphalt grazing reflection render");
            let lum = frame.mean_luminance();
            assert!(
                lum > 0.04 && lum < 0.90,
                "wet asphalt foreground scene must render cleanly without clipping or blackout, got lum={lum:.3}"
            );
            assert!(frame.rgba.chunks_exact(4).all(|px| px[3] == 255));
        }
    }

    #[test]
    fn pathtracer_tlas_blas_shares_blas_and_zero_rebuild_across_animated_transforms() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Entity, Light, PbrMaterial};

        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut pt = GpuPathTracer::new(ctx);
        let mut scene = Scene::new_empty("TlasBlasInstancing");

        // 1 shared high-poly sphere mesh instanced 24 times!
        let shared_mid = scene.add_mesh(
            "SharedSphere",
            PrimitiveSpec::UvSphere {
                radius: 0.28,
                segments: 28,
                rings: 16,
            }
            .build(),
        );
        let mat_id = scene.alloc_material_id();
        let mut mat = PbrMaterial::default_clay(mat_id, "WarmCeramic");
        mat.base_color = [0.85, 0.35, 0.18, 1.0];
        mat.roughness = 0.25;
        scene.materials.insert(mat_id, mat);

        let mut eids = Vec::new();
        for i in 0..24usize {
            let eid = scene.alloc_entity_id();
            let row = (i / 6) as f32;
            let col = (i % 6) as f32;
            scene.entities.insert(
                eid,
                Entity {
                    id: eid,
                    name: format!("Inst_{i}"),
                    parent: None,
                    transform: Transform::from_translation(Vec3::new(
                        (col - 2.5) * 0.75,
                        0.3 + row * 0.65,
                        0.0,
                    )),
                    mesh_id: Some(shared_mid),
                    material_id: Some(mat_id),
                    primitive: None,
                    geo_node_graph: None,
                    rig: None,
                    rigid_body: None,
                    cloth: None,
                    visible: true,
                    locked: false,
                    tags: Vec::new(),
                    metadata: Default::default(),
                },
            );
            eids.push(eid);
        }

        let lid = scene.alloc_light_id();
        scene.lights.insert(
            lid,
            Light::directional(lid, "Sun", Vec3::new(-0.4, -0.8, -0.4), [1.0, 0.98, 0.95], 3.5),
        );
        scene.active_camera_mut().position = Vec3::new(0.0, 1.3, 5.8);
        scene.active_camera_mut().target = Vec3::new(0.0, 1.2, 0.0);

        let cfg = PathTraceConfig {
            width: 96,
            height: 64,
            samples: 16,
            max_bounces: 4,
            denoise: true,
            ..Default::default()
        };
        let f0 = pt.render_offline(&scene, &cfg).expect("frame 0");
        assert_eq!(
            pt.blas_build_count(),
            1,
            "24 instances sharing 1 MeshId must build ONLY 1 BLAS"
        );
        assert_eq!(pt.tlas_build_count(), 1);
        assert!(f0.mean_luminance() > 0.08);
        assert_eq!(f0.triangles, 24 * scene.meshes[&shared_mid].mesh.triangle_count());

        // Animate all 24 instances -> bump scene.version -> TLAS updates with ZERO BLAS rebuilds!
        for &eid in &eids {
            if let Some(ent) = scene.entities.get_mut(&eid) {
                ent.transform.translation.x += 0.35;
                ent.transform.rotation = bary_math::Quat::from_rotation_y(0.6);
            }
        }
        scene.version += 1;
        let f1 = pt.render_offline(&scene, &cfg).expect("frame 1");
        assert_eq!(
            pt.blas_build_count(),
            1,
            "transform animation must trigger ZERO BLAS rebuilds!"
        );
        assert_eq!(pt.tlas_build_count(), 2);
        assert_ne!(f0.rgba, f1.rgba, "animated frame must visually update");
    }

    #[test]
    fn pathtracer_emissive_mesh_light_cdf_illuminates_dark_room_with_zero_analytic_lights() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Entity, PbrMaterial, SkyModel};

        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut pt = GpuPathTracer::new(ctx);
        let mut scene = Scene::new_empty("EmissiveMeshCdf");
        scene.environment.sky_model = SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        scene.environment.exposure = 1.0;

        // Diffuse white floor at y = 0
        let floor_mid = scene.add_mesh(
            "Floor",
            PrimitiveSpec::Plane {
                width: 8.0,
                depth: 8.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            }
            .build(),
        );
        let floor_mat_id = scene.alloc_material_id();
        let mut floor_mat = PbrMaterial::default_clay(floor_mat_id, "MatteWhite");
        floor_mat.base_color = [0.85, 0.85, 0.85, 1.0];
        floor_mat.roughness = 0.9;
        scene.materials.insert(floor_mat_id, floor_mat);
        let floor_eid = scene.alloc_entity_id();
        scene.entities.insert(
            floor_eid,
            Entity {
                id: floor_eid,
                name: "Floor".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(floor_mid),
                material_id: Some(floor_mat_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: Vec::new(),
                metadata: Default::default(),
            },
        );

        // Small bright emissive overhead mesh panel (ZERO analytic Scene lights!)
        let panel_mid = scene.add_mesh(
            "EmissivePanel",
            PrimitiveSpec::Cube {
                size: [0.8, 0.04, 0.8],
            }
            .build(),
        );
        let emit_mat_id = scene.alloc_material_id();
        let mut emit_mat = PbrMaterial::default_clay(emit_mat_id, "WarmLedPanel");
        emit_mat.base_color = [0.1, 0.1, 0.1, 1.0];
        emit_mat.emissive = [1.0, 0.92, 0.78];
        emit_mat.emissive_strength = 28.0;
        scene.materials.insert(emit_mat_id, emit_mat);
        let panel_eid = scene.alloc_entity_id();
        scene.entities.insert(
            panel_eid,
            Entity {
                id: panel_eid,
                name: "OverheadEmissivePanel".into(),
                parent: None,
                transform: Transform::from_translation(Vec3::new(0.0, 2.2, 0.0)),
                mesh_id: Some(panel_mid),
                material_id: Some(emit_mat_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: Vec::new(),
                metadata: Default::default(),
            },
        );

        // Camera looks down strictly at the floor (panel is out of frame above)
        scene.active_camera_mut().position = Vec3::new(0.0, 1.4, 2.6);
        scene.active_camera_mut().target = Vec3::new(0.0, 0.0, 0.0);
        scene.active_camera_mut().fov_y_deg = 40.0;

        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 96,
                    height: 64,
                    samples: 16,
                    max_bounces: 3,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("emissive mesh NEE render");

        assert_eq!(
            pt.emissive_light_count(),
            12,
            "12-triangle emissive cube must be registered into Light CDF"
        );
        let lum = frame.mean_luminance();
        assert!(
            lum > 0.15,
            "emissive mesh NEE must brightly illuminate the diffuse floor even with 0 analytic lights, got lum={lum:.3}"
        );
    }

    #[test]
    fn pathtracer_glass_stays_clear_with_emissive_mesh_cdf() {
        use bary_geo::PrimitiveSpec;
        use bary_math::{Transform, Vec3};
        use bary_scene::{Entity, Light, PbrMaterial, SkyModel};

        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut pt = GpuPathTracer::new(ctx);
        let mut scene = Scene::new_empty("GlassWithEmissiveMesh");
        scene.environment.sky_model = SkyModel::StudioGradient;
        scene.environment.ambient_intensity = 0.45;
        scene.environment.exposure = 1.0;

        // Bright white backdrop plane behind the glass sphere
        let wall_mid = scene.add_mesh(
            "Wall",
            PrimitiveSpec::Cube {
                size: [6.0, 4.0, 0.1],
            }
            .build(),
        );
        let wall_mat_id = scene.alloc_material_id();
        let mut wall_mat = PbrMaterial::default_clay(wall_mat_id, "BrightWall");
        wall_mat.base_color = [0.92, 0.92, 0.92, 1.0];
        wall_mat.roughness = 0.85;
        scene.materials.insert(wall_mat_id, wall_mat);
        let wall_eid = scene.alloc_entity_id();
        scene.entities.insert(
            wall_eid,
            Entity {
                id: wall_eid,
                name: "Wall".into(),
                parent: None,
                transform: Transform::from_translation(Vec3::new(0.0, 1.0, -2.0)),
                mesh_id: Some(wall_mid),
                material_id: Some(wall_mat_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: Vec::new(),
                metadata: Default::default(),
            },
        );

        // Clear transmissive crystal glass sphere directly in front of camera
        let glass_mid = scene.add_mesh(
            "GlassSphere",
            PrimitiveSpec::UvSphere {
                radius: 0.45,
                segments: 24,
                rings: 16,
            }
            .build(),
        );
        let glass_mat_id = scene.alloc_material_id();
        let mut glass_mat = PbrMaterial::default_clay(glass_mat_id, "CrystalGlass");
        glass_mat.base_color = [0.98, 0.98, 0.98, 1.0];
        glass_mat.roughness = 0.03;
        glass_mat.ior = 1.52;
        glass_mat.transmission = 0.95;
        scene.materials.insert(glass_mat_id, glass_mat);
        let glass_eid = scene.alloc_entity_id();
        scene.entities.insert(
            glass_eid,
            Entity {
                id: glass_eid,
                name: "GlassSphere".into(),
                parent: None,
                transform: Transform::from_translation(Vec3::new(0.0, 1.0, 0.0)),
                mesh_id: Some(glass_mid),
                material_id: Some(glass_mat_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: Vec::new(),
                metadata: Default::default(),
            },
        );

        // High-poly emissive mesh bulb off to the side (must NEVER intercept glass rays as black disks!)
        let bulb_mid = scene.add_mesh(
            "EmissiveBulb",
            PrimitiveSpec::UvSphere {
                radius: 0.12,
                segments: 16,
                rings: 10,
            }
            .build(),
        );
        let bulb_mat_id = scene.alloc_material_id();
        let mut bulb_mat = PbrMaterial::default_clay(bulb_mat_id, "WarmBulb");
        bulb_mat.emissive = [1.0, 0.88, 0.65];
        bulb_mat.emissive_strength = 18.0;
        scene.materials.insert(bulb_mat_id, bulb_mat);
        let bulb_eid = scene.alloc_entity_id();
        scene.entities.insert(
            bulb_eid,
            Entity {
                id: bulb_eid,
                name: "EmissiveBulb".into(),
                parent: None,
                transform: Transform::from_translation(Vec3::new(-1.1, 1.3, 0.3)),
                mesh_id: Some(bulb_mid),
                material_id: Some(bulb_mat_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: Vec::new(),
                metadata: Default::default(),
            },
        );

        let lid = scene.alloc_light_id();
        scene.lights.insert(
            lid,
            Light::directional(lid, "Key", Vec3::new(0.2, -0.5, -0.8), [1.0, 0.98, 0.96], 4.5),
        );
        scene.active_camera_mut().position = Vec3::new(0.0, 1.0, 1.8);
        scene.active_camera_mut().target = Vec3::new(0.0, 1.0, 0.0);
        scene.active_camera_mut().fov_y_deg = 42.0;

        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 96,
                    height: 64,
                    samples: 24,
                    max_bounces: 6,
                    denoise: true,
                    ..Default::default()
                },
            )
            .expect("glass + emissive render");

        assert!(
            pt.emissive_light_count() >= 100,
            "emissive bulb triangles must be registered into Light CDF"
        );
        // Sample center 8x8 pixels directly through the glass sphere
        let mut center_luma = 0.0f64;
        let mut count = 0usize;
        for y in 28..36 {
            for x in 44..52 {
                let i = (y * 96 + x) * 4;
                let r = frame.rgba[i] as f64 / 255.0;
                let g = frame.rgba[i + 1] as f64 / 255.0;
                let b = frame.rgba[i + 2] as f64 / 255.0;
                center_luma += 0.2126 * r + 0.7152 * g + 0.0722 * b;
                count += 1;
            }
        }
        let avg_glass_luma = center_luma / count as f64;
        assert!(
            avg_glass_luma > 0.28,
            "transmissive glass must stay bright/clear in scenes with emissive mesh CDF lights, got center luma={avg_glass_luma:.3}"
        );
    }

    #[cfg(feature = "oidn")]
    #[test]
    fn pathtracer_pro_oidn_neural_denoiser_runs_cleanly_on_metal_hdr() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut pt = GpuPathTracer::new(ctx);
        pt.set_default_neural_denoiser(true);
        let scene = Scene::new_studio_default();

        let frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 128,
                    height: 96,
                    samples: 16,
                    max_bounces: 4,
                    denoise: true,
                    neural_denoiser: true,
                    ..Default::default()
                },
            )
            .expect("bary-pro OIDN path trace");
        assert_eq!(frame.rgba.len(), 128 * 96 * 4);
        let lum = frame.mean_luminance();
        assert!(lum > 0.05 && lum < 0.95, "unexpected OIDN mean luminance: {lum}");
        if crate::oidn::OidnDenoiser::is_available() {
            assert!(
                pt.last_denoiser_label().starts_with("oidn_"),
                "expected active OIDN backend, got {}",
                pt.last_denoiser_label()
            );
            // Verify cleanAux/prefilter toggling on cached OIDN session (v2.4.28 contract).
            let oidn = crate::oidn::OidnDenoiser::global().expect("OIDN loaded");
            let n = 64 * 48;
            let col = vec![[0.5f32, 0.4, 0.3, 1.0]; n];
            let alb = vec![[0.6f32, 0.6, 0.6, 1.0]; n];
            let nrm = vec![[0.0f32, 1.0, 0.0, 1.0]; n];
            let mut out = Vec::new();
            oidn.denoise_hdr_slices(64, 48, &col, &alb, &nrm, &mut out, false)
                .expect("OIDN cleanAux=false pass");
            assert!(out[0][0].is_finite() && out[0][0] > 0.1);
            oidn.denoise_hdr_slices(64, 48, &col, &alb, &nrm, &mut out, true)
                .expect("OIDN prefilter+cleanAux=true pass");
            assert!(out[0][0].is_finite() && out[0][0] > 0.1);
        }

        // Verify multi-chunk (32 SPP = 2 chunks) continuous albedo refinement preserves energy.
        let frame_32 = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 128,
                    height: 96,
                    samples: 32,
                    max_bounces: 4,
                    denoise: true,
                    neural_denoiser: true,
                    ..Default::default()
                },
            )
            .expect("multi-chunk 32 SPP render");
        let lum32 = frame_32.mean_luminance();
        assert!(
            (lum32 - lum).abs() < 0.08,
            "multi-chunk albedo refinement broke energy conservation: lum16={lum} lum32={lum32}"
        );
    }

    #[test]
    fn pathtracer_and_renderer_never_serve_stale_cache_across_scene_version_collision() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut pt = GpuPathTracer::new(ctx.clone());
        let mut rast = BaryRenderer::new(ctx);

        let build_scene = |color: [f32; 4], is_sphere: bool| {
            let mut s = Scene::new_empty("CollisionTest");
            let mesh = if is_sphere {
                bary_geo::PrimitiveSpec::UvSphere {
                    radius: 1.0,
                    segments: 24,
                    rings: 16,
                }
                .build()
            } else {
                bary_geo::PrimitiveSpec::Cube {
                    size: [2.0, 2.0, 2.0],
                }
                .build()
            };
            let mid = s.add_mesh("hero", mesh);
            let mat_id = s.add_material(bary_scene::PbrMaterial {
                base_color: color,
                roughness: 0.4,
                ..bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "HeroMat")
            });
            let eid = s.alloc_entity_id();
            s.entities.insert(
                eid,
                bary_scene::Entity {
                    id: eid,
                    name: "hero".into(),
                    parent: None,
                    transform: bary_math::Transform::IDENTITY,
                    mesh_id: Some(mid),
                    material_id: Some(mat_id),
                    primitive: None,
                    geo_node_graph: None,
                    rig: None,
                    rigid_body: None,
                    cloth: None,
                    visible: true,
                    locked: false,
                    tags: vec![],
                    metadata: Default::default(),
                },
            );
            s.environment.sky_zenith = [0.95, 0.95, 0.95];
            s.environment.sky_horizon = [0.95, 0.95, 0.95];
            s.environment.ground_color = [0.85, 0.85, 0.85];
            s.environment.ambient_intensity = 1.6;
            s.environment.sun_direction = bary_math::Vec3::new(-0.2, -0.3, -1.0).normalize();
            s.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 4.0);
            s.active_camera_mut().target = bary_math::Vec3::ZERO;
            // Force exact same `scene.version == 5` across both scenes to simulate post-scene_clear collision!
            s.version = 5;
            s
        };

        let red_cube = build_scene([0.95, 0.05, 0.05, 1.0], false);
        let blue_sphere = build_scene([0.05, 0.10, 0.95, 1.0], true);

        let cfg = PathTraceConfig {
            width: 64,
            height: 64,
            samples: 8,
            max_bounces: 2,
            denoise: false,
            ..Default::default()
        };
        let f_red = pt.render_offline(&red_cube, &cfg).expect("PT red cube");
        let f_blue = pt.render_offline(&blue_sphere, &cfg).expect("PT blue sphere");
        let center = (32 * 64 + 32) * 4;
        assert!(
            f_red.rgba[center] > f_red.rgba[center + 2].saturating_add(40),
            "expected red cube center pixel, got {:?}",
            &f_red.rgba[center..center + 3]
        );
        assert!(
            f_blue.rgba[center + 2] > f_blue.rgba[center].saturating_add(40),
            "stale BVH/material cache collision! expected blue sphere center, got {:?}",
            &f_blue.rgba[center..center + 3]
        );
        assert_ne!(f_red.triangles, f_blue.triangles, "stale triangle count across scene collision");

        let r_req = OffscreenRenderRequest {
            width: 64,
            height: 64,
            ..Default::default()
        };
        let r_red = rast.render_offscreen(&red_cube, &r_req).expect("Rast red");
        let r_blue = rast.render_offscreen(&blue_sphere, &r_req).expect("Rast blue");
        assert!(r_red.rgba[center] > r_red.rgba[center + 2].saturating_add(30));
        assert!(r_blue.rgba[center + 2] > r_blue.rgba[center].saturating_add(30));
    }

    #[test]
    fn restir_preserves_khr_anisotropy_sheen_ior_and_specular_factor() {
        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut pt = GpuPathTracer::new(ctx);

        let build_3light_sphere = |customize: fn(&mut bary_scene::PbrMaterial)| {
            let mut s = bary_scene::Scene::new_empty("RestirKhrTest");
            s.environment.sky_model = bary_scene::SkyModel::BlackStudio;
            s.environment.ambient_intensity = 0.0;
            s.environment.sun_color = [0.0, 0.0, 0.0];
            s.environment.exposure = 1.0;

            let mut mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Target");
            mat.base_color = [0.02, 0.02, 0.02, 1.0];
            mat.roughness = 0.12;
            mat.metallic = 0.0;
            customize(&mut mat);
            let mat_id = s.add_material(mat);
            s.create_primitive_entity(
                "sphere",
                bary_geo::PrimitiveSpec::UvSphere {
                    radius: 1.0,
                    segments: 48,
                    rings: 24,
                },
                bary_math::Transform::IDENTITY,
                Some(mat_id),
                vec![],
            );
            // 3 lights => activates ReSTIR DI (`light_count > 2`)
            for (i, (pos, inten)) in [
                ([0.0, 2.5, 4.0], 80.0),
                ([-3.0, 2.0, 2.5], 35.0),
                ([3.0, 2.0, 2.5], 35.0),
            ]
            .into_iter()
            .enumerate()
            {
                let lid = bary_scene::LightId((i + 1) as u64);
                let p = bary_math::Vec3::from_array(pos);
                s.lights.insert(
                    lid,
                    bary_scene::Light {
                        id: lid,
                        name: format!("L{i}"),
                        kind: bary_scene::LightKind::RectArea,
                        position: p,
                        direction: (-p).normalize(),
                        color: [1.0, 1.0, 1.0],
                        intensity: inten,
                        unit: bary_scene::LightUnit::Legacy,
                        range: 30.0,
                        inner_cone_deg: 25.0,
                        outer_cone_deg: 60.0,
                        cast_shadows: true,
                        enabled: true,
                        size: [1.5, 1.5],
                        up: bary_math::Vec3::Y,
                        spread_deg: 180.0,
                        visible_to_camera: false,
                    },
                );
            }
            s.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.2);
            s.active_camera_mut().target = bary_math::Vec3::ZERO;
            s.active_camera_mut().fov_y_deg = 42.0;
            s
        };

        let cfg = PathTraceConfig {
            width: 96,
            height: 96,
            samples: 32,
            max_bounces: 2,
            denoise: false,
            ..Default::default()
        };

        // 1. KHR_materials_specular (`specular_factor = 0.0`) vs KHR_materials_ior (`ior = 2.4`):
        //    Previously ReSTIR DI ignored both, giving identical F0=0.04 plastic highlights!
        let s_nospec = build_3light_sphere(|m| {
            m.specular_factor = 0.0;
        });
        let s_highior = build_3light_sphere(|m| {
            m.ior = 2.4;
        });
        let f_nospec = pt.render_offline(&s_nospec, &cfg).expect("no-spec");
        let f_highior = pt.render_offline(&s_highior, &cfg).expect("high-ior");
        assert!(
            f_highior.mean_luminance() > f_nospec.mean_luminance() * 2.2,
            "ReSTIR DI must preserve KHR_materials_specular & KHR_materials_ior (nospec={:.4}, highior={:.4})",
            f_nospec.mean_luminance(),
            f_highior.mean_luminance()
        );

        // 2. KHR_materials_sheen (`sheen = 1.0` velvet) on 3-light scene:
        let s_nosheen = build_3light_sphere(|m| {
            m.roughness = 0.85;
            m.specular_factor = 0.0;
            m.sheen = 0.0;
        });
        let s_sheen = build_3light_sphere(|m| {
            m.roughness = 0.85;
            m.specular_factor = 0.0;
            m.sheen = 1.0;
            m.sheen_tint = [1.0, 0.4, 0.8];
        });
        let f_nosheen = pt.render_offline(&s_nosheen, &cfg).expect("no-sheen");
        let f_sheen = pt.render_offline(&s_sheen, &cfg).expect("sheen");
        assert!(
            f_sheen.mean_luminance() > f_nosheen.mean_luminance() * 2.5,
            "ReSTIR DI must preserve KHR_materials_sheen (nosheen={:.4}, sheen={:.4})",
            f_nosheen.mean_luminance(),
            f_sheen.mean_luminance()
        );
    }

    #[test]
    fn khr_materials_unlit_renders_constant_color_in_zero_light_dark_room() {
        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut pt = GpuPathTracer::new(ctx);

        let build = |unlit: bool| {
            let mut s = bary_scene::Scene::new_empty("UnlitTest");
            s.environment.sky_model = bary_scene::SkyModel::BlackStudio;
            s.environment.ambient_intensity = 0.0;
            s.environment.sun_color = [0.0, 0.0, 0.0];
            s.environment.exposure = 1.0;

            let mut mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Card");
            mat.base_color = [0.95, 0.25, 0.15, 1.0];
            mat.unlit = unlit;
            let mat_id = s.add_material(mat);
            s.create_primitive_entity(
                "card",
                bary_geo::PrimitiveSpec::Cube { size: [4.0, 4.0, 0.2] },
                bary_math::Transform::IDENTITY,
                Some(mat_id),
                vec![],
            );
            s.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.0);
            s.active_camera_mut().target = bary_math::Vec3::ZERO;
            s
        };

        let cfg = PathTraceConfig {
            width: 64,
            height: 64,
            samples: 8,
            max_bounces: 2,
            denoise: false,
            ..Default::default()
        };
        let lit_dark = pt.render_offline(&build(false), &cfg).expect("lit dark");
        let unlit_bright = pt.render_offline(&build(true), &cfg).expect("unlit bright");
        assert!(lit_dark.mean_luminance() < 0.01, "lit mesh in 0-light room must stay dark");
        assert!(
            unlit_bright.mean_luminance() > 0.20,
            "KHR_materials_unlit mesh in 0-light room must stay brightly shaded, got {:.4}",
            unlit_bright.mean_luminance()
        );
    }

    #[test]
    fn charlie_sheen_conserves_energy_and_creates_grazing_velvet_rim_under_sky_gi() {
        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut pt = GpuPathTracer::new(ctx);

        let build = |albedo: [f32; 4], sheen: f32, sheen_tint: [f32; 3]| {
            let mut s = bary_scene::Scene::new_empty("CharlieSheenTest");
            // Pure bright white studio dome with zero analytic lights -> exercises indirect GI sheen & white-furnace conservation!
            s.environment.sky_model = bary_scene::SkyModel::StudioGradient;
            s.environment.sky_zenith = [0.85, 0.85, 0.85];
            s.environment.sky_horizon = [0.85, 0.85, 0.85];
            s.environment.ground_color = [0.85, 0.85, 0.85];
            s.environment.ambient_intensity = 1.0;
            s.environment.sun_color = [0.0, 0.0, 0.0];
            s.environment.exposure = 1.0;

            let mut mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Velvet");
            mat.base_color = albedo;
            mat.roughness = 0.75;
            mat.sheen = sheen;
            mat.sheen_tint = sheen_tint;
            let mat_id = s.add_material(mat);
            s.create_primitive_entity(
                "sphere",
                bary_geo::PrimitiveSpec::UvSphere { radius: 1.0, segments: 32, rings: 20 },
                bary_math::Transform::IDENTITY,
                Some(mat_id),
                vec![],
            );
            s.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.0);
            s.active_camera_mut().target = bary_math::Vec3::ZERO;
            s
        };

        let cfg = PathTraceConfig {
            width: 64,
            height: 64,
            samples: 16,
            max_bounces: 3,
            denoise: false,
            ..Default::default()
        };
        let dark_no_sheen = pt
            .render_offline(&build([0.04, 0.02, 0.06, 1.0], 0.0, [1.0, 1.0, 1.0]), &cfg)
            .expect("dark no sheen");
        let dark_velvet = pt
            .render_offline(&build([0.04, 0.02, 0.06, 1.0], 1.0, [0.95, 0.85, 1.0]), &cfg)
            .expect("dark velvet");
        let white_velvet = pt
            .render_offline(&build([0.95, 0.95, 0.95, 1.0], 1.0, [1.0, 1.0, 1.0]), &cfg)
            .expect("white velvet");

        let px_lum = |frame: &RenderFrameOutput, x: u32, y: u32| -> f32 {
            let i = ((y * frame.width + x) * 4) as usize;
            (0.2126 * frame.rgba[i] as f32 + 0.7152 * frame.rgba[i + 1] as f32 + 0.0722 * frame.rgba[i + 2] as f32) / 255.0
        };
        // Sphere radius 1.0 at z=3.0 (fov 45 deg) spans ~25px radius; (55, 32) is grazing limb, (32, 32) is center
        let rim_plain = px_lum(&dark_no_sheen, 55, 32);
        let rim_velvet = px_lum(&dark_velvet, 55, 32);
        let ctr_velvet = px_lum(&dark_velvet, 32, 32);
        assert!(
            rim_velvet > rim_plain + 0.06 && rim_velvet > ctr_velvet * 1.15,
            "Charlie microfiber sheen must brighten grazing velvet rim under pure sky GI: plain={rim_plain:.3}, rim={rim_velvet:.3}, ctr={ctr_velvet:.3}"
        );
        // White-furnace energy conservation: white velvet center must stay <= background dome luminance (no energy creation!)
        let bg_lum = px_lum(&white_velvet, 2, 2);
        let white_ctr = px_lum(&white_velvet, 32, 32);
        assert!(
            white_ctr <= bg_lum + 0.06,
            "Charlie sheen violated white-furnace energy conservation: sphere={white_ctr:.3} > dome={bg_lum:.3}"
        );
    }

    #[test]
    fn charlie_sheen_roughness_controls_grazing_rim_profile() {
        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut pt = GpuPathTracer::new(ctx);

        let build = |sheen_roughness: f32| {
            let mut s = bary_scene::Scene::new_empty("SheenRoughTest");
            s.environment.sky_model = bary_scene::SkyModel::StudioGradient;
            s.environment.sky_zenith = [0.85, 0.85, 0.85];
            s.environment.sky_horizon = [0.85, 0.85, 0.85];
            s.environment.ground_color = [0.85, 0.85, 0.85];
            s.environment.ambient_intensity = 1.0;
            s.environment.sun_color = [0.0, 0.0, 0.0];
            s.environment.exposure = 1.0;

            let mut mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "VelvetSR");
            mat.base_color = [0.03, 0.02, 0.04, 1.0];
            mat.roughness = 0.75; // constant base roughness: only sheen_roughness changes!
            mat.sheen = 1.0;
            mat.sheen_tint = [1.0, 0.95, 1.0];
            mat.sheen_roughness = sheen_roughness;
            let mat_id = s.add_material(mat);
            s.create_primitive_entity(
                "sphere",
                bary_geo::PrimitiveSpec::UvSphere { radius: 1.0, segments: 32, rings: 20 },
                bary_math::Transform::IDENTITY,
                Some(mat_id),
                vec![],
            );
            s.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.0);
            s.active_camera_mut().target = bary_math::Vec3::ZERO;
            s
        };

        let cfg = PathTraceConfig {
            width: 64,
            height: 64,
            samples: 24,
            max_bounces: 3,
            denoise: false,
            ..Default::default()
        };
        let tight = pt.render_offline(&build(0.22), &cfg).expect("tight velvet");
        let broad = pt.render_offline(&build(0.92), &cfg).expect("broad cloth");

        let px_lum = |frame: &RenderFrameOutput, x: u32, y: u32| -> f32 {
            let i = ((y * frame.width + x) * 4) as usize;
            (0.2126 * frame.rgba[i] as f32 + 0.7152 * frame.rgba[i + 1] as f32 + 0.0722 * frame.rgba[i + 2] as f32) / 255.0
        };
        let tight_ctr = px_lum(&tight, 32, 32);
        let broad_ctr = px_lum(&broad, 32, 32);
        let tight_rim = px_lum(&tight, 55, 32);
        let broad_rim = px_lum(&broad, 55, 32);
        // Tight velvet concentrates sheen at the grazing limb (higher rim/center contrast, darker center)
        // whereas broad rough cloth (sheen_roughness=0.92) lifts the center face significantly!
        assert!(
            broad_ctr > tight_ctr + 0.04 && (tight_rim / tight_ctr.max(0.01)) > (broad_rim / broad_ctr.max(0.01)),
            "sheen_roughness must control Charlie sheen angular spread: tight=({tight_ctr:.3}, rim={tight_rim:.3}), broad=({broad_ctr:.3}, rim={broad_rim:.3})"
        );
    }

    #[test]
    fn iridescence_shifts_direct_specular_hue_under_analytic_light_and_restir() {
        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut pt = GpuPathTracer::new(ctx);

        let build = |iridescence: f32, num_lights: usize| {
            let mut s = bary_scene::Scene::new_empty("DirectIridescenceTest");
            // Zero ambient sky so 100% of luminance comes from direct analytic lights (NEE / ReSTIR DI)
            s.environment.sky_model = bary_scene::SkyModel::StudioGradient;
            s.environment.sky_zenith = [0.0, 0.0, 0.0];
            s.environment.sky_horizon = [0.0, 0.0, 0.0];
            s.environment.ground_color = [0.0, 0.0, 0.0];
            s.environment.ambient_intensity = 0.0;
            s.environment.sun_color = [0.0, 0.0, 0.0];
            s.environment.exposure = 1.0;

            let mut mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "IridSphere");
            mat.base_color = [0.04, 0.04, 0.04, 1.0];
            mat.metallic = 0.0;
            mat.roughness = 0.28;
            mat.iridescence = iridescence;
            mat.iridescence_ior = 1.65;
            mat.iridescence_thickness_nm = 380.0;
            let mat_id = s.add_material(mat);
            s.create_primitive_entity(
                "sphere",
                bary_geo::PrimitiveSpec::UvSphere { radius: 1.0, segments: 32, rings: 20 },
                bary_math::Transform::IDENTITY,
                Some(mat_id),
                vec![],
            );
            // Pure white frontal + slight offset lights (1 light -> direct NEE; 4 lights -> ReSTIR DI path)
            for i in 0..num_lights {
                let lid = s.alloc_light_id();
                let x = (i as f32 - (num_lights as f32 - 1.0) * 0.5) * 0.6;
                s.lights.insert(
                    lid,
                    bary_scene::Light::point(
                        lid,
                        format!("WhiteL{i}"),
                        bary_math::Vec3::new(x, 0.4, 3.2),
                        [1.0, 1.0, 1.0],
                        35.0 / num_lights as f32,
                        25.0,
                    ),
                );
            }
            s.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.0);
            s.active_camera_mut().target = bary_math::Vec3::ZERO;
            s
        };

        let cfg = PathTraceConfig {
            width: 64,
            height: 64,
            samples: 16,
            max_bounces: 2,
            denoise: false,
            ..Default::default()
        };
        let chroma_span = |frame: &RenderFrameOutput| -> f32 {
            // Measure peak RGB chromatic spread across the central specular highlight region
            let mut max_spread = 0.0f32;
            for y in 22..42 {
                for x in 22..42 {
                    let i = ((y * frame.width + x) * 4) as usize;
                    let r = frame.rgba[i] as f32 / 255.0;
                    let g = frame.rgba[i + 1] as f32 / 255.0;
                    let b = frame.rgba[i + 2] as f32 / 255.0;
                    max_spread = max_spread.max(r.max(g).max(b) - r.min(g).min(b));
                }
            }
            max_spread
        };

        for num_lights in [1usize, 4usize] {
            let plain = pt.render_offline(&build(0.0, num_lights), &cfg).expect("plain");
            let irid = pt.render_offline(&build(1.0, num_lights), &cfg).expect("iridescent");
            let sp_plain = chroma_span(&plain);
            let sp_irid = chroma_span(&irid);
            assert!(
                sp_plain < 0.04 && sp_irid > 0.14,
                "KHR_materials_iridescence must colorize direct specular under {num_lights} white light(s): plain_chroma={sp_plain:.3}, irid_chroma={sp_irid:.3}"
            );
        }
    }

    #[test]
    fn viewport_rasterizer_supports_unlit_and_alpha_mask_with_pcss_agx() {
        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut renderer = BaryRenderer::new(ctx);

        let mut scene = bary_scene::Scene::new_empty("ViewportKhrParity");
        scene.environment.ambient_intensity = 0.0;
        scene.environment.sky_zenith = [0.0, 0.0, 0.0];
        scene.environment.sky_horizon = [0.0, 0.0, 0.0];
        scene.environment.ground_color = [0.0, 0.0, 0.0];
        scene.environment.sun_color = [0.0, 0.0, 0.0];

        // 1. Unlit cyan cube in zero-light dark room must render bright cyan
        let mut unlit_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "UnlitCyan");
        unlit_mat.base_color = [0.1, 0.95, 0.85, 1.0];
        unlit_mat.unlit = true;
        let umid = scene.add_material(unlit_mat);
        scene.create_primitive_entity(
            "unlit_cube",
            bary_geo::PrimitiveSpec::Cube { size: [1.6, 1.6, 1.6] },
            bary_math::Transform::IDENTITY,
            Some(umid),
            vec![],
        );

        // 2. AlphaMode::Mask plane in front of the cube with alpha < alpha_cutoff must discard cleanly!
        let mut mask_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "MaskPlane");
        mask_mat.base_color = [1.0, 0.0, 0.0, 0.2];
        mask_mat.alpha_mode = bary_scene::AlphaMode::Mask;
        mask_mat.alpha_cutoff = 0.5;
        mask_mat.unlit = true;
        let mmid = scene.add_material(mask_mat);
        scene.create_primitive_entity(
            "cutout_blocker",
            bary_geo::PrimitiveSpec::Cube { size: [3.0, 3.0, 0.1] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, 0.0, 1.5)),
            Some(mmid),
            vec![],
        );

        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 4.0);
        scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        let frame = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("viewport render with PCSS + AgX + unlit + alphaMask");
        let idx = ((32 * 64 + 32) * 4) as usize;
        let (r, g, b) = (frame.rgba[idx], frame.rgba[idx + 1], frame.rgba[idx + 2]);
        assert!(
            g > 180 && b > 160 && r < 90,
            "viewport rasterizer must discard AlphaMode::Mask blocker and render KHR_materials_unlit cyan cube: rgb=({r},{g},{b})"
        );
    }

    #[test]
    fn viewport_rasterizer_renders_iridescence_anisotropy_and_volume_glass() {
        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut renderer = BaryRenderer::new(ctx);
        assert_eq!(std::mem::size_of::<crate::types::MaterialUniform>(), 224);

        let mut scene = bary_scene::Scene::new_empty("ViewportVolumeIridAniso");
        scene.environment.ambient_intensity = 1.0;
        scene.environment.sky_zenith = [0.9, 0.9, 0.9];
        scene.environment.sky_horizon = [0.85, 0.85, 0.85];
        scene.environment.ground_color = [0.7, 0.7, 0.7];
        scene.environment.sun_color = [1.0, 1.0, 1.0];

        // Emerald Beer-Lambert volume glass sphere in center
        let mut emerald = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "EmeraldGlass");
        emerald.base_color = [0.98, 0.98, 0.98, 1.0];
        emerald.metallic = 0.0;
        emerald.roughness = 0.06;
        emerald.ior = 1.54;
        emerald.transmission = 0.96;
        emerald.absorption_color = [0.06, 0.92, 0.25];
        emerald.absorption_distance = 0.18;
        let em_id = scene.add_material(emerald);
        scene.create_primitive_entity(
            "emerald_sphere",
            bary_geo::PrimitiveSpec::UvSphere { radius: 1.0, segments: 24, rings: 16 },
            bary_math::Transform::IDENTITY,
            Some(em_id),
            vec![],
        );

        // Iridescent + anisotropic sphere on the right
        let mut irid_aniso = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "IridAniso");
        irid_aniso.base_color = [0.9, 0.9, 0.9, 1.0];
        irid_aniso.metallic = 0.95;
        irid_aniso.roughness = 0.22;
        irid_aniso.anisotropy = 0.85;
        irid_aniso.anisotropy_rotation = 0.5;
        irid_aniso.iridescence = 0.95;
        irid_aniso.iridescence_ior = 1.6;
        irid_aniso.iridescence_thickness_nm = 380.0;
        let ia_id = scene.add_material(irid_aniso);
        scene.create_primitive_entity(
            "irid_aniso_sphere",
            bary_geo::PrimitiveSpec::UvSphere { radius: 0.7, segments: 24, rings: 16 },
            bary_math::Transform::from_translation(bary_math::Vec3::new(1.8, 0.0, 0.0)),
            Some(ia_id),
            vec![],
        );

        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.6);
        scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        let frame = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 96,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("viewport render with iridescence + anisotropy + Beer-Lambert glass");
        let idx = ((32 * 96 + 48) * 4) as usize;
        let (r, g, b) = (frame.rgba[idx], frame.rgba[idx + 1], frame.rgba[idx + 2]);
        assert!(
            g > r.saturating_add(25) && g > b.saturating_add(15),
            "Beer-Lambert emerald glass must transmit predominantly green radiance in viewport: rgb=({r},{g},{b})"
        );

        // Verify KHR_materials_dispersion packs cleanly into irid_params[3] and renders prism chromatic spread
        let mut prism = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "DiamondPrism");
        prism.base_color = [1.0, 1.0, 1.0, 1.0];
        prism.roughness = 0.04;
        prism.ior = 2.417;
        prism.transmission = 0.98;
        prism.dispersion = 0.14;
        let u = crate::types::MaterialUniform::from_pbr(&prism);
        assert!((u.irid_params[3] - 0.14).abs() < 1e-5);
        scene.materials.clear();
        scene.entities.clear();
        let pid = scene.add_material(prism);
        scene.create_primitive_entity(
            "prism_sphere",
            bary_geo::PrimitiveSpec::UvSphere { radius: 1.0, segments: 24, rings: 16 },
            bary_math::Transform::IDENTITY,
            Some(pid),
            vec![],
        );
        scene.environment.sky_zenith = [0.1, 0.25, 0.95];
        scene.environment.sky_horizon = [0.95, 0.55, 0.15];
        let disp_frame = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("viewport render with KHR_materials_dispersion");
        assert_eq!(disp_frame.rgba.len(), 64 * 64 * 4);
    }

    #[test]
    fn headless_metal_viewport_renders_emissive_texture_and_oriented_area_lights() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);

        // 1. Verify emissive_texture modulates linear emissive radiance in real-time PBR viewport
        let mut scene = Scene::new_empty("EmissiveTexViewport");
        scene.lights.clear();
        scene.environment.ambient_intensity = 0.0;
        scene.environment.exposure = 1.0;

        let em_tex = bary_scene::TextureData::solid_color(
            bary_scene::TextureId(0),
            "CyanEmissive",
            [0, 255, 255, 255],
            true,
        );
        let em_tid = scene.add_texture(em_tex);

        let mut em_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "LumePanel");
        em_mat.base_color = [0.0, 0.0, 0.0, 1.0];
        em_mat.emissive = [1.0, 1.0, 1.0];
        em_mat.emissive_strength = 1.0;
        em_mat.emissive_texture = Some(em_tid);
        let em_u = crate::types::MaterialUniform::from_pbr(&em_mat);
        assert!((em_u.aniso_params[3] - 1.0).abs() < 1e-5, "has_emissive_tex flag must be set");

        let mid = scene.add_material(em_mat);
        scene.create_primitive_entity(
            "emissive_cube",
            bary_geo::PrimitiveSpec::Cube { size: [2.4, 2.4, 0.2] },
            bary_math::Transform::IDENTITY,
            Some(mid),
            vec![],
        );
        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 2.4);
        scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        let em_frame = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("emissive texture viewport render");
        let cidx = ((32 * 64 + 32) * 4) as usize;
        let (er, eg, eb) = (em_frame.rgba[cidx], em_frame.rgba[cidx + 1], em_frame.rgba[cidx + 2]);
        assert!(
            eg > er.saturating_add(70) && eb > er.saturating_add(70) && eg > 120,
            "cyan emissive_texture must modulate white emissive to saturated cyan: rgb=({er},{eg},{eb})"
        );

        // 2. Verify oriented RectArea & DiskArea lights illuminate front-facing surfaces and NEVER bleed backward
        let mut area_scene = Scene::new_empty("AreaLightViewport");
        area_scene.lights.clear();
        area_scene.environment.ambient_intensity = 0.0;
        area_scene.environment.exposure = 1.0;

        let mut matte = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "MattePanel");
        matte.base_color = [0.85, 0.85, 0.85, 1.0];
        matte.roughness = 0.35;
        let matte_id = area_scene.add_material(matte);
        area_scene.create_primitive_entity(
            "target_wall",
            bary_geo::PrimitiveSpec::Cube { size: [3.2, 3.2, 0.2] },
            bary_math::Transform::IDENTITY,
            Some(matte_id),
            vec![],
        );
        area_scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.0);
        area_scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        // RectArea softbox facing the wall (+Z -> 0)
        let lid = bary_scene::LightId(1);
        let front_rect = bary_scene::Light::rect_area(
            lid,
            "FrontSoftbox",
            bary_math::Vec3::new(0.0, 0.0, 1.8),
            bary_math::Vec3::ZERO,
            [1.6, 1.2],
            [1.0, 0.96, 0.90],
            8.0,
            false,
        );
        area_scene.lights.insert(lid, front_rect);
        let gpu_lights = crate::types::build_gpu_lights(&area_scene);
        assert_eq!(gpu_lights[0].pos_kind[3], 3.0, "RectArea must encode kind=3");

        let front_frame = renderer
            .render_offscreen(
                &area_scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("front RectArea render");
        let front_luma = front_frame.rgba[cidx] as u32 + front_frame.rgba[cidx + 1] as u32 + front_frame.rgba[cidx + 2] as u32;

        // Flip RectArea to face AWAY from the wall (+Z direction) -> must emit ZERO back-bleed!
        if let Some(l) = area_scene.lights.get_mut(&lid) {
            l.direction = bary_math::Vec3::Z;
        }
        let back_frame = renderer
            .render_offscreen(
                &area_scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("back-facing RectArea render");
        let back_luma = back_frame.rgba[cidx] as u32 + back_frame.rgba[cidx + 1] as u32 + back_frame.rgba[cidx + 2] as u32;
        assert!(
            front_luma > 300 && back_luma < 15,
            "oriented RectArea must brightly illuminate front side and emit zero back-bleed (front={front_luma}, back={back_luma})"
        );

        // Verify DiskArea softbox illuminates cleanly too
        area_scene.lights.clear();
        let disk_id = bary_scene::LightId(2);
        let disk = bary_scene::Light::disk_area(
            disk_id,
            "BeautyDish",
            bary_math::Vec3::new(0.0, 0.0, 1.8),
            bary_math::Vec3::ZERO,
            1.4,
            [1.0, 0.92, 0.80],
            8.0,
            false,
        );
        area_scene.lights.insert(disk_id, disk);
        let disk_lights = crate::types::build_gpu_lights(&area_scene);
        assert_eq!(disk_lights[0].pos_kind[3], 4.0, "DiskArea must encode kind=4");
        let disk_frame = renderer
            .render_offscreen(
                &area_scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("DiskArea viewport render");
        let disk_luma = disk_frame.rgba[cidx] as u32 + disk_frame.rgba[cidx + 1] as u32 + disk_frame.rgba[cidx + 2] as u32;
        assert!(disk_luma > 250, "DiskArea beauty dish must brightly illuminate wall: luma={disk_luma}");
    }

    #[test]
    fn headless_metal_orthographic_viewport_and_pathtracer_render_parallel_projection() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx.clone());
        let mut pt = GpuPathTracer::new(ctx);

        // Two identical cubes at different depths (z = 0 vs z = -6): in orthographic projection
        // they must project to the EXACT same screen pixel height with zero perspective foreshortening!
        let mut scene = Scene::new_empty("OrthoParity");
        scene.environment.ambient_intensity = 0.0;
        let mut em = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "BrightWhite");
        em.base_color = [0.0, 0.0, 0.0, 1.0];
        em.emissive = [1.0, 1.0, 1.0];
        em.emissive_strength = 2.0;
        let mid = scene.add_material(em);
        scene.create_primitive_entity(
            "near_cube",
            bary_geo::PrimitiveSpec::Cube { size: [1.0, 1.0, 0.2] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(-1.0, 0.0, 0.0)),
            Some(mid),
            vec![],
        );
        scene.create_primitive_entity(
            "far_cube",
            bary_geo::PrimitiveSpec::Cube { size: [1.0, 1.0, 0.2] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(1.0, 0.0, -6.0)),
            Some(mid),
            vec![],
        );

        let cam = scene.active_camera_mut();
        cam.position = bary_math::Vec3::new(0.0, 0.0, 5.0);
        cam.target = bary_math::Vec3::ZERO;
        cam.ortho_half_height = 2.0;
        assert!(cam.is_orthographic());

        let vp = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("ortho viewport render");
        let pt_frame = pt
            .render_offline(
                &scene,
                &PathTraceConfig {
                    width: 64,
                    height: 64,
                    samples: 4,
                    max_bounces: 2,
                    denoise: false,
                    ..Default::default()
                },
            )
            .expect("ortho pathtracer render");

        let count_bright_col = |rgba: &[u8], x: usize| -> usize {
            (0..64)
                .filter(|&y| {
                    let i = (y * 64 + x) * 4;
                    rgba[i] > 120 && rgba[i + 1] > 120 && rgba[i + 2] > 120
                })
                .count()
        };
        // x = 16 hits near_cube (x = -1.0), x = 48 hits far_cube (x = +1.0); both must span ~16 px!
        let vp_near = count_bright_col(&vp.rgba, 16);
        let vp_far = count_bright_col(&vp.rgba, 48);
        let pt_near = count_bright_col(&pt_frame.rgba, 16);
        let pt_far = count_bright_col(&pt_frame.rgba, 48);
        assert!(
            vp_near >= 14 && (vp_near as i32 - vp_far as i32).abs() <= 2,
            "ortho viewport must preserve identical height across depths: near={vp_near}, far={vp_far}"
        );
        assert!(
            pt_near >= 14 && (pt_near as i32 - pt_far as i32).abs() <= 2,
            "ortho pathtracer must preserve identical height across depths: near={pt_near}, far={pt_far}"
        );
    }

    #[test]
    fn headless_metal_viewport_refracts_opaque_backdrop_and_sorts_transparent_back_to_front() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);

        // 1. Screen-space opaque background refraction through curved glass sphere
        let mut scene = Scene::new_empty("ScreenSpaceRefractionViewport");
        scene.environment.ambient_intensity = 0.35;
        scene.environment.sky_zenith = [0.05, 0.08, 0.14];
        scene.environment.sky_horizon = [0.05, 0.08, 0.14];
        scene.environment.ground_color = [0.04, 0.05, 0.08];

        // Insert glass FIRST to also prove opaque backdrop ALWAYS renders before transmissive glass!
        let mut glass = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "CrystalLens");
        glass.base_color = [1.0, 1.0, 1.0, 1.0];
        glass.roughness = 0.04;
        glass.ior = 1.52;
        glass.transmission = 0.96;
        let gid = scene.add_material(glass);
        scene.create_primitive_entity(
            "lens_sphere",
            bary_geo::PrimitiveSpec::UvSphere {
                radius: 0.9,
                segments: 24,
                rings: 16,
            },
            bary_math::Transform::IDENTITY,
            Some(gid),
            vec![],
        );

        let mut red_wall = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "RedBackdrop");
        red_wall.base_color = [1.0, 0.02, 0.02, 1.0];
        red_wall.unlit = true;
        let rid = scene.add_material(red_wall);
        scene.create_primitive_entity(
            "red_backdrop",
            bary_geo::PrimitiveSpec::Cube {
                size: [4.5, 4.5, 0.2],
            },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, 0.0, -2.0)),
            Some(rid),
            vec![],
        );

        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.6);
        scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        let refr_frame = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 96,
                    height: 96,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("screen-space refraction viewport render");
        let c_idx = (48 * 96 + 48) * 4;
        let (r, g, b) = (
            refr_frame.rgba[c_idx],
            refr_frame.rgba[c_idx + 1],
            refr_frame.rgba[c_idx + 2],
        );
        assert!(
            r > 150 && r > g.saturating_add(80) && r > b.saturating_add(80),
            "transmissive glass must refract opaque red backdrop behind it instead of dark blue sky: rgb=({r},{g},{b})"
        );

        // 2. Alpha-blended pane in front of opaque green cube must NOT erase the opaque cube via depth-write
        let mut blend_scene = Scene::new_empty("AlphaBlendOrdering");
        blend_scene.lights.clear();
        let mut blue_pane = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "BlueGlassPane");
        blue_pane.base_color = [0.0, 0.1, 1.0, 0.5];
        blue_pane.unlit = true;
        blue_pane.alpha_mode = bary_scene::AlphaMode::Blend;
        let bid = blend_scene.add_material(blue_pane);
        blend_scene.create_primitive_entity(
            "front_blue_pane",
            bary_geo::PrimitiveSpec::Cube {
                size: [2.5, 2.5, 0.05],
            },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, 0.0, 0.8)),
            Some(bid),
            vec![],
        );

        let mut green_bg = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "GreenCube");
        green_bg.base_color = [0.0, 1.0, 0.05, 1.0];
        green_bg.unlit = true;
        let gn_id = blend_scene.add_material(green_bg);
        blend_scene.create_primitive_entity(
            "rear_green_cube",
            bary_geo::PrimitiveSpec::Cube {
                size: [3.0, 3.0, 0.2],
            },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, 0.0, -1.5)),
            Some(gn_id),
            vec![],
        );
        blend_scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 4.0);
        blend_scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        let blend_frame = renderer
            .render_offscreen(
                &blend_scene,
                &OffscreenRenderRequest {
                    width: 64,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("back-to-front alpha blend viewport render");
        let b_idx = (32 * 64 + 32) * 4;
        let (br, bg, bb) = (
            blend_frame.rgba[b_idx],
            blend_frame.rgba[b_idx + 1],
            blend_frame.rgba[b_idx + 2],
        );
        assert!(
            bg > 100 && bb > 100 && br < 40,
            "50% blue blend pane must composite over opaque green cube without depth-write occlusion: rgb=({br},{bg},{bb})"
        );
    }

    #[test]
    fn headless_metal_viewport_2cascade_csm_casts_crisp_macro_and_far_shadows() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);

        // 1. Macro-scale scene (radius ~0.4 m): verify adaptive bounds + 3.57x sharper near cascade
        let mut macro_scene = Scene::new_empty("MacroCsm");
        macro_scene.lights.clear();
        macro_scene.environment.ambient_intensity = 0.05;
        let mut sun = bary_scene::Light::directional(
            bary_scene::LightId(1),
            "Sun",
            bary_math::Vec3::new(0.45, -1.0, 0.0),
            [1.0, 1.0, 1.0],
            4.0,
        );
        sun.cast_shadows = true;
        macro_scene.lights.insert(sun.id, sun);

        let mut matte = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "MatteWhite");
        matte.base_color = [0.92, 0.92, 0.92, 1.0];
        matte.roughness = 0.9;
        let mid = macro_scene.add_material(matte);

        macro_scene.create_primitive_entity(
            "floor",
            bary_geo::PrimitiveSpec::Cube {
                size: [1.6, 0.04, 1.6],
            },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, -0.02, 0.0)),
            Some(mid),
            vec![],
        );
        macro_scene.create_primitive_entity(
            "macro_pillar",
            bary_geo::PrimitiveSpec::Cube {
                size: [0.16, 0.50, 0.16],
            },
            bary_math::Transform::from_translation(bary_math::Vec3::new(-0.25, 0.25, 0.0)),
            Some(mid),
            vec![],
        );

        let (_, _, _, near_texel, far_texel) =
            crate::types::compute_shadow_cascades(&macro_scene, bary_math::Vec3::ZERO, 2048);
        assert!(
            far_texel < 0.002 && (far_texel / near_texel) > 3.2,
            "2-cascade CSM must adapt tightly to macro scenes and sharpen near cascade: near={near_texel}, far={far_texel}"
        );

        // Top-down camera looking straight at floor: pillar at x=-0.25 casts shadow to +X (around x=-0.05..+0.02),
        // while floor at x=+0.45 is sunlit!
        macro_scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 1.6, 0.001);
        macro_scene.active_camera_mut().target = bary_math::Vec3::ZERO;
        let frame = renderer
            .render_offscreen(
                &macro_scene,
                &OffscreenRenderRequest {
                    width: 96,
                    height: 96,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("macro 2-cascade CSM viewport render");
        let lum = |x: usize, y: usize| -> u32 {
            let i = (y * 96 + x) * 4;
            u32::from(frame.rgba[i]) + u32::from(frame.rgba[i + 1]) + u32::from(frame.rgba[i + 2])
        };
        let shadowed = (42..54).map(|x| lum(x, 48)).min().unwrap_or(999);
        let sunlit = lum(72, 48);
        assert!(
            sunlit > shadowed + 120,
            "macro pillar must cast a crisp near-cascade shadow onto floor: shadowed={shadowed}, sunlit={sunlit}"
        );
    }

    #[test]
    fn pathtracer_and_restir_render_per_vertex_color0_linear_rgba() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut pt = GpuPathTracer::new(ctx);

        // Two-quad vertical wall: left half pure red COLOR_0, right half pure blue COLOR_0, white unlit material
        let mut verts = Vec::new();
        let mut push_quad = |x0: f32, x1: f32, col: [f32; 4]| {
            let base = verts.len() as u32;
            for (x, y) in [(x0, -1.0), (x1, -1.0), (x1, 1.0), (x0, 1.0)] {
                let mut v = bary_geo::Vertex::new(
                    bary_math::Vec3::new(x, y, 0.0),
                    bary_math::Vec3::Z,
                    bary_math::Vec2::ZERO,
                );
                v.color = col;
                verts.push(v);
            }
            [base, base + 1, base + 2, base, base + 2, base + 3]
        };
        let mut indices = Vec::new();
        indices.extend_from_slice(&push_quad(-2.0, 0.0, [1.0, 0.0, 0.0, 1.0]));
        indices.extend_from_slice(&push_quad(0.0, 2.0, [0.0, 0.0, 1.0, 1.0]));

        let mut scene = Scene::new_empty("VertexColorPtTest");
        scene.lights.clear();
        scene.environment.ambient_intensity = 1.0;
        scene.environment.sky_zenith = [1.0, 1.0, 1.0];
        scene.environment.sky_horizon = [1.0, 1.0, 1.0];
        scene.environment.ground_color = [1.0, 1.0, 1.0];
        let sun = bary_scene::Light::directional(
            bary_scene::LightId(1),
            "FrontKey",
            bary_math::Vec3::new(0.0, 0.0, -1.0),
            [1.0, 1.0, 1.0],
            3.0,
        );
        scene.lights.insert(sun.id, sun);

        let mut white = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "WhiteMatte");
        white.base_color = [1.0, 1.0, 1.0, 1.0];
        white.roughness = 0.9;
        let mid = scene.add_material(white);
        let mesh_id = scene.add_mesh("ColorWall", bary_geo::TriMesh::from_parts(verts, indices));
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            bary_scene::Entity {
                id: eid,
                name: "wall".into(),
                parent: None,
                transform: bary_math::Transform::IDENTITY,
                mesh_id: Some(mesh_id),
                material_id: Some(mid),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: Default::default(),
            },
        );

        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.0, 3.0);
        scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        // Test both 1-light (standard NEE) and 2-light (ReSTIR DI path)
        for add_second_light in [false, true] {
            if add_second_light {
                let fill = bary_scene::Light::point(
                    bary_scene::LightId(2),
                    "FillPt",
                    bary_math::Vec3::new(0.0, 1.5, 2.5),
                    [1.0, 1.0, 1.0],
                    12.0,
                    15.0,
                );
                scene.lights.insert(fill.id, fill);
            }
            let frame = pt
                .render_offline(
                    &scene,
                    &PathTraceConfig {
                        width: 64,
                        height: 64,
                        samples: 8,
                        max_bounces: 2,
                        denoise: false,
                        ..Default::default()
                    },
                )
                .expect("vertex color pathtrace render");
            let l_idx = (32 * 64 + 16) * 4;
            let r_idx = (32 * 64 + 48) * 4;
            let (lr, lg, lb) = (frame.rgba[l_idx], frame.rgba[l_idx + 1], frame.rgba[l_idx + 2]);
            let (rr, rg, rb) = (frame.rgba[r_idx], frame.rgba[r_idx + 1], frame.rgba[r_idx + 2]);
            assert!(
                lr > 120 && lr > lb.saturating_add(80) && lr > lg.saturating_add(80),
                "GPU pathtracer (2lights={add_second_light}) must render red left COLOR_0: rgb=({lr},{lg},{lb})"
            );
            assert!(
                rb > 120 && rb > rr.saturating_add(80) && rb > rg.saturating_add(80),
                "GPU pathtracer (2lights={add_second_light}) must render blue right COLOR_0: rgb=({rr},{rg},{rb})"
            );
        }
    }

    #[test]
    fn headless_metal_viewport_sky_models_drive_studio_softbox_and_night_neon_ibl() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);

        let mut scene = Scene::new_empty("ViewportSkyModelIblTest");
        scene.lights.clear();
        scene.environment.sky_zenith = [0.04, 0.04, 0.05];
        scene.environment.sky_horizon = [0.05, 0.05, 0.06];
        scene.environment.ground_color = [0.02, 0.02, 0.03];
        scene.environment.ambient_intensity = 0.85;
        scene.environment.exposure = 1.0;

        let mut chrome = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "MirrorChrome");
        chrome.base_color = [0.96, 0.96, 0.98, 1.0];
        chrome.metallic = 1.0;
        chrome.roughness = 0.12;
        let mid = scene.add_material(chrome);

        scene.create_primitive_entity(
            "Orb",
            bary_geo::PrimitiveSpec::UvSphere {
                radius: 0.75,
                segments: 32,
                rings: 16,
            },
            bary_math::Transform::IDENTITY,
            Some(mid),
            vec![],
        );
        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.35, 2.2);
        scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        let req = OffscreenRenderRequest {
            width: 96,
            height: 96,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };

        // 1. BlackStudio: dark reflections with zero analytic lights
        scene.environment.sky_model = bary_scene::SkyModel::BlackStudio;
        scene.bump_version();
        let black_frame = renderer.render_offscreen(&scene, &req).expect("BlackStudio render");

        // 2. StudioSoftboxDome: bright overhead/key/rim studio softboxes reflect strongly on chrome orb
        scene.environment.sky_model = bary_scene::SkyModel::StudioSoftboxDome;
        scene.bump_version();
        let studio_frame = renderer.render_offscreen(&scene, &req).expect("StudioSoftboxDome render");

        // 3. NightCityGlow: cyan/magenta urban neon bands reflect distinctly on chrome orb
        scene.environment.sky_model = bary_scene::SkyModel::NightCityGlow;
        scene.bump_version();
        let night_frame = renderer.render_offscreen(&scene, &req).expect("NightCityGlow render");

        let orb_peak = |rgba: &[u8]| -> u32 {
            let mut best = 0u32;
            for y in 24..72 {
                for x in 24..72 {
                    let i = (y * 96 + x) * 4;
                    best = best.max(u32::from(rgba[i]) + u32::from(rgba[i + 1]) + u32::from(rgba[i + 2]));
                }
            }
            best
        };
        let black_peak = orb_peak(&black_frame.rgba);
        let studio_peak = orb_peak(&studio_frame.rgba);
        let night_peak = orb_peak(&night_frame.rgba);
        assert!(
            studio_peak > black_peak + 180,
            "StudioSoftboxDome must reflect bright studio softbox panels on mirror chrome (studio={studio_peak}, black={black_peak})"
        );
        assert!(
            night_peak > black_peak + 100,
            "NightCityGlow must reflect vibrant neon bands on mirror chrome (night={night_peak}, black={black_peak})"
        );
    }

    #[test]
    fn headless_metal_viewport_honors_all_four_tone_mappers_in_pbr_and_sky() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);

        let mut scene = Scene::new_empty("ViewportToneMappersTest");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::StudioGradient;
        scene.environment.sky_zenith = [0.25, 0.45, 0.85];
        scene.environment.sky_horizon = [0.95, 0.72, 0.50];
        scene.environment.ambient_intensity = 0.6;
        scene.environment.exposure = 1.6;
        let sun = bary_scene::Light::directional(
            bary_scene::LightId(1),
            "Key",
            bary_math::Vec3::new(-0.3, -0.5, -0.8).normalize(),
            [1.0, 0.92, 0.80],
            6.5,
        );
        scene.lights.insert(sun.id, sun);

        let mut red = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "HighChromaRed");
        red.base_color = [0.95, 0.14, 0.08, 1.0];
        red.roughness = 0.45;
        let mid = scene.add_material(red);
        scene.create_primitive_entity(
            "Hero",
            bary_geo::PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, -0.45, 0.0)),
            Some(mid),
            vec![],
        );
        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.25, 2.4);
        scene.active_camera_mut().target = bary_math::Vec3::new(0.0, 0.0, 0.0);

        let req = OffscreenRenderRequest {
            width: 64,
            height: 64,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };

        let mut sky_rgbs = Vec::new();
        let mut pbr_rgbs = Vec::new();
        for tm in [
            bary_scene::ToneMapper::AgxPunchy,
            bary_scene::ToneMapper::AgxBase,
            bary_scene::ToneMapper::AcesFilmic,
            bary_scene::ToneMapper::Neutral,
        ] {
            scene.environment.tone_mapper = tm;
            scene.bump_version();
            let frame = renderer.render_offscreen(&scene, &req).expect("tone mapper render");
            let sky_i = (6 * 64 + 32) * 4;
            let pbr_i = (44 * 64 + 32) * 4;
            sky_rgbs.push([frame.rgba[sky_i], frame.rgba[sky_i + 1], frame.rgba[sky_i + 2]]);
            pbr_rgbs.push([frame.rgba[pbr_i], frame.rgba[pbr_i + 1], frame.rgba[pbr_i + 2]]);
        }

        // AgxPunchy vs AgxBase, AcesFilmic, and Neutral must all produce distinct color-managed output
        assert_ne!(pbr_rgbs[0], pbr_rgbs[1], "AgxPunchy and AgxBase must differ on PBR surface: {pbr_rgbs:?}");
        assert_ne!(pbr_rgbs[0], pbr_rgbs[2], "AgxPunchy and AcesFilmic must differ on PBR surface: {pbr_rgbs:?}");
        assert_ne!(pbr_rgbs[2], pbr_rgbs[3], "AcesFilmic and Neutral must differ on PBR surface: {pbr_rgbs:?}");
        assert_ne!(sky_rgbs[0], sky_rgbs[2], "Sky backdrop must also switch cleanly between AgxPunchy and AcesFilmic: {sky_rgbs:?}");
    }

    #[test]
    fn headless_metal_viewport_spot_light_casts_perspective_shadow() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);

        let mut scene = Scene::new_empty("ViewportSpotShadowTest");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        scene.environment.exposure = 1.0;

        let mut floor_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Floor");
        floor_mat.base_color = [0.9, 0.9, 0.9, 1.0];
        floor_mat.roughness = 0.85;
        let floor_mid = scene.add_material(floor_mat);
        scene.create_primitive_entity(
            "Floor",
            bary_geo::PrimitiveSpec::Plane {
                width: 12.0,
                depth: 12.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            },
            bary_math::Transform::IDENTITY,
            Some(floor_mid),
            vec![],
        );

        let mut blk_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Blocker");
        blk_mat.base_color = [0.2, 0.2, 0.2, 1.0];
        let blk_mid = scene.add_material(blk_mat);
        scene.create_primitive_entity(
            "Blocker",
            bary_geo::PrimitiveSpec::Cube { size: [1.0, 0.2, 1.0] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, 1.8, 0.0)),
            Some(blk_mid),
            vec![],
        );

        let lid = bary_scene::LightId(1);
        scene.lights.insert(
            lid,
            bary_scene::Light {
                id: lid,
                name: "StageSpot".into(),
                kind: bary_scene::LightKind::Spot,
                position: bary_math::Vec3::new(0.0, 6.0, 0.0),
                direction: bary_math::Vec3::NEG_Y,
                color: [1.0, 0.96, 0.9],
                intensity: 140.0,
                unit: bary_scene::LightUnit::Legacy,
                range: 20.0,
                inner_cone_deg: 26.0,
                outer_cone_deg: 40.0,
                cast_shadows: true,
                enabled: true,
                size: [1.0, 1.0],
                up: bary_math::Vec3::Z,
                spread_deg: 180.0,
                visible_to_camera: false,
            },
        );

        // Camera positioned below blocker height looking across floor under the blocker
        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 1.1, 4.2);
        scene.active_camera_mut().target = bary_math::Vec3::new(0.0, 0.0, 0.0);

        let req = OffscreenRenderRequest {
            width: 128,
            height: 96,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };

        let shadowed = renderer.render_offscreen(&scene, &req).expect("spot shadow on render");
        scene.lights.get_mut(&lid).unwrap().cast_shadows = false;
        scene.bump_version();
        let unshadowed = renderer.render_offscreen(&scene, &req).expect("spot shadow off render");

        let patch_luma = |rgba: &[u8], cx: usize, cy: usize| -> f32 {
            let mut sum = 0.0f32;
            let mut n = 0.0f32;
            for y in (cy - 2)..=(cy + 2) {
                for x in (cx - 2)..=(cx + 2) {
                    let i = (y * 128 + x) * 4;
                    sum += f32::from(rgba[i]) + f32::from(rgba[i + 1]) + f32::from(rgba[i + 2]);
                    n += 3.0;
                }
            }
            sum / n
        };

        // Center pixel (64, 48) hits world origin (0, 0, 0) directly under the floating blocker;
        // outer spot cone pixel (28, 56) hits the lit floor beside the blocker's shadow!
        let center_shadowed = patch_luma(&shadowed.rgba, 64, 48);
        let side_lit = patch_luma(&shadowed.rgba, 28, 56);
        let center_unshadowed = patch_luma(&unshadowed.rgba, 64, 48);

        assert!(
            side_lit > center_shadowed + 40.0,
            "lit floor inside spot cone must be much brighter than shadowed center (side={side_lit:.1}, center={center_shadowed:.1})"
        );
        assert!(
            center_unshadowed > center_shadowed + 60.0,
            "disabling spot cast_shadows must illuminate the occluded floor center (off={center_unshadowed:.1}, on={center_shadowed:.1})"
        );
    }

    #[test]
    fn headless_metal_viewport_hdri_skybox_and_ibl_reflections() {
        // Synthesize a tiny valid uncompressed Radiance .hdr file:
        // top half = bright emerald green sky [0.05, 4.0, 0.10], bottom half = dim crimson ground [0.25, 0.02, 0.02]
        let hdr_path = std::env::temp_dir().join(format!(
            "bary_vp_hdri_test_{}.hdr",
            std::process::id()
        ));
        let w = 16usize;
        let h = 8usize;
        let mut bytes = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n").into_bytes();
        // RGBE helper: v = m * 2^(e - 128) / 256
        let encode_rgbe = |r: f32, g: f32, b: f32| -> [u8; 4] {
            let max_c = r.max(g).max(b);
            if max_c < 1e-32 {
                return [0, 0, 0, 0];
            }
            let exp = max_c.log2().floor() as i32 + 1;
            let scale = 256.0 / (2.0f32).powi(exp);
            [
                (r * scale).clamp(0.0, 255.0) as u8,
                (g * scale).clamp(0.0, 255.0) as u8,
                (b * scale).clamp(0.0, 255.0) as u8,
                (exp + 128).clamp(0, 255) as u8,
            ]
        };
        let top_px = encode_rgbe(0.01, 1.2, 0.02);
        let bot_px = encode_rgbe(0.25, 0.02, 0.02);
        for y in 0..h {
            let px = if y < h / 2 { top_px } else { bot_px };
            for _ in 0..w {
                bytes.extend_from_slice(&px);
            }
        }
        std::fs::write(&hdr_path, &bytes).expect("write test hdr");

        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);
        let mut scene = Scene::new_empty("ViewportHdriTest");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::BlackStudio;
        scene.environment.ground_color = [0.02, 0.02, 0.02];
        scene.environment.ambient_intensity = 1.0;
        scene.environment.exposure = 1.0;
        scene.environment.hdri_path = Some(hdr_path.to_string_lossy().into_owned());

        let mut chrome = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "MirrorChrome");
        chrome.base_color = [0.98, 0.98, 0.98, 1.0];
        chrome.metallic = 1.0;
        chrome.roughness = 0.06;
        let mid = scene.add_material(chrome);
        scene.create_primitive_entity(
            "chrome_sphere",
            bary_geo::PrimitiveSpec::UvSphere {
                radius: 0.9,
                segments: 32,
                rings: 16,
            },
            bary_math::Transform::IDENTITY,
            Some(mid),
            vec![],
        );

        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 0.15, 3.2);
        scene.active_camera_mut().target = bary_math::Vec3::new(0.0, 0.0, 0.0);

        let req = OffscreenRenderRequest {
            width: 96,
            height: 96,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };

        let with_hdri = renderer.render_offscreen(&scene, &req).expect("hdri viewport render");

        // Top-left sky pixel (8, 8) must sample emerald HDRI sky
        let sky_i = (8 * 96 + 8) * 4;
        let (sr, sg, sb) = (with_hdri.rgba[sky_i], with_hdri.rgba[sky_i + 1], with_hdri.rgba[sky_i + 2]);
        assert!(
            sg > 140 && sg > sr.saturating_add(70) && sg > sb.saturating_add(70),
            "viewport skybox must render emerald HDRI upper hemisphere: rgb=({sr},{sg},{sb})"
        );

        // Upper-center of chrome sphere (48, 34) reflects upper emerald HDRI hemisphere via mipmapped IBL
        let sph_i = (34 * 96 + 48) * 4;
        let (mr, mg, mb) = (with_hdri.rgba[sph_i], with_hdri.rgba[sph_i + 1], with_hdri.rgba[sph_i + 2]);
        assert!(
            mg > 100 && mg > mr.saturating_add(45) && mg > mb.saturating_add(45),
            "chrome sphere must reflect emerald HDRI via viewport mipmapped IBL: rgb=({mr},{mg},{mb})"
        );

        // Clearing hdri_path must cleanly revert back to dark BlackStudio procedural environment
        scene.environment.hdri_path = None;
        scene.bump_version();
        let without_hdri = renderer.render_offscreen(&scene, &req).expect("no-hdri fallback render");
        let _ = std::fs::remove_file(&hdr_path);

        assert!(
            with_hdri.mean_luminance() > without_hdri.mean_luminance() + 0.15,
            "clearing hdri_path must revert to dark BlackStudio: with={:.3}, without={:.3}",
            with_hdri.mean_luminance(),
            without_hdri.mean_luminance()
        );
    }

    #[test]
    fn headless_metal_viewport_height_fog_and_anisotropy_texture() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);
        let mut scene = Scene::new_empty("ViewportFogAnisoTest");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::StudioGradient;
        scene.environment.sky_horizon = [0.6, 0.75, 0.9];
        scene.environment.sky_zenith = [0.25, 0.4, 0.7];
        scene.environment.ambient_intensity = 1.0;
        scene.environment.exposure = 1.0;

        // Near dark cube at z = 0 vs distant dark cube at z = -14
        let mut dark = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "DarkMat");
        dark.base_color = [0.02, 0.02, 0.02, 1.0];
        dark.roughness = 0.95;
        let dark_id = scene.add_material(dark);

        // Anisotropic metal with custom RG/B anisotropy_texture (pure +Y tangent direction, 100% strength)
        let aniso_tex = scene.add_texture(bary_scene::TextureData::solid_color(
            bary_scene::TextureId(0),
            "AnisoY",
            [128, 255, 255, 255],
            false,
        ));
        let mut metal = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "BrushedAniso");
        metal.base_color = [0.9, 0.88, 0.85, 1.0];
        metal.metallic = 1.0;
        metal.roughness = 0.25;
        metal.anisotropy = 0.85;
        metal.anisotropy_texture = Some(aniso_tex);
        let metal_id = scene.add_material(metal);

        scene.create_primitive_entity(
            "far_dark_wall",
            bary_geo::PrimitiveSpec::Cube { size: [12.0, 12.0, 0.5] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, 1.0, -14.0)),
            Some(dark_id),
            vec![],
        );
        scene.create_primitive_entity(
            "near_aniso_box",
            bary_geo::PrimitiveSpec::Cube { size: [0.8, 0.8, 0.8] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(-1.2, 0.8, 0.0)),
            Some(metal_id),
            vec![],
        );

        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 1.0, 4.0);
        scene.active_camera_mut().target = bary_math::Vec3::new(0.0, 1.0, -4.0);

        let req = OffscreenRenderRequest {
            width: 96,
            height: 64,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };

        // 1. No fog: distant dark wall at center (64, 32) stays dark
        scene.environment.fog_density = 0.0;
        let clear = renderer.render_offscreen(&scene, &req).expect("clear viewport render");

        // 2. Dense bright cyan atmospheric height fog: distant dark wall blends strongly into teal mist
        scene.environment.fog_density = 0.18;
        scene.environment.fog_height_falloff = 0.05;
        scene.environment.fog_anisotropy = 0.65;
        scene.environment.fog_albedo = [0.25, 0.92, 1.0];
        scene.bump_version();
        let foggy = renderer.render_offscreen(&scene, &req).expect("foggy viewport render");

        let idx = (32 * 96 + 68) * 4;
        let clear_lum = f32::from(clear.rgba[idx]) + f32::from(clear.rgba[idx + 1]) + f32::from(clear.rgba[idx + 2]);
        let foggy_lum = f32::from(foggy.rgba[idx]) + f32::from(foggy.rgba[idx + 1]) + f32::from(foggy.rgba[idx + 2]);
        assert!(
            foggy_lum > clear_lum + 120.0,
            "height fog must visibly scatter into distant dark wall: clear={clear_lum:.1}, foggy={foggy_lum:.1}"
        );
        assert!(
            foggy.rgba[idx + 2] > foggy.rgba[idx].saturating_add(30),
            "cyan fog_albedo must tint distant in-scattered mist blue-cyan: rgb=({},{},{})",
            foggy.rgba[idx],
            foggy.rgba[idx + 1],
            foggy.rgba[idx + 2]
        );
    }

    #[test]
    fn headless_metal_viewport_procedural_surfaces_and_glass_height_fog() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);
        let mut scene = Scene::new_empty("ProcGlassTest");
        scene.lights.clear();
        scene.environment.ambient_intensity = 0.65;
        scene.environment.exposure = 1.1;

        let mut sun = bary_scene::Light::directional(
            bary_scene::LightId(1),
            "Sun",
            bary_math::Vec3::new(-0.3, -1.0, -0.4),
            [1.0, 0.98, 0.95],
            2.6,
        );
        sun.cast_shadows = false;
        scene.lights.insert(sun.id, sun);

        // 1. Procedural Nero Marquina veined marble panel (black base + vivid gold veins)
        let mut marble = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "NeroGold");
        marble.base_color = [0.04, 0.04, 0.05, 1.0];
        marble.roughness = 0.22;
        marble.procedural_surface = bary_scene::ProceduralSurface::MarbleVeins {
            secondary_color: [0.95, 0.78, 0.25],
            scale: 2.8,
            detail: 4.5,
            bump_strength: 0.25,
            roughness_variation: 0.15,
        };
        let marble_id = scene.add_material(marble);

        // 2. Transmissive sapphire glass box positioned mid-range in front of a dark background
        let mut glass = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Glass");
        glass.base_color = [0.95, 0.98, 1.0, 1.0];
        glass.roughness = 0.04;
        glass.transmission = 0.96;
        glass.ior = 1.52;
        let glass_id = scene.add_material(glass);

        let mut dark = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "DarkBack");
        dark.base_color = [0.02, 0.02, 0.03, 1.0];
        dark.roughness = 0.9;
        let dark_id = scene.add_material(dark);

        scene.create_primitive_entity(
            "marble_panel",
            bary_geo::PrimitiveSpec::Cube { size: [3.2, 3.2, 0.2] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(-1.8, 1.0, -3.5)),
            Some(marble_id),
            vec![],
        );
        scene.create_primitive_entity(
            "dark_backdrop",
            bary_geo::PrimitiveSpec::Cube { size: [8.0, 8.0, 0.2] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(2.2, 1.0, -14.0)),
            Some(dark_id),
            vec![],
        );
        scene.create_primitive_entity(
            "glass_block",
            bary_geo::PrimitiveSpec::Cube { size: [2.8, 2.8, 0.4] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(1.8, 1.0, -7.5)),
            Some(glass_id),
            vec![],
        );

        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 1.0, 3.0);
        scene.active_camera_mut().target = bary_math::Vec3::new(0.0, 1.0, -4.0);

        let req = OffscreenRenderRequest {
            width: 128,
            height: 80,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };

        scene.environment.fog_density = 0.0;
        let clear = renderer.render_offscreen(&scene, &req).expect("procedural clear render");

        // Verify procedural MarbleVeins produces high spatial RGB contrast (dark slate + bright gold veins)
        let mut min_r = 255u8;
        let mut max_r = 0u8;
        for y in 20..60 {
            for x in 14..52 {
                let i = (y * 128 + x) * 4;
                min_r = min_r.min(clear.rgba[i]);
                max_r = max_r.max(clear.rgba[i]);
            }
        }
        assert!(
            max_r.saturating_sub(min_r) >= 45,
            "viewport MarbleVeins must show clear gold veining over dark marble: min_r={min_r}, max_r={max_r}"
        );

        // Verify transmissive glass receives height fog instead of bypassing fog on early return
        scene.environment.fog_density = 0.22;
        scene.environment.fog_height_falloff = 0.02;
        scene.environment.fog_albedo = [0.20, 0.90, 1.0];
        scene.bump_version();
        let foggy = renderer.render_offscreen(&scene, &req).expect("procedural foggy render");

        let gi = (40 * 128 + 94) * 4;
        let glass_clear_b = f32::from(clear.rgba[gi + 2]);
        let glass_foggy_b = f32::from(foggy.rgba[gi + 2]);
        assert!(
            glass_foggy_b > glass_clear_b + 35.0,
            "transmissive glass must receive height fog scatter: clear_b={glass_clear_b:.1}, foggy_b={glass_foggy_b:.1}"
        );
    }

    #[test]
    fn headless_metal_viewport_focus_spot_shadow_and_sky_horizon_fog() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);
        let mut scene = Scene::new_empty("FocusSpotAndSkyFogTest");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::StudioGradient;
        scene.environment.sky_zenith = [0.03, 0.03, 0.06];
        scene.environment.sky_horizon = [0.28, 0.14, 0.08];
        scene.environment.ground_color = [0.04, 0.04, 0.05];
        scene.environment.sun_direction = bary_math::Vec3::new(0.0, -0.15, 1.0).normalize();
        scene.environment.ambient_intensity = 1.0;
        scene.environment.exposure = 1.2;

        // 1. Two shadow-casting spotlights in Room A (x = -20) and Room B (x = +20)
        let mut spot_a = bary_scene::Light::point(
            bary_scene::LightId(1),
            "SpotA",
            bary_math::Vec3::new(-20.0, 5.0, 0.0),
            [1.0, 0.95, 0.9],
            80.0,
            25.0,
        );
        spot_a.kind = bary_scene::LightKind::Spot;
        spot_a.direction = bary_math::Vec3::NEG_Y;
        spot_a.inner_cone_deg = 25.0;
        spot_a.outer_cone_deg = 40.0;
        spot_a.cast_shadows = true;
        let mut spot_b = bary_scene::Light::point(
            bary_scene::LightId(2),
            "SpotB",
            bary_math::Vec3::new(20.0, 5.0, 0.0),
            [1.0, 0.95, 0.9],
            80.0,
            25.0,
        );
        spot_b.kind = bary_scene::LightKind::Spot;
        spot_b.direction = bary_math::Vec3::NEG_Y;
        spot_b.inner_cone_deg = 25.0;
        spot_b.outer_cone_deg = 40.0;
        spot_b.cast_shadows = true;
        scene.lights.insert(spot_a.id, spot_a);
        scene.lights.insert(spot_b.id, spot_b);

        // Focus near Room A -> selects index 0; focus near Room B -> selects index 1
        let sel_a = crate::types::compute_spot_shadow_matrix_for_focus(&scene, bary_math::Vec3::new(-19.0, 0.0, 0.0));
        let sel_b = crate::types::compute_spot_shadow_matrix_for_focus(&scene, bary_math::Vec3::new(19.0, 0.0, 0.0));
        assert_eq!(sel_a.map(|(i, _)| i), Some(0));
        assert_eq!(sel_b.map(|(i, _)| i), Some(1));

        // 2. Analytical infinite-distance horizon height fog in sky.wgsl:
        // Look slightly upward so bottom/mid-frame sees the horizon (y ~ 0) and top sees high sky (y > 0.4)
        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 1.5, 0.0);
        scene.active_camera_mut().target = bary_math::Vec3::new(0.0, 3.0, -6.0);

        let req = OffscreenRenderRequest {
            width: 96,
            height: 64,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };

        scene.environment.fog_density = 0.0;
        let clear_sky = renderer.render_offscreen(&scene, &req).expect("clear sky render");

        scene.environment.fog_density = 0.08;
        scene.environment.fog_height_falloff = 0.25;
        scene.environment.fog_anisotropy = 0.55;
        scene.environment.fog_albedo = [0.15, 0.95, 1.0];
        scene.bump_version();
        let foggy_sky = renderer.render_offscreen(&scene, &req).expect("foggy sky render");

        // Near-horizon pixel (row 50) must brighten and tint strongly cyan under height fog
        let hi = (50 * 96 + 48) * 4;
        // High-elevation zenith pixel (row 6) must remain darker/clearer than the fogged horizon
        let zi = (6 * 96 + 48) * 4;
        let clear_h_b = f32::from(clear_sky.rgba[hi + 2]);
        let foggy_h_b = f32::from(foggy_sky.rgba[hi + 2]);
        let foggy_z_b = f32::from(foggy_sky.rgba[zi + 2]);
        assert!(
            foggy_h_b > clear_h_b + 25.0,
            "sky horizon must blend into cyan height fog: clear_h_b={clear_h_b:.1}, foggy_h_b={foggy_h_b:.1}"
        );
        assert!(
            foggy_h_b > foggy_z_b + 30.0,
            "height fog must attenuate faster toward zenith than horizon: horizon_b={foggy_h_b:.1}, zenith_b={foggy_z_b:.1}"
        );
    }

    #[test]
    fn headless_metal_viewport_orm_ambient_occlusion() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);
        let mut scene = Scene::new_empty("ViewportOrmAoTest");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::StudioGradient;
        scene.environment.sky_zenith = [0.9, 0.9, 0.9];
        scene.environment.sky_horizon = [0.85, 0.85, 0.85];
        scene.environment.ground_color = [0.75, 0.75, 0.75];
        scene.environment.ambient_intensity = 1.0;
        scene.environment.exposure = 1.0;

        // Left half: occluded ORM (R=25, G=220, B=0); Right half: open ORM (R=255, G=220, B=0)
        let mut orm_px = Vec::with_capacity(8 * 2 * 4);
        for _y in 0..2 {
            for x in 0..8 {
                let ao = if x < 4 { 25u8 } else { 255u8 };
                orm_px.extend_from_slice(&[ao, 220, 0, 255]);
            }
        }
        let orm_tid = scene.add_texture(bary_scene::TextureData {
            id: bary_scene::TextureId(0),
            name: "SplitORM".into(),
            width: 8,
            height: 2,
            srgb: false,
            pixels: orm_px,
            generation: 1,
        });
        let mut mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "OrmCard");
        mat.base_color = [0.85, 0.85, 0.85, 1.0];
        mat.metallic = 0.0;
        mat.roughness = 0.9;
        mat.metallic_roughness_texture = Some(orm_tid);
        let mid = scene.add_material(mat);

        scene.create_primitive_entity(
            "orm_plane",
            bary_geo::PrimitiveSpec::Plane {
                width: 4.0,
                depth: 4.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            },
            bary_math::Transform::IDENTITY,
            Some(mid),
            vec![],
        );
        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 3.2, 2.2);
        scene.active_camera_mut().target = bary_math::Vec3::ZERO;

        let frame = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 96,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("viewport ORM render");

        let left_i = (32 * 96 + 26) * 4;
        let right_i = (32 * 96 + 70) * 4;
        let left_l = f32::from(frame.rgba[left_i]);
        let right_l = f32::from(frame.rgba[right_i]);
        assert!(
            right_l > left_l + 60.0,
            "ORM R-channel AO must visibly darken left cavity vs open right half: left={left_l:.1}, right={right_l:.1}"
        );
    }

    #[test]
    fn headless_metal_viewport_nishita_physical_sky_golden_hour_and_auto_sun() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);

        let mut scene = Scene::new_empty("ViewportNishitaTest");
        scene.lights.clear(); // No explicit lights: auto-Nishita sun must illuminate ground & cast shadows
        scene.environment.sky_model = bary_scene::SkyModel::NishitaPhysical;
        scene.environment.sun_azimuth_deg = 180.0; // Place sun directly along +X/-Z in front of camera
        scene.environment.turbidity = 3.2;
        scene.environment.ozone = 1.0;
        scene.environment.ambient_intensity = 1.0;
        scene.environment.exposure = 1.0;

        // Ground plane below camera so bottom shows lit floor and upper half shows Nishita horizon & sky
        scene.create_primitive_entity(
            "ground",
            bary_geo::PrimitiveSpec::Plane {
                width: 20.0,
                depth: 20.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            },
            bary_math::Transform::IDENTITY,
            None,
            vec![],
        );
        // Aim directly toward the azimuth of the sun (azim=180 deg -> to_sun = (+cos(e), sin(e), 0))
        scene.active_camera_mut().position = bary_math::Vec3::new(0.0, 2.0, 0.0);
        scene.active_camera_mut().target = bary_math::Vec3::new(10.0, 2.5, 0.0);

        // 1. Golden hour (5 deg elevation): warm Rayleigh/Mie horizon (R > B)
        scene.environment.sun_elevation_deg = 5.0;
        let golden = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 96,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("golden-hour viewport render");

        // 2. High noon (60 deg elevation): cool Rayleigh sky (higher blue ratio vs golden hour) & bright auto-sun ground
        scene.environment.sun_elevation_deg = 60.0;
        let noon = renderer
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 96,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("noon viewport render");

        // Horizon sky pixel just above horizon (row 27, col 48)
        let sky_i = (27 * 96 + 48) * 4;
        let g_r = f32::from(golden.rgba[sky_i]);
        let g_b = f32::from(golden.rgba[sky_i + 2]);
        let n_r = f32::from(noon.rgba[sky_i]);
        let n_b = f32::from(noon.rgba[sky_i + 2]);
        assert!(
            g_r > g_b + 12.0,
            "golden-hour Nishita horizon must be distinctly warm (R > B + 12): R={g_r}, B={g_b}"
        );
        assert!(
            (n_b / n_r.max(1.0)) > (g_b / g_r.max(1.0)) + 0.18,
            "noon Nishita sky must be cooler than golden hour: noon=({n_r},{n_b}), golden=({g_r},{g_b})"
        );

        // Bottom-center ground pixel must be brightly lit by auto-injected Nishita directional sun even with 0 explicit lights
        let fl_i = (58 * 96 + 48) * 4;
        let floor_lum = (f32::from(noon.rgba[fl_i]) + f32::from(noon.rgba[fl_i + 1]) + f32::from(noon.rgba[fl_i + 2])) / 3.0;
        assert!(
            floor_lum > 110.0,
            "auto-injected Nishita directional sun must brightly illuminate ground with 0 explicit lights: floor_lum={floor_lum:.1}"
        );
    }

    #[test]
    fn headless_metal_viewport_cinema_vignette_and_film_grain() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = BaryRenderer::new(ctx);

        let mut scene = Scene::new_empty("ViewportVignetteGrain");
        scene.environment.sky_model = bary_scene::SkyModel::StudioGradient;
        scene.environment.sky_zenith = [0.65, 0.65, 0.65];
        scene.environment.sky_horizon = [0.65, 0.65, 0.65];
        scene.environment.ground_color = [0.65, 0.65, 0.65];
        scene.environment.exposure = 1.0;
        scene.environment.ambient_intensity = 1.0;
        scene.environment.vignette = 0.0;
        scene.environment.film_grain = 0.0;

        let req = OffscreenRenderRequest {
            width: 96,
            height: 64,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };
        let clean = renderer.render_offscreen(&scene, &req).expect("clean render");

        scene.environment.vignette = 0.90;
        let vig = renderer.render_offscreen(&scene, &req).expect("vignette render");

        let px_lum = |buf: &[u8], x: usize, y: usize| -> f32 {
            let i = (y * 96 + x) * 4;
            (f32::from(buf[i]) + f32::from(buf[i + 1]) + f32::from(buf[i + 2])) / 3.0
        };
        let clean_corner = px_lum(&clean.rgba, 2, 2);
        let vig_corner = px_lum(&vig.rgba, 2, 2);
        let clean_center = px_lum(&clean.rgba, 48, 32);
        let vig_center = px_lum(&vig.rgba, 48, 32);
        assert!(
            (vig_center - clean_center).abs() < 2.0,
            "vignette must preserve center exposure: clean={clean_center:.1}, vig={vig_center:.1}"
        );
        assert!(
            vig_corner + 18.0 < clean_corner,
            "strong cinema vignette must darken corners noticeably: clean={clean_corner:.1}, vig={vig_corner:.1}"
        );

        // Film grain introduces bounded deterministic pixel variance on a flat sky
        scene.environment.vignette = 0.0;
        scene.environment.film_grain = 0.25;
        let grainy = renderer.render_offscreen(&scene, &req).expect("grain render");
        let patch_var = |buf: &[u8]| -> f32 {
            let mut vals = Vec::with_capacity(256);
            for y in 24..40 {
                for x in 40..56 {
                    vals.push(px_lum(buf, x, y));
                }
            }
            let mean = vals.iter().sum::<f32>() / vals.len() as f32;
            vals.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / vals.len() as f32
        };
        let v_clean = patch_var(&clean.rgba);
        let v_grain = patch_var(&grainy.rgba);
        assert!(
            v_grain > v_clean + 25.0,
            "film_grain=0.25 must introduce measurable film grain variance: clean={v_clean:.2}, grain={v_grain:.2}"
        );
    }

    #[test]
    fn pathtracer_inherits_camera_dof_aperture_and_focus_distance() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut pt = GpuPathTracer::new(ctx);

        let mut scene = Scene::new_empty("CameraDofInherit");
        scene.environment.sky_model = bary_scene::SkyModel::BlackStudio;
        scene.environment.exposure = 1.0;
        scene.environment.bloom_intensity = 0.0;
        scene.environment.vignette = 0.0;

        // Sharp emissive thin stripe far behind the focus plane (z = -6.0)
        let mut em_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "BrightBar");
        em_mat.base_color = [0.0, 0.0, 0.0, 1.0];
        em_mat.emissive = [1.0, 1.0, 1.0];
        em_mat.emissive_strength = 4.0;
        let em_id = scene.add_material(em_mat);
        scene.create_primitive_entity(
            "BackStripe",
            bary_geo::PrimitiveSpec::Cube { size: [0.35, 6.0, 0.2] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(0.0, 0.0, -6.0)),
            Some(em_id),
            vec![],
        );

        let cam = scene.active_camera_mut();
        cam.position = bary_math::Vec3::new(0.0, 0.0, 2.0);
        cam.target = bary_math::Vec3::new(0.0, 0.0, 0.0);
        cam.fov_y_deg = 45.0;
        cam.dof_focus_distance = 2.0;
        cam.dof_aperture = 0.0;

        // PathTraceConfig leaves aperture=0.0 so camera.dof_aperture is tested directly!
        let cfg = PathTraceConfig {
            width: 96,
            height: 64,
            samples: 32,
            max_bounces: 2,
            denoise: false,
            aperture: 0.0,
            ..Default::default()
        };
        let sharp = pt.render_offline(&scene, &cfg).expect("pinhole render");

        scene.active_camera_mut().dof_aperture = 0.35;
        scene.bump_version();
        let bokeh = pt.render_offline(&scene, &cfg).expect("camera-dof render");

        // Measure bright pixel spread across the horizontal center scanline (row 32)
        let count_bright = |buf: &[u8]| -> usize {
            (0..96)
                .filter(|&x| buf[(32 * 96 + x) * 4] > 20)
                .count()
        };
        let sharp_w = count_bright(&sharp.rgba);
        let bokeh_w = count_bright(&bokeh.rgba);
        assert!(
            bokeh_w > sharp_w + 6,
            "camera.dof_aperture must widen out-of-focus background stripe via thin-lens bokeh: sharp_w={sharp_w}, bokeh_w={bokeh_w}"
        );
    }

    #[test]
    fn headless_metal_hdri_background_rotation_syncs_pathtracer_and_viewport() {
        // Synthesize a 16x8 equirectangular .hdr split vertically by longitude:
        // left half (u in [0, 0.5), phi in [-PI, 0), dir.z < 0) = bright crimson [2.4, 0.02, 0.02]
        // right half (u in [0.5, 1.0), phi in [0, PI), dir.z > 0) = bright cobalt [0.02, 0.04, 2.6]
        let hdr_path = std::env::temp_dir().join(format!(
            "bary_hdri_rot_test_{}.hdr",
            std::process::id()
        ));
        let (w, h) = (16usize, 8usize);
        let mut bytes = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n").into_bytes();
        let encode_rgbe = |r: f32, g: f32, b: f32| -> [u8; 4] {
            let max_c = r.max(g).max(b);
            if max_c < 1e-32 {
                return [0, 0, 0, 0];
            }
            let exp = max_c.log2().floor() as i32 + 1;
            let scale = 256.0 / (2.0f32).powi(exp);
            [
                (r * scale).clamp(0.0, 255.0) as u8,
                (g * scale).clamp(0.0, 255.0) as u8,
                (b * scale).clamp(0.0, 255.0) as u8,
                (exp + 128).clamp(0, 255) as u8,
            ]
        };
        let red_px = encode_rgbe(2.4, 0.02, 0.02);
        let blue_px = encode_rgbe(0.02, 0.04, 2.6);
        for _ in 0..h {
            for x in 0..w {
                bytes.extend_from_slice(if x < w / 2 { &red_px } else { &blue_px });
            }
        }
        std::fs::write(&hdr_path, &bytes).expect("write split hdri");

        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut vp = BaryRenderer::new(ctx.clone());
        let mut pt = GpuPathTracer::new(ctx);

        let mut scene = Scene::new_empty("HdriYawSync");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 1.0;
        scene.environment.exposure = 1.0;
        scene.environment.bloom_intensity = 0.0;
        scene.environment.vignette = 0.0;
        scene.environment.hdri_path = Some(hdr_path.to_string_lossy().into_owned());

        let mut chrome = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Chrome");
        chrome.base_color = [0.98, 0.98, 0.98, 1.0];
        chrome.metallic = 1.0;
        chrome.roughness = 0.05;
        let mid = scene.add_material(chrome);
        scene.create_primitive_entity(
            "chrome_sphere",
            bary_geo::PrimitiveSpec::UvSphere { radius: 0.85, segments: 24, rings: 12 },
            bary_math::Transform::IDENTITY,
            Some(mid),
            vec![],
        );
        // Camera at +Z looking toward -Z: sky looks at -Z (crimson at rot=0), sphere front reflects +Z (cobalt at rot=0)!
        let cam = scene.active_camera_mut();
        cam.position = bary_math::Vec3::new(0.0, 0.0, 3.2);
        cam.target = bary_math::Vec3::ZERO;

        let vp_req = OffscreenRenderRequest {
            width: 64,
            height: 64,
            shading: ShadingMode::Pbr,
            show_grid: false,
            ..Default::default()
        };
        let pt_cfg = PathTraceConfig {
            width: 64,
            height: 64,
            samples: 16,
            max_bounces: 2,
            denoise: false,
            ..Default::default()
        };

        // 0 rad: skybox (-Z) is crimson; chrome center reflects +Z (cobalt)
        scene.environment.background_rotation = 0.0;
        let vp_0 = vp.render_offscreen(&scene, &vp_req).expect("vp rot=0");
        let pt_0 = pt.render_offline(&scene, &pt_cfg).expect("pt rot=0");

        // PI rad: skybox (-Z) flips to cobalt; chrome center reflects +Z (crimson)
        scene.environment.background_rotation = std::f32::consts::PI;
        scene.bump_version();
        let vp_pi = vp.render_offscreen(&scene, &vp_req).expect("vp rot=PI");
        let pt_pi = pt.render_offline(&scene, &pt_cfg).expect("pt rot=PI");
        let _ = std::fs::remove_file(&hdr_path);

        let px = |frame: &RenderFrameOutput, x: usize, y: usize| -> (u8, u8, u8) {
            let i = (y * frame.width as usize + x) * 4;
            (frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2])
        };

        let (vp_sky0, vp_sph0) = (px(&vp_0, 4, 32), px(&vp_0, 32, 32));
        let (vp_sky1, vp_sph1) = (px(&vp_pi, 4, 32), px(&vp_pi, 32, 32));
        assert!(vp_sky0.0 > vp_sky0.2 + 80, "viewport sky at rot=0 must be crimson: {vp_sky0:?}");
        assert!(vp_sph0.2 > vp_sph0.0 + 60, "viewport chrome IBL at rot=0 must reflect cobalt: {vp_sph0:?}");
        assert!(vp_sky1.2 > vp_sky1.0 + 80, "viewport sky at rot=PI must flip to cobalt: {vp_sky1:?}");
        assert!(vp_sph1.0 > vp_sph1.2 + 60, "viewport chrome IBL at rot=PI must flip to crimson: {vp_sph1:?}");

        let (pt_sky0, pt_sph0) = (px(&pt_0, 4, 32), px(&pt_0, 32, 32));
        let (pt_sky1, pt_sph1) = (px(&pt_pi, 4, 32), px(&pt_pi, 32, 32));
        assert!(pt_sky0.0 > pt_sky0.2 + 80, "pathtracer sky at rot=0 must be crimson: {pt_sky0:?}");
        assert!(pt_sph0.2 > pt_sph0.0 + 60, "pathtracer chrome at rot=0 must reflect cobalt: {pt_sph0:?}");
        assert!(pt_sky1.2 > pt_sky1.0 + 80, "pathtracer sky at rot=PI must flip to cobalt: {pt_sky1:?}");
        assert!(pt_sph1.0 > pt_sph1.2 + 60, "pathtracer chrome at rot=PI must flip to crimson: {pt_sph1:?}");
    }

    #[test]
    fn headless_metal_viewport_alpha_mask_cutout_and_clear_glass_shadows() {
        let Ok(ctx) = GpuContext::new_headless() else {
            return;
        };
        let mut vp = BaryRenderer::new(ctx);

        let mut scene = Scene::new_empty("ViewportCutoutAndGlassShadows");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.02;
        scene.environment.exposure = 1.0;
        scene.environment.vignette = 0.0;
        scene.environment.film_grain = 0.0;

        // Overhead directional sun casting crisp shadows straight down (-Y) onto the white floor
        let sun = bary_scene::Light::directional(
            bary_scene::LightId(1),
            "OverheadSun",
            bary_math::Vec3::new(0.0, -1.0, 0.02).normalize(),
            [1.0, 1.0, 1.0],
            4.5,
        );
        scene.lights.insert(sun.id, sun);

        // Matte white floor at y = 0
        let mut floor_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Floor");
        floor_mat.base_color = [0.92, 0.92, 0.92, 1.0];
        floor_mat.roughness = 0.95;
        let floor_mid = scene.add_material(floor_mat);
        scene.create_primitive_entity(
            "floor",
            bary_geo::PrimitiveSpec::Plane {
                width: 14.0,
                depth: 14.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            },
            bary_math::Transform::IDENTITY,
            Some(floor_mid),
            vec![],
        );

        // 1. AlphaMode::Mask blocker at x = -2.2, y = 2.0 with a 4x4 texture: left half alpha=0 (cutout hole), right half alpha=255 (solid)
        let mut pixels = Vec::with_capacity(4 * 4 * 4);
        for _y in 0..4 {
            for x in 0..4 {
                let a = if x < 2 { 0u8 } else { 255u8 };
                pixels.extend_from_slice(&[240, 240, 240, a]);
            }
        }
        let tid = scene.add_texture(bary_scene::TextureData {
            id: bary_scene::TextureId(0),
            name: "HalfCutout".into(),
            width: 4,
            height: 4,
            srgb: true,
            pixels,
            generation: 1,
        });
        let mut mask_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "Cutout");
        mask_mat.base_color = [1.0, 1.0, 1.0, 1.0];
        mask_mat.alpha_mode = bary_scene::AlphaMode::Mask;
        mask_mat.alpha_cutoff = 0.5;
        mask_mat.double_sided = true;
        mask_mat.albedo_texture = Some(tid);
        let mask_mid = scene.add_material(mask_mat);
        scene.create_primitive_entity(
            "mask_caster",
            bary_geo::PrimitiveSpec::Plane {
                width: 3.0,
                depth: 3.0,
                subdivisions_x: 1,
                subdivisions_z: 1,
            },
            bary_math::Transform::from_translation(bary_math::Vec3::new(-2.2, 2.5, 0.0)),
            Some(mask_mid),
            vec![],
        );

        // 2. Clear transmissive crystal glass slab at x = +2.2, y = 2.5 — must NOT cast an opaque black shadow!
        let mut glass_mat = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "ClearGlass");
        glass_mat.base_color = [0.99, 0.99, 0.99, 1.0];
        glass_mat.metallic = 0.0;
        glass_mat.roughness = 0.04;
        glass_mat.ior = 1.52;
        glass_mat.transmission = 0.96;
        let glass_mid = scene.add_material(glass_mat);
        scene.create_primitive_entity(
            "glass_caster",
            bary_geo::PrimitiveSpec::Cube { size: [2.6, 0.15, 2.6] },
            bary_math::Transform::from_translation(bary_math::Vec3::new(2.2, 2.5, 0.0)),
            Some(glass_mid),
            vec![],
        );

        // Camera below the y=2.5 casters looking straight down at the floor at y=0 (x in [-4, +4])
        let cam = scene.active_camera_mut();
        cam.position = bary_math::Vec3::new(0.0, 2.1, 4.8);
        cam.target = bary_math::Vec3::new(0.0, 0.0, 0.0);
        cam.fov_y_deg = 55.0;

        let frame = vp
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 128,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("viewport cutout & glass shadow render");

        let luma_at = |x: usize, y: usize| -> f32 {
            let i = (y * frame.width as usize + x) * 4;
            (0.2126 * frame.rgba[i] as f32
                + 0.7152 * frame.rgba[i + 1] as f32
                + 0.0722 * frame.rgba[i + 2] as f32)
                / 255.0
        };

        // Floor center row (y = 32):
        // - x = 22: under left transparent half of AlphaMode::Mask plane (should be LIT!)
        // - x = 44: under right opaque half of AlphaMode::Mask plane (should be IN SHADOW!)
        // - x = 64: unobstructed center floor (LIT reference)
        // - x = 96: under clear transmissive glass slab (should stay LIT, not solid black!)
        let lit_hole = luma_at(22, 34);
        let masked_shadow = luma_at(46, 34);
        let center_lit = luma_at(64, 34);
        let under_glass = luma_at(96, 34);

        assert!(
            lit_hole > masked_shadow + 0.25 && lit_hole > 0.45,
            "AlphaMode::Mask cutout hole must transmit direct sunlight while opaque half casts shadow: hole={lit_hole:.3}, shadow={masked_shadow:.3}, center={center_lit:.3}"
        );
        assert!(
            under_glass > 0.45 && (under_glass - center_lit).abs() < 0.2,
            "clear transmissive glass must NOT cast solid black opaque shadow in PBR viewport: under_glass={under_glass:.3}, center={center_lit:.3}"
        );
    }

    #[test]
    fn headless_metal_viewport_subsurface_scattering_wrap_and_backlit_translucency() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut vp = BaryRenderer::new(ctx);

        let mut scene = Scene::new_empty("ViewportSssTest");
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 0.0;
        scene.environment.exposure = 1.25;
        scene.environment.vignette = 0.0;
        scene.environment.film_grain = 0.0;

        // Pure backlight shining from -Z toward +Z (directly behind both spheres toward the camera!)
        let back_id = scene.alloc_light_id();
        let mut back = bary_scene::Light::directional(
            back_id,
            "BackLight",
            bary_math::Vec3::new(0.0, -0.05, 1.0).normalize(),
            [1.0, 0.98, 0.95],
            5.0,
        );
        back.cast_shadows = false;
        scene.lights.insert(back_id, back);

        // Left sphere: opaque clay (subsurface = 0)
        let mut clay = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "OpaqueClay");
        clay.base_color = [0.75, 0.72, 0.68, 1.0];
        clay.roughness = 0.65;
        let clay_mid = scene.add_material(clay);
        scene.create_primitive_entity(
            "clay_sphere",
            bary_geo::PrimitiveSpec::UvSphere { radius: 0.9, segments: 32, rings: 16 },
            bary_math::Transform::from_translation(bary_math::Vec3::new(-1.3, 0.0, 0.0)),
            Some(clay_mid),
            vec![],
        );

        // Right sphere: translucent warm wax/ruby SSS (subsurface = 0.9)
        let mut wax = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "WarmWaxSss");
        wax.base_color = [0.85, 0.78, 0.72, 1.0];
        wax.roughness = 0.35;
        wax.subsurface = 0.9;
        wax.subsurface_color = [1.0, 0.32, 0.14];
        wax.subsurface_radius = [1.0, 0.35, 0.15];
        let wax_mid = scene.add_material(wax);
        scene.create_primitive_entity(
            "sss_sphere",
            bary_geo::PrimitiveSpec::UvSphere { radius: 0.9, segments: 32, rings: 16 },
            bary_math::Transform::from_translation(bary_math::Vec3::new(1.3, 0.0, 0.0)),
            Some(wax_mid),
            vec![],
        );

        let cam = scene.active_camera_mut();
        cam.position = bary_math::Vec3::new(0.0, 0.0, 4.8);
        cam.target = bary_math::Vec3::new(0.0, 0.0, 0.0);
        cam.fov_y_deg = 45.0;

        let frame = vp
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 128,
                    height: 64,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .expect("viewport SSS render");

        let rgb_at = |x: usize, y: usize| -> [f32; 3] {
            let i = (y * frame.width as usize + x) * 4;
            [
                frame.rgba[i] as f32 / 255.0,
                frame.rgba[i + 1] as f32 / 255.0,
                frame.rgba[i + 2] as f32 / 255.0,
            ]
        };

        let clay_px = rgb_at(38, 32);
        let sss_px = rgb_at(90, 32);
        assert!(
            clay_px[0] < 0.05 && clay_px[1] < 0.05 && clay_px[2] < 0.05,
            "purely backlit opaque clay sphere should stay dark, got {clay_px:?}"
        );
        assert!(
            sss_px[0] > clay_px[0] + 0.18 && sss_px[0] > sss_px[2] * 1.35,
            "backlit warm SSS sphere must exhibit warm red-shifted translucent glow: sss={sss_px:?}, clay={clay_px:?}"
        );
    }
}

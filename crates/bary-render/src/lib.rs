//! Native `wgpu` PBR Realtime Viewport, Offscreen Multi-Channel/Quad-View Renderer,
//! 3D Transform Gizmos, and (Phase 3) WGSL Compute GPU Path Tracer.

pub mod gizmo;
pub mod pathtracer;
pub mod renderer;
pub mod types;

pub use gizmo::{build_aabb_wireframe, build_gizmo_lines, build_mesh_wireframe_lines, pick_gizmo_axis};
pub use pathtracer::{CinemaAovOutput, GpuPathTracer, PathTraceConfig};
pub use renderer::{
    DEPTH_FORMAT, GpuContext, MSAA_SAMPLES, BaryRenderer, RenderError, VIEWPORT_FORMAT,
    ViewportDrawOptions, ViewportTarget,
};
pub use types::{
    GizmoAxis, GizmoMode, LineVertex, OffscreenRenderRequest, RenderFrameOutput, RenderStats,
    ShadingMode,
};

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
        let shaders: &[(&str, &str)] = &[
            ("pathtrace.wgsl", include_str!("shaders/pathtrace.wgsl")),
            ("svgf.wgsl", include_str!("shaders/svgf.wgsl")),
            ("denoise.wgsl", include_str!("shaders/denoise.wgsl")),
            ("pbr.wgsl", include_str!("shaders/pbr.wgsl")),
            ("postprocess.wgsl", include_str!("shaders/postprocess.wgsl")),
            ("shadow.wgsl", include_str!("shaders/shadow.wgsl")),
            ("sky.wgsl", include_str!("shaders/sky.wgsl")),
            ("grid.wgsl", include_str!("shaders/grid.wgsl")),
            ("gizmo.wgsl", include_str!("shaders/gizmo.wgsl")),
        ];

        for (name, src) in shaders {
            let guard = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let _module = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(name),
                source: wgpu::ShaderSource::Wgsl((*src).into()),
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
}

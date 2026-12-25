//! Native `wgpu` PBR Realtime Viewport, Offscreen Multi-Channel/Quad-View Renderer,
//! 3D Transform Gizmos, and (Phase 3) WGSL Compute GPU Path Tracer.

pub mod gizmo;
pub mod pathtracer;
pub mod renderer;
pub mod types;

pub use gizmo::{build_aabb_wireframe, build_gizmo_lines, build_mesh_wireframe_lines, pick_gizmo_axis};
pub use pathtracer::{CinemaAovOutput, GpuPathTracer, PathTraceConfig};
pub use renderer::{
    DEPTH_FORMAT, GpuContext, MSAA_SAMPLES, PrismRenderer, RenderError, VIEWPORT_FORMAT,
    ViewportDrawOptions, ViewportTarget,
};
pub use types::{
    GizmoAxis, GizmoMode, LineVertex, OffscreenRenderRequest, RenderFrameOutput, RenderStats,
    ShadingMode,
};

#[cfg(test)]
mod tests {
    use super::*;
    use prism_scene::Scene;

    #[test]
    fn headless_metal_pbr_and_quad_view_render_produce_valid_images() {
        let ctx = GpuContext::new_headless().expect("Metal/wgpu GPU context");
        let mut renderer = PrismRenderer::new(ctx);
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
}

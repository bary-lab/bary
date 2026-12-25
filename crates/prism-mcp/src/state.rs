use prism_command::CommandEngine;
use prism_render::{
    CinemaAovOutput, GpuContext, GpuPathTracer, OffscreenRenderRequest, PathTraceConfig,
    PrismRenderer, RenderFrameOutput,
};
use prism_scene::Scene;
use std::sync::{Arc, Mutex};

/// Abstraction over GPU offscreen rendering & compute path tracing so `prism-mcp`
/// can run both headlessly and embedded inside the live `prism-app` desktop workbench.
pub trait ViewportBackend: Send + Sync {
    fn render_offscreen(
        &self,
        scene: &Scene,
        request: &OffscreenRenderRequest,
    ) -> Result<RenderFrameOutput, String>;

    fn render_pathtrace(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<RenderFrameOutput, String>;

    fn render_pathtrace_aovs(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<CinemaAovOutput, String>;

    fn reset_temporal_history(&self) {}
}

/// Real `wgpu` GPU offscreen rasterizer + WGSL Compute Cinema Path Tracer backend.
pub struct GpuViewportBackend {
    renderer: Mutex<PrismRenderer>,
    pathtracer: Mutex<GpuPathTracer>,
}

impl GpuViewportBackend {
    pub fn new_headless() -> Result<Self, String> {
        let ctx = GpuContext::new_headless().map_err(|e| e.to_string())?;
        Ok(Self::from_context(ctx))
    }

    pub fn from_context(ctx: GpuContext) -> Self {
        let pathtracer = GpuPathTracer::new(ctx.clone());
        let renderer = PrismRenderer::new(ctx);
        Self {
            renderer: Mutex::new(renderer),
            pathtracer: Mutex::new(pathtracer),
        }
    }
}

impl ViewportBackend for GpuViewportBackend {
    fn render_offscreen(
        &self,
        scene: &Scene,
        request: &OffscreenRenderRequest,
    ) -> Result<RenderFrameOutput, String> {
        let mut guard = self.renderer.lock().map_err(|e| e.to_string())?;
        guard
            .render_offscreen(scene, request)
            .map_err(|e| e.to_string())
    }

    fn render_pathtrace(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<RenderFrameOutput, String> {
        let mut guard = self.pathtracer.lock().map_err(|e| e.to_string())?;
        guard.render_offline(scene, config).map_err(|e| e.to_string())
    }

    fn render_pathtrace_aovs(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<CinemaAovOutput, String> {
        let mut guard = self.pathtracer.lock().map_err(|e| e.to_string())?;
        guard
            .render_offline_aovs(scene, config)
            .map_err(|e| e.to_string())
    }

    fn reset_temporal_history(&self) {
        if let Ok(mut guard) = self.pathtracer.lock() {
            guard.reset_temporal_history();
        }
    }
}

/// Null backend used strictly in lightweight unit tests when no GPU render is needed.
pub struct NullViewportBackend;

impl ViewportBackend for NullViewportBackend {
    fn render_offscreen(
        &self,
        _scene: &Scene,
        request: &OffscreenRenderRequest,
    ) -> Result<RenderFrameOutput, String> {
        let w = request.width.max(1);
        let h = request.height.max(1);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for px in rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&[64, 96, 148, 255]);
        }
        Ok(RenderFrameOutput {
            width: w,
            height: h,
            rgba,
            render_ms: 0.1,
            draw_calls: 0,
            triangles: 0,
        })
    }

    fn render_pathtrace(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<RenderFrameOutput, String> {
        self.render_offscreen(
            scene,
            &OffscreenRenderRequest {
                width: config.width,
                height: config.height,
                ..Default::default()
            },
        )
    }

    fn render_pathtrace_aovs(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<CinemaAovOutput, String> {
        let beauty = self.render_pathtrace(scene, config)?;
        let n = beauty.rgba.len();
        Ok(CinemaAovOutput {
            albedo_rgba: vec![128u8; n],
            normal_rgba: vec![128u8; n],
            depth_rgba: vec![128u8; n],
            motion_rgba: vec![128u8; n],
            entity_id_rgba: vec![128u8; n],
            mean_luminance: beauty.mean_luminance(),
            clipped_highlight_ratio: 0.0,
            crushed_shadow_ratio: 0.0,
            beauty,
        })
    }
}

/// Shared runtime handle connecting the native Desktop Workbench UI and MCP Server.
#[derive(Clone)]
pub struct SharedEngine {
    pub engine: Arc<Mutex<CommandEngine>>,
    pub viewport: Arc<dyn ViewportBackend>,
    on_change: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl SharedEngine {
    pub fn new(
        engine: Arc<Mutex<CommandEngine>>,
        viewport: Arc<dyn ViewportBackend>,
        on_change: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        Self {
            engine,
            viewport,
            on_change,
        }
    }

    pub fn notify_changed(&self) {
        if let Some(cb) = &self.on_change {
            cb();
        }
    }
}

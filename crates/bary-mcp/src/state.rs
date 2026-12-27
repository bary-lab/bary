use crate::render_types::{
    CinemaAovOutput, OffscreenRenderRequest, PathTraceConfig, RenderFrameOutput,
};
#[cfg(feature = "gpu")]
use crate::render_types::{BaryRenderer, GpuContext, GpuPathTracer};
use bary_command::CommandEngine;
use bary_scene::Scene;
use std::sync::{Arc, Mutex, RwLock};
#[cfg(feature = "gpu")]
use std::sync::OnceLock;
use std::time::Instant;

/// Abstraction over GPU offscreen rendering & compute path tracing so `bary-mcp`
/// can run both headlessly and embedded inside the live `bary-app` desktop workbench.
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

    /// Human/machine-readable identifier for the active render backend.
    fn renderer_label(&self) -> &'static str {
        "gpu_compute_pathtracer"
    }
}

/// Real `wgpu` GPU offscreen rasterizer + WGSL Compute Cinema Path Tracer backend.
#[cfg(feature = "gpu")]
pub struct GpuViewportBackend {
    renderer: Mutex<BaryRenderer>,
    pathtracer: Mutex<GpuPathTracer>,
}

#[cfg(feature = "gpu")]
impl GpuViewportBackend {
    pub fn new_headless() -> Result<Self, String> {
        Self::new_headless_with_neural_denoiser(false)
    }

    pub fn new_headless_with_neural_denoiser(neural_denoiser: bool) -> Result<Self, String> {
        let ctx = GpuContext::new_headless().map_err(|e| e.to_string())?;
        let mut pathtracer = GpuPathTracer::new(ctx.clone());
        pathtracer.set_default_neural_denoiser(neural_denoiser);
        let renderer = BaryRenderer::new(ctx);
        Ok(Self {
            renderer: Mutex::new(renderer),
            pathtracer: Mutex::new(pathtracer),
        })
    }

    pub fn from_context(ctx: GpuContext) -> Self {
        let pathtracer = GpuPathTracer::new(ctx.clone());
        let renderer = BaryRenderer::new(ctx);
        Self {
            renderer: Mutex::new(renderer),
            pathtracer: Mutex::new(pathtracer),
        }
    }
}

#[cfg(feature = "gpu")]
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

/// Lazy GPU backend that defers `wgpu` adapter & WGSL shader compilation until the first
/// actual GPU render call — keeping `bary eval`, `bary export`, CAD scripts, and MCP startup
/// at ~10–15 ms cold start while automatically falling back to pure-CPU rendering if no GPU exists.
#[cfg(feature = "gpu")]
#[derive(Default)]
pub struct LazyGpuViewportBackend {
    inner: OnceLock<Option<GpuViewportBackend>>,
    neural_denoiser_default: bool,
}

#[cfg(feature = "gpu")]
impl LazyGpuViewportBackend {
    pub fn new() -> Self {
        Self::new_with_neural_denoiser(false)
    }

    pub fn new_with_neural_denoiser(neural_denoiser_default: bool) -> Self {
        Self {
            inner: OnceLock::new(),
            neural_denoiser_default,
        }
    }

    fn get_or_init(&self) -> Option<&GpuViewportBackend> {
        self.inner
            .get_or_init(|| {
                match GpuViewportBackend::new_headless_with_neural_denoiser(
                    self.neural_denoiser_default,
                ) {
                    Ok(gpu) => Some(gpu),
                    Err(err) => {
                        eprintln!(
                            "[bary] GPU unavailable ({err}); falling back to CPU studio renderer"
                        );
                        None
                    }
                }
            })
            .as_ref()
    }
}

#[cfg(feature = "gpu")]
impl ViewportBackend for LazyGpuViewportBackend {
    fn render_offscreen(
        &self,
        scene: &Scene,
        request: &OffscreenRenderRequest,
    ) -> Result<RenderFrameOutput, String> {
        if let Some(gpu) = self.get_or_init() {
            gpu.render_offscreen(scene, request)
        } else {
            CpuViewportBackend.render_offscreen(scene, request)
        }
    }

    fn render_pathtrace(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<RenderFrameOutput, String> {
        if let Some(gpu) = self.get_or_init() {
            gpu.render_pathtrace(scene, config)
        } else {
            CpuViewportBackend.render_pathtrace(scene, config)
        }
    }

    fn render_pathtrace_aovs(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<CinemaAovOutput, String> {
        if let Some(gpu) = self.get_or_init() {
            gpu.render_pathtrace_aovs(scene, config)
        } else {
            CpuViewportBackend.render_pathtrace_aovs(scene, config)
        }
    }

    fn reset_temporal_history(&self) {
        if let Some(Some(gpu)) = self.inner.get() {
            gpu.reset_temporal_history();
        }
    }

    fn renderer_label(&self) -> &'static str {
        match self.inner.get() {
            Some(None) => "cpu_bvh_pathtracer",
            _ => "gpu_compute_pathtracer",
        }
    }
}

/// Pure-Rust Zero-GPU Multi-Core SAH-BVH2 CPU Path Tracer + Studio Rasterizer backend
/// for `bary-lite` & headless GPU-less containers.
pub struct CpuViewportBackend;

impl ViewportBackend for CpuViewportBackend {
    fn render_offscreen(
        &self,
        scene: &Scene,
        request: &OffscreenRenderRequest,
    ) -> Result<RenderFrameOutput, String> {
        let t0 = Instant::now();
        let w = request.width.max(16);
        let h = request.height.max(16);
        let rgba = bary_io::render_cpu_studio_preview(scene, w, h, request.quad_view);
        Ok(RenderFrameOutput {
            width: w,
            height: h,
            rgba,
            render_ms: t0.elapsed().as_secs_f64() * 1000.0,
            draw_calls: scene.entities.len() as u32,
            triangles: scene.total_triangles(),
        })
    }

    fn render_pathtrace(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<RenderFrameOutput, String> {
        let t0 = Instant::now();
        let w = config.width.max(16);
        let h = config.height.max(16);
        let cam = config
            .camera_override
            .as_ref()
            .unwrap_or_else(|| scene.active_camera());
        let samples = config.samples.clamp(1, 128);
        let max_bounces = config.max_bounces.clamp(1, 8);
        let rgba = bary_io::render_cpu_pathtrace(scene, cam, w, h, samples, max_bounces, config.denoise);
        Ok(RenderFrameOutput {
            width: w,
            height: h,
            rgba,
            render_ms: t0.elapsed().as_secs_f64() * 1000.0,
            draw_calls: scene.entities.len() as u32,
            triangles: scene.total_triangles(),
        })
    }

    fn render_pathtrace_aovs(
        &self,
        scene: &Scene,
        config: &PathTraceConfig,
    ) -> Result<CinemaAovOutput, String> {
        let beauty = self.render_pathtrace(scene, config)?;
        let n = beauty.rgba.len();
        let px_n = n / 4;
        let beauty_hdr_f32: Vec<[f32; 3]> = beauty
            .rgba
            .chunks_exact(4)
            .map(|px| [px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0])
            .collect();
        Ok(CinemaAovOutput {
            albedo_rgba: beauty.rgba.clone(),
            normal_rgba: vec![128u8; n],
            depth_rgba: vec![128u8; n],
            motion_rgba: vec![128u8; n],
            entity_id_rgba: vec![128u8; n],
            albedo_f32: beauty_hdr_f32.clone(),
            beauty_hdr_f32,
            normal_f32: vec![[0.0, 1.0, 0.0]; px_n],
            depth_f32: vec![0.0; px_n],
            motion_f32: vec![[0.0, 0.0]; px_n],
            entity_id_u32: vec![0; px_n],
            mean_luminance: beauty.mean_luminance(),
            clipped_highlight_ratio: 0.0,
            crushed_shadow_ratio: 0.0,
            beauty,
        })
    }

    fn renderer_label(&self) -> &'static str {
        "cpu_bvh_pathtracer"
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
        let px_n = n / 4;
        Ok(CinemaAovOutput {
            albedo_rgba: vec![128u8; n],
            normal_rgba: vec![128u8; n],
            depth_rgba: vec![128u8; n],
            motion_rgba: vec![128u8; n],
            entity_id_rgba: vec![128u8; n],
            beauty_hdr_f32: vec![[0.25, 0.37, 0.58]; px_n],
            albedo_f32: vec![[0.5, 0.5, 0.5]; px_n],
            normal_f32: vec![[0.0, 1.0, 0.0]; px_n],
            depth_f32: vec![1.0; px_n],
            motion_f32: vec![[0.0, 0.0]; px_n],
            entity_id_u32: vec![0; px_n],
            mean_luminance: beauty.mean_luminance(),
            clipped_highlight_ratio: 0.0,
            crushed_shadow_ratio: 0.0,
            beauty,
        })
    }

    fn renderer_label(&self) -> &'static str {
        "cpu_bvh_pathtracer"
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

/// Concurrent multi-session pool giving each `Mcp-Session-Id` an isolated `CommandEngine`
/// while sharing the underlying GPU/CPU `ViewportBackend`, eliminating single-Mutex contention
/// across parallel AI agent rollouts and batch evaluation workers.
#[derive(Clone)]
pub struct SessionPool {
    default_session: SharedEngine,
    sessions: Arc<RwLock<Vec<(String, SharedEngine)>>>,
}

impl SessionPool {
    pub const DEFAULT_SESSION_ID: &'static str = "default";

    pub fn new(default_session: SharedEngine) -> Self {
        Self {
            default_session: default_session.clone(),
            sessions: Arc::new(RwLock::new(vec![(
                Self::DEFAULT_SESSION_ID.to_string(),
                default_session,
            )])),
        }
    }

    pub fn default_engine(&self) -> &SharedEngine {
        &self.default_session
    }

    /// Retrieve an existing session or lazily create an isolated empty `CommandEngine` session.
    pub fn get_or_create(&self, session_id: &str) -> SharedEngine {
        let key = session_id.trim();
        if key.is_empty() || key == Self::DEFAULT_SESSION_ID {
            return self.default_session.clone();
        }
        if let Ok(read) = self.sessions.read()
            && let Ok(idx) = read.binary_search_by(|(k, _)| k.as_str().cmp(key))
        {
            return read[idx].1.clone();
        }
        let mut write = self.sessions.write().expect("session pool rwlock poisoned");
        match write.binary_search_by(|(k, _)| k.as_str().cmp(key)) {
            Ok(idx) => write[idx].1.clone(),
            Err(pos) => {
                let fresh_engine = Arc::new(Mutex::new(CommandEngine::new(
                    Scene::new_empty(format!("Session:{key}")),
                )));
                let eng = SharedEngine::new(
                    fresh_engine,
                    Arc::clone(&self.default_session.viewport),
                    None,
                );
                write.insert(pos, (key.to_string(), eng.clone()));
                eng
            }
        }
    }

    /// Remove a non-default session to reclaim its scene and Undo memory immediately.
    pub fn remove(&self, session_id: &str) -> bool {
        let key = session_id.trim();
        if key.is_empty() || key == Self::DEFAULT_SESSION_ID {
            return false;
        }
        if let Ok(mut write) = self.sessions.write()
            && let Ok(idx) = write.binary_search_by(|(k, _)| k.as_str().cmp(key))
        {
            write.remove(idx);
            true
        } else {
            false
        }
    }

    /// Sorted list of active session identifiers.
    pub fn list_ids(&self) -> Vec<String> {
        self.sessions
            .read()
            .map(|m| m.iter().map(|(k, _)| k.clone()).collect())
            .unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.sessions.read().map(|m| m.len()).unwrap_or(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

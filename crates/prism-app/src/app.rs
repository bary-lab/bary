use crate::theme::apply_prism_theme;
use crate::workbench::WorkbenchState;
use prism_command::CommandEngine;
use prism_mcp::{GpuViewportBackend, McpDispatcher, SharedEngine, serve_http};
use prism_render::{
    GpuContext, GpuPathTracer, PrismRenderer, ShadingMode, ViewportDrawOptions, ViewportTarget,
};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowAttributes, WindowId};

#[derive(Debug, Clone)]
pub enum AppEvent {
    SceneUpdated,
}

pub struct DesktopLaunchConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub mcp_addr: SocketAddr,
    pub project_path: Option<String>,
    pub auto_orbit: bool,
}

struct GpuWindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    gpu_ctx: GpuContext,
    renderer: PrismRenderer,
    pathtracer: GpuPathTracer,
    viewport_target: ViewportTarget,
    pt_texture_id: Option<egui::TextureId>,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
}

pub struct PrismDesktopApp {
    config: DesktopLaunchConfig,
    engine: Arc<Mutex<CommandEngine>>,
    workbench: WorkbenchState,
    proxy: EventLoopProxy<AppEvent>,
    gpu: Option<GpuWindowState>,
    mcp_started: bool,
    last_frame: Instant,
    fps_smooth: f32,
}

impl PrismDesktopApp {
    pub fn run(config: DesktopLaunchConfig) -> anyhow::Result<()> {
        let mut engine = CommandEngine::studio_default();
        if let Some(ref path) = config.project_path {
            engine.load_project(path, prism_command::CommandSource::System)?;
        }

        let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
        let proxy = event_loop.create_proxy();
        let workbench = WorkbenchState::new(config.mcp_addr.to_string(), config.auto_orbit);

        let mut app = Self {
            config,
            engine: Arc::new(Mutex::new(engine)),
            workbench,
            proxy,
            gpu: None,
            mcp_started: false,
            last_frame: Instant::now(),
            fps_smooth: 60.0,
        };
        event_loop.run_app(&mut app)?;
        Ok(())
    }

    fn start_embedded_mcp(&mut self, gpu_ctx: GpuContext) {
        if self.mcp_started {
            return;
        }
        self.mcp_started = true;
        let engine = self.engine.clone();
        let addr = self.config.mcp_addr;
        let proxy = self.proxy.clone();

        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime for live MCP server");
            let backend = Arc::new(GpuViewportBackend::from_context(gpu_ctx));
            let on_change = Arc::new(move || {
                let _ = proxy.send_event(AppEvent::SceneUpdated);
            });
            let shared = SharedEngine::new(engine, backend, Some(on_change));
            let dispatcher = McpDispatcher::new(shared);
            rt.block_on(async move {
                if let Err(e) = serve_http(dispatcher, addr).await {
                    tracing::error!("Embedded Live MCP HTTP server error: {e}");
                }
            });
        });
    }

    fn render_frame(&mut self) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(1e-4, 0.25);
        self.last_frame = now;
        let inst_fps = 1.0 / dt;
        self.fps_smooth = self.fps_smooth * 0.9 + inst_fps * 0.1;

        if self.workbench.auto_orbit {
            if let Ok(mut eng) = self.engine.lock() {
                eng.scene_mut().active_camera_mut().orbit(dt * 0.45, 0.0);
            }
        }

        // Resize offscreen 3D viewport texture if the dock pane size changed
        let [vp_w, vp_h] = self.workbench.viewport_size_px;
        let vp_w = vp_w.max(64);
        let vp_h = vp_h.max(64);
        if gpu.viewport_target.width != vp_w || gpu.viewport_target.height != vp_h {
            gpu.viewport_target = ViewportTarget::new(&gpu.gpu_ctx.device, vp_w, vp_h);
            if let Some(tex_id) = self.workbench.viewport_texture_id {
                gpu.egui_renderer.update_egui_texture_from_wgpu_texture(
                    &gpu.gpu_ctx.device,
                    &gpu.viewport_target.color_view,
                    wgpu::FilterMode::Linear,
                    tex_id,
                );
            }
        }
        if self.workbench.viewport_texture_id.is_none() {
            let tex_id = gpu.egui_renderer.register_native_texture(
                &gpu.gpu_ctx.device,
                &gpu.viewport_target.color_view,
                wgpu::FilterMode::Linear,
            );
            self.workbench.viewport_texture_id = Some(tex_id);
        }

        // 1. Render 3D scene on Metal GPU (Realtime PBR Rasterizer OR Progressive Compute Path Tracer!)
        let scene_snapshot = self.engine.lock().ok().map(|e| e.scene().clone());
        if let Some(scene) = scene_snapshot {
            let cam = scene.active_camera().clone();
            if self.workbench.shading == ShadingMode::PathTrace {
                let (resized, spp) =
                    gpu.pathtracer
                        .step_progressive(&scene, &cam, vp_w, vp_h, 2, 5, true);
                if let Some(pt_view) = gpu.pathtracer.output_texture_view() {
                    if let Some(pt_id) = gpu.pt_texture_id {
                        if resized {
                            gpu.egui_renderer.update_egui_texture_from_wgpu_texture(
                                &gpu.gpu_ctx.device,
                                pt_view,
                                wgpu::FilterMode::Linear,
                                pt_id,
                            );
                        }
                        self.workbench.active_viewport_tex = Some(pt_id);
                    } else {
                        let pt_id = gpu.egui_renderer.register_native_texture(
                            &gpu.gpu_ctx.device,
                            pt_view,
                            wgpu::FilterMode::Linear,
                        );
                        gpu.pt_texture_id = Some(pt_id);
                        self.workbench.active_viewport_tex = Some(pt_id);
                    }
                }
                self.workbench.pathtrace_spp = spp;
                self.workbench.stats.adapter_name = gpu.gpu_ctx.adapter_name.clone();
                self.workbench.stats.backend = format!("{} PathTrace", gpu.gpu_ctx.backend_name);
                self.workbench.stats.draw_calls = 4;
                self.workbench.stats.triangles = scene.total_triangles();
                self.workbench.stats.frame_ms = dt * 1000.0;
                self.workbench.stats.fps = self.fps_smooth;
            } else {
                self.workbench.active_viewport_tex = self.workbench.viewport_texture_id;
                gpu.pathtracer.reset_accumulation();
                self.workbench.pathtrace_spp = 0;
                let opts = ViewportDrawOptions {
                    shading: self.workbench.shading,
                    show_grid: self.workbench.show_grid,
                    show_wireframe_overlay: self.workbench.show_wireframe_overlay,
                    selected_entity: self.workbench.selected_entity,
                    gizmo_mode: self.workbench.gizmo_mode,
                    active_gizmo_axis: self.workbench.gizmo_drag.as_ref().map(|d| d.axis),
                    extra_overlay_lines: Vec::new(),
                };
                let (draw_calls, tris) =
                    gpu.renderer
                        .render_into_target(&scene, &cam, &gpu.viewport_target, &opts);
                self.workbench.stats.adapter_name = gpu.gpu_ctx.adapter_name.clone();
                self.workbench.stats.backend = gpu.gpu_ctx.backend_name.clone();
                self.workbench.stats.draw_calls = draw_calls;
                self.workbench.stats.triangles = tris;
                self.workbench.stats.frame_ms = dt * 1000.0;
                self.workbench.stats.fps = self.fps_smooth;
            }
        }

        // 2. Build egui UI frame
        let raw_input = gpu.egui_state.take_egui_input(&gpu.window);
        let engine_ref = self.engine.clone();
        let full_output = gpu.egui_ctx.run_ui(raw_input, |ui| {
            self.workbench.draw_ui(ui, &engine_ref);
        });
        gpu.egui_state
            .handle_platform_output(&gpu.window, full_output.platform_output);

        let clipped_primitives = gpu
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        // 3. Acquire swapchain surface & composite egui (with embedded 3D viewport texture)
        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.surface.configure(&gpu.gpu_ctx.device, &gpu.surface_config);
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return,
        };

        let surface_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gpu.surface_config.width, gpu.surface_config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                gpu.egui_renderer
                    .update_texture(&gpu.gpu_ctx.device, &gpu.gpu_ctx.queue, *id, delta);
            }
        }

        let mut encoder =
            gpu.gpu_ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Prism3D Composite Encoder"),
                });

        let extra_cmds = gpu.egui_renderer.update_buffers(
            &gpu.gpu_ctx.device,
            &gpu.gpu_ctx.queue,
            &mut encoder,
            &clipped_primitives,
            &screen_desc,
        );

        {
            let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Prism3D egui Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.08,
                            g: 0.09,
                            b: 0.11,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut rpass_static = rpass.forget_lifetime();
            gpu.egui_renderer
                .render(&mut rpass_static, &clipped_primitives, &screen_desc);
        }

        let mut submits = extra_cmds;
        submits.push(encoder.finish());
        gpu.gpu_ctx.queue.submit(submits);
        gpu.gpu_ctx.queue.present(frame);

        for id in &full_output.textures_delta.free {
            gpu.egui_renderer.free_texture(id);
        }

        gpu.window.request_redraw();
    }
}

impl ApplicationHandler<AppEvent> for PrismDesktopApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title(&self.config.title)
            .with_inner_size(LogicalSize::new(self.config.width, self.config.height));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("create Prism3D native window"),
        );

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(event_loop.owned_display_handle()),
        ));
        let surface = instance
            .create_surface(window.clone())
            .expect("create wgpu surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("find Metal/Vulkan GPU adapter");

        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Prism3D Desktop GPU"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .expect("request GPU device");

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        // Prefer non-sRGB Bgra8Unorm/Rgba8Unorm so egui gamma matches exactly
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &surface_config);

        let gpu_ctx = GpuContext::from_parts(
            Arc::new(device),
            Arc::new(queue),
            info.name,
            format!("{:?}", info.backend),
        );
        let renderer = PrismRenderer::new(gpu_ctx.clone());
        let pathtracer = GpuPathTracer::new(gpu_ctx.clone());
        let viewport_target = ViewportTarget::new(&gpu_ctx.device, 1024, 720);

        let egui_ctx = egui::Context::default();
        apply_prism_theme(&egui_ctx);
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(
            &gpu_ctx.device,
            surface_config.format,
            egui_wgpu::RendererOptions::default(),
        );

        self.start_embedded_mcp(gpu_ctx.clone());

        self.gpu = Some(GpuWindowState {
            window,
            surface,
            surface_config,
            gpu_ctx,
            renderer,
            pathtracer,
            viewport_target,
            pt_texture_id: None,
            egui_ctx,
            egui_state,
            egui_renderer,
        });
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::SceneUpdated => {
                if let Some(gpu) = &self.gpu {
                    gpu.window.request_redraw();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(gpu) = self.gpu.as_mut() {
            let _ = gpu.egui_state.on_window_event(&gpu.window, &event);
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    if new_size.width > 0 && new_size.height > 0 {
                        gpu.surface_config.width = new_size.width;
                        gpu.surface_config.height = new_size.height;
                        gpu.surface
                            .configure(&gpu.gpu_ctx.device, &gpu.surface_config);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
            }
            _ => {}
        }
    }
}

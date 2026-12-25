use crate::theme::apply_bary_theme;
use crate::workbench::{DockTab, InteractionMode, WorkbenchState};
use bary_command::CommandEngine;
use bary_mcp::{GpuViewportBackend, McpDispatcher, SharedEngine};
use bary_render::{
    GpuContext, GpuPathTracer, BaryRenderer, ShadingMode, ViewportDrawOptions, ViewportTarget,
};
use bary_scene::EntityId;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowAttributes, WindowId};

#[derive(Debug, Clone)]
pub enum AppEvent {
    SceneUpdated,
    UiCommand(LiveUiCommand),
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct LiveUiCommand {
    #[serde(default)]
    pub shading: Option<ShadingMode>,
    #[serde(default)]
    pub selected_entity: Option<u64>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub focus_tab: Option<String>,
    #[serde(default)]
    pub simulating_physics: Option<bool>,
    #[serde(default)]
    pub playing_animation: Option<bool>,
}

pub struct DesktopLaunchConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub mcp_addr: SocketAddr,
    pub project_path: Option<String>,
    pub auto_orbit: bool,
    pub record_dir: Option<String>,
    pub record_fps: u32,
}

struct FrameRecorder {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
    is_bgra: bool,
    interval: Duration,
    last_capture: Instant,
    frame_index: u32,
    tx: SyncSender<(PathBuf, u32, u32, Vec<u8>)>,
    out_dir: PathBuf,
}

struct GpuWindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    is_minimized: bool,
    gpu_ctx: GpuContext,
    renderer: BaryRenderer,
    pathtracer: GpuPathTracer,
    viewport_target: ViewportTarget,
    pt_texture_id: Option<egui::TextureId>,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    recorder: Option<FrameRecorder>,
}

pub struct BaryDesktopApp {
    config: DesktopLaunchConfig,
    engine: Arc<Mutex<CommandEngine>>,
    workbench: WorkbenchState,
    proxy: EventLoopProxy<AppEvent>,
    gpu: Option<GpuWindowState>,
    mcp_started: bool,
    last_frame: Instant,
    fps_smooth: f32,
}

impl BaryDesktopApp {
    pub fn run(config: DesktopLaunchConfig) -> anyhow::Result<()> {
        let mut engine = CommandEngine::studio_default();
        if let Some(ref path) = config.project_path {
            engine.load_project(path, bary_command::CommandSource::System)?;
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
        let ui_proxy = self.proxy.clone();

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
                use axum::extract::State;
                use axum::http::StatusCode;
                use axum::routing::{get, post};
                use axum::{Json, Router};

                #[derive(Clone)]
                struct LiveServerState {
                    dispatcher: McpDispatcher,
                    ui_proxy: EventLoopProxy<AppEvent>,
                }

                let state = LiveServerState {
                    dispatcher,
                    ui_proxy,
                };
                let app = Router::new()
                    .route(
                        "/health",
                        get(|State(st): State<LiveServerState>| async move {
                            let (entities, tris, version) = st
                                .dispatcher
                                .shared()
                                .engine
                                .lock()
                                .map(|e| {
                                    (
                                        e.scene().entities.len(),
                                        e.scene().total_triangles(),
                                        e.scene().version,
                                    )
                                })
                                .unwrap_or((0, 0, 0));
                            Json(serde_json::json!({
                                "status": "ok",
                                "server": "bary-studio-mcp",
                                "protocol_version": bary_mcp::protocol::MCP_PROTOCOL_VERSION,
                                "entities": entities,
                                "triangles": tris,
                                "scene_version": version,
                            }))
                        }),
                    )
                    .route(
                        "/mcp",
                        post(|State(st): State<LiveServerState>, body: String| async move {
                            let headers = [(
                                axum::http::header::CONTENT_TYPE,
                                "application/json; charset=utf-8",
                            )];
                            match st.dispatcher.handle_raw_json(&body) {
                                Some(reply) => (StatusCode::OK, headers, reply),
                                None => (StatusCode::ACCEPTED, headers, "{}".to_string()),
                            }
                        }),
                    )
                    .route(
                        "/ui",
                        post(
                            |State(st): State<LiveServerState>,
                             Json(cmd): Json<LiveUiCommand>| async move {
                                let _ = st.ui_proxy.send_event(AppEvent::UiCommand(cmd));
                                (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
                            },
                        ),
                    )
                    .with_state(state);

                match tokio::net::TcpListener::bind(addr).await {
                    Ok(listener) => {
                        tracing::info!(
                            "Bary Studio Live MCP & Workbench Control server listening on http://{addr}/mcp"
                        );
                        if let Err(e) = axum::serve(listener, app).await {
                            tracing::error!("Live MCP server error: {e}");
                        }
                    }
                    Err(e) => tracing::error!("Failed to bind {addr}: {e}"),
                }
            });
        });
    }

    fn render_frame(&mut self) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        // Zero-size surface guard: skip rendering cleanly while window is minimized or 0x0
        let win_size = gpu.window.inner_size();
        if gpu.is_minimized
            || win_size.width == 0
            || win_size.height == 0
            || gpu.surface_config.width == 0
            || gpu.surface_config.height == 0
        {
            return;
        }

        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(1e-4, 0.25);
        self.last_frame = now;
        let inst_fps = 1.0 / dt;
        self.fps_smooth = self.fps_smooth * 0.9 + inst_fps * 0.1;

        if self.workbench.auto_orbit
            && let Ok(mut eng) = self.engine.lock() {
                eng.scene_mut().active_camera_mut().orbit(dt * 0.45, 0.0);
            }

        // Phase 4: Step live Animation Playback OR live Rigid Body / XPBD Cloth Physics!
        if self.workbench.timeline.playing_animation {
            if let Ok(mut eng) = self.engine.lock() {
                let dur = eng.scene().animation.duration.max(0.1);
                let looping = eng.scene().animation.looping;
                let mut next_t = eng.scene().animation.current_time + dt;
                if next_t > dur {
                    if looping {
                        next_t %= dur;
                    } else {
                        next_t = dur;
                        self.workbench.timeline.playing_animation = false;
                    }
                }
                eng.scene_mut().evaluate_animation(next_t);
            }
        } else if self.workbench.timeline.simulating_physics
            && let Ok(mut eng) = self.engine.lock() {
                eng.scene_mut().step_physics(dt.min(1.0 / 45.0));
            }

        // Resize offscreen 3D viewport texture if the dock pane size changed (guard 0x0!)
        let [raw_vp_w, raw_vp_h] = self.workbench.viewport_size_px;
        let viewport_visible = raw_vp_w > 0 && raw_vp_h > 0;
        let vp_w = raw_vp_w.max(64);
        let vp_h = raw_vp_h.max(64);
        if viewport_visible
            && gpu.viewport_target.resize(&gpu.gpu_ctx.device, vp_w, vp_h)
            && let Some(tex_id) = self.workbench.viewport_texture_id
        {
            gpu.egui_renderer.update_egui_texture_from_wgpu_texture(
                &gpu.gpu_ctx.device,
                &gpu.viewport_target.color_view,
                wgpu::FilterMode::Linear,
                tex_id,
            );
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
        let scene_snapshot = if viewport_visible {
            self.engine.lock().ok().map(|e| e.scene().clone())
        } else {
            None
        };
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

        // CRITICAL: Always apply egui texture allocations/updates BEFORE checking swapchain status,
        // so an early return on Outdated/Occluded never drops initial font atlas allocation!
        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                gpu.egui_renderer
                    .update_texture(&gpu.gpu_ctx.device, &gpu.gpu_ctx.queue, *id, delta);
            }
        }

        // 3. Acquire swapchain surface & composite egui (with embedded 3D viewport texture)
        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                if gpu.surface_config.width > 0 && gpu.surface_config.height > 0 {
                    gpu.surface.configure(&gpu.gpu_ctx.device, &gpu.surface_config);
                }
                for id in &full_output.textures_delta.free {
                    gpu.egui_renderer.free_texture(id);
                }
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => {
                for id in &full_output.textures_delta.free {
                    gpu.egui_renderer.free_texture(id);
                }
                return;
            }
        };

        let surface_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gpu.surface_config.width, gpu.surface_config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut encoder =
            gpu.gpu_ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Bary Studio Composite Encoder"),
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
                label: Some("Bary Studio egui Pass"),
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

        // Optional built-in lossless full-workbench Metal framebuffer recording (`--record-dir`)
        if let Some(rec) = gpu.recorder.as_mut()
            && rec.last_capture.elapsed() >= rec.interval {
                rec.last_capture = Instant::now();
                let w = gpu.surface_config.width.max(1);
                let h = gpu.surface_config.height.max(1);
                if rec.width != w || rec.height != h {
                    let tex = gpu.gpu_ctx.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("Bary Studio Workbench Record Tex"),
                        size: wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: gpu.surface_config.format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    });
                    rec.view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                    rec.tex = tex;
                    rec.width = w;
                    rec.height = h;
                }

                let unpadded_bpr = w * 4;
                let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
                let padded_bpr = unpadded_bpr.div_ceil(align) * align;
                let staging = gpu.gpu_ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("RecordStaging"),
                    size: (padded_bpr * h) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let mut rec_enc =
                    gpu.gpu_ctx
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Bary Studio Record Encoder"),
                        });
                {
                    let rpass = rec_enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Bary Studio Record Pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &rec.view,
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
                rec_enc.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &rec.tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &staging,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(padded_bpr),
                            rows_per_image: Some(h),
                        },
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                gpu.gpu_ctx.queue.submit(Some(rec_enc.finish()));
                let slice = staging.slice(..);
                let (m_tx, m_rx) = std::sync::mpsc::channel();
                slice.map_async(wgpu::MapMode::Read, move |r| {
                    let _ = m_tx.send(r);
                });
                let _ = gpu.gpu_ctx.device.poll(wgpu::PollType::wait_indefinitely());
                if m_rx.recv().ok().and_then(|r| r.ok()).is_some() {
                    if let Ok(mapped) = slice.get_mapped_range() {
                        let mut rgba = Vec::with_capacity((unpadded_bpr * h) as usize);
                        for row in 0..h as usize {
                            let off = row * padded_bpr as usize;
                            rgba.extend_from_slice(&mapped[off..off + unpadded_bpr as usize]);
                        }
                        if rec.is_bgra {
                            for px in rgba.chunks_exact_mut(4) {
                                px.swap(0, 2);
                                px[3] = 255;
                            }
                        }
                        let path = rec.out_dir.join(format!("frame_{:05}.png", rec.frame_index));
                        rec.frame_index += 1;
                        let _ = rec.tx.try_send((path, w, h, rgba));
                    }
                    staging.unmap();
                }
            }

        for id in &full_output.textures_delta.free {
            gpu.egui_renderer.free_texture(id);
        }

        gpu.window.request_redraw();
    }
}

impl ApplicationHandler<AppEvent> for BaryDesktopApp {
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
                .expect("create Bary Studio native window"),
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
        let required_limits = wgpu::Limits {
            max_storage_buffers_per_shader_stage: adapter
                .limits()
                .max_storage_buffers_per_shader_stage
                .min(16),
            ..wgpu::Limits::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Bary Studio Desktop GPU"),
            required_features: wgpu::Features::empty(),
            required_limits,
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

        let is_minimized = size.width == 0 || size.height == 0;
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
        if !is_minimized {
            surface.configure(&device, &surface_config);
        }

        let gpu_ctx = GpuContext::from_parts(
            Arc::new(device),
            Arc::new(queue),
            info.name,
            format!("{:?}", info.backend),
        );
        let renderer = BaryRenderer::new(gpu_ctx.clone());
        let pathtracer = GpuPathTracer::new(gpu_ctx.clone());
        let viewport_target = ViewportTarget::new(&gpu_ctx.device, 1024, 720);

        let egui_ctx = egui::Context::default();
        apply_bary_theme(&egui_ctx);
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

        let recorder = self.config.record_dir.as_ref().map(|dir| {
            let out_dir = PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&out_dir);
            let w = surface_config.width.max(1);
            let h = surface_config.height.max(1);
            let tex = gpu_ctx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Bary Studio Workbench Record Tex"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: surface_config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            let (tx, rx) = std::sync::mpsc::sync_channel::<(PathBuf, u32, u32, Vec<u8>)>(64);
            std::thread::spawn(move || {
                while let Ok((path, fw, fh, pixels)) = rx.recv() {
                    if let Some(img) = image::RgbaImage::from_raw(fw, fh, pixels) {
                        let _ = img.save(path);
                    }
                }
            });
            let is_bgra = matches!(
                surface_config.format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            );
            let fps = self.config.record_fps.clamp(1, 60);
            FrameRecorder {
                tex,
                view,
                width: w,
                height: h,
                is_bgra,
                interval: Duration::from_secs_f64(1.0 / fps as f64),
                last_capture: Instant::now() - Duration::from_secs(1),
                frame_index: 0,
                tx,
                out_dir,
            }
        });

        self.start_embedded_mcp(gpu_ctx.clone());

        self.gpu = Some(GpuWindowState {
            window,
            surface,
            surface_config,
            is_minimized,
            gpu_ctx,
            renderer,
            pathtracer,
            viewport_target,
            pt_texture_id: None,
            egui_ctx,
            egui_state,
            egui_renderer,
            recorder,
        });
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::SceneUpdated => {
                if let Some(gpu) = &self.gpu {
                    gpu.window.request_redraw();
                }
            }
            AppEvent::UiCommand(cmd) => {
                if let Some(sh) = cmd.shading {
                    self.workbench.shading = sh;
                }
                if let Some(eid) = cmd.selected_entity {
                    self.workbench.selected_entity = if eid == 0 { None } else { Some(EntityId(eid)) };
                }
                if let Some(m) = cmd.mode.as_deref() {
                    self.workbench.interaction_mode = match m {
                        "edit" => InteractionMode::Edit,
                        "sculpt" => InteractionMode::Sculpt,
                        _ => InteractionMode::Object,
                    };
                }
                if let Some(tab_name) = cmd.focus_tab.as_deref() {
                    let target = match tab_name {
                        "geo_nodes" => Some(DockTab::GeometryNodes),
                        "timeline" => Some(DockTab::TimelinePhysics),
                        "ai" => Some(DockTab::AiActivity),
                        _ => None,
                    };
                    if let Some(t) = target
                        && let Some(loc) = self.workbench.dock_state.find_tab(&t) {
                            let _ = self.workbench.dock_state.set_active_tab(loc);
                        }
                }
                if let Some(p) = cmd.simulating_physics {
                    self.workbench.timeline.simulating_physics = p;
                }
                if let Some(a) = cmd.playing_animation {
                    self.workbench.timeline.playing_animation = a;
                }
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
                    if new_size.width == 0 || new_size.height == 0 {
                        gpu.is_minimized = true;
                    } else {
                        gpu.is_minimized = false;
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

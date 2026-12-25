//! Native WGSL Compute GPU Path Tracer (Cycles-Class) + À-Trous Wavelet Denoiser.
//! Runs interactively in the desktop viewport (progressive accumulation) AND offline via MCP!

use crate::renderer::{GpuContext, RenderError, VIEWPORT_FORMAT};
use crate::types::RenderFrameOutput;
use bytemuck::{Pod, Zeroable};
use prism_geo::{BvhNode, MeshBvh, TriMesh};
use prism_math::Vec3;
use prism_scene::{Camera, LightKind, PbrMaterial, Scene};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;
use wgpu::util::DeviceExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathTraceConfig {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub max_bounces: u32,
    pub denoise: bool,
    pub aperture: f32,
    pub focus_distance: f32,
    pub sun_angular_deg: f32,
    pub camera_override: Option<Camera>,
}

impl Default for PathTraceConfig {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
            samples: 64,
            max_bounces: 5,
            denoise: true,
            aperture: 0.0,
            focus_distance: 6.0,
            sun_angular_deg: 2.2,
            camera_override: None,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct PtParams {
    cam_pos: [f32; 4],
    cam_forward: [f32; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4],
    ground_color: [f32; 4],
    sun_dir_color: [f32; 4],
    sun_rgb: [f32; 4],
    dims: [u32; 4],
    counts: [u32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuTri {
    v0: [f32; 4],
    e1: [f32; 4],
    e2: [f32; 4],
    n0: [f32; 4],
    n1: [f32; 4],
    n2: [f32; 4],
    uv_extra: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuPtMaterial {
    base_color: [f32; 4],
    params: [f32; 4],
    emissive: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct DenoiseParams {
    width: u32,
    height: u32,
    step_size: u32,
    final_pass: u32,
    exposure: f32,
    enable_denoise: u32,
    _pad0: u32,
    _pad1: u32,
}

struct GpuSceneBvh {
    scene_version: u64,
    node_buf: wgpu::Buffer,
    tri_buf: wgpu::Buffer,
    mat_buf: wgpu::Buffer,
    node_count: u32,
    tri_count: u32,
    mat_count: u32,
}

struct GpuAccumBuffers {
    width: u32,
    height: u32,
    accum_buf: wgpu::Buffer,
    ping_buf: wgpu::Buffer,
    pong_buf: wgpu::Buffer,
    gbuf_albedo: wgpu::Buffer,
    gbuf_normal: wgpu::Buffer,
    output_texture: wgpu::Texture,
    output_view: wgpu::TextureView,
}

/// Interactive & Offline WGSL Compute Path Tracer running natively on Metal/Vulkan/DX12.
pub struct GpuPathTracer {
    ctx: GpuContext,
    pt_bgl: wgpu::BindGroupLayout,
    pt_pipeline: wgpu::ComputePipeline,
    pt_params_buf: wgpu::Buffer,

    dn_bgl: wgpu::BindGroupLayout,
    dn_pipeline: wgpu::ComputePipeline,
    dn_params_buf: wgpu::Buffer,

    scene_bvh: Option<GpuSceneBvh>,
    accum: Option<GpuAccumBuffers>,
    accumulated_samples: u32,
    last_cam_hash: u64,
}

impl GpuPathTracer {
    pub fn new(ctx: GpuContext) -> Self {
        let device = &ctx.device;

        let pt_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Prism3D PathTrace Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/pathtrace.wgsl").into()),
        });
        let dn_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Prism3D Denoise Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/denoise.wgsl").into()),
        });

        let pt_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Prism3D PathTrace BGL"),
            entries: &[
                bgl_uniform(0),
                bgl_storage(1, true),
                bgl_storage(2, true),
                bgl_storage(3, true),
                bgl_storage(4, false),
                bgl_storage(5, false),
                bgl_storage(6, false),
            ],
        });
        let pt_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Prism3D PathTrace Layout"),
            bind_group_layouts: &[Some(&pt_bgl)],
            immediate_size: 0,
        });
        let pt_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Prism3D PathTrace Pipeline"),
            layout: Some(&pt_layout),
            module: &pt_shader,
            entry_point: Some("cs_pathtrace"),
            compilation_options: Default::default(),
            cache: None,
        });

        let dn_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Prism3D Denoise BGL"),
            entries: &[
                bgl_uniform(0),
                bgl_storage(1, true),
                bgl_storage(2, true),
                bgl_storage(3, true),
                bgl_storage(4, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: VIEWPORT_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let dn_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Prism3D Denoise Layout"),
            bind_group_layouts: &[Some(&dn_bgl)],
            immediate_size: 0,
        });
        let dn_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Prism3D Denoise Pipeline"),
            layout: Some(&dn_layout),
            module: &dn_shader,
            entry_point: Some("cs_denoise"),
            compilation_options: Default::default(),
            cache: None,
        });

        let pt_params_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("PathTraceParams"),
            size: std::mem::size_of::<PtParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let dn_params_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("DenoiseParams"),
            size: std::mem::size_of::<DenoiseParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            ctx,
            pt_bgl,
            pt_pipeline,
            pt_params_buf,
            dn_bgl,
            dn_pipeline,
            dn_params_buf,
            scene_bvh: None,
            accum: None,
            accumulated_samples: 0,
            last_cam_hash: 0,
        }
    }

    pub fn accumulated_samples(&self) -> u32 {
        self.accumulated_samples
    }

    pub fn reset_accumulation(&mut self) {
        self.accumulated_samples = 0;
    }

    pub fn output_texture_view(&self) -> Option<&wgpu::TextureView> {
        self.accum.as_ref().map(|a| &a.output_view)
    }

    pub fn output_dimensions(&self) -> Option<(u32, u32)> {
        self.accum.as_ref().map(|a| (a.width, a.height))
    }

    /// Ensure flattened world-space GPU BVH is in sync with `scene.version`.
    fn ensure_scene_bvh(&mut self, scene: &Scene) {
        let rebuild = match &self.scene_bvh {
            Some(b) => b.scene_version != scene.version,
            None => true,
        };
        if !rebuild {
            return;
        }

        // Pack materials (convert sRGB base_color to linear for physically accurate path tracing!)
        let mut mat_map = HashMap::new();
        let mut gpu_mats = Vec::new();
        let default_mat = PbrMaterial::default_clay(prism_scene::MaterialId(0), "Default");
        gpu_mats.push(pack_pt_material(&default_mat));
        for (&mid, m) in &scene.materials {
            let idx = gpu_mats.len() as u32;
            mat_map.insert(mid, idx);
            gpu_mats.push(pack_pt_material(m));
        }

        // Flatten all visible meshes into world space and tag each triangle with its material index
        let mut combined = TriMesh::new();
        let mut tri_mats: Vec<u32> = Vec::new();

        for (&eid, ent) in &scene.entities {
            if !scene.is_effectively_visible(eid) {
                continue;
            }
            let Some(mid) = ent.mesh_id else { continue };
            let Some(asset) = scene.meshes.get(&mid) else {
                continue;
            };
            let world_mesh = asset.mesh.transformed(scene.world_matrix(eid));
            let mat_idx = ent
                .material_id
                .and_then(|id| mat_map.get(&id).copied())
                .unwrap_or(0);
            let tcount = world_mesh.triangle_count();
            combined.append(&world_mesh);
            tri_mats.resize(tri_mats.len() + tcount, mat_idx);
        }

        // Build SAH Linear BVH2 over combined world mesh and reorder triangles directly into leaf order!
        let bvh = MeshBvh::build(&combined);
        let mut gpu_tris = Vec::with_capacity(bvh.tri_indices.len().max(1));
        for &ti in &bvh.tri_indices {
            let base = ti as usize * 3;
            let v0 = combined.vertices[combined.indices[base] as usize];
            let v1 = combined.vertices[combined.indices[base + 1] as usize];
            let v2 = combined.vertices[combined.indices[base + 2] as usize];
            let p0 = v0.pos();
            let e1 = v1.pos() - p0;
            let e2 = v2.pos() - p0;
            let mat_idx = tri_mats.get(ti as usize).copied().unwrap_or(0);
            gpu_tris.push(GpuTri {
                v0: [p0.x, p0.y, p0.z, 0.0],
                e1: [e1.x, e1.y, e1.z, v0.uv[0]],
                e2: [e2.x, e2.y, e2.z, v0.uv[1]],
                n0: [v0.normal[0], v0.normal[1], v0.normal[2], v1.uv[0]],
                n1: [v1.normal[0], v1.normal[1], v1.normal[2], v1.uv[1]],
                n2: [v2.normal[0], v2.normal[1], v2.normal[2], v2.uv[0]],
                uv_extra: [v2.uv[1], mat_idx as f32, 0.0, 0.0],
            });
        }
        let node_count = bvh.nodes.len() as u32;
        let tri_count = gpu_tris.len() as u32;
        let mat_count = gpu_mats.len() as u32;

        // Ensure non-empty storage buffers for empty scenes
        let nodes_slice = if bvh.nodes.is_empty() {
            vec![BvhNode {
                aabb_min: [0.0; 3],
                left_or_first: 0,
                aabb_max: [0.0; 3],
                tri_count: 0,
            }]
        } else {
            bvh.nodes
        };
        if gpu_tris.is_empty() {
            gpu_tris.push(GpuTri::zeroed());
        }

        let node_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("PT BVH Nodes"),
                contents: bytemuck::cast_slice(&nodes_slice),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let tri_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("PT Triangles"),
                contents: bytemuck::cast_slice(&gpu_tris),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let mat_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("PT Materials"),
                contents: bytemuck::cast_slice(&gpu_mats),
                usage: wgpu::BufferUsages::STORAGE,
            });

        self.scene_bvh = Some(GpuSceneBvh {
            scene_version: scene.version,
            node_buf,
            tri_buf,
            mat_buf,
            node_count,
            tri_count,
            mat_count,
        });
        self.accumulated_samples = 0;
    }

    fn ensure_accum_buffers(&mut self, width: u32, height: u32) -> bool {
        let w = width.max(16);
        let h = height.max(16);
        let recreate = match &self.accum {
            Some(a) => a.width != w || a.height != h,
            None => true,
        };
        if !recreate {
            return false;
        }
        let pixels = (w as u64) * (h as u64);
        let byte_size = pixels * 16;
        let mk_buf = |label: &str| {
            self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: byte_size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let output_texture = self.ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Prism3D PathTrace Output"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: VIEWPORT_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let output_view = output_texture.create_view(&wgpu::TextureViewDescriptor::default());

        self.accum = Some(GpuAccumBuffers {
            width: w,
            height: h,
            accum_buf: mk_buf("PT Accum"),
            ping_buf: mk_buf("PT Denoise Ping"),
            pong_buf: mk_buf("PT Denoise Pong"),
            gbuf_albedo: mk_buf("PT GBuffer Albedo"),
            gbuf_normal: mk_buf("PT GBuffer Normal"),
            output_texture,
            output_view,
        });
        self.accumulated_samples = 0;
        true
    }

    /// Execute one progressive interactive GPU path-tracing step (`spp_step` samples + À-Trous denoise)
    /// writing directly into `self.output_texture_view()`. Returns `(resized, total_samples)`.
    pub fn step_progressive(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        width: u32,
        height: u32,
        spp_step: u32,
        max_bounces: u32,
        denoise: bool,
    ) -> (bool, u32) {
        self.ensure_scene_bvh(scene);
        let resized = self.ensure_accum_buffers(width, height);
        let cam_h = hash_camera(camera);
        if cam_h != self.last_cam_hash {
            self.last_cam_hash = cam_h;
            self.accumulated_samples = 0;
        }
        self.dispatch_internal(
            scene,
            camera,
            spp_step.max(1),
            max_bounces.clamp(1, 10),
            denoise,
            0.0,
            6.0,
            2.2,
        );
        (resized, self.accumulated_samples)
    }

    /// Render a high-quality converged path-traced image to CPU RGBA8 (for MCP `pathtrace_render` & CLI).
    pub fn render_offline(
        &mut self,
        scene: &Scene,
        cfg: &PathTraceConfig,
    ) -> Result<RenderFrameOutput, RenderError> {
        let start = Instant::now();
        let w = cfg.width.max(32);
        let h = cfg.height.max(32);
        let cam = cfg
            .camera_override
            .clone()
            .unwrap_or_else(|| scene.active_camera().clone());

        self.ensure_scene_bvh(scene);
        self.ensure_accum_buffers(w, h);
        self.accumulated_samples = 0;

        // Dispatch in chunks of 8 SPP to avoid GPU watchdog timeouts even on high resolutions
        let total_spp = cfg.samples.max(1);
        let chunk = 8u32;
        let mut done = 0u32;
        while done < total_spp {
            let batch = (total_spp - done).min(chunk);
            let is_last = done + batch >= total_spp;
            self.dispatch_internal(
                scene,
                &cam,
                batch,
                cfg.max_bounces.clamp(1, 10),
                is_last && cfg.denoise,
                cfg.aperture,
                cfg.focus_distance,
                cfg.sun_angular_deg,
            );
            done += batch;
        }

        // Read back output texture
        let accum = self.accum.as_ref().unwrap();
        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;

        let staging = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("PT Readback Staging"),
            size: (padded_bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("PT Readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &accum.output_texture,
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
        self.ctx.queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = self.ctx.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| RenderError::BufferMap(e.to_string()))?
            .map_err(|e| RenderError::BufferMap(format!("{e:?}")))?;

        let data = slice
            .get_mapped_range()
            .map_err(|e| RenderError::BufferMap(format!("{e:?}")))?;
        let mut rgba = Vec::with_capacity((unpadded_bpr * h) as usize);
        for row in 0..h as usize {
            let off = row * padded_bpr as usize;
            rgba.extend_from_slice(&data[off..off + unpadded_bpr as usize]);
        }
        drop(data);
        staging.unmap();

        let tris = self
            .scene_bvh
            .as_ref()
            .map(|b| b.tri_count as usize)
            .unwrap_or(0);
        Ok(RenderFrameOutput {
            width: w,
            height: h,
            rgba,
            render_ms: start.elapsed().as_secs_f64() * 1000.0,
            draw_calls: total_spp.div_ceil(chunk),
            triangles: tris,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_internal(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        spp_step: u32,
        max_bounces: u32,
        run_denoise_resolve: bool,
        aperture: f32,
        focus_distance: f32,
        sun_angular_deg: f32,
    ) {
        let bvh = self.scene_bvh.as_ref().unwrap();
        let acc = self.accum.as_ref().unwrap();
        let w = acc.width;
        let h = acc.height;

        let forward = (camera.target - camera.position).normalize_or(Vec3::NEG_Z);
        let up_hint = if forward.dot(camera.up.normalize_or(Vec3::Y)).abs() > 0.995 {
            Vec3::Z
        } else {
            camera.up.normalize_or(Vec3::Y)
        };
        let right = forward.cross(up_hint).normalize_or(Vec3::X);
        let cam_up = right.cross(forward).normalize_or(Vec3::Y);
        let tan_half = (camera.fov_y_deg.clamp(5.0, 140.0).to_radians() * 0.5).tan();
        let aspect = w as f32 / h as f32;

        let (sun_to_light, sun_rgb, sun_intensity) = scene
            .lights
            .values()
            .find(|l| l.enabled && l.kind == LightKind::Directional)
            .map(|l| (-l.direction.normalize_or(Vec3::NEG_Y), l.color, l.intensity))
            .unwrap_or((
                -scene.environment.sun_direction.normalize_or(Vec3::NEG_Y),
                scene.environment.sun_color,
                3.0,
            ));

        let params = PtParams {
            cam_pos: [camera.position.x, camera.position.y, camera.position.z, aperture],
            cam_forward: [forward.x, forward.y, forward.z, focus_distance.max(0.2)],
            cam_right: [
                right.x * tan_half * aspect,
                right.y * tan_half * aspect,
                right.z * tan_half * aspect,
                0.0,
            ],
            cam_up: [cam_up.x * tan_half, cam_up.y * tan_half, cam_up.z * tan_half, 0.0],
            sky_zenith: [
                scene.environment.sky_zenith[0],
                scene.environment.sky_zenith[1],
                scene.environment.sky_zenith[2],
                scene.environment.ambient_intensity,
            ],
            sky_horizon: [
                scene.environment.sky_horizon[0],
                scene.environment.sky_horizon[1],
                scene.environment.sky_horizon[2],
                scene.environment.exposure,
            ],
            ground_color: [
                scene.environment.ground_color[0],
                scene.environment.ground_color[1],
                scene.environment.ground_color[2],
                sun_intensity,
            ],
            sun_dir_color: [
                sun_to_light.x,
                sun_to_light.y,
                sun_to_light.z,
                sun_angular_deg.clamp(0.1, 15.0).to_radians(),
            ],
            sun_rgb: [sun_rgb[0], sun_rgb[1], sun_rgb[2], 0.0],
            dims: [w, h, self.accumulated_samples, max_bounces],
            counts: [bvh.node_count, bvh.tri_count, bvh.mat_count, spp_step],
        };
        self.ctx
            .queue
            .write_buffer(&self.pt_params_buf, 0, bytemuck::bytes_of(&params));

        let pt_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("PT BG"),
            layout: &self.pt_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.pt_params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bvh.node_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: bvh.tri_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: bvh.mat_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: acc.accum_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: acc.gbuf_albedo.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: acc.gbuf_normal.as_entire_binding(),
                },
            ],
        });

        let wg_x = w.div_ceil(8);
        let wg_y = h.div_ceil(8);

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("PT Compute Encoder"),
            });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("PT Trace Pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pt_pipeline);
            cpass.set_bind_group(0, &pt_bg, &[]);
            cpass.dispatch_workgroups(wg_x, wg_y, 1);
        }
        self.ctx.queue.submit(Some(encoder.finish()));
        self.accumulated_samples += spp_step;

        // Multi-pass À-Trous edge-avoiding denoiser + ACES sRGB display resolve
        let steps: &[u32] = if run_denoise_resolve { &[1, 2, 4] } else { &[1] };
        for (i, &step) in steps.iter().enumerate() {
            let is_final = i + 1 == steps.len();
            let dn_params = DenoiseParams {
                width: w,
                height: h,
                step_size: step,
                final_pass: if is_final { 1 } else { 0 },
                exposure: scene.environment.exposure,
                enable_denoise: if run_denoise_resolve { 1 } else { 0 },
                _pad0: 0,
                _pad1: 0,
            };
            self.ctx
                .queue
                .write_buffer(&self.dn_params_buf, 0, bytemuck::bytes_of(&dn_params));

            let (src_b, dst_b) = match i {
                0 => (&acc.accum_buf, &acc.ping_buf),
                1 => (&acc.ping_buf, &acc.pong_buf),
                _ => (&acc.pong_buf, &acc.ping_buf),
            };
            let dn_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("PT Denoise BG"),
                layout: &self.dn_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.dn_params_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: src_b.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: acc.gbuf_albedo.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: acc.gbuf_normal.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: dst_b.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&acc.output_view),
                    },
                ],
            });
            let mut enc = self
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("PT Denoise Pass"),
                });
            {
                let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("PT Denoise"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.dn_pipeline);
                cpass.set_bind_group(0, &dn_bg, &[]);
                cpass.dispatch_workgroups(wg_x, wg_y, 1);
            }
            self.ctx.queue.submit(Some(enc.finish()));
        }
    }
}

fn bgl_uniform(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn bgl_storage(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn pack_pt_material(m: &PbrMaterial) -> GpuPtMaterial {
    let lin = |c: f32| c.max(0.0).powf(2.2);
    GpuPtMaterial {
        base_color: [
            lin(m.base_color[0]),
            lin(m.base_color[1]),
            lin(m.base_color[2]),
            m.metallic,
        ],
        params: [m.roughness.clamp(0.02, 1.0), m.ior, m.transmission, m.clearcoat],
        emissive: [
            m.emissive[0] * m.emissive_strength,
            m.emissive[1] * m.emissive_strength,
            m.emissive[2] * m.emissive_strength,
            0.0,
        ],
    }
}

fn hash_camera(c: &Camera) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in [
        c.position.x,
        c.position.y,
        c.position.z,
        c.target.x,
        c.target.y,
        c.target.z,
        c.fov_y_deg,
    ] {
        v.to_bits().hash(&mut h);
    }
    h.finish()
}

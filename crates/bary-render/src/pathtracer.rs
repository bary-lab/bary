//! Bary Studio v2.0 "Cinema Engine" — Native WGSL Compute GPU Path Tracer,
//! Two-Level TLAS+BLAS Acceleration, Power-Weighted RIS + Veach MIS,
//! SVGF Spatiotemporal Denoiser, Physical Bloom & Blender AgX Color Management.

use crate::renderer::{GpuContext, RenderError, VIEWPORT_FORMAT};
use crate::types::RenderFrameOutput;
use bytemuck::{Pod, Zeroable};
use bary_geo::{BvhNode, MeshBvh, TriMesh};
use bary_math::{Mat4, Vec3};
use bary_scene::{
    AlphaMode, Camera, EntityId, LightKind, PbrMaterial, ProceduralSurface, Scene, SkyModel,
    TextureId, ToneMapper,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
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
    /// Enable SVGF cross-frame temporal reprojection (set true for 30fps cinema video sequences!).
    #[serde(default)]
    pub temporal_reuse: bool,
    /// Optional explicit frame index for deterministic temporal seeds & film grain.
    #[serde(default)]
    pub frame_index: u32,
}

impl Default for PathTraceConfig {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
            samples: 64,
            max_bounces: 6,
            denoise: true,
            aperture: 0.0,
            focus_distance: 6.0,
            sun_angular_deg: 0.65,
            camera_override: None,
            temporal_reuse: false,
            frame_index: 0,
        }
    }
}

/// Complete multi-channel AOV bundle exported for AI Director visual diagnostics & hybrid AI video pipelines.
pub struct CinemaAovOutput {
    pub beauty: RenderFrameOutput,
    pub albedo_rgba: Vec<u8>,
    pub normal_rgba: Vec<u8>,
    pub depth_rgba: Vec<u8>,
    pub motion_rgba: Vec<u8>,
    pub entity_id_rgba: Vec<u8>,
    /// Automatic visual exposure diagnostics for AI self-critique.
    pub mean_luminance: f32,
    pub clipped_highlight_ratio: f32,
    pub crushed_shadow_ratio: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct PtParams {
    cam_pos: [f32; 4],
    cam_forward: [f32; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    prev_cam_pos: [f32; 4],
    prev_cam_fwd: [f32; 4],
    prev_cam_right: [f32; 4],
    prev_cam_up: [f32; 4],
    prev_view_proj: [[f32; 4]; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4],
    ground_color: [f32; 4],
    sun_dir_radius: [f32; 4],
    sun_rgb: [f32; 4],
    fog_params: [f32; 4],
    fog_albedo: [f32; 4],
    dims: [u32; 4],
    counts: [u32; 4],
    extra: [u32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuInstance {
    world_to_local: [[f32; 4]; 4],
    local_to_world: [[f32; 4]; 4],
    prev_local_to_world: [[f32; 4]; 4],
    meta: [u32; 4], // blas_node_offset, blas_tri_offset, mat_idx, entity_id
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuTri {
    v0: [f32; 4],  // xyz = world p0, w = u0
    e1: [f32; 4],  // xyz = world (p1 - p0), w = v0
    e2: [f32; 4],  // xyz = world (p2 - p0), w = u1
    n0: [f32; 4],  // xyz = world n0, w = v1
    n1: [f32; 4],  // xyz = world n1, w = inst_idx (as f32)
    n2: [f32; 4],  // xyz = world n2, w = mat_idx (as f32)
    uv2: [f32; 4], // x = u2, y = v2, z = 0, w = 0
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuPtTexture {
    offset: u32,
    width: u32,
    height: u32,
    flags: u32, // bit 0: sRGB -> Linear decode
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuPtMaterial {
    base_color: [f32; 4],
    params: [f32; 4],
    emissive: [f32; 4],
    sss_params: [f32; 4],
    sss_radius: [f32; 4],
    sheen_abs: [f32; 4],
    optics: [f32; 4],
    proc_meta: [f32; 4],
    proc_extra: [f32; 4],
    proc_extra2: [f32; 4], // x = dispersion, y = puddle_roughness_or_angle, z = base_alpha, w = alpha_cutoff
    tex_ids: [u32; 4],     // x = albedo, y = normal, z = metallic_roughness, w = emissive (0xFFFFFFFF = none)
    alpha_meta: [u32; 4],  // x = alpha_mode (0=Opaque, 1=Mask, 2=Blend), yzw = pad
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuPtLight {
    pos_kind: [f32; 4],
    dir_area: [f32; 4],
    u_axis_halfw: [f32; 4],
    v_axis_halfh: [f32; 4],
    color_int: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct SvgpParams {
    width: u32,
    height: u32,
    step_size: u32,
    pass_flags: u32,
    temporal_alpha: f32,
    variance_boost: f32,
    _pad0: f32,
    _pad1: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct PostParams {
    width: u32,
    height: u32,
    mode: u32,
    frame_idx: u32,
    exposure: f32,
    bloom_intensity: f32,
    bloom_threshold: f32,
    vignette: f32,
    chromatic_aberration: f32,
    film_grain: f32,
    _pad0: f32,
    _pad1: f32,
}

// Compile-time 16-byte GPU uniform & storage layout assertions (matching pathtrace/svgf/postprocess WGSL 1:1)
const _: () = assert!(std::mem::size_of::<PtParams>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuInstance>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuTri>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuPtTexture>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuPtMaterial>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuPtLight>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<SvgpParams>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<PostParams>().is_multiple_of(16));

const INVALID_TEX_ID: u32 = u32::MAX;

struct GpuSceneAccel {
    scene_version: u64,
    tex_hash: u64,
    bvh_buf: wgpu::Buffer,
    inst_buf: wgpu::Buffer,
    tri_buf: wgpu::Buffer,
    mat_buf: wgpu::Buffer,
    light_buf: wgpu::Buffer,
    tex_buf: wgpu::Buffer,
    texel_buf: wgpu::Buffer,
    bvh_node_count: u32,
    inst_count: u32,
    tri_count: u32,
    mat_count: u32,
    light_count: u32,
    total_light_power: f32,
}

struct GpuHdri {
    path: Option<String>,
    width: u32,
    height: u32,
    buf: wgpu::Buffer,
}

struct GpuAccumBuffers {
    width: u32,
    height: u32,
    accum_buf: wgpu::Buffer,
    gbuf_albedo: wgpu::Buffer,
    gbuf_normal: wgpu::Buffer,
    prev_gbuf_normal: wgpu::Buffer,
    gbuf_motion: wgpu::Buffer,
    gbuf_emission: wgpu::Buffer,
    temporal_irrad_a: wgpu::Buffer,
    temporal_irrad_b: wgpu::Buffer,
    moments_a: wgpu::Buffer,
    moments_b: wgpu::Buffer,
    atrous_ping: wgpu::Buffer,
    atrous_pong: wgpu::Buffer,
    hdr_buf: wgpu::Buffer,
    bloom_a: wgpu::Buffer,
    bloom_b: wgpu::Buffer,
    output_texture: wgpu::Texture,
    output_view: wgpu::TextureView,
    history_slot: usize,
    has_temporal_history: bool,
}

/// Interactive & Offline Cinema-Grade WGSL Compute Path Tracer running natively on Metal/Vulkan/DX12.
pub struct GpuPathTracer {
    ctx: GpuContext,
    pt_scene_bgl: wgpu::BindGroupLayout,
    pt_fb_bgl: wgpu::BindGroupLayout,
    pt_pipeline: wgpu::ComputePipeline,
    pt_params_buf: wgpu::Buffer,

    svgf_bgl: wgpu::BindGroupLayout,
    svgf_temporal_pipeline: wgpu::ComputePipeline,
    svgf_atrous_pipeline: wgpu::ComputePipeline,
    svgf_params_bufs: [wgpu::Buffer; 6],

    post_bgl: wgpu::BindGroupLayout,
    bloom_extract_pipeline: wgpu::ComputePipeline,
    bloom_blur_pipeline: wgpu::ComputePipeline,
    tonemap_pipeline: wgpu::ComputePipeline,
    post_params_bufs: [wgpu::Buffer; 4],

    prev_transforms: HashMap<EntityId, Mat4>,
    prev_camera: Option<Camera>,
    scene_accel: Option<GpuSceneAccel>,
    hdri: GpuHdri,
    accum: Option<GpuAccumBuffers>,
    accumulated_samples: u32,
    last_cam_hash: u64,
}

impl GpuPathTracer {
    pub fn new(ctx: GpuContext) -> Self {
        let device = &ctx.device;

        let pt_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Bary Studio v2 Cinema PathTrace Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/pathtrace.wgsl").into()),
        });
        let svgf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Bary Studio v2 SVGF Denoiser Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/svgf.wgsl").into()),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Bary Studio v2 Optical PostProcess & AgX Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/postprocess.wgsl").into()),
        });

        // PathTrace bind group 0 (Scene: Uniform + Flat SAH BVH + Instances + Tris + Mats + Lights + HDRI + 2D PBR Textures)
        let pt_scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("PT Scene BGL"),
            entries: &[
                bgl_uniform(0),
                bgl_storage(1, true),
                bgl_storage(2, true),
                bgl_storage(3, true),
                bgl_storage(4, true),
                bgl_storage(5, true),
                bgl_storage(6, true),
                bgl_storage(7, true),
                bgl_storage(8, true),
            ],
        });
        let pt_fb_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("PT Framebuffer BGL"),
            entries: &[
                bgl_storage(0, false),
                bgl_storage(1, false),
                bgl_storage(2, false),
                bgl_storage(3, false),
                bgl_storage(4, false),
            ],
        });
        let pt_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("PT Layout"),
            bind_group_layouts: &[Some(&pt_scene_bgl), Some(&pt_fb_bgl)],
            immediate_size: 0,
        });
        let pt_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("PT Compute Pipeline"),
            layout: Some(&pt_layout),
            module: &pt_shader,
            entry_point: Some("cs_pathtrace"),
            compilation_options: Default::default(),
            cache: None,
        });

        // SVGF Denoiser BGL & Pipelines
        let svgf_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SVGF BGL"),
            entries: &[
                bgl_uniform(0),
                bgl_storage(1, true),
                bgl_storage(2, true),
                bgl_storage(3, true),
                bgl_storage(4, true),
                bgl_storage(5, true),
                bgl_storage(6, true),
                bgl_storage(7, true),
                bgl_storage(8, true),
                bgl_storage(9, false),
                bgl_storage(10, false),
            ],
        });
        let svgf_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("SVGF Layout"),
            bind_group_layouts: &[Some(&svgf_bgl)],
            immediate_size: 0,
        });
        let svgf_temporal_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("SVGF Temporal Pipeline"),
                layout: Some(&svgf_layout),
                module: &svgf_shader,
                entry_point: Some("cs_svgf_temporal"),
                compilation_options: Default::default(),
                cache: None,
            });
        let svgf_atrous_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("SVGF Atrous Pipeline"),
                layout: Some(&svgf_layout),
                module: &svgf_shader,
                entry_point: Some("cs_svgf_atrous"),
                compilation_options: Default::default(),
                cache: None,
            });

        // Post-Processing BGL & Pipelines (Bloom Extract, Blur, AgX Tonemap Resolve)
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("PostProcess BGL"),
            entries: &[
                bgl_uniform(0),
                bgl_storage(1, true),
                bgl_storage(2, true),
                bgl_storage(3, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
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
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("PostProcess Layout"),
            bind_group_layouts: &[Some(&post_bgl)],
            immediate_size: 0,
        });
        let bloom_extract_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Bloom Extract Pipeline"),
                layout: Some(&post_layout),
                module: &post_shader,
                entry_point: Some("cs_bloom_extract"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bloom_blur_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Bloom Blur Pipeline"),
                layout: Some(&post_layout),
                module: &post_shader,
                entry_point: Some("cs_bloom_blur"),
                compilation_options: Default::default(),
                cache: None,
            });
        let tonemap_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("AgX Tonemap Resolve Pipeline"),
            layout: Some(&post_layout),
            module: &post_shader,
            entry_point: Some("cs_tonemap_resolve"),
            compilation_options: Default::default(),
            cache: None,
        });

        let pt_params_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("PtParams"),
            size: std::mem::size_of::<PtParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let svgf_params_bufs = std::array::from_fn(|i| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(if i == 0 {
                    "SvgfParams Temporal"
                } else {
                    "SvgfParams Atrous"
                }),
                size: std::mem::size_of::<SvgpParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let post_params_bufs = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("PostParams Slot"),
                size: std::mem::size_of::<PostParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });

        // 1-texel dummy HDRI buffer until a `.hdr` file is configured
        let dummy_hdri = [0.0f32; 4];
        let hdri_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Dummy HDRI"),
            contents: bytemuck::cast_slice(&dummy_hdri),
            usage: wgpu::BufferUsages::STORAGE,
        });

        Self {
            ctx,
            pt_scene_bgl,
            pt_fb_bgl,
            pt_pipeline,
            pt_params_buf,
            svgf_bgl,
            svgf_temporal_pipeline,
            svgf_atrous_pipeline,
            svgf_params_bufs,
            post_bgl,
            bloom_extract_pipeline,
            bloom_blur_pipeline,
            tonemap_pipeline,
            post_params_bufs,
            prev_transforms: HashMap::new(),
            prev_camera: None,
            scene_accel: None,
            hdri: GpuHdri {
                path: None,
                width: 0,
                height: 0,
                buf: hdri_buf,
            },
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

    /// Reset SVGF temporal history (call before starting a new video shot or after camera cut!).
    pub fn reset_temporal_history(&mut self) {
        self.prev_transforms.clear();
        self.prev_camera = None;
        if let Some(a) = self.accum.as_mut() {
            a.has_temporal_history = false;
        }
        self.accumulated_samples = 0;
    }

    pub fn output_texture_view(&self) -> Option<&wgpu::TextureView> {
        self.accum.as_ref().map(|a| &a.output_view)
    }

    pub fn output_dimensions(&self) -> Option<(u32, u32)> {
        self.accum.as_ref().map(|a| (a.width, a.height))
    }

    /// Safely resize accumulation buffers. Returns `false` as a no-op if `width == 0 || height == 0`
    /// (minimized window guard), preventing zero-sized `wgpu` storage texture validation panics.
    pub fn resize(&mut self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        self.ensure_accum_buffers(width, height)
    }

    fn ensure_hdri(&mut self, scene: &Scene) {
        if self.hdri.path == scene.environment.hdri_path {
            return;
        }
        self.hdri.path = scene.environment.hdri_path.clone();
        if let Some(path_str) = &scene.environment.hdri_path
            && let Ok((w, h, pixels)) = load_radiance_hdr(Path::new(path_str)) {
                let buf = self
                    .ctx
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Cinema HDRI"),
                        contents: bytemuck::cast_slice(&pixels),
                        usage: wgpu::BufferUsages::STORAGE,
                    });
                self.hdri.width = w;
                self.hdri.height = h;
                self.hdri.buf = buf;
                return;
            }
        self.hdri.width = 0;
        self.hdri.height = 0;
    }

    /// Sync flat world-space SAH Linear BVH2 (maximum Metal SIMD-32 occupancy, zero nested stack spill!)
    /// together with per-entity instance metadata (for 3D Motion Vectors & object-space procedural textures).
    /// Cached by `scene.version` so multi-frame camera-dolly videos have 0 ms BVH rebuild!
    fn ensure_scene_accel(&mut self, scene: &Scene, is_temporal_step: bool) {
        self.ensure_hdri(scene);

        let tex_hash = hash_scene_textures(scene);
        let rebuild = match &self.scene_accel {
            Some(a) => a.scene_version != scene.version || a.tex_hash != tex_hash,
            None => true,
        };
        if !rebuild {
            return;
        }

        // 0. Deduplicate & pack all referenced 2D PBR textures into GPU storage buffers
        let (tex_map, gpu_textures, gpu_texels) = pack_pt_textures(scene);

        // 1. Pack Principled BSDF v2 materials
        let mut mat_map = HashMap::new();
        let mut gpu_mats = Vec::new();
        let default_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Default");
        gpu_mats.push(pack_pt_material(&default_mat, &tex_map));
        for (&mid, m) in &scene.materials {
            let idx = gpu_mats.len() as u32;
            mat_map.insert(mid, idx);
            gpu_mats.push(pack_pt_material(m, &tex_map));
        }

        // 2. Flatten visible meshes into world space while recording per-triangle (inst_idx, mat_idx)
        let mut combined = TriMesh::new();
        let mut tri_meta: Vec<(u32, u32)> = Vec::new();
        let mut gpu_instances: Vec<GpuInstance> = Vec::new();
        let mut curr_transforms: HashMap<EntityId, Mat4> = HashMap::new();

        for (&eid, ent) in &scene.entities {
            if !scene.is_effectively_visible(eid) {
                continue;
            }
            let Some(mid) = ent.mesh_id else { continue };
            let Some(asset) = scene.meshes.get(&mid) else {
                continue;
            };
            let world = scene.world_matrix(eid);
            let inv_world = world.inverse();
            let prev_world = self.prev_transforms.get(&eid).copied().unwrap_or(world);
            curr_transforms.insert(eid, world);

            let mat_idx = ent
                .material_id
                .and_then(|id| mat_map.get(&id).copied())
                .unwrap_or(0);
            let inst_idx = gpu_instances.len() as u32;
            gpu_instances.push(GpuInstance {
                world_to_local: inv_world.to_cols_array_2d(),
                local_to_world: world.to_cols_array_2d(),
                prev_local_to_world: prev_world.to_cols_array_2d(),
                meta: [mat_idx, eid.0 as u32, 0, 0],
            });

            let world_mesh = asset.mesh.transformed(world);
            let tcount = world_mesh.triangle_count();
            combined.append(&world_mesh);
            tri_meta.resize(tri_meta.len() + tcount, (inst_idx, mat_idx));
        }
        if !is_temporal_step {
            self.prev_transforms = curr_transforms;
        }

        // 3. Build single flat SAH Linear BVH2 in leaf triangle order!
        let bvh = MeshBvh::build(&combined);
        let mut gpu_tris = Vec::with_capacity(bvh.tri_indices.len().max(1));
        let clean_uv = |uv: [f32; 2]| -> [f32; 2] {
            [
                if uv[0].is_finite() { uv[0] } else { 0.0 },
                if uv[1].is_finite() { uv[1] } else { 0.0 },
            ]
        };
        for &ti in &bvh.tri_indices {
            let base = ti as usize * 3;
            let v0 = combined.vertices[combined.indices[base] as usize];
            let v1 = combined.vertices[combined.indices[base + 1] as usize];
            let v2 = combined.vertices[combined.indices[base + 2] as usize];
            let p0 = v0.pos();
            let e1 = v1.pos() - p0;
            let e2 = v2.pos() - p0;
            let uv0 = clean_uv(v0.uv);
            let uv1 = clean_uv(v1.uv);
            let uv2 = clean_uv(v2.uv);
            let (inst_idx, mat_idx) = tri_meta.get(ti as usize).copied().unwrap_or((0, 0));
            gpu_tris.push(GpuTri {
                v0: [p0.x, p0.y, p0.z, uv0[0]],
                e1: [e1.x, e1.y, e1.z, uv0[1]],
                e2: [e2.x, e2.y, e2.z, uv1[0]],
                n0: [v0.normal[0], v0.normal[1], v0.normal[2], uv1[1]],
                n1: [v1.normal[0], v1.normal[1], v1.normal[2], inst_idx as f32],
                n2: [v2.normal[0], v2.normal[1], v2.normal[2], mat_idx as f32],
                uv2: [uv2[0], uv2[1], 0.0, 0.0],
            });
        }
        let bvh_node_count = bvh.nodes.len() as u32;
        let tri_count = gpu_tris.len() as u32;
        let inst_count = gpu_instances.len() as u32;

        let bvh_slice = if bvh.nodes.is_empty() {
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
        if gpu_instances.is_empty() {
            gpu_instances.push(GpuInstance::zeroed());
        }

        // 4. Pack Physical Lights + Power-Weighted CDF
        let (gpu_lights, light_count, total_light_power) = pack_pt_lights(scene);

        let bvh_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("PT Flat SAH BVH Nodes"),
                contents: bytemuck::cast_slice(&bvh_slice),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let inst_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("PT Instances"),
                contents: bytemuck::cast_slice(&gpu_instances),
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
        let light_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("PT Lights"),
                contents: bytemuck::cast_slice(&gpu_lights),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let tex_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("PT 2D Texture Metadata"),
                contents: bytemuck::cast_slice(&gpu_textures),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let texel_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("PT 2D Texture Texels"),
                contents: bytemuck::cast_slice(&gpu_texels),
                usage: wgpu::BufferUsages::STORAGE,
            });

        self.scene_accel = Some(GpuSceneAccel {
            scene_version: scene.version,
            tex_hash,
            bvh_buf,
            inst_buf,
            tri_buf,
            mat_buf,
            light_buf,
            tex_buf,
            texel_buf,
            bvh_node_count,
            inst_count,
            tri_count,
            mat_count: gpu_mats.len() as u32,
            light_count,
            total_light_power,
        });
        if !is_temporal_step {
            self.accumulated_samples = 0;
        }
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
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
        };
        let output_texture = self.ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Bary Studio Cinema Output"),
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
            gbuf_albedo: mk_buf("PT GBuffer Albedo"),
            gbuf_normal: mk_buf("PT GBuffer Normal"),
            prev_gbuf_normal: mk_buf("PT Prev GBuffer Normal"),
            gbuf_motion: mk_buf("PT GBuffer Motion"),
            gbuf_emission: mk_buf("PT GBuffer Emission"),
            temporal_irrad_a: mk_buf("SVGF Temporal A"),
            temporal_irrad_b: mk_buf("SVGF Temporal B"),
            moments_a: mk_buf("SVGF Moments A"),
            moments_b: mk_buf("SVGF Moments B"),
            atrous_ping: mk_buf("SVGF Atrous Ping"),
            atrous_pong: mk_buf("SVGF Atrous Pong"),
            hdr_buf: mk_buf("Cinema Linear HDR"),
            bloom_a: mk_buf("Cinema Bloom A"),
            bloom_b: mk_buf("Cinema Bloom B"),
            output_texture,
            output_view,
            history_slot: 0,
            has_temporal_history: false,
        });
        self.accumulated_samples = 0;
        true
    }

    /// Execute one progressive interactive GPU path-tracing step in the live desktop viewport.
    /// Zero-size (`0×0`) dimensions safely no-op without panicking `wgpu`.
    #[allow(clippy::too_many_arguments)]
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
        if width == 0 || height == 0 {
            return (false, self.accumulated_samples);
        }
        self.ensure_scene_accel(scene, false);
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
            max_bounces.clamp(1, 12),
            true,
            denoise,
            false,
            0,
            0.0,
            6.0,
            0.65,
        );
        (resized, self.accumulated_samples)
    }

    /// Render a high-quality converged Cinema Path-Traced frame (supports SVGF temporal reuse for videos!).
    /// Zero-size (`0×0`) dimensions return an empty frame cleanly without panicking `wgpu`.
    pub fn render_offline(
        &mut self,
        scene: &Scene,
        cfg: &PathTraceConfig,
    ) -> Result<RenderFrameOutput, RenderError> {
        if cfg.width == 0 || cfg.height == 0 {
            return Ok(RenderFrameOutput {
                width: 0,
                height: 0,
                rgba: Vec::new(),
                render_ms: 0.0,
                draw_calls: 0,
                triangles: 0,
            });
        }
        let start = Instant::now();
        let w = cfg.width.max(32);
        let h = cfg.height.max(32);
        let cam = cfg
            .camera_override
            .clone()
            .unwrap_or_else(|| scene.active_camera().clone());

        self.ensure_scene_accel(scene, cfg.temporal_reuse);
        self.ensure_accum_buffers(w, h);
        self.accumulated_samples = 0;

        // Dispatch in chunks of 16 SPP (halves Metal command-buffer submissions while staying watchdog-safe)
        let total_spp = cfg.samples.max(1);
        let chunk = 16u32;
        let mut done = 0u32;
        while done < total_spp {
            let batch = (total_spp - done).min(chunk);
            let is_last = done + batch >= total_spp;
            self.dispatch_internal(
                scene,
                &cam,
                batch,
                cfg.max_bounces.clamp(1, 12),
                is_last,
                cfg.denoise,
                is_last && cfg.temporal_reuse,
                cfg.frame_index,
                cfg.aperture,
                cfg.focus_distance,
                cfg.sun_angular_deg,
            );
            done += batch;
        }

        // Advance temporal state for next video frame (normal buffer already copied inside batched encoder!)
        if cfg.temporal_reuse {
            self.commit_temporal_frame(scene, &cam);
        }

        let rgba = self.readback_output_texture(w, h)?;
        let tris = self
            .scene_accel
            .as_ref()
            .map(|a| a.tri_count as usize)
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

    /// Render Beauty + full Cinema Multi-AOV channels (Albedo, Normal, Depth, MotionFlow, EntityID)
    /// plus automatic exposure & highlight clipping diagnostics for AI directors and hybrid AI video pipelines!
    pub fn render_offline_aovs(
        &mut self,
        scene: &Scene,
        cfg: &PathTraceConfig,
    ) -> Result<CinemaAovOutput, RenderError> {
        let beauty = self.render_offline(scene, cfg)?;
        let w = beauty.width;
        let h = beauty.height;
        if w == 0 || h == 0 {
            return Ok(CinemaAovOutput {
                beauty,
                albedo_rgba: Vec::new(),
                normal_rgba: Vec::new(),
                depth_rgba: Vec::new(),
                motion_rgba: Vec::new(),
                entity_id_rgba: Vec::new(),
                mean_luminance: 0.0,
                clipped_highlight_ratio: 0.0,
                crushed_shadow_ratio: 0.0,
            });
        }
        let acc = self.accum.as_ref().unwrap();

        let alb_f = readback_vec4_buffer(&self.ctx, &acc.gbuf_albedo, w, h)?;
        let nrm_f = readback_vec4_buffer(&self.ctx, &acc.gbuf_normal, w, h)?;
        let mot_f = readback_vec4_buffer(&self.ctx, &acc.gbuf_motion, w, h)?;

        let n = (w * h) as usize;
        let mut albedo_rgba = Vec::with_capacity(n * 4);
        let mut normal_rgba = Vec::with_capacity(n * 4);
        let mut depth_rgba = Vec::with_capacity(n * 4);
        let mut motion_rgba = Vec::with_capacity(n * 4);
        let mut entity_id_rgba = Vec::with_capacity(n * 4);

        for i in 0..n {
            let a = alb_f[i];
            albedo_rgba.extend_from_slice(&[
                to_srgb_u8(a[0]),
                to_srgb_u8(a[1]),
                to_srgb_u8(a[2]),
                255,
            ]);
            let nd = nrm_f[i];
            normal_rgba.extend_from_slice(&[
                ((nd[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                ((nd[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                ((nd[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
                255,
            ]);
            let d_vis = (1.0 - (nd[3] / 28.0).clamp(0.0, 1.0)).powf(1.4);
            let du = (d_vis * 255.0) as u8;
            depth_rgba.extend_from_slice(&[du, du, du, 255]);

            let m = mot_f[i];
            let mx = ((m[0] / 32.0 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            let my = ((m[1] / 32.0 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            let mag = ((m[0].hypot(m[1]) / 24.0).clamp(0.0, 1.0) * 255.0) as u8;
            motion_rgba.extend_from_slice(&[mx, my, mag, 255]);

            let eid = m[2].round() as u32;
            if eid == 0 {
                entity_id_rgba.extend_from_slice(&[0, 0, 0, 255]);
            } else {
                let r = ((eid.wrapping_mul(73) ^ 0x5A) & 0xFF) as u8;
                let g = ((eid.wrapping_mul(151) ^ 0xA5) & 0xFF) as u8;
                let b = ((eid.wrapping_mul(211) ^ 0x3C) & 0xFF) as u8;
                entity_id_rgba.extend_from_slice(&[r.max(40), g.max(40), b.max(40), 255]);
            }
        }

        // Compute AI exposure & dynamic range diagnostics from beauty frame
        let mut lum_sum = 0.0f64;
        let mut clipped = 0usize;
        let mut crushed = 0usize;
        for px in beauty.rgba.chunks_exact(4) {
            let l = (0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32) / 255.0;
            lum_sum += l as f64;
            if px[0] >= 252 && px[1] >= 252 && px[2] >= 252 {
                clipped += 1;
            }
            if l < 0.025 {
                crushed += 1;
            }
        }

        Ok(CinemaAovOutput {
            beauty,
            albedo_rgba,
            normal_rgba,
            depth_rgba,
            motion_rgba,
            entity_id_rgba,
            mean_luminance: (lum_sum / n.max(1) as f64) as f32,
            clipped_highlight_ratio: clipped as f32 / n.max(1) as f32,
            crushed_shadow_ratio: crushed as f32 / n.max(1) as f32,
        })
    }

    fn commit_temporal_frame(&mut self, scene: &Scene, cam: &Camera) {
        self.prev_camera = Some(cam.clone());
        self.prev_transforms.clear();
        for &eid in scene.entities.keys() {
            if scene.is_effectively_visible(eid) {
                self.prev_transforms.insert(eid, scene.world_matrix(eid));
            }
        }
        if let Some(acc) = self.accum.as_mut() {
            acc.history_slot = 1 - acc.history_slot;
            acc.has_temporal_history = true;
        }
    }

    fn readback_output_texture(&self, w: u32, h: u32) -> Result<Vec<u8>, RenderError> {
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
        Ok(rgba)
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_internal(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        spp_step: u32,
        max_bounces: u32,
        run_resolve: bool,
        enable_denoise: bool,
        use_temporal: bool,
        frame_index: u32,
        aperture: f32,
        focus_distance: f32,
        sun_angular_deg: f32,
    ) {
        let accel = self.scene_accel.as_ref().unwrap();
        let acc = self.accum.as_ref().unwrap();
        let w = acc.width;
        let h = acc.height;
        let aspect = w as f32 / h as f32;

        let (fwd, right_s, up_s) = camera_basis(camera, aspect);
        let prev_cam = self.prev_camera.as_ref().unwrap_or(camera);
        let (pfwd, pright_s, pup_s) = camera_basis(prev_cam, aspect);
        let prev_vp = prev_cam.view_proj(aspect);

        let (sun_to_light, sun_rgb, sun_intensity) = resolve_sun(scene);
        let sky_model_id = match scene.environment.sky_model {
            SkyModel::StudioGradient => 0.0,
            SkyModel::NishitaPhysical => 1.0,
            SkyModel::StudioSoftboxDome => 2.0,
            SkyModel::NightCityGlow => 3.0,
            SkyModel::BlackStudio => 4.0,
        };

        let params = PtParams {
            cam_pos: [camera.position.x, camera.position.y, camera.position.z, aperture],
            cam_forward: [fwd.x, fwd.y, fwd.z, focus_distance.max(0.15)],
            cam_right: [right_s.x, right_s.y, right_s.z, scene.environment.shutter_angle],
            cam_up: [up_s.x, up_s.y, up_s.z, scene.environment.bokeh_blades as f32],
            prev_cam_pos: [prev_cam.position.x, prev_cam.position.y, prev_cam.position.z, sky_model_id],
            prev_cam_fwd: [pfwd.x, pfwd.y, pfwd.z, scene.environment.turbidity],
            prev_cam_right: [pright_s.x, pright_s.y, pright_s.z, scene.environment.ozone],
            prev_cam_up: [pup_s.x, pup_s.y, pup_s.z, self.hdri.width as f32],
            prev_view_proj: prev_vp.to_cols_array_2d(),
            sky_zenith: [
                srgb_to_linear(scene.environment.sky_zenith[0]),
                srgb_to_linear(scene.environment.sky_zenith[1]),
                srgb_to_linear(scene.environment.sky_zenith[2]),
                scene.environment.ambient_intensity,
            ],
            sky_horizon: [
                srgb_to_linear(scene.environment.sky_horizon[0]),
                srgb_to_linear(scene.environment.sky_horizon[1]),
                srgb_to_linear(scene.environment.sky_horizon[2]),
                scene.environment.exposure,
            ],
            ground_color: [
                srgb_to_linear(scene.environment.ground_color[0]),
                srgb_to_linear(scene.environment.ground_color[1]),
                srgb_to_linear(scene.environment.ground_color[2]),
                sun_intensity,
            ],
            sun_dir_radius: [
                sun_to_light.x,
                sun_to_light.y,
                sun_to_light.z,
                sun_angular_deg.clamp(0.15, 15.0).to_radians(),
            ],
            sun_rgb: [sun_rgb[0], sun_rgb[1], sun_rgb[2], self.hdri.height as f32],
            fog_params: [
                scene.environment.fog_density,
                scene.environment.fog_height_falloff,
                scene.environment.fog_anisotropy,
                accel.total_light_power,
            ],
            fog_albedo: [
                srgb_to_linear(scene.environment.fog_albedo[0]),
                srgb_to_linear(scene.environment.fog_albedo[1]),
                srgb_to_linear(scene.environment.fog_albedo[2]),
                0.0,
            ],
            dims: [w, h, self.accumulated_samples, max_bounces],
            counts: [accel.bvh_node_count, accel.tri_count, accel.mat_count, spp_step],
            extra: [accel.light_count, frame_index, accel.inst_count, 0],
        };
        self.ctx
            .queue
            .write_buffer(&self.pt_params_buf, 0, bytemuck::bytes_of(&params));

        let pt_scene_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("PT Scene BG"),
            layout: &self.pt_scene_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.pt_params_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: accel.bvh_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: accel.inst_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: accel.tri_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: accel.mat_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: accel.light_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: self.hdri.buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 7, resource: accel.tex_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: accel.texel_buf.as_entire_binding() },
            ],
        });
        let pt_fb_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("PT FB BG"),
            layout: &self.pt_fb_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: acc.accum_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: acc.gbuf_albedo.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: acc.gbuf_normal.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: acc.gbuf_motion.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: acc.gbuf_emission.as_entire_binding() },
            ],
        });

        let wg_x = w.div_ceil(8);
        let wg_y = h.div_ceil(8);

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("PT Trace Encoder"),
            });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Cinema PathTrace Pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pt_pipeline);
            cpass.set_bind_group(0, &pt_scene_bg, &[]);
            cpass.set_bind_group(1, &pt_fb_bg, &[]);
            cpass.dispatch_workgroups(wg_x, wg_y, 1);
        }
        self.ctx.queue.submit(Some(encoder.finish()));
        self.accumulated_samples += spp_step;

        // Only run SVGF + Bloom + AgX resolve when requested (final chunk in offline or every progressive step)
        if !run_resolve {
            return;
        }

        // ---- Batched Single-CommandEncoder Resolve: SVGF Temporal + 5-Pass À-Trous + Bloom + AgX ----
        // Cuts Metal command-buffer submissions from 11 down to 1 per frame!
        let (prev_irrad, curr_irrad, prev_mom, curr_mom) = if acc.history_slot == 0 {
            (
                &acc.temporal_irrad_b,
                &acc.temporal_irrad_a,
                &acc.moments_b,
                &acc.moments_a,
            )
        } else {
            (
                &acc.temporal_irrad_a,
                &acc.temporal_irrad_b,
                &acc.moments_a,
                &acc.moments_b,
            )
        };

        let mut t_flags = 0u32;
        if enable_denoise && use_temporal {
            t_flags |= 4;
            if acc.has_temporal_history {
                t_flags |= 8;
            }
        }
        let temp_params = SvgpParams {
            width: w,
            height: h,
            step_size: 1,
            pass_flags: t_flags,
            temporal_alpha: 0.14,
            variance_boost: 2.2,
            _pad0: 0.0,
            _pad1: 0.0,
        };
        self.ctx.queue.write_buffer(
            &self.svgf_params_bufs[0],
            0,
            bytemuck::bytes_of(&temp_params),
        );

        let steps: &[u32] = if enable_denoise { &[1, 2, 4, 8, 16] } else { &[1] };
        for (i, &step) in steps.iter().enumerate() {
            let is_final = i + 1 == steps.len();
            let a_flags = (if enable_denoise { 2u32 } else { 0u32 })
                | if is_final { 1u32 } else { 0u32 };
            let a_params = SvgpParams {
                width: w,
                height: h,
                step_size: step,
                pass_flags: a_flags,
                temporal_alpha: 0.14,
                variance_boost: 2.4,
                _pad0: 0.0,
                _pad1: 0.0,
            };
            self.ctx.queue.write_buffer(
                &self.svgf_params_bufs[1 + i],
                0,
                bytemuck::bytes_of(&a_params),
            );
        }

        let tone_mode = match scene.environment.tone_mapper {
            ToneMapper::AgxPunchy => 0,
            ToneMapper::AgxBase => 1,
            ToneMapper::AcesFilmic => 2,
            ToneMapper::Neutral => 3,
        };
        let base_post = PostParams {
            width: w,
            height: h,
            mode: 0,
            frame_idx: frame_index,
            exposure: scene.environment.exposure,
            bloom_intensity: scene.environment.bloom_intensity,
            bloom_threshold: scene.environment.bloom_threshold,
            vignette: scene.environment.vignette,
            chromatic_aberration: scene.environment.chromatic_aberration,
            film_grain: scene.environment.film_grain,
            _pad0: 0.0,
            _pad1: 0.0,
        };
        let do_bloom = scene.environment.bloom_intensity > 0.0005;
        if do_bloom {
            self.ctx
                .queue
                .write_buffer(&self.post_params_bufs[0], 0, bytemuck::bytes_of(&base_post));
            let blur_h = PostParams { mode: 0, ..base_post };
            self.ctx
                .queue
                .write_buffer(&self.post_params_bufs[1], 0, bytemuck::bytes_of(&blur_h));
            let blur_v = PostParams { mode: 1, ..base_post };
            self.ctx
                .queue
                .write_buffer(&self.post_params_bufs[2], 0, bytemuck::bytes_of(&blur_v));
        }
        let tonemap_p = PostParams {
            mode: tone_mode,
            ..base_post
        };
        self.ctx
            .queue
            .write_buffer(&self.post_params_bufs[3], 0, bytemuck::bytes_of(&tonemap_p));

        let temp_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("SVGF Temporal BG"),
            layout: &self.svgf_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.svgf_params_bufs[0].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: acc.accum_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: prev_irrad.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: prev_mom.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: acc.prev_gbuf_normal.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: acc.gbuf_albedo.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 6, resource: acc.gbuf_normal.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 7, resource: acc.gbuf_motion.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 8, resource: acc.gbuf_emission.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 9, resource: curr_irrad.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 10, resource: curr_mom.as_entire_binding() },
            ],
        });

        let mut enc = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Cinema Batched Resolve (SVGF + Bloom + AgX)"),
            });

        // Pass 2: SVGF Temporal Reprojection + Moments/Variance
        {
            let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("SVGF Temporal"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.svgf_temporal_pipeline);
            cpass.set_bind_group(0, &temp_bg, &[]);
            cpass.dispatch_workgroups(wg_x, wg_y, 1);
        }

        // Pass 3: 5-Pass À-Trous Wavelet Denoiser (or 1-pass raw remod when denoise=false)
        for i in 0..steps.len() {
            let (src_b, dst_b) = if i == 0 {
                (curr_irrad, &acc.atrous_ping)
            } else if i % 2 == 1 {
                (&acc.atrous_ping, &acc.atrous_pong)
            } else {
                (&acc.atrous_pong, &acc.atrous_ping)
            };
            let atrous_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("SVGF Atrous BG"),
                layout: &self.svgf_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.svgf_params_bufs[1 + i].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: src_b.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: curr_mom.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: prev_mom.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: acc.prev_gbuf_normal.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 5, resource: acc.gbuf_albedo.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 6, resource: acc.gbuf_normal.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 7, resource: acc.gbuf_motion.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 8, resource: acc.gbuf_emission.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 9, resource: dst_b.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 10, resource: acc.hdr_buf.as_entire_binding() },
                ],
            });
            let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("SVGF Atrous"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.svgf_atrous_pipeline);
            cpass.set_bind_group(0, &atrous_bg, &[]);
            cpass.dispatch_workgroups(wg_x, wg_y, 1);
        }

        // Pass 4: Physical HDR Bloom + Blender AgX Punchy / Optical Resolve
        if do_bloom {
            self.encode_post_pass(
                &mut enc,
                &self.bloom_extract_pipeline,
                &self.post_params_bufs[0],
                &acc.hdr_buf,
                &acc.bloom_b,
                &acc.bloom_a,
                &acc.output_view,
                wg_x,
                wg_y,
            );
            self.encode_post_pass(
                &mut enc,
                &self.bloom_blur_pipeline,
                &self.post_params_bufs[1],
                &acc.hdr_buf,
                &acc.bloom_a,
                &acc.bloom_b,
                &acc.output_view,
                wg_x,
                wg_y,
            );
            self.encode_post_pass(
                &mut enc,
                &self.bloom_blur_pipeline,
                &self.post_params_bufs[2],
                &acc.hdr_buf,
                &acc.bloom_b,
                &acc.bloom_a,
                &acc.output_view,
                wg_x,
                wg_y,
            );
        }

        self.encode_post_pass(
            &mut enc,
            &self.tonemap_pipeline,
            &self.post_params_bufs[3],
            &acc.hdr_buf,
            &acc.bloom_a,
            &acc.bloom_b,
            &acc.output_view,
            wg_x,
            wg_y,
        );

        // Piggyback temporal normal-buffer history copy inside the exact same Metal encoder!
        if use_temporal {
            let byte_size = (w as u64) * (h as u64) * 16;
            enc.copy_buffer_to_buffer(&acc.gbuf_normal, 0, &acc.prev_gbuf_normal, 0, byte_size);
        }

        self.ctx.queue.submit(Some(enc.finish()));
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_post_pass(
        &self,
        enc: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::ComputePipeline,
        params_buf: &wgpu::Buffer,
        src_hdr: &wgpu::Buffer,
        src_bloom: &wgpu::Buffer,
        dst_buf: &wgpu::Buffer,
        out_view: &wgpu::TextureView,
        wg_x: u32,
        wg_y: u32,
    ) {
        let bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("PostProcess BG"),
            layout: &self.post_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: src_hdr.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: src_bloom.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: dst_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(out_view) },
            ],
        });
        let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Cinema PostProcess"),
            timestamp_writes: None,
        });
        cpass.set_pipeline(pipeline);
        cpass.set_bind_group(0, &bg, &[]);
        cpass.dispatch_workgroups(wg_x, wg_y, 1);
    }
}

// ============================================================================
// Helper Builders: TLAS, Materials, Power-Weighted Lights, Radiance HDR Loader
// ============================================================================

fn camera_basis(camera: &Camera, aspect: f32) -> (Vec3, Vec3, Vec3) {
    let forward = (camera.target - camera.position).normalize_or(Vec3::NEG_Z);
    let up_hint = if forward.dot(camera.up.normalize_or(Vec3::Y)).abs() > 0.995 {
        Vec3::Z
    } else {
        camera.up.normalize_or(Vec3::Y)
    };
    let right = forward.cross(up_hint).normalize_or(Vec3::X);
    let cam_up = right.cross(forward).normalize_or(Vec3::Y);
    let tan_half = (camera.fov_y_deg.clamp(5.0, 140.0).to_radians() * 0.5).tan();
    (forward, right * tan_half * aspect, cam_up * tan_half)
}

fn resolve_sun(scene: &Scene) -> (Vec3, [f32; 3], f32) {
    if let Some(l) = scene
        .lights
        .values()
        .find(|l| l.enabled && l.kind == LightKind::Directional)
    {
        return (
            -l.direction.normalize_or(Vec3::NEG_Y),
            [
                srgb_to_linear(l.color[0]),
                srgb_to_linear(l.color[1]),
                srgb_to_linear(l.color[2]),
            ],
            l.intensity,
        );
    }
    if scene.environment.sky_model == SkyModel::NishitaPhysical {
        let elev = scene.environment.sun_elevation_deg.to_radians();
        let azim = scene.environment.sun_azimuth_deg.to_radians();
        let to_sun = Vec3::new(
            elev.cos() * azim.cos(),
            elev.sin(),
            elev.cos() * azim.sin(),
        )
        .normalize_or(Vec3::Y);
        return (
            to_sun,
            [
                srgb_to_linear(scene.environment.sun_color[0]),
                srgb_to_linear(scene.environment.sun_color[1]),
                srgb_to_linear(scene.environment.sun_color[2]),
            ],
            3.5,
        );
    }
    (
        -scene.environment.sun_direction.normalize_or(Vec3::NEG_Y),
        [
            srgb_to_linear(scene.environment.sun_color[0]),
            srgb_to_linear(scene.environment.sun_color[1]),
            srgb_to_linear(scene.environment.sun_color[2]),
        ],
        if scene.lights.is_empty() { 2.8 } else { 0.0 },
    )
}

/// Physically flux-conserving area light beam spread parameters matching Blender Cycles:
/// angular profile `max(0, 1 - tan(theta) / tan(half))` normalized by exact hemisphere integral
/// `1 / (1 - half / tan(half))` so narrowing a softbox/sun-beam focuses total emitted Watts!
fn area_spread_params(spread_deg: f32) -> (f32, f32) {
    let deg = spread_deg.clamp(5.0, 180.0);
    if deg >= 178.0 {
        return (0.0, 1.0);
    }
    let half = (deg * 0.5).to_radians();
    let tan_half = half.tan().max(1e-4);
    let integral = (1.0 - half / tan_half).max(1.0 / 32.0);
    (tan_half, (1.0 / integral).min(32.0))
}

fn pack_pt_lights(scene: &Scene) -> (Vec<GpuPtLight>, u32, f32) {
    let mut out = Vec::new();
    for l in scene.lights.values() {
        if !l.enabled || l.intensity <= 1e-5 {
            continue;
        }
        let col_lin = [
            srgb_to_linear(l.color[0]) * l.intensity,
            srgb_to_linear(l.color[1]) * l.intensity,
            srgb_to_linear(l.color[2]) * l.intensity,
        ];
        let lum = 0.2126 * col_lin[0] + 0.7152 * col_lin[1] + 0.0722 * col_lin[2];
        let dir = l.direction.normalize_or(Vec3::NEG_Y);
        let up_hint = if dir.dot(l.up.normalize_or(Vec3::Y)).abs() > 0.99 {
            Vec3::Z
        } else {
            l.up.normalize_or(Vec3::Y)
        };
        let u_axis = up_hint.cross(dir).normalize_or(Vec3::X);
        let v_axis = dir.cross(u_axis).normalize_or(Vec3::Y);

        let (kind_f, area_or_r, hw, hh, power, cos_outer, cos_inner) = match l.kind {
            LightKind::Directional => (0.0, 1.0, 0.0, 0.0, (lum * 14.0).max(0.1), -1.0, 1.0),
            LightKind::Point => {
                let r = l.size[0].max(0.05);
                (1.0, r, r, r, (lum * 4.0 * std::f32::consts::PI).max(0.05), -1.0, 1.0)
            }
            LightKind::Spot => {
                let r = l.size[0].max(0.05);
                (
                    2.0,
                    r,
                    r,
                    r,
                    (lum * 3.0).max(0.05),
                    l.outer_cone_deg.to_radians().cos(),
                    l.inner_cone_deg.to_radians().cos(),
                )
            }
            LightKind::RectArea => {
                let w = l.size[0].max(0.02);
                let h = l.size[1].max(0.02);
                let area = w * h;
                let (tan_half, spread_norm) = area_spread_params(l.spread_deg);
                (3.0, area, w * 0.5, h * 0.5, (lum * area * std::f32::consts::PI).max(0.05), tan_half, spread_norm)
            }
            LightKind::DiskArea => {
                let r = (l.size[0].max(0.02)) * 0.5;
                let area = std::f32::consts::PI * r * r;
                let (tan_half, spread_norm) = area_spread_params(l.spread_deg);
                (4.0, area, r, r, (lum * area * std::f32::consts::PI).max(0.05), tan_half, spread_norm)
            }
        };

        out.push(GpuPtLight {
            pos_kind: [l.position.x, l.position.y, l.position.z, kind_f],
            dir_area: [dir.x, dir.y, dir.z, area_or_r],
            u_axis_halfw: [u_axis.x, u_axis.y, u_axis.z, hw],
            v_axis_halfh: [v_axis.x, v_axis.y, v_axis.z, hh],
            color_int: [col_lin[0], col_lin[1], col_lin[2], power],
            params: [
                0.0,
                cos_outer,
                cos_inner,
                if l.visible_to_camera { 1.0 } else { 0.0 },
            ],
        });
    }

    // Synthesize physical Nishita Sun directional light automatically when NishitaPhysical sky
    // is active and the scene does not already define an explicit enabled Directional light.
    let has_directional = scene
        .lights
        .values()
        .any(|l| l.enabled && l.intensity > 1e-5 && l.kind == LightKind::Directional);
    if !has_directional && scene.environment.sky_model == SkyModel::NishitaPhysical {
        let elev_rad = scene.environment.sun_elevation_deg.to_radians();
        let azim_rad = scene.environment.sun_azimuth_deg.to_radians();
        let to_sun = Vec3::new(
            elev_rad.cos() * azim_rad.cos(),
            elev_rad.sin(),
            elev_rad.cos() * azim_rad.sin(),
        )
        .normalize_or(Vec3::Y);
        let dir = -to_sun;
        let sun_y = to_sun.y.max(0.02);
        let air_mass = 1.0 / (sun_y + 0.15 * (sun_y * 90.0 + 3.885).max(0.5).powf(-1.253));
        let turb = scene.environment.turbidity.clamp(1.2, 10.0);
        let oz = scene.environment.ozone.clamp(0.0, 3.0);
        let beta = [
            0.058 + 0.021 * turb * 0.55 + 0.006 * oz,
            0.135 + 0.021 * turb * 0.55 + 0.018 * oz,
            0.331 + 0.021 * turb * 0.55 + 0.001 * oz,
        ];
        let sky_scale = scene.environment.ambient_intensity.max(0.25);
        // Physically calibrated top-of-atmosphere solar irradiance + Rayleigh/Mie/Ozone Beer-Lambert
        // extinction matching Blender 5.3 Multiple-Scattering Nishita Sun across Golden Hour & Daylight!
        let sun_strength = 92.0 * sky_scale;
        let col_lin = [
            srgb_to_linear(scene.environment.sun_color[0]) * (-beta[0] * air_mass * 0.88).exp() * sun_strength,
            srgb_to_linear(scene.environment.sun_color[1]) * (-beta[1] * air_mass * 0.88).exp() * sun_strength,
            srgb_to_linear(scene.environment.sun_color[2]) * (-beta[2] * air_mass * 0.88).exp() * sun_strength,
        ];
        let lum = 0.2126 * col_lin[0] + 0.7152 * col_lin[1] + 0.0722 * col_lin[2];
        let up_hint = if dir.dot(Vec3::Y).abs() > 0.99 { Vec3::Z } else { Vec3::Y };
        let u_axis = up_hint.cross(dir).normalize_or(Vec3::X);
        let v_axis = dir.cross(u_axis).normalize_or(Vec3::Y);
        out.push(GpuPtLight {
            pos_kind: [to_sun.x * 100.0, to_sun.y * 100.0, to_sun.z * 100.0, 0.0],
            dir_area: [dir.x, dir.y, dir.z, 1.0],
            u_axis_halfw: [u_axis.x, u_axis.y, u_axis.z, 0.0],
            v_axis_halfh: [v_axis.x, v_axis.y, v_axis.z, 0.0],
            color_int: [col_lin[0], col_lin[1], col_lin[2], (lum * 2.5).max(0.1)],
            params: [0.0, -1.0, 1.0, 0.0],
        });
    }

    // Build normalized power CDF for O(log N) power-weighted light sampling & RIS
    let total_power: f32 = out.iter().map(|l| l.color_int[3]).sum();
    let count = out.len() as u32;
    if total_power > 1e-6 {
        let mut acc = 0.0f32;
        for l in &mut out {
            acc += l.color_int[3] / total_power;
            l.params[0] = acc.min(1.0);
        }
        if let Some(last) = out.last_mut() {
            last.params[0] = 1.0;
        }
    }
    if out.is_empty() {
        out.push(GpuPtLight::zeroed());
    }
    (out, count, total_power.max(1e-6))
}

fn hash_scene_textures(scene: &Scene) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for (&tid, tex) in &scene.textures {
        for v in [
            tid.0,
            tex.generation,
            tex.width as u64,
            tex.height as u64,
            u64::from(tex.srgb),
            tex.pixels.len() as u64,
        ] {
            h ^= v;
            h = h.wrapping_mul(1099511628211);
        }
        // Sample up to 64 pixel bytes (all bytes for small textures) so in-place pixel edits or
        // distinct scenes with identical metadata/version never collide in the GPU texture cache.
        if !tex.pixels.is_empty() {
            let stride = (tex.pixels.len() / 64).max(1);
            let mut idx = 0usize;
            while idx < tex.pixels.len() {
                h ^= tex.pixels[idx] as u64;
                h = h.wrapping_mul(1099511628211);
                idx += stride;
            }
        }
    }
    h
}

/// Deduplicate & pack all material-referenced 2D PBR textures into two flat GPU storage buffers:
/// - `pt_textures`: per-texture `(offset, width, height, flags)` metadata (`flags & 1` = sRGB decode)
/// - `pt_texels`: packed RGBA8 pixels (`1 u32` per texel; guaranteed non-empty with 1 dummy element)
fn pack_pt_textures(scene: &Scene) -> (HashMap<TextureId, u32>, Vec<GpuPtTexture>, Vec<u32>) {
    let mut tex_map: HashMap<TextureId, u32> = HashMap::new();
    let mut gpu_textures: Vec<GpuPtTexture> = Vec::new();
    let mut gpu_texels: Vec<u32> = Vec::new();

    let mut register = |tid_opt: Option<TextureId>| {
        let Some(tid) = tid_opt else { return };
        if tex_map.contains_key(&tid) {
            return;
        }
        let Some(tex) = scene.textures.get(&tid) else {
            return;
        };
        if tex.width == 0 || tex.height == 0 {
            return;
        }
        let Some(texel_count) = (tex.width as usize).checked_mul(tex.height as usize) else {
            return;
        };
        if texel_count == 0 {
            return;
        }
        let Ok(offset) = u32::try_from(gpu_texels.len()) else {
            return;
        };
        if gpu_texels
            .len()
            .checked_add(texel_count)
            .is_none_or(|end| u32::try_from(end).is_err())
        {
            return;
        }

        gpu_texels.reserve(texel_count);
        for i in 0..texel_count {
            let base = i * 4;
            let (r, g, b, a) = if base + 3 < tex.pixels.len() {
                (
                    tex.pixels[base],
                    tex.pixels[base + 1],
                    tex.pixels[base + 2],
                    tex.pixels[base + 3],
                )
            } else {
                (255u8, 255u8, 255u8, 255u8)
            };
            let packed =
                (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24);
            gpu_texels.push(packed);
        }

        let idx = gpu_textures.len() as u32;
        gpu_textures.push(GpuPtTexture {
            offset,
            width: tex.width,
            height: tex.height,
            flags: if tex.srgb { 1u32 } else { 0u32 },
        });
        tex_map.insert(tid, idx);
    };

    for m in scene.materials.values() {
        register(m.albedo_texture);
        register(m.normal_texture);
        register(m.metallic_roughness_texture);
        register(m.emissive_texture);
    }

    if gpu_textures.is_empty() {
        gpu_textures.push(GpuPtTexture::zeroed());
    }
    if gpu_texels.is_empty() {
        gpu_texels.push(0u32);
    }
    (tex_map, gpu_textures, gpu_texels)
}

fn pack_pt_material(m: &PbrMaterial, tex_map: &HashMap<TextureId, u32>) -> GpuPtMaterial {
    let (proc_kind, scale, detail, bump, sec_col, r_var, extra2) = match &m.procedural_surface {
        ProceduralSurface::None => (0.0, 1.0, 1.0, 0.0, [0.5; 3], 0.0, 0.0),
        ProceduralSurface::MarbleVeins {
            secondary_color,
            scale,
            detail,
            bump_strength,
            roughness_variation,
        } => (1.0, *scale, *detail, *bump_strength, *secondary_color, *roughness_variation, 0.0),
        ProceduralSurface::OakWood {
            secondary_color,
            scale,
            ring_stretch,
            bump_strength,
            roughness_variation,
        } => (2.0, *scale, *ring_stretch, *bump_strength, *secondary_color, *roughness_variation, 0.0),
        ProceduralSurface::BrushedMetal {
            direction_angle,
            streak_scale,
            bump_strength,
            roughness_variation,
        } => (3.0, *streak_scale, 1.0, *bump_strength, [0.5; 3], *roughness_variation, *direction_angle),
        ProceduralSurface::WetAsphalt {
            puddle_threshold,
            puddle_roughness,
            grain_scale,
            bump_strength,
        } => (4.0, *grain_scale, 1.0, *bump_strength, [0.05; 3], *puddle_threshold, *puddle_roughness),
        ProceduralSurface::PlasterStucco {
            secondary_color,
            scale,
            bump_strength,
            roughness_variation,
        } => {
            // If secondary_color was left at the default light plaster beige on a much darker
            // material (e.g. TireRubber or dark basalt), derive harmonious tonal modulation from base_color!
            let is_default_plaster = (secondary_color[0] - 0.76).abs() < 1e-3
                && (secondary_color[1] - 0.73).abs() < 1e-3
                && (secondary_color[2] - 0.68).abs() < 1e-3;
            let base_l = 0.2126 * m.base_color[0] + 0.7152 * m.base_color[1] + 0.0722 * m.base_color[2];
            let eff_sec = if is_default_plaster && base_l < 0.45 {
                [
                    (m.base_color[0] * 1.18 + 0.008).min(1.0),
                    (m.base_color[1] * 1.18 + 0.008).min(1.0),
                    (m.base_color[2] * 1.18 + 0.008).min(1.0),
                ]
            } else {
                *secondary_color
            };
            (5.0, *scale, 1.0, *bump_strength, eff_sec, *roughness_variation, 0.0)
        }
        ProceduralSurface::FabricWeave {
            secondary_color,
            scale,
            bump_strength,
        } => {
            let is_default_fabric = (secondary_color[0] - 0.22).abs() < 1e-3
                && (secondary_color[1] - 0.18).abs() < 1e-3
                && (secondary_color[2] - 0.16).abs() < 1e-3;
            let base_l = 0.2126 * m.base_color[0] + 0.7152 * m.base_color[1] + 0.0722 * m.base_color[2];
            let eff_sec = if is_default_fabric && (base_l < 0.10 || base_l > 0.55) {
                let k = if base_l < 0.10 { 1.25 } else { 0.82 };
                [
                    (m.base_color[0] * k).min(1.0),
                    (m.base_color[1] * k).min(1.0),
                    (m.base_color[2] * k).min(1.0),
                ]
            } else {
                *secondary_color
            };
            (6.0, *scale, 1.0, *bump_strength, eff_sec, 0.0, 0.0)
        }
        ProceduralSurface::MicroScratches {
            scale,
            roughness_variation,
            bump_strength,
        } => (7.0, *scale, 1.0, *bump_strength, [0.5; 3], *roughness_variation, 0.0),
        ProceduralSurface::CarbonFiber {
            scale,
            bump_strength,
            roughness_variation,
        } => (8.0, *scale, 1.0, *bump_strength, [0.12; 3], *roughness_variation, 0.0),
        ProceduralSurface::WaterRipples {
            scale,
            bump_strength,
            choppiness,
        } => (9.0, *scale, *choppiness, *bump_strength, [0.5; 3], 0.0, 0.0),
        ProceduralSurface::GenevaStripes {
            scale,
            bump_strength,
            roughness_variation,
        } => (10.0, *scale, 1.0, *bump_strength, [0.5; 3], *roughness_variation, 0.0),
    };

    let resolve_tex = |tid: Option<TextureId>| -> u32 {
        tid.and_then(|id| tex_map.get(&id).copied())
            .unwrap_or(INVALID_TEX_ID)
    };
    let alpha_mode = match m.alpha_mode {
        AlphaMode::Opaque => 0u32,
        AlphaMode::Mask => 1u32,
        AlphaMode::Blend => 2u32,
    };

    GpuPtMaterial {
        base_color: [
            srgb_to_linear(m.base_color[0]),
            srgb_to_linear(m.base_color[1]),
            srgb_to_linear(m.base_color[2]),
            m.metallic.clamp(0.0, 1.0),
        ],
        params: [
            m.roughness.clamp(0.012, 1.0),
            m.ior.clamp(1.01, 3.0),
            m.transmission.clamp(0.0, 1.0),
            m.clearcoat.clamp(0.0, 1.0),
        ],
        emissive: [
            srgb_to_linear(m.emissive[0]) * m.emissive_strength,
            srgb_to_linear(m.emissive[1]) * m.emissive_strength,
            srgb_to_linear(m.emissive[2]) * m.emissive_strength,
            m.clearcoat_roughness.clamp(0.01, 0.8),
        ],
        sss_params: [
            srgb_to_linear(m.subsurface_color[0]),
            srgb_to_linear(m.subsurface_color[1]),
            srgb_to_linear(m.subsurface_color[2]),
            m.subsurface.clamp(0.0, 1.0),
        ],
        sss_radius: [
            m.subsurface_radius[0],
            m.subsurface_radius[1],
            m.subsurface_radius[2],
            m.anisotropy.clamp(0.0, 0.98),
        ],
        sheen_abs: [
            srgb_to_linear(m.absorption_color[0]),
            srgb_to_linear(m.absorption_color[1]),
            srgb_to_linear(m.absorption_color[2]),
            m.absorption_distance.max(0.005),
        ],
        optics: [
            srgb_to_linear(m.sheen_tint[0]),
            srgb_to_linear(m.sheen_tint[1]),
            srgb_to_linear(m.sheen_tint[2]),
            m.sheen.clamp(0.0, 1.0),
        ],
        proc_meta: [proc_kind, scale, detail, bump],
        proc_extra: [
            srgb_to_linear(sec_col[0]),
            srgb_to_linear(sec_col[1]),
            srgb_to_linear(sec_col[2]),
            r_var,
        ],
        proc_extra2: [
            m.dispersion.clamp(0.0, 0.2),
            extra2,
            m.base_color[3].clamp(0.0, 1.0),
            m.alpha_cutoff.clamp(0.0, 1.0),
        ],
        tex_ids: [
            resolve_tex(m.albedo_texture),
            resolve_tex(m.normal_texture),
            resolve_tex(m.metallic_roughness_texture),
            resolve_tex(m.emissive_texture),
        ],
        alpha_meta: [alpha_mode, 0, 0, 0],
    }
}

fn readback_vec4_buffer(
    ctx: &GpuContext,
    src: &wgpu::Buffer,
    w: u32,
    h: u32,
) -> Result<Vec<[f32; 4]>, RenderError> {
    let byte_size = (w as u64) * (h as u64) * 16;
    let staging = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("AOV Readback Staging"),
        size: byte_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("AOV Readback"),
        });
    enc.copy_buffer_to_buffer(src, 0, &staging, 0, byte_size);
    ctx.queue.submit(Some(enc.finish()));

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    let _ = ctx.device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv()
        .map_err(|e| RenderError::BufferMap(e.to_string()))?
        .map_err(|e| RenderError::BufferMap(format!("{e:?}")))?;

    let data = slice
        .get_mapped_range()
        .map_err(|e| RenderError::BufferMap(format!("{e:?}")))?;
    let floats: &[[f32; 4]] = bytemuck::cast_slice(&data);
    let out = floats.to_vec();
    drop(data);
    staging.unmap();
    Ok(out)
}

/// Pure-Rust Radiance `.hdr` (RGBE) Panorama Loader (supports both RLE and uncompressed scanlines).
fn load_radiance_hdr(path: &Path) -> Result<(u32, u32, Vec<[f32; 4]>), String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut pos = 0usize;
    // Skip header lines until empty line
    while pos < data.len() {
        let line_end = data[pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|p| pos + p)
            .unwrap_or(data.len());
        let line = std::str::from_utf8(&data[pos..line_end]).unwrap_or("").trim();
        pos = (line_end + 1).min(data.len());
        if line.is_empty() {
            break;
        }
    }
    // Parse resolution line `-Y H +X W`
    let res_end = data[pos..]
        .iter()
        .position(|&b| b == b'\n')
        .map(|p| pos + p)
        .unwrap_or(data.len());
    let res_line = std::str::from_utf8(&data[pos..res_end]).unwrap_or("").trim();
    pos = (res_end + 1).min(data.len());
    let parts: Vec<&str> = res_line.split_whitespace().collect();
    if parts.len() < 4 {
        return Err("invalid HDR resolution header".into());
    }
    let h: usize = parts[1].parse().map_err(|_| "bad HDR height")?;
    let w: usize = parts[3].parse().map_err(|_| "bad HDR width")?;
    let mut out = vec![[0.0f32; 4]; w * h];
    let mut scanline = vec![[0u8; 4]; w];

    for y in 0..h {
        if pos + 4 > data.len() {
            break;
        }
        if data[pos] == 2 && data[pos + 1] == 2 && (data[pos + 2] & 0x80) == 0 {
            // New-style RLE scanline
            let sw = ((data[pos + 2] as usize) << 8) | (data[pos + 3] as usize);
            if sw != w {
                return Err("HDR scanline width mismatch".into());
            }
            pos += 4;
            for ch in [0usize, 1, 2, 3] {
                let mut x = 0;
                while x < w && pos < data.len() {
                    let code = data[pos];
                    pos += 1;
                    if code > 128 {
                        let count = (code - 128) as usize;
                        let val = *data.get(pos).unwrap_or(&0);
                        pos += 1;
                        for _ in 0..count {
                            if x < w {
                                scanline[x][ch] = val;
                                x += 1;
                            }
                        }
                    } else {
                        let count = code as usize;
                        for _ in 0..count {
                            if x < w && pos < data.len() {
                                scanline[x][ch] = data[pos];
                                pos += 1;
                                x += 1;
                            }
                        }
                    }
                }
            }
        } else {
            for pixel in scanline.iter_mut().take(w) {
                if pos + 4 <= data.len() {
                    *pixel = [data[pos], data[pos + 1], data[pos + 2], data[pos + 3]];
                    pos += 4;
                }
            }
        }
        for x in 0..w {
            let [r, g, b, e] = scanline[x];
            let rgb = if e == 0 {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                let f = 2.0f32.powi((e as i32) - 128 - 8);
                [
                    (r as f32 + 0.5) * f,
                    (g as f32 + 0.5) * f,
                    (b as f32 + 0.5) * f,
                    1.0,
                ]
            };
            out[y * w + x] = rgb;
        }
    }
    Ok((w as u32, h as u32, out))
}

#[inline]
fn srgb_to_linear(c: f32) -> f32 {
    let x = c.clamp(0.0, 1.0);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn to_srgb_u8(c: f32) -> u8 {
    (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8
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

fn hash_camera(c: &Camera) -> u64 {
    let vals = [
        c.position.x,
        c.position.y,
        c.position.z,
        c.target.x,
        c.target.y,
        c.target.z,
        c.fov_y_deg,
    ];
    let mut h: u64 = 14695981039346656037;
    for v in vals {
        h ^= v.to_bits() as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

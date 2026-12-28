//! Bary Studio v2.0 "Cinema Engine" — Native WGSL Compute GPU Path Tracer,
//! Two-Level TLAS+BLAS Acceleration, Power-Weighted RIS + Veach MIS,
//! SVGF Spatiotemporal Denoiser, Physical Bloom & Blender AgX Color Management.

use crate::renderer::{GpuContext, RenderError, VIEWPORT_FORMAT};
use crate::types::RenderFrameOutput;
use bytemuck::{Pod, Zeroable};
use bary_geo::{BvhNode, MeshBvh, TriMesh, transform_aabb};
use bary_math::{Aabb, Mat4, Vec3};
use bary_scene::{
    AlphaMode, Camera, EntityId, LightKind, MeshId, PbrMaterial, ProceduralSurface, Scene,
    SkyModel, TextureId, ToneMapper,
};
use serde::{Deserialize, Serialize};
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
    /// Enable Intel OpenImageDenoise 2.x neural denoising (requires `bary-render/oidn`, default in `bary-pro`).
    #[serde(default)]
    pub neural_denoiser: bool,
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
            neural_denoiser: false,
        }
    }
}

/// Complete multi-channel AOV bundle exported for AI Director visual diagnostics,
/// VFX compositing (OpenEXR float32), and AI video/world-model pipelines (NumPy `.npy`).
pub struct CinemaAovOutput {
    pub beauty: RenderFrameOutput,
    pub albedo_rgba: Vec<u8>,
    pub normal_rgba: Vec<u8>,
    pub depth_rgba: Vec<u8>,
    pub motion_rgba: Vec<u8>,
    pub entity_id_rgba: Vec<u8>,
    /// Linear HDR beauty RGB (pre-tonemap) in IEEE-754 float32 `[r, g, b]` per pixel.
    pub beauty_hdr_f32: Vec<[f32; 3]>,
    /// Linear diffuse/demodulated albedo `[r, g, b]` in float32.
    pub albedo_f32: Vec<[f32; 3]>,
    /// World-space unit surface normals `[nx, ny, nz]` in `[-1, 1]` float32.
    pub normal_f32: Vec<[f32; 3]>,
    /// Exact metric linear ray depth `t` (meters) in float32.
    pub depth_f32: Vec<f32>,
    /// Exact 2D screen-space pixel motion vectors `[dx, dy]` in float32.
    pub motion_f32: Vec<[f32; 2]>,
    /// Lossless per-pixel stable `EntityId` mask (`0` = background sky/light).
    pub entity_id_u32: Vec<u32>,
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
    cam_clip: [f32; 4], // [near, far, 0.0, 0.0]
    dims: [u32; 4],
    counts: [u32; 4],
    extra: [u32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuInstance {
    // Hot traversal fields packed contiguously in bytes 0..80 (single L1/L2 cache block!)
    world_to_local: [[f32; 4]; 4],
    meta: [u32; 4], // blas_node_offset, entity_id, mat_idx, flags (bit0=neg_det, bit1=is_opaque, bits2..3=alpha_mode, bit4=has_vol_abs)
    // Cold hit-shading & motion fields (only read once on final closest hit)
    local_to_world: [[f32; 4]; 4],
    prev_local_to_world: [[f32; 4]; 4],
}

/// Hot 48-byte triangle geometry block (2.33x higher L1/L2 cache density during BVH leaf intersection).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuTriGeom {
    v0: [f32; 4], // xyz = local p0, w = u0
    e1: [f32; 4], // xyz = local (p1 - p0), w = v0
    e2: [f32; 4], // xyz = local (p2 - p0), w = u1
}

/// Cold 64-byte triangle shading block (only read once on final closest hit; never touched during shadow traversal).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuTriShade {
    n0: [f32; 4],   // xyz = local n0, w = v1
    n1: [f32; 4],   // xyz = local n1, w = u2
    n2: [f32; 4],   // xyz = local n2, w = v2
    c012: [u32; 4], // x/y/z = pack4x8unorm(v0/v1/v2 linear RGBA COLOR_0), w = 0
}

#[inline]
fn pack_rgba8_unorm(c: [f32; 4]) -> u32 {
    let ch = |v: f32| -> u32 {
        if v.is_finite() {
            (v.clamp(0.0, 1.0) * 255.0).round() as u32
        } else {
            255
        }
    };
    ch(c[0]) | (ch(c[1]) << 8) | (ch(c[2]) << 16) | (ch(c[3]) << 24)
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
    src_width: u32,
    src_height: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct RestirParams {
    width: u32,
    height: u32,
    pass_kind: u32,
    radius: u32,
    sample_idx: u32,
    spp_weight: u32,
    frame_idx: u32,
    flags: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuReservoir {
    r0: [f32; 4],
    r1: [f32; 4],
    surf_pos: [f32; 4],
    surf_nrm: [f32; 4],
    surf_alb: [f32; 4],
    surf_meta: [f32; 4],
}

// Compile-time 16-byte GPU uniform & storage layout assertions (matching pathtrace/svgf/postprocess WGSL 1:1)
const _: () = assert!(std::mem::size_of::<PtParams>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuInstance>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuTriGeom>() == 48);
const _: () = assert!(std::mem::size_of::<GpuTriShade>() == 64);
const _: () = assert!(std::mem::size_of::<GpuPtTexture>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuPtMaterial>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuPtLight>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<SvgpParams>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<PostParams>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<RestirParams>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuReservoir>().is_multiple_of(16));

const INVALID_TEX_ID: u32 = u32::MAX;
const MAX_EMISSIVE_CDF_TRIS: usize = 8192;
const SKY_CDF_W: usize = 256;
const SKY_CDF_H: usize = 128;
const SKY_CDF_LEN: usize = SKY_CDF_H + SKY_CDF_H * SKY_CDF_W + 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct BlasKey {
    mesh_id: MeshId,
    generation: u64,
    vert_count: usize,
    idx_count: usize,
    geom_fp: u64,
}

struct CachedBlas {
    bvh: MeshBvh,
    local_geom: Vec<GpuTriGeom>,
    local_shade: Vec<GpuTriShade>,
    local_aabb: Aabb,
}

struct GpuSceneAccel {
    scene_version: u64,
    scene_fingerprint: u64,
    tex_hash: u64,
    blas_keys: Vec<BlasKey>,
    bvh_buf: wgpu::Buffer,
    inst_buf: wgpu::Buffer,
    tri_buf: wgpu::Buffer,
    mat_buf: wgpu::Buffer,
    light_buf: wgpu::Buffer,
    tex_buf: wgpu::Buffer,
    texel_buf: wgpu::Buffer,
    sky_cdf_buf: wgpu::Buffer,
    tlas_node_count: u32,
    bvh_node_count: u32,
    inst_count: u32,
    tri_count: u32,
    instanced_tri_count: usize,
    mat_count: u32,
    light_count: u32,
    emissive_light_count: u32,
    has_area_lights: bool,
    total_light_power: f32,
}

struct GpuHdri {
    path: Option<String>,
    width: u32,
    height: u32,
    pixels: Vec<[f32; 4]>,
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
    res_ping: wgpu::Buffer,
    res_pong: wgpu::Buffer,
    res_prev: wgpu::Buffer,
    temporal_irrad_a: wgpu::Buffer,
    temporal_irrad_b: wgpu::Buffer,
    moments_a: wgpu::Buffer,
    moments_b: wgpu::Buffer,
    atrous_ping: wgpu::Buffer,
    atrous_pong: wgpu::Buffer,
    hdr_buf: wgpu::Buffer,
    bloom_a: wgpu::Buffer,
    bloom_mips: Vec<(u32, u32, wgpu::Buffer)>,
    bloom_extra_hidpi: usize,
    output_texture: wgpu::Texture,
    output_view: wgpu::TextureView,
    output_staging: wgpu::Buffer,
    output_padded_bpr: u32,
    #[cfg(feature = "oidn")]
    oidn_staging: wgpu::Buffer,
    #[cfg(feature = "oidn")]
    oidn_out_hdr: Vec<[f32; 4]>,
    history_slot: usize,
    has_temporal_history: bool,
    has_restir_history: bool,
}

/// Interactive & Offline Cinema-Grade WGSL Compute Path Tracer running natively on Metal/Vulkan/DX12.
pub struct GpuPathTracer {
    ctx: GpuContext,
    pt_scene_bgl: wgpu::BindGroupLayout,
    pt_fb_bgl: wgpu::BindGroupLayout,
    pt_pipeline: wgpu::ComputePipeline,
    pt_params_buf: wgpu::Buffer,

    restir_fb_bgl: wgpu::BindGroupLayout,
    restir_bgl: wgpu::BindGroupLayout,
    restir_init_pipeline: wgpu::ComputePipeline,
    restir_spatial_pipeline: wgpu::ComputePipeline,
    restir_params_bufs: [wgpu::Buffer; 6],

    svgf_bgl: wgpu::BindGroupLayout,
    svgf_temporal_pipeline: wgpu::ComputePipeline,
    svgf_atrous_pipeline: wgpu::ComputePipeline,
    svgf_params_bufs: [wgpu::Buffer; 6],

    post_bgl: wgpu::BindGroupLayout,
    bloom_extract_pipeline: wgpu::ComputePipeline,
    bloom_downsample_pipeline: wgpu::ComputePipeline,
    bloom_upsample_pipeline: wgpu::ComputePipeline,
    tonemap_pipeline: wgpu::ComputePipeline,
    post_params_bufs: [wgpu::Buffer; 16],

    prev_transforms: Vec<(EntityId, Mat4)>,
    prev_camera: Option<Camera>,
    blas_cache: Vec<(BlasKey, CachedBlas)>,
    blas_build_count: u64,
    tlas_build_count: u64,
    scene_accel: Option<GpuSceneAccel>,
    hdri: GpuHdri,
    accum: Option<GpuAccumBuffers>,
    accumulated_samples: u32,
    last_cam_hash: u64,
    default_neural_denoiser: bool,
    last_denoiser_label: &'static str,
}

impl GpuPathTracer {
    pub fn new(ctx: GpuContext) -> Self {
        let device = &ctx.device;

        let pt_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: crate::dbg_label("Bary Studio v2 Cinema PathTrace Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::load_wgsl(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/shaders/pathtrace.wgsl.z"
            )))),
        });
        let svgf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: crate::dbg_label("Bary Studio v2 SVGF Denoiser Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::load_wgsl(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/shaders/svgf.wgsl.z"
            )))),
        });
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: crate::dbg_label("Bary Studio v2 Optical PostProcess & AgX Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::load_wgsl(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/shaders/postprocess.wgsl.z"
            )))),
        });

        // PathTrace bind group 0 (Scene: Uniform + Flat SAH BVH + Instances + Tris + Mats + Lights + HDRI + 2D PBR Textures + Sky 2D CDF)
        let pt_scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("PT Scene BGL"),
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
                bgl_storage(9, true),
            ],
        });
        let pt_fb_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("PT Framebuffer BGL"),
            entries: &[
                bgl_storage(0, false),
                bgl_storage(1, false),
                bgl_storage(2, false),
                bgl_storage(3, false),
                bgl_storage(4, false),
            ],
        });
        let pt_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: crate::dbg_label("PT Layout"),
            bind_group_layouts: &[Some(&pt_scene_bgl), Some(&pt_fb_bgl)],
            immediate_size: 0,
        });
        let pt_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: crate::dbg_label("PT Compute Pipeline"),
            layout: Some(&pt_layout),
            module: &pt_shader,
            entry_point: Some("cs_pathtrace"),
            compilation_options: Default::default(),
            cache: None,
        });

        // ReSTIR DI BGL & Pipelines (only binds accum_buf + gbuf_albedo on Group 1 -> 9+2+3 = 14 <= 16 storage buffers!)
        let restir_fb_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("ReSTIR FB BGL"),
            entries: &[bgl_storage(0, false), bgl_storage(1, false)],
        });
        let restir_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("ReSTIR DI BGL"),
            entries: &[
                bgl_uniform(0),
                bgl_storage(1, true),
                bgl_storage(2, true),
                bgl_storage(3, false),
            ],
        });
        let restir_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: crate::dbg_label("ReSTIR DI Layout"),
            bind_group_layouts: &[Some(&pt_scene_bgl), Some(&restir_fb_bgl), Some(&restir_bgl)],
            immediate_size: 0,
        });
        let restir_init_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: crate::dbg_label("ReSTIR DI Init Pipeline"),
                layout: Some(&restir_layout),
                module: &pt_shader,
                entry_point: Some("cs_restir_init"),
                compilation_options: Default::default(),
                cache: None,
            });
        let restir_spatial_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: crate::dbg_label("ReSTIR DI Spatial Pipeline"),
                layout: Some(&restir_layout),
                module: &pt_shader,
                entry_point: Some("cs_restir_spatial"),
                compilation_options: Default::default(),
                cache: None,
            });
        let restir_params_bufs = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: crate::dbg_label("RestirParams Slot"),
                size: std::mem::size_of::<RestirParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });

        // SVGF Denoiser BGL & Pipelines
        let svgf_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("SVGF BGL"),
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
            label: crate::dbg_label("SVGF Layout"),
            bind_group_layouts: &[Some(&svgf_bgl)],
            immediate_size: 0,
        });
        let svgf_temporal_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: crate::dbg_label("SVGF Temporal Pipeline"),
                layout: Some(&svgf_layout),
                module: &svgf_shader,
                entry_point: Some("cs_svgf_temporal"),
                compilation_options: Default::default(),
                cache: None,
            });
        let svgf_atrous_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: crate::dbg_label("SVGF Atrous Pipeline"),
                layout: Some(&svgf_layout),
                module: &svgf_shader,
                entry_point: Some("cs_svgf_atrous"),
                compilation_options: Default::default(),
                cache: None,
            });

        // Post-Processing BGL & Pipelines (Bloom Extract, Blur, AgX Tonemap Resolve)
        let post_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("PostProcess BGL"),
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
            label: crate::dbg_label("PostProcess Layout"),
            bind_group_layouts: &[Some(&post_bgl)],
            immediate_size: 0,
        });
        let bloom_extract_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: crate::dbg_label("Bloom Extract Pipeline"),
                layout: Some(&post_layout),
                module: &post_shader,
                entry_point: Some("cs_bloom_extract"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bloom_downsample_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: crate::dbg_label("Bloom Downsample Pipeline"),
                layout: Some(&post_layout),
                module: &post_shader,
                entry_point: Some("cs_bloom_downsample"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bloom_upsample_pipeline =
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: crate::dbg_label("Bloom Upsample Pipeline"),
                layout: Some(&post_layout),
                module: &post_shader,
                entry_point: Some("cs_bloom_upsample"),
                compilation_options: Default::default(),
                cache: None,
            });
        let tonemap_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: crate::dbg_label("AgX Tonemap Resolve Pipeline"),
            layout: Some(&post_layout),
            module: &post_shader,
            entry_point: Some("cs_tonemap_resolve"),
            compilation_options: Default::default(),
            cache: None,
        });

        let pt_params_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("PtParams"),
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
                label: crate::dbg_label("PostParams Slot"),
                size: std::mem::size_of::<PostParams>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });

        // 1-texel dummy HDRI buffer until a `.hdr` file is configured
        let dummy_hdri = [0.0f32; 4];
        let hdri_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: crate::dbg_label("Dummy HDRI"),
            contents: bytemuck::cast_slice(&dummy_hdri),
            usage: wgpu::BufferUsages::STORAGE,
        });

        Self {
            ctx,
            pt_scene_bgl,
            pt_fb_bgl,
            pt_pipeline,
            pt_params_buf,
            restir_fb_bgl,
            restir_bgl,
            restir_init_pipeline,
            restir_spatial_pipeline,
            restir_params_bufs,
            svgf_bgl,
            svgf_temporal_pipeline,
            svgf_atrous_pipeline,
            svgf_params_bufs,
            post_bgl,
            bloom_extract_pipeline,
            bloom_downsample_pipeline,
            bloom_upsample_pipeline,
            tonemap_pipeline,
            post_params_bufs,
            prev_transforms: Vec::new(),
            prev_camera: None,
            blas_cache: Vec::new(),
            blas_build_count: 0,
            tlas_build_count: 0,
            scene_accel: None,
            hdri: GpuHdri {
                path: None,
                width: 0,
                height: 0,
                pixels: Vec::new(),
                buf: hdri_buf,
            },
            accum: None,
            accumulated_samples: 0,
            last_cam_hash: 0,
            default_neural_denoiser: false,
            last_denoiser_label: "svgf_5x5",
        }
    }

    /// Enable or disable neural OIDN denoising by default (used by `bary-pro`).
    pub fn set_default_neural_denoiser(&mut self, enabled: bool) {
        self.default_neural_denoiser = enabled;
    }

    pub fn last_denoiser_label(&self) -> &'static str {
        self.last_denoiser_label
    }

    pub fn accumulated_samples(&self) -> u32 {
        self.accumulated_samples
    }

    /// Number of unique per-mesh BLAS builds executed across this path tracer's lifetime.
    pub fn blas_build_count(&self) -> u64 {
        self.blas_build_count
    }

    /// Number of TLAS rebuilds executed across this path tracer's lifetime.
    pub fn tlas_build_count(&self) -> u64 {
        self.tlas_build_count
    }

    /// Number of emissive mesh triangles registered into the GPU power-weighted light CDF.
    pub fn emissive_light_count(&self) -> u32 {
        self.scene_accel
            .as_ref()
            .map(|a| a.emissive_light_count)
            .unwrap_or(0)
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
            a.has_restir_history = false;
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
                        label: crate::dbg_label("Cinema HDRI"),
                        contents: bytemuck::cast_slice(&pixels),
                        usage: wgpu::BufferUsages::STORAGE,
                    });
                self.hdri.width = w;
                self.hdri.height = h;
                self.hdri.pixels = pixels;
                self.hdri.buf = buf;
                return;
            }
        self.hdri.width = 0;
        self.hdri.height = 0;
        self.hdri.pixels.clear();
    }

    /// Sync True Two-Level TLAS + Cached Per-Mesh BLAS + Emissive Mesh Light CDF.
    ///
    /// - Each unique `(MeshId, generation, fingerprint)` builds its local-space SAH BLAS ONCE and
    ///   is shared across all instances and animation frames with ZERO CPU mesh flattening!
    /// - Only the compact TLAS over visible instances is rebuilt when transforms/materials change;
    ///   when the set of active unique BLAS meshes is unchanged, `tri_buf` is reused zero-copy on GPU!
    fn ensure_scene_accel(&mut self, scene: &Scene, is_temporal_step: bool) {
        self.ensure_hdri(scene);

        let tex_hash = hash_scene_textures(scene);
        let scene_fp = compute_scene_fingerprint(scene);
        let rebuild = match &self.scene_accel {
            Some(a) => {
                a.scene_version != scene.version
                    || a.scene_fingerprint != scene_fp
                    || a.tex_hash != tex_hash
            }
            None => true,
        };
        if !rebuild {
            return;
        }

        // 0. Deduplicate & pack all referenced 2D PBR textures into GPU storage buffers,
        //    bounded safely by the active GPU device's `max_storage_buffer_binding_size`.
        let max_tex_bytes = self.ctx.device.limits().max_storage_buffer_binding_size as usize;
        let (tex_map, gpu_textures, gpu_texels) = pack_pt_textures(scene, max_tex_bytes);

        // 1. Pack Principled BSDF v2 materials (`scene.materials` is already sorted -> zero HashMap bloat)
        let mut mat_map: Vec<(bary_scene::MaterialId, u32)> = Vec::with_capacity(scene.materials.len());
        let mut gpu_mats = Vec::with_capacity(scene.materials.len() + 1);
        let default_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Default");
        gpu_mats.push(pack_pt_material(&default_mat, &tex_map));
        for (&mid, m) in &scene.materials {
            let idx = gpu_mats.len() as u32;
            mat_map.push((mid, idx));
            gpu_mats.push(pack_pt_material(m, &tex_map));
        }

        // 2. Gather visible instances, build/reuse per-mesh BLASes (parallel across CPU cores!), compute world AABBs
        struct RawInstance {
            blas_idx: usize,
            world: Mat4,
            inv_world: Mat4,
            prev_world: Mat4,
            world_aabb: Aabb,
            mat_idx: u32,
            entity_id: u32,
            neg_det: bool,
        }

        // Pre-pass: build any uncached BLASes in parallel via std::thread::scope (zero new deps!)
        let mut missing_blas: Vec<(BlasKey, &TriMesh)> = Vec::new();
        let mut missing_seen: Vec<BlasKey> = Vec::new();
        let mut missing_tris = 0usize;
        for (&eid, ent) in &scene.entities {
            if !scene.is_effectively_visible(eid) {
                continue;
            }
            let Some(mid) = ent.mesh_id else { continue };
            let Some(asset) = scene.meshes.get(&mid) else {
                continue;
            };
            let tc = asset.mesh.triangle_count();
            if tc == 0 {
                continue;
            }
            let key = compute_blas_key(mid, &asset.mesh);
            if self.blas_cache.binary_search_by_key(&key, |(k, _)| *k).is_err()
                && let Err(pos) = missing_seen.binary_search(&key)
            {
                missing_seen.insert(pos, key);
                missing_tris += tc;
                missing_blas.push((key, &asset.mesh));
            }
        }
        if !missing_blas.is_empty() {
            let n_threads = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
                .min(missing_blas.len());
            if n_threads >= 2 && missing_blas.len() >= 4 && missing_tris >= 4096 {
                // Sort largest meshes first for balanced LPT work distribution across threads
                missing_blas.sort_by_key(|a| std::cmp::Reverse(a.1.triangle_count()));
                let next_idx = std::sync::atomic::AtomicUsize::new(0);
                let built: Vec<Vec<(BlasKey, CachedBlas)>> = std::thread::scope(|s| {
                    let mut handles = Vec::with_capacity(n_threads);
                    for _ in 0..n_threads {
                        let mb = &missing_blas;
                        let ni = &next_idx;
                        handles.push(s.spawn(move || {
                            let mut local = Vec::new();
                            loop {
                                let i = ni.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                if i >= mb.len() {
                                    break;
                                }
                                let (k, mesh) = mb[i];
                                local.push((k, build_cached_blas(mesh)));
                            }
                            local
                        }));
                    }
                    handles.into_iter().map(|h| h.join().unwrap()).collect()
                });
                for chunk in built {
                    for (k, blas) in chunk {
                        match self.blas_cache.binary_search_by_key(&k, |(bk, _)| *bk) {
                            Ok(i) => self.blas_cache[i].1 = blas,
                            Err(i) => self.blas_cache.insert(i, (k, blas)),
                        }
                        self.blas_build_count += 1;
                    }
                }
            } else {
                for (k, mesh) in missing_blas {
                    let blas = build_cached_blas(mesh);
                    match self.blas_cache.binary_search_by_key(&k, |(bk, _)| *bk) {
                        Ok(i) => self.blas_cache[i].1 = blas,
                        Err(i) => self.blas_cache.insert(i, (k, blas)),
                    }
                    self.blas_build_count += 1;
                }
            }
        }

        let mut raw_instances: Vec<RawInstance> = Vec::new();
        let mut curr_transforms: Vec<(EntityId, Mat4)> = Vec::with_capacity(scene.entities.len());
        let mut unique_blas_keys: Vec<BlasKey> = Vec::new();
        let mut unique_blas_index: Vec<(BlasKey, usize)> = Vec::new();
        let mut instanced_tri_count = 0usize;

        for (&eid, ent) in &scene.entities {
            if !scene.is_effectively_visible(eid) {
                continue;
            }
            let Some(mid) = ent.mesh_id else { continue };
            let Some(asset) = scene.meshes.get(&mid) else {
                continue;
            };
            if asset.mesh.triangle_count() == 0 {
                continue;
            }
            let world = scene.world_matrix(eid);
            let det = world.determinant();
            if !det.is_finite() || det.abs() < 1e-10 {
                continue;
            }
            let inv_world = world.inverse();
            let prev_world = self
                .prev_transforms
                .binary_search_by_key(&eid, |(k, _)| *k)
                .ok()
                .map(|i| self.prev_transforms[i].1)
                .unwrap_or(world);
            curr_transforms.push((eid, world));

            let key = compute_blas_key(mid, &asset.mesh);
            let Some(cached) = self
                .blas_cache
                .binary_search_by_key(&key, |(k, _)| *k)
                .ok()
                .map(|i| &self.blas_cache[i].1)
            else {
                continue;
            };
            if cached.bvh.is_empty() || cached.local_geom.is_empty() {
                continue;
            }
            let blas_idx = match unique_blas_index.binary_search_by_key(&key, |&(k, _)| k) {
                Ok(pos) => unique_blas_index[pos].1,
                Err(pos) => {
                    let idx = unique_blas_keys.len();
                    unique_blas_keys.push(key);
                    unique_blas_index.insert(pos, (key, idx));
                    idx
                }
            };

            let world_aabb = transform_aabb(&cached.local_aabb, world);
            if !world_aabb.is_valid() {
                continue;
            }
            let mat_idx = ent
                .material_id
                .and_then(|id| mat_map.binary_search_by_key(&id, |&(k, _)| k).ok().map(|i| mat_map[i].1))
                .unwrap_or(0);
            instanced_tri_count += cached.local_geom.len();

            raw_instances.push(RawInstance {
                blas_idx,
                world,
                inv_world,
                prev_world,
                world_aabb,
                mat_idx,
                entity_id: eid.0 as u32,
                neg_det: det < 0.0,
            });
        }
        if !is_temporal_step {
            self.prev_transforms = curr_transforms;
        }

        // 3. Build compact SAH TLAS over instance world AABBs (reorders instances into TLAS leaf order)
        let inst_aabbs: Vec<Aabb> = raw_instances.iter().map(|r| r.world_aabb).collect();
        let (tlas_nodes, tlas_order) = build_tlas_bvh(&inst_aabbs);
        self.tlas_build_count += 1;
        let tlas_node_count = tlas_nodes.len() as u32;

        // 4. Concatenate TLAS + unique BLAS nodes, and pack unique BLAS triangles once per mesh!
        let mut all_nodes: Vec<BvhNode> = Vec::with_capacity(
            tlas_nodes.len()
                + unique_blas_keys
                    .iter()
                    .filter_map(|k| {
                        self.blas_cache
                            .binary_search_by_key(k, |(bk, _)| *bk)
                            .ok()
                            .map(|i| self.blas_cache[i].1.bvh.nodes.len())
                    })
                    .sum::<usize>(),
        );
        all_nodes.extend_from_slice(&tlas_nodes);

        let reuse_tri_buf = self
            .scene_accel
            .as_ref()
            .is_some_and(|prev| prev.blas_keys == unique_blas_keys);

        let mut blas_root_offsets: Vec<u32> = Vec::with_capacity(unique_blas_keys.len());
        let mut all_tri_geom: Vec<GpuTriGeom> = Vec::new();
        let mut all_tri_shade: Vec<GpuTriShade> = Vec::new();
        let mut running_tri_offset: u32 = 0;

        for &key in &unique_blas_keys {
            let blas_pos = self
                .blas_cache
                .binary_search_by_key(&key, |(bk, _)| *bk)
                .expect("active BLAS must exist in cache");
            let cached = &self.blas_cache[blas_pos].1;
            let node_base = all_nodes.len() as u32;
            let tri_base = running_tri_offset;
            blas_root_offsets.push(node_base);

            for &n in &cached.bvh.nodes {
                let adjusted_lof = if n.tri_count > 0 {
                    n.left_or_first + tri_base
                } else {
                    n.left_or_first + node_base
                };
                all_nodes.push(BvhNode {
                    aabb_min: n.aabb_min,
                    left_or_first: adjusted_lof,
                    aabb_max: n.aabb_max,
                    tri_count: n.tri_count,
                });
            }
            if !reuse_tri_buf {
                all_tri_geom.extend_from_slice(&cached.local_geom);
                all_tri_shade.extend_from_slice(&cached.local_shade);
            }
            running_tri_offset += cached.local_geom.len() as u32;
        }

        let mut gpu_instances: Vec<GpuInstance> = Vec::with_capacity(tlas_order.len().max(1));
        for &raw_idx in &tlas_order {
            let r = &raw_instances[raw_idx as usize];
            let blas_root = blas_root_offsets[r.blas_idx];
            // Pre-pack static instance opacity, alpha_mode & volumetric absorption bits into `meta[3]`
            // so `trace_ray` and `trace_shadow_anyhit` never fetch 256-byte `GpuPtMaterial` on opaque hits!
            let (alpha_mode, is_opaque, has_vol_abs) =
                gpu_mats.get(r.mat_idx as usize).map_or((0u32, true, false), |m| {
                    let raw_am = m.alpha_meta[0] & 3;
                    // Fold textureless AlphaMode::Blend with alpha >= 0.995 (e.g. opaque cloud sheets) to Opaque!
                    let am = if raw_am == 2 && m.tex_ids[0] == INVALID_TEX_ID && m.proc_extra2[2] >= 0.995 {
                        0u32
                    } else {
                        raw_am
                    };
                    let no_trans = m.params[2] < 0.10
                        || (m.tex_ids[2] == INVALID_TEX_ID && m.params[2] * (1.0 - m.base_color[3]) < 0.10);
                    let opaque = no_trans && am != 2;
                    let vol_abs = !no_trans
                        && (m.sheen_abs[0] < 0.995 || m.sheen_abs[1] < 0.995 || m.sheen_abs[2] < 0.995);
                    (am, opaque, vol_abs)
                });
            let flags = u32::from(r.neg_det)
                | (u32::from(is_opaque) << 1)
                | (alpha_mode << 2)
                | (u32::from(has_vol_abs) << 4);
            gpu_instances.push(GpuInstance {
                world_to_local: r.inv_world.to_cols_array_2d(),
                meta: [blas_root, r.entity_id, r.mat_idx, flags],
                local_to_world: r.world.to_cols_array_2d(),
                prev_local_to_world: r.prev_world.to_cols_array_2d(),
            });
        }

        let bvh_node_count = all_nodes.len() as u32;
        let tri_count = running_tri_offset;
        let inst_count = tlas_order.len() as u32;

        if all_nodes.is_empty() {
            all_nodes.push(BvhNode {
                aabb_min: [0.0; 3],
                left_or_first: 0,
                aabb_max: [0.0; 3],
                tri_count: 0,
            });
        }
        if gpu_instances.is_empty() {
            gpu_instances.push(GpuInstance::zeroed());
        }

        // 5. Pack Analytic Lights + Emissive Mesh Triangle Light CDF (marks alpha_meta[1] = 1 for MIS)
        let (gpu_lights, light_count, emissive_light_count, total_light_power) =
            pack_pt_lights_and_emissive(scene, &mat_map, &mut gpu_mats);
        let analytic_count = light_count.saturating_sub(emissive_light_count) as usize;
        let has_area_lights = gpu_lights
            .iter()
            .take(analytic_count)
            .any(|l| l.pos_kind[3] >= 2.5 && l.pos_kind[3] < 4.5);

        let bvh_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("PT Two-Level TLAS+BLAS Nodes"),
                contents: bytemuck::cast_slice(&all_nodes),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let inst_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("PT Instances"),
                contents: bytemuck::cast_slice(&gpu_instances),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let tri_buf = if reuse_tri_buf {
            self.scene_accel.take().unwrap().tri_buf
        } else {
            if all_tri_geom.is_empty() {
                all_tri_geom.push(GpuTriGeom::zeroed());
                all_tri_shade.push(GpuTriShade::zeroed());
            }
            // Pack contiguous Hot [0..3*N) geometry followed by Cold [3*N..6*N) normals/UVs in one buffer!
            let geom_bytes = bytemuck::cast_slice::<GpuTriGeom, u8>(&all_tri_geom);
            let shade_bytes = bytemuck::cast_slice::<GpuTriShade, u8>(&all_tri_shade);
            let mut packed = Vec::with_capacity(geom_bytes.len() + shade_bytes.len());
            packed.extend_from_slice(geom_bytes);
            packed.extend_from_slice(shade_bytes);
            self.ctx
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: crate::dbg_label("PT Shared BLAS Hot/Cold SoA Triangles"),
                    contents: &packed,
                    usage: wgpu::BufferUsages::STORAGE,
                })
        };
        let mat_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("PT Materials"),
                contents: bytemuck::cast_slice(&gpu_mats),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let light_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("PT Analytic + Emissive Mesh Lights"),
                contents: bytemuck::cast_slice(&gpu_lights),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let tex_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("PT 2D Texture Metadata"),
                contents: bytemuck::cast_slice(&gpu_textures),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let texel_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("PT 2D Texture Texels"),
                contents: bytemuck::cast_slice(&gpu_texels),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let sky_cdf_data = build_sky_cdf(scene, &self.hdri);
        let sky_cdf_buf = self
            .ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("PT 64x32 Sky/HDRI Importance Sampling CDF"),
                contents: bytemuck::cast_slice(&sky_cdf_data),
                usage: wgpu::BufferUsages::STORAGE,
            });

        self.scene_accel = Some(GpuSceneAccel {
            scene_version: scene.version,
            scene_fingerprint: scene_fp,
            tex_hash,
            blas_keys: unique_blas_keys,
            bvh_buf,
            inst_buf,
            tri_buf,
            mat_buf,
            light_buf,
            tex_buf,
            texel_buf,
            sky_cdf_buf,
            tlas_node_count,
            bvh_node_count,
            inst_count,
            tri_count,
            instanced_tri_count,
            mat_count: gpu_mats.len() as u32,
            light_count,
            emissive_light_count,
            has_area_lights,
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
            label: crate::dbg_label("Bary Studio Cinema Output"),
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

        let res_byte_size = pixels * (std::mem::size_of::<GpuReservoir>() as u64);
        let mk_res_buf = |label: &str| {
            self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: res_byte_size,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_DST
                    | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
        };

        let unpadded_bpr = w * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let output_padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let output_staging = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("PT Persistent Readback Staging"),
            size: (output_padded_bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        #[cfg(feature = "oidn")]
        let oidn_staging = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("OIDN Persistent Batched AOV Staging"),
            size: byte_size * 3,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let (mip_dims, bloom_extra_hidpi) = bloom_mip_chain(w, h);
        let bloom_mips = mip_dims
            .into_iter()
            .enumerate()
            .map(|(i, (mw, mh))| {
                let bytes = ((mw as u64) * (mh as u64) * 16).max(64);
                let buf = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(if i == 0 { "Cinema Bloom Mip 0" } else { "Cinema Bloom Mip" }),
                    size: bytes,
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                (mw, mh, buf)
            })
            .collect();

        self.accum = Some(GpuAccumBuffers {
            width: w,
            height: h,
            accum_buf: mk_buf("PT Accum"),
            gbuf_albedo: mk_buf("PT GBuffer Albedo"),
            gbuf_normal: mk_buf("PT GBuffer Normal"),
            prev_gbuf_normal: mk_buf("PT Prev GBuffer Normal"),
            gbuf_motion: mk_buf("PT GBuffer Motion"),
            gbuf_emission: mk_buf("PT GBuffer Emission"),
            res_ping: mk_res_buf("ReSTIR Reservoir Ping"),
            res_pong: mk_res_buf("ReSTIR Reservoir Pong"),
            res_prev: mk_res_buf("ReSTIR Reservoir Prev"),
            temporal_irrad_a: mk_buf("SVGF Temporal A"),
            temporal_irrad_b: mk_buf("SVGF Temporal B"),
            moments_a: mk_buf("SVGF Moments A"),
            moments_b: mk_buf("SVGF Moments B"),
            atrous_ping: mk_buf("SVGF Atrous Ping"),
            atrous_pong: mk_buf("SVGF Atrous Pong"),
            hdr_buf: mk_buf("Cinema Linear HDR"),
            bloom_a: mk_buf("Cinema Bloom A"),
            bloom_mips,
            bloom_extra_hidpi,
            output_texture,
            output_view,
            output_staging,
            output_padded_bpr,
            #[cfg(feature = "oidn")]
            oidn_staging,
            #[cfg(feature = "oidn")]
            oidn_out_hdr: Vec::with_capacity(pixels as usize),
            history_slot: 0,
            has_temporal_history: false,
            has_restir_history: false,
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
            false,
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

        // Dispatch in chunks of 16 SPP (1 ReSTIR DI pass per 16 SPP -> 6 AA-jittered ReSTIR passes at 96 SPP,
        // each backed by 16 * 6 * 6 = 576 light evaluations = 3,456 effective evaluations/pixel at ultra-low cost!)
        let total_spp = cfg.samples.max(1);
        let use_restir = self
            .scene_accel
            .as_ref()
            .is_some_and(|a| a.light_count > 2);
        let chunk = 16u32;
        let mut done = 0u32;
        let use_neural = self.should_use_neural_denoiser(cfg);
        while done < total_spp {
            let batch = (total_spp - done).min(chunk);
            let is_last = done + batch >= total_spp;
            self.dispatch_internal(
                scene,
                &cam,
                batch,
                cfg.max_bounces.clamp(1, 12),
                is_last,
                cfg.denoise && !use_neural,
                cfg.temporal_reuse,
                use_restir,
                is_last && use_neural,
                cfg.frame_index,
                cfg.aperture,
                cfg.focus_distance,
                cfg.sun_angular_deg,
            );
            done += batch;
        }

        if use_neural {
            self.run_oidn_and_postprocess(scene, w, h, cfg.frame_index, total_spp)?;
        } else {
            self.last_denoiser_label = if cfg.denoise { "svgf_5x5" } else { "raw" };
        }

        // Advance temporal state for next video frame (always track prev_camera so per-frame OIDN
        // sequences also render true physical shutter_angle camera motion blur!)
        if cfg.temporal_reuse {
            self.commit_temporal_frame(scene, &cam, use_restir);
        } else {
            self.prev_camera = Some(cam.clone());
        }

        let rgba = self.readback_output_texture(w, h)?;
        let tris = self
            .scene_accel
            .as_ref()
            .map(|a| a.instanced_tri_count)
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
                beauty_hdr_f32: Vec::new(),
                albedo_f32: Vec::new(),
                normal_f32: Vec::new(),
                depth_f32: Vec::new(),
                motion_f32: Vec::new(),
                entity_id_u32: Vec::new(),
                mean_luminance: 0.0,
                clipped_highlight_ratio: 0.0,
                crushed_shadow_ratio: 0.0,
            });
        }
        let acc = self.accum.as_ref().unwrap();

        let hdr_f = readback_vec4_buffer(&self.ctx, &acc.hdr_buf, w, h)?;
        let alb_f = readback_vec4_buffer(&self.ctx, &acc.gbuf_albedo, w, h)?;
        let nrm_f = readback_vec4_buffer(&self.ctx, &acc.gbuf_normal, w, h)?;
        let mot_f = readback_vec4_buffer(&self.ctx, &acc.gbuf_motion, w, h)?;

        let n = (w * h) as usize;
        let mut albedo_rgba = Vec::with_capacity(n * 4);
        let mut normal_rgba = Vec::with_capacity(n * 4);
        let mut depth_rgba = Vec::with_capacity(n * 4);
        let mut motion_rgba = Vec::with_capacity(n * 4);
        let mut entity_id_rgba = Vec::with_capacity(n * 4);
        let mut beauty_hdr_f32 = Vec::with_capacity(n);
        let mut albedo_f32 = Vec::with_capacity(n);
        let mut normal_f32 = Vec::with_capacity(n);
        let mut depth_f32 = Vec::with_capacity(n);
        let mut motion_f32 = Vec::with_capacity(n);
        let mut entity_id_u32 = Vec::with_capacity(n);

        for i in 0..n {
            let hf = hdr_f[i];
            beauty_hdr_f32.push([
                if hf[0].is_finite() { hf[0] } else { 0.0 },
                if hf[1].is_finite() { hf[1] } else { 0.0 },
                if hf[2].is_finite() { hf[2] } else { 0.0 },
            ]);
            let a = alb_f[i];
            albedo_f32.push([
                if a[0].is_finite() { a[0] } else { 0.0 },
                if a[1].is_finite() { a[1] } else { 0.0 },
                if a[2].is_finite() { a[2] } else { 0.0 },
            ]);
            albedo_rgba.extend_from_slice(&[
                to_srgb_u8(a[0]),
                to_srgb_u8(a[1]),
                to_srgb_u8(a[2]),
                255,
            ]);
            let nd = nrm_f[i];
            normal_f32.push([
                if nd[0].is_finite() { nd[0] } else { 0.0 },
                if nd[1].is_finite() { nd[1] } else { 0.0 },
                if nd[2].is_finite() { nd[2] } else { 0.0 },
            ]);
            depth_f32.push(if nd[3].is_finite() { nd[3] } else { 0.0 });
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
            motion_f32.push([
                if m[0].is_finite() { m[0] } else { 0.0 },
                if m[1].is_finite() { m[1] } else { 0.0 },
            ]);
            let mx = ((m[0] / 32.0 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            let my = ((m[1] / 32.0 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            let mag = ((m[0].hypot(m[1]) / 24.0).clamp(0.0, 1.0) * 255.0) as u8;
            motion_rgba.extend_from_slice(&[mx, my, mag, 255]);

            let eid = m[2].round().max(0.0) as u32;
            entity_id_u32.push(eid);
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
            beauty_hdr_f32,
            albedo_f32,
            normal_f32,
            depth_f32,
            motion_f32,
            entity_id_u32,
            mean_luminance: (lum_sum / n.max(1) as f64) as f32,
            clipped_highlight_ratio: clipped as f32 / n.max(1) as f32,
            crushed_shadow_ratio: crushed as f32 / n.max(1) as f32,
        })
    }

    fn commit_temporal_frame(&mut self, scene: &Scene, cam: &Camera, used_restir: bool) {
        self.prev_camera = Some(cam.clone());
        self.prev_transforms.clear();
        for &eid in scene.entities.keys() {
            if scene.is_effectively_visible(eid) {
                self.prev_transforms.push((eid, scene.world_matrix(eid)));
            }
        }
        if let Some(acc) = self.accum.as_mut() {
            acc.history_slot = 1 - acc.history_slot;
            acc.has_temporal_history = true;
            if used_restir {
                acc.has_restir_history = true;
            }
        }
    }

    fn readback_output_texture(&self, w: u32, h: u32) -> Result<Vec<u8>, RenderError> {
        let accum = self.accum.as_ref().unwrap();
        let unpadded_bpr = w * 4;
        let padded_bpr = accum.output_padded_bpr;
        let staging = &accum.output_staging;

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: crate::dbg_label("PT Readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &accum.output_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: staging,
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
        if padded_bpr == unpadded_bpr {
            rgba.extend_from_slice(&data[..(unpadded_bpr * h) as usize]);
        } else {
            for row in 0..h as usize {
                let off = row * padded_bpr as usize;
                rgba.extend_from_slice(&data[off..off + unpadded_bpr as usize]);
            }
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
        use_restir_di: bool,
        defer_post_for_oidn: bool,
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
            cam_clip: [
                camera.near.max(0.0),
                camera.far.max(camera.near + 0.1),
                camera.shift_x,
                camera.shift_y,
            ],
            dims: [w, h, self.accumulated_samples, max_bounces],
            counts: [
                accel.bvh_node_count,
                accel.tri_count,
                accel.mat_count,
                spp_step
                    | if use_restir_di { 0x10000 } else { 0 }
                    | if accel.has_area_lights { 0x20000 } else { 0 }
                    | if camera.is_orthographic() { 0x40000 } else { 0 },
            ],
            extra: [accel.light_count, frame_index, accel.inst_count, accel.tlas_node_count],
        };
        self.ctx
            .queue
            .write_buffer(&self.pt_params_buf, 0, bytemuck::bytes_of(&params));

        let pt_scene_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: crate::dbg_label("PT Scene BG"),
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
                wgpu::BindGroupEntry { binding: 9, resource: accel.sky_cdf_buf.as_entire_binding() },
            ],
        });
        let pt_fb_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: crate::dbg_label("PT FB BG"),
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

        // Prepare ReSTIR DI uniform slots before encoding (1 high-coverage spatial-reused pass per chunk!)
        let restir_subpasses: u32 = if use_restir_di { 1 } else { 0 };
        if let Some(w0) = spp_step.checked_div(restir_subpasses) {
            let w1 = spp_step - w0;
            let weights = [w0, w1];
            let has_prev_flag = if use_temporal && acc.has_restir_history { 1u32 } else { 0u32 };
            for (sp_i, &spp_weight) in weights.iter().enumerate().take(restir_subpasses as usize) {
                let s_idx = self.accumulated_samples + (sp_i as u32) * w0;
                let base_slot = sp_i * 3;
                let init_p = RestirParams {
                    width: w,
                    height: h,
                    pass_kind: 0,
                    radius: 0,
                    sample_idx: s_idx,
                    spp_weight,
                    frame_idx: frame_index,
                    flags: has_prev_flag,
                };
                let sp1_p = RestirParams {
                    width: w,
                    height: h,
                    pass_kind: 1,
                    radius: 20,
                    sample_idx: s_idx,
                    spp_weight,
                    frame_idx: frame_index,
                    flags: 0,
                };
                let sp2_p = RestirParams {
                    width: w,
                    height: h,
                    pass_kind: 1,
                    radius: 8,
                    sample_idx: s_idx,
                    spp_weight,
                    frame_idx: frame_index,
                    flags: 2, // final shade into accum_buf
                };
                self.ctx.queue.write_buffer(&self.restir_params_bufs[base_slot], 0, bytemuck::bytes_of(&init_p));
                self.ctx.queue.write_buffer(&self.restir_params_bufs[base_slot + 1], 0, bytemuck::bytes_of(&sp1_p));
                self.ctx.queue.write_buffer(&self.restir_params_bufs[base_slot + 2], 0, bytemuck::bytes_of(&sp2_p));
            }
        }

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: crate::dbg_label("PT Trace + ReSTIR DI Encoder"),
            });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: crate::dbg_label("Cinema PathTrace Pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pt_pipeline);
            cpass.set_bind_group(0, &pt_scene_bg, &[]);
            cpass.set_bind_group(1, &pt_fb_bg, &[]);
            cpass.dispatch_workgroups(wg_x, wg_y, 1);
        }
        // Unbiased Spatiotemporal ReSTIR DI (Initial M=16 RIS + Visibility + Temporal + 2-Pass Pairwise MIS Spatial)
        let restir_fb_bg = if restir_subpasses > 0 {
            Some(self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: crate::dbg_label("ReSTIR FB BG"),
                layout: &self.restir_fb_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: acc.accum_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: acc.gbuf_albedo.as_entire_binding() },
                ],
            }))
        } else {
            None
        };
        for sp_i in 0..restir_subpasses as usize {
            let r_fb_bg = restir_fb_bg.as_ref().unwrap();
            let base_slot = sp_i * 3;
            let init_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: crate::dbg_label("ReSTIR Init BG"),
                layout: &self.restir_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.restir_params_bufs[base_slot].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: acc.res_pong.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: acc.res_prev.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: acc.res_ping.as_entire_binding() },
                ],
            });
            let sp1_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: crate::dbg_label("ReSTIR Spatial 1 BG"),
                layout: &self.restir_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.restir_params_bufs[base_slot + 1].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: acc.res_ping.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: acc.res_prev.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: acc.res_pong.as_entire_binding() },
                ],
            });
            let sp2_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: crate::dbg_label("ReSTIR Spatial 2 Shade BG"),
                layout: &self.restir_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.restir_params_bufs[base_slot + 2].as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: acc.res_pong.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: acc.res_prev.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: acc.res_ping.as_entire_binding() },
                ],
            });
            {
                let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: crate::dbg_label("ReSTIR DI Init"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.restir_init_pipeline);
                cpass.set_bind_group(0, &pt_scene_bg, &[]);
                cpass.set_bind_group(1, r_fb_bg, &[]);
                cpass.set_bind_group(2, &init_bg, &[]);
                cpass.dispatch_workgroups(wg_x, wg_y, 1);
            }
            {
                let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: crate::dbg_label("ReSTIR DI Spatial 1"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.restir_spatial_pipeline);
                cpass.set_bind_group(0, &pt_scene_bg, &[]);
                cpass.set_bind_group(1, r_fb_bg, &[]);
                cpass.set_bind_group(2, &sp1_bg, &[]);
                cpass.dispatch_workgroups(wg_x, wg_y, 1);
            }
            {
                let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: crate::dbg_label("ReSTIR DI Spatial 2 + Shade"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.restir_spatial_pipeline);
                cpass.set_bind_group(0, &pt_scene_bg, &[]);
                cpass.set_bind_group(1, r_fb_bg, &[]);
                cpass.set_bind_group(2, &sp2_bg, &[]);
                cpass.dispatch_workgroups(wg_x, wg_y, 1);
            }
        }
        // Save final ReSTIR reservoirs for next video frame's temporal reuse
        if run_resolve && use_temporal && restir_subpasses > 0 {
            let res_bytes = (w as u64) * (h as u64) * (std::mem::size_of::<GpuReservoir>() as u64);
            encoder.copy_buffer_to_buffer(&acc.res_ping, 0, &acc.res_prev, 0, res_bytes);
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
        if enable_denoise {
            t_flags |= 2;
        }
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

        if !defer_post_for_oidn {
            self.write_post_params(scene, acc, w, h, frame_index);
        }

        let temp_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: crate::dbg_label("SVGF Temporal BG"),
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
                label: crate::dbg_label("Cinema Batched Resolve (SVGF + Bloom + AgX)"),
            });

        // Pass 2: SVGF Temporal Reprojection + Moments/Variance
        {
            let mut cpass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: crate::dbg_label("SVGF Temporal"),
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
                label: crate::dbg_label("SVGF Atrous BG"),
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
                label: crate::dbg_label("SVGF Atrous"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.svgf_atrous_pipeline);
            cpass.set_bind_group(0, &atrous_bg, &[]);
            cpass.dispatch_workgroups(wg_x, wg_y, 1);
        }

        // Pass 4: 5-Level Resolution-Independent Cinema Fog-Glow Pyramid + Blender AgX Resolve
        // (Deferred when `bary-pro` runs Intel OIDN 2.x on raw linear HDR AOVs before postprocess!)
        if !defer_post_for_oidn {
            self.encode_bloom_and_tonemap(&mut enc, scene, acc, w, h);
        }

        // Piggyback temporal normal-buffer history copy inside the exact same Metal encoder!
        if use_temporal {
            let byte_size = (w as u64) * (h as u64) * 16;
            enc.copy_buffer_to_buffer(&acc.gbuf_normal, 0, &acc.prev_gbuf_normal, 0, byte_size);
        }

        self.ctx.queue.submit(Some(enc.finish()));
    }

    fn should_use_neural_denoiser(&self, cfg: &PathTraceConfig) -> bool {
        if !cfg.denoise {
            return false;
        }
        // Use neural OIDN when explicitly requested, or by default in `bary-pro` on static hero frames
        // (keeping fast 5x5 temporal SVGF for 60fps video unless neural_denoiser is explicitly forced).
        let want = cfg.neural_denoiser || (self.default_neural_denoiser && !cfg.temporal_reuse);
        if !want {
            return false;
        }
        #[cfg(feature = "oidn")]
        {
            crate::oidn::OidnDenoiser::is_available()
        }
        #[cfg(not(feature = "oidn"))]
        {
            false
        }
    }

    #[cfg(feature = "oidn")]
    fn run_oidn_and_postprocess(
        &mut self,
        scene: &Scene,
        w: u32,
        h: u32,
        frame_index: u32,
        total_samples: u32,
    ) -> Result<(), RenderError> {
        let byte_size = (w as u64) * (h as u64) * 16;
        let count = (w as usize) * (h as usize);
        // Match Blender Cycles' `Accurate` prefilter mode on GPU OIDN (~35 ms Metal overhead),
        // while keeping CPU OIDN fast at high SPP with `cleanAux = false` (safe noisy-aux weights).
        let prefilter_aux = match std::env::var("BARY_OIDN_PREFILTER").as_deref() {
            Ok("0") => false,
            Ok("1") => true,
            _ => {
                total_samples < 24
                    || crate::oidn::OidnDenoiser::global().is_ok_and(|d| d.is_gpu())
            }
        };

        let denoise_res = {
            let acc = self.accum.as_mut().unwrap();
            let mut enc = self
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: crate::dbg_label("OIDN Batched AOV Readback"),
                });
            enc.copy_buffer_to_buffer(&acc.hdr_buf, 0, &acc.oidn_staging, 0, byte_size);
            enc.copy_buffer_to_buffer(&acc.gbuf_albedo, 0, &acc.oidn_staging, byte_size, byte_size);
            enc.copy_buffer_to_buffer(
                &acc.gbuf_normal,
                0,
                &acc.oidn_staging,
                byte_size * 2,
                byte_size,
            );
            self.ctx.queue.submit(Some(enc.finish()));

            let slice = acc.oidn_staging.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            let _ = self.ctx.device.poll(wgpu::PollType::wait_indefinitely());
            rx.recv()
                .map_err(|e| RenderError::BufferMap(e.to_string()))?
                .map_err(|e| RenderError::BufferMap(format!("{e:?}")))?;

            let res = {
                let data = slice
                    .get_mapped_range()
                    .map_err(|e| RenderError::BufferMap(format!("{e:?}")))?;
                let floats: &[[f32; 4]] = bytemuck::cast_slice(&data);
                let hdr_s = &floats[..count];
                let alb_s = &floats[count..count * 2];
                let nrm_s = &floats[count * 2..count * 3];
                crate::oidn::OidnDenoiser::global().and_then(|d| {
                    d.denoise_hdr_slices(
                        w,
                        h,
                        hdr_s,
                        alb_s,
                        nrm_s,
                        &mut acc.oidn_out_hdr,
                        prefilter_aux,
                    )
                })
            };
            acc.oidn_staging.unmap();
            if res.is_ok() {
                self.ctx
                    .queue
                    .write_buffer(&acc.hdr_buf, 0, bytemuck::cast_slice(&acc.oidn_out_hdr));
            }
            res
        };

        match denoise_res {
            Ok(label) => {
                self.last_denoiser_label = label;
            }
            Err(err) => {
                eprintln!("[bary-pro] OIDN denoise warning ({err}); keeping raw HDR");
                self.last_denoiser_label = "raw_oidn_fallback";
            }
        }
        let acc = self.accum.as_ref().unwrap();
        self.write_post_params(scene, acc, w, h, frame_index);

        let mut enc = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: crate::dbg_label("Cinema Pro PostProcess (5-Mip Bloom + AgX)"),
            });
        self.encode_bloom_and_tonemap(&mut enc, scene, acc, w, h);
        self.ctx.queue.submit(Some(enc.finish()));
        Ok(())
    }

    #[cfg(not(feature = "oidn"))]
    fn run_oidn_and_postprocess(
        &mut self,
        _scene: &Scene,
        _w: u32,
        _h: u32,
        _frame_index: u32,
        _total_samples: u32,
    ) -> Result<(), RenderError> {
        Ok(())
    }

    fn write_post_params(
        &self,
        scene: &Scene,
        acc: &GpuAccumBuffers,
        w: u32,
        h: u32,
        frame_index: u32,
    ) {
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
            src_width: w,
            src_height: h,
        };
        let do_bloom = scene.environment.bloom_intensity > 0.0005 && !acc.bloom_mips.is_empty();
        if do_bloom {
            self.ctx
                .queue
                .write_buffer(&self.post_params_bufs[0], 0, bytemuck::bytes_of(&base_post));
            let n = acc.bloom_mips.len().min(7);
            for k in 0..n {
                let (sw, sh) = if k == 0 {
                    (w, h)
                } else {
                    (acc.bloom_mips[k - 1].0, acc.bloom_mips[k - 1].1)
                };
                let (dw, dh) = (acc.bloom_mips[k].0, acc.bloom_mips[k].1);
                let dp = PostParams {
                    width: dw,
                    height: dh,
                    mode: u32::from(k == 0),
                    src_width: sw,
                    src_height: sh,
                    ..base_post
                };
                self.ctx.queue.write_buffer(
                    &self.post_params_bufs[1 + k],
                    0,
                    bytemuck::bytes_of(&dp),
                );
            }
            for rev in 0..n {
                let k = n - 1 - rev;
                let (sw, sh) = (acc.bloom_mips[k].0, acc.bloom_mips[k].1);
                let (dw, dh) = if k == 0 {
                    (w, h)
                } else {
                    (acc.bloom_mips[k - 1].0, acc.bloom_mips[k - 1].1)
                };
                let up_mode = if k < acc.bloom_extra_hidpi {
                    2
                } else if k == acc.bloom_extra_hidpi {
                    1
                } else {
                    0
                };
                let up = PostParams {
                    width: dw,
                    height: dh,
                    mode: up_mode,
                    src_width: sw,
                    src_height: sh,
                    ..base_post
                };
                self.ctx.queue.write_buffer(
                    &self.post_params_bufs[8 + rev],
                    0,
                    bytemuck::bytes_of(&up),
                );
            }
        }
        let tonemap_p = PostParams {
            mode: tone_mode,
            ..base_post
        };
        self.ctx
            .queue
            .write_buffer(&self.post_params_bufs[15], 0, bytemuck::bytes_of(&tonemap_p));
    }

    fn encode_bloom_and_tonemap(
        &self,
        enc: &mut wgpu::CommandEncoder,
        scene: &Scene,
        acc: &GpuAccumBuffers,
        w: u32,
        h: u32,
    ) {
        let do_bloom = scene.environment.bloom_intensity > 0.0005 && !acc.bloom_mips.is_empty();
        if do_bloom {
            let n = acc.bloom_mips.len().min(7);
            self.encode_post_pass(
                enc,
                &self.bloom_extract_pipeline,
                &self.post_params_bufs[0],
                &acc.hdr_buf,
                &acc.bloom_mips[0].2,
                &acc.bloom_a,
                &acc.output_view,
                w.div_ceil(8),
                h.div_ceil(8),
            );
            for k in 0..n {
                let src = if k == 0 { &acc.bloom_a } else { &acc.bloom_mips[k - 1].2 };
                let (dw, dh, ref dst) = acc.bloom_mips[k];
                self.encode_post_pass(
                    enc,
                    &self.bloom_downsample_pipeline,
                    &self.post_params_bufs[1 + k],
                    &acc.hdr_buf,
                    src,
                    dst,
                    &acc.output_view,
                    dw.div_ceil(8),
                    dh.div_ceil(8),
                );
            }
            for rev in 0..n {
                let k = n - 1 - rev;
                let src = &acc.bloom_mips[k].2;
                let (dw, dh, dst) = if k == 0 {
                    (w, h, &acc.bloom_a)
                } else {
                    (acc.bloom_mips[k - 1].0, acc.bloom_mips[k - 1].1, &acc.bloom_mips[k - 1].2)
                };
                self.encode_post_pass(
                    enc,
                    &self.bloom_upsample_pipeline,
                    &self.post_params_bufs[8 + rev],
                    &acc.hdr_buf,
                    src,
                    dst,
                    &acc.output_view,
                    dw.div_ceil(8),
                    dh.div_ceil(8),
                );
            }
        }
        self.encode_post_pass(
            enc,
            &self.tonemap_pipeline,
            &self.post_params_bufs[15],
            &acc.hdr_buf,
            &acc.bloom_a,
            &acc.bloom_mips[0].2,
            &acc.output_view,
            w.div_ceil(8),
            h.div_ceil(8),
        );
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
            label: crate::dbg_label("PostProcess BG"),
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
            label: crate::dbg_label("Cinema PostProcess"),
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

/// Compute resolution-independent Cinema Fog-Glow mipmap pyramid dimensions.
/// Standard `<= 1080p` uses 5 octaves (`1/2..1/32`); `4K`/`8K` prepend 1–2 anti-aliased
/// high-DPI octaves so the 5-octave pyramid solves on the exact same normalized grid (`~960x540 -> 60x34`).
fn bloom_mip_chain(w: u32, h: u32) -> (Vec<(u32, u32)>, usize) {
    let mut extra_hidpi = 0usize;
    let mut bh = h;
    while bh > 1620 && extra_hidpi < 2 {
        bh = bh.div_ceil(2);
        extra_hidpi += 1;
    }
    let target_levels = (5 + extra_hidpi).min(7);
    let mut mips = Vec::with_capacity(target_levels);
    let (mut cw, mut ch) = (w.max(1), h.max(1));
    for _ in 0..target_levels {
        let nw = cw.div_ceil(2).max(1);
        let nh = ch.div_ceil(2).max(1);
        mips.push((nw, nh));
        cw = nw;
        ch = nh;
        if cw <= 2 && ch <= 2 {
            break;
        }
    }
    let valid_extra = extra_hidpi.min(mips.len().saturating_sub(1));
    (mips, valid_extra)
}

fn camera_basis(camera: &Camera, aspect: f32) -> (Vec3, Vec3, Vec3) {
    let forward = (camera.target - camera.position).normalize_or(Vec3::NEG_Z);
    let up_hint = if forward.dot(camera.up.normalize_or(Vec3::Y)).abs() > 0.995 {
        Vec3::Z
    } else {
        camera.up.normalize_or(Vec3::Y)
    };
    let right = forward.cross(up_hint).normalize_or(Vec3::X);
    let cam_up = right.cross(forward).normalize_or(Vec3::Y);
    let half_scale = if camera.is_orthographic() {
        camera.ortho_half_height
    } else {
        (camera.fov_y_deg.clamp(5.0, 140.0).to_radians() * 0.5).tan()
    };
    (forward, right * half_scale * aspect, cam_up * half_scale)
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
        // Match Blender Cycles Nishita `sun_rotation = 270° - az` mapped to Bary Y-up:
        // sun_bary = (-cos(e)*cos(az), sin(e), +cos(e)*sin(az))
        let to_sun = Vec3::new(
            -elev.cos() * azim.cos(),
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

/// Fast content fingerprint covering visible entities, transforms, mesh geometry keys,
/// materials, lights, and environment sky parameters so `GpuSceneAccel` can never serve
/// a stale BVH/TLAS after `scene_clear`, `undo`, snapshot restore, or across distinct `Scene`s.
fn compute_scene_fingerprint(scene: &Scene) -> u64 {
    let mut h: u64 = 14695981039346656037;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(1099511628211);
    };
    mix(&mut h, scene.version);
    mix(&mut h, scene.entities.len() as u64);
    mix(&mut h, scene.meshes.len() as u64);
    mix(&mut h, scene.materials.len() as u64);
    mix(&mut h, scene.lights.len() as u64);

    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        mix(&mut h, eid.0);
        if let Some(mid) = ent.mesh_id {
            mix(&mut h, mid.0);
            if let Some(asset) = scene.meshes.get(&mid) {
                let bk = compute_blas_key(mid, &asset.mesh);
                mix(&mut h, bk.generation);
                mix(&mut h, bk.vert_count as u64);
                mix(&mut h, bk.idx_count as u64);
                mix(&mut h, bk.geom_fp);
            }
        }
        if let Some(mat_id) = ent.material_id {
            mix(&mut h, mat_id.0);
        }
        for c in scene.world_matrix(eid).to_cols_array() {
            mix(&mut h, c.to_bits() as u64);
        }
    }
    for (&mid, m) in &scene.materials {
        mix(&mut h, mid.0);
        for f in [
            m.base_color[0],
            m.base_color[1],
            m.base_color[2],
            m.base_color[3],
            m.metallic,
            m.roughness,
            m.emissive[0],
            m.emissive[1],
            m.emissive[2],
            m.emissive_strength,
            m.transmission,
            m.ior,
            m.clearcoat,
            m.clearcoat_roughness,
            m.sheen,
            m.sheen_tint[0],
            m.sheen_tint[1],
            m.sheen_tint[2],
            m.sheen_roughness,
            m.anisotropy,
            m.anisotropy_rotation,
            m.specular_factor,
            m.specular_color[0],
            m.specular_color[1],
            m.specular_color[2],
            m.subsurface,
            m.subsurface_color[0],
            m.subsurface_color[1],
            m.subsurface_color[2],
            m.subsurface_radius[0],
            m.subsurface_radius[1],
            m.subsurface_radius[2],
            m.absorption_color[0],
            m.absorption_color[1],
            m.absorption_color[2],
            m.absorption_distance,
            m.dispersion,
            m.iridescence,
            m.iridescence_ior,
            m.iridescence_thickness_nm,
            m.alpha_cutoff,
            m.normal_scale,
        ] {
            mix(&mut h, f.to_bits() as u64);
        }
        mix(&mut h, m.alpha_mode as u64);
        mix(&mut h, u64::from(m.double_sided));
        mix(&mut h, u64::from(m.unlit));
        for tid in [
            m.albedo_texture,
            m.normal_texture,
            m.metallic_roughness_texture,
            m.emissive_texture,
            m.anisotropy_texture,
        ] {
            mix(&mut h, tid.map_or(u64::MAX, |t| t.0));
        }
    }
    for (&lid, l) in &scene.lights {
        mix(&mut h, lid.0);
        mix(&mut h, u64::from(l.enabled));
        mix(&mut h, l.kind as u64);
        mix(&mut h, l.unit as u64);
        mix(&mut h, u64::from(l.visible_to_camera));
        for f in [
            l.position.x,
            l.position.y,
            l.position.z,
            l.direction.x,
            l.direction.y,
            l.direction.z,
            l.color[0],
            l.color[1],
            l.color[2],
            l.intensity,
            l.size[0],
            l.size[1],
            l.spread_deg,
            l.inner_cone_deg,
            l.outer_cone_deg,
        ] {
            mix(&mut h, f.to_bits() as u64);
        }
    }
    let env = &scene.environment;
    mix(&mut h, env.sky_model as u64);
    for f in [
        env.ambient_intensity,
        env.sun_elevation_deg,
        env.sun_azimuth_deg,
        env.fog_density,
        env.exposure,
    ] {
        mix(&mut h, f.to_bits() as u64);
    }
    if let Some(p) = &env.hdri_path {
        for b in p.as_bytes() {
            mix(&mut h, *b as u64);
        }
    }
    h
}

fn compute_blas_key(mesh_id: MeshId, mesh: &TriMesh) -> BlasKey {
    let mut h: u64 = 14695981039346656037;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(1099511628211);
    };
    mix(&mut h, mesh.vertices.len() as u64);
    mix(&mut h, mesh.indices.len() as u64);
    if !mesh.vertices.is_empty() {
        let step = (mesh.vertices.len() / 16).max(1);
        for v in mesh.vertices.iter().step_by(step).take(16) {
            for f in v.position.iter().chain(v.normal.iter()).chain(v.uv.iter()) {
                mix(&mut h, f.to_bits() as u64);
            }
        }
    }
    if !mesh.indices.is_empty() {
        let step = (mesh.indices.len() / 16).max(1);
        for &idx in mesh.indices.iter().step_by(step).take(16) {
            mix(&mut h, idx as u64);
        }
    }
    BlasKey {
        mesh_id,
        generation: mesh.generation,
        vert_count: mesh.vertices.len(),
        idx_count: mesh.indices.len(),
        geom_fp: h,
    }
}

fn build_cached_blas(mesh: &TriMesh) -> CachedBlas {
    let bvh = MeshBvh::build(mesh);
    let local_aabb = bvh.root_aabb();
    let mut local_geom = Vec::with_capacity(bvh.tri_indices.len());
    let mut local_shade = Vec::with_capacity(bvh.tri_indices.len());
    let clean_uv = |uv: [f32; 2]| -> [f32; 2] {
        [
            if uv[0].is_finite() { uv[0] } else { 0.0 },
            if uv[1].is_finite() { uv[1] } else { 0.0 },
        ]
    };
    for &ti in &bvh.tri_indices {
        let base = ti as usize * 3;
        let v0 = mesh.vertices[mesh.indices[base] as usize];
        let v1 = mesh.vertices[mesh.indices[base + 1] as usize];
        let v2 = mesh.vertices[mesh.indices[base + 2] as usize];
        let p0 = v0.pos();
        let e1 = v1.pos() - p0;
        let e2 = v2.pos() - p0;
        let uv0 = clean_uv(v0.uv);
        let uv1 = clean_uv(v1.uv);
        let uv2 = clean_uv(v2.uv);
        local_geom.push(GpuTriGeom {
            v0: [p0.x, p0.y, p0.z, uv0[0]],
            e1: [e1.x, e1.y, e1.z, uv0[1]],
            e2: [e2.x, e2.y, e2.z, uv1[0]],
        });
        local_shade.push(GpuTriShade {
            n0: [v0.normal[0], v0.normal[1], v0.normal[2], uv1[1]],
            n1: [v1.normal[0], v1.normal[1], v1.normal[2], uv2[0]],
            n2: [v2.normal[0], v2.normal[1], v2.normal[2], uv2[1]],
            c012: [
                pack_rgba8_unorm(v0.color),
                pack_rgba8_unorm(v1.color),
                pack_rgba8_unorm(v2.color),
                0,
            ],
        });
    }
    CachedBlas {
        bvh,
        local_geom,
        local_shade,
        local_aabb,
    }
}

/// Build a compact SAH Linear BVH2 TLAS over instance world-space AABBs
/// (max depth 15 + BLAS depth 20 = 35 < GPU 36-entry stack -> zero stack overflow!).
/// Uses exact sorted object-sweep SAH for small nodes (`<= 24` instances) and 16-bin SAH
/// for larger nodes so giant enclosing sky domes / ground planes are cleanly isolated at the top.
fn build_tlas_bvh(aabbs: &[Aabb]) -> (Vec<BvhNode>, Vec<u32>) {
    if aabbs.is_empty() {
        return (Vec::new(), Vec::new());
    }
    #[derive(Clone, Copy)]
    struct InstInfo {
        idx: u32,
        aabb: Aabb,
        centroid: Vec3,
    }
    #[inline]
    fn half_area(b: Aabb) -> f32 {
        if b.min.x > b.max.x {
            return 0.0;
        }
        let s = (b.max - b.min).max(Vec3::ZERO);
        s.x * s.y + s.y * s.z + s.z * s.x
    }

    let mut infos: Vec<InstInfo> = aabbs
        .iter()
        .enumerate()
        .map(|(i, &aabb)| InstInfo {
            idx: i as u32,
            aabb,
            centroid: aabb.center(),
        })
        .collect();

    fn build_rec(
        infos: &mut [InstInfo],
        nodes: &mut Vec<BvhNode>,
        order: &mut Vec<u32>,
        depth: usize,
    ) -> u32 {
        let mut bounds = Aabb::EMPTY;
        let mut cbounds = Aabb::EMPTY;
        for info in infos.iter() {
            bounds.expand_aabb(info.aabb);
            cbounds.expand_point(info.centroid);
        }
        let extent = cbounds.size();
        if infos.len() <= 1 || depth >= 15 || extent.max_element() < 1e-6 {
            let node_idx = nodes.len() as u32;
            let first = order.len() as u32;
            for info in infos.iter() {
                order.push(info.idx);
            }
            nodes.push(BvhNode {
                aabb_min: bounds.min.to_array(),
                left_or_first: first,
                aabb_max: bounds.max.to_array(),
                tri_count: infos.len() as u32,
            });
            return node_idx;
        }

        let mut mid = 0usize;
        let rem_depth = 15 - depth;
        if rem_depth < 15 && (infos.len() >> rem_depth) > 1 {
            // Depth-budget balanced bisection: only triggers for extreme 16k+ instance scenes,
            // keeping full 16-bin SAH + object-sweep SAH active all the way down on 1k-2k scenes!
            let axis = if extent.x >= extent.y && extent.x >= extent.z {
                0
            } else if extent.y >= extent.z {
                1
            } else {
                2
            };
            mid = infos.len() / 2;
            infos.select_nth_unstable_by(mid, |a, b| a.centroid[axis].total_cmp(&b.centroid[axis]));
        } else if infos.len() <= 24 {
            // Exact sorted object-sweep SAH across all 3 axes (isolates giant enclosing sky domes / ground planes!)
            let n = infos.len();
            let mut best_cost = f32::INFINITY;
            let mut best_axis = 0usize;
            let mut best_mid = n / 2;
            let mut right_area = [0.0f32; 24];
            for axis in 0..3 {
                infos.sort_by(|a, b| a.centroid[axis].total_cmp(&b.centroid[axis]));
                let mut rb = Aabb::EMPTY;
                for i in (1..n).rev() {
                    rb.expand_aabb(infos[i].aabb);
                    right_area[i] = half_area(rb);
                }
                let mut lb = Aabb::EMPTY;
                for i in 0..(n - 1) {
                    lb.expand_aabb(infos[i].aabb);
                    let lc = (i + 1) as f32;
                    let rc = (n - 1 - i) as f32;
                    let cost = half_area(lb) * lc + right_area[i + 1] * rc;
                    if cost < best_cost {
                        best_cost = cost;
                        best_axis = axis;
                        best_mid = i + 1;
                    }
                }
            }
            infos.sort_by(|a, b| a.centroid[best_axis].total_cmp(&b.centroid[best_axis]));
            mid = best_mid;
        } else {
            // True 16-Bin Surface Area Heuristic (SAH) across all 3 axes!
            const BINS: usize = 16;
            let mut best_cost = f32::INFINITY;
            let mut best_axis = 0usize;
            let mut best_split = 0.0f32;

            for axis in 0..3 {
                let ext = extent[axis];
                if ext < 1e-6 {
                    continue;
                }
                let min_c = cbounds.min[axis];
                let scale = (BINS as f32) / ext;
                let mut bin_bounds = [Aabb::EMPTY; BINS];
                let mut bin_counts = [0u32; BINS];
                for info in infos.iter() {
                    let b = (((info.centroid[axis] - min_c) * scale) as usize).min(BINS - 1);
                    bin_bounds[b].expand_aabb(info.aabb);
                    bin_counts[b] += 1;
                }
                let mut right_area = [0.0f32; BINS - 1];
                let mut right_cnt = [0u32; BINS - 1];
                let mut rb = Aabb::EMPTY;
                let mut rc = 0u32;
                for i in (1..BINS).rev() {
                    rb.expand_aabb(bin_bounds[i]);
                    rc += bin_counts[i];
                    right_area[i - 1] = half_area(rb);
                    right_cnt[i - 1] = rc;
                }
                let mut lb = Aabb::EMPTY;
                let mut lc = 0u32;
                for i in 0..(BINS - 1) {
                    lb.expand_aabb(bin_bounds[i]);
                    lc += bin_counts[i];
                    if lc == 0 || right_cnt[i] == 0 {
                        continue;
                    }
                    let cost = half_area(lb) * (lc as f32) + right_area[i] * (right_cnt[i] as f32);
                    if cost < best_cost {
                        best_cost = cost;
                        best_axis = axis;
                        best_split = min_c + ((i + 1) as f32) * (ext / (BINS as f32));
                    }
                }
            }

            if best_cost.is_finite() {
                for i in 0..infos.len() {
                    if infos[i].centroid[best_axis] < best_split {
                        infos.swap(i, mid);
                        mid += 1;
                    }
                }
            }
            if mid == 0 || mid == infos.len() {
                mid = infos.len() / 2;
            }
        }

        let node_idx = nodes.len() as u32;
        nodes.push(BvhNode {
            aabb_min: bounds.min.to_array(),
            left_or_first: 0,
            aabb_max: bounds.max.to_array(),
            tri_count: 0,
        });
        let (left_slice, right_slice) = infos.split_at_mut(mid);
        let _left = build_rec(left_slice, nodes, order, depth + 1);
        let right = build_rec(right_slice, nodes, order, depth + 1);
        nodes[node_idx as usize].left_or_first = right;
        node_idx
    }

    let mut nodes = Vec::with_capacity(aabbs.len() * 2);
    let mut order = Vec::with_capacity(aabbs.len());
    build_rec(&mut infos, &mut nodes, &mut order, 0);
    (nodes, order)
}

fn mean_texture_linear_rgb(scene: &Scene, tid: TextureId) -> [f32; 3] {
    let Some(tex) = scene.textures.get(&tid) else {
        return [1.0; 3];
    };
    let n_px = (tex.width as usize).saturating_mul(tex.height as usize);
    if n_px == 0 || tex.pixels.len() < 4 {
        return [1.0; 3];
    }
    let stride = (n_px / 256).max(1);
    let mut sum = [0.0f64; 3];
    let mut cnt = 0usize;
    for i in (0..n_px).step_by(stride) {
        let base = i * 4;
        if base + 2 >= tex.pixels.len() {
            break;
        }
        let r = tex.pixels[base] as f32 / 255.0;
        let g = tex.pixels[base + 1] as f32 / 255.0;
        let b = tex.pixels[base + 2] as f32 / 255.0;
        sum[0] += if tex.srgb { srgb_to_linear(r) } else { r } as f64;
        sum[1] += if tex.srgb { srgb_to_linear(g) } else { g } as f64;
        sum[2] += if tex.srgb { srgb_to_linear(b) } else { b } as f64;
        cnt += 1;
    }
    if cnt == 0 {
        [1.0; 3]
    } else {
        [
            (sum[0] / cnt as f64) as f32,
            (sum[1] / cnt as f64) as f32,
            (sum[2] / cnt as f64) as f32,
        ]
    }
}

fn pack_pt_lights_and_emissive(
    scene: &Scene,
    mat_map: &[(bary_scene::MaterialId, u32)],
    gpu_mats: &mut [GpuPtMaterial],
) -> (Vec<GpuPtLight>, u32, u32, f32) {
    let mut out = Vec::new();
    for l in scene.lights.values() {
        let eff_int = l.effective_radiometric_intensity();
        if !l.enabled || eff_int <= 1e-5 {
            continue;
        }
        let col_lin = [
            srgb_to_linear(l.color[0]) * eff_int,
            srgb_to_linear(l.color[1]) * eff_int,
            srgb_to_linear(l.color[2]) * eff_int,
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
            LightKind::Directional => (0.0, 1.0, 0.0, 0.0, (lum * 45.0).max(0.1), -1.0, 1.0),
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
            -elev_rad.cos() * azim_rad.cos(),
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

    // Collect Emissive Mesh Triangles into the unified Power-Weighted Light CDF!
    // Per-material all-or-nothing registration preserves exact Veach MIS energy conservation.
    let mut emissive_by_mat: Vec<(u32, Vec<GpuPtLight>)> = Vec::new();
    let mut tex_mean_cache: Vec<(TextureId, [f32; 3])> = Vec::new();

    for (&eid, ent) in &scene.entities {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let (Some(mesh_id), Some(mat_id)) = (ent.mesh_id, ent.material_id) else {
            continue;
        };
        let (Some(asset), Some(mat), Some(mat_idx)) = (
            scene.meshes.get(&mesh_id),
            scene.materials.get(&mat_id),
            mat_map.binary_search_by_key(&mat_id, |&(k, _)| k).ok().map(|i| mat_map[i].1),
        ) else {
            continue;
        };
        if mat.emissive_strength <= 1e-4 {
            continue;
        }
        let mut emit_rgb = [
            srgb_to_linear(mat.emissive[0]) * mat.emissive_strength,
            srgb_to_linear(mat.emissive[1]) * mat.emissive_strength,
            srgb_to_linear(mat.emissive[2]) * mat.emissive_strength,
        ];
        if let Some(etid) = mat.emissive_texture {
            let mean = match tex_mean_cache.binary_search_by_key(&etid, |&(k, _)| k) {
                Ok(pos) => tex_mean_cache[pos].1,
                Err(pos) => {
                    let m = mean_texture_linear_rgb(scene, etid);
                    tex_mean_cache.insert(pos, (etid, m));
                    m
                }
            };
            emit_rgb[0] *= mean[0];
            emit_rgb[1] *= mean[1];
            emit_rgb[2] *= mean[2];
        }
        let emit_lum = 0.2126 * emit_rgb[0] + 0.7152 * emit_rgb[1] + 0.0722 * emit_rgb[2];
        if emit_lum <= 1e-3 {
            continue;
        }

        let world = scene.world_matrix(eid);
        if world.determinant().abs() < 1e-10 {
            continue;
        }
        let mesh = &asset.mesh;
        let vlen = mesh.vertices.len();
        let entry = match emissive_by_mat.binary_search_by_key(&mat_idx, |&(k, _)| k) {
            Ok(pos) => &mut emissive_by_mat[pos].1,
            Err(pos) => {
                emissive_by_mat.insert(pos, (mat_idx, Vec::new()));
                &mut emissive_by_mat[pos].1
            }
        };
        for tri in mesh.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= vlen || i1 >= vlen || i2 >= vlen {
                continue;
            }
            let p0 = world.transform_point3(mesh.vertices[i0].pos());
            let p1 = world.transform_point3(mesh.vertices[i1].pos());
            let p2 = world.transform_point3(mesh.vertices[i2].pos());
            let e1 = p1 - p0;
            let e2 = p2 - p0;
            let cross_e = e1.cross(e2);
            let dbl_area = cross_e.length();
            if !dbl_area.is_finite() || dbl_area < 1e-7 {
                continue;
            }
            let area = 0.5 * dbl_area;
            let gn = cross_e / dbl_area;
            let power = (emit_lum * area * std::f32::consts::PI).max(1e-5);
            entry.push(GpuPtLight {
                pos_kind: [p0.x, p0.y, p0.z, 5.0],
                dir_area: [gn.x, gn.y, gn.z, area],
                u_axis_halfw: [e1.x, e1.y, e1.z, mat_idx as f32],
                v_axis_halfh: [e2.x, e2.y, e2.z, 0.0],
                color_int: [emit_rgb[0], emit_rgb[1], emit_rgb[2], power],
                params: [0.0, 1.0, 0.0, 0.0],
            });
        }
    }

    // Add emissive material groups smallest-count / highest-power first within MAX_EMISSIVE_CDF_TRIS
    let mut groups: Vec<(u32, f32, Vec<GpuPtLight>)> = emissive_by_mat
        .into_iter()
        .map(|(midx, tris)| {
            let total_p: f32 = tris.iter().map(|t| t.color_int[3]).sum();
            (midx, total_p, tris)
        })
        .collect();
    groups.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut emissive_added = 0usize;
    for (mat_idx, _, tris) in groups {
        if tris.is_empty() || emissive_added + tris.len() > MAX_EMISSIVE_CDF_TRIS {
            continue;
        }
        emissive_added += tris.len();
        out.extend(tris);
        if let Some(gm) = gpu_mats.get_mut(mat_idx as usize) {
            gm.alpha_meta[1] |= 1; // Bit 0: all triangles of this material are in Light CDF -> apply Veach MIS
        }
    }

    // Build exact O(N) Walker-Vose Alias Table for O(1) single-read GPU power-weighted light sampling!
    // Packs `alias_prob` in `params[0]` and `(alias_idx << 1) | visible_bit` in `params[3]` (zero extra bytes).
    let total_power: f32 = out.iter().map(|l| l.color_int[3]).sum();
    let count = out.len() as u32;
    if count > 0 {
        let n = out.len();
        let inv_mean = if total_power > 1e-6 {
            (n as f32) / total_power
        } else {
            0.0
        };
        let mut scaled = vec![1.0f32; n];
        let mut small = Vec::with_capacity(n);
        let mut large = Vec::with_capacity(n);
        for (i, l) in out.iter().enumerate() {
            let p = if inv_mean > 0.0 {
                (l.color_int[3] * inv_mean).max(0.0)
            } else {
                1.0
            };
            scaled[i] = p;
            if p < 1.0 {
                small.push(i);
            } else {
                large.push(i);
            }
        }
        let mut alias_prob = vec![1.0f32; n];
        let mut alias_idx = (0..n).collect::<Vec<usize>>();
        while let (Some(s), Some(l)) = (small.pop(), large.pop()) {
            alias_prob[s] = scaled[s].clamp(0.0, 1.0);
            alias_idx[s] = l;
            scaled[l] = (scaled[l] + scaled[s]) - 1.0;
            if scaled[l] < 1.0 {
                small.push(l);
            } else {
                large.push(l);
            }
        }
        for i in small.into_iter().chain(large) {
            alias_prob[i] = 1.0;
            alias_idx[i] = i;
        }
        for (i, l) in out.iter_mut().enumerate() {
            let vis_bit = if l.params[3] > 0.5 { 1u32 } else { 0u32 };
            let packed = ((alias_idx[i] as u32) << 1) | vis_bit;
            l.params[0] = alias_prob[i];
            l.params[3] = packed as f32;
        }
    }
    if out.is_empty() {
        out.push(GpuPtLight::zeroed());
    }
    (out, count, emissive_added as u32, total_power.max(1e-6))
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
///
/// Automatically downsamples the largest textures by 2x2 box filtering ONLY if total texel bytes
/// would exceed `max_binding_bytes` (guaranteeing zero `wgpu` storage-buffer validation panics on
/// 4K/8K multi-texture cinema assets even on constrained GPUs!).
fn pack_pt_textures(
    scene: &Scene,
    max_binding_bytes: usize,
) -> (Vec<(TextureId, u32)>, Vec<GpuPtTexture>, Vec<u32>) {
    let mut tex_ids: Vec<TextureId> = Vec::new();
    let mut collect = |tid_opt: Option<TextureId>| {
        if let Some(tid) = tid_opt
            && let Some(t) = scene.textures.get(&tid)
            && t.width > 0
            && t.height > 0
        {
            tex_ids.push(tid);
        }
    };
    for m in scene.materials.values() {
        collect(m.albedo_texture);
        collect(m.normal_texture);
        collect(m.metallic_roughness_texture);
        collect(m.emissive_texture);
        collect(m.anisotropy_texture);
    }
    tex_ids.sort_unstable();
    tex_ids.dedup();

    let max_texels = (max_binding_bytes / 4).saturating_sub(16_384).max(4096);
    // Track per-texture mip shift (0 = native resolution, 1 = 2x2 downsampled, ...)
    let mut shifts: Vec<u32> = vec![0; tex_ids.len()];
    let scaled_dims = |idx: usize, sh: u32| -> (u32, u32) {
        let t = &scene.textures[&tex_ids[idx]];
        ((t.width >> sh).max(1), (t.height >> sh).max(1))
    };
    loop {
        let total: usize = (0..tex_ids.len())
            .map(|i| {
                let (w, h) = scaled_dims(i, shifts[i]);
                (w as usize).saturating_mul(h as usize)
            })
            .sum();
        if total <= max_texels {
            break;
        }
        // Halve the largest texture that can still shrink
        let best = (0..tex_ids.len())
            .filter(|&i| {
                let (w, h) = scaled_dims(i, shifts[i]);
                w > 64 || h > 64
            })
            .max_by_key(|&i| {
                let (w, h) = scaled_dims(i, shifts[i]);
                (w as usize) * (h as usize)
            });
        let Some(bi) = best else { break };
        shifts[bi] += 1;
    }

    let mut tex_map: Vec<(TextureId, u32)> = Vec::with_capacity(tex_ids.len());
    let mut gpu_textures: Vec<GpuPtTexture> = Vec::new();
    let mut gpu_texels: Vec<u32> = Vec::new();

    for (i, &tid) in tex_ids.iter().enumerate() {
        let tex = &scene.textures[&tid];
        let sh = shifts[i];
        let (dw, dh) = scaled_dims(i, sh);
        let texel_count = (dw as usize).saturating_mul(dh as usize);
        if texel_count == 0
            || gpu_texels.len().saturating_add(texel_count) > max_texels
            || u32::try_from(gpu_texels.len() + texel_count).is_err()
        {
            continue;
        }
        let offset = gpu_texels.len() as u32;
        gpu_texels.reserve(texel_count);
        let sw = tex.width as usize;
        let sh_px = tex.height as usize;
        if sh == 0 {
            for p in 0..texel_count {
                let base = p * 4;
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
                gpu_texels.push(
                    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24),
                );
            }
        } else {
            let step = 1usize << sh;
            for y in 0..(dh as usize) {
                let y0 = (y * step).min(sh_px - 1);
                let y1 = (y0 + step).min(sh_px);
                for x in 0..(dw as usize) {
                    let x0 = (x * step).min(sw - 1);
                    let x1 = (x0 + step).min(sw);
                    let (mut sr, mut sg, mut sb, mut sa, mut cnt) = (0u32, 0u32, 0u32, 0u32, 0u32);
                    for sy in y0..y1 {
                        for sx in x0..x1 {
                            let base = (sy * sw + sx) * 4;
                            if base + 3 < tex.pixels.len() {
                                sr += tex.pixels[base] as u32;
                                sg += tex.pixels[base + 1] as u32;
                                sb += tex.pixels[base + 2] as u32;
                                sa += tex.pixels[base + 3] as u32;
                                cnt += 1;
                            }
                        }
                    }
                    let c = cnt.max(1);
                    gpu_texels.push((sr / c) | ((sg / c) << 8) | ((sb / c) << 16) | ((sa / c) << 24));
                }
            }
        }

        let idx = gpu_textures.len() as u32;
        gpu_textures.push(GpuPtTexture {
            offset,
            width: dw,
            height: dh,
            flags: if tex.srgb { 1u32 } else { 0u32 },
        });
        tex_map.push((tid, idx));
    }

    if gpu_textures.is_empty() {
        gpu_textures.push(GpuPtTexture::zeroed());
    }
    if gpu_texels.is_empty() {
        gpu_texels.push(0u32);
    }
    (tex_map, gpu_textures, gpu_texels)
}

fn pack_pt_material(m: &PbrMaterial, tex_map: &[(TextureId, u32)]) -> GpuPtMaterial {
    let (proc_kind, scale, detail, bump, sec_col, r_var, extra2) = match &m.procedural_surface {
        ProceduralSurface::None => (
            0.0,
            m.normal_scale.clamp(0.0, 10.0),
            m.specular_factor.clamp(0.0, 1.0),
            0.0,
            m.specular_color,
            0.0,
            0.0,
        ),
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
        ProceduralSurface::IndustrialPanel {
            panel_size,
            seam_width,
            grime_strength,
            bump_strength,
            roughness_variation,
        } => (
            11.0,
            1.0 / panel_size.max(0.1),
            seam_width.clamp(0.005, 0.25),
            *bump_strength,
            [grime_strength.clamp(0.0, 1.0); 3],
            *roughness_variation,
            0.0,
        ),
        ProceduralSurface::LunarRegolith {
            scale,
            crater_density,
            bump_strength,
            roughness_variation,
        } => (
            12.0,
            scale.max(0.02),
            crater_density.clamp(0.0, 1.5),
            *bump_strength,
            [0.5; 3],
            *roughness_variation,
            0.0,
        ),
    };

    let resolve_tex = |tid: Option<TextureId>| -> u32 {
        tid.and_then(|id| tex_map.binary_search_by_key(&id, |&(k, _)| k).ok().map(|i| tex_map[i].1))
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
            m.absorption_distance.max(0.001),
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
        alpha_meta: [
            alpha_mode,
            // bit 0 = emissive CDF MIS, bit 1 = KHR_materials_unlit, bits 8..15 = sheen_roughness u8
            (if m.unlit { 2 } else { 0 }) | (((m.sheen_roughness.clamp(0.0, 1.0) * 255.0).round() as u32) << 8),
            resolve_tex(m.anisotropy_texture),
            pack_irid_aniso_meta(
                m.iridescence,
                m.iridescence_ior,
                m.iridescence_thickness_nm,
                m.anisotropy_rotation,
            ),
        ],
    }
}

#[inline]
fn pack_irid_aniso_meta(irid: f32, irid_ior: f32, thick_nm: f32, aniso_rot: f32) -> u32 {
    let b0 = (irid.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b1 = (((irid_ior.clamp(1.0, 2.5) - 1.0) / 1.5) * 255.0).round() as u32;
    let b2 = ((thick_nm.clamp(0.0, 1200.0) / 1200.0) * 255.0).round() as u32;
    let rot_norm = aniso_rot.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
    let b3 = (rot_norm.clamp(0.0, 1.0) * 255.0).round() as u32;
    (b0 & 0xFF) | ((b1 & 0xFF) << 8) | ((b2 & 0xFF) << 16) | ((b3 & 0xFF) << 24)
}

fn readback_vec4_buffer(
    ctx: &GpuContext,
    src: &wgpu::Buffer,
    w: u32,
    h: u32,
) -> Result<Vec<[f32; 4]>, RenderError> {
    let byte_size = (w as u64) * (h as u64) * 16;
    let staging = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: crate::dbg_label("AOV Readback Staging"),
        size: byte_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: crate::dbg_label("AOV Readback"),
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
pub(crate) fn load_radiance_hdr(path: &Path) -> Result<(u32, u32, Vec<[f32; 4]>), String> {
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

/// Build a 256x128 Equirectangular 2D Importance Sampling CDF for the active HDRI or Procedural Sky.
/// Area-averages all HDRI pixels inside each cell so pinpoint sun disks & high-intensity LED lamps
/// are never missed by point sampling! Layout: `[0..H]` row CDF, `[H..H+H*W]` col CDFs, `[H+H*W]` active.
fn build_sky_cdf(scene: &Scene, hdri: &GpuHdri) -> Vec<f32> {
    let mut cdf = vec![0.0f32; SKY_CDF_LEN];
    let has_hdri = hdri.width >= 2 && hdri.height >= 2 && !hdri.pixels.is_empty();
    let active = has_hdri
        || (scene.environment.sky_model != SkyModel::BlackStudio
            && scene.environment.ambient_intensity > 0.01);
    if !active {
        return cdf;
    }

    let (sun_to_light, _, _) = resolve_sun(scene);
    let zenith = [
        srgb_to_linear(scene.environment.sky_zenith[0]),
        srgb_to_linear(scene.environment.sky_zenith[1]),
        srgb_to_linear(scene.environment.sky_zenith[2]),
    ];
    let horizon = [
        srgb_to_linear(scene.environment.sky_horizon[0]),
        srgb_to_linear(scene.environment.sky_horizon[1]),
        srgb_to_linear(scene.environment.sky_horizon[2]),
    ];
    let ground = [
        srgb_to_linear(scene.environment.ground_color[0]),
        srgb_to_linear(scene.environment.ground_color[1]),
        srgb_to_linear(scene.environment.ground_color[2]),
    ];
    let luma3 = |c: [f32; 3]| (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).max(0.0);
    let zen_l = luma3(zenith).max(0.02);
    let hor_l = luma3(horizon).max(0.02);
    let gnd_l = luma3(ground).max(0.01);

    let mut row_sums = [0.0f64; SKY_CDF_H];
    let mut weights = vec![0.0f64; SKY_CDF_W * SKY_CDF_H];

    for y in 0..SKY_CDF_H {
        let v = (y as f32 + 0.5) / SKY_CDF_H as f32;
        let theta = v * std::f32::consts::PI;
        let sin_th = theta.sin().max(1e-4);
        let dir_y = theta.cos();
        let mut r_sum = 0.0f64;

        for x in 0..SKY_CDF_W {
            let u = (x as f32 + 0.5) / SKY_CDF_W as f32;
            let phi = (u - 0.5) * std::f32::consts::TAU;
            let dir = Vec3::new(sin_th * phi.cos(), dir_y, sin_th * phi.sin());

            let lum = if has_hdri {
                let hw = hdri.width as usize;
                let hh = hdri.height as usize;
                let hx0 = (x * hw) / SKY_CDF_W;
                let hx1 = (((x + 1) * hw) / SKY_CDF_W).max(hx0 + 1).min(hw);
                let hy0 = (y * hh) / SKY_CDF_H;
                let hy1 = (((y + 1) * hh) / SKY_CDF_H).max(hy0 + 1).min(hh);
                let mut sum = 0.0f64;
                let mut cnt = 0usize;
                for hy in hy0..hy1 {
                    let row = hy * hw;
                    for hx in hx0..hx1 {
                        let p = hdri.pixels[row + hx];
                        sum += luma3([p[0], p[1], p[2]]) as f64;
                        cnt += 1;
                    }
                }
                (sum / (cnt.max(1) as f64)) as f32
            } else {
                match scene.environment.sky_model {
                    SkyModel::NishitaPhysical => {
                        if dir_y < -0.02 {
                            0.04
                        } else {
                            let cos_g = dir.dot(sun_to_light).clamp(-1.0, 1.0);
                            let hor_glow = (-dir_y.max(0.01) * 5.0).exp();
                            let mie = 1.0 / (1.58 - 1.52 * cos_g).max(0.06).powf(1.5);
                            0.45 + 1.4 * hor_glow + 0.35 * mie.min(12.0)
                        }
                    }
                    SkyModel::StudioSoftboxDome => {
                        let top = ((dir_y - 0.68) / 0.28).clamp(0.0, 1.0);
                        let rim = (-(dir_y - 0.18).abs() * 14.0).exp();
                        let base = gnd_l + (hor_l - gnd_l) * ((dir_y + 0.3) / 0.7).clamp(0.0, 1.0);
                        base + top * zen_l * 1.25 + rim * hor_l * 0.35
                    }
                    SkyModel::NightCityGlow => {
                        let haze = (-dir_y.abs() * 9.0).exp() * 0.16;
                        let up = hor_l + (zen_l - hor_l) * dir_y.max(0.0).powf(0.42);
                        (if dir_y >= 0.0 { up } else { gnd_l * 0.4 }) + haze
                    }
                    SkyModel::StudioGradient => {
                        if dir_y >= 0.0 {
                            hor_l + (zen_l - hor_l) * dir_y.powf(0.5)
                        } else {
                            gnd_l * 0.45
                        }
                    }
                    SkyModel::BlackStudio => 0.0,
                }
            };

            let w = ((lum.max(1e-4)) * sin_th) as f64;
            weights[y * SKY_CDF_W + x] = w;
            r_sum += w;
        }
        row_sums[y] = r_sum.max(1e-12);
    }

    let total: f64 = row_sums.iter().sum();
    if total <= 1e-12 {
        return cdf;
    }

    let mut acc_y = 0.0f64;
    for y in 0..SKY_CDF_H {
        acc_y += row_sums[y] / total;
        cdf[y] = (acc_y as f32).min(1.0);
        let row_off = SKY_CDF_H + y * SKY_CDF_W;
        let mut acc_x = 0.0f64;
        for x in 0..SKY_CDF_W {
            acc_x += weights[y * SKY_CDF_W + x] / row_sums[y];
            cdf[row_off + x] = (acc_x as f32).min(1.0);
        }
        cdf[row_off + SKY_CDF_W - 1] = 1.0;
    }
    cdf[SKY_CDF_H - 1] = 1.0;
    cdf[SKY_CDF_H + SKY_CDF_H * SKY_CDF_W] = 1.0; // active flag
    cdf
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
        c.near,
        c.shift_x,
        c.shift_y,
    ];
    let mut h: u64 = 14695981039346656037;
    for v in vals {
        h ^= v.to_bits() as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

#[cfg(test)]
mod bloom_tests {
    use super::*;

    #[test]
    fn bloom_mip_chain_matches_coarsest_grid_across_1080p_4k_and_8k() {
        let (m1080, e1080) = bloom_mip_chain(1920, 1080);
        let (m4k, e4k) = bloom_mip_chain(3840, 2160);
        let (m8k, e8k) = bloom_mip_chain(7680, 4320);
        assert_eq!(e1080, 0);
        assert_eq!(e4k, 1);
        assert_eq!(e8k, 2);
        assert_eq!(m1080.len(), 5);
        assert_eq!(m4k.len(), 6);
        assert_eq!(m8k.len(), 7);
        assert_eq!(m1080.last(), Some(&(60, 34)));
        assert_eq!(m4k.last(), Some(&(60, 34)));
        assert_eq!(m8k.last(), Some(&(60, 34)));
        assert_eq!(m4k[0], (1920, 1080));
        let (mtiny, etiny) = bloom_mip_chain(16, 16);
        assert_eq!(etiny, 0);
        assert!(!mtiny.is_empty());
        assert!(mtiny.iter().all(|&(mw, mh)| mw >= 1 && mh >= 1));
    }
}

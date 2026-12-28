use crate::gizmo::{build_aabb_wireframe, build_gizmo_lines, build_mesh_wireframe_lines};
use crate::types::{
    CameraUniform, GizmoAxis, GizmoMode, GpuLight, LineVertex, MaterialUniform, ModelUniform,
    OffscreenRenderRequest, RenderFrameOutput, RenderStats, SPOT_SHADOW_MAP_SIZE, ShadingMode,
    ShadowUniform, build_gpu_lights, compute_shadow_cascades, compute_spot_shadow_matrix_for_focus,
    entity_id_to_rgb,
};
use bary_geo::Vertex;
use bary_math::{Mat4, Vec3};
use bary_scene::{AlphaMode, Camera, EntityId, MeshId, PbrMaterial, Scene, TextureData, TextureId};
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;
use wgpu::util::DeviceExt;

pub const VIEWPORT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const MSAA_SAMPLES: u32 = 4;
const SHADOW_MAP_SIZE: u32 = 2048;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("no suitable GPU adapter found")]
    NoAdapter,
    #[error("failed to request GPU device: {0}")]
    DeviceRequest(String),
    #[error("buffer map failed: {0}")]
    BufferMap(String),
}

/// Shared native GPU device & queue (Metal on Apple Silicon, Vulkan/DX12 elsewhere).
#[derive(Clone)]
pub struct GpuContext {
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
    pub adapter_name: String,
    pub backend_name: String,
}

impl GpuContext {
    pub fn new_headless() -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let candidates = [
            wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            },
            wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            },
            wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: None,
                force_fallback_adapter: true,
                apply_limit_buckets: false,
            },
        ];

        let mut last_device_err: Option<String> = None;
        for opts in &candidates {
            let Ok(adapter) = pollster::block_on(instance.request_adapter(opts)) else {
                continue;
            };
            let info = adapter.get_info();
            let adapter_limits = adapter.limits();
            let required_limits = wgpu::Limits {
                max_storage_buffers_per_shader_stage: adapter_limits
                    .max_storage_buffers_per_shader_stage
                    .min(16),
                max_storage_buffer_binding_size: adapter_limits
                    .max_storage_buffer_binding_size
                    .min(1024 * 1024 * 1024),
                max_buffer_size: adapter_limits
                    .max_buffer_size
                    .min(1024 * 1024 * 1024),
                ..wgpu::Limits::default()
            };
            match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: crate::dbg_label("Bary Studio Headless GPU"),
                required_features: wgpu::Features::empty(),
                required_limits,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })) {
                Ok((device, queue)) => {
                    return Ok(Self {
                        device: Arc::new(device),
                        queue: Arc::new(queue),
                        adapter_name: info.name,
                        backend_name: format!("{:?}", info.backend),
                    });
                }
                Err(e) => {
                    last_device_err = Some(e.to_string());
                }
            }
        }

        match last_device_err {
            Some(err) => Err(RenderError::DeviceRequest(err)),
            None => Err(RenderError::NoAdapter),
        }
    }

    pub fn from_parts(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        adapter_name: String,
        backend_name: String,
    ) -> Self {
        Self {
            device,
            queue,
            adapter_name,
            backend_name,
        }
    }
}

/// Cached GPU buffers for a `TriMesh` keyed by `MeshId` + `generation` + geometry fingerprint.
struct GpuMesh {
    generation: u64,
    content_fp: u64,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
}

struct GpuTexture {
    generation: u64,
    content_fp: u64,
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
}

fn mesh_content_fp(mesh: &bary_geo::TriMesh) -> u64 {
    let mut h: u64 = 14695981039346656037;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(1099511628211);
    };
    mix(&mut h, mesh.vertices.len() as u64);
    mix(&mut h, mesh.indices.len() as u64);
    if !mesh.vertices.is_empty() {
        let step = (mesh.vertices.len() / 8).max(1);
        for v in mesh.vertices.iter().step_by(step).take(8) {
            for f in v.position {
                mix(&mut h, f.to_bits() as u64);
            }
        }
    }
    h
}

fn texture_content_fp(tex: &TextureData) -> u64 {
    let mut h: u64 = 14695981039346656037;
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(1099511628211);
    };
    mix(&mut h, tex.width as u64);
    mix(&mut h, tex.height as u64);
    mix(&mut h, tex.pixels.len() as u64);
    mix(&mut h, u64::from(tex.srgb));
    if !tex.pixels.is_empty() {
        let step = (tex.pixels.len() / 32).max(1);
        for &b in tex.pixels.iter().step_by(step).take(32) {
            mix(&mut h, b as u64);
        }
    }
    h
}

/// Managed render target textures (resolve color + 4x MSAA color + 4x MSAA depth).
pub struct ViewportTarget {
    pub width: u32,
    pub height: u32,
    pub color_texture: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    pub msaa_texture: wgpu::Texture,
    pub msaa_view: wgpu::TextureView,
    pub depth_texture: wgpu::Texture,
    pub depth_view: wgpu::TextureView,
}

impl ViewportTarget {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: crate::dbg_label("Bary Studio Viewport Color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: VIEWPORT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let msaa_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: crate::dbg_label("Bary Studio Viewport MSAA"),
            size,
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: VIEWPORT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_view = msaa_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: crate::dbg_label("Bary Studio Viewport Depth"),
            size,
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            width: w,
            height: h,
            color_texture,
            color_view,
            msaa_texture,
            msaa_view,
            depth_texture,
            depth_view,
        }
    }

    /// Safely resize the render target. Returns `false` as a no-op if `width == 0 || height == 0`
    /// (e.g. minimized window) or dimensions are unchanged, preventing zero-sized `wgpu` texture panics.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        let max_dim = device.limits().max_texture_dimension_2d.max(1);
        let w = width.min(max_dim);
        let h = height.min(max_dim);
        if self.width == w && self.height == h {
            return false;
        }
        *self = Self::new(device, w, h);
        true
    }
}

/// Interactive viewport pass options passed per frame by the embedding host.
#[derive(Debug, Clone)]
pub struct ViewportDrawOptions {
    pub shading: ShadingMode,
    pub show_grid: bool,
    pub show_wireframe_overlay: bool,
    pub selected_entity: Option<EntityId>,
    pub gizmo_mode: GizmoMode,
    pub active_gizmo_axis: Option<GizmoAxis>,
    pub extra_overlay_lines: Vec<LineVertex>,
}

impl Default for ViewportDrawOptions {
    fn default() -> Self {
        Self {
            shading: ShadingMode::Pbr,
            show_grid: true,
            show_wireframe_overlay: false,
            selected_entity: None,
            gizmo_mode: GizmoMode::Translate,
            active_gizmo_axis: None,
            extra_overlay_lines: Vec::new(),
        }
    }
}

struct OpaqueBackdropCache {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    _view: wgpu::TextureView,
    camera_bg: wgpu::BindGroup,
}

struct ViewportHdri {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    max_mip: f32,
}

/// Pure-Rust non-negative IEEE-754 f32 -> binary16 (f16) bits converter for `Rgba16Float` HDRI uploads.
/// Safely clamps to `[0.0, 65000.0]` so extreme HDRI solar spikes never overflow to `Inf`/`NaN`.
#[inline]
fn f32_to_f16_nonneg(val: f32) -> u16 {
    if !val.is_finite() || val <= 0.0 {
        return 0;
    }
    let v = val.min(65000.0);
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    let mant = bits & 0x007F_FFFF;
    if exp <= 0 {
        if exp < -10 {
            return 0;
        }
        let shift = (14 - exp) as u32;
        return ((mant | 0x0080_0000) >> shift) as u16;
    }
    if exp >= 31 {
        return 0x7BFF;
    }
    let half = ((exp as u16) << 10) | ((mant >> 13) as u16);
    if (mant & 0x1000) != 0 && half < 0x7BFF {
        half + 1
    } else {
        half
    }
}

#[inline(never)]
fn downsample_hdri_2x(src: &[[f32; 4]], sw: usize, sh: usize) -> (usize, usize, Vec<[f32; 4]>) {
    let nw = (sw / 2).max(1);
    let nh = (sh / 2).max(1);
    let mut dst = vec![[0.0f32; 4]; nw * nh];
    for y in 0..nh {
        let y0 = (y * 2).min(sh - 1);
        let y1 = (y0 + 1).min(sh - 1);
        for x in 0..nw {
            let x0 = (x * 2).min(sw - 1);
            let x1 = (x0 + 1) % sw;
            let c00 = src[y0 * sw + x0];
            let c10 = src[y0 * sw + x1];
            let c01 = src[y1 * sw + x0];
            let c11 = src[y1 * sw + x1];
            dst[y * nw + x] = [
                0.25 * (c00[0] + c10[0] + c01[0] + c11[0]),
                0.25 * (c00[1] + c10[1] + c01[1] + c11[1]),
                0.25 * (c00[2] + c10[2] + c01[2] + c11[2]),
                1.0,
            ];
        }
    }
    (nw, nh, dst)
}

#[inline(never)]
fn write_rgba16f_mip(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    mip_level: u32,
    w: u32,
    h: u32,
    packed: &[u16],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(packed),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 8),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}

#[inline(never)]
fn upload_viewport_hdri(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut w: u32,
    mut h: u32,
    mut cur: Vec<[f32; 4]>,
) -> ViewportHdri {
    let max_dim = device.limits().max_texture_dimension_2d.clamp(2, 2048);
    while w > max_dim || h > max_dim {
        let (nw, nh, next) = downsample_hdri_2x(&cur, w as usize, h as usize);
        w = nw as u32;
        h = nh as u32;
        cur = next;
    }

    let mip_level_count = (w.max(h).ilog2() + 1).max(2);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    let mut cw = w as usize;
    let mut ch = h as usize;
    let mut packed: Vec<u16> = Vec::with_capacity(cw * ch * 4);
    for mip in 0..mip_level_count {
        packed.clear();
        for px in &cur {
            packed.push(f32_to_f16_nonneg(px[0]));
            packed.push(f32_to_f16_nonneg(px[1]));
            packed.push(f32_to_f16_nonneg(px[2]));
            packed.push(0x3C00);
        }
        write_rgba16f_mip(queue, &texture, mip, cw as u32, ch as u32, &packed);
        if mip + 1 < mip_level_count {
            let (nw, nh, next) = downsample_hdri_2x(&cur, cw, ch);
            cw = nw;
            ch = nh;
            cur = next;
        }
    }

    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    ViewportHdri {
        _texture: texture,
        view,
        max_mip: (mip_level_count - 1) as f32,
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn create_camera_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    camera_buffer: &wgpu::Buffer,
    light_buffer: &wgpu::Buffer,
    shadow_view: &wgpu::TextureView,
    shadow_sampler: &wgpu::Sampler,
    opaque_view: &wgpu::TextureView,
    opaque_sampler: &wgpu::Sampler,
    spot_view: &wgpu::TextureView,
    hdri_view: &wgpu::TextureView,
    hdri_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: light_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(shadow_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(shadow_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(opaque_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(opaque_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(spot_view),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::TextureView(hdri_view),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::Sampler(hdri_sampler),
            },
        ],
    })
}

/// Native `wgpu` PBR Realtime & Offscreen Renderer.
pub struct BaryRenderer {
    pub ctx: GpuContext,
    camera_bgl: wgpu::BindGroupLayout,
    model_bgl: wgpu::BindGroupLayout,
    material_bgl: wgpu::BindGroupLayout,
    _shadow_cam_bgl: wgpu::BindGroupLayout,

    shadow_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    pbr_pipeline: wgpu::RenderPipeline,
    pbr_double_sided_pipeline: wgpu::RenderPipeline,
    pbr_blend_pipeline: wgpu::RenderPipeline,
    pbr_blend_double_sided_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    gizmo_pipeline: wgpu::RenderPipeline,

    camera_buffer: wgpu::Buffer,
    shadow_cam_buffer: wgpu::Buffer,
    shadow_cam_bg: wgpu::BindGroup,
    shadow_near_cam_buffer: wgpu::Buffer,
    shadow_near_cam_bg: wgpu::BindGroup,
    spot_shadow_cam_buffer: wgpu::Buffer,
    spot_shadow_cam_bg: wgpu::BindGroup,
    light_buffer: wgpu::Buffer,
    light_capacity: usize,
    _shadow_texture: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    _dummy_spot_shadow_texture: wgpu::Texture,
    dummy_spot_shadow_view: wgpu::TextureView,
    spot_shadow_target: Option<(wgpu::Texture, wgpu::TextureView)>,
    shadow_sampler: wgpu::Sampler,
    linear_sampler: wgpu::Sampler,
    opaque_sampler: wgpu::Sampler,
    hdri_sampler: wgpu::Sampler,
    _dummy_hdri_texture: wgpu::Texture,
    dummy_hdri_view: wgpu::TextureView,
    hdri_path: Option<String>,
    viewport_hdri: Option<ViewportHdri>,
    camera_bg: wgpu::BindGroup,

    white_texture: GpuTexture,
    flat_normal_texture: GpuTexture,

    mesh_cache: Vec<(MeshId, GpuMesh)>,
    texture_cache: Vec<(TextureId, GpuTexture)>,
    offscreen_target: Option<ViewportTarget>,
    opaque_backdrop: Option<OpaqueBackdropCache>,
}

impl BaryRenderer {
    pub fn new(ctx: GpuContext) -> Self {
        let device = &ctx.device;
        let queue = &ctx.queue;

        // Bind group layouts
        let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("Bary Studio Camera BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let model_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("Bary Studio Model BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let material_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("Bary Studio Material BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let shadow_cam_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Camera BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        // Persistent buffers & shadow map
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("Bary Studio Camera Uniform"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_cam_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Uniform (Far)"),
            size: std::mem::size_of::<ShadowUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_cam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Cam BG (Far)"),
            layout: &shadow_cam_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: shadow_cam_buffer.as_entire_binding(),
            }],
        });
        let shadow_near_cam_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Uniform (Near)"),
            size: std::mem::size_of::<ShadowUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_near_cam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Cam BG (Near)"),
            layout: &shadow_cam_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: shadow_near_cam_buffer.as_entire_binding(),
            }],
        });
        let spot_shadow_cam_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Uniform (Spot)"),
            size: std::mem::size_of::<ShadowUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let spot_shadow_cam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Cam BG (Spot)"),
            layout: &shadow_cam_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: spot_shadow_cam_buffer.as_entire_binding(),
            }],
        });

        let light_capacity = 64usize;
        let light_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("Bary Studio Lights Storage"),
            size: (std::mem::size_of::<GpuLight>() * light_capacity) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: crate::dbg_label("Bary Studio 2-Cascade Shadow Atlas"),
            size: wgpu::Extent3d {
                width: SHADOW_MAP_SIZE * 2,
                height: SHADOW_MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let dummy_spot_shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: crate::dbg_label("Bary Studio Dummy Spot Shadow 1x1"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let dummy_spot_shadow_view =
            dummy_spot_shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: crate::dbg_label("Bary Studio Linear Sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let opaque_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: crate::dbg_label("Bary Studio Opaque Backdrop Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let hdri_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: None,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let dummy_hdri_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        write_rgba16f_mip(queue, &dummy_hdri_texture, 0, 1, 1, &[0, 0, 0, 0x3C00]);
        let dummy_hdri_view =
            dummy_hdri_texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Default 1x1 textures
        let white_texture = upload_texture(
            device,
            queue,
            &TextureData::solid_color(TextureId(0), "White1x1", [255, 255, 255, 255], true),
        );
        let flat_normal_texture = upload_texture(
            device,
            queue,
            &TextureData::solid_color(TextureId(0), "FlatNormal1x1", [128, 128, 255, 255], false),
        );

        let camera_bg = create_camera_bind_group(
            device,
            &camera_bgl,
            &camera_buffer,
            &light_buffer,
            &shadow_view,
            &shadow_sampler,
            &white_texture.view,
            &opaque_sampler,
            &dummy_spot_shadow_view,
            &dummy_hdri_view,
            &hdri_sampler,
        );

        // Compile deflate-compressed WGSL shaders
        let pbr_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: crate::dbg_label("Bary Studio PBR Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::load_wgsl_with_procedural(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/shaders/pbr.wgsl.z"
            )))),
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::load_wgsl(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/shaders/shadow.wgsl.z"
            )))),
        });
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: crate::dbg_label("Bary Studio Sky Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::load_wgsl(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/shaders/sky.wgsl.z"
            )))),
        });
        let grid_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: crate::dbg_label("Bary Studio Grid Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::load_wgsl(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/shaders/grid.wgsl.z"
            )))),
        });
        let gizmo_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: crate::dbg_label("Bary Studio Gizmo Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::load_wgsl(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/shaders/gizmo.wgsl.z"
            )))),
        });

        let mesh_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    offset: 40,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 48,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };

        let line_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LineVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };

        // 1. Shadow pipeline
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Layout"),
            bind_group_layouts: &[Some(&shadow_cam_bgl), Some(&model_bgl)],
            immediate_size: 0,
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: crate::dbg_label("Bary Studio Shadow Pipeline"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(mesh_vertex_layout.clone())],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });

        // 2. Sky pipeline
        let cam_only_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: crate::dbg_label("Bary Studio Camera-Only Layout"),
            bind_group_layouts: &[Some(&camera_bgl)],
            immediate_size: 0,
        });
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: crate::dbg_label("Bary Studio Sky Pipeline"),
            layout: Some(&cam_only_layout),
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: VIEWPORT_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // 3. PBR pipelines (opaque depth-write + transparent/transmissive depth-test-only, culled & double-sided)
        let pbr_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: crate::dbg_label("Bary Studio PBR Layout"),
            bind_group_layouts: &[Some(&camera_bgl), Some(&model_bgl), Some(&material_bgl)],
            immediate_size: 0,
        });
        let build_pbr_pipeline = |cull_mode: Option<wgpu::Face>, depth_write: bool, label: &'static str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: crate::dbg_label(label),
                layout: Some(&pbr_layout),
                vertex: wgpu::VertexState {
                    module: &pbr_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(mesh_vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: MSAA_SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &pbr_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: VIEWPORT_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pbr_pipeline =
            build_pbr_pipeline(Some(wgpu::Face::Back), true, "Bary Studio PBR Pipeline");
        let pbr_double_sided_pipeline =
            build_pbr_pipeline(None, true, "Bary Studio PBR Double-Sided Pipeline");
        let pbr_blend_pipeline = build_pbr_pipeline(
            Some(wgpu::Face::Back),
            false,
            "Bary Studio PBR Transparent Pipeline",
        );
        let pbr_blend_double_sided_pipeline = build_pbr_pipeline(
            None,
            false,
            "Bary Studio PBR Transparent Double-Sided Pipeline",
        );

        // 4. Infinite grid pipeline
        let grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: crate::dbg_label("Bary Studio Grid Pipeline"),
            layout: Some(&cam_only_layout),
            vertex: wgpu::VertexState {
                module: &grid_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: MSAA_SAMPLES,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &grid_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: VIEWPORT_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // 5. Depth-tested wireframe/AABB line pipeline & Always-on-top Gizmo pipeline
        let build_line_pipeline = |depth_cmp: wgpu::CompareFunction, label: &'static str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: crate::dbg_label(label),
                layout: Some(&cam_only_layout),
                vertex: wgpu::VertexState {
                    module: &gizmo_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(line_vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::LineList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(depth_cmp),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: MSAA_SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &gizmo_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: VIEWPORT_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let line_pipeline =
            build_line_pipeline(wgpu::CompareFunction::LessEqual, "Bary Studio Wireframe Pipeline");
        let gizmo_pipeline =
            build_line_pipeline(wgpu::CompareFunction::Always, "Bary Studio Gizmo Pipeline");

        Self {
            ctx,
            camera_bgl,
            model_bgl,
            material_bgl,
            _shadow_cam_bgl: shadow_cam_bgl,
            shadow_pipeline,
            sky_pipeline,
            pbr_pipeline,
            pbr_double_sided_pipeline,
            pbr_blend_pipeline,
            pbr_blend_double_sided_pipeline,
            grid_pipeline,
            line_pipeline,
            gizmo_pipeline,
            camera_buffer,
            shadow_cam_buffer,
            shadow_cam_bg,
            shadow_near_cam_buffer,
            shadow_near_cam_bg,
            spot_shadow_cam_buffer,
            spot_shadow_cam_bg,
            light_buffer,
            light_capacity,
            _shadow_texture: shadow_texture,
            shadow_view,
            _dummy_spot_shadow_texture: dummy_spot_shadow_texture,
            dummy_spot_shadow_view,
            spot_shadow_target: None,
            shadow_sampler,
            linear_sampler,
            opaque_sampler,
            hdri_sampler,
            _dummy_hdri_texture: dummy_hdri_texture,
            dummy_hdri_view,
            hdri_path: None,
            viewport_hdri: None,
            camera_bg,
            white_texture,
            flat_normal_texture,
            mesh_cache: Vec::new(),
            texture_cache: Vec::new(),
            offscreen_target: None,
            opaque_backdrop: None,
        }
    }

    fn get_cached_mesh(&self, id: MeshId) -> Option<&GpuMesh> {
        self.mesh_cache
            .binary_search_by_key(&id.0, |(k, _)| k.0)
            .ok()
            .map(|i| &self.mesh_cache[i].1)
    }

    fn get_cached_texture(&self, id: TextureId) -> Option<&GpuTexture> {
        self.texture_cache
            .binary_search_by_key(&id.0, |(k, _)| k.0)
            .ok()
            .map(|i| &self.texture_cache[i].1)
    }

    fn active_spot_shadow_view(&self) -> &wgpu::TextureView {
        self.spot_shadow_target
            .as_ref()
            .map(|(_, v)| v)
            .unwrap_or(&self.dummy_spot_shadow_view)
    }

    fn active_hdri_view(&self) -> &wgpu::TextureView {
        self.viewport_hdri
            .as_ref()
            .map(|h| &h.view)
            .unwrap_or(&self.dummy_hdri_view)
    }

    fn build_camera_bind_group(&self, opaque_view: &wgpu::TextureView) -> wgpu::BindGroup {
        create_camera_bind_group(
            &self.ctx.device,
            &self.camera_bgl,
            &self.camera_buffer,
            &self.light_buffer,
            &self.shadow_view,
            &self.shadow_sampler,
            opaque_view,
            &self.opaque_sampler,
            self.active_spot_shadow_view(),
            self.active_hdri_view(),
            &self.hdri_sampler,
        )
    }

    fn ensure_hdri(&mut self, scene: &Scene) {
        if self.hdri_path == scene.environment.hdri_path {
            return;
        }
        self.hdri_path = scene.environment.hdri_path.clone();
        self.viewport_hdri = self.hdri_path.as_deref().and_then(|p| {
            let (w, h, pixels) = crate::pathtracer::load_radiance_hdr(std::path::Path::new(p)).ok()?;
            if w < 2 || h < 2 || pixels.len() < (w as usize) * (h as usize) {
                return None;
            }
            Some(upload_viewport_hdri(&self.ctx.device, &self.ctx.queue, w, h, pixels))
        });
        self.camera_bg = self.build_camera_bind_group(&self.white_texture.view);
        self.opaque_backdrop = None;
    }

    fn ensure_spot_shadow_target(&mut self) {
        if self.spot_shadow_target.is_some() {
            return;
        }
        let tex = self.ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: SPOT_SHADOW_MAP_SIZE,
                height: SPOT_SHADOW_MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.spot_shadow_target = Some((tex, view));
        self.camera_bg = self.build_camera_bind_group(&self.white_texture.view);
        self.opaque_backdrop = None;
    }

    pub fn stats_header(&self) -> RenderStats {
        RenderStats {
            adapter_name: self.ctx.adapter_name.clone(),
            backend: self.ctx.backend_name.clone(),
            ..Default::default()
        }
    }

    /// Synchronize dirty scene meshes & textures to GPU buffers incrementally.
    fn sync_resources(&mut self, scene: &Scene) {
        let device = &self.ctx.device;
        let queue = &self.ctx.queue;

        // Prune deleted meshes
        self.mesh_cache.retain(|(id, _)| scene.meshes.contains_key(id));
        for (&mid, asset) in &scene.meshes {
            let fp = mesh_content_fp(&asset.mesh);
            let existing_idx = self.mesh_cache.binary_search_by_key(&mid.0, |(k, _)| k.0);
            let needs_upload = match existing_idx {
                Ok(i) => {
                    let gpu = &self.mesh_cache[i].1;
                    gpu.generation != asset.mesh.generation || gpu.content_fp != fp
                }
                Err(_) => true,
            };
            if needs_upload && !asset.mesh.vertices.is_empty() && asset.mesh.indices.len() >= 3 {
                let tri_idx_len = (asset.mesh.indices.len() / 3) * 3;
                let vb = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(&asset.name),
                    contents: bytemuck::cast_slice(&asset.mesh.vertices),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                });
                let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(&asset.name),
                    contents: bytemuck::cast_slice(&asset.mesh.indices[..tri_idx_len]),
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                });
                let entry = GpuMesh {
                    generation: asset.mesh.generation,
                    content_fp: fp,
                    vertex_buffer: vb,
                    index_buffer: ib,
                    index_count: tri_idx_len as u32,
                };
                match existing_idx {
                    Ok(i) => self.mesh_cache[i].1 = entry,
                    Err(i) => self.mesh_cache.insert(i, (mid, entry)),
                }
            }
        }

        self.texture_cache
            .retain(|(id, _)| scene.textures.contains_key(id));
        for (&tid, tex) in &scene.textures {
            let tfp = texture_content_fp(tex);
            let existing_idx = self.texture_cache.binary_search_by_key(&tid.0, |(k, _)| k.0);
            let needs_upload = match existing_idx {
                Ok(i) => {
                    let g = &self.texture_cache[i].1;
                    g.generation != tex.generation || g.content_fp != tfp
                }
                Err(_) => true,
            };
            if needs_upload && tex.width > 0 && tex.height > 0 {
                let uploaded = upload_texture(device, queue, tex);
                match existing_idx {
                    Ok(i) => self.texture_cache[i].1 = uploaded,
                    Err(i) => self.texture_cache.insert(i, (tid, uploaded)),
                }
            }
        }
    }

    /// Safely pre-resize the internal offscreen render target.
    /// Returns `false` cleanly if `width == 0 || height == 0` (minimized window guard).
    pub fn resize_offscreen(&mut self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        match self.offscreen_target.as_mut() {
            Some(target) => target.resize(&self.ctx.device, width, height),
            None => {
                let max_dim = self.ctx.device.limits().max_texture_dimension_2d.max(1);
                self.offscreen_target = Some(ViewportTarget::new(
                    &self.ctx.device,
                    width.min(max_dim),
                    height.min(max_dim),
                ));
                true
            }
        }
    }

    /// Render the scene into an existing `ViewportTarget` (used for offscreen and host-embedded viewport renders).
    pub fn render_into_target(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        target: &ViewportTarget,
        options: &ViewportDrawOptions,
    ) -> (u32, usize) {
        if target.width == 0 || target.height == 0 {
            return (0, 0);
        }
        self.sync_resources(scene);
        self.ensure_hdri(scene);

        let aspect = target.width as f32 / target.height.max(1) as f32;
        let view_proj = camera.view_proj(aspect);
        let inv_view_proj = view_proj.inverse();
        let (light_vp_near, light_vp, sun_to_light, _, _) =
            compute_shadow_cascades(scene, camera.target, SHADOW_MAP_SIZE);
        let spot_shadow = if options.shading == ShadingMode::Pbr {
            compute_spot_shadow_matrix_for_focus(scene, camera.target)
        } else {
            None
        };
        if spot_shadow.is_some() {
            self.ensure_spot_shadow_target();
        }
        let (spot_vp, spot_params) = match spot_shadow {
            Some((idx, vp)) => (
                vp.to_cols_array_2d(),
                [idx as f32, 0.0012, 1.0 / SPOT_SHADOW_MAP_SIZE as f32, 1.0],
            ),
            None => (Mat4::IDENTITY.to_cols_array_2d(), [0.0; 4]),
        };

        let gpu_lights = build_gpu_lights(scene);
        let active_light_count = scene.lights.len().min(self.light_capacity) as f32;
        self.ctx
            .queue
            .write_buffer(&self.light_buffer, 0, bytemuck::cast_slice(&gpu_lights));

        let sky_model_id = match scene.environment.sky_model {
            bary_scene::SkyModel::StudioGradient => 0.0,
            bary_scene::SkyModel::NishitaPhysical => 1.0,
            bary_scene::SkyModel::StudioSoftboxDome => 2.0,
            bary_scene::SkyModel::NightCityGlow => 3.0,
            bary_scene::SkyModel::BlackStudio => 4.0,
        };
        let tone_mapper_id = match scene.environment.tone_mapper {
            bary_scene::ToneMapper::AgxPunchy => 0.0,
            bary_scene::ToneMapper::AgxBase => 1.0,
            bary_scene::ToneMapper::AcesFilmic => 2.0,
            bary_scene::ToneMapper::Neutral => 3.0,
        };
        let cam_uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_pos: [
                camera.position.x,
                camera.position.y,
                camera.position.z,
                scene.environment.exposure,
            ],
            params: [
                options.shading.as_shader_id(),
                scene.environment.ambient_intensity,
                camera.near,
                camera.far,
            ],
            sky_zenith: [
                scene.environment.sky_zenith[0],
                scene.environment.sky_zenith[1],
                scene.environment.sky_zenith[2],
                active_light_count,
            ],
            sky_horizon: [
                scene.environment.sky_horizon[0],
                scene.environment.sky_horizon[1],
                scene.environment.sky_horizon[2],
                sky_model_id,
            ],
            ground_color: [
                scene.environment.ground_color[0],
                scene.environment.ground_color[1],
                scene.environment.ground_color[2],
                tone_mapper_id,
            ],
            sun_dir_color: [
                sun_to_light.x,
                sun_to_light.y,
                sun_to_light.z,
                self.viewport_hdri.as_ref().map(|h| h.max_mip).unwrap_or(0.0),
            ],
            light_view_proj: light_vp.to_cols_array_2d(),
            light_view_proj_near: light_vp_near.to_cols_array_2d(),
            spot_shadow_view_proj: spot_vp,
            spot_shadow_params: spot_params,
            fog_params: [
                scene.environment.fog_density.max(0.0),
                scene.environment.fog_height_falloff.max(0.0),
                scene.environment.fog_anisotropy.clamp(-0.95, 0.95),
                0.0,
            ],
            fog_albedo: {
                let s2l = |c: f32| {
                    let x = c.clamp(0.0, 1.0);
                    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
                };
                let fa = scene.environment.fog_albedo;
                [s2l(fa[0]), s2l(fa[1]), s2l(fa[2]), 0.0]
            },
        };
        self.ctx
            .queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&cam_uniform));

        let shadow_u = ShadowUniform {
            light_view_proj: light_vp.to_cols_array_2d(),
        };
        self.ctx
            .queue
            .write_buffer(&self.shadow_cam_buffer, 0, bytemuck::bytes_of(&shadow_u));
        let shadow_near_u = ShadowUniform {
            light_view_proj: light_vp_near.to_cols_array_2d(),
        };
        self.ctx
            .queue
            .write_buffer(&self.shadow_near_cam_buffer, 0, bytemuck::bytes_of(&shadow_near_u));
        if let Some((_, spot_mat)) = spot_shadow {
            let spot_u = ShadowUniform {
                light_view_proj: spot_mat.to_cols_array_2d(),
            };
            self.ctx
                .queue
                .write_buffer(&self.spot_shadow_cam_buffer, 0, bytemuck::bytes_of(&spot_u));
        }

        // Partition per-entity draw list into opaque (depth-write) and back-to-front sorted
        // transparent/transmissive passes (depth-test-only + lazy screen-space refraction backdrop).
        struct DrawItem {
            entity_id: EntityId,
            mesh_id: MeshId,
            double_sided: bool,
            cam_dist_sq: f32,
            model_bg: wgpu::BindGroup,
            mat_bg: wgpu::BindGroup,
            tris: usize,
        }

        let default_mat = PbrMaterial::default_clay(bary_scene::MaterialId(0), "Fallback");
        let mut opaque_items = Vec::with_capacity(scene.entities.len());
        let mut trans_items = Vec::new();
        let mut has_transmissive_pbr = false;
        let mut wire_lines: Vec<LineVertex> = Vec::new();
        let mut gizmo_lines: Vec<LineVertex> = Vec::new();

        for (&eid, ent) in &scene.entities {
            if !scene.is_effectively_visible(eid) {
                continue;
            }
            let Some(mesh_id) = ent.mesh_id else { continue };
            let Some(gpu_mesh) = self.get_cached_mesh(mesh_id) else {
                continue;
            };
            let mat = ent
                .material_id
                .and_then(|mid| scene.materials.get(&mid))
                .unwrap_or(&default_mat);
            let is_transmissive = options.shading == ShadingMode::Pbr
                && mat.transmission > 0.01
                && mat.metallic < 0.99;
            let is_transparent_pass = options.shading == ShadingMode::Pbr
                && (mat.alpha_mode == AlphaMode::Blend || is_transmissive);
            if is_transmissive {
                has_transmissive_pbr = true;
            }

            let world_mat = scene.world_matrix(eid);
            let normal_mat = if world_mat.determinant().abs() > 1e-8 {
                world_mat.inverse().transpose()
            } else {
                Mat4::IDENTITY
            };
            let id_rgb = entity_id_to_rgb(eid);
            let is_selected = options.selected_entity == Some(eid);
            let meta_flags = u32::from(is_selected) | if is_transmissive { 2u32 } else { 0u32 };

            let model_u = ModelUniform {
                model: world_mat.to_cols_array_2d(),
                normal_mat: normal_mat.to_cols_array_2d(),
                entity_meta: [id_rgb[0], id_rgb[1], id_rgb[2], meta_flags as f32],
            };
            let model_buf = self.ctx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("ModelUniform"),
                contents: bytemuck::bytes_of(&model_u),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let model_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: crate::dbg_label("ModelBG"),
                layout: &self.model_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: model_buf.as_entire_binding(),
                }],
            });

            let mut mat_u = MaterialUniform::from_pbr(mat);
            if let Some(mr_tid) = mat.metallic_roughness_texture
                && let Some(td) = scene.textures.get(&mr_tid)
                && td.pixels.chunks_exact(4).any(|px| px[0] > 0)
            {
                let flags = (mat_u.aniso_params[3].max(0.0).round() as u32) | 4u32;
                mat_u.aniso_params[3] = flags as f32;
            }
            let mat_buf = self.ctx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: crate::dbg_label("MaterialUniform"),
                contents: bytemuck::bytes_of(&mat_u),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let albedo_view = mat
                .albedo_texture
                .and_then(|t| self.get_cached_texture(t))
                .map(|g| &g.view)
                .unwrap_or(&self.white_texture.view);
            let normal_view = mat
                .normal_texture
                .and_then(|t| self.get_cached_texture(t))
                .map(|g| &g.view)
                .unwrap_or(&self.flat_normal_texture.view);
            let mr_view = mat
                .metallic_roughness_texture
                .and_then(|t| self.get_cached_texture(t))
                .map(|g| &g.view)
                .unwrap_or(&self.white_texture.view);
            let emissive_view = mat
                .emissive_texture
                .and_then(|t| self.get_cached_texture(t))
                .map(|g| &g.view)
                .unwrap_or(&self.white_texture.view);
            let aniso_view = mat
                .anisotropy_texture
                .and_then(|t| self.get_cached_texture(t))
                .map(|g| &g.view)
                .unwrap_or(&self.white_texture.view);

            let mat_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: crate::dbg_label("MaterialBG"),
                layout: &self.material_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: mat_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(albedo_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(normal_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(mr_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(emissive_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(aniso_view),
                    },
                ],
            });

            // Double-sided automatically for open meshes like planes or explicit double_sided materials
            let double_sided = mat.double_sided || matches!(ent.primitive, Some(bary_geo::PrimitiveSpec::Plane { .. }));

            if (options.shading == ShadingMode::Wireframe || options.show_wireframe_overlay)
                && let Some(asset) = scene.meshes.get(&mesh_id)
                    && asset.mesh.triangle_count() <= 40_000 {
                        let col = if is_selected {
                            [1.0, 0.62, 0.16, 0.9]
                        } else {
                            [0.10, 0.12, 0.15, 0.55]
                        };
                        wire_lines.extend(build_mesh_wireframe_lines(&asset.mesh, world_mat, col));
                    }

            let world_center = scene
                .world_aabb(eid)
                .map(|a| a.center())
                .unwrap_or_else(|| world_mat.transform_point3(Vec3::ZERO));

            if is_selected {
                if let Some(aabb) = scene.world_aabb(eid) {
                    wire_lines.extend(build_aabb_wireframe(aabb, [1.0, 0.62, 0.16, 0.85]));
                }
                let origin = world_mat.transform_point3(Vec3::ZERO);
                gizmo_lines.extend(build_gizmo_lines(
                    origin,
                    camera.position,
                    options.gizmo_mode,
                    options.active_gizmo_axis,
                ));
            }

            let item = DrawItem {
                entity_id: eid,
                mesh_id,
                double_sided,
                cam_dist_sq: world_center.distance_squared(camera.position),
                model_bg,
                mat_bg,
                tris: (gpu_mesh.index_count / 3) as usize,
            };
            if is_transparent_pass {
                trans_items.push(item);
            } else {
                opaque_items.push(item);
            }
        }

        // Strict deterministic back-to-front sort for transparent & transmissive drawables
        trans_items.sort_by(|a, b| {
            b.cam_dist_sq
                .total_cmp(&a.cam_dist_sq)
                .then_with(|| a.entity_id.0.cmp(&b.entity_id.0))
        });

        // Lazily allocate/resize the opaque backdrop copy texture ONLY when transmissive PBR meshes are visible
        if has_transmissive_pbr {
            let needs_alloc = self
                .opaque_backdrop
                .as_ref()
                .is_none_or(|b| b.width != target.width || b.height != target.height);
            if needs_alloc {
                let texture = self.ctx.device.create_texture(&wgpu::TextureDescriptor {
                    label: crate::dbg_label("Bary Studio Opaque Backdrop"),
                    size: wgpu::Extent3d {
                        width: target.width,
                        height: target.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: VIEWPORT_FORMAT,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let bg = self.build_camera_bind_group(&view);
                self.opaque_backdrop = Some(OpaqueBackdropCache {
                    width: target.width,
                    height: target.height,
                    texture,
                    _view: view,
                    camera_bg: bg,
                });
            }
        }

        wire_lines.extend_from_slice(&options.extra_overlay_lines);

        let wire_vb = (!wire_lines.is_empty()).then(|| {
            self.ctx
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: crate::dbg_label("WireframeVB"),
                    contents: bytemuck::cast_slice(&wire_lines),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
        let gizmo_vb = (!gizmo_lines.is_empty()).then(|| {
            self.ctx
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: crate::dbg_label("GizmoVB"),
                    contents: bytemuck::cast_slice(&gizmo_lines),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: crate::dbg_label("Bary Studio Frame Encoder"),
            });

        // Pass 1: 2-Cascade Directional Shadow Atlas (left 2048x2048 = Near Hero, right 2048x2048 = Far World)
        if options.shading == ShadingMode::Pbr {
            let mut spass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: crate::dbg_label("Bary Studio 2-Cascade Shadow Pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            spass.set_pipeline(&self.shadow_pipeline);
            let cascades = [
                (0u32, &self.shadow_near_cam_bg),
                (SHADOW_MAP_SIZE, &self.shadow_cam_bg),
            ];
            for (vx, bg) in cascades {
                spass.set_viewport(
                    vx as f32,
                    0.0,
                    SHADOW_MAP_SIZE as f32,
                    SHADOW_MAP_SIZE as f32,
                    0.0,
                    1.0,
                );
                spass.set_scissor_rect(vx, 0, SHADOW_MAP_SIZE, SHADOW_MAP_SIZE);
                spass.set_bind_group(0, bg, &[]);
                for item in opaque_items.iter().chain(trans_items.iter()) {
                    if let Some(gm) = self.get_cached_mesh(item.mesh_id) {
                        spass.set_bind_group(1, &item.model_bg, &[]);
                        spass.set_vertex_buffer(0, gm.vertex_buffer.slice(..));
                        spass.set_index_buffer(gm.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                        spass.draw_indexed(0..gm.index_count, 0, 0..1);
                    }
                }
            }
        }

        // Pass 1b: Perspective Spot-Light Shadow Pass (1024x1024 depth32float, lazily allocated)
        if spot_shadow.is_some()
            && let Some((_, ref spot_view)) = self.spot_shadow_target
        {
            let mut spass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: crate::dbg_label("Bary Studio Spot Shadow Pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: spot_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            spass.set_pipeline(&self.shadow_pipeline);
            spass.set_bind_group(0, &self.spot_shadow_cam_bg, &[]);
            for item in opaque_items.iter().chain(trans_items.iter()) {
                if let Some(gm) = self.get_cached_mesh(item.mesh_id) {
                    spass.set_bind_group(1, &item.model_bg, &[]);
                    spass.set_vertex_buffer(0, gm.vertex_buffer.slice(..));
                    spass.set_index_buffer(gm.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    spass.draw_indexed(0..gm.index_count, 0, 0..1);
                }
            }
        }

        // Pass 2a: Main 4x MSAA Opaque + Sky + Grid Pass
        let mut draw_calls = 0u32;
        let mut total_tris = 0usize;
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: crate::dbg_label("Bary Studio Main Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&target.color_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.08,
                            g: 0.09,
                            b: 0.11,
                            a: 1.0,
                        }),
                        store: if has_transmissive_pbr {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Sky backdrop
            rpass.set_pipeline(&self.sky_pipeline);
            rpass.set_bind_group(0, &self.camera_bg, &[]);
            rpass.draw(0..3, 0..1);
            draw_calls += 1;

            // Opaque & alpha-mask meshes (depthWrite = true)
            for item in &opaque_items {
                if let Some(gm) = self.get_cached_mesh(item.mesh_id) {
                    if item.double_sided {
                        rpass.set_pipeline(&self.pbr_double_sided_pipeline);
                    } else {
                        rpass.set_pipeline(&self.pbr_pipeline);
                    }
                    rpass.set_bind_group(0, &self.camera_bg, &[]);
                    rpass.set_bind_group(1, &item.model_bg, &[]);
                    rpass.set_bind_group(2, &item.mat_bg, &[]);
                    rpass.set_vertex_buffer(0, gm.vertex_buffer.slice(..));
                    rpass.set_index_buffer(gm.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    rpass.draw_indexed(0..gm.index_count, 0, 0..1);
                    draw_calls += 1;
                    total_tris += item.tris;
                }
            }

            // Infinite ground grid (drawn before transparent glass so grid refracts cleanly)
            if options.show_grid
                && scene.environment.show_grid
                && !matches!(options.shading, ShadingMode::EntityId | ShadingMode::Depth)
            {
                rpass.set_pipeline(&self.grid_pipeline);
                rpass.set_bind_group(0, &self.camera_bg, &[]);
                rpass.draw(0..6, 0..1);
                draw_calls += 1;
            }

            // Non-transmissive frames keep everything in a single pass with zero texture copy
            if !has_transmissive_pbr {
                for item in &trans_items {
                    if let Some(gm) = self.get_cached_mesh(item.mesh_id) {
                        if item.double_sided {
                            rpass.set_pipeline(&self.pbr_blend_double_sided_pipeline);
                        } else {
                            rpass.set_pipeline(&self.pbr_blend_pipeline);
                        }
                        rpass.set_bind_group(0, &self.camera_bg, &[]);
                        rpass.set_bind_group(1, &item.model_bg, &[]);
                        rpass.set_bind_group(2, &item.mat_bg, &[]);
                        rpass.set_vertex_buffer(0, gm.vertex_buffer.slice(..));
                        rpass.set_index_buffer(gm.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                        rpass.draw_indexed(0..gm.index_count, 0, 0..1);
                        draw_calls += 1;
                        total_tris += item.tris;
                    }
                }

                // Wireframe / AABB overlays
                if let Some(ref vb) = wire_vb {
                    rpass.set_pipeline(&self.line_pipeline);
                    rpass.set_bind_group(0, &self.camera_bg, &[]);
                    rpass.set_vertex_buffer(0, vb.slice(..));
                    rpass.draw(0..wire_lines.len() as u32, 0..1);
                    draw_calls += 1;
                }

                // 3D Transform Gizmo (always crisp on top)
                if let Some(ref vb) = gizmo_vb {
                    rpass.set_pipeline(&self.gizmo_pipeline);
                    rpass.set_bind_group(0, &self.camera_bg, &[]);
                    rpass.set_vertex_buffer(0, vb.slice(..));
                    rpass.draw(0..gizmo_lines.len() as u32, 0..1);
                    draw_calls += 1;
                }
            }
        }

        // Pass 2b: Resolved Opaque Backdrop Copy + Screen-Space Refractive Transparent Pass
        if has_transmissive_pbr
            && let Some(ref backdrop) = self.opaque_backdrop
        {
            encoder.copy_texture_to_texture(
                target.color_texture.as_image_copy(),
                backdrop.texture.as_image_copy(),
                wgpu::Extent3d {
                    width: target.width,
                    height: target.height,
                    depth_or_array_layers: 1,
                },
            );

            let mut tpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: crate::dbg_label("Bary Studio Transparent Refraction Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&target.color_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            for item in &trans_items {
                if let Some(gm) = self.get_cached_mesh(item.mesh_id) {
                    if item.double_sided {
                        tpass.set_pipeline(&self.pbr_blend_double_sided_pipeline);
                    } else {
                        tpass.set_pipeline(&self.pbr_blend_pipeline);
                    }
                    tpass.set_bind_group(0, &backdrop.camera_bg, &[]);
                    tpass.set_bind_group(1, &item.model_bg, &[]);
                    tpass.set_bind_group(2, &item.mat_bg, &[]);
                    tpass.set_vertex_buffer(0, gm.vertex_buffer.slice(..));
                    tpass.set_index_buffer(gm.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    tpass.draw_indexed(0..gm.index_count, 0, 0..1);
                    draw_calls += 1;
                    total_tris += item.tris;
                }
            }

            if let Some(ref vb) = wire_vb {
                tpass.set_pipeline(&self.line_pipeline);
                tpass.set_bind_group(0, &self.camera_bg, &[]);
                tpass.set_vertex_buffer(0, vb.slice(..));
                tpass.draw(0..wire_lines.len() as u32, 0..1);
                draw_calls += 1;
            }

            if let Some(ref vb) = gizmo_vb {
                tpass.set_pipeline(&self.gizmo_pipeline);
                tpass.set_bind_group(0, &self.camera_bg, &[]);
                tpass.set_vertex_buffer(0, vb.slice(..));
                tpass.draw(0..gizmo_lines.len() as u32, 0..1);
                draw_calls += 1;
            }
        }

        self.ctx.queue.submit(Some(encoder.finish()));
        (draw_calls, total_tris)
    }

    /// Render to CPU RGBA8 pixels (supports both single-camera and 2x2 quad-view contact sheets).
    /// Zero-size (`0×0`) requests return an empty frame safely without creating zero-sized `wgpu` textures.
    pub fn render_offscreen(
        &mut self,
        scene: &Scene,
        req: &OffscreenRenderRequest,
    ) -> Result<RenderFrameOutput, RenderError> {
        if req.width == 0 || req.height == 0 {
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
        if req.quad_view {
            return self.render_quad_view(scene, req, start);
        }

        let w = req.width.max(16);
        let h = req.height.max(16);
        let cam = req
            .camera_override
            .clone()
            .unwrap_or_else(|| scene.active_camera().clone());
        let opts = ViewportDrawOptions {
            shading: req.shading,
            show_grid: req.show_grid,
            show_wireframe_overlay: req.show_wireframe_overlay,
            selected_entity: req.selected_entity,
            gizmo_mode: GizmoMode::None,
            active_gizmo_axis: None,
            extra_overlay_lines: Vec::new(),
        };

        let (rgba, draw_calls, triangles) = self.render_and_readback(scene, &cam, w, h, &opts)?;
        Ok(RenderFrameOutput {
            width: w,
            height: h,
            rgba,
            render_ms: start.elapsed().as_secs_f64() * 1000.0,
            draw_calls,
            triangles,
        })
    }

    fn render_quad_view(
        &mut self,
        scene: &Scene,
        req: &OffscreenRenderRequest,
        start: Instant,
    ) -> Result<RenderFrameOutput, RenderError> {
        let total_w = (req.width.max(64) / 2) * 2;
        let total_h = (req.height.max(64) / 2) * 2;
        let half_w = total_w / 2;
        let half_h = total_h / 2;

        let bounds = scene.scene_bounds(false);
        let base_cam = req
            .camera_override
            .clone()
            .unwrap_or_else(|| scene.active_camera().clone());

        let mut cam_front = base_cam.clone();
        cam_front.frame_aabb(bounds, Vec3::Z, 1.35);
        let mut cam_right = base_cam.clone();
        cam_right.frame_aabb(bounds, Vec3::X, 1.35);
        let mut cam_top = base_cam.clone();
        cam_top.frame_aabb(bounds, Vec3::new(0.001, 1.0, 0.001), 1.35);

        let cams = [base_cam, cam_front, cam_right, cam_top];
        let opts = ViewportDrawOptions {
            shading: req.shading,
            show_grid: req.show_grid,
            show_wireframe_overlay: req.show_wireframe_overlay,
            selected_entity: req.selected_entity,
            gizmo_mode: GizmoMode::None,
            active_gizmo_axis: None,
            extra_overlay_lines: Vec::new(),
        };

        let mut composite = vec![0u8; (total_w * total_h * 4) as usize];
        let mut total_draws = 0u32;
        let mut total_tris = 0usize;

        let offsets = [(0, 0), (half_w, 0), (0, half_h), (half_w, half_h)];
        for (cam, (ox, oy)) in cams.iter().zip(offsets) {
            let (tile, dc, tris) =
                self.render_and_readback(scene, cam, half_w, half_h, &opts)?;
            total_draws += dc;
            total_tris = total_tris.max(tris);
            for y in 0..half_h {
                let src_row = (y * half_w * 4) as usize;
                let dst_row = (((oy + y) * total_w + ox) * 4) as usize;
                let row_bytes = (half_w * 4) as usize;
                composite[dst_row..dst_row + row_bytes]
                    .copy_from_slice(&tile[src_row..src_row + row_bytes]);
            }
        }

        // Draw crisp 2px crosshair divider lines between the 4 tiles
        let divider = [240u8, 155, 45, 255];
        for x in 0..total_w {
            for dy in [half_h.saturating_sub(1), half_h] {
                let idx = ((dy * total_w + x) * 4) as usize;
                composite[idx..idx + 4].copy_from_slice(&divider);
            }
        }
        for y in 0..total_h {
            for dx in [half_w.saturating_sub(1), half_w] {
                let idx = ((y * total_w + dx) * 4) as usize;
                composite[idx..idx + 4].copy_from_slice(&divider);
            }
        }

        Ok(RenderFrameOutput {
            width: total_w,
            height: total_h,
            rgba: composite,
            render_ms: start.elapsed().as_secs_f64() * 1000.0,
            draw_calls: total_draws,
            triangles: total_tris,
        })
    }

    fn render_and_readback(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        width: u32,
        height: u32,
        opts: &ViewportDrawOptions,
    ) -> Result<(Vec<u8>, u32, usize), RenderError> {
        let recreate = match &self.offscreen_target {
            Some(t) => t.width != width || t.height != height,
            None => true,
        };
        if recreate {
            self.offscreen_target = Some(ViewportTarget::new(&self.ctx.device, width, height));
        }

        // Temporarily take target out to satisfy borrow checker cleanly
        let target = self.offscreen_target.take().unwrap();
        let (dc, tris) = self.render_into_target(scene, camera, &target, opts);

        let bytes_per_pixel = 4u32;
        let unpadded_bpr = width * bytes_per_pixel;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;

        let staging = self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: crate::dbg_label("Bary Studio Readback Staging"),
            size: (padded_bpr * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: crate::dbg_label("Bary Studio Readback Encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.color_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.ctx.queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.ctx.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| RenderError::BufferMap(e.to_string()))?
            .map_err(|e| RenderError::BufferMap(format!("{e:?}")))?;

        let data = slice
            .get_mapped_range()
            .map_err(|e| RenderError::BufferMap(format!("{e:?}")))?;
        let mut rgba = Vec::with_capacity((unpadded_bpr * height) as usize);
        for row in 0..height as usize {
            let start_off = row * padded_bpr as usize;
            rgba.extend_from_slice(&data[start_off..start_off + unpadded_bpr as usize]);
        }
        drop(data);
        staging.unmap();
        self.offscreen_target = Some(target);
        Ok((rgba, dc, tris))
    }
}

fn upload_texture(device: &wgpu::Device, queue: &wgpu::Queue, tex: &TextureData) -> GpuTexture {
    let format = if tex.srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    };
    let size = wgpu::Extent3d {
        width: tex.width.max(1),
        height: tex.height.max(1),
        depth_or_array_layers: 1,
    };
    let gpu_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(&tex.name),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &tex.pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * size.width),
            rows_per_image: Some(size.height),
        },
        size,
    );
    let view = gpu_tex.create_view(&wgpu::TextureViewDescriptor::default());
    GpuTexture {
        generation: tex.generation,
        content_fp: texture_content_fp(tex),
        _texture: gpu_tex,
        view,
    }
}

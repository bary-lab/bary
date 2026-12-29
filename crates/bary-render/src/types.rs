use bytemuck::{Pod, Zeroable};
use bary_math::{Mat4, Vec3};
use bary_scene::{Camera, EntityId, LightKind, PbrMaterial, ProceduralSurface, Scene};
use serde::{Deserialize, Serialize};

/// Viewport & offscreen shading modes (shared between Desktop UI & AI MCP `viewport_render`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadingMode {
    #[default]
    Pbr,
    Wireframe,
    Normals,
    Depth,
    EntityId,
    Unlit,
    /// Phase 3 interactive/offline WGSL Compute GPU Path Tracer.
    PathTrace,
}

impl ShadingMode {
    pub fn as_shader_id(self) -> f32 {
        match self {
            ShadingMode::Pbr => 0.0,
            ShadingMode::Wireframe => 1.0,
            ShadingMode::Normals => 2.0,
            ShadingMode::Depth => 3.0,
            ShadingMode::EntityId => 4.0,
            ShadingMode::Unlit => 5.0,
            ShadingMode::PathTrace => 0.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ShadingMode::Pbr => "PBR",
            ShadingMode::Wireframe => "Wireframe",
            ShadingMode::Normals => "Normals",
            ShadingMode::Depth => "Depth",
            ShadingMode::EntityId => "Entity ID",
            ShadingMode::Unlit => "Unlit",
            ShadingMode::PathTrace => "PathTrace",
        }
    }
}

/// Interactive 3D Transform Gizmo mode (Blender shortcuts: G / R / S).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GizmoMode {
    #[default]
    Translate,
    Rotate,
    Scale,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

/// Configuration for headless or MCP viewport rendering.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OffscreenRenderRequest {
    pub width: u32,
    pub height: u32,
    pub shading: ShadingMode,
    pub show_grid: bool,
    pub show_wireframe_overlay: bool,
    pub quad_view: bool,
    pub selected_entity: Option<EntityId>,
    /// Optional explicit camera override; falls back to `scene.active_camera()`.
    pub camera_override: Option<Camera>,
}

impl Default for OffscreenRenderRequest {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
            shading: ShadingMode::Pbr,
            show_grid: true,
            show_wireframe_overlay: false,
            quad_view: false,
            selected_entity: None,
            camera_override: None,
        }
    }
}

/// Result of a GPU render pass (raw RGBA8 pixels + optional PNG bytes).
#[derive(Debug, Clone)]
pub struct RenderFrameOutput {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub render_ms: f64,
    pub draw_calls: u32,
    pub triangles: usize,
}

impl RenderFrameOutput {
    pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
        let img = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())
            .ok_or_else(|| "invalid RGBA buffer size".to_string())?;
        let mut bytes = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut bytes);
        img.write_to(&mut cursor, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(bytes)
    }

    pub fn save_png(&self, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        let bytes = self.to_png_bytes()?;
        if let Some(parent) = path.as_ref().parent()
            && !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        std::fs::write(path, bytes).map_err(|e| e.to_string())
    }

    /// Mean perceptual brightness in `0..=1` (useful for AI exposure auditing & automated visual checks).
    pub fn mean_luminance(&self) -> f32 {
        if self.rgba.is_empty() {
            return 0.0;
        }
        let mut sum = 0.0f64;
        let count = (self.rgba.len() / 4) as f64;
        for px in self.rgba.chunks_exact(4) {
            let r = px[0] as f64 / 255.0;
            let g = px[1] as f64 / 255.0;
            let b = px[2] as f64 / 255.0;
            sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
        }
        (sum / count) as f32
    }
}

/// Real-time frame telemetry for the workbench HUD.
#[derive(Debug, Clone, Default)]
pub struct RenderStats {
    pub adapter_name: String,
    pub backend: String,
    pub draw_calls: u32,
    pub triangles: usize,
    pub vertices: usize,
    pub frame_ms: f32,
    pub fps: f32,
}

// ---------- GPU Uniform Layouts (matching WGSL structs 1:1) ----------

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],
    pub params: [f32; 4],
    pub sky_zenith: [f32; 4],
    pub sky_horizon: [f32; 4],
    pub ground_color: [f32; 4],
    pub sun_dir_color: [f32; 4],
    pub light_view_proj: [[f32; 4]; 4],
    pub light_view_proj_near: [[f32; 4]; 4],
    pub spot_shadow_view_proj: [[f32; 4]; 4],
    /// `x`: spotlight index in `lights[]`, `y`: depth bias, `z`: `1 / SPOT_SHADOW_MAP_SIZE`, `w`: enabled (`> 0.5`).
    pub spot_shadow_params: [f32; 4],
    /// `x`: `fog_density`, `y`: `fog_height_falloff`, `z`: `fog_anisotropy` (Henyey-Greenstein g), `w`: pad.
    pub fog_params: [f32; 4],
    /// `rgb`: linear `fog_albedo`, `w`: Nishita ozone.
    pub fog_albedo: [f32; 4],
    /// `x`: cinema `vignette`, `y`: `film_grain`, `z`: `1 / width`, `w`: `1 / height`.
    pub post_params: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ShadowUniform {
    pub light_view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GpuLight {
    /// `xyz` = world position, `w` = kind (`0=dir, 1=point, 2=spot, 3=rect_area, 4=disk_area`).
    pub pos_kind: [f32; 4],
    /// `xyz` = normalized travel direction, `w` = attenuation range.
    pub dir_range: [f32; 4],
    /// `rgb` = light color, `w` = `effective_radiometric_intensity()`.
    pub color_int: [f32; 4],
    /// Punctual: `x=cos_inner, y=cos_outer`; Area: `x=cos(half_spread), y=emitter_area`; `z=cast_shadows, w=enabled`.
    pub spot_params: [f32; 4],
    /// Area light normalized tangent right axis (`xyz`) and half-width / radius (`w`).
    pub area_u: [f32; 4],
    /// Area light normalized bitangent up axis (`xyz`) and half-height / radius (`w`).
    pub area_v: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ModelUniform {
    pub model: [[f32; 4]; 4],
    pub normal_mat: [[f32; 4]; 4],
    pub entity_meta: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct MaterialUniform {
    pub base_color: [f32; 4],
    pub pbr_params: [f32; 4],
    pub emissive: [f32; 4],
    pub extra: [f32; 4],
    pub khr_flags: [f32; 4],
    pub spec_params: [f32; 4],
    pub sheen_params: [f32; 4],
    pub irid_params: [f32; 4],
    pub aniso_params: [f32; 4],
    pub volume_params: [f32; 4],
    pub proc_meta: [f32; 4],
    pub proc_extra: [f32; 4],
    pub proc_extra2: [f32; 4],
    pub sss_params: [f32; 4],
}

/// Shared procedural micro-surface packer (single source of truth for both Real-Time PBR & GPU Path Tracer).
pub(crate) fn pack_procedural_surface(m: &PbrMaterial) -> (f32, f32, f32, f32, [f32; 3], f32, f32) {
    match &m.procedural_surface {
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
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

// Compile-time 16-byte GPU uniform & storage layout assertions (matching WGSL structs 1:1)
const _: () = assert!(std::mem::size_of::<CameraUniform>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<ShadowUniform>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<GpuLight>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<ModelUniform>().is_multiple_of(16));
const _: () = assert!(std::mem::size_of::<MaterialUniform>().is_multiple_of(16));

impl MaterialUniform {
    pub fn from_pbr(mat: &PbrMaterial) -> Self {
        let srgb_lin = |c: f32| -> f32 {
            let x = c.clamp(0.0, 1.0);
            if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
        };
        let alpha_mode = match mat.alpha_mode {
            bary_scene::AlphaMode::Opaque => 0.0,
            bary_scene::AlphaMode::Mask => 1.0,
            bary_scene::AlphaMode::Blend => 2.0,
        };
        let sh = mat.sheen.clamp(0.0, 1.0);
        Self {
            base_color: mat.base_color,
            pbr_params: [
                mat.metallic,
                mat.roughness.clamp(0.04, 1.0),
                mat.clearcoat,
                mat.clearcoat_roughness.clamp(0.04, 1.0),
            ],
            emissive: [
                srgb_lin(mat.emissive[0]) * mat.emissive_strength.max(0.0),
                srgb_lin(mat.emissive[1]) * mat.emissive_strength.max(0.0),
                srgb_lin(mat.emissive[2]) * mat.emissive_strength.max(0.0),
                mat.transmission,
            ],
            extra: [
                mat.ior,
                if mat.albedo_texture.is_some() { 1.0 } else { 0.0 },
                if mat.normal_texture.is_some() { 1.0 } else { 0.0 },
                if mat.metallic_roughness_texture.is_some() {
                    1.0
                } else {
                    0.0
                },
            ],
            khr_flags: [
                if mat.unlit { 1.0 } else { 0.0 },
                alpha_mode,
                mat.alpha_cutoff.clamp(0.0, 1.0),
                mat.normal_scale.clamp(0.0, 10.0),
            ],
            spec_params: [
                srgb_lin(mat.specular_color[0]),
                srgb_lin(mat.specular_color[1]),
                srgb_lin(mat.specular_color[2]),
                mat.specular_factor.clamp(0.0, 1.0),
            ],
            sheen_params: [
                srgb_lin(mat.sheen_tint[0]) * sh,
                srgb_lin(mat.sheen_tint[1]) * sh,
                srgb_lin(mat.sheen_tint[2]) * sh,
                mat.sheen_roughness.clamp(0.07, 1.0),
            ],
            irid_params: [
                mat.iridescence.clamp(0.0, 1.0),
                mat.iridescence_ior.clamp(1.0, 3.0),
                mat.iridescence_thickness_nm.clamp(0.0, 1200.0),
                if mat.dispersion.is_finite() {
                    mat.dispersion.clamp(0.0, 0.20)
                } else {
                    0.0
                },
            ],
            aniso_params: {
                let rot = if mat.anisotropy_rotation.is_finite() {
                    mat.anisotropy_rotation
                } else {
                    0.0
                };
                let (s, c) = rot.sin_cos();
                let tex_flags = u32::from(mat.emissive_texture.is_some())
                    | (u32::from(mat.anisotropy_texture.is_some()) << 1);
                [
                    mat.anisotropy.clamp(0.0, 1.0),
                    c,
                    s,
                    tex_flags as f32,
                ]
            },
            volume_params: {
                let ar = srgb_lin(mat.absorption_color[0]);
                let ag = srgb_lin(mat.absorption_color[1]);
                let ab = srgb_lin(mat.absorption_color[2]);
                let has_abs = (1.0 - ar).abs() > 1e-3 || (1.0 - ag).abs() > 1e-3 || (1.0 - ab).abs() > 1e-3;
                let opt_depth = if has_abs && mat.absorption_distance.is_finite() && mat.absorption_distance > 1e-4 {
                    (0.35 / mat.absorption_distance.max(0.02)).min(16.0)
                } else {
                    0.0
                };
                [ar, ag, ab, opt_depth]
            },
            proc_meta: {
                let (k, s, d, b, _, _, _) = pack_procedural_surface(mat);
                [k, s, d, b]
            },
            proc_extra: {
                let (_, _, _, _, sec, rv, _) = pack_procedural_surface(mat);
                [srgb_lin(sec[0]), srgb_lin(sec[1]), srgb_lin(sec[2]), rv]
            },
            proc_extra2: {
                let (_, _, _, _, _, _, ex2) = pack_procedural_surface(mat);
                [ex2, 0.0, 0.0, 0.0]
            },
            sss_params: {
                let sss = if mat.subsurface.is_finite() {
                    mat.subsurface.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let r0 = mat.subsurface_radius[0].max(0.0);
                let r1 = mat.subsurface_radius[1].max(0.0);
                let r2 = mat.subsurface_radius[2].max(0.0);
                let max_r = r0.max(r1).max(r2).max(1e-4);
                [
                    srgb_lin(mat.subsurface_color[0]) * (r0 / max_r),
                    srgb_lin(mat.subsurface_color[1]) * (r1 / max_r),
                    srgb_lin(mat.subsurface_color[2]) * (r2 / max_r),
                    sss,
                ]
            },
        }
    }
}

/// Near-cascade frustum extent ratio relative to the far directional shadow extent (`3.57×` sharper hero shadows).
pub const SHADOW_NEAR_CASCADE_RATIO: f32 = 0.28;
/// Perspective spotlight depth shadow-map resolution (lazily allocated only when a shadow-casting spot exists).
pub const SPOT_SHADOW_MAP_SIZE: u32 = 1024;

/// Computes a tight WebGPU `[0, 1]` perspective shadow matrix for the active shadow-casting
/// `LightKind::Spot` closest to `focus` (matching `build_gpu_lights` iteration order 1:1,
/// breaking ties by lowest index).
pub fn compute_spot_shadow_matrix_for_focus(scene: &Scene, focus: Vec3) -> Option<(usize, Mat4)> {
    let use_focus = focus.is_finite();
    let mut best: Option<(usize, f32, &bary_scene::Light)> = None;
    for (idx, l) in scene.lights.values().take(64).enumerate() {
        if !l.enabled
            || l.kind != LightKind::Spot
            || !l.cast_shadows
            || l.effective_radiometric_intensity() <= 0.0
            || l.range <= 0.0
        {
            continue;
        }
        let d2 = if use_focus {
            l.position.distance_squared(focus)
        } else {
            0.0
        };
        if best.is_none_or(|(_, best_d2, _)| use_focus && d2 < best_d2) {
            best = Some((idx, d2, l));
            if !use_focus {
                break;
            }
        }
    }
    let (idx, _, l) = best?;
    let dir = l.direction.normalize_or(Vec3::NEG_Y);
    let up = if dir.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
    let outer_half = l.outer_cone_deg.to_radians().clamp(0.04, 1.44);
    let fov_y = (outer_half * 2.04).min(2.89);
    let far = l.range.max(1.0);
    let near = (far * 0.005).clamp(0.05, 0.5);
    let view = bary_math::look_at_rh(l.position, l.position + dir, up);
    let proj = bary_math::perspective_rh(fov_y, 1.0, near, far);
    Some((idx, proj * view))
}

/// Computes a tight WebGPU `[0, 1]` perspective shadow matrix for the active shadow-casting
/// `LightKind::Spot` closest to `scene.active_camera().target`.
pub fn compute_spot_shadow_matrix(scene: &Scene) -> Option<(usize, Mat4)> {
    compute_spot_shadow_matrix_for_focus(scene, scene.active_camera().target)
}

/// Compute unit direction vector pointing *toward* the physical Nishita sun and its
/// Rayleigh/Mie/Ozone air-mass transmittance RGB factor (shared by PBR viewport & path tracer).
pub fn nishita_sun_to_light(scene: &Scene) -> Vec3 {
    let elev = scene.environment.sun_elevation_deg.to_radians();
    let azim = scene.environment.sun_azimuth_deg.to_radians();
    Vec3::new(
        -elev.cos() * azim.cos(),
        elev.sin(),
        elev.cos() * azim.sin(),
    )
    .normalize_or(Vec3::Y)
}

pub(crate) fn nishita_sun_transmittance(scene: &Scene, to_sun: Vec3) -> [f32; 3] {
    let sun_y = to_sun.y.max(0.02);
    let air_mass = 1.0 / (sun_y + 0.15 * (sun_y * 90.0 + 3.885).max(0.5).powf(-1.253));
    let turb = scene.environment.turbidity.clamp(1.2, 10.0);
    let oz = scene.environment.ozone.clamp(0.0, 3.0);
    let beta = [
        0.058 + 0.021 * turb * 0.55 + 0.006 * oz,
        0.135 + 0.021 * turb * 0.55 + 0.018 * oz,
        0.331 + 0.021 * turb * 0.55 + 0.001 * oz,
    ];
    [
        (-beta[0] * air_mass * 0.88).exp(),
        (-beta[1] * air_mass * 0.88).exp(),
        (-beta[2] * air_mass * 0.88).exp(),
    ]
}

/// Compute tight 2-cascade orthographic directional shadow matrices (Near Hero + Far World)
/// with texel-snapping stabilization and full macro-to-city scale adaptation (`0.25 m`..`250 m`).
pub fn compute_shadow_cascades(
    scene: &Scene,
    focus: Vec3,
    shadow_map_size: u32,
) -> (Mat4, Mat4, Vec3, f32, f32) {
    let sun_dir = scene
        .lights
        .values()
        .find(|l| l.enabled && l.kind == LightKind::Directional && l.cast_shadows)
        .map(|l| l.direction.normalize_or(Vec3::NEG_Y))
        .unwrap_or_else(|| {
            if scene.environment.sky_model == bary_scene::SkyModel::NishitaPhysical {
                -nishita_sun_to_light(scene)
            } else {
                scene.environment.sun_direction.normalize_or(Vec3::NEG_Y)
            }
        });

    let bounds = scene.scene_bounds(true);
    let center = if bounds.is_valid() {
        bounds.center()
    } else {
        Vec3::ZERO
    };
    let radius = if bounds.is_valid() {
        bounds.half_extents().length().clamp(0.25, 250.0)
    } else {
        12.0
    };

    let up = if sun_dir.y.abs() > 0.95 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let map_f = shadow_map_size.max(64) as f32;

    // Cascade 1 (Far World): encloses full scene bounds
    let far_extent = (radius * 1.15).max(0.35);
    let far_dist = (radius * 2.2).max(2.0);
    let far_pos = center - sun_dir * far_dist;
    let far_view = bary_math::look_at_rh(far_pos, center, up);
    let far_proj =
        bary_math::orthographic_rh(-far_extent, far_extent, -far_extent, far_extent, 0.05, far_dist * 2.4);
    let far_vp = far_proj * far_view;
    let far_texel = (far_extent * 2.0) / map_f;

    // Cascade 0 (Near Hero): texel-snapped 0.28x tight frustum centered on camera target
    let near_extent = (far_extent * SHADOW_NEAR_CASCADE_RATIO).max(0.15);
    let near_focus = if focus.is_finite() { focus } else { center };
    let near_pos = near_focus - sun_dir * far_dist;
    let near_view = bary_math::look_at_rh(near_pos, near_focus, up);
    let near_texel = (near_extent * 2.0) / map_f;
    let ls = near_view.transform_point3(near_focus);
    let ox = ls.x - (ls.x / near_texel).floor() * near_texel;
    let oy = ls.y - (ls.y / near_texel).floor() * near_texel;
    let near_proj = bary_math::orthographic_rh(
        -near_extent + ox,
        near_extent + ox,
        -near_extent + oy,
        near_extent + oy,
        0.05,
        far_dist * 2.4,
    );
    let near_vp = near_proj * near_view;

    (near_vp, far_vp, -sun_dir, near_texel, far_texel)
}

/// Compute tight orthographic light view-projection matrix for the primary shadow-casting directional light.
pub fn compute_shadow_matrix(scene: &Scene) -> (Mat4, Vec3) {
    let (_, far_vp, sun_to_light, _, _) = compute_shadow_cascades(scene, Vec3::ZERO, 2048);
    (far_vp, sun_to_light)
}

/// Deterministic unique RGB color encoding an `EntityId` for EntityId AOV segmentation.
pub fn entity_id_to_rgb(id: EntityId) -> [f32; 3] {
    let v = id.0 as u32;
    let r = ((v & 0xFF) as f32) / 255.0;
    let g = (((v >> 8) & 0xFF) as f32) / 255.0;
    let b = (((v >> 16) & 0xFF) as f32) / 255.0;
    [r, g, b]
}

pub fn build_gpu_lights(scene: &Scene) -> Vec<GpuLight> {
    let mut out = Vec::new();
    for l in scene.lights.values().take(64) {
        let dir = l.direction.normalize_or(Vec3::NEG_Y);
        let up_hint = if dir.dot(l.up.normalize_or(Vec3::Y)).abs() > 0.99 {
            Vec3::Z
        } else {
            l.up.normalize_or(Vec3::Y)
        };
        let u_axis = up_hint.cross(dir).normalize_or(Vec3::X);
        let v_axis = dir.cross(u_axis).normalize_or(Vec3::Y);

        let (kind, sp_x, sp_y, hw, hh) = match l.kind {
            LightKind::Directional => (
                0.0,
                l.inner_cone_deg.to_radians().cos(),
                l.outer_cone_deg.to_radians().cos(),
                0.0,
                0.0,
            ),
            LightKind::Point => (
                1.0,
                l.inner_cone_deg.to_radians().cos(),
                l.outer_cone_deg.to_radians().cos(),
                0.0,
                0.0,
            ),
            LightKind::Spot => (
                2.0,
                l.inner_cone_deg.to_radians().cos(),
                l.outer_cone_deg.to_radians().cos(),
                0.0,
                0.0,
            ),
            LightKind::RectArea => {
                let w = l.size[0].max(0.02);
                let h = l.size[1].max(0.02);
                let cos_half = (l.spread_deg.clamp(5.0, 180.0) * 0.5).to_radians().cos();
                (3.0, cos_half, w * h, w * 0.5, h * 0.5)
            }
            LightKind::DiskArea => {
                let r = l.size[0].max(0.02) * 0.5;
                let cos_half = (l.spread_deg.clamp(5.0, 180.0) * 0.5).to_radians().cos();
                (4.0, cos_half, std::f32::consts::PI * r * r, r, r)
            }
        };
        out.push(GpuLight {
            pos_kind: [l.position.x, l.position.y, l.position.z, kind],
            dir_range: [dir.x, dir.y, dir.z, l.range],
            color_int: [l.color[0], l.color[1], l.color[2], l.effective_radiometric_intensity()],
            spot_params: [
                sp_x,
                sp_y,
                if l.cast_shadows { 1.0 } else { 0.0 },
                if l.enabled { 1.0 } else { 0.0 },
            ],
            area_u: [u_axis.x, u_axis.y, u_axis.z, hw],
            area_v: [v_axis.x, v_axis.y, v_axis.z, hh],
        });
    }
    let has_directional = scene
        .lights
        .values()
        .any(|l| l.enabled && l.effective_radiometric_intensity() > 1e-5 && l.kind == LightKind::Directional);
    if !has_directional && scene.environment.sky_model == bary_scene::SkyModel::NishitaPhysical && out.len() < 64 {
        let to_sun = nishita_sun_to_light(scene);
        let dir = -to_sun;
        let att = nishita_sun_transmittance(scene, to_sun);
        let sc = scene.environment.sun_color;
        let sun_int = 3.8 * scene.environment.ambient_intensity.max(0.25);
        out.push(GpuLight {
            pos_kind: [0.0; 4],
            dir_range: [dir.x, dir.y, dir.z, 200.0],
            color_int: [sc[0] * att[0], sc[1] * att[1], sc[2] * att[2], sun_int],
            spot_params: [0.9, 0.8, 1.0, 1.0],
            area_u: [1.0, 0.0, 0.0, 0.0],
            area_v: [0.0, 0.0, 1.0, 0.0],
        });
    }
    if out.is_empty() {
        // Guarantee non-zero storage buffer binding with a disabled dummy light
        out.push(GpuLight {
            pos_kind: [0.0; 4],
            dir_range: [0.0, -1.0, 0.0, 10.0],
            color_int: [1.0, 1.0, 1.0, 0.0],
            spot_params: [0.9, 0.8, 0.0, 0.0],
            area_u: [1.0, 0.0, 0.0, 0.0],
            area_v: [0.0, 0.0, 1.0, 0.0],
        });
    }
    out
}

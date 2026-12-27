use crate::ids::{MaterialId, TextureId};
use crate::shader_nodes::ShaderNodeGraph;
use serde::{Deserialize, Serialize};

/// RGBA8 texture buffer stored in scene memory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextureData {
    pub id: TextureId,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub srgb: bool,
    /// Raw RGBA8 bytes (`width * height * 4`).
    pub pixels: Vec<u8>,
    #[serde(default)]
    pub generation: u64,
}

impl TextureData {
    pub fn solid_color(id: TextureId, name: impl Into<String>, rgba: [u8; 4], srgb: bool) -> Self {
        Self {
            id,
            name: name.into(),
            width: 1,
            height: 1,
            srgb,
            pixels: rgba.to_vec(),
            generation: 1,
        }
    }
}

fn default_irid_ior() -> f32 {
    1.3
}

fn default_irid_thickness() -> f32 {
    400.0
}

/// GPU-native infinite-resolution 3D procedural micro-surface evaluated directly inside
/// the path tracer (with analytical 3D gradient normal bump + roughness variation), and
/// cleanly translatable 1:1 into Blender Principled Shader Nodes for A/B benchmarking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProceduralSurface {
    #[default]
    None,
    MarbleVeins {
        #[serde(default = "default_marble_vein")]
        secondary_color: [f32; 3],
        #[serde(default = "default_scale_2")]
        scale: f32,
        #[serde(default = "default_detail_4")]
        detail: f32,
        #[serde(default = "default_bump_subtle")]
        bump_strength: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
    },
    OakWood {
        #[serde(default = "default_wood_dark")]
        secondary_color: [f32; 3],
        #[serde(default = "default_scale_4")]
        scale: f32,
        #[serde(default = "default_ring_stretch")]
        ring_stretch: f32,
        #[serde(default = "default_bump_med")]
        bump_strength: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
    },
    BrushedMetal {
        #[serde(default)]
        direction_angle: f32,
        #[serde(default = "default_streak_scale")]
        streak_scale: f32,
        #[serde(default = "default_bump_subtle")]
        bump_strength: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
    },
    WetAsphalt {
        #[serde(default = "default_puddle_thresh")]
        puddle_threshold: f32,
        #[serde(default = "default_puddle_rough")]
        puddle_roughness: f32,
        #[serde(default = "default_grain_scale")]
        grain_scale: f32,
        #[serde(default = "default_bump_asphalt")]
        bump_strength: f32,
    },
    PlasterStucco {
        #[serde(default = "default_plaster_alt")]
        secondary_color: [f32; 3],
        #[serde(default = "default_scale_3")]
        scale: f32,
        #[serde(default = "default_bump_med")]
        bump_strength: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
    },
    FabricWeave {
        #[serde(default = "default_fabric_alt")]
        secondary_color: [f32; 3],
        #[serde(default = "default_fabric_scale")]
        scale: f32,
        #[serde(default = "default_bump_med")]
        bump_strength: f32,
    },
    MicroScratches {
        #[serde(default = "default_scale_6")]
        scale: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
        #[serde(default = "default_bump_subtle")]
        bump_strength: f32,
    },
    /// Diagonal 2x2 twill carbon-fiber composite weave (hypercar aero, watch dials, aerospace).
    CarbonFiber {
        #[serde(default = "default_carbon_scale")]
        scale: f32,
        #[serde(default = "default_bump_subtle")]
        bump_strength: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
    },
    /// Multi-directional Gerstner/capillary water ripples with analytical wave-slope normals.
    WaterRipples {
        #[serde(default = "default_water_scale")]
        scale: f32,
        #[serde(default = "default_water_bump")]
        bump_strength: f32,
        #[serde(default = "default_water_chop")]
        choppiness: f32,
    },
    /// Haute-horlogerie Cotes de Geneve parallel brushed wave stripes (watch bridges & plates).
    GenevaStripes {
        #[serde(default = "default_geneva_scale")]
        scale: f32,
        #[serde(default = "default_bump_subtle")]
        bump_strength: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
    },
    /// World-space triplanar chamfered industrial armor/concrete panel seams + weathered grime & roughness breakup.
    IndustrialPanel {
        #[serde(default = "default_panel_size")]
        panel_size: f32,
        #[serde(default = "default_seam_width")]
        seam_width: f32,
        #[serde(default = "default_grime_strength")]
        grime_strength: f32,
        #[serde(default = "default_bump_med")]
        bump_strength: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
    },
    /// Infinite-resolution non-repeating world-space micro-cratered lunar basalt regolith.
    LunarRegolith {
        #[serde(default = "default_regolith_scale")]
        scale: f32,
        #[serde(default = "default_crater_density")]
        crater_density: f32,
        #[serde(default = "default_bump_asphalt")]
        bump_strength: f32,
        #[serde(default = "default_rough_var")]
        roughness_variation: f32,
    },
}

fn default_marble_vein() -> [f32; 3] { [0.36, 0.37, 0.40] }
fn default_wood_dark() -> [f32; 3] { [0.24, 0.14, 0.08] }
fn default_plaster_alt() -> [f32; 3] { [0.76, 0.73, 0.68] }
fn default_fabric_alt() -> [f32; 3] { [0.22, 0.18, 0.16] }
fn default_scale_2() -> f32 { 2.2 }
fn default_scale_3() -> f32 { 3.5 }
fn default_scale_4() -> f32 { 4.0 }
fn default_scale_6() -> f32 { 6.0 }
fn default_detail_4() -> f32 { 4.5 }
fn default_ring_stretch() -> f32 { 6.0 }
fn default_streak_scale() -> f32 { 45.0 }
fn default_grain_scale() -> f32 { 18.0 }
fn default_fabric_scale() -> f32 { 36.0 }
fn default_bump_subtle() -> f32 { 0.06 }
fn default_bump_med() -> f32 { 0.14 }
fn default_bump_asphalt() -> f32 { 0.28 }
fn default_rough_var() -> f32 { 0.14 }
fn default_puddle_thresh() -> f32 { 0.46 }
fn default_puddle_rough() -> f32 { 0.015 }
fn default_carbon_scale() -> f32 { 48.0 }
fn default_water_scale() -> f32 { 2.4 }
fn default_water_bump() -> f32 { 0.22 }
fn default_water_chop() -> f32 { 0.65 }
fn default_geneva_scale() -> f32 { 18.0 }
fn default_panel_size() -> f32 { 3.0 }
fn default_seam_width() -> f32 { 0.045 }
fn default_grime_strength() -> f32 { 0.30 }
fn default_regolith_scale() -> f32 { 0.45 }
fn default_crater_density() -> f32 { 0.72 }

fn default_sss_radius() -> [f32; 3] { [1.0, 0.35, 0.18] }
fn default_sss_color() -> [f32; 3] { [1.0, 0.88, 0.78] }
fn default_white3() -> [f32; 3] { [1.0, 1.0, 1.0] }
fn default_one() -> f32 { 1.0 }
fn default_alpha_cutoff() -> f32 { 0.5 }
fn default_sheen_roughness() -> f32 { 0.5 }

/// Alpha blending / masking mode (glTF 2.0 & `bary.scene.v1` compatible).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

/// Physically-based Principled BSDF v2 material definition (Metallic-Roughness + Dielectric
/// Glass + Beer-Lambert Absorption + Dispersion + SSS + Anisotropy + Sheen + GPU 3D Micro-Surface).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PbrMaterial {
    pub id: MaterialId,
    pub name: String,
    /// sRGB RGBA base color (`[r, g, b, a]` in `0..=1`).
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// Emissive RGB radiance color.
    pub emissive: [f32; 3],
    pub emissive_strength: f32,
    /// Index of refraction (e.g. 1.52 for crystal glass, 1.33 for water/perfume).
    pub ior: f32,
    /// Dielectric transmission factor (`0.0` opaque, `1.0` clear glass).
    pub transmission: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    #[serde(default)]
    pub alpha_mode: AlphaMode,
    #[serde(default = "default_alpha_cutoff")]
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub albedo_texture: Option<TextureId>,
    pub normal_texture: Option<TextureId>,
    pub metallic_roughness_texture: Option<TextureId>,
    pub emissive_texture: Option<TextureId>,
    #[serde(default)]
    pub shader_graph: Option<ShaderNodeGraph>,
    /// Subsurface scattering weight (`0..=1`, e.g. jade, wax, marble, foliage, skin).
    #[serde(default)]
    pub subsurface: f32,
    /// RGB mean free path for subsurface scattering.
    #[serde(default = "default_sss_radius")]
    pub subsurface_radius: [f32; 3],
    /// Subsurface scatter tint color (sRGB).
    #[serde(default = "default_sss_color")]
    pub subsurface_color: [f32; 3],
    /// Specular anisotropy (`0..=1`, brushed titanium/gold/satin).
    #[serde(default)]
    pub anisotropy: f32,
    /// Tangent-space anisotropy rotation angle in radians (`KHR_materials_anisotropy`).
    #[serde(default)]
    pub anisotropy_rotation: f32,
    /// Optional linear anisotropy map (`RG` = tangent direction, `B` = strength mask).
    #[serde(default)]
    pub anisotropy_texture: Option<TextureId>,
    /// Thin-film iridescence factor (`0..=1`, `KHR_materials_iridescence`).
    #[serde(default)]
    pub iridescence: f32,
    /// Thin-film refractive index (default `1.3`).
    #[serde(default = "default_irid_ior")]
    pub iridescence_ior: f32,
    /// Thin-film thickness in nanometers (default `400.0`).
    #[serde(default = "default_irid_thickness")]
    pub iridescence_thickness_nm: f32,
    /// Grazing microfiber sheen (`0..=1`, velvet/linen/fabric).
    #[serde(default)]
    pub sheen: f32,
    #[serde(default = "default_white3")]
    pub sheen_tint: [f32; 3],
    /// Charlie microfiber sheen roughness (`0..=1`, `KHR_materials_sheen` / Blender Principled BSDF v2, default `0.5`).
    #[serde(default = "default_sheen_roughness")]
    pub sheen_roughness: f32,
    /// Beer-Lambert volume absorption color at `absorption_distance` (for colored glass/liquid).
    #[serde(default = "default_white3")]
    pub absorption_color: [f32; 3],
    /// Distance (meters) at which transmitted light attenuates to `absorption_color`.
    #[serde(default = "default_one")]
    pub absorption_distance: f32,
    /// Normal map strength multiplier (`normalTexture.scale`, default `1.0`).
    #[serde(default = "default_one")]
    pub normal_scale: f32,
    /// Dielectric specular reflectance multiplier (`KHR_materials_specular`, default `1.0`).
    #[serde(default = "default_one")]
    pub specular_factor: f32,
    /// Dielectric specular reflectance tint (`KHR_materials_specular`, sRGB, default white).
    #[serde(default = "default_white3")]
    pub specular_color: [f32; 3],
    /// Spectral RGB glass dispersion strength (`0.0` off, `0.02..0.12` crystal/diamond).
    #[serde(default)]
    pub dispersion: f32,
    /// Native GPU 3D procedural micro-surface pattern (bump + roughness + albedo variation).
    #[serde(default)]
    pub procedural_surface: ProceduralSurface,
    /// Constant-color shadeless material (`KHR_materials_unlit`, default `false`).
    #[serde(default)]
    pub unlit: bool,
}

impl PbrMaterial {
    pub fn default_clay(id: MaterialId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            base_color: [0.76, 0.77, 0.79, 1.0],
            metallic: 0.0,
            roughness: 0.55,
            emissive: [0.0, 0.0, 0.0],
            emissive_strength: 0.0,
            ior: 1.5,
            transmission: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.1,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: default_alpha_cutoff(),
            double_sided: false,
            albedo_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            emissive_texture: None,
            shader_graph: None,
            subsurface: 0.0,
            subsurface_radius: default_sss_radius(),
            subsurface_color: default_sss_color(),
            anisotropy: 0.0,
            anisotropy_rotation: 0.0,
            anisotropy_texture: None,
            iridescence: 0.0,
            iridescence_ior: default_irid_ior(),
            iridescence_thickness_nm: default_irid_thickness(),
            sheen: 0.0,
            sheen_tint: [1.0, 1.0, 1.0],
            sheen_roughness: 0.5,
            absorption_color: [1.0, 1.0, 1.0],
            absorption_distance: 1.0,
            normal_scale: 1.0,
            specular_factor: 1.0,
            specular_color: [1.0, 1.0, 1.0],
            dispersion: 0.0,
            procedural_surface: ProceduralSurface::None,
            unlit: false,
        }
    }

    /// Preset cinema-grade material library for instant AI-native look-dev.
    pub fn cinema_preset(preset: &str, name: impl Into<String>) -> Self {
        let mut m = Self::default_clay(MaterialId(0), name);
        match preset {
            "crystal_glass" | "glass" => {
                m.base_color = [0.99, 0.995, 1.0, 1.0];
                m.roughness = 0.015;
                m.ior = 1.54;
                m.transmission = 0.98;
                m.clearcoat = 0.35;
                m.clearcoat_roughness = 0.01;
                m.absorption_color = [0.94, 0.97, 0.99];
                m.absorption_distance = 0.45;
                m.dispersion = 0.045;
            }
            "amber_perfume" | "amber_liquid" => {
                m.base_color = [0.98, 0.76, 0.38, 1.0];
                m.roughness = 0.02;
                m.ior = 1.38;
                m.transmission = 0.96;
                m.absorption_color = [0.88, 0.42, 0.08];
                m.absorption_distance = 0.16;
                m.dispersion = 0.015;
            }
            "rose_perfume" => {
                m.base_color = [0.99, 0.72, 0.76, 1.0];
                m.roughness = 0.02;
                m.ior = 1.37;
                m.transmission = 0.96;
                m.absorption_color = [0.88, 0.24, 0.34];
                m.absorption_distance = 0.18;
                m.dispersion = 0.015;
            }
            "brushed_gold" | "champagne_gold" | "gold" | "brass" => {
                m.base_color = [0.95, 0.78, 0.46, 1.0];
                m.metallic = 1.0;
                m.roughness = 0.20;
                m.anisotropy = 0.65;
                m.procedural_surface = ProceduralSurface::BrushedMetal {
                    direction_angle: 0.0,
                    streak_scale: 52.0,
                    bump_strength: 0.04,
                    roughness_variation: 0.08,
                };
            }
            "brushed_titanium" | "dark_chrome" | "titanium" | "steel" | "aluminum" => {
                m.base_color = [0.58, 0.60, 0.64, 1.0];
                m.metallic = 1.0;
                m.roughness = 0.22;
                m.anisotropy = 0.7;
                m.procedural_surface = ProceduralSurface::BrushedMetal {
                    direction_angle: 0.0,
                    streak_scale: 60.0,
                    bump_strength: 0.04,
                    roughness_variation: 0.09,
                };
            }
            "obsidian" | "black_lacquer" | "anodized_black" | "charcoal" => {
                m.base_color = [0.05, 0.055, 0.065, 1.0];
                m.metallic = 0.05;
                m.roughness = 0.10;
                m.clearcoat = 0.85;
                m.clearcoat_roughness = 0.04;
                m.procedural_surface = ProceduralSurface::MicroScratches {
                    scale: 9.0,
                    roughness_variation: 0.08,
                    bump_strength: 0.025,
                };
            }
            "carrara_marble" | "marble" => {
                m.base_color = [0.91, 0.89, 0.86, 1.0];
                m.roughness = 0.16;
                m.clearcoat = 0.35;
                m.clearcoat_roughness = 0.08;
                m.subsurface = 0.18;
                m.subsurface_radius = [0.8, 0.75, 0.7];
                m.subsurface_color = [0.95, 0.92, 0.88];
                m.procedural_surface = ProceduralSurface::MarbleVeins {
                    secondary_color: [0.42, 0.43, 0.46],
                    scale: 2.3,
                    detail: 5.0,
                    bump_strength: 0.04,
                    roughness_variation: 0.12,
                };
            }
            "nero_marble" | "dark_marble" => {
                m.base_color = [0.09, 0.095, 0.105, 1.0];
                m.roughness = 0.14;
                m.clearcoat = 0.45;
                m.clearcoat_roughness = 0.06;
                m.procedural_surface = ProceduralSurface::MarbleVeins {
                    secondary_color: [0.82, 0.74, 0.56],
                    scale: 2.6,
                    detail: 5.5,
                    bump_strength: 0.035,
                    roughness_variation: 0.12,
                };
            }
            "travertine" => {
                m.base_color = [0.82, 0.76, 0.66, 1.0];
                m.roughness = 0.42;
                m.subsurface = 0.08;
                m.procedural_surface = ProceduralSurface::MarbleVeins {
                    secondary_color: [0.62, 0.54, 0.44],
                    scale: 3.4,
                    detail: 4.0,
                    bump_strength: 0.14,
                    roughness_variation: 0.22,
                };
            }
            "oak_wood" | "walnut_wood" | "wood" => {
                let dark = preset == "walnut_wood";
                m.base_color = if dark {
                    [0.34, 0.22, 0.13, 1.0]
                } else {
                    [0.64, 0.48, 0.31, 1.0]
                };
                m.roughness = 0.34;
                m.clearcoat = 0.15;
                m.clearcoat_roughness = 0.22;
                m.procedural_surface = ProceduralSurface::OakWood {
                    secondary_color: if dark {
                        [0.14, 0.08, 0.04]
                    } else {
                        [0.38, 0.25, 0.14]
                    },
                    scale: 3.8,
                    ring_stretch: 7.5,
                    bump_strength: 0.10,
                    roughness_variation: 0.18,
                };
            }
            "plaster" | "venetian_plaster" => {
                m.base_color = [0.86, 0.83, 0.78, 1.0];
                m.roughness = 0.68;
                m.procedural_surface = ProceduralSurface::PlasterStucco {
                    secondary_color: [0.76, 0.72, 0.66],
                    scale: 2.8,
                    bump_strength: 0.11,
                    roughness_variation: 0.18,
                };
            }
            "jade_sss" | "emerald_jade" => {
                m.base_color = [0.22, 0.68, 0.46, 1.0];
                m.roughness = 0.14;
                m.clearcoat = 0.45;
                m.clearcoat_roughness = 0.06;
                m.subsurface = 0.78;
                m.subsurface_radius = [0.25, 0.95, 0.48];
                m.subsurface_color = [0.32, 0.92, 0.56];
            }
            "terracotta_sss" | "warm_wax" => {
                m.base_color = [0.84, 0.46, 0.32, 1.0];
                m.roughness = 0.38;
                m.subsurface = 0.52;
                m.subsurface_radius = [1.0, 0.42, 0.22];
                m.subsurface_color = [0.98, 0.54, 0.28];
            }
            "carbon_fiber" => {
                m.base_color = [0.055, 0.058, 0.066, 1.0];
                m.metallic = 0.22;
                m.roughness = 0.20;
                m.clearcoat = 0.92;
                m.clearcoat_roughness = 0.03;
                m.procedural_surface = ProceduralSurface::CarbonFiber {
                    scale: 52.0,
                    bump_strength: 0.05,
                    roughness_variation: 0.14,
                };
            }
            "pool_water" | "ocean_water" => {
                let ocean = preset == "ocean_water";
                m.base_color = [0.94, 0.99, 1.0, 1.0];
                m.roughness = 0.012;
                m.ior = 1.333;
                m.transmission = 0.98;
                m.absorption_color = if ocean {
                    [0.12, 0.48, 0.68]
                } else {
                    [0.32, 0.84, 0.92]
                };
                m.absorption_distance = if ocean { 2.8 } else { 2.2 };
                m.procedural_surface = ProceduralSurface::WaterRipples {
                    scale: if ocean { 1.4 } else { 2.8 },
                    bump_strength: if ocean { 0.34 } else { 0.18 },
                    choppiness: 0.65,
                };
            }
            "geneva_rhodium" => {
                m.base_color = [0.76, 0.78, 0.82, 1.0];
                m.metallic = 0.98;
                m.roughness = 0.16;
                m.anisotropy = 0.72;
                m.procedural_surface = ProceduralSurface::GenevaStripes {
                    scale: 22.0,
                    bump_strength: 0.04,
                    roughness_variation: 0.12,
                };
            }
            "velvet" | "linen_fabric" => {
                let velvet = preset == "velvet";
                m.base_color = if velvet {
                    [0.44, 0.12, 0.16, 1.0]
                } else {
                    [0.84, 0.80, 0.73, 1.0]
                };
                m.roughness = if velvet { 0.78 } else { 0.85 };
                m.sheen = if velvet { 0.92 } else { 0.45 };
                m.sheen_tint = if velvet { [0.95, 0.48, 0.52] } else { [1.0, 0.98, 0.94] };
                m.sheen_roughness = if velvet { 0.30 } else { 0.75 };
                m.procedural_surface = ProceduralSurface::FabricWeave {
                    secondary_color: if velvet {
                        [0.24, 0.05, 0.08]
                    } else {
                        [0.72, 0.67, 0.60]
                    },
                    scale: 42.0,
                    bump_strength: 0.12,
                };
            }
            "wet_asphalt" => {
                m.base_color = [0.10, 0.105, 0.115, 1.0];
                m.roughness = 0.52;
                m.clearcoat = 0.55;
                m.clearcoat_roughness = 0.03;
                m.procedural_surface = ProceduralSurface::WetAsphalt {
                    puddle_threshold: 0.46,
                    puddle_roughness: 0.015,
                    grain_scale: 16.0,
                    bump_strength: 0.26,
                };
            }
            "wet_concrete" => {
                m.base_color = [0.22, 0.23, 0.25, 1.0];
                m.roughness = 0.48;
                m.procedural_surface = ProceduralSurface::PlasterStucco {
                    secondary_color: [0.13, 0.14, 0.16],
                    scale: 4.2,
                    bump_strength: 0.18,
                    roughness_variation: 0.28,
                };
            }
            "red_paint" | "car_paint" => {
                m.base_color = [0.76, 0.08, 0.06, 1.0];
                m.metallic = 0.65;
                m.roughness = 0.22;
                m.clearcoat = 1.0;
                m.clearcoat_roughness = 0.04;
            }
            "dark_bronze" | "bronze" | "copper" => {
                m.base_color = [0.24, 0.19, 0.15, 1.0];
                m.metallic = 0.95;
                m.roughness = 0.30;
                m.procedural_surface = ProceduralSurface::MicroScratches {
                    scale: 8.0,
                    roughness_variation: 0.12,
                    bump_strength: 0.04,
                };
            }
            _ => {}
        }
        m
    }
}

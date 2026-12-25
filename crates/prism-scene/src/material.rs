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

/// Physically-based Metallic-Roughness + Dielectric material definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PbrMaterial {
    pub id: MaterialId,
    pub name: String,
    /// Linear/sRGB RGBA base color (`[r, g, b, a]` in `0..=1`).
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// Emissive RGB radiance color.
    pub emissive: [f32; 3],
    pub emissive_strength: f32,
    /// Index of refraction (e.g. 1.5 for glass, 1.33 for water).
    pub ior: f32,
    /// Dielectric transmission factor (`0.0` opaque, `1.0` clear glass).
    pub transmission: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub double_sided: bool,
    pub albedo_texture: Option<TextureId>,
    pub normal_texture: Option<TextureId>,
    pub metallic_roughness_texture: Option<TextureId>,
    pub emissive_texture: Option<TextureId>,
    #[serde(default)]
    pub shader_graph: Option<ShaderNodeGraph>,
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
            double_sided: false,
            albedo_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            emissive_texture: None,
            shader_graph: None,
        }
    }
}

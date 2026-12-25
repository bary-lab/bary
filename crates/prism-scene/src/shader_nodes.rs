//! Procedural PBR Material / Shader Node Graph (`ShaderNodeGraph`)
//! Bakes multi-channel procedural PBR textures (Albedo, Tangent-Space Normal from Sobel Bump,
//! and Metallic-Roughness) in parallel so both Realtime PBR and glTF export render rich procedural materials!

use crate::ids::TextureId;
use crate::material::TextureData;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShaderPattern {
    Checker {
        scale: f32,
        color_a: [f32; 3],
        color_b: [f32; 3],
        roughness_a: f32,
        roughness_b: f32,
    },
    MarbleVeins {
        scale: f32,
        vein_strength: f32,
        base_color: [f32; 3],
        vein_color: [f32; 3],
        roughness: f32,
    },
    WoodGrain {
        scale: f32,
        rings: f32,
        light_color: [f32; 3],
        dark_color: [f32; 3],
        roughness: f32,
    },
    CyberGrid {
        cells: f32,
        line_width: f32,
        panel_color: [f32; 3],
        glow_color: [f32; 3],
        metallic: f32,
    },
    BrushedMetal {
        anisotropy: f32,
        base_color: [f32; 3],
        roughness_base: f32,
        roughness_var: f32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderNodeGraph {
    pub name: String,
    pub resolution: u32,
    pub bump_strength: f32,
    pub pattern: ShaderPattern,
}

pub struct BakedPbrMaps {
    pub albedo: TextureData,
    pub normal: TextureData,
    pub metallic_roughness: TextureData,
}

impl ShaderNodeGraph {
    pub fn preset_marble() -> Self {
        Self {
            name: "Carrara Marble".into(),
            resolution: 256,
            bump_strength: 1.4,
            pattern: ShaderPattern::MarbleVeins {
                scale: 5.5,
                vein_strength: 0.85,
                base_color: [0.92, 0.90, 0.86],
                vein_color: [0.32, 0.34, 0.38],
                roughness: 0.18,
            },
        }
    }

    pub fn preset_wood() -> Self {
        Self {
            name: "Walnut Wood".into(),
            resolution: 256,
            bump_strength: 2.2,
            pattern: ShaderPattern::WoodGrain {
                scale: 4.0,
                rings: 16.0,
                light_color: [0.58, 0.36, 0.20],
                dark_color: [0.26, 0.14, 0.08],
                roughness: 0.48,
            },
        }
    }

    pub fn preset_checker() -> Self {
        Self {
            name: "Studio Checker".into(),
            resolution: 256,
            bump_strength: 1.2,
            pattern: ShaderPattern::Checker {
                scale: 8.0,
                color_a: [0.88, 0.88, 0.90],
                color_b: [0.16, 0.18, 0.22],
                roughness_a: 0.22,
                roughness_b: 0.65,
            },
        }
    }

    pub fn preset_cyber_grid() -> Self {
        Self {
            name: "Cyber Tech Panel".into(),
            resolution: 256,
            bump_strength: 2.5,
            pattern: ShaderPattern::CyberGrid {
                cells: 6.0,
                line_width: 0.06,
                panel_color: [0.14, 0.17, 0.23],
                glow_color: [0.15, 0.82, 1.0],
                metallic: 0.85,
            },
        }
    }

    pub fn preset_brushed_metal() -> Self {
        Self {
            name: "Brushed Titanium".into(),
            resolution: 256,
            bump_strength: 1.6,
            pattern: ShaderPattern::BrushedMetal {
                anisotropy: 28.0,
                base_color: [0.76, 0.78, 0.82],
                roughness_base: 0.26,
                roughness_var: 0.14,
            },
        }
    }

    /// Evaluate the procedural shader graph into Albedo (sRGB), Normal (Linear), and Metallic-Roughness (Linear) textures.
    pub fn bake(&self) -> BakedPbrMaps {
        let res = self.resolution.clamp(32, 1024);
        let total = (res * res) as usize;
        let mut albedo = vec![0u8; total * 4];
        let mut mr = vec![0u8; total * 4];
        let mut heights = vec![0.0f32; total];

        for y in 0..res {
            let v = y as f32 / res as f32;
            for x in 0..res {
                let u = x as f32 / res as f32;
                let idx = (y * res + x) as usize;
                let (rgb, metal, rough, h) = eval_pattern(&self.pattern, u, v);
                heights[idx] = h;

                let p = idx * 4;
                albedo[p] = to_u8(rgb[0]);
                albedo[p + 1] = to_u8(rgb[1]);
                albedo[p + 2] = to_u8(rgb[2]);
                albedo[p + 3] = 255;

                // glTF standard: G = roughness, B = metallic
                mr[p] = 255;
                mr[p + 1] = to_u8(rough);
                mr[p + 2] = to_u8(metal);
                mr[p + 3] = 255;
            }
        }

        // Convert height map into tangent-space normal map via wrap-around Sobel derivatives
        let mut normal = vec![0u8; total * 4];
        let bs = self.bump_strength.max(0.0);
        for y in 0..res {
            let ym = (y + res - 1) % res;
            let yp = (y + 1) % res;
            for x in 0..res {
                let xm = (x + res - 1) % res;
                let xp = (x + 1) % res;
                let hl = heights[(y * res + xm) as usize];
                let hr = heights[(y * res + xp) as usize];
                let hd = heights[(ym * res + x) as usize];
                let hu = heights[(yp * res + x) as usize];
                let dx = (hl - hr) * bs;
                let dy = (hd - hu) * bs;
                let len = (dx * dx + dy * dy + 1.0).sqrt();
                let nx = (dx / len) * 0.5 + 0.5;
                let ny = (dy / len) * 0.5 + 0.5;
                let nz = (1.0 / len) * 0.5 + 0.5;
                let p = (y * res + x) as usize * 4;
                normal[p] = to_u8(nx);
                normal[p + 1] = to_u8(ny);
                normal[p + 2] = to_u8(nz);
                normal[p + 3] = 255;
            }
        }

        BakedPbrMaps {
            albedo: TextureData {
                id: TextureId(0),
                name: format!("{}_Albedo", self.name),
                width: res,
                height: res,
                srgb: true,
                pixels: albedo,
                generation: 1,
            },
            normal: TextureData {
                id: TextureId(0),
                name: format!("{}_Normal", self.name),
                width: res,
                height: res,
                srgb: false,
                pixels: normal,
                generation: 1,
            },
            metallic_roughness: TextureData {
                id: TextureId(0),
                name: format!("{}_MR", self.name),
                width: res,
                height: res,
                srgb: false,
                pixels: mr,
                generation: 1,
            },
        }
    }
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn hash2(x: i32, y: i32) -> f32 {
    let n = (x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263))) as u32;
    let m = (n ^ (n >> 13)).wrapping_mul(1274126177);
    ((m ^ (m >> 16)) as f32) / (u32::MAX as f32)
}

fn value_noise(x: f32, y: f32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f32;
    let yf = y - yi as f32;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let a = hash2(xi, yi);
    let b = hash2(xi + 1, yi);
    let c = hash2(xi, yi + 1);
    let d = hash2(xi + 1, yi + 1);
    (a + (b - a) * u) + ((c + (d - c) * u) - (a + (b - a) * u)) * v
}

fn fbm2(mut x: f32, mut y: f32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    for _ in 0..octaves {
        sum += value_noise(x, y) * amp;
        norm += amp;
        x *= 2.02;
        y *= 2.02;
        amp *= 0.5;
    }
    sum / norm.max(1e-5)
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn eval_pattern(pat: &ShaderPattern, u: f32, v: f32) -> ([f32; 3], f32, f32, f32) {
    match *pat {
        ShaderPattern::Checker {
            scale,
            color_a,
            color_b,
            roughness_a,
            roughness_b,
        } => {
            let cx = (u * scale).floor() as i32;
            let cy = (v * scale).floor() as i32;
            let is_a = (cx + cy).rem_euclid(2) == 0;
            if is_a {
                (color_a, 0.0, roughness_a, 0.65)
            } else {
                (color_b, 0.0, roughness_b, 0.35)
            }
        }
        ShaderPattern::MarbleVeins {
            scale,
            vein_strength,
            base_color,
            vein_color,
            roughness,
        } => {
            let turb = fbm2(u * scale, v * scale, 5);
            let wave = ((u * scale * 2.4 + turb * 5.2).sin() * 0.5 + 0.5).powf(4.0);
            let t = (wave * vein_strength).clamp(0.0, 1.0);
            let rgb = lerp3(base_color, vein_color, t);
            (rgb, 0.02, (roughness + t * 0.15).clamp(0.05, 1.0), 1.0 - t * 0.5)
        }
        ShaderPattern::WoodGrain {
            scale,
            rings,
            light_color,
            dark_color,
            roughness,
        } => {
            let n = fbm2(u * scale, v * scale * 0.35, 4);
            let g = (((u * rings) + n * 4.5).sin() * 0.5 + 0.5).powf(1.6);
            let rgb = lerp3(dark_color, light_color, g);
            (rgb, 0.0, (roughness + (1.0 - g) * 0.2).clamp(0.08, 1.0), g)
        }
        ShaderPattern::CyberGrid {
            cells,
            line_width,
            panel_color,
            glow_color,
            metallic,
        } => {
            let fx = (u * cells).fract();
            let fy = (v * cells).fract();
            let edge = fx < line_width || fy < line_width || fx > 1.0 - line_width || fy > 1.0 - line_width;
            if edge {
                (glow_color, 0.2, 0.15, 0.2)
            } else {
                let micro = fbm2(u * cells * 3.0, v * cells * 3.0, 3);
                let col = lerp3(panel_color, [panel_color[0] * 1.2, panel_color[1] * 1.2, panel_color[2] * 1.2], micro);
                (col, metallic, 0.32 + micro * 0.15, 0.8 + micro * 0.1)
            }
        }
        ShaderPattern::BrushedMetal {
            anisotropy,
            base_color,
            roughness_base,
            roughness_var,
        } => {
            let streak = fbm2(u * 4.0, v * anisotropy, 4);
            let col = lerp3(
                [base_color[0] * 0.88, base_color[1] * 0.88, base_color[2] * 0.88],
                base_color,
                streak,
            );
            (col, 0.96, (roughness_base + (streak - 0.5) * roughness_var).clamp(0.06, 0.9), streak)
        }
    }
}

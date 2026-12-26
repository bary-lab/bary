//! Unified rendering types bridging GPU (`bary-render`) and zero-GPU (`bary-lite`) builds.
//! When `feature = "gpu"` is enabled, these are zero-cost re-exports from `bary_render`.
//! When compiled with `--no-default-features` (`bary-lite`), pure-Rust CPU equivalents are
//! provided so every MCP tool & `Bary-Pipe` command compiles cleanly without `wgpu` or `naga`.

#[cfg(feature = "gpu")]
pub use bary_render::{
    CinemaAovOutput, GpuContext, GpuPathTracer, OffscreenRenderRequest, PathTraceConfig,
    BaryRenderer, RenderFrameOutput, ShadingMode,
};

#[cfg(not(feature = "gpu"))]
mod cpu_types {
    use bary_scene::{Camera, EntityId};
    use serde::{Deserialize, Serialize};
    use std::path::Path;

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
        PathTrace,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct OffscreenRenderRequest {
        pub width: u32,
        pub height: u32,
        pub shading: ShadingMode,
        pub show_grid: bool,
        pub show_wireframe_overlay: bool,
        pub quad_view: bool,
        pub selected_entity: Option<EntityId>,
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
        #[serde(default)]
        pub temporal_reuse: bool,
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
        pub fn mean_luminance(&self) -> f32 {
            if self.rgba.is_empty() {
                return 0.0;
            }
            let mut sum = 0.0f64;
            let n = self.rgba.len() / 4;
            for px in self.rgba.chunks_exact(4) {
                sum += (0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64)
                    / 255.0;
            }
            (sum / n.max(1) as f64) as f32
        }

        pub fn to_png_bytes(&self) -> Result<Vec<u8>, String> {
            use image::{ImageBuffer, ImageEncoder, Rgba};
            let img: ImageBuffer<Rgba<u8>, &[u8]> =
                ImageBuffer::from_raw(self.width, self.height, self.rgba.as_slice())
                    .ok_or_else(|| "invalid RGBA buffer dimensions".to_string())?;
            let mut buf = Vec::new();
            let enc = image::codecs::png::PngEncoder::new(&mut buf);
            enc.write_image(
                img.as_raw(),
                self.width,
                self.height,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| e.to_string())?;
            Ok(buf)
        }

        pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), String> {
            let path = path.as_ref();
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let png = self.to_png_bytes()?;
            std::fs::write(path, png).map_err(|e| e.to_string())
        }
    }

    #[derive(Debug, Clone)]
    pub struct CinemaAovOutput {
        pub beauty: RenderFrameOutput,
        pub albedo_rgba: Vec<u8>,
        pub normal_rgba: Vec<u8>,
        pub depth_rgba: Vec<u8>,
        pub motion_rgba: Vec<u8>,
        pub entity_id_rgba: Vec<u8>,
        pub beauty_hdr_f32: Vec<[f32; 3]>,
        pub albedo_f32: Vec<[f32; 3]>,
        pub normal_f32: Vec<[f32; 3]>,
        pub depth_f32: Vec<f32>,
        pub motion_f32: Vec<[f32; 2]>,
        pub entity_id_u32: Vec<u32>,
        pub mean_luminance: f32,
        pub clipped_highlight_ratio: f32,
        pub crushed_shadow_ratio: f32,
    }
}

#[cfg(not(feature = "gpu"))]
pub use cpu_types::{
    CinemaAovOutput, OffscreenRenderRequest, PathTraceConfig, RenderFrameOutput, ShadingMode,
};

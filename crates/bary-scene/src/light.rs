use crate::ids::LightId;
use bary_math::Vec3;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

/// CIE 1979 standard luminous efficacy constant (683 lm/W) used by Khronos glTF 2.0
/// `KHR_lights_punctual` and Blender 5.x Cycles glTF light export/import.
pub const LUMENS_PER_WATT: f32 = 683.0;

/// Physical photometric / radiometric intensity unit for a [`Light`].
///
/// Defaults to [`LightUnit::Legacy`] for 100% backward compatibility with existing Bary scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LightUnit {
    /// Raw Bary radiometric intensity (`W/(sr·m²)` for Area, `W/sr` for Point/Spot, `W/m²` for Directional).
    #[default]
    Legacy,
    /// Blender Cycles physical radiant power in Watts (`W`) for Point / Spot / Area lights,
    /// and irradiance (`W/m²`) for Directional Sun lights:
    /// - `RectArea` / `DiskArea`: `radiance = P / (π · area)`
    /// - `Point` / `Spot`: `radiant_intensity = P / (4π)`
    /// - `Directional`: `irradiance = P`
    Watts,
    /// Photometric luminous intensity in Candela (`cd = lm/sr`), aligned 1:1 with Khronos glTF 2.0
    /// `KHR_lights_punctual` Point & Spot exports (`cd = W · 683 / (4π)`).
    Candela,
    /// Photometric illuminance in Lux (`lx = lm/m²`), aligned 1:1 with Khronos glTF 2.0
    /// `KHR_lights_punctual` Directional Sun exports (`lx = W/m² · 683`).
    Lux,
}

impl LightUnit {
    /// Zero-allocation case-insensitive unit parser (`watts`/`w`, `candela`/`cd`, `lux`/`lx`, `legacy`).
    #[inline(never)]
    pub fn from_str_opt(s: &str) -> Option<Self> {
        const TABLE: [(&str, LightUnit); 8] = [
            ("watts", LightUnit::Watts),
            ("watt", LightUnit::Watts),
            ("w", LightUnit::Watts),
            ("candela", LightUnit::Candela),
            ("cd", LightUnit::Candela),
            ("lux", LightUnit::Lux),
            ("lx", LightUnit::Lux),
            ("legacy", LightUnit::Legacy),
        ];
        let t = s.trim();
        TABLE.iter().find(|(k, _)| t.eq_ignore_ascii_case(k)).map(|(_, u)| *u)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Watts => "watts",
            Self::Candela => "candela",
            Self::Lux => "lux",
        }
    }
}

impl Serialize for LightUnit {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LightUnit {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(Self::from_str_opt(&s).unwrap_or(Self::Legacy))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightKind {
    Directional,
    Point,
    Spot,
    /// Physical rectangular softbox / window / neon sign area light.
    RectArea,
    /// Physical circular disk softbox / studio beauty dish.
    DiskArea,
}

fn default_area_size() -> [f32; 2] {
    [1.0, 1.0]
}
fn default_up() -> Vec3 {
    Vec3::Y
}
fn default_spread_deg() -> f32 {
    180.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Light {
    pub id: LightId,
    pub name: String,
    pub kind: LightKind,
    pub position: Vec3,
    /// Normalized world-space direction the light shines toward (Directional / Spot / Area normal).
    pub direction: Vec3,
    pub color: [f32; 3],
    pub intensity: f32,
    /// Physical unit of `intensity` (`Legacy` default, or `Watts` / `Candela` / `Lux`).
    #[serde(default)]
    pub unit: LightUnit,
    pub range: f32,
    pub inner_cone_deg: f32,
    pub outer_cone_deg: f32,
    pub cast_shadows: bool,
    pub enabled: bool,
    /// Physical width/height for `RectArea`, diameter `[d, d]` for `DiskArea`, soft sphere radius for `Point`/`Spot`.
    #[serde(default = "default_area_size")]
    pub size: [f32; 2],
    /// Local up orientation hint for `RectArea` lights.
    #[serde(default = "default_up")]
    pub up: Vec3,
    /// Beam spread cone in degrees (`180` = full cosine hemisphere, smaller = gridded softbox).
    #[serde(default = "default_spread_deg")]
    pub spread_deg: f32,
    /// Whether the physical light emitter appears directly in camera rays and specular reflections.
    #[serde(default)]
    pub visible_to_camera: bool,
}

impl Light {
    pub fn directional(
        id: LightId,
        name: impl Into<String>,
        direction: Vec3,
        color: [f32; 3],
        intensity: f32,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            kind: LightKind::Directional,
            position: -direction.normalize_or(Vec3::NEG_Y) * 15.0,
            direction: direction.normalize_or(Vec3::NEG_Y),
            color,
            intensity,
            unit: LightUnit::Legacy,
            range: 100.0,
            inner_cone_deg: 25.0,
            outer_cone_deg: 40.0,
            cast_shadows: true,
            enabled: true,
            size: [0.53, 0.53],
            up: Vec3::Y,
            spread_deg: 180.0,
            visible_to_camera: false,
        }
    }

    pub fn point(
        id: LightId,
        name: impl Into<String>,
        position: Vec3,
        color: [f32; 3],
        intensity: f32,
        range: f32,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            kind: LightKind::Point,
            position,
            direction: Vec3::NEG_Y,
            color,
            intensity,
            unit: LightUnit::Legacy,
            range,
            inner_cone_deg: 30.0,
            outer_cone_deg: 45.0,
            cast_shadows: false,
            enabled: true,
            size: [0.15, 0.15],
            up: Vec3::Y,
            spread_deg: 180.0,
            visible_to_camera: false,
        }
    }

    /// Physical rectangular softbox / window / neon area light oriented from `position` toward `target`.
    #[allow(clippy::too_many_arguments)]
    pub fn rect_area(
        id: LightId,
        name: impl Into<String>,
        position: Vec3,
        target: Vec3,
        size: [f32; 2],
        color: [f32; 3],
        intensity: f32,
        visible_to_camera: bool,
    ) -> Self {
        let dir = (target - position).normalize_or(Vec3::NEG_Y);
        let up = if dir.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
        Self {
            id,
            name: name.into(),
            kind: LightKind::RectArea,
            position,
            direction: dir,
            color,
            intensity,
            unit: LightUnit::Legacy,
            range: 60.0,
            inner_cone_deg: 60.0,
            outer_cone_deg: 90.0,
            cast_shadows: true,
            enabled: true,
            size: [size[0].max(0.02), size[1].max(0.02)],
            up,
            spread_deg: 180.0,
            visible_to_camera,
        }
    }

    /// Physical circular disk softbox / beauty dish oriented from `position` toward `target`.
    #[allow(clippy::too_many_arguments)]
    pub fn disk_area(
        id: LightId,
        name: impl Into<String>,
        position: Vec3,
        target: Vec3,
        diameter: f32,
        color: [f32; 3],
        intensity: f32,
        visible_to_camera: bool,
    ) -> Self {
        let dir = (target - position).normalize_or(Vec3::NEG_Y);
        let up = if dir.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
        let d = diameter.max(0.02);
        Self {
            id,
            name: name.into(),
            kind: LightKind::DiskArea,
            position,
            direction: dir,
            color,
            intensity,
            unit: LightUnit::Legacy,
            range: 60.0,
            inner_cone_deg: 60.0,
            outer_cone_deg: 90.0,
            cast_shadows: true,
            enabled: true,
            size: [d, d],
            up,
            spread_deg: 180.0,
            visible_to_camera,
        }
    }

    /// Surface area in `m²` for `RectArea` / `DiskArea` lights.
    #[inline]
    pub fn emitter_area(&self) -> f32 {
        match self.kind {
            LightKind::RectArea => self.size[0].max(0.02) * self.size[1].max(0.02),
            LightKind::DiskArea => {
                let r = self.size[0].max(0.02) * 0.5;
                PI * r * r
            }
            _ => 1.0,
        }
    }

    /// Converts `(intensity, unit)` into the exact radiometric quantity expected by both the GPU
    /// (`pathtrace.wgsl`) and CPU (`cpu_pathtrace.rs`) path tracers:
    /// - `RectArea` / `DiskArea`: surface radiance `W / (sr · m²)`
    /// - `Point` / `Spot`: radiant intensity `W / sr`
    /// - `Directional`: irradiance `W / m²`
    #[inline]
    pub fn effective_radiometric_intensity(&self) -> f32 {
        let v = self.intensity.max(0.0);
        match self.unit {
            LightUnit::Legacy => v,
            LightUnit::Watts => match self.kind {
                LightKind::Directional => v,
                LightKind::Point | LightKind::Spot => v / (4.0 * PI),
                LightKind::RectArea | LightKind::DiskArea => v / (PI * self.emitter_area()),
            },
            LightUnit::Candela => match self.kind {
                LightKind::RectArea | LightKind::DiskArea => v / (LUMENS_PER_WATT * self.emitter_area()),
                LightKind::Point | LightKind::Spot | LightKind::Directional => v / LUMENS_PER_WATT,
            },
            LightUnit::Lux => match self.kind {
                LightKind::RectArea | LightKind::DiskArea => v / (LUMENS_PER_WATT * PI),
                LightKind::Directional | LightKind::Point | LightKind::Spot => v / LUMENS_PER_WATT,
            },
        }
    }

    /// Converts punctual lights (`Directional` / `Point` / `Spot`) into Khronos glTF 2.0
    /// `KHR_lights_punctual` units (`Candela` for Point/Spot, `Lux` for Directional) while
    /// keeping `Legacy` scenes backward-compatible.
    #[inline]
    pub fn to_khr_punctual_intensity(&self) -> f32 {
        let v = self.intensity.max(0.0);
        match self.unit {
            LightUnit::Legacy => v,
            LightUnit::Watts => match self.kind {
                LightKind::Directional => v * LUMENS_PER_WATT,
                LightKind::Point | LightKind::Spot => v * (LUMENS_PER_WATT / (4.0 * PI)),
                LightKind::RectArea | LightKind::DiskArea => v * (LUMENS_PER_WATT / PI),
            },
            LightUnit::Candela | LightUnit::Lux => v,
        }
    }
}

/// Atmospheric / World Sky model used by the Cinema GPU Path Tracer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SkyModel {
    #[default]
    StudioGradient,
    /// Physically-based Nishita Rayleigh + Mie atmospheric scattering (golden hour / daylight).
    NishitaPhysical,
    /// Clean studio softbox overhead + subtle architectural gradient dome.
    StudioSoftboxDome,
    /// Moody night city horizon glow for neon / cyberpunk scenes.
    NightCityGlow,
    /// Pure black controlled studio (only explicit physical area lights illuminate the scene).
    BlackStudio,
}

/// Cinema Color Management / Display Tone Mapper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToneMapper {
    /// Blender 4.x / 5.x AgX with Punchy filmic look (gold standard for photorealism).
    #[default]
    AgxPunchy,
    /// Blender AgX Base (neutral wide-gamut highlight rolloff).
    AgxBase,
    /// ACES Filmic curve.
    AcesFilmic,
    /// Minimal neutral Reinhard-like curve.
    Neutral,
}

fn default_sun_elev() -> f32 { 32.0 }
fn default_sun_azim() -> f32 { 38.0 }
fn default_turbidity() -> f32 { 2.4 }
fn default_ozone() -> f32 { 1.0 }
fn default_fog_falloff() -> f32 { 0.18 }
fn default_fog_g() -> f32 { 0.62 }
fn default_fog_albedo() -> [f32; 3] { [0.88, 0.90, 0.95] }
fn default_bloom_int() -> f32 { 0.05 }
fn default_bloom_thresh() -> f32 { 1.35 }
fn default_vignette() -> f32 { 0.10 }
fn default_ca() -> f32 { 0.0005 }
fn default_bokeh_blades() -> u32 { 6 }

/// Procedural studio / Nishita physical sky, volumetric fog, HDRI & Cinema Optics settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentSettings {
    pub sky_zenith: [f32; 3],
    pub sky_horizon: [f32; 3],
    pub ground_color: [f32; 3],
    pub sun_direction: Vec3,
    pub sun_color: [f32; 3],
    pub ambient_intensity: f32,
    pub exposure: f32,
    pub show_grid: bool,
    #[serde(default)]
    pub sky_model: SkyModel,
    #[serde(default = "default_sun_elev")]
    pub sun_elevation_deg: f32,
    #[serde(default = "default_sun_azim")]
    pub sun_azimuth_deg: f32,
    #[serde(default = "default_turbidity")]
    pub turbidity: f32,
    #[serde(default = "default_ozone")]
    pub ozone: f32,
    #[serde(default)]
    pub hdri_path: Option<String>,
    /// Horizontal Y-axis yaw rotation of the HDRI environment map in radians (`0.0` default).
    #[serde(default)]
    pub background_rotation: f32,
    /// Volumetric fog density (`0.0` off, `0.015..0.08` atmospheric God Rays / neon mist).
    #[serde(default)]
    pub fog_density: f32,
    #[serde(default = "default_fog_falloff")]
    pub fog_height_falloff: f32,
    #[serde(default = "default_fog_g")]
    pub fog_anisotropy: f32,
    #[serde(default = "default_fog_albedo")]
    pub fog_albedo: [f32; 3],
    #[serde(default)]
    pub tone_mapper: ToneMapper,
    #[serde(default = "default_bloom_int")]
    pub bloom_intensity: f32,
    #[serde(default = "default_bloom_thresh")]
    pub bloom_threshold: f32,
    #[serde(default = "default_vignette")]
    pub vignette: f32,
    #[serde(default = "default_ca")]
    pub chromatic_aberration: f32,
    #[serde(default)]
    pub film_grain: f32,
    #[serde(default = "default_bokeh_blades")]
    pub bokeh_blades: u32,
    /// Cinema shutter angle (`0.0` off, `0.5` = 180° motion blur).
    #[serde(default)]
    pub shutter_angle: f32,
}

impl Default for EnvironmentSettings {
    fn default() -> Self {
        Self {
            sky_zenith: [0.04, 0.08, 0.18],
            sky_horizon: [0.22, 0.30, 0.44],
            ground_color: [0.05, 0.06, 0.08],
            sun_direction: Vec3::new(-0.55, -0.78, -0.30).normalize(),
            sun_color: [1.0, 0.96, 0.88],
            ambient_intensity: 0.58,
            exposure: 1.15,
            show_grid: true,
            sky_model: SkyModel::StudioGradient,
            sun_elevation_deg: default_sun_elev(),
            sun_azimuth_deg: default_sun_azim(),
            turbidity: default_turbidity(),
            ozone: default_ozone(),
            hdri_path: None,
            background_rotation: 0.0,
            fog_density: 0.0,
            fog_height_falloff: default_fog_falloff(),
            fog_anisotropy: default_fog_g(),
            fog_albedo: default_fog_albedo(),
            tone_mapper: ToneMapper::AgxPunchy,
            bloom_intensity: default_bloom_int(),
            bloom_threshold: default_bloom_thresh(),
            vignette: default_vignette(),
            chromatic_aberration: default_ca(),
            film_grain: 0.0,
            bokeh_blades: default_bokeh_blades(),
            shutter_angle: 0.0,
        }
    }
}

/// Hardened pure-Rust Radiance `.hdr` (RGBE, RLE & uncompressed) equirectangular panorama decoder.
/// Shared across `bary-render` (GPU path tracer + PBR viewport) and `bary-io` (`bary-lite` CPU path tracer)
/// with dimension caps (`<= 16384x8192`) and strict bounds checks against truncated/malformed inputs.
#[inline(never)]
pub fn decode_radiance_hdr(data: &[u8]) -> Result<(u32, u32, Vec<[f32; 4]>), &'static str> {
    let mut pos = 0usize;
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
    let res_end = data[pos..]
        .iter()
        .position(|&b| b == b'\n')
        .map(|p| pos + p)
        .unwrap_or(data.len());
    let res_line = std::str::from_utf8(&data[pos..res_end]).unwrap_or("").trim();
    pos = (res_end + 1).min(data.len());
    let mut parts = res_line.split_whitespace();
    let (_y_tag, h_s, _x_tag, w_s) = (
        parts.next().ok_or("invalid HDR resolution header")?,
        parts.next().ok_or("invalid HDR resolution header")?,
        parts.next().ok_or("invalid HDR resolution header")?,
        parts.next().ok_or("invalid HDR resolution header")?,
    );
    let h: usize = h_s.parse().map_err(|_| "bad HDR height")?;
    let w: usize = w_s.parse().map_err(|_| "bad HDR width")?;
    if w == 0 || h == 0 || w > 16_384 || h > 8_192 || w.saturating_mul(h) > 67_108_864 {
        return Err("HDR dimensions out of supported range");
    }
    let mut out = vec![[0.0f32; 4]; w * h];
    let mut scanline = vec![[0u8; 4]; w];

    for y in 0..h {
        if pos + 4 > data.len() {
            break;
        }
        if data[pos] == 2 && data[pos + 1] == 2 && (data[pos + 2] & 0x80) == 0 {
            let sw = ((data[pos + 2] as usize) << 8) | (data[pos + 3] as usize);
            if sw != w {
                return Err("HDR scanline width mismatch");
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
                        pos = (pos + 1).min(data.len());
                        for _ in 0..count {
                            if x < w {
                                scanline[x][ch] = val;
                                x += 1;
                            }
                        }
                    } else {
                        let count = code as usize;
                        for _ in 0..count {
                            if x >= w || pos >= data.len() {
                                break;
                            }
                            scanline[x][ch] = data[pos];
                            pos += 1;
                            x += 1;
                        }
                    }
                }
            }
        } else {
            for pixel in scanline.iter_mut().take(w) {
                if pos + 4 <= data.len() {
                    *pixel = [data[pos], data[pos + 1], data[pos + 2], data[pos + 3]];
                    pos += 4;
                } else {
                    *pixel = [0, 0, 0, 0];
                }
            }
        }
        for x in 0..w {
            let [r, g, b, e] = scanline[x];
            out[y * w + x] = if e == 0 {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                let f = 2.0f32.powi((e as i32) - 128 - 8);
                [(r as f32 + 0.5) * f, (g as f32 + 0.5) * f, (b as f32 + 0.5) * f, 1.0]
            };
        }
    }
    Ok((w as u32, h as u32, out))
}

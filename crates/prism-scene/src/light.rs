use crate::ids::LightId;
use prism_math::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightKind {
    Directional,
    Point,
    Spot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Light {
    pub id: LightId,
    pub name: String,
    pub kind: LightKind,
    pub position: Vec3,
    /// Normalized world-space direction the light shines toward (for Directional / Spot).
    pub direction: Vec3,
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub inner_cone_deg: f32,
    pub outer_cone_deg: f32,
    pub cast_shadows: bool,
    pub enabled: bool,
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
            range: 100.0,
            inner_cone_deg: 25.0,
            outer_cone_deg: 40.0,
            cast_shadows: true,
            enabled: true,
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
            range,
            inner_cone_deg: 30.0,
            outer_cone_deg: 45.0,
            cast_shadows: false,
            enabled: true,
        }
    }
}

/// Procedural studio / physical sky lighting settings.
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
        }
    }
}

//! Keyframe Animation System (`AnimationClip`, `AnimationTrack`, `Keyframe`)
//! supporting Step, Linear, and smooth Cubic Bezier / Hermite interpolation across
//! Entity Transforms, Materials, Lights, Cameras, and Skeletal Bone Poses.

use crate::ids::{CameraId, EntityId, LightId, MaterialId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterpolationMode {
    Step,
    Linear,
    #[default]
    CubicBezier,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrackTarget {
    EntityTranslation { entity_id: EntityId },
    EntityRotationEuler { entity_id: EntityId },
    EntityScale { entity_id: EntityId },
    MaterialBaseColor { material_id: MaterialId },
    MaterialEmissiveStrength { material_id: MaterialId },
    LightIntensity { light_id: LightId },
    CameraPosition { camera_id: CameraId },
    CameraTarget { camera_id: CameraId },
    BoneRotationEuler { entity_id: EntityId, bone_index: usize },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Keyframe {
    pub time: f32,
    /// Up to 4 scalar channels (e.g. `[x, y, z, 0]` or `[intensity, 0, 0, 0]`).
    pub value: [f32; 4],
    #[serde(default)]
    pub interpolation: InterpolationMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationTrack {
    pub target: TrackTarget,
    pub keyframes: Vec<Keyframe>,
}

impl AnimationTrack {
    pub fn insert_keyframe(&mut self, kf: Keyframe) {
        if let Some(existing) = self
            .keyframes
            .iter_mut()
            .find(|k| (k.time - kf.time).abs() < 1e-4)
        {
            *existing = kf;
        } else {
            let pos = self.keyframes.partition_point(|k| k.time < kf.time);
            self.keyframes.insert(pos, kf);
        }
    }

    /// Evaluate the track cleanly at `time` seconds.
    pub fn sample(&self, time: f32) -> Option<[f32; 4]> {
        if self.keyframes.is_empty() {
            return None;
        }
        if time <= self.keyframes[0].time || self.keyframes.len() == 1 {
            return Some(self.keyframes[0].value);
        }
        let last = self.keyframes.last().unwrap();
        if time >= last.time {
            return Some(last.value);
        }

        // Find enclosing keyframe pair
        let idx = self
            .keyframes
            .partition_point(|k| k.time <= time)
            .saturating_sub(1);
        let k0 = &self.keyframes[idx];
        let k1 = &self.keyframes[(idx + 1).min(self.keyframes.len() - 1)];
        let span = (k1.time - k0.time).max(1e-6);
        let u = ((time - k0.time) / span).clamp(0.0, 1.0);

        let t = match k0.interpolation {
            InterpolationMode::Step => 0.0,
            InterpolationMode::Linear => u,
            // Smooth cubic Hermite ease-in-out (C1 continuous tangent = 0 at keyframes)
            InterpolationMode::CubicBezier => u * u * (3.0 - 2.0 * u),
        };

        let mut out = [0.0f32; 4];
        for (c, slot) in out.iter_mut().enumerate() {
            *slot = k0.value[c] + (k1.value[c] - k0.value[c]) * t;
        }
        Some(out)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationState {
    pub fps: f32,
    pub duration: f32,
    pub current_time: f32,
    pub looping: bool,
    pub tracks: Vec<AnimationTrack>,
}

impl Default for AnimationState {
    fn default() -> Self {
        Self {
            fps: 30.0,
            duration: 5.0,
            current_time: 0.0,
            looping: true,
            tracks: Vec::new(),
        }
    }
}

impl AnimationState {
    pub fn add_keyframe(&mut self, target: TrackTarget, kf: Keyframe) {
        if kf.time > self.duration {
            self.duration = kf.time;
        }
        if let Some(track) = self.tracks.iter_mut().find(|t| t.target == target) {
            track.insert_keyframe(kf);
        } else {
            self.tracks.push(AnimationTrack {
                target,
                keyframes: vec![kf],
            });
        }
    }

    pub fn keyframe_times(&self) -> Vec<f32> {
        let mut times: Vec<f32> = self
            .tracks
            .iter()
            .flat_map(|t| t.keyframes.iter().map(|k| k.time))
            .collect();
        for i in 1..times.len() {
            let mut j = i;
            while j > 0 && times[j - 1] > times[j] {
                times.swap(j - 1, j);
                j -= 1;
            }
        }
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        times
    }
}

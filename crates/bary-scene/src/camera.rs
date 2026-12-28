use crate::ids::CameraId;
use bary_math::{Aabb, Mat4, Ray, Vec2, Vec3, look_at_rh, orthographic_rh, perspective_rh, screen_uv_to_ray};
use serde::{Deserialize, Serialize};

/// Orbit/perspective or CAD orthographic camera used by viewport, path tracer, and MCP renders.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Camera {
    pub id: CameraId,
    pub name: String,
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y_deg: f32,
    pub near: f32,
    pub far: f32,
    /// Horizontal optical lens shift in fractions of the larger sensor dimension (Blender `shift_x`).
    #[serde(default)]
    pub shift_x: f32,
    /// Vertical optical lens shift in fractions of the larger sensor dimension (Blender `shift_y`).
    #[serde(default)]
    pub shift_y: f32,
    /// Orthographic vertical half-height in meters (`0.0` = perspective, `> 0.0` = orthographic).
    #[serde(default)]
    pub ortho_half_height: f32,
}

impl Camera {
    pub fn default_perspective(id: CameraId) -> Self {
        Self {
            id,
            name: "MainCamera".into(),
            position: Vec3::new(6.0, 4.5, 7.5),
            target: Vec3::new(0.0, 0.8, 0.0),
            up: Vec3::Y,
            fov_y_deg: 45.0,
            near: 0.005,
            far: 500.0,
            shift_x: 0.0,
            shift_y: 0.0,
            ortho_half_height: 0.0,
        }
    }

    /// Returns `true` when this camera uses CAD/architectural orthographic projection.
    #[inline]
    pub fn is_orthographic(&self) -> bool {
        self.ortho_half_height.is_finite() && self.ortho_half_height > 1e-4
    }

    #[inline(never)]
    pub fn view_matrix(&self) -> Mat4 {
        let forward = (self.target - self.position).normalize_or(Vec3::NEG_Z);
        let up = if forward.dot(self.up.normalize_or(Vec3::Y)).abs() > 0.995 {
            Vec3::Z
        } else {
            self.up.normalize_or(Vec3::Y)
        };
        look_at_rh(self.position, self.target, up)
    }

    #[inline(never)]
    pub fn proj_matrix(&self, aspect: f32) -> Mat4 {
        let a = aspect.max(1e-3);
        let near = self.near.max(1e-4);
        let far = self.far.max(near + 1.0);
        let (sx, sy) = if a >= 1.0 {
            (2.0 * self.shift_x, 2.0 * self.shift_y * a)
        } else {
            (2.0 * self.shift_x / a, 2.0 * self.shift_y)
        };
        if self.is_orthographic() {
            let hh = self.ortho_half_height;
            let hw = hh * a;
            let mut p = orthographic_rh(-hw, hw, -hh, hh, near, far);
            p.w_axis.x -= sx;
            p.w_axis.y -= sy;
            return p;
        }
        let mut p = perspective_rh(self.fov_y_deg.clamp(5.0, 140.0).to_radians(), a, near, far);
        if self.shift_x.abs() > 1e-6 || self.shift_y.abs() > 1e-6 {
            p.z_axis.x += sx;
            p.z_axis.y += sy;
        }
        p
    }

    #[inline]
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.proj_matrix(aspect) * self.view_matrix()
    }

    #[inline]
    pub fn ray_from_uv(&self, uv: Vec2, aspect: f32) -> Ray {
        screen_uv_to_ray(uv, self.view_proj(aspect).inverse())
    }

    /// Orbit camera around `target` by `(delta_yaw_rad, delta_pitch_rad)`.
    pub fn orbit(&mut self, delta_yaw: f32, delta_pitch: f32) {
        let offset = self.position - self.target;
        let radius = offset.length().max(0.1);
        let mut yaw = offset.z.atan2(offset.x) + delta_yaw;
        let mut pitch = (offset.y / radius).clamp(-0.999, 0.999).asin() + delta_pitch;
        pitch = pitch.clamp(-1.52, 1.52);
        if !yaw.is_finite() {
            yaw = 0.0;
        }
        self.position = self.target
            + Vec3::new(
                radius * pitch.cos() * yaw.cos(),
                radius * pitch.sin(),
                radius * pitch.cos() * yaw.sin(),
            );
    }

    /// Pan camera and target in screen right/up plane scaled by distance.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let offset = self.position - self.target;
        let dist = offset.length().max(0.2);
        let forward = (-offset).normalize_or(Vec3::NEG_Z);
        let right = forward.cross(self.up).normalize_or(Vec3::X);
        let cam_up = right.cross(forward).normalize_or(Vec3::Y);
        let delta = (-right * dx + cam_up * dy) * dist * 0.002;
        self.position += delta;
        self.target += delta;
    }

    /// Zoom along view ray smoothly.
    pub fn zoom(&mut self, factor: f32) {
        let offset = self.position - self.target;
        let dist = (offset.length() * factor).clamp(0.15, 300.0);
        self.position = self.target + offset.normalize_or(Vec3::Z) * dist;
    }

    /// Frame an AABB cleanly from a given unit direction offset (`view_dir` points from target toward camera).
    pub fn frame_aabb(&mut self, aabb: Aabb, view_dir: Vec3, padding: f32) {
        if !aabb.is_valid() {
            return;
        }
        let center = aabb.center();
        let radius = aabb.half_extents().length().max(0.5);
        let half_fov = (self.fov_y_deg * 0.5).to_radians().max(0.1);
        let dist = (radius / half_fov.sin()) * padding.max(1.05);
        let dir = view_dir.normalize_or(Vec3::new(0.6, 0.45, 0.7).normalize());
        self.target = center;
        self.position = center + dir * dist;
    }
}

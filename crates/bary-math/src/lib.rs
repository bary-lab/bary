//! Core SIMD-accelerated 3D math primitives for Bary Studio.
//!
//! Wraps `glam` types with DCC-friendly `Transform`, `Aabb`, `Ray`, `Plane`,
//! `Frustum`, and exact spatial intersection routines.

pub use glam::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Right-handed Y-up local/world TRS transform with deterministic Euler helpers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[inline]
fn norm_quat(q: Quat) -> Quat {
    if q.is_finite() && q.length_squared() > 1e-12 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    #[inline]
    pub fn from_translation(translation: Vec3) -> Self {
        Self {
            translation,
            ..Self::IDENTITY
        }
    }

    #[inline]
    pub fn from_trs(translation: Vec3, rotation: Quat, scale: Vec3) -> Self {
        Self {
            translation,
            rotation: norm_quat(rotation),
            scale,
        }
    }

    /// Construct from XYZ Euler angles in degrees (matching standard DCC UI).
    #[inline]
    pub fn from_euler_deg(translation: Vec3, euler_deg: Vec3, scale: Vec3) -> Self {
        let rad = euler_deg * std::f32::consts::PI / 180.0;
        let rotation = Quat::from_euler(EulerRot::XYZ, rad.x, rad.y, rad.z);
        Self {
            translation,
            rotation,
            scale,
        }
    }

    /// Extract XYZ Euler angles in degrees for UI / MCP display.
    #[inline]
    pub fn euler_deg(&self) -> Vec3 {
        let (x, y, z) = self.rotation.to_euler(EulerRot::XYZ);
        Vec3::new(x, y, z) * (180.0 / std::f32::consts::PI)
    }

    /// Set rotation from XYZ Euler angles in degrees.
    #[inline]
    pub fn set_euler_deg(&mut self, euler_deg: Vec3) {
        let rad = euler_deg * std::f32::consts::PI / 180.0;
        self.rotation = Quat::from_euler(EulerRot::XYZ, rad.x, rad.y, rad.z);
    }

    #[inline]
    pub fn to_mat4(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            self.scale,
            norm_quat(self.rotation),
            self.translation,
        )
    }

    /// Decompose a rigid/affine TRS matrix. Falls back gracefully if degenerate.
    #[inline]
    pub fn from_mat4(mat: Mat4) -> Self {
        let (scale, rotation, translation) = mat.to_scale_rotation_translation();
        Self {
            translation,
            rotation: norm_quat(rotation),
            scale,
        }
    }

    /// Compose `parent * self` cleanly.
    #[inline]
    pub fn mul_transform(&self, child: &Transform) -> Transform {
        Transform::from_mat4(self.to_mat4() * child.to_mat4())
    }

    /// Transform a 3D point from local space into parent/world space.
    #[inline]
    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        self.translation + self.rotation * (self.scale * p)
    }

    /// Returns true if translation, scale, and rotation are all finite and rotation is non-zero.
    #[inline]
    pub fn is_finite(&self) -> bool {
        self.translation.is_finite()
            && self.scale.is_finite()
            && self.rotation.is_finite()
            && self.rotation.length_squared() > 1e-12
    }

    /// Returns true if scale has a negative determinant (inverted winding / handedness).
    #[inline]
    pub fn has_negative_scale(&self) -> bool {
        self.scale.x * self.scale.y * self.scale.z < 0.0
    }

    /// Returns true if any scale component is non-finite or nearly zero (`|s| < 1e-6`).
    #[inline]
    pub fn has_degenerate_scale(&self) -> bool {
        !self.scale.is_finite()
            || self.scale.x.abs() < 1e-6
            || self.scale.y.abs() < 1e-6
            || self.scale.z.abs() < 1e-6
    }

    /// Validate that translation, rotation, and scale contain no NaN/Inf and quaternion is non-zero.
    pub fn validate(&self) -> Result<(), String> {
        if !self.translation.is_finite() {
            return Err(format!("non-finite translation {:?}", self.translation.to_array()));
        }
        if !self.rotation.is_finite() || self.rotation.length_squared() <= 1e-12 {
            return Err(format!("non-finite or zero-length rotation quaternion {:?}", self.rotation.to_array()));
        }
        if !self.scale.is_finite() {
            return Err(format!("non-finite scale {:?}", self.scale.to_array()));
        }
        Ok(())
    }

    /// Return a clean finite transform, replacing NaN/Inf values and zero-length quaternions
    /// with safe defaults while preserving valid components.
    pub fn sanitized(&self) -> Self {
        let translation = Vec3::new(
            if self.translation.x.is_finite() { self.translation.x } else { 0.0 },
            if self.translation.y.is_finite() { self.translation.y } else { 0.0 },
            if self.translation.z.is_finite() { self.translation.z } else { 0.0 },
        );
        let rotation = norm_quat(self.rotation);
        let fix_s = |v: f32| {
            if !v.is_finite() || v.abs() < 1e-5 {
                1.0
            } else {
                v
            }
        };
        let scale = Vec3::new(fix_s(self.scale.x), fix_s(self.scale.y), fix_s(self.scale.z));
        Self {
            translation,
            rotation,
            scale,
        }
    }

    /// Look from `self.translation` toward `target` with `up` hint (-Z forward).
    pub fn looking_at(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let forward = (target - eye).normalize_or(Vec3::NEG_Z);
        let up_dir = if forward.dot(up.normalize_or(Vec3::Y)).abs() > 0.999 {
            Vec3::X
        } else {
            up.normalize_or(Vec3::Y)
        };
        let right = forward.cross(up_dir).normalize_or(Vec3::X);
        let true_up = right.cross(forward).normalize_or(Vec3::Y);
        let rot_mat = Mat3::from_cols(right, true_up, -forward);
        Self {
            translation: eye,
            rotation: norm_quat(Quat::from_mat3(&rot_mat)),
            scale: Vec3::ONE,
        }
    }
}

/// Axis-Aligned Bounding Box in 3D space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Default for Aabb {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Aabb {
    pub const EMPTY: Self = Self {
        min: Vec3::splat(f32::INFINITY),
        max: Vec3::splat(f32::NEG_INFINITY),
    };

    #[inline]
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    #[inline]
    pub fn from_point(p: Vec3) -> Self {
        Self { min: p, max: p }
    }

    #[inline]
    pub fn from_points(points: impl IntoIterator<Item = Vec3>) -> Self {
        let mut aabb = Self::EMPTY;
        for p in points {
            aabb.expand_point(p);
        }
        aabb
    }

    #[inline]
    pub fn is_valid(&self) -> bool {
        self.min.x <= self.max.x && self.min.y <= self.max.y && self.min.z <= self.max.z
    }

    #[inline]
    pub fn expand_point(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }

    #[inline]
    pub fn expand_aabb(&mut self, other: Aabb) {
        if other.is_valid() {
            self.min = self.min.min(other.min);
            self.max = self.max.max(other.max);
        }
    }

    #[inline]
    pub fn union(&self, other: Aabb) -> Aabb {
        let mut res = *self;
        res.expand_aabb(other);
        res
    }

    #[inline]
    pub fn center(&self) -> Vec3 {
        if self.is_valid() {
            (self.min + self.max) * 0.5
        } else {
            Vec3::ZERO
        }
    }

    #[inline]
    pub fn size(&self) -> Vec3 {
        if self.is_valid() {
            (self.max - self.min).max(Vec3::ZERO)
        } else {
            Vec3::ZERO
        }
    }

    #[inline]
    pub fn half_extents(&self) -> Vec3 {
        self.size() * 0.5
    }

    #[inline]
    pub fn surface_area(&self) -> f32 {
        if !self.is_valid() {
            return 0.0;
        }
        let s = self.size();
        2.0 * (s.x * s.y + s.y * s.z + s.z * s.x)
    }

    #[inline]
    pub fn volume(&self) -> f32 {
        if !self.is_valid() {
            return 0.0;
        }
        let s = self.size();
        s.x * s.y * s.z
    }

    /// Transform this local AABB by an affine matrix using Arvo's tight box transform.
    pub fn transformed(&self, mat: Mat4) -> Aabb {
        if !self.is_valid() {
            return Self::EMPTY;
        }
        let corners = [
            Vec3::new(self.min.x, self.min.y, self.min.z),
            Vec3::new(self.max.x, self.min.y, self.min.z),
            Vec3::new(self.min.x, self.max.y, self.min.z),
            Vec3::new(self.max.x, self.max.y, self.min.z),
            Vec3::new(self.min.x, self.min.y, self.max.z),
            Vec3::new(self.max.x, self.min.y, self.max.z),
            Vec3::new(self.min.x, self.max.y, self.max.z),
            Vec3::new(self.max.x, self.max.y, self.max.z),
        ];
        let mut out = Self::EMPTY;
        for c in corners {
            out.expand_point(mat.transform_point3(c));
        }
        out
    }

    /// Check strict overlap beyond `epsilon` margin (positive overlap volume).
    #[inline]
    pub fn overlaps(&self, other: &Aabb, epsilon: f32) -> bool {
        if !self.is_valid() || !other.is_valid() {
            return false;
        }
        (self.min.x + epsilon) < other.max.x
            && (self.max.x - epsilon) > other.min.x
            && (self.min.y + epsilon) < other.max.y
            && (self.max.y - epsilon) > other.min.y
            && (self.min.z + epsilon) < other.max.z
            && (self.max.z - epsilon) > other.min.z
    }

    /// Intersection box if overlapping, else `None`.
    pub fn intersection(&self, other: &Aabb) -> Option<Aabb> {
        if !self.is_valid() || !other.is_valid() {
            return None;
        }
        let min = self.min.max(other.min);
        let max = self.max.min(other.max);
        let box_i = Aabb { min, max };
        if box_i.is_valid() { Some(box_i) } else { None }
    }

    /// Minimum Euclidean distance between two AABBs (0.0 if touching or overlapping).
    #[inline]
    pub fn distance_to_aabb(&self, other: &Aabb) -> f32 {
        let dx = (other.min.x - self.max.x)
            .max(self.min.x - other.max.x)
            .max(0.0);
        let dy = (other.min.y - self.max.y)
            .max(self.min.y - other.max.y)
            .max(0.0);
        let dz = (other.min.z - self.max.z)
            .max(self.min.z - other.max.z)
            .max(0.0);
        Vec3::new(dx, dy, dz).length()
    }

    /// Minimum distance from a point to the AABB.
    #[inline]
    pub fn distance_to_point(&self, p: Vec3) -> f32 {
        let clamped = p.clamp(self.min, self.max);
        p.distance(clamped)
    }
}

/// 3D Ray for picking, spatial queries, and path tracing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    #[inline]
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: direction.normalize_or(Vec3::NEG_Z),
        }
    }

    #[inline]
    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.direction * t
    }

    /// Slab method ray-AABB intersection. Returns `Some((t_near, t_far))` if hit in `[t_min, t_max]`.
    #[inline]
    pub fn intersect_aabb(&self, aabb: &Aabb, t_min: f32, t_max: f32) -> Option<(f32, f32)> {
        if !aabb.is_valid() {
            return None;
        }
        let inv_dir = Vec3::new(
            1.0 / self.direction.x,
            1.0 / self.direction.y,
            1.0 / self.direction.z,
        );
        let t0 = (aabb.min - self.origin) * inv_dir;
        let t1 = (aabb.max - self.origin) * inv_dir;
        let tmin_v = t0.min(t1);
        let tmax_v = t0.max(t1);

        let near = tmin_v.x.max(tmin_v.y).max(tmin_v.z).max(t_min);
        let far = tmax_v.x.min(tmax_v.y).min(tmax_v.z).min(t_max);
        if far >= near {
            Some((near, far))
        } else {
            None
        }
    }

    /// Möller–Trumbore ray-triangle intersection.
    /// Returns `Some((t, u, v))` where barycentrics are `(1-u-v, u, v)`.
    #[inline]
    pub fn intersect_triangle(
        &self,
        v0: Vec3,
        v1: Vec3,
        v2: Vec3,
        t_min: f32,
        t_max: f32,
    ) -> Option<(f32, f32, f32)> {
        const EPS: f32 = 1e-7;
        let e1 = v1 - v0;
        let e2 = v2 - v0;
        let h = self.direction.cross(e2);
        let a = e1.dot(h);
        if a.abs() < EPS {
            return None;
        }
        let f = 1.0 / a;
        let s = self.origin - v0;
        let u = f * s.dot(h);
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = s.cross(e1);
        let v = f * self.direction.dot(q);
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let t = f * e2.dot(q);
        if t >= t_min && t <= t_max {
            Some((t, u, v))
        } else {
            None
        }
    }

    /// Intersect ray with an infinite plane defined by `plane_point` and unit `plane_normal`.
    #[inline]
    pub fn intersect_plane(&self, plane_point: Vec3, plane_normal: Vec3) -> Option<f32> {
        let denom = self.direction.dot(plane_normal);
        if denom.abs() < 1e-6 {
            return None;
        }
        let t = (plane_point - self.origin).dot(plane_normal) / denom;
        if t >= 0.0 { Some(t) } else { None }
    }

    /// Transform ray by an inverse matrix (e.g. world-to-local) without re-normalizing t scale.
    pub fn transformed_by(&self, mat: Mat4) -> Ray {
        let origin = mat.transform_point3(self.origin);
        let direction = mat.transform_vector3(self.direction);
        Ray { origin, direction }
    }
}

/// Closest point on a 3D line (origin + dir * t) to another ray — used for 3D Gizmo axis dragging.
pub fn closest_t_on_axis(axis_origin: Vec3, axis_dir: Vec3, ray: &Ray) -> f32 {
    let u = axis_dir.normalize_or(Vec3::X);
    let v = ray.direction.normalize_or(Vec3::NEG_Z);
    let w0 = axis_origin - ray.origin;
    let a = u.dot(u);
    let b = u.dot(v);
    let c = v.dot(v);
    let d = u.dot(w0);
    let e = v.dot(w0);
    let denom = a * c - b * b;
    if denom.abs() < 1e-6 {
        return 0.0;
    }
    (b * e - c * d) / denom
}

/// Right-handed view matrix looking from `eye` toward `center` with `up`.
#[inline]
pub fn look_at_rh(eye: Vec3, center: Vec3, up: Vec3) -> Mat4 {
    let f = (center - eye).normalize_or(Vec3::NEG_Z);
    let s = f.cross(up.normalize_or(Vec3::Y)).normalize_or(Vec3::X);
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// Right-handed perspective projection mapping depth to `[0, 1]` (native wgpu / Metal / Vulkan NDC).
#[inline]
pub fn perspective_rh(fov_y_radians: f32, aspect_ratio: f32, z_near: f32, z_far: f32) -> Mat4 {
    let (sin_fov, cos_fov) = (0.5 * fov_y_radians).sin_cos();
    let h = cos_fov / sin_fov.max(1e-6);
    let w = h / aspect_ratio.max(1e-6);
    let r = z_far / (z_near - z_far);
    Mat4::from_cols(
        Vec4::new(w, 0.0, 0.0, 0.0),
        Vec4::new(0.0, h, 0.0, 0.0),
        Vec4::new(0.0, 0.0, r, -1.0),
        Vec4::new(0.0, 0.0, r * z_near, 0.0),
    )
}

/// Right-handed orthographic projection mapping depth to `[0, 1]` (native wgpu / Metal / Vulkan NDC).
#[inline]
pub fn orthographic_rh(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    let rcp_width = 1.0 / (right - left);
    let rcp_height = 1.0 / (top - bottom);
    let r = 1.0 / (near - far);
    Mat4::from_cols(
        Vec4::new(rcp_width + rcp_width, 0.0, 0.0, 0.0),
        Vec4::new(0.0, rcp_height + rcp_height, 0.0, 0.0),
        Vec4::new(0.0, 0.0, r, 0.0),
        Vec4::new(
            -(left + right) * rcp_width,
            -(top + bottom) * rcp_height,
            r * near,
            1.0,
        ),
    )
}

/// Compute screen-space NDC ray from a perspective view-projection inverse matrix.
/// `uv` is normalized `[0, 1]` with `(0, 0)` at top-left.
pub fn screen_uv_to_ray(uv: Vec2, inv_view_proj: Mat4) -> Ray {
    let ndc_x = uv.x * 2.0 - 1.0;
    let ndc_y = 1.0 - uv.y * 2.0;
    let near_clip = inv_view_proj * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    let far_clip = inv_view_proj * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
    let near_world = near_clip.truncate() / near_clip.w;
    let far_world = far_clip.truncate() / far_clip.w;
    Ray::new(near_world, far_world - near_world)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_trs_roundtrip() {
        let t = Transform::from_euler_deg(
            Vec3::new(1.5, -2.0, 3.25),
            Vec3::new(30.0, 45.0, -60.0),
            Vec3::new(2.0, 0.5, 1.25),
        );
        let m = t.to_mat4();
        let t2 = Transform::from_mat4(m);
        assert!((t.translation - t2.translation).length() < 1e-4);
        assert!((t.scale - t2.scale).length() < 1e-4);
        let p = Vec3::new(0.7, -1.2, 2.3);
        assert!((t.transform_point(p) - t2.transform_point(p)).length() < 1e-4);
    }

    #[test]
    fn aabb_transform_and_overlap() {
        let unit = Aabb::new(Vec3::splat(-0.5), Vec3::splat(0.5));
        let shifted = unit.transformed(Mat4::from_translation(Vec3::new(0.8, 0.0, 0.0)));
        assert!(unit.overlaps(&shifted, 1e-4));
        assert!((unit.distance_to_aabb(&shifted) - 0.0).abs() < 1e-5);

        let far = unit.transformed(Mat4::from_translation(Vec3::new(3.0, 0.0, 0.0)));
        assert!(!unit.overlaps(&far, 1e-4));
        assert!((unit.distance_to_aabb(&far) - 2.0).abs() < 1e-4);
    }

    #[test]
    fn ray_aabb_and_triangle_hits() {
        let ray = Ray::new(Vec3::new(0.25, 0.25, 5.0), Vec3::NEG_Z);
        let aabb = Aabb::new(Vec3::ZERO, Vec3::ONE);
        let (near, far) = ray.intersect_aabb(&aabb, 0.0, 100.0).expect("must hit aabb");
        assert!((near - 4.0).abs() < 1e-4);
        assert!((far - 5.0).abs() < 1e-4);

        let (t, u, v) = ray
            .intersect_triangle(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                0.0,
                100.0,
            )
            .expect("must hit triangle");
        assert!((t - 5.0).abs() < 1e-4);
        assert!((u - 0.25).abs() < 1e-4);
        assert!((v - 0.25).abs() < 1e-4);
    }

    #[test]
    fn screen_uv_to_ray_points_forward() {
        let view = look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
        let proj = perspective_rh(60.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0);
        let ray = screen_uv_to_ray(Vec2::new(0.5, 0.5), (proj * view).inverse());
        assert!((ray.direction - Vec3::NEG_Z).length() < 1e-4);
    }

    #[test]
    fn transform_validate_and_sanitized_recover_nan_inf_zero_quat_and_degenerate_scale() {
        let bad = Transform {
            translation: Vec3::new(f32::NAN, f32::INFINITY, 1.0),
            rotation: Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            scale: Vec3::new(0.0, -f32::INFINITY, 2.0),
        };
        assert!(!bad.is_finite());
        assert!(bad.validate().is_err());

        let fixed = bad.sanitized();
        assert!(fixed.is_finite());
        assert!(fixed.validate().is_ok());
        assert!((fixed.rotation.length() - 1.0).abs() < 1e-5);
        assert!(fixed.scale.x.abs() > 0.0 && fixed.scale.y.abs() > 0.0);
    }

    #[test]
    fn aabb_intersection_volume_and_orthographic_projection_wgpu_ndc() {
        let a = Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 2.0, 2.0));
        let b = Aabb::new(Vec3::new(1.0, 1.0, 1.0), Vec3::new(3.0, 3.0, 3.0));
        let inter = a.intersection(&b).expect("must intersect");
        assert!((inter.volume() - 1.0).abs() < 1e-5);
        assert!(a.intersection(&Aabb::EMPTY).is_none());

        let ortho = orthographic_rh(-2.0, 2.0, -2.0, 2.0, 0.1, 100.0);
        let near_ndc = ortho * Vec4::new(0.0, 0.0, -0.1, 1.0);
        let far_ndc = ortho * Vec4::new(0.0, 0.0, -100.0, 1.0);
        assert!(near_ndc.z.abs() < 1e-4, "wgpu near plane maps to z=0");
        assert!((far_ndc.z - 1.0).abs() < 1e-4, "wgpu far plane maps to z=1");
    }
}

use crate::types::{GizmoAxis, GizmoMode, LineVertex};
use prism_math::{Aabb, Ray, Vec3};
use std::f32::consts::TAU;

/// Generates constant-screen-size 3D Transform Gizmo line segments & bounding-box wireframes.
pub fn build_gizmo_lines(
    origin: Vec3,
    camera_pos: Vec3,
    mode: GizmoMode,
    active_axis: Option<GizmoAxis>,
) -> Vec<LineVertex> {
    if mode == GizmoMode::None {
        return Vec::new();
    }
    let dist = origin.distance(camera_pos).max(0.5);
    let len = dist * 0.16;

    let mut verts = Vec::with_capacity(256);
    let axis_col = |axis: GizmoAxis| -> [f32; 4] {
        let highlight = active_axis == Some(axis);
        match (axis, highlight) {
            (GizmoAxis::X, true) => [1.0, 0.92, 0.35, 1.0],
            (GizmoAxis::Y, true) => [1.0, 0.92, 0.35, 1.0],
            (GizmoAxis::Z, true) => [1.0, 0.92, 0.35, 1.0],
            (GizmoAxis::X, false) => [0.95, 0.25, 0.28, 1.0],
            (GizmoAxis::Y, false) => [0.28, 0.88, 0.34, 1.0],
            (GizmoAxis::Z, false) => [0.25, 0.55, 0.98, 1.0],
        }
    };

    let push_seg = |verts: &mut Vec<LineVertex>, a: Vec3, b: Vec3, col: [f32; 4]| {
        verts.push(LineVertex {
            position: a.to_array(),
            color: col,
        });
        verts.push(LineVertex {
            position: b.to_array(),
            color: col,
        });
    };

    match mode {
        GizmoMode::Translate | GizmoMode::Scale => {
            let axes = [
                (GizmoAxis::X, Vec3::X, Vec3::Y, Vec3::Z),
                (GizmoAxis::Y, Vec3::Y, Vec3::X, Vec3::Z),
                (GizmoAxis::Z, Vec3::Z, Vec3::X, Vec3::Y),
            ];
            for (axis, dir, u, v) in axes {
                let col = axis_col(axis);
                let tip = origin + dir * len;
                push_seg(&mut verts, origin, tip, col);
                if mode == GizmoMode::Translate {
                    // Arrowhead cone lines
                    let base = origin + dir * (len * 0.82);
                    let r = len * 0.07;
                    for k in 0..6 {
                        let a = (k as f32 / 6.0) * TAU;
                        let p = base + (u * a.cos() + v * a.sin()) * r;
                        push_seg(&mut verts, tip, p, col);
                    }
                } else {
                    // Scale cube cap at tip
                    let r = len * 0.06;
                    let c = tip;
                    for sign in [-1.0f32, 1.0] {
                        push_seg(&mut verts, c - u * r + v * r * sign, c + u * r + v * r * sign, col);
                        push_seg(&mut verts, c - v * r + u * r * sign, c + v * r + u * r * sign, col);
                    }
                }
            }
        }
        GizmoMode::Rotate => {
            let rings = [
                (GizmoAxis::X, Vec3::Y, Vec3::Z),
                (GizmoAxis::Y, Vec3::X, Vec3::Z),
                (GizmoAxis::Z, Vec3::X, Vec3::Y),
            ];
            let segs = 40;
            for (axis, u, v) in rings {
                let col = axis_col(axis);
                for i in 0..segs {
                    let a0 = (i as f32 / segs as f32) * TAU;
                    let a1 = ((i + 1) as f32 / segs as f32) * TAU;
                    let p0 = origin + (u * a0.cos() + v * a0.sin()) * (len * 0.85);
                    let p1 = origin + (u * a1.cos() + v * a1.sin()) * (len * 0.85);
                    push_seg(&mut verts, p0, p1, col);
                }
            }
        }
        GizmoMode::None => {}
    }

    verts
}

/// Pick which Gizmo axis (if any) a cursor ray hits near `origin`.
pub fn pick_gizmo_axis(
    ray: &Ray,
    origin: Vec3,
    camera_pos: Vec3,
    mode: GizmoMode,
) -> Option<GizmoAxis> {
    if mode == GizmoMode::None {
        return None;
    }
    let dist = origin.distance(camera_pos).max(0.5);
    let len = dist * 0.16;
    let threshold = len * 0.16;

    let mut best: Option<(GizmoAxis, f32)> = None;
    let axes = [
        (GizmoAxis::X, Vec3::X),
        (GizmoAxis::Y, Vec3::Y),
        (GizmoAxis::Z, Vec3::Z),
    ];

    match mode {
        GizmoMode::Translate | GizmoMode::Scale => {
            for (axis, dir) in axes {
                let t_axis = prism_math::closest_t_on_axis(origin, dir, ray);
                if t_axis < 0.0 || t_axis > len * 1.1 {
                    continue;
                }
                let pt_on_axis = origin + dir * t_axis;
                let t_ray = (pt_on_axis - ray.origin).dot(ray.direction).max(0.0);
                let pt_on_ray = ray.at(t_ray);
                let d = pt_on_axis.distance(pt_on_ray);
                if d < threshold && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                    best = Some((axis, d));
                }
            }
        }
        GizmoMode::Rotate => {
            let radius = len * 0.85;
            for (axis, normal) in axes {
                if let Some(t) = ray.intersect_plane(origin, normal) {
                    let hit = ray.at(t);
                    let ring_err = (hit.distance(origin) - radius).abs();
                    if ring_err < threshold && best.map(|(_, bd)| ring_err < bd).unwrap_or(true) {
                        best = Some((axis, ring_err));
                    }
                }
            }
        }
        GizmoMode::None => {}
    }

    best.map(|(a, _)| a)
}

/// Wireframe AABB outline for selected entity feedback.
pub fn build_aabb_wireframe(aabb: Aabb, color: [f32; 4]) -> Vec<LineVertex> {
    if !aabb.is_valid() {
        return Vec::new();
    }
    let mn = aabb.min;
    let mx = aabb.max;
    let c = [
        Vec3::new(mn.x, mn.y, mn.z),
        Vec3::new(mx.x, mn.y, mn.z),
        Vec3::new(mx.x, mx.y, mn.z),
        Vec3::new(mn.x, mx.y, mn.z),
        Vec3::new(mn.x, mn.y, mx.z),
        Vec3::new(mx.x, mn.y, mx.z),
        Vec3::new(mx.x, mx.y, mx.z),
        Vec3::new(mn.x, mx.y, mx.z),
    ];
    let edges = [
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ];
    let mut out = Vec::with_capacity(24);
    for (a, b) in edges {
        out.push(LineVertex { position: c[a].to_array(), color });
        out.push(LineVertex { position: c[b].to_array(), color });
    }
    out
}

/// Build wireframe edges for a triangle mesh in world space (used by Wireframe mode & Edit Mode).
pub fn build_mesh_wireframe_lines(
    mesh: &prism_geo::TriMesh,
    world_mat: prism_math::Mat4,
    color: [f32; 4],
) -> Vec<LineVertex> {
    let mut out = Vec::with_capacity(mesh.indices.len() * 2);
    for tri in mesh.indices.chunks_exact(3) {
        let p0 = world_mat.transform_point3(mesh.vertices[tri[0] as usize].pos()).to_array();
        let p1 = world_mat.transform_point3(mesh.vertices[tri[1] as usize].pos()).to_array();
        let p2 = world_mat.transform_point3(mesh.vertices[tri[2] as usize].pos()).to_array();
        out.push(LineVertex { position: p0, color });
        out.push(LineVertex { position: p1, color });
        out.push(LineVertex { position: p1, color });
        out.push(LineVertex { position: p2, color });
        out.push(LineVertex { position: p2, color });
        out.push(LineVertex { position: p0, color });
    }
    out
}

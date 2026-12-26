//! Exact Triangle-vs-Triangle BVH Narrow-Phase Penetration & Raycast Grounding.
//!
//! Eliminates AABB false positives on concave geometry (arches, frames, through-holes,
//! bolts in flanges, nested bowls) while catching genuine interior triangle piercing and
//! full solid-in-solid containment in sub-millisecond time.

use crate::bvh::MeshBvh;
use crate::mesh::TriMesh;
use bary_math::{Aabb, Mat4, Ray, Vec3};

/// Result of a narrow-phase BVH-vs-BVH penetration test between two transformed meshes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MeshPenetrationResult {
    /// Number of strictly piercing triangle-triangle pairs found (capped at early-exit limit).
    pub intersecting_pairs: usize,
    /// True if a sample point of mesh A lies strictly inside closed mesh B.
    pub enclosed_a_in_b: bool,
    /// True if a sample point of mesh B lies strictly inside closed mesh A.
    pub enclosed_b_in_a: bool,
}

impl MeshPenetrationResult {
    #[inline]
    pub fn penetrates(&self) -> bool {
        self.intersecting_pairs > 0 || self.enclosed_a_in_b || self.enclosed_b_in_a
    }
}

/// Transform all 8 corners of `aabb` by `m` and return the tight bounding AABB.
#[inline]
pub fn transform_aabb(aabb: &Aabb, m: Mat4) -> Aabb {
    if !aabb.is_valid() {
        return Aabb::EMPTY;
    }
    let min = aabb.min;
    let max = aabb.max;
    let corners = [
        Vec3::new(min.x, min.y, min.z),
        Vec3::new(max.x, min.y, min.z),
        Vec3::new(min.x, max.y, min.z),
        Vec3::new(max.x, max.y, min.z),
        Vec3::new(min.x, min.y, max.z),
        Vec3::new(max.x, min.y, max.z),
        Vec3::new(min.x, max.y, max.z),
        Vec3::new(max.x, max.y, max.z),
    ];
    let mut out = Aabb::EMPTY;
    for c in corners {
        let p = m.transform_point3(c);
        if p.is_finite() {
            out.expand_point(p);
        }
    }
    out
}

/// Project the 2 edge crossings of triangle `(p0, p1, p2)` with signed distances `(d0, d1, d2)`
/// to the opposing plane onto the intersection line direction `axis`, returning `(t_min, t_max)`.
#[inline]
fn plane_crossing_interval(
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    d0: f32,
    d1: f32,
    d2: f32,
    axis: Vec3,
) -> Option<(f32, f32)> {
    // Identify the lone vertex on one side of the plane; the other two lie on the opposite side.
    let (v_lone, d_lone, v_a, d_a, v_b, d_b) = if (d0 > 0.0) != (d1 > 0.0) && (d0 > 0.0) != (d2 > 0.0) {
        (p0, d0, p1, d1, p2, d2)
    } else if (d1 > 0.0) != (d0 > 0.0) && (d1 > 0.0) != (d2 > 0.0) {
        (p1, d1, p0, d0, p2, d2)
    } else if (d2 > 0.0) != (d0 > 0.0) && (d2 > 0.0) != (d1 > 0.0) {
        (p2, d2, p0, d0, p1, d1)
    } else {
        return None;
    };

    let denom_a = d_lone - d_a;
    let denom_b = d_lone - d_b;
    if denom_a.abs() < 1e-10 || denom_b.abs() < 1e-10 {
        return None;
    }
    let q_a = v_lone + (v_a - v_lone) * (d_lone / denom_a);
    let q_b = v_lone + (v_b - v_lone) * (d_lone / denom_b);
    let ta = q_a.dot(axis);
    let tb = q_b.dot(axis);
    if ta <= tb { Some((ta, tb)) } else { Some((tb, ta)) }
}

/// Möller (1997) strict interior triangle-triangle piercing test.
///
/// Returns `true` ONLY when the two triangles genuinely pierce each other's interior by more
/// than `eps` — flush coplanar resting contacts (vase on plinth, gear flush on shaft, bolt head
/// seated on flange) cleanly return `false`.
pub fn triangles_strictly_intersect(
    a0: Vec3,
    a1: Vec3,
    a2: Vec3,
    b0: Vec3,
    b1: Vec3,
    b2: Vec3,
    eps: f32,
) -> bool {
    // 1. Fast shrunk-AABB reject
    let a_min = a0.min(a1).min(a2);
    let a_max = a0.max(a1).max(a2);
    let b_min = b0.min(b1).min(b2);
    let b_max = b0.max(b1).max(b2);
    if a_max.x - eps <= b_min.x
        || b_max.x - eps <= a_min.x
        || a_max.y - eps <= b_min.y
        || b_max.y - eps <= a_min.y
        || a_max.z - eps <= b_min.z
        || b_max.z - eps <= a_min.z
    {
        return false;
    }

    // 2. Plane of triangle B
    let nb = (b1 - b0).cross(b2 - b0);
    let nb_len = nb.length();
    if nb_len < 1e-9 {
        return false;
    }
    let nb_unit = nb / nb_len;
    let da0 = (a0 - b0).dot(nb_unit);
    let da1 = (a1 - b0).dot(nb_unit);
    let da2 = (a2 - b0).dot(nb_unit);
    // All vertices on one side (or within flush tolerance eps of plane) -> no strict piercing
    if (da0 >= -eps && da1 >= -eps && da2 >= -eps) || (da0 <= eps && da1 <= eps && da2 <= eps) {
        return false;
    }

    // 3. Plane of triangle A
    let na = (a1 - a0).cross(a2 - a0);
    let na_len = na.length();
    if na_len < 1e-9 {
        return false;
    }
    let na_unit = na / na_len;
    let db0 = (b0 - a0).dot(na_unit);
    let db1 = (b1 - a0).dot(na_unit);
    let db2 = (b2 - a0).dot(na_unit);
    if (db0 >= -eps && db1 >= -eps && db2 >= -eps) || (db0 <= eps && db1 <= eps && db2 <= eps) {
        return false;
    }

    // 4. Intersection line of the two planes
    let line_dir = na_unit.cross(nb_unit);
    let line_len = line_dir.length();
    if line_len < 1e-7 {
        return false;
    }
    let axis = line_dir / line_len;

    let Some((ta0, ta1)) = plane_crossing_interval(a0, a1, a2, da0, da1, da2, axis) else {
        return false;
    };
    let Some((tb0, tb1)) = plane_crossing_interval(b0, b1, b2, db0, db1, db2, axis) else {
        return false;
    };

    ta0.max(tb0) + eps < ta1.min(tb1)
}

/// Majority-vote 3-ray parity test for whether `point` (in `mesh`'s local space) lies strictly
/// inside a closed manifold `TriMesh` accelerated by `bvh`, rejecting points within `surface_eps`
/// of any surface face so flush resting contacts are never misclassified as solid penetration.
pub fn point_inside_closed_mesh_bvh(
    point: Vec3,
    mesh: &TriMesh,
    bvh: &MeshBvh,
    surface_eps: f32,
) -> bool {
    if bvh.is_empty() || !point.is_finite() {
        return false;
    }
    let root = bvh.root_aabb();
    let eps = surface_eps.max(1e-5);
    if !root.is_valid()
        || point.x <= root.min.x + eps
        || point.x >= root.max.x - eps
        || point.y <= root.min.y + eps
        || point.y >= root.max.y - eps
        || point.z <= root.min.z + eps
        || point.z >= root.max.z - eps
    {
        return false;
    }

    // Reject flush surface contacts: if any cardinal ray hits a face within `eps`, point is on surface
    for cardinal in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
        let probe = Ray::new(point, cardinal);
        if bvh.intersect_ray(mesh, &probe, 0.0, eps).is_some() {
            return false;
        }
    }

    let dirs = [
        Vec3::new(0.9461, 0.1417, 0.2912).normalize(),
        Vec3::new(0.2137, 0.9103, 0.3544).normalize(),
        Vec3::new(0.3219, 0.1943, 0.9266).normalize(),
    ];
    let mut odd_votes = 0u32;
    for dir in dirs {
        let mut hits = 0u32;
        let mut orig = point;
        for _ in 0..32 {
            let ray = Ray::new(orig, dir);
            let Some(hit) = bvh.intersect_ray(mesh, &ray, 1e-4, 1e5) else {
                break;
            };
            if hits == 0 && hit.t < eps {
                return false;
            }
            hits += 1;
            orig = hit.point + dir * 2e-4;
        }
        if hits % 2 == 1 {
            odd_votes += 1;
        }
    }
    odd_votes >= 2
}

/// Exact dual-tree BVH narrow-phase penetration test between two transformed `TriMesh`es.
///
/// Transforms A's nodes and candidate triangles into B's local space (`world_b^-1 * world_a`)
/// so local `MeshBvh`s can be reused directly across instanced entities with zero cloning.
#[allow(clippy::too_many_arguments)]
pub fn meshes_penetrate_bvh(
    mesh_a: &TriMesh,
    world_a: Mat4,
    bvh_a: &MeshBvh,
    closed_a: bool,
    mesh_b: &TriMesh,
    world_b: Mat4,
    bvh_b: &MeshBvh,
    closed_b: bool,
    eps: f32,
) -> MeshPenetrationResult {
    if bvh_a.is_empty() || bvh_b.is_empty() {
        return MeshPenetrationResult::default();
    }
    if world_b.determinant().abs() < 1e-10 || world_a.determinant().abs() < 1e-10 {
        return MeshPenetrationResult::default();
    }

    let inv_b = world_b.inverse();
    let a_to_b = inv_b * world_a;

    // Scale world-space tolerance into B's local coordinate units
    let b_scale = Vec3::new(
        world_b.x_axis.truncate().length(),
        world_b.y_axis.truncate().length(),
        world_b.z_axis.truncate().length(),
    )
    .max_element()
    .max(1e-4);
    let local_eps = (eps / b_scale).max(1e-5);

    let mut stack: Vec<(u32, u32)> = Vec::with_capacity(64);
    stack.push((0, 0));

    let mut intersecting_pairs = 0usize;
    let max_pairs = 16usize;
    let mut iters = 0usize;
    let max_iters = 200_000usize;

    while let Some((na_idx, nb_idx)) = stack.pop() {
        iters += 1;
        if iters > max_iters || intersecting_pairs >= max_pairs {
            break;
        }
        let Some(na) = bvh_a.nodes.get(na_idx as usize) else {
            continue;
        };
        let Some(nb) = bvh_b.nodes.get(nb_idx as usize) else {
            continue;
        };

        let aabb_a_in_b = transform_aabb(
            &Aabb::new(Vec3::from_array(na.aabb_min), Vec3::from_array(na.aabb_max)),
            a_to_b,
        );
        let aabb_b = Aabb::new(Vec3::from_array(nb.aabb_min), Vec3::from_array(nb.aabb_max));
        if !aabb_a_in_b.overlaps(&aabb_b, local_eps) {
            continue;
        }

        let a_leaf = na.tri_count > 0;
        let b_leaf = nb.tri_count > 0;
        if a_leaf && b_leaf {
            let a_start = na.left_or_first as usize;
            let a_end = a_start.saturating_add(na.tri_count as usize).min(bvh_a.tri_indices.len());
            let b_start = nb.left_or_first as usize;
            let b_end = b_start.saturating_add(nb.tri_count as usize).min(bvh_b.tri_indices.len());

            for &ta in &bvh_a.tri_indices[a_start..a_end] {
                let ba = ta as usize * 3;
                if ba + 2 >= mesh_a.indices.len() {
                    continue;
                }
                let (ia0, ia1, ia2) = (
                    mesh_a.indices[ba] as usize,
                    mesh_a.indices[ba + 1] as usize,
                    mesh_a.indices[ba + 2] as usize,
                );
                if ia0 >= mesh_a.vertices.len()
                    || ia1 >= mesh_a.vertices.len()
                    || ia2 >= mesh_a.vertices.len()
                {
                    continue;
                }
                let a0 = a_to_b.transform_point3(mesh_a.vertices[ia0].pos());
                let a1 = a_to_b.transform_point3(mesh_a.vertices[ia1].pos());
                let a2 = a_to_b.transform_point3(mesh_a.vertices[ia2].pos());
                if !a0.is_finite() || !a1.is_finite() || !a2.is_finite() {
                    continue;
                }

                for &tb in &bvh_b.tri_indices[b_start..b_end] {
                    let bb = tb as usize * 3;
                    if bb + 2 >= mesh_b.indices.len() {
                        continue;
                    }
                    let (ib0, ib1, ib2) = (
                        mesh_b.indices[bb] as usize,
                        mesh_b.indices[bb + 1] as usize,
                        mesh_b.indices[bb + 2] as usize,
                    );
                    if ib0 >= mesh_b.vertices.len()
                        || ib1 >= mesh_b.vertices.len()
                        || ib2 >= mesh_b.vertices.len()
                    {
                        continue;
                    }
                    let b0 = mesh_b.vertices[ib0].pos();
                    let b1 = mesh_b.vertices[ib1].pos();
                    let b2 = mesh_b.vertices[ib2].pos();
                    if triangles_strictly_intersect(a0, a1, a2, b0, b1, b2, local_eps) {
                        intersecting_pairs += 1;
                        if intersecting_pairs >= max_pairs {
                            return MeshPenetrationResult {
                                intersecting_pairs,
                                enclosed_a_in_b: false,
                                enclosed_b_in_a: false,
                            };
                        }
                    }
                }
            }
        } else if !a_leaf && (b_leaf || aabb_a_in_b.surface_area() >= aabb_b.surface_area()) {
            let left = na_idx + 1;
            let right = na.left_or_first;
            if (right as usize) < bvh_a.nodes.len() {
                stack.push((right, nb_idx));
            }
            if (left as usize) < bvh_a.nodes.len() {
                stack.push((left, nb_idx));
            }
        } else {
            let left = nb_idx + 1;
            let right = nb.left_or_first;
            if (right as usize) < bvh_b.nodes.len() {
                stack.push((na_idx, right));
            }
            if (left as usize) < bvh_b.nodes.len() {
                stack.push((na_idx, left));
            }
        }
    }

    if intersecting_pairs > 0 {
        return MeshPenetrationResult {
            intersecting_pairs,
            enclosed_a_in_b: false,
            enclosed_b_in_a: false,
        };
    }

    // No non-coplanar triangle interiors crossed — check strict interior triangle centroids
    // against closed solids (catches coplanar-boundary aligned box overlaps AND full enclosure
    // while ignoring flush surface contacts and hollow through-holes!).
    let any_centroid_inside = |src_mesh: &TriMesh,
                               src_to_dst: Mat4,
                               dst_mesh: &TriMesh,
                               dst_bvh: &MeshBvh,
                               surf_eps: f32|
     -> bool {
        let dst_root = dst_bvh.root_aabb();
        if !dst_root.is_valid() {
            return false;
        }
        let tri_count = src_mesh.triangle_count();
        let stride = (tri_count / 256).max(1);
        let vlen = src_mesh.vertices.len();
        let mut tested = 0usize;
        for ti in (0..tri_count).step_by(stride) {
            let base = ti * 3;
            let (i0, i1, i2) = (
                src_mesh.indices[base] as usize,
                src_mesh.indices[base + 1] as usize,
                src_mesh.indices[base + 2] as usize,
            );
            if i0 >= vlen || i1 >= vlen || i2 >= vlen {
                continue;
            }
            let p0 = src_to_dst.transform_point3(src_mesh.vertices[i0].pos());
            let p1 = src_to_dst.transform_point3(src_mesh.vertices[i1].pos());
            let p2 = src_to_dst.transform_point3(src_mesh.vertices[i2].pos());
            let c = (p0 + p1 + p2) * (1.0 / 3.0);
            if !c.is_finite()
                || c.x <= dst_root.min.x + surf_eps
                || c.x >= dst_root.max.x - surf_eps
                || c.y <= dst_root.min.y + surf_eps
                || c.y >= dst_root.max.y - surf_eps
                || c.z <= dst_root.min.z + surf_eps
                || c.z >= dst_root.max.z - surf_eps
            {
                continue;
            }
            tested += 1;
            if point_inside_closed_mesh_bvh(c, dst_mesh, dst_bvh, surf_eps) {
                return true;
            }
            if tested >= 64 {
                break;
            }
        }
        false
    };

    let enclosed_a_in_b = closed_b && any_centroid_inside(mesh_a, a_to_b, mesh_b, bvh_b, local_eps);
    let enclosed_b_in_a = if !enclosed_a_in_b && closed_a {
        let a_scale = Vec3::new(
            world_a.x_axis.truncate().length(),
            world_a.y_axis.truncate().length(),
            world_a.z_axis.truncate().length(),
        )
        .max_element()
        .max(1e-4);
        let local_eps_a = (eps / a_scale).max(1e-5);
        any_centroid_inside(mesh_b, world_a.inverse() * world_b, mesh_a, bvh_a, local_eps_a)
    } else {
        false
    };

    MeshPenetrationResult {
        intersecting_pairs: 0,
        enclosed_a_in_b,
        enclosed_b_in_a,
    }
}

/// Trace a world-space ray `(origin, dir)` (where `dir` is unit length) against a transformed
/// local-space `MeshBvh`, returning the exact world-space hit distance `t` in `[t_min, t_max]`.
#[allow(clippy::too_many_arguments)]
pub fn raycast_world_mesh_bvh(
    origin: Vec3,
    dir_unit: Vec3,
    t_min: f32,
    t_max: f32,
    mesh: &TriMesh,
    world: Mat4,
    inv_world: Mat4,
    bvh: &MeshBvh,
) -> Option<f32> {
    if bvh.is_empty() || !origin.is_finite() || !dir_unit.is_finite() {
        return None;
    }
    let local_orig = inv_world.transform_point3(origin);
    let local_dir_unnorm = inv_world.transform_vector3(dir_unit);
    let local_dir_len = local_dir_unnorm.length();
    if !local_orig.is_finite() || !local_dir_len.is_finite() || local_dir_len < 1e-8 {
        return None;
    }
    let local_ray = Ray::new(local_orig, local_dir_unnorm / local_dir_len);
    let hit = bvh.intersect_ray(
        mesh,
        &local_ray,
        (t_min * local_dir_len).max(0.0),
        t_max * local_dir_len,
    )?;
    let world_hit = world.transform_point3(hit.point);
    let world_t = (world_hit - origin).dot(dir_unit);
    if world_t.is_finite() && world_t >= t_min && world_t <= t_max {
        Some(world_t)
    } else {
        None
    }
}

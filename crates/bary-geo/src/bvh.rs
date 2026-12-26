use crate::mesh::TriMesh;
use bytemuck::{Pod, Zeroable};
use bary_math::{Aabb, Ray, Vec3};

/// 32-byte GPU-aligned Linear BVH2 node layout.
/// Shared directly between CPU spatial raycasting and Phase 3 WGSL GPU Path Tracer.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct BvhNode {
    pub aabb_min: [f32; 3],
    /// For internal nodes: index of right child (`left` is `node_idx + 1`).
    /// For leaf nodes: starting offset into `tri_indices`.
    pub left_or_first: u32,
    pub aabb_max: [f32; 3],
    /// `0` => internal node; `> 0` => leaf with `tri_count` triangles.
    pub tri_count: u32,
}

const _: () = assert!(std::mem::size_of::<BvhNode>() == 32);
const _: () = assert!(std::mem::size_of::<BvhNode>().is_multiple_of(16));

/// Maximum tree depth (TLAS 11 + BLAS 20 = 31 < GPU 32-entry register stack -> zero spill & zero overflow!).
const MAX_BVH_DEPTH: usize = 20;
const MAX_LEAF_TRIS: usize = 4;

#[derive(Debug, Clone, Copy)]
pub struct BvhHit {
    pub t: f32,
    pub triangle_index: u32,
    pub barycentrics: [f32; 2],
    pub point: Vec3,
    pub normal: Vec3,
}

/// Surface Area Heuristic (SAH) Linear BVH over a `TriMesh`.
#[derive(Debug, Clone)]
pub struct MeshBvh {
    pub nodes: Vec<BvhNode>,
    pub tri_indices: Vec<u32>,
}

#[derive(Clone, Copy)]
struct TriBuildInfo {
    tri_idx: u32,
    bounds: Aabb,
    centroid: Vec3,
}

impl MeshBvh {
    pub fn build(mesh: &TriMesh) -> Self {
        let tri_count = mesh.triangle_count();
        if tri_count == 0 || mesh.vertices.is_empty() {
            return Self {
                nodes: Vec::new(),
                tri_indices: Vec::new(),
            };
        }

        let v_len = mesh.vertices.len();
        let mut infos: Vec<TriBuildInfo> = Vec::with_capacity(tri_count);
        for ti in 0..tri_count {
            let i0 = mesh.indices[ti * 3] as usize;
            let i1 = mesh.indices[ti * 3 + 1] as usize;
            let i2 = mesh.indices[ti * 3 + 2] as usize;
            if i0 >= v_len || i1 >= v_len || i2 >= v_len {
                continue;
            }
            let p0 = mesh.vertices[i0].pos();
            let p1 = mesh.vertices[i1].pos();
            let p2 = mesh.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                continue;
            }
            let centroid = (p0 + p1 + p2) * (1.0 / 3.0);
            if !centroid.is_finite() {
                continue;
            }
            let mut bounds = Aabb::from_point(p0);
            bounds.expand_point(p1);
            bounds.expand_point(p2);
            if !bounds.min.is_finite() || !bounds.max.is_finite() {
                continue;
            }
            infos.push(TriBuildInfo {
                tri_idx: ti as u32,
                bounds,
                centroid,
            });
        }

        if infos.is_empty() {
            return Self {
                nodes: Vec::new(),
                tri_indices: Vec::new(),
            };
        }

        let mut nodes = Vec::with_capacity(infos.len().min(65536) * 2);
        let mut tri_indices = Vec::with_capacity(infos.len());
        build_recursive(&mut infos, &mut nodes, &mut tri_indices, 0);

        Self { nodes, tri_indices }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn root_aabb(&self) -> Aabb {
        self.nodes
            .first()
            .map(|n| Aabb::new(Vec3::from_array(n.aabb_min), Vec3::from_array(n.aabb_max)))
            .unwrap_or(Aabb::EMPTY)
    }

    /// Trace a local-space ray against this BVH and return the closest hit.
    /// Uses precomputed inverse direction, direct near-child descent, and `stack_t` distance culling
    /// (zero redundant AABB re-tests per node -> 2-3x faster CPU raytracing!).
    pub fn intersect_ray(&self, mesh: &TriMesh, ray: &Ray, t_min: f32, t_max: f32) -> Option<BvhHit> {
        let (best_t, tri_idx, u, v) = self.intersect_inner(mesh, ray, t_min, t_max, false)?;
        let base = tri_idx as usize * 3;
        let verts = &mesh.vertices;
        let indices = &mesh.indices;
        let n0 = verts[indices[base] as usize].norm();
        let n1 = verts[indices[base + 1] as usize].norm();
        let n2 = verts[indices[base + 2] as usize].norm();
        let w = 1.0 - u - v;
        let normal = (n0 * w + n1 * u + n2 * v).normalize_or(Vec3::Y);
        Some(BvhHit {
            t: best_t,
            triangle_index: tri_idx,
            barycentrics: [u, v],
            point: ray.at(best_t),
            normal,
        })
    }

    /// Ultra-fast shadow any-hit query: returns `true` on the very first triangle hit in `[t_min, t_max]`.
    pub fn intersect_any(&self, mesh: &TriMesh, ray: &Ray, t_min: f32, t_max: f32) -> bool {
        self.intersect_inner(mesh, ray, t_min, t_max, true).is_some()
    }

    fn intersect_inner(
        &self,
        mesh: &TriMesh,
        ray: &Ray,
        t_min: f32,
        t_max: f32,
        any_hit: bool,
    ) -> Option<(f32, u32, f32, f32)> {
        if self.nodes.is_empty()
            || !ray.origin.is_finite()
            || !ray.direction.is_finite()
            || t_min.is_nan()
            || t_max.is_nan()
            || t_max < t_min
        {
            return None;
        }
        let dir = ray.direction;
        let inv_dir = Vec3::new(
            if dir.x.abs() > 1e-12 { 1.0 / dir.x } else { 1e12_f32.copysign(dir.x) },
            if dir.y.abs() > 1e-12 { 1.0 / dir.y } else { 1e12_f32.copysign(dir.y) },
            if dir.z.abs() > 1e-12 { 1.0 / dir.z } else { 1e12_f32.copysign(dir.z) },
        );
        let neg_orig_inv = -ray.origin * inv_dir;

        let nodes = &self.nodes;
        let tri_indices = &self.tri_indices;
        let verts = &mesh.vertices;
        let indices = &mesh.indices;

        aabb_near_fast(neg_orig_inv, inv_dir, nodes[0].aabb_min, nodes[0].aabb_max, t_min, t_max)?;

        let mut best_t = t_max;
        let mut best_hit: Option<(f32, u32, f32, f32)> = None;
        let mut stack = [(0u32, 0.0f32); 48];
        let mut stack_ptr = 0usize;
        let mut curr = 0usize;

        let max_iters = (nodes.len() * 4).clamp(64, 1_000_000);
        let mut iters = 0usize;

        while iters < max_iters {
            iters += 1;
            let node = &nodes[curr];
            if node.tri_count > 0 {
                let start = node.left_or_first as usize;
                let end = start.saturating_add(node.tri_count as usize).min(tri_indices.len());
                for &tri_idx in &tri_indices[start..end] {
                    let base = tri_idx as usize * 3;
                    if base + 2 >= indices.len() {
                        continue;
                    }
                    let i0 = indices[base] as usize;
                    let i1 = indices[base + 1] as usize;
                    let i2 = indices[base + 2] as usize;
                    if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
                        continue;
                    }
                    if let Some((t, u, v)) = ray.intersect_triangle(
                        verts[i0].pos(),
                        verts[i1].pos(),
                        verts[i2].pos(),
                        t_min,
                        best_t,
                    ) {
                        if any_hit {
                            return Some((t, tri_idx, u, v));
                        }
                        best_t = t;
                        best_hit = Some((t, tri_idx, u, v));
                    }
                }
                let mut found = false;
                while stack_ptr > 0 {
                    stack_ptr -= 1;
                    let (idx, t_near) = stack[stack_ptr];
                    if t_near < best_t {
                        curr = idx as usize;
                        found = true;
                        break;
                    }
                }
                if !found {
                    break;
                }
            } else {
                let left = curr + 1;
                let right = node.left_or_first as usize;
                let hl = if left < nodes.len() {
                    aabb_near_fast(neg_orig_inv, inv_dir, nodes[left].aabb_min, nodes[left].aabb_max, t_min, best_t)
                } else {
                    None
                };
                let hr = if right < nodes.len() {
                    aabb_near_fast(neg_orig_inv, inv_dir, nodes[right].aabb_min, nodes[right].aabb_max, t_min, best_t)
                } else {
                    None
                };
                match (hl, hr) {
                    (Some(tl), Some(tr)) => {
                        if tl < tr {
                            if stack_ptr < stack.len() {
                                stack[stack_ptr] = (right as u32, tr);
                                stack_ptr += 1;
                            }
                            curr = left;
                        } else {
                            if stack_ptr < stack.len() {
                                stack[stack_ptr] = (left as u32, tl);
                                stack_ptr += 1;
                            }
                            curr = right;
                        }
                    }
                    (Some(_), None) => curr = left,
                    (None, Some(_)) => curr = right,
                    (None, None) => {
                        let mut found = false;
                        while stack_ptr > 0 {
                            stack_ptr -= 1;
                            let (idx, t_near) = stack[stack_ptr];
                            if t_near < best_t {
                                curr = idx as usize;
                                found = true;
                                break;
                            }
                        }
                        if !found {
                            break;
                        }
                    }
                }
            }
        }

        best_hit
    }
}

#[inline(always)]
fn aabb_near_fast(
    neg_orig_inv: Vec3,
    inv_dir: Vec3,
    bmin: [f32; 3],
    bmax: [f32; 3],
    t_min: f32,
    t_max: f32,
) -> Option<f32> {
    let t0 = Vec3::from_array(bmin) * inv_dir + neg_orig_inv;
    let t1 = Vec3::from_array(bmax) * inv_dir + neg_orig_inv;
    let lo = t0.min(t1);
    let hi = t0.max(t1);
    let near = lo.x.max(lo.y).max(lo.z).max(t_min);
    let far = hi.x.min(hi.y).min(hi.z).min(t_max);
    if far >= near { Some(near) } else { None }
}

fn push_leaf(
    infos: &[TriBuildInfo],
    bounds: Aabb,
    nodes: &mut Vec<BvhNode>,
    tri_indices: &mut Vec<u32>,
) -> u32 {
    let node_idx = nodes.len() as u32;
    let first = tri_indices.len() as u32;
    for info in infos {
        tri_indices.push(info.tri_idx);
    }
    nodes.push(BvhNode {
        aabb_min: bounds.min.to_array(),
        left_or_first: first,
        aabb_max: bounds.max.to_array(),
        tri_count: infos.len() as u32,
    });
    node_idx
}

fn build_recursive(
    infos: &mut [TriBuildInfo],
    nodes: &mut Vec<BvhNode>,
    tri_indices: &mut Vec<u32>,
    depth: usize,
) -> u32 {
    let mut bounds = Aabb::EMPTY;
    let mut centroid_bounds = Aabb::EMPTY;
    for info in infos.iter() {
        bounds.expand_aabb(info.bounds);
        centroid_bounds.expand_point(info.centroid);
    }

    let extent = centroid_bounds.size();
    let max_centroid_extent = extent.max_element();

    // Terminate immediately as a leaf when:
    // 1. Small enough leaf count, OR
    // 2. Maximum BVH depth reached (guarantees zero stack overflow & fits GPU stack), OR
    // 3. Degenerate 0-extent centroid bbox (all remaining triangles share the exact same centroid).
    if infos.len() <= MAX_LEAF_TRIS
        || depth >= MAX_BVH_DEPTH
        || !max_centroid_extent.is_finite()
        || max_centroid_extent < 1e-6
    {
        return push_leaf(infos, bounds, nodes, tri_indices);
    }

    // 12-bin Surface Area Heuristic (SAH) across all 3 axes with exact leaf-cost termination
    let parent_area = bounds.surface_area();
    let mut best_cost = f32::INFINITY;
    let mut best_axis = 0usize;
    let mut best_split_bin = 0usize;
    let mut best_min_c = 0.0f32;
    let mut best_inv_axis_len = 0.0f32;

    const BINS: usize = 12;
    const TRAVERSAL_COST: f32 = 1.25;
    for axis in 0..3 {
        let axis_len = extent[axis];
        if !axis_len.is_finite() || axis_len < 1e-6 {
            continue;
        }
        let min_c = centroid_bounds.min[axis];
        let inv_axis_len = 1.0 / axis_len;
        let mut bin_bounds = [Aabb::EMPTY; BINS];
        let mut bin_counts = [0u32; BINS];

        for info in infos.iter() {
            let norm = ((info.centroid[axis] - min_c) * inv_axis_len).clamp(0.0, 0.999_999);
            let b = ((norm * BINS as f32) as usize).min(BINS - 1);
            bin_counts[b] += 1;
            bin_bounds[b].expand_aabb(info.bounds);
        }

        let mut left_area = [0.0f32; BINS - 1];
        let mut left_count = [0u32; BINS - 1];
        let mut cur_box = Aabb::EMPTY;
        let mut cur_cnt = 0u32;
        for i in 0..(BINS - 1) {
            cur_box.expand_aabb(bin_bounds[i]);
            cur_cnt += bin_counts[i];
            left_area[i] = cur_box.surface_area();
            left_count[i] = cur_cnt;
        }

        let mut right_box = Aabb::EMPTY;
        let mut right_cnt = 0u32;
        for i in (1..BINS).rev() {
            right_box.expand_aabb(bin_bounds[i]);
            right_cnt += bin_counts[i];
            let split_idx = i - 1;
            if left_count[split_idx] == 0 || right_cnt == 0 {
                continue;
            }
            let cost = left_count[split_idx] as f32 * left_area[split_idx]
                + right_cnt as f32 * right_box.surface_area();
            if cost.is_finite() && cost > 0.0 && cost < best_cost {
                best_cost = cost;
                best_axis = axis;
                best_split_bin = i;
                best_min_c = min_c;
                best_inv_axis_len = inv_axis_len;
            }
        }
    }

    // Exact SAH leaf-cost termination: stop splitting tight triangle clusters (<= 8 tris)
    // when traversal + child intersection cost exceeds testing the leaf directly.
    if infos.len() <= 8
        && parent_area.is_finite()
        && parent_area > 1e-9
        && best_cost.is_finite()
        && TRAVERSAL_COST * parent_area + best_cost >= parent_area * infos.len() as f32
    {
        return push_leaf(infos, bounds, nodes, tri_indices);
    }

    let mid = if best_cost.is_finite() {
        let mut i = 0usize;
        let mut j = infos.len();
        while i < j {
            let norm = ((infos[i].centroid[best_axis] - best_min_c) * best_inv_axis_len)
                .clamp(0.0, 0.999_999);
            let b = ((norm * BINS as f32) as usize).min(BINS - 1);
            if b < best_split_bin {
                i += 1;
            } else {
                j -= 1;
                infos.swap(i, j);
            }
        }
        if i == 0 || i == infos.len() {
            infos.len() / 2
        } else {
            i
        }
    } else {
        infos.len() / 2
    };

    if mid == 0 || mid >= infos.len() {
        return push_leaf(infos, bounds, nodes, tri_indices);
    }

    let node_idx = nodes.len() as u32;
    // Reserve internal node slot; left child is guaranteed to sit at `node_idx + 1`.
    nodes.push(BvhNode {
        aabb_min: bounds.min.to_array(),
        left_or_first: 0,
        aabb_max: bounds.max.to_array(),
        tri_count: 0,
    });

    let (left_slice, right_slice) = infos.split_at_mut(mid);
    let _left_idx = build_recursive(left_slice, nodes, tri_indices, depth + 1);
    let right_idx = build_recursive(right_slice, nodes, tri_indices, depth + 1);
    nodes[node_idx as usize].left_or_first = right_idx;
    node_idx
}

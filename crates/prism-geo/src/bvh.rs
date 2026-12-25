use crate::mesh::TriMesh;
use bytemuck::{Pod, Zeroable};
use prism_math::{Aabb, Ray, Vec3};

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
        if tri_count == 0 {
            return Self {
                nodes: Vec::new(),
                tri_indices: Vec::new(),
            };
        }

        let mut infos: Vec<TriBuildInfo> = (0..tri_count)
            .map(|ti| {
                let i0 = mesh.indices[ti * 3] as usize;
                let i1 = mesh.indices[ti * 3 + 1] as usize;
                let i2 = mesh.indices[ti * 3 + 2] as usize;
                let p0 = mesh.vertices[i0].pos();
                let p1 = mesh.vertices[i1].pos();
                let p2 = mesh.vertices[i2].pos();
                let mut bounds = Aabb::from_point(p0);
                bounds.expand_point(p1);
                bounds.expand_point(p2);
                TriBuildInfo {
                    tri_idx: ti as u32,
                    bounds,
                    centroid: (p0 + p1 + p2) * (1.0 / 3.0),
                }
            })
            .collect();

        let mut nodes = Vec::with_capacity(tri_count * 2);
        let mut tri_indices = Vec::with_capacity(tri_count);
        build_recursive(&mut infos, &mut nodes, &mut tri_indices);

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
    pub fn intersect_ray(&self, mesh: &TriMesh, ray: &Ray, t_min: f32, t_max: f32) -> Option<BvhHit> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best_t = t_max;
        let mut best_hit: Option<(u32, f32, f32)> = None;
        let mut stack = [0u32; 64];
        let mut stack_ptr = 1usize;
        stack[0] = 0;

        while stack_ptr > 0 {
            stack_ptr -= 1;
            let node_idx = stack[stack_ptr] as usize;
            let node = &self.nodes[node_idx];
            let aabb = Aabb::new(
                Vec3::from_array(node.aabb_min),
                Vec3::from_array(node.aabb_max),
            );
            if ray.intersect_aabb(&aabb, t_min, best_t).is_none() {
                continue;
            }

            if node.tri_count > 0 {
                let start = node.left_or_first as usize;
                let end = start + node.tri_count as usize;
                for &tri_idx in &self.tri_indices[start..end] {
                    let base = tri_idx as usize * 3;
                    let v0 = mesh.vertices[mesh.indices[base] as usize].pos();
                    let v1 = mesh.vertices[mesh.indices[base + 1] as usize].pos();
                    let v2 = mesh.vertices[mesh.indices[base + 2] as usize].pos();
                    if let Some((t, u, v)) = ray.intersect_triangle(v0, v1, v2, t_min, best_t) {
                        best_t = t;
                        best_hit = Some((tri_idx, u, v));
                    }
                }
            } else {
                let left = (node_idx + 1) as u32;
                let right = node.left_or_first;
                let left_aabb = Aabb::new(
                    Vec3::from_array(self.nodes[left as usize].aabb_min),
                    Vec3::from_array(self.nodes[left as usize].aabb_max),
                );
                let right_aabb = Aabb::new(
                    Vec3::from_array(self.nodes[right as usize].aabb_min),
                    Vec3::from_array(self.nodes[right as usize].aabb_max),
                );
                let hit_l = ray.intersect_aabb(&left_aabb, t_min, best_t);
                let hit_r = ray.intersect_aabb(&right_aabb, t_min, best_t);
                match (hit_l, hit_r) {
                    (Some((tl, _)), Some((tr, _))) => {
                        // Push farther child first so nearer is popped first.
                        if tl < tr {
                            if stack_ptr + 2 <= stack.len() {
                                stack[stack_ptr] = right;
                                stack[stack_ptr + 1] = left;
                                stack_ptr += 2;
                            }
                        } else if stack_ptr + 2 <= stack.len() {
                            stack[stack_ptr] = left;
                            stack[stack_ptr + 1] = right;
                            stack_ptr += 2;
                        }
                    }
                    (Some(_), None) => {
                        if stack_ptr < stack.len() {
                            stack[stack_ptr] = left;
                            stack_ptr += 1;
                        }
                    }
                    (None, Some(_)) => {
                        if stack_ptr < stack.len() {
                            stack[stack_ptr] = right;
                            stack_ptr += 1;
                        }
                    }
                    (None, None) => {}
                }
            }
        }

        best_hit.map(|(tri_idx, u, v)| {
            let base = tri_idx as usize * 3;
            let n0 = mesh.vertices[mesh.indices[base] as usize].norm();
            let n1 = mesh.vertices[mesh.indices[base + 1] as usize].norm();
            let n2 = mesh.vertices[mesh.indices[base + 2] as usize].norm();
            let w = 1.0 - u - v;
            let normal = (n0 * w + n1 * u + n2 * v).normalize_or(Vec3::Y);
            BvhHit {
                t: best_t,
                triangle_index: tri_idx,
                barycentrics: [u, v],
                point: ray.at(best_t),
                normal,
            }
        })
    }
}

fn build_recursive(
    infos: &mut [TriBuildInfo],
    nodes: &mut Vec<BvhNode>,
    tri_indices: &mut Vec<u32>,
) -> u32 {
    let node_idx = nodes.len() as u32;
    let mut bounds = Aabb::EMPTY;
    let mut centroid_bounds = Aabb::EMPTY;
    for info in infos.iter() {
        bounds.expand_aabb(info.bounds);
        centroid_bounds.expand_point(info.centroid);
    }

    const MAX_LEAF_TRIS: usize = 4;
    if infos.len() <= MAX_LEAF_TRIS {
        let first = tri_indices.len() as u32;
        for info in infos.iter() {
            tri_indices.push(info.tri_idx);
        }
        nodes.push(BvhNode {
            aabb_min: bounds.min.to_array(),
            left_or_first: first,
            aabb_max: bounds.max.to_array(),
            tri_count: infos.len() as u32,
        });
        return node_idx;
    }

    // Binned SAH across all 3 axes (8 bins)
    let mut best_cost = f32::INFINITY;
    let mut best_axis = 0usize;
    let mut best_split = 0.0f32;
    let extent = centroid_bounds.size();

    const BINS: usize = 8;
    for axis in 0..3 {
        let axis_len = extent[axis];
        if axis_len < 1e-6 {
            continue;
        }
        let min_c = centroid_bounds.min[axis];
        let mut bin_bounds = [Aabb::EMPTY; BINS];
        let mut bin_counts = [0u32; BINS];

        for info in infos.iter() {
            let b = (((info.centroid[axis] - min_c) / axis_len) * BINS as f32) as usize;
            let b = b.min(BINS - 1);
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
            let cost = left_count[split_idx] as f32 * left_area[split_idx]
                + right_cnt as f32 * right_box.surface_area();
            if cost > 0.0 && cost < best_cost {
                best_cost = cost;
                best_axis = axis;
                best_split = min_c + axis_len * (i as f32 / BINS as f32);
            }
        }
    }

    let mid = if best_cost.is_finite() {
        let mut i = 0usize;
        let mut j = infos.len();
        while i < j {
            if infos[i].centroid[best_axis] < best_split {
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

    // Reserve internal node slot; left child is guaranteed to sit at `node_idx + 1`.
    nodes.push(BvhNode {
        aabb_min: bounds.min.to_array(),
        left_or_first: 0,
        aabb_max: bounds.max.to_array(),
        tri_count: 0,
    });

    let (left_slice, right_slice) = infos.split_at_mut(mid);
    let _left_idx = build_recursive(left_slice, nodes, tri_indices);
    let right_idx = build_recursive(right_slice, nodes, tri_indices);
    nodes[node_idx as usize].left_or_first = right_idx;
    node_idx
}

use bytemuck::{Pod, Zeroable};
use bary_math::{Aabb, Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Compact open-addressing FNV-1a index mapping `(i64, i64, i64) -> usize` (`val != usize::MAX`).
/// Faster than `HashMap` (zero SipHash syscalls) and avoids duplicate SwissTable monomorphizations
/// across spatial welding, topology diagnostics, half-edge construction, and CAD STEP merging.
#[derive(Debug, Default, Clone)]
pub struct SpatialGridIndex {
    slots: Vec<([i64; 3], usize)>,
    len: usize,
}

impl SpatialGridIndex {
    const EMPTY: usize = usize::MAX;

    pub fn new() -> Self {
        Self::default()
    }

    #[inline(never)]
    pub fn with_capacity(cap: usize) -> Self {
        let mut s = Self::new();
        if cap > 0 {
            let need = (cap.saturating_mul(10) / 7 + 1).next_power_of_two().max(16);
            s.slots.resize(need, ([0; 3], Self::EMPTY));
        }
        s
    }

    pub fn clear(&mut self) {
        self.slots.fill(([0; 3], Self::EMPTY));
        self.len = 0;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    fn hash_key(k: [i64; 3]) -> usize {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for v in k {
            h ^= v as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
            h ^= h >> 33;
        }
        h as usize
    }

    #[inline(never)]
    fn grow(&mut self) {
        let new_cap = (self.slots.len() * 2).max(16);
        let mask = new_cap - 1;
        let mut next = vec![([0; 3], Self::EMPTY); new_cap];
        for &(k, v) in &self.slots {
            if v != Self::EMPTY {
                let mut i = Self::hash_key(k) & mask;
                while next[i].1 != Self::EMPTY {
                    i = (i + 1) & mask;
                }
                next[i] = (k, v);
            }
        }
        self.slots = next;
    }

    #[inline(never)]
    pub fn get(&self, key: (i64, i64, i64)) -> Option<usize> {
        let cap = self.slots.len();
        if cap == 0 {
            return None;
        }
        let k = [key.0, key.1, key.2];
        let mask = cap - 1;
        let mut i = Self::hash_key(k) & mask;
        loop {
            let (sk, sv) = self.slots[i];
            if sv == Self::EMPTY {
                return None;
            }
            if sk == k {
                return Some(sv);
            }
            i = (i + 1) & mask;
        }
    }

    #[inline(never)]
    fn slot_mut(&mut self, key: (i64, i64, i64)) -> (&mut usize, bool) {
        if (self.len + 1) * 10 >= self.slots.len() * 7 {
            self.grow();
        }
        let k = [key.0, key.1, key.2];
        let mask = self.slots.len() - 1;
        let mut i = Self::hash_key(k) & mask;
        loop {
            let (sk, sv) = self.slots[i];
            if sv == Self::EMPTY {
                self.slots[i].0 = k;
                self.len += 1;
                return (&mut self.slots[i].1, true);
            }
            if sk == k {
                return (&mut self.slots[i].1, false);
            }
            i = (i + 1) & mask;
        }
    }

    pub fn insert(&mut self, key: (i64, i64, i64), val: usize) -> Option<usize> {
        debug_assert!(val != Self::EMPTY);
        let (slot, is_new) = self.slot_mut(key);
        let prev = if is_new { None } else { Some(*slot) };
        *slot = val;
        prev
    }

    /// Returns `(value, was_inserted)`. If absent, inserts `default_val`.
    pub fn entry_or_insert(&mut self, key: (i64, i64, i64), default_val: usize) -> (usize, bool) {
        debug_assert!(default_val != Self::EMPTY);
        let (slot, is_new) = self.slot_mut(key);
        if is_new {
            *slot = default_val;
        }
        (*slot, is_new)
    }

    /// Increment integer counter for `key` (starting at 0) and return the new count.
    pub fn increment(&mut self, key: (i64, i64, i64)) -> usize {
        self.add(key, 1)
    }

    /// Add `delta` to integer counter for `key` (starting at 0) and return the new count.
    pub fn add(&mut self, key: (i64, i64, i64), delta: usize) -> usize {
        let (slot, is_new) = self.slot_mut(key);
        let next = if is_new { delta } else { slot.saturating_add(delta) };
        *slot = next;
        next
    }

    /// Saturating decrement of an existing counter for `key` (no-op if absent).
    #[inline(never)]
    pub fn dec(&mut self, key: (i64, i64, i64)) {
        let cap = self.slots.len();
        if cap == 0 {
            return;
        }
        let k = [key.0, key.1, key.2];
        let mask = cap - 1;
        let mut i = Self::hash_key(k) & mask;
        loop {
            let (sk, sv) = self.slots[i];
            if sv == Self::EMPTY {
                return;
            }
            if sk == k {
                self.slots[i].1 = sv.saturating_sub(1);
                return;
            }
            i = (i + 1) & mask;
        }
    }

    pub fn contains_key(&self, key: (i64, i64, i64)) -> bool {
        self.get(key).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = ((i64, i64, i64), usize)> + '_ {
        self.slots
            .iter()
            .filter_map(|&(k, v)| (v != Self::EMPTY).then_some(((k[0], k[1], k[2]), v)))
    }

    pub fn values(&self) -> impl Iterator<Item = usize> + '_ {
        self.slots
            .iter()
            .filter_map(|&(_, v)| (v != Self::EMPTY).then_some(v))
    }
}

/// 64-byte cache-aligned, GPU-ready vertex format shared by rasterizer & path tracer.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

#[inline]
fn safe_normalize_vec3(v: Vec3, fallback: Vec3) -> Vec3 {
    if !v.is_finite() {
        return fallback;
    }
    let len2 = v.length_squared();
    if !len2.is_finite() || len2 <= 1e-16 {
        fallback
    } else {
        v / len2.sqrt()
    }
}

impl Vertex {
    #[inline]
    pub fn new(pos: Vec3, normal: Vec3, uv: Vec2) -> Self {
        Self {
            position: pos.to_array(),
            normal: safe_normalize_vec3(normal, Vec3::Y).to_array(),
            tangent: [1.0, 0.0, 0.0, 1.0],
            uv: if uv.is_finite() { uv.to_array() } else { [0.0, 0.0] },
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }

    #[inline]
    pub fn pos(&self) -> Vec3 {
        Vec3::from_array(self.position)
    }

    #[inline]
    pub fn norm(&self) -> Vec3 {
        Vec3::from_array(self.normal)
    }
}

/// Topology / quality audit metrics for a triangle mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshTopologyStats {
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub degenerate_triangles: usize,
}

impl MeshTopologyStats {
    pub fn is_watertight_manifold(&self) -> bool {
        self.triangle_count > 0 && self.boundary_edges == 0 && self.non_manifold_edges == 0
    }
}

/// Full production mesh topology diagnostics (boundary, non-manifold, degenerate, non-finite).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TopologyReport {
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub degenerate_triangles: usize,
    pub non_finite_vertices: usize,
    pub out_of_bounds_indices: usize,
}

impl TopologyReport {
    pub fn is_watertight_manifold(&self) -> bool {
        self.triangle_count > 0
            && self.boundary_edges == 0
            && self.non_manifold_edges == 0
            && self.degenerate_triangles == 0
            && self.non_finite_vertices == 0
            && self.out_of_bounds_indices == 0
    }
}

/// Summary returned by [`TriMesh::clean_mesh`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MeshCleanReport {
    pub welded_vertices: usize,
    pub removed_degenerate_triangles: usize,
    pub removed_unused_or_non_finite_vertices: usize,
    pub flipped_inward_winding: bool,
    pub remaining_vertices: usize,
    pub remaining_triangles: usize,
}

/// Indexed triangle mesh with cached local AABB and generation counter for incremental GPU sync.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    #[serde(default)]
    pub generation: u64,
}

impl Default for TriMesh {
    fn default() -> Self {
        Self::new()
    }
}

impl TriMesh {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            generation: 1,
        }
    }

    pub fn from_parts(vertices: Vec<Vertex>, indices: Vec<u32>) -> Self {
        let mut mesh = Self {
            vertices,
            indices,
            generation: 1,
        };
        mesh.recompute_tangents();
        mesh
    }

    #[inline]
    pub fn bump_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1).max(1);
    }

    #[inline]
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    #[inline]
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn compute_aabb(&self) -> Aabb {
        Aabb::from_points(
            self.vertices
                .iter()
                .map(|v| v.pos())
                .filter(|p| p.is_finite()),
        )
    }

    /// Recompute smooth area-weighted vertex normals from triangle geometry.
    /// Finite-safe: never divides by zero or produces NaN normals.
    pub fn recompute_normals(&mut self) {
        let mut accum = vec![Vec3::ZERO; self.vertices.len()];
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.vertices.len() || i1 >= self.vertices.len() || i2 >= self.vertices.len()
            {
                continue;
            }
            let p0 = self.vertices[i0].pos();
            let p1 = self.vertices[i1].pos();
            let p2 = self.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                continue;
            }
            let n = (p1 - p0).cross(p2 - p0);
            if !n.is_finite() || n.length_squared() <= 1e-20 {
                continue;
            }
            accum[i0] += n;
            accum[i1] += n;
            accum[i2] += n;
        }
        for (v, n) in self.vertices.iter_mut().zip(accum) {
            v.normal = safe_normalize_vec3(n, Vec3::Y).to_array();
        }
        self.recompute_tangents();
        self.bump_generation();
    }

    /// Compute the signed enclosed volume of the triangle mesh (`> 0` for closed outward CCW solids).
    pub fn signed_volume(&self) -> f64 {
        let mut vol6 = 0.0f64;
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.vertices.len() || i1 >= self.vertices.len() || i2 >= self.vertices.len()
            {
                continue;
            }
            let p0 = self.vertices[i0].pos();
            let p1 = self.vertices[i1].pos();
            let p2 = self.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                continue;
            }
            let a = [p0.x as f64, p0.y as f64, p0.z as f64];
            let b = [p1.x as f64, p1.y as f64, p1.z as f64];
            let c = [p2.x as f64, p2.y as f64, p2.z as f64];
            let cx = b[1] * c[2] - b[2] * c[1];
            let cy = b[2] * c[0] - b[0] * c[2];
            let cz = b[0] * c[1] - b[1] * c[0];
            vol6 += a[0] * cx + a[1] * cy + a[2] * cz;
        }
        vol6 / 6.0
    }

    /// Compute total surface area of all valid finite triangles in double precision.
    pub fn surface_area(&self) -> f64 {
        let mut area2 = 0.0f64;
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.vertices.len() || i1 >= self.vertices.len() || i2 >= self.vertices.len()
            {
                continue;
            }
            let p0 = self.vertices[i0].pos();
            let p1 = self.vertices[i1].pos();
            let p2 = self.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                continue;
            }
            let e1 = [
                p1.x as f64 - p0.x as f64,
                p1.y as f64 - p0.y as f64,
                p1.z as f64 - p0.z as f64,
            ];
            let e2 = [
                p2.x as f64 - p0.x as f64,
                p2.y as f64 - p0.y as f64,
                p2.z as f64 - p0.z as f64,
            ];
            let cx = e1[1] * e2[2] - e1[2] * e2[1];
            let cy = e1[2] * e2[0] - e1[0] * e2[2];
            let cz = e1[0] * e2[1] - e1[1] * e2[0];
            let mag = (cx * cx + cy * cy + cz * cz).sqrt();
            if mag.is_finite() {
                area2 += mag;
            }
        }
        area2 * 0.5
    }

    /// Count geometrically connected triangle shells using spatially quantized vertex positions
    /// (so split UV/normal seams belong to the same solid shell).
    pub fn connected_component_count(&self) -> usize {
        let quantize = quantize_pos_1e5;
        let mut vert_map = SpatialGridIndex::new();
        let mut parent: Vec<usize> = Vec::new();

        fn find(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        fn union(parent: &mut [usize], a: usize, b: usize) {
            let ra = find(parent, a);
            let rb = find(parent, b);
            if ra != rb {
                parent[rb] = ra;
            }
        }

        fn get_vid(
            vert_map: &mut SpatialGridIndex,
            parent: &mut Vec<usize>,
            q: (i64, i64, i64),
        ) -> usize {
            let (id, inserted) = vert_map.entry_or_insert(q, parent.len());
            if inserted {
                parent.push(id);
            }
            id
        }

        let mut any_tri = false;
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.vertices.len() || i1 >= self.vertices.len() || i2 >= self.vertices.len()
            {
                continue;
            }
            let p0 = self.vertices[i0].pos();
            let p1 = self.vertices[i1].pos();
            let p2 = self.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                continue;
            }
            let v0 = get_vid(&mut vert_map, &mut parent, quantize(p0));
            let v1 = get_vid(&mut vert_map, &mut parent, quantize(p1));
            let v2 = get_vid(&mut vert_map, &mut parent, quantize(p2));
            union(&mut parent, v0, v1);
            union(&mut parent, v1, v2);
            any_tri = true;
        }
        if !any_tri {
            return 0;
        }
        (0..parent.len()).filter(|&i| find(&mut parent, i) == i).count()
    }

    /// Compute the quantized Euler characteristic `V - E + F` over valid non-degenerate triangles.
    pub fn euler_characteristic(&self) -> i64 {
        let quantize = quantize_pos_1e5;
        let mut verts = SpatialGridIndex::new();
        let mut edges = SpatialGridIndex::new();
        let mut faces = 0i64;
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.vertices.len()
                || i1 >= self.vertices.len()
                || i2 >= self.vertices.len()
                || i0 == i1
                || i1 == i2
                || i2 == i0
            {
                continue;
            }
            let p0 = self.vertices[i0].pos();
            let p1 = self.vertices[i1].pos();
            let p2 = self.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                continue;
            }
            let q = [quantize(p0), quantize(p1), quantize(p2)];
            if q[0] == q[1] || q[1] == q[2] || q[2] == q[0] {
                continue;
            }
            let mut v = [0usize; 3];
            for k in 0..3 {
                let next_id = verts.len();
                v[k] = verts.entry_or_insert(q[k], next_id).0;
            }
            for (a, b) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
                let key = if a < b { (a as i64, b as i64, 0) } else { (b as i64, a as i64, 0) };
                edges.entry_or_insert(key, 0);
            }
            faces += 1;
        }
        verts.len() as i64 - edges.len() as i64 + faces
    }

    /// Recalculate outward vertex normals safely (flips global winding if a closed mesh is inside-out,
    /// and never divides by zero or produces NaN normals).
    pub fn recalculate_normals_outward(&mut self) -> bool {
        let diag = self.topology_diagnostics();
        let mut flipped = false;
        if diag.triangle_count >= 4
            && diag.boundary_edges == 0
            && diag.non_manifold_edges == 0
            && self.signed_volume() < -1e-9
        {
            for tri in self.indices.chunks_exact_mut(3) {
                tri.swap(1, 2);
            }
            flipped = true;
        }
        self.recompute_normals();
        flipped
    }

    /// Weld duplicate vertices within Euclidean radius `eps` using a 27-neighbor spatial hash grid.
    /// Returns the number of merged (removed) vertices. Safe against NaN/Inf positions.
    pub fn weld_vertices(&mut self, eps: f32) -> usize {
        if self.vertices.is_empty() || !eps.is_finite() || eps <= 0.0 {
            return 0;
        }
        let cell = eps.max(1e-7) as f64;
        let inv_cell = 1.0 / cell;
        let eps2 = (eps as f64) * (eps as f64);

        // Reuse `SpatialGridIndex` with an intrusive `next_in_cell` index chain
        // (avoids per-cell Vec heap allocations and SwissTable monomorphization).
        let mut grid = SpatialGridIndex::with_capacity(self.vertices.len());
        let mut next_in_cell: Vec<usize> = Vec::with_capacity(self.vertices.len());
        let mut new_verts: Vec<Vertex> = Vec::with_capacity(self.vertices.len());
        let mut remap = vec![0u32; self.vertices.len()];

        for (old_idx, &v) in self.vertices.iter().enumerate() {
            let p = v.pos();
            if !p.is_finite() {
                let nid = new_verts.len() as u32;
                new_verts.push(v);
                next_in_cell.push(usize::MAX);
                remap[old_idx] = nid;
                continue;
            }
            let cx = (p.x as f64 * inv_cell).floor() as i64;
            let cy = (p.y as f64 * inv_cell).floor() as i64;
            let cz = (p.z as f64 * inv_cell).floor() as i64;

            let mut found: Option<usize> = None;
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(head) = grid.get((cx + dx, cy + dy, cz + dz)) {
                            let mut cand_idx = head;
                            while cand_idx != usize::MAX {
                                let cp = new_verts[cand_idx].pos();
                                let ddx = p.x as f64 - cp.x as f64;
                                let ddy = p.y as f64 - cp.y as f64;
                                let ddz = p.z as f64 - cp.z as f64;
                                if ddx * ddx + ddy * ddy + ddz * ddz <= eps2 {
                                    found = Some(cand_idx);
                                    break 'search;
                                }
                                cand_idx = next_in_cell[cand_idx];
                            }
                        }
                    }
                }
            }

            if let Some(target_idx) = found {
                remap[old_idx] = target_idx as u32;
            } else {
                let nid = new_verts.len();
                new_verts.push(v);
                let prev = grid.insert((cx, cy, cz), nid).unwrap_or(usize::MAX);
                next_in_cell.push(prev);
                remap[old_idx] = nid as u32;
            }
        }

        let welded = self.vertices.len().saturating_sub(new_verts.len());
        if welded > 0 {
            let old_len = self.vertices.len();
            self.vertices = new_verts;
            for idx in &mut self.indices {
                let i = *idx as usize;
                if i < old_len {
                    *idx = remap[i];
                }
            }
            self.bump_generation();
        }
        welded
    }

    /// Filter out triangles with out-of-bounds indices, duplicate indices, non-finite vertices,
    /// or area `<= area_eps` (collinear / zero-area slivers). Returns removed triangle count.
    pub fn remove_degenerate_triangles(&mut self, area_eps: f32) -> usize {
        let eps = if area_eps.is_finite() && area_eps >= 0.0 {
            area_eps as f64
        } else {
            1e-10
        };
        let min_cross_sq = (2.0 * eps) * (2.0 * eps);
        let orig_tris = self.indices.len() / 3;
        let v_len = self.vertices.len();
        let mut clean_indices = Vec::with_capacity(self.indices.len());
        let mut removed = 0usize;

        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= v_len || i1 >= v_len || i2 >= v_len || i0 == i1 || i1 == i2 || i2 == i0 {
                removed += 1;
                continue;
            }
            let p0 = self.vertices[i0].pos();
            let p1 = self.vertices[i1].pos();
            let p2 = self.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                removed += 1;
                continue;
            }
            let e1 = [
                p1.x as f64 - p0.x as f64,
                p1.y as f64 - p0.y as f64,
                p1.z as f64 - p0.z as f64,
            ];
            let e2 = [
                p2.x as f64 - p0.x as f64,
                p2.y as f64 - p0.y as f64,
                p2.z as f64 - p0.z as f64,
            ];
            let cx = e1[1] * e2[2] - e1[2] * e2[1];
            let cy = e1[2] * e2[0] - e1[0] * e2[2];
            let cz = e1[0] * e2[1] - e1[1] * e2[0];
            let cross_sq = cx * cx + cy * cy + cz * cz;
            if !cross_sq.is_finite() || cross_sq <= min_cross_sq {
                removed += 1;
                continue;
            }
            clean_indices.extend_from_slice(tri);
        }

        let had_trailing = !self.indices.len().is_multiple_of(3);
        if removed > 0 || had_trailing {
            self.indices = clean_indices;
            self.bump_generation();
        }
        debug_assert_eq!(orig_tris - removed, self.indices.len() / 3);
        removed
    }

    /// Remove unreferenced and non-finite vertices, compacting vertex indices tightly.
    pub fn compact_vertices(&mut self) -> usize {
        if self.vertices.is_empty() {
            return 0;
        }
        let mut used = vec![false; self.vertices.len()];
        for &idx in &self.indices {
            if let Some(flag) = used.get_mut(idx as usize) {
                *flag = true;
            }
        }
        let mut new_verts = Vec::with_capacity(self.vertices.len());
        let mut remap = vec![u32::MAX; self.vertices.len()];
        for (i, &v) in self.vertices.iter().enumerate() {
            if used[i] && v.pos().is_finite() {
                remap[i] = new_verts.len() as u32;
                new_verts.push(v);
            }
        }
        let removed = self.vertices.len().saturating_sub(new_verts.len());
        if removed > 0 {
            let mut valid_indices = Vec::with_capacity(self.indices.len());
            for tri in self.indices.chunks_exact(3) {
                let r0 = remap.get(tri[0] as usize).copied().unwrap_or(u32::MAX);
                let r1 = remap.get(tri[1] as usize).copied().unwrap_or(u32::MAX);
                let r2 = remap.get(tri[2] as usize).copied().unwrap_or(u32::MAX);
                if r0 != u32::MAX && r1 != u32::MAX && r2 != u32::MAX {
                    valid_indices.extend_from_slice(&[r0, r1, r2]);
                }
            }
            self.vertices = new_verts;
            self.indices = valid_indices;
            self.bump_generation();
        }
        removed
    }

    /// Production mesh hygiene pipeline:
    /// strip degenerate/non-finite triangles -> weld vertices -> strip newly collapsed slivers ->
    /// compact unused/non-finite vertices -> verify outward winding & finite normals.
    pub fn clean_mesh(&mut self, weld_eps: f32, area_eps: f32) -> MeshCleanReport {
        let mut removed_degen = self.remove_degenerate_triangles(area_eps);
        let welded = self.weld_vertices(weld_eps);
        removed_degen += self.remove_degenerate_triangles(area_eps);
        let removed_unused = self.compact_vertices();
        let flipped = self.recalculate_normals_outward();

        MeshCleanReport {
            welded_vertices: welded,
            removed_degenerate_triangles: removed_degen,
            removed_unused_or_non_finite_vertices: removed_unused,
            flipped_inward_winding: flipped,
            remaining_vertices: self.vertices.len(),
            remaining_triangles: self.triangle_count(),
        }
    }

    /// Recompute flat faceted normals (splits shared vertices per triangle).
    pub fn make_flat_shaded(&mut self) {
        let mut new_verts = Vec::with_capacity(self.indices.len());
        let mut new_indices = Vec::with_capacity(self.indices.len());
        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.vertices.len() || i1 >= self.vertices.len() || i2 >= self.vertices.len()
            {
                continue;
            }
            let mut v0 = self.vertices[i0];
            let mut v1 = self.vertices[i1];
            let mut v2 = self.vertices[i2];
            let n = safe_normalize_vec3((v1.pos() - v0.pos()).cross(v2.pos() - v0.pos()), Vec3::Y)
                .to_array();
            v0.normal = n;
            v1.normal = n;
            v2.normal = n;
            let base = new_verts.len() as u32;
            new_verts.push(v0);
            new_verts.push(v1);
            new_verts.push(v2);
            new_indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
        self.vertices = new_verts;
        self.indices = new_indices;
        self.recompute_tangents();
        self.bump_generation();
    }

    /// Lengyel's MikkTSpace-style tangent generation from UVs and normals.
    pub fn recompute_tangents(&mut self) {
        let n_verts = self.vertices.len();
        let mut tan1 = vec![Vec3::ZERO; n_verts];
        let mut tan2 = vec![Vec3::ZERO; n_verts];

        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= n_verts || i1 >= n_verts || i2 >= n_verts {
                continue;
            }
            let v0 = self.vertices[i0].pos();
            let v1 = self.vertices[i1].pos();
            let v2 = self.vertices[i2].pos();
            let w0 = Vec2::from_array(self.vertices[i0].uv);
            let w1 = Vec2::from_array(self.vertices[i1].uv);
            let w2 = Vec2::from_array(self.vertices[i2].uv);
            if !v0.is_finite()
                || !v1.is_finite()
                || !v2.is_finite()
                || !w0.is_finite()
                || !w1.is_finite()
                || !w2.is_finite()
            {
                continue;
            }

            let e1 = v1 - v0;
            let e2 = v2 - v0;
            let d1 = w1 - w0;
            let d2 = w2 - w0;

            let det = d1.x * d2.y - d2.x * d1.y;
            if !det.is_finite() || det.abs() < 1e-8 {
                continue;
            }
            let r = 1.0 / det;
            let sdir = (e1 * d2.y - e2 * d1.y) * r;
            let tdir = (e2 * d1.x - e1 * d2.x) * r;
            if !sdir.is_finite() || !tdir.is_finite() {
                continue;
            }

            tan1[i0] += sdir;
            tan1[i1] += sdir;
            tan1[i2] += sdir;
            tan2[i0] += tdir;
            tan2[i1] += tdir;
            tan2[i2] += tdir;
        }

        for i in 0..n_verts {
            let n = safe_normalize_vec3(self.vertices[i].norm(), Vec3::Y);
            let t = tan1[i];
            let ortho = safe_normalize_vec3(t - n * n.dot(t), Vec3::ZERO);
            if ortho.length_squared() < 1e-6 {
                let up = if n.y.abs() < 0.99 { Vec3::Y } else { Vec3::X };
                let fallback = safe_normalize_vec3(up.cross(n), Vec3::X);
                self.vertices[i].tangent = [fallback.x, fallback.y, fallback.z, 1.0];
            } else {
                let handedness = if n.cross(t).dot(tan2[i]) < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                self.vertices[i].tangent = [ortho.x, ortho.y, ortho.z, handedness];
            }
        }
    }

    /// Flip triangle winding and invert normals.
    pub fn flip_normals(&mut self) {
        for tri in self.indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
        for v in &mut self.vertices {
            let n = safe_normalize_vec3(v.norm(), Vec3::Y);
            v.normal = [-n.x, -n.y, -n.z];
        }
        self.recompute_tangents();
        self.bump_generation();
    }

    /// Apply an affine matrix to all vertices & normals in place.
    pub fn transform_in_place(&mut self, mat: Mat4) {
        let det = mat.determinant();
        let normal_mat = if det.is_finite() && det.abs() > 1e-10 {
            mat.inverse().transpose()
        } else {
            Mat4::IDENTITY
        };
        for v in &mut self.vertices {
            let p = mat.transform_point3(v.pos());
            let n = safe_normalize_vec3(normal_mat.transform_vector3(v.norm()), Vec3::Y);
            if p.is_finite() {
                v.position = p.to_array();
            }
            v.normal = n.to_array();
        }
        if det < 0.0 {
            for tri in self.indices.chunks_exact_mut(3) {
                tri.swap(1, 2);
            }
        }
        self.recompute_tangents();
        self.bump_generation();
    }

    /// Return a transformed copy of this mesh.
    pub fn transformed(&self, mat: Mat4) -> Self {
        let mut copy = self.clone();
        copy.transform_in_place(mat);
        copy
    }

    /// Append another mesh's geometry into this mesh.
    pub fn append(&mut self, other: &TriMesh) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices
            .extend(other.indices.iter().map(|&idx| idx + base));
        self.bump_generation();
    }

    /// Merge multiple meshes into a single combined `TriMesh`.
    pub fn merge_all<'a>(meshes: impl IntoIterator<Item = &'a TriMesh>) -> Self {
        let mut out = Self::new();
        for m in meshes {
            out.append(m);
        }
        out
    }

    /// Detailed mesh topology diagnostics: counts boundary edges, non-manifold edges (>=3 faces),
    /// degenerate triangles, non-finite vertices, and out-of-bounds indices without panicking.
    pub fn topology_diagnostics(&self) -> TopologyReport {
        let non_finite_vertices = self
            .vertices
            .iter()
            .filter(|v| !v.pos().is_finite())
            .count();

        let quantize = quantize_pos_1e5;
        let mut verts = SpatialGridIndex::new();
        let mut edge_counts = SpatialGridIndex::new();
        let mut degenerate_triangles = 0usize;
        let mut out_of_bounds_indices = 0usize;

        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.vertices.len() || i1 >= self.vertices.len() || i2 >= self.vertices.len()
            {
                out_of_bounds_indices += 1;
                degenerate_triangles += 1;
                continue;
            }
            if i0 == i1 || i1 == i2 || i2 == i0 {
                degenerate_triangles += 1;
                continue;
            }
            let p0 = self.vertices[i0].pos();
            let p1 = self.vertices[i1].pos();
            let p2 = self.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                degenerate_triangles += 1;
                continue;
            }
            let e1 = [
                p1.x as f64 - p0.x as f64,
                p1.y as f64 - p0.y as f64,
                p1.z as f64 - p0.z as f64,
            ];
            let e2 = [
                p2.x as f64 - p0.x as f64,
                p2.y as f64 - p0.y as f64,
                p2.z as f64 - p0.z as f64,
            ];
            let cx = e1[1] * e2[2] - e1[2] * e2[1];
            let cy = e1[2] * e2[0] - e1[0] * e2[2];
            let cz = e1[0] * e2[1] - e1[1] * e2[0];
            let cross_sq = cx * cx + cy * cy + cz * cz;
            if !cross_sq.is_finite() || cross_sq < 1e-18 {
                degenerate_triangles += 1;
                continue;
            }
            let q = [quantize(p0), quantize(p1), quantize(p2)];
            if q[0] == q[1] || q[1] == q[2] || q[2] == q[0] {
                degenerate_triangles += 1;
                continue;
            }
            let mut v = [0usize; 3];
            for k in 0..3 {
                let next_id = verts.len();
                v[k] = verts.entry_or_insert(q[k], next_id).0;
            }
            for (a, b) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
                let key = if a < b { (a as i64, b as i64, 0) } else { (b as i64, a as i64, 0) };
                edge_counts.increment(key);
            }
        }

        let mut boundary_edges = 0usize;
        let mut non_manifold_edges = 0usize;
        for count in edge_counts.values() {
            if count == 1 {
                boundary_edges += 1;
            } else if count > 2 {
                non_manifold_edges += 1;
            }
        }

        TopologyReport {
            vertex_count: self.vertices.len(),
            triangle_count: self.triangle_count(),
            boundary_edges,
            non_manifold_edges,
            degenerate_triangles,
            non_finite_vertices,
            out_of_bounds_indices,
        }
    }

    /// Inspect mesh edge topology by quantized spatial vertex keys so split UV seams
    /// still count cleanly as shared geometric edges.
    pub fn topology_stats(&self) -> MeshTopologyStats {
        let diag = self.topology_diagnostics();
        MeshTopologyStats {
            vertex_count: diag.vertex_count,
            triangle_count: diag.triangle_count,
            boundary_edges: diag.boundary_edges,
            non_manifold_edges: diag.non_manifold_edges,
            degenerate_triangles: diag.degenerate_triangles,
        }
    }
}

#[inline]
fn quantize_pos_1e5(p: Vec3) -> (i64, i64, i64) {
    (
        (p.x as f64 * 1e5).round().clamp(-1e15, 1e15) as i64,
        (p.y as f64 * 1e5).round().clamp(-1e15, 1e15) as i64,
        (p.z as f64 * 1e5).round().clamp(-1e15, 1e15) as i64,
    )
}

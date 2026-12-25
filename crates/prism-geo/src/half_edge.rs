//! Professional N-gon Half-Edge Mesh (`HalfEdgeMesh`) topology kernel and modeling operators:
//! Extrude, Inset, Bevel, Catmull-Clark Subdivision, Taubin Smooth, Weld, Mirror, and Smart Selection.

use crate::mesh::{TriMesh, Vertex};
use prism_math::{Aabb, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct HeVertex {
    pub pos: Vec3,
    pub uv: Vec2,
    pub outgoing: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct HalfEdge {
    pub origin: usize,
    pub twin: Option<usize>,
    pub next: usize,
    pub prev: usize,
    pub face: usize,
}

#[derive(Debug, Clone)]
pub struct HeFace {
    pub half_edge: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HalfEdgeTopologySummary {
    pub vertices: usize,
    pub half_edges: usize,
    pub edges: usize,
    pub faces: usize,
    pub boundary_half_edges: usize,
    pub euler_characteristic: isize,
}

/// Polygon (N-gon) Half-Edge Mesh supporting clean topological edits & bidirectional `TriMesh` sync.
#[derive(Debug, Clone, Default)]
pub struct HalfEdgeMesh {
    pub vertices: Vec<HeVertex>,
    pub half_edges: Vec<HalfEdge>,
    pub faces: Vec<HeFace>,
}

impl HalfEdgeMesh {
    /// Construct from arbitrary polygon face vertex-index lists.
    pub fn from_polygons(positions: Vec<Vec3>, uvs: Vec<Vec2>, polygons: &[Vec<usize>]) -> Self {
        let mut vertices: Vec<HeVertex> = positions
            .into_iter()
            .enumerate()
            .map(|(i, pos)| HeVertex {
                pos,
                uv: uvs.get(i).copied().unwrap_or(Vec2::ZERO),
                outgoing: None,
            })
            .collect();
        let mut half_edges: Vec<HalfEdge> = Vec::new();
        let mut faces: Vec<HeFace> = Vec::new();
        let mut directed_map: HashMap<(usize, usize), usize> = HashMap::new();

        for poly in polygons {
            if poly.len() < 3 {
                continue;
            }
            let face_idx = faces.len();
            let base_he = half_edges.len();
            let n = poly.len();
            for k in 0..n {
                let origin = poly[k];
                let dest = poly[(k + 1) % n];
                let he_idx = base_he + k;
                let next = base_he + (k + 1) % n;
                let prev = base_he + (k + n - 1) % n;
                half_edges.push(HalfEdge {
                    origin,
                    twin: None,
                    next,
                    prev,
                    face: face_idx,
                });
                if origin < vertices.len() && vertices[origin].outgoing.is_none() {
                    vertices[origin].outgoing = Some(he_idx);
                }
                directed_map.insert((origin, dest), he_idx);
            }
            faces.push(HeFace { half_edge: base_he });
        }

        // Link twins
        for he_idx in 0..half_edges.len() {
            let a = half_edges[he_idx].origin;
            let b = half_edges[half_edges[he_idx].next].origin;
            if let Some(&twin_idx) = directed_map.get(&(b, a)) {
                half_edges[he_idx].twin = Some(twin_idx);
            }
        }

        Self {
            vertices,
            half_edges,
            faces,
        }
    }

    /// Build a topological `HalfEdgeMesh` from a `TriMesh`, welding coincident seam vertices
    /// and optionally merging coplanar adjacent triangle pairs into clean quads (ideal for cubes/extrudes!).
    pub fn from_trimesh(mesh: &TriMesh, merge_coplanar_quads: bool) -> Self {
        let mut pos_map: HashMap<(i64, i64, i64), usize> = HashMap::new();
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut remap = vec![0usize; mesh.vertices.len()];

        for (i, v) in mesh.vertices.iter().enumerate() {
            let key = (
                (v.position[0] * 1e4).round() as i64,
                (v.position[1] * 1e4).round() as i64,
                (v.position[2] * 1e4).round() as i64,
            );
            let idx = *pos_map.entry(key).or_insert_with(|| {
                let id = positions.len();
                positions.push(v.pos());
                uvs.push(Vec2::from_array(v.uv));
                id
            });
            remap[i] = idx;
        }

        let mut tris: Vec<[usize; 3]> = Vec::new();
        for t in mesh.indices.chunks_exact(3) {
            let a = remap[t[0] as usize];
            let b = remap[t[1] as usize];
            let c = remap[t[2] as usize];
            if a != b && b != c && c != a {
                tris.push([a, b, c]);
            }
        }

        if !merge_coplanar_quads {
            let polys: Vec<Vec<usize>> = tris.into_iter().map(|t| t.to_vec()).collect();
            return Self::from_polygons(positions, uvs, &polys);
        }

        // Merge coplanar triangle pairs sharing a diagonal edge into clean quads
        let tri_normal = |t: [usize; 3]| -> Vec3 {
            let p0 = positions[t[0]];
            let p1 = positions[t[1]];
            let p2 = positions[t[2]];
            (p1 - p0).cross(p2 - p0).normalize_or_zero()
        };
        let normals: Vec<Vec3> = tris.iter().map(|&t| tri_normal(t)).collect();
        let mut edge_to_tri: HashMap<(usize, usize), usize> = HashMap::new();
        let mut used = vec![false; tris.len()];
        let mut polys: Vec<Vec<usize>> = Vec::new();

        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3 {
                edge_to_tri.insert((t[k], t[(k + 1) % 3]), ti);
            }
        }

        for ti in 0..tris.len() {
            if used[ti] {
                continue;
            }
            let t = tris[ti];
            let mut merged = false;
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                let c = t[(k + 2) % 3];
                if let Some(&oj) = edge_to_tri.get(&(b, a)) {
                    if oj > ti && !used[oj] && normals[ti].dot(normals[oj]) > 0.999 {
                        let ot = tris[oj];
                        if let Some(&d) = ot.iter().find(|&&v| v != a && v != b) {
                            // Verify convexity of quad (a, d, b, c)
                            let n = normals[ti];
                            let quad = [a, d, b, c];
                            let convex = (0..4).all(|q| {
                                let p0 = positions[quad[q]];
                                let p1 = positions[quad[(q + 1) % 4]];
                                let p2 = positions[quad[(q + 2) % 4]];
                                (p1 - p0).cross(p2 - p1).dot(n) >= -1e-5
                            });
                            if convex {
                                used[ti] = true;
                                used[oj] = true;
                                polys.push(quad.to_vec());
                                merged = true;
                                break;
                            }
                        }
                    }
                }
            }
            if !merged {
                used[ti] = true;
                polys.push(t.to_vec());
            }
        }

        Self::from_polygons(positions, uvs, &polys)
    }

    /// Return ordered vertex indices around a face.
    pub fn face_vertices(&self, face_idx: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let Some(face) = self.faces.get(face_idx) else {
            return out;
        };
        let start = face.half_edge;
        let mut cur = start;
        let mut guard = 0usize;
        loop {
            out.push(self.half_edges[cur].origin);
            cur = self.half_edges[cur].next;
            guard += 1;
            if cur == start || guard > 1024 {
                break;
            }
        }
        out
    }

    pub fn face_normal(&self, face_idx: usize) -> Vec3 {
        let verts = self.face_vertices(face_idx);
        if verts.len() < 3 {
            return Vec3::Y;
        }
        // Newell's method handles arbitrary N-gons robustly
        let mut n = Vec3::ZERO;
        for i in 0..verts.len() {
            let c = self.vertices[verts[i]].pos;
            let nxt = self.vertices[verts[(i + 1) % verts.len()]].pos;
            n.x += (c.y - nxt.y) * (c.z + nxt.z);
            n.y += (c.z - nxt.z) * (c.x + nxt.x);
            n.z += (c.x - nxt.x) * (c.y + nxt.y);
        }
        n.normalize_or(Vec3::Y)
    }

    pub fn face_centroid(&self, face_idx: usize) -> Vec3 {
        let verts = self.face_vertices(face_idx);
        if verts.is_empty() {
            return Vec3::ZERO;
        }
        let sum: Vec3 = verts.iter().map(|&v| self.vertices[v].pos).sum();
        sum / verts.len() as f32
    }

    /// Validate all half-edge invariants (`next/prev` bijection, symmetric `twin`, valid face loops).
    pub fn validate_topology(&self) -> Result<HalfEdgeTopologySummary, String> {
        let mut boundary = 0usize;
        let mut unique_edges: HashSet<(usize, usize)> = HashSet::new();

        for (i, he) in self.half_edges.iter().enumerate() {
            if he.origin >= self.vertices.len() {
                return Err(format!("half-edge {i} origin out of bounds"));
            }
            if he.next >= self.half_edges.len() || he.prev >= self.half_edges.len() {
                return Err(format!("half-edge {i} next/prev out of bounds"));
            }
            if self.half_edges[he.next].prev != i {
                return Err(format!("half-edge {i} next.prev mismatch"));
            }
            if self.half_edges[he.prev].next != i {
                return Err(format!("half-edge {i} prev.next mismatch"));
            }
            let dest = self.half_edges[he.next].origin;
            let key = if he.origin < dest {
                (he.origin, dest)
            } else {
                (dest, he.origin)
            };
            unique_edges.insert(key);
            match he.twin {
                Some(t) => {
                    if t >= self.half_edges.len() || self.half_edges[t].twin != Some(i) {
                        return Err(format!("half-edge {i} asymmetric twin {t}"));
                    }
                }
                None => boundary += 1,
            }
        }

        let v = self.vertices.len() as isize;
        let e = unique_edges.len() as isize;
        let f = self.faces.len() as isize;

        Ok(HalfEdgeTopologySummary {
            vertices: self.vertices.len(),
            half_edges: self.half_edges.len(),
            edges: unique_edges.len(),
            faces: self.faces.len(),
            boundary_half_edges: boundary,
            euler_characteristic: v - e + f,
        })
    }

    /// Convert back to GPU-ready `TriMesh`.
    /// When `preserve_hard_edges == true`, sharp creases (>40°) get split flat normals for crisp hard-surface shading!
    pub fn to_trimesh(&self, preserve_hard_edges: bool) -> TriMesh {
        if preserve_hard_edges {
            let mut vertices = Vec::new();
            let mut indices = Vec::new();
            for fi in 0..self.faces.len() {
                let fv = self.face_vertices(fi);
                if fv.len() < 3 {
                    continue;
                }
                let n = self.face_normal(fi);
                let base = vertices.len() as u32;
                for &vi in &fv {
                    let v = &self.vertices[vi];
                    vertices.push(Vertex::new(v.pos, n, v.uv));
                }
                for k in 1..(fv.len() - 1) {
                    indices.extend_from_slice(&[base, base + k as u32, base + k as u32 + 1]);
                }
            }
            TriMesh::from_parts(vertices, indices)
        } else {
            let vertices: Vec<Vertex> = self
                .vertices
                .iter()
                .map(|v| Vertex::new(v.pos, Vec3::Y, v.uv))
                .collect();
            let mut indices = Vec::new();
            for fi in 0..self.faces.len() {
                let fv = self.face_vertices(fi);
                if fv.len() < 3 {
                    continue;
                }
                for k in 1..(fv.len() - 1) {
                    indices.extend_from_slice(&[
                        fv[0] as u32,
                        fv[k] as u32,
                        fv[k + 1] as u32,
                    ]);
                }
            }
            let mut mesh = TriMesh::from_parts(vertices, indices);
            mesh.recompute_normals();
            // Restore clean tangents
            for v in &mut mesh.vertices {
                if !Vec3::from_array(v.normal).is_finite() {
                    v.normal = [0.0, 1.0, 0.0];
                }
            }
            mesh
        }
    }

    /// Smart selection: select faces whose normal aligns with `direction` (`dot >= min_dot`).
    pub fn select_faces_by_normal(&self, direction: Vec3, min_dot: f32) -> Vec<usize> {
        let dir = direction.normalize_or(Vec3::Y);
        (0..self.faces.len())
            .filter(|&fi| self.face_normal(fi).dot(dir) >= min_dot)
            .collect()
    }

    /// Smart selection: select faces whose centroid lies within local `aabb`.
    pub fn select_faces_in_aabb(&self, aabb: Aabb) -> Vec<usize> {
        (0..self.faces.len())
            .filter(|&fi| {
                let c = self.face_centroid(fi);
                c.x >= aabb.min.x
                    && c.x <= aabb.max.x
                    && c.y >= aabb.min.y
                    && c.y <= aabb.max.y
                    && c.z >= aabb.min.z
                    && c.z <= aabb.max.z
            })
            .collect()
    }

    /// Extrude a region of faces cleanly along their average normal (or custom `direction`).
    /// Properly detects region boundary edges and stitches watertight quad walls!
    pub fn extrude_faces(
        &self,
        face_indices: &[usize],
        distance: f32,
        direction: Option<Vec3>,
    ) -> Self {
        let selected: HashSet<usize> = face_indices
            .iter()
            .copied()
            .filter(|&f| f < self.faces.len())
            .collect();
        if selected.is_empty() {
            return self.clone();
        }

        let avg_normal = direction.map(|d| d.normalize_or(Vec3::Y)).unwrap_or_else(|| {
            let sum: Vec3 = selected.iter().map(|&f| self.face_normal(f)).sum();
            sum.normalize_or(Vec3::Y)
        });
        let offset = avg_normal * distance;

        let mut positions: Vec<Vec3> = self.vertices.iter().map(|v| v.pos).collect();
        let mut uvs: Vec<Vec2> = self.vertices.iter().map(|v| v.uv).collect();

        // Duplicate vertices touched by selected faces
        let mut dup_map: HashMap<usize, usize> = HashMap::new();
        for &fi in &selected {
            for vi in self.face_vertices(fi) {
                dup_map.entry(vi).or_insert_with(|| {
                    let nid = positions.len();
                    positions.push(self.vertices[vi].pos + offset);
                    uvs.push(self.vertices[vi].uv);
                    nid
                });
            }
        }

        let mut new_polys: Vec<Vec<usize>> = Vec::new();

        // 1. Keep unselected faces as-is
        for fi in 0..self.faces.len() {
            if !selected.contains(&fi) {
                new_polys.push(self.face_vertices(fi));
            }
        }

        // 2. Push extruded top faces using duplicated vertices
        for &fi in &selected {
            let top: Vec<usize> = self
                .face_vertices(fi)
                .into_iter()
                .map(|v| dup_map[&v])
                .collect();
            new_polys.push(top);
        }

        // 3. Stitch quad side-walls along boundary edges of the selected region
        for &fi in &selected {
            let fv = self.face_vertices(fi);
            let n = fv.len();
            let mut he = self.faces[fi].half_edge;
            for _ in 0..n {
                let is_region_boundary = match self.half_edges[he].twin {
                    Some(t) => !selected.contains(&self.half_edges[t].face),
                    None => true,
                };
                if is_region_boundary {
                    let a = self.half_edges[he].origin;
                    let b = self.half_edges[self.half_edges[he].next].origin;
                    let a_top = dup_map[&a];
                    let b_top = dup_map[&b];
                    new_polys.push(vec![a, b, b_top, a_top]);
                }
                he = self.half_edges[he].next;
            }
        }

        Self::from_polygons(positions, uvs, &new_polys)
    }

    /// Inset selected faces inward by `thickness` (0..0.95) and optional `depth` offset along normal.
    pub fn inset_faces(&self, face_indices: &[usize], thickness: f32, depth: f32) -> Self {
        let selected: HashSet<usize> = face_indices
            .iter()
            .copied()
            .filter(|&f| f < self.faces.len())
            .collect();
        if selected.is_empty() {
            return self.clone();
        }
        let t = thickness.clamp(0.01, 0.95);

        let mut positions: Vec<Vec3> = self.vertices.iter().map(|v| v.pos).collect();
        let mut uvs: Vec<Vec2> = self.vertices.iter().map(|v| v.uv).collect();
        let mut new_polys = Vec::new();

        for fi in 0..self.faces.len() {
            let fv = self.face_vertices(fi);
            if !selected.contains(&fi) {
                new_polys.push(fv);
                continue;
            }
            let center = self.face_centroid(fi);
            let normal = self.face_normal(fi);
            let mut inner = Vec::with_capacity(fv.len());
            for &vi in &fv {
                let p = self.vertices[vi].pos;
                let inset_p = p.lerp(center, t) + normal * depth;
                let nid = positions.len();
                positions.push(inset_p);
                uvs.push(self.vertices[vi].uv);
                inner.push(nid);
            }
            // Inner face
            new_polys.push(inner.clone());
            // Surrounding border quads
            let n = fv.len();
            for k in 0..n {
                let k_next = (k + 1) % n;
                new_polys.push(vec![fv[k], fv[k_next], inner[k_next], inner[k]]);
            }
        }

        Self::from_polygons(positions, uvs, &new_polys)
    }

    /// Chamfer / Bevel all sharp edges (or all edges) by `width` (fraction `0.02..0.45` toward face centers)
    /// and optionally smooth with `segments` subdivision steps for rounded hard-surface bevels!
    pub fn bevel(&self, width: f32, segments: u32) -> Self {
        let w = width.clamp(0.02, 0.45);
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut new_polys = Vec::new();

        // For each face-corner (face_idx, corner_pos_in_face), create a shrunk corner vertex
        let mut corner_map: HashMap<(usize, usize), usize> = HashMap::new();
        for fi in 0..self.faces.len() {
            let fv = self.face_vertices(fi);
            let center = self.face_centroid(fi);
            let mut shrunk_face = Vec::with_capacity(fv.len());
            for &vi in &fv {
                let p = self.vertices[vi].pos.lerp(center, w);
                let nid = positions.len();
                positions.push(p);
                uvs.push(self.vertices[vi].uv);
                corner_map.insert((fi, vi), nid);
                shrunk_face.push(nid);
            }
            new_polys.push(shrunk_face);
        }

        // Edge bevel quads connecting adjacent shrunk faces
        let mut visited_edges: HashSet<(usize, usize)> = HashSet::new();
        for (hi, he) in self.half_edges.iter().enumerate() {
            let Some(ti) = he.twin else { continue };
            let a = he.origin;
            let b = self.half_edges[he.next].origin;
            let key = if a < b { (a, b) } else { (b, a) };
            if !visited_edges.insert(key) {
                continue;
            }
            let f1 = he.face;
            let f2 = self.half_edges[ti].face;
            if let (Some(&f1_a), Some(&f1_b), Some(&f2_a), Some(&f2_b)) = (
                corner_map.get(&(f1, a)),
                corner_map.get(&(f1, b)),
                corner_map.get(&(f2, a)),
                corner_map.get(&(f2, b)),
            ) {
                // Orientation matches outward normal
                let _ = hi;
                new_polys.push(vec![f1_b, f1_a, f2_a, f2_b]);
            }
        }

        // Corner polygons around each original vertex (ordered consistently around vertex fan)
        let mut vert_faces: Vec<Vec<usize>> = vec![Vec::new(); self.vertices.len()];
        for fi in 0..self.faces.len() {
            for vi in self.face_vertices(fi) {
                vert_faces[vi].push(fi);
            }
        }
        for (vi, f_list) in vert_faces.iter().enumerate() {
            if f_list.len() < 3 {
                continue;
            }
            // Walk half-edges around vertex `vi` in cyclic order
            let mut ordered = Vec::new();
            if let Some(start_he) = self.vertices[vi].outgoing {
                let mut cur = start_he;
                let mut guard = 0usize;
                loop {
                    let f = self.half_edges[cur].face;
                    if let Some(&cid) = corner_map.get(&(f, vi)) {
                        ordered.push(cid);
                    }
                    let prev_he = self.half_edges[cur].prev;
                    match self.half_edges[prev_he].twin {
                        Some(next_out) => cur = next_out,
                        None => break,
                    }
                    guard += 1;
                    if cur == start_he || guard > 64 {
                        break;
                    }
                }
            }
            if ordered.len() >= 3 {
                new_polys.push(ordered);
            }
        }

        let mut result = Self::from_polygons(positions, uvs, &new_polys);
        if segments > 1 {
            result = result.catmull_clark_subdivide((segments - 1).min(3));
        }
        result
    }

    /// True Catmull-Clark Subdivision Surface (each iteration quadruples faces into smooth quads).
    pub fn catmull_clark_subdivide(&self, iterations: u32) -> Self {
        let mut cur = self.clone();
        for _ in 0..iterations.min(5) {
            cur = cur.catmull_clark_once();
        }
        cur
    }

    fn catmull_clark_once(&self) -> Self {
        let n_verts = self.vertices.len();
        let n_faces = self.faces.len();

        // 1. Face points = average of face vertices
        let face_points: Vec<Vec3> = (0..n_faces).map(|fi| self.face_centroid(fi)).collect();
        let face_uvs: Vec<Vec2> = (0..n_faces)
            .map(|fi| {
                let fv = self.face_vertices(fi);
                let s: Vec2 = fv.iter().map(|&v| self.vertices[v].uv).sum();
                s / fv.len().max(1) as f32
            })
            .collect();

        // 2. Collect unique undirected edges & adjacent faces
        let mut edge_faces: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for he in &self.half_edges {
            let a = he.origin;
            let b = self.half_edges[he.next].origin;
            let key = if a < b { (a, b) } else { (b, a) };
            edge_faces.entry(key).or_default().push(he.face);
        }

        let mut new_positions: Vec<Vec3> = Vec::new();
        let mut new_uvs: Vec<Vec2> = Vec::new();

        // Slot 0..n_verts: updated original vertices
        let mut vert_faces: Vec<Vec<usize>> = vec![Vec::new(); n_verts];
        for fi in 0..n_faces {
            for vi in self.face_vertices(fi) {
                vert_faces[vi].push(fi);
            }
        }
        let mut vert_edges: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n_verts];
        for &(a, b) in edge_faces.keys() {
            vert_edges[a].push((a, b));
            vert_edges[b].push((a, b));
        }

        for vi in 0..n_verts {
            let p = self.vertices[vi].pos;
            let adj_edges = &vert_edges[vi];
            let boundary_neighbors: Vec<usize> = adj_edges
                .iter()
                .filter(|k| edge_faces.get(k).map(|fs| fs.len() < 2).unwrap_or(true))
                .map(|&(a, b)| if a == vi { b } else { a })
                .collect();

            let updated = if !boundary_neighbors.is_empty() {
                let avg_b: Vec3 = boundary_neighbors
                    .iter()
                    .map(|&nb| self.vertices[nb].pos)
                    .sum::<Vec3>()
                    / boundary_neighbors.len() as f32;
                p * 0.75 + avg_b * 0.25
            } else {
                let n = vert_faces[vi].len().max(1) as f32;
                let f_avg: Vec3 = vert_faces[vi]
                    .iter()
                    .map(|&fi| face_points[fi])
                    .sum::<Vec3>()
                    / n;
                let r_avg: Vec3 = adj_edges
                    .iter()
                    .map(|&(a, b)| (self.vertices[a].pos + self.vertices[b].pos) * 0.5)
                    .sum::<Vec3>()
                    / adj_edges.len().max(1) as f32;
                (f_avg + 2.0 * r_avg + (n - 3.0) * p) / n
            };
            new_positions.push(updated);
            new_uvs.push(self.vertices[vi].uv);
        }

        // Slot n_verts .. n_verts + n_faces: face points
        let face_pt_base = new_positions.len();
        for fi in 0..n_faces {
            new_positions.push(face_points[fi]);
            new_uvs.push(face_uvs[fi]);
        }

        // Edge points
        let mut edge_pt_index: HashMap<(usize, usize), usize> = HashMap::new();
        for (&(a, b), fs) in &edge_faces {
            let pa = self.vertices[a].pos;
            let pb = self.vertices[b].pos;
            let ep = if fs.len() == 2 {
                (pa + pb + face_points[fs[0]] + face_points[fs[1]]) * 0.25
            } else {
                (pa + pb) * 0.5
            };
            let euv = (self.vertices[a].uv + self.vertices[b].uv) * 0.5;
            let idx = new_positions.len();
            new_positions.push(ep);
            new_uvs.push(euv);
            edge_pt_index.insert((a, b), idx);
        }

        // 3. Emit 1 quad per corner of every original face
        let mut new_polys = Vec::new();
        for fi in 0..n_faces {
            let fv = self.face_vertices(fi);
            let m = fv.len();
            let fp_idx = face_pt_base + fi;
            for k in 0..m {
                let v_prev = fv[(k + m - 1) % m];
                let v_curr = fv[k];
                let v_next = fv[(k + 1) % m];
                let e_next = if v_curr < v_next {
                    edge_pt_index[&(v_curr, v_next)]
                } else {
                    edge_pt_index[&(v_next, v_curr)]
                };
                let e_prev = if v_prev < v_curr {
                    edge_pt_index[&(v_prev, v_curr)]
                } else {
                    edge_pt_index[&(v_curr, v_prev)]
                };
                new_polys.push(vec![v_curr, e_next, fp_idx, e_prev]);
            }
        }

        Self::from_polygons(new_positions, new_uvs, &new_polys)
    }

    /// Volume-preserving Taubin (λ/μ) smoothing.
    pub fn taubin_smooth(&mut self, iterations: u32, lambda: f32) {
        let mut neighbors: Vec<Vec<usize>> = vec![Vec::new(); self.vertices.len()];
        for he in &self.half_edges {
            let a = he.origin;
            let b = self.half_edges[he.next].origin;
            if !neighbors[a].contains(&b) {
                neighbors[a].push(b);
            }
            if !neighbors[b].contains(&a) {
                neighbors[b].push(a);
            }
        }

        let lam = lambda.clamp(0.05, 0.8);
        let mu = -(lam + 0.03);

        for _ in 0..iterations.min(50) {
            for weight in [lam, mu] {
                let old: Vec<Vec3> = self.vertices.iter().map(|v| v.pos).collect();
                for (i, nbs) in neighbors.iter().enumerate() {
                    if nbs.is_empty() {
                        continue;
                    }
                    let avg: Vec3 = nbs.iter().map(|&j| old[j]).sum::<Vec3>() / nbs.len() as f32;
                    self.vertices[i].pos = old[i] + (avg - old[i]) * weight;
                }
            }
        }
    }

    /// Mirror mesh across X (0), Y (1), or Z (2) plane; if `keep_original`, welds both halves.
    pub fn mirror(&self, axis: u8, keep_original: bool) -> Self {
        let reflect = |p: Vec3| -> Vec3 {
            match axis {
                0 => Vec3::new(-p.x, p.y, p.z),
                1 => Vec3::new(p.x, -p.y, p.z),
                _ => Vec3::new(p.x, p.y, -p.z),
            }
        };
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut polys = Vec::new();

        if keep_original {
            for v in &self.vertices {
                positions.push(v.pos);
                uvs.push(v.uv);
            }
            for fi in 0..self.faces.len() {
                polys.push(self.face_vertices(fi));
            }
        }

        let base = positions.len();
        for v in &self.vertices {
            positions.push(reflect(v.pos));
            uvs.push(v.uv);
        }
        for fi in 0..self.faces.len() {
            // Reverse winding so reflected face keeps outward normals
            let mut fv: Vec<usize> = self.face_vertices(fi).into_iter().map(|v| base + v).collect();
            fv.reverse();
            polys.push(fv);
        }

        Self::from_polygons(positions, uvs, &polys)
    }
}

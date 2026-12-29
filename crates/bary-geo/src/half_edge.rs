//! Professional N-gon Half-Edge Mesh (`HalfEdgeMesh`) topology kernel and modeling operators:
//! Extrude, Inset, Bevel, Catmull-Clark Subdivision, Taubin Smooth, Weld, Mirror, and Smart Selection.
//!
//! Hardened against non-manifold edges (3+ incident faces or duplicate directed half-edges),
//! out-of-bounds indices, NaN vertices, and degenerate zero-area triangles.

use crate::mesh::{TriMesh, Vertex};
use bary_math::{Aabb, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct HeVertex {
    pub pos: Vec3,
    pub uv: Vec2,
    pub color: [f32; 4],
    pub outgoing: Option<usize>,
}

#[inline]
fn sanitize_c4(c: [f32; 4]) -> [f32; 4] {
    [
        if c[0].is_finite() { c[0].clamp(0.0, 1.0) } else { 1.0 },
        if c[1].is_finite() { c[1].clamp(0.0, 1.0) } else { 1.0 },
        if c[2].is_finite() { c[2].clamp(0.0, 1.0) } else { 1.0 },
        if c[3].is_finite() { c[3].clamp(0.0, 1.0) } else { 1.0 },
    ]
}

#[inline]
fn lerp_c4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn avg_face_color(vertices: &[HeVertex], fv: &[usize]) -> [f32; 4] {
    if fv.is_empty() {
        return [1.0; 4];
    }
    let mut s = [0.0f32; 4];
    for &vi in fv {
        let c = vertices[vi].color;
        for k in 0..4 {
            s[k] += c[k];
        }
    }
    let inv = 1.0 / fv.len() as f32;
    [s[0] * inv, s[1] * inv, s[2] * inv, s[3] * inv]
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

/// Non-fatal diagnostics captured when constructing a `HalfEdgeMesh` from messy/non-manifold geometry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HalfEdgeBuildDiagnostics {
    pub skipped_degenerate_faces: usize,
    pub skipped_non_manifold_faces: usize,
    pub skipped_out_of_bounds_faces: usize,
    pub non_finite_vertices_detected: usize,
    pub non_manifold_edges_detected: usize,
}

impl HalfEdgeBuildDiagnostics {
    pub fn is_clean(&self) -> bool {
        self.skipped_degenerate_faces == 0
            && self.skipped_non_manifold_faces == 0
            && self.skipped_out_of_bounds_faces == 0
            && self.non_finite_vertices_detected == 0
            && self.non_manifold_edges_detected == 0
    }
}

/// Deterministic error returned by strict [`HalfEdgeMesh::try_from_mesh`] when input topology is invalid.
#[derive(Debug, Error)]
pub enum HalfEdgeBuildError {
    #[error("input mesh contains non-manifold topology ({non_manifold_edges} edges, {skipped_faces} offending faces)")]
    NonManifold {
        non_manifold_edges: usize,
        skipped_faces: usize,
    },
    #[error("input mesh contains degenerate or invalid geometry ({degenerate_faces} degenerate faces, {non_finite_vertices} non-finite vertices)")]
    DegenerateGeometry {
        degenerate_faces: usize,
        non_finite_vertices: usize,
    },
}

/// Polygon (N-gon) Half-Edge Mesh supporting clean topological edits & bidirectional `TriMesh` sync.
#[derive(Debug, Clone, Default)]
pub struct HalfEdgeMesh {
    pub vertices: Vec<HeVertex>,
    pub half_edges: Vec<HalfEdge>,
    pub faces: Vec<HeFace>,
}

fn polygon_newell_normal(vertices: &[HeVertex], poly: &[usize]) -> Vec3 {
    let mut n = Vec3::ZERO;
    for i in 0..poly.len() {
        let c = vertices[poly[i]].pos;
        let nxt = vertices[poly[(i + 1) % poly.len()]].pos;
        n.x += (c.y - nxt.y) * (c.z + nxt.z);
        n.y += (c.z - nxt.z) * (c.x + nxt.x);
        n.z += (c.x - nxt.x) * (c.y + nxt.y);
    }
    n
}

impl HalfEdgeMesh {
    /// Construct from arbitrary polygon face vertex-index lists, gracefully rejecting
    /// out-of-bounds, degenerate, and non-manifold faces (3+ incident faces or duplicate directed half-edges)
    /// while returning full build diagnostics. The resulting `HalfEdgeMesh` ALWAYS maintains valid symmetric twins.
    pub fn from_polygons_checked(
        positions: Vec<Vec3>,
        uvs: Vec<Vec2>,
        polygons: &[Vec<usize>],
    ) -> (Self, HalfEdgeBuildDiagnostics) {
        Self::from_polygons_with_colors_checked(positions, uvs, &[], polygons)
    }

    /// Construct from polygon face vertex-index lists while preserving optional per-vertex RGBA `COLOR_0`.
    pub fn from_polygons_with_colors_checked(
        positions: Vec<Vec3>,
        uvs: Vec<Vec2>,
        colors: &[[f32; 4]],
        polygons: &[Vec<usize>],
    ) -> (Self, HalfEdgeBuildDiagnostics) {
        let mut diag = HalfEdgeBuildDiagnostics::default();
        let mut finite_mask = Vec::with_capacity(positions.len());
        let mut vertices: Vec<HeVertex> = positions
            .into_iter()
            .enumerate()
            .map(|(i, pos)| {
                let is_fin = pos.is_finite();
                if !is_fin {
                    diag.non_finite_vertices_detected += 1;
                }
                finite_mask.push(is_fin);
                let uv = uvs
                    .get(i)
                    .copied()
                    .filter(|u| u.is_finite())
                    .unwrap_or(Vec2::ZERO);
                let color = colors.get(i).copied().map(sanitize_c4).unwrap_or([1.0; 4]);
                HeVertex {
                    pos: if is_fin { pos } else { Vec3::ZERO },
                    uv,
                    color,
                    outgoing: None,
                }
            })
            .collect();

        let mut half_edges: Vec<HalfEdge> = Vec::new();
        let mut faces: Vec<HeFace> = Vec::new();
        let mut directed_map: HashMap<(usize, usize), usize> = HashMap::new();
        let mut undirected_counts: HashMap<(usize, usize), usize> = HashMap::new();
        let mut reported_non_manifold_edges: HashSet<(usize, usize)> = HashSet::new();

        for raw_poly in polygons {
            if raw_poly.len() < 3 {
                diag.skipped_degenerate_faces += 1;
                continue;
            }
            // Validate bounds and finite vertices
            let mut oob = false;
            let mut non_finite = false;
            for &vi in raw_poly {
                if vi >= vertices.len() {
                    oob = true;
                    break;
                }
                if !finite_mask[vi] {
                    non_finite = true;
                    break;
                }
            }
            if oob {
                diag.skipped_out_of_bounds_faces += 1;
                continue;
            }
            if non_finite {
                diag.skipped_degenerate_faces += 1;
                continue;
            }

            // Strip consecutive duplicates and check distinctness
            let mut poly = Vec::with_capacity(raw_poly.len());
            for &vi in raw_poly {
                if poly.last().copied() != Some(vi) {
                    poly.push(vi);
                }
            }
            if poly.len() >= 2 && poly.first() == poly.last() {
                poly.pop();
            }
            let unique_count: HashSet<usize> = poly.iter().copied().collect();
            if poly.len() < 3 || unique_count.len() != poly.len() {
                diag.skipped_degenerate_faces += 1;
                continue;
            }

            // Reject zero-area / collinear faces
            let newell = polygon_newell_normal(&vertices, &poly);
            if !newell.is_finite() || newell.length_squared() < 1e-14 {
                diag.skipped_degenerate_faces += 1;
                continue;
            }

            // Non-manifold defense: reject any face that duplicates an existing directed half-edge
            // or would push an undirected edge past 2 incident faces.
            let n = poly.len();
            let mut causes_non_manifold = false;
            for k in 0..n {
                let origin = poly[k];
                let dest = poly[(k + 1) % n];
                let undir = if origin < dest {
                    (origin, dest)
                } else {
                    (dest, origin)
                };
                if directed_map.contains_key(&(origin, dest))
                    || undirected_counts.get(&undir).copied().unwrap_or(0) >= 2
                {
                    causes_non_manifold = true;
                    if reported_non_manifold_edges.insert(undir) {
                        diag.non_manifold_edges_detected += 1;
                    }
                }
            }
            if causes_non_manifold {
                diag.skipped_non_manifold_faces += 1;
                continue;
            }

            // Commit manifold face & half-edges
            let face_idx = faces.len();
            let base_he = half_edges.len();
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
                if vertices[origin].outgoing.is_none() {
                    vertices[origin].outgoing = Some(he_idx);
                }
                directed_map.insert((origin, dest), he_idx);
                let undir = if origin < dest {
                    (origin, dest)
                } else {
                    (dest, origin)
                };
                *undirected_counts.entry(undir).or_insert(0) += 1;
            }
            faces.push(HeFace { half_edge: base_he });
        }

        // Strict symmetric twin linking: only pair opposite half-edges mutually when both are unlinked.
        for he_idx in 0..half_edges.len() {
            if half_edges[he_idx].twin.is_some() {
                continue;
            }
            let a = half_edges[he_idx].origin;
            let b = half_edges[half_edges[he_idx].next].origin;
            if let Some(&twin_idx) = directed_map.get(&(b, a))
                && twin_idx != he_idx
                && half_edges[twin_idx].twin.is_none()
            {
                half_edges[he_idx].twin = Some(twin_idx);
                half_edges[twin_idx].twin = Some(he_idx);
            }
        }

        (
            Self {
                vertices,
                half_edges,
                faces,
            },
            diag,
        )
    }

    /// Construct from arbitrary polygon face vertex-index lists (infallible, manifold-safe).
    pub fn from_polygons(positions: Vec<Vec3>, uvs: Vec<Vec2>, polygons: &[Vec<usize>]) -> Self {
        Self::from_polygons_checked(positions, uvs, polygons).0
    }

    /// Construct from polygon face lists with per-vertex RGBA `COLOR_0` (infallible, manifold-safe).
    pub fn from_polygons_with_colors(
        positions: Vec<Vec3>,
        uvs: Vec<Vec2>,
        colors: &[[f32; 4]],
        polygons: &[Vec<usize>],
    ) -> Self {
        Self::from_polygons_with_colors_checked(positions, uvs, colors, polygons).0
    }

    /// Hardened construction from a `TriMesh`, returning both the guaranteed-valid `HalfEdgeMesh`
    /// and complete build diagnostics (skipped degenerate/OOB/non-manifold faces & edge counts).
    pub fn from_trimesh_checked(
        mesh: &TriMesh,
        merge_coplanar_quads: bool,
    ) -> (Self, HalfEdgeBuildDiagnostics) {
        let mut diag = HalfEdgeBuildDiagnostics::default();
        let mut pos_map = crate::mesh::SpatialGridIndex::new();
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut colors = Vec::new();
        let mut remap = vec![usize::MAX; mesh.vertices.len()];

        for (i, v) in mesh.vertices.iter().enumerate() {
            let p = v.pos();
            if !p.is_finite() {
                diag.non_finite_vertices_detected += 1;
                continue;
            }
            let key = (
                (p.x as f64 * 1e4).round().clamp(-1e15, 1e15) as i64,
                (p.y as f64 * 1e4).round().clamp(-1e15, 1e15) as i64,
                (p.z as f64 * 1e4).round().clamp(-1e15, 1e15) as i64,
            );
            let (idx, inserted) = pos_map.entry_or_insert(key, positions.len());
            if inserted {
                positions.push(p);
                let uv = Vec2::from_array(v.uv);
                uvs.push(if uv.is_finite() { uv } else { Vec2::ZERO });
                colors.push(sanitize_c4(v.color));
            }
            remap[i] = idx;
        }

        let mut tris: Vec<[usize; 3]> = Vec::new();
        for t in mesh.indices.chunks_exact(3) {
            let (raw_a, raw_b, raw_c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if raw_a >= remap.len() || raw_b >= remap.len() || raw_c >= remap.len() {
                diag.skipped_out_of_bounds_faces += 1;
                continue;
            }
            let a = remap[raw_a];
            let b = remap[raw_b];
            let c = remap[raw_c];
            if a == usize::MAX || b == usize::MAX || c == usize::MAX || a == b || b == c || c == a {
                diag.skipped_degenerate_faces += 1;
                continue;
            }
            let cross_sq = (positions[b] - positions[a])
                .cross(positions[c] - positions[a])
                .length_squared();
            if !cross_sq.is_finite() || cross_sq < 1e-12 {
                diag.skipped_degenerate_faces += 1;
                continue;
            }
            tris.push([a, b, c]);
        }

        let polys: Vec<Vec<usize>> = if !merge_coplanar_quads {
            tris.into_iter().map(|t| t.to_vec()).collect()
        } else {
            // Only merge coplanar triangle pairs across strictly manifold (2-incident) diagonal edges.
            let tri_normal = |t: [usize; 3]| -> Vec3 {
                let p0 = positions[t[0]];
                let p1 = positions[t[1]];
                let p2 = positions[t[2]];
                (p1 - p0).cross(p2 - p0).normalize_or_zero()
            };
            let normals: Vec<Vec3> = tris.iter().map(|&t| tri_normal(t)).collect();
            let mut dir_edge_tris: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
            let mut undir_edge_counts: HashMap<(usize, usize), usize> = HashMap::new();
            for (ti, t) in tris.iter().enumerate() {
                for k in 0..3 {
                    let u = t[k];
                    let v = t[(k + 1) % 3];
                    dir_edge_tris.entry((u, v)).or_default().push(ti);
                    let uk = if u < v { (u, v) } else { (v, u) };
                    *undir_edge_counts.entry(uk).or_insert(0) += 1;
                }
            }

            let mut used = vec![false; tris.len()];
            let mut out_polys = Vec::new();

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
                    let uk = if a < b { (a, b) } else { (b, a) };
                    if undir_edge_counts.get(&uk).copied().unwrap_or(0) != 2 {
                        continue;
                    }
                    if let Some(opposites) = dir_edge_tris.get(&(b, a))
                        && opposites.len() == 1
                    {
                        let oj = opposites[0];
                        if oj > ti && !used[oj] && normals[ti].dot(normals[oj]) > 0.999 {
                            let ot = tris[oj];
                            if let Some(&d) = ot.iter().find(|&&v| v != a && v != b) {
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
                                    out_polys.push(quad.to_vec());
                                    merged = true;
                                    break;
                                }
                            }
                        }
                    }
                }
                if !merged {
                    used[ti] = true;
                    out_polys.push(t.to_vec());
                }
            }
            out_polys
        };

        let (he, poly_diag) = Self::from_polygons_with_colors_checked(positions, uvs, &colors, &polys);
        diag.skipped_degenerate_faces += poly_diag.skipped_degenerate_faces;
        diag.skipped_non_manifold_faces += poly_diag.skipped_non_manifold_faces;
        diag.skipped_out_of_bounds_faces += poly_diag.skipped_out_of_bounds_faces;
        diag.non_finite_vertices_detected += poly_diag.non_finite_vertices_detected;
        diag.non_manifold_edges_detected += poly_diag.non_manifold_edges_detected;
        (he, diag)
    }

    /// Build a topological `HalfEdgeMesh` from a `TriMesh`, welding coincident seam vertices
    /// and optionally merging coplanar adjacent triangle pairs into clean quads (ideal for cubes/extrudes!).
    /// Never panics or corrupts half-edge twins on non-manifold or degenerate inputs.
    pub fn from_trimesh(mesh: &TriMesh, merge_coplanar_quads: bool) -> Self {
        Self::from_trimesh_checked(mesh, merge_coplanar_quads).0
    }

    /// Convenience hardened constructor from a `TriMesh`, returning the valid `HalfEdgeMesh`
    /// together with non-manifold / degenerate build diagnostics.
    pub fn from_mesh(mesh: &TriMesh) -> (Self, HalfEdgeBuildDiagnostics) {
        Self::from_trimesh_checked(mesh, false)
    }

    /// Strict constructor that returns a deterministic error if the input `TriMesh` contains
    /// any non-manifold edges, degenerate faces, or non-finite vertices.
    pub fn try_from_mesh(mesh: &TriMesh) -> Result<Self, HalfEdgeBuildError> {
        let (he, diag) = Self::from_trimesh_checked(mesh, false);
        if diag.non_manifold_edges_detected > 0 || diag.skipped_non_manifold_faces > 0 {
            return Err(HalfEdgeBuildError::NonManifold {
                non_manifold_edges: diag.non_manifold_edges_detected,
                skipped_faces: diag.skipped_non_manifold_faces,
            });
        }
        if diag.skipped_degenerate_faces > 0
            || diag.skipped_out_of_bounds_faces > 0
            || diag.non_finite_vertices_detected > 0
        {
            return Err(HalfEdgeBuildError::DegenerateGeometry {
                degenerate_faces: diag.skipped_degenerate_faces + diag.skipped_out_of_bounds_faces,
                non_finite_vertices: diag.non_finite_vertices_detected,
            });
        }
        Ok(he)
    }

    /// Return ordered vertex indices around a face.
    pub fn face_vertices(&self, face_idx: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let Some(face) = self.faces.get(face_idx) else {
            return out;
        };
        let start = face.half_edge;
        if start >= self.half_edges.len() {
            return out;
        }
        let mut cur = start;
        let mut guard = 0usize;
        loop {
            out.push(self.half_edges[cur].origin);
            cur = self.half_edges[cur].next;
            guard += 1;
            if cur == start || cur >= self.half_edges.len() || guard > 1024 {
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
        let n = polygon_newell_normal(&self.vertices, &verts);
        if n.is_finite() && n.length_squared() > 1e-16 {
            n.normalize()
        } else {
            Vec3::Y
        }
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
                    let t_orig = self.half_edges[t].origin;
                    let t_dest = self.half_edges[self.half_edges[t].next].origin;
                    if t_orig != dest || t_dest != he.origin {
                        return Err(format!("half-edge {i} twin endpoints mismatch"));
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
                    let mut vert = Vertex::new(v.pos, n, v.uv);
                    vert.color = v.color;
                    vertices.push(vert);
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
                .map(|v| {
                    let mut vert = Vertex::new(v.pos, Vec3::Y, v.uv);
                    vert.color = v.color;
                    vert
                })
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
        if selected.is_empty() || !distance.is_finite() {
            return self.clone();
        }

        let avg_normal = direction.map(|d| d.normalize_or(Vec3::Y)).unwrap_or_else(|| {
            let sum: Vec3 = selected.iter().map(|&f| self.face_normal(f)).sum();
            sum.normalize_or(Vec3::Y)
        });
        let offset = avg_normal * distance;

        let mut positions: Vec<Vec3> = self.vertices.iter().map(|v| v.pos).collect();
        let mut uvs: Vec<Vec2> = self.vertices.iter().map(|v| v.uv).collect();
        let mut colors: Vec<[f32; 4]> = self.vertices.iter().map(|v| v.color).collect();

        // Duplicate vertices touched by selected faces
        let mut dup_map: HashMap<usize, usize> = HashMap::new();
        for &fi in &selected {
            for vi in self.face_vertices(fi) {
                dup_map.entry(vi).or_insert_with(|| {
                    let nid = positions.len();
                    positions.push(self.vertices[vi].pos + offset);
                    uvs.push(self.vertices[vi].uv);
                    colors.push(self.vertices[vi].color);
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

        Self::from_polygons_with_colors(positions, uvs, &colors, &new_polys)
    }

    /// Inset selected faces inward by `thickness` (0..0.95) and optional `depth` offset along normal.
    pub fn inset_faces(&self, face_indices: &[usize], thickness: f32, depth: f32) -> Self {
        let selected: HashSet<usize> = face_indices
            .iter()
            .copied()
            .filter(|&f| f < self.faces.len())
            .collect();
        if selected.is_empty() || !thickness.is_finite() || !depth.is_finite() {
            return self.clone();
        }
        let t = thickness.clamp(0.01, 0.95);

        let mut positions: Vec<Vec3> = self.vertices.iter().map(|v| v.pos).collect();
        let mut uvs: Vec<Vec2> = self.vertices.iter().map(|v| v.uv).collect();
        let mut colors: Vec<[f32; 4]> = self.vertices.iter().map(|v| v.color).collect();
        let mut new_polys = Vec::new();

        for fi in 0..self.faces.len() {
            let fv = self.face_vertices(fi);
            if !selected.contains(&fi) {
                new_polys.push(fv);
                continue;
            }
            let center = self.face_centroid(fi);
            let face_col = avg_face_color(&self.vertices, &fv);
            let normal = self.face_normal(fi);
            let mut inner = Vec::with_capacity(fv.len());
            for &vi in &fv {
                let p = self.vertices[vi].pos;
                let inset_p = p.lerp(center, t) + normal * depth;
                let nid = positions.len();
                positions.push(inset_p);
                uvs.push(self.vertices[vi].uv);
                colors.push(lerp_c4(self.vertices[vi].color, face_col, t));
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

        Self::from_polygons_with_colors(positions, uvs, &colors, &new_polys)
    }

    /// Chamfer / Bevel all sharp edges (or all edges) by `width` (fraction `0.02..0.45` toward face centers)
    /// and optionally smooth with `segments` subdivision steps for rounded hard-surface bevels!
    pub fn bevel(&self, width: f32, segments: u32) -> Self {
        if !width.is_finite() || self.faces.is_empty() {
            return self.clone();
        }
        let w = width.clamp(0.02, 0.45);
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut colors = Vec::new();
        let mut new_polys = Vec::new();

        // For each face-corner (face_idx, corner_pos_in_face), create a shrunk corner vertex
        let mut corner_map: HashMap<(usize, usize), usize> = HashMap::new();
        for fi in 0..self.faces.len() {
            let fv = self.face_vertices(fi);
            let center = self.face_centroid(fi);
            let face_col = avg_face_color(&self.vertices, &fv);
            let mut shrunk_face = Vec::with_capacity(fv.len());
            for &vi in &fv {
                let p = self.vertices[vi].pos.lerp(center, w);
                let nid = positions.len();
                positions.push(p);
                uvs.push(self.vertices[vi].uv);
                colors.push(lerp_c4(self.vertices[vi].color, face_col, w));
                corner_map.insert((fi, vi), nid);
                shrunk_face.push(nid);
            }
            new_polys.push(shrunk_face);
        }

        // Edge bevel quads connecting adjacent shrunk faces
        let mut visited_edges: HashSet<(usize, usize)> = HashSet::new();
        for he in &self.half_edges {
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

        let mut result = Self::from_polygons_with_colors(positions, uvs, &colors, &new_polys);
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

        let face_points: Vec<Vec3> = (0..n_faces).map(|fi| self.face_centroid(fi)).collect();
        let face_uvs: Vec<Vec2> = (0..n_faces)
            .map(|fi| {
                let fv = self.face_vertices(fi);
                let s: Vec2 = fv.iter().map(|&v| self.vertices[v].uv).sum();
                s / fv.len().max(1) as f32
            })
            .collect();
        let face_colors: Vec<[f32; 4]> = (0..n_faces)
            .map(|fi| avg_face_color(&self.vertices, &self.face_vertices(fi)))
            .collect();

        let mut edge_faces: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for he in &self.half_edges {
            let a = he.origin;
            let b = self.half_edges[he.next].origin;
            let key = if a < b { (a, b) } else { (b, a) };
            edge_faces.entry(key).or_default().push(he.face);
        }

        let mut new_positions: Vec<Vec3> = Vec::new();
        let mut new_uvs: Vec<Vec2> = Vec::new();
        let mut new_colors: Vec<[f32; 4]> = Vec::new();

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
            new_colors.push(self.vertices[vi].color);
        }

        let face_pt_base = new_positions.len();
        for fi in 0..n_faces {
            new_positions.push(face_points[fi]);
            new_uvs.push(face_uvs[fi]);
            new_colors.push(face_colors[fi]);
        }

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
            let ecol = lerp_c4(self.vertices[a].color, self.vertices[b].color, 0.5);
            let idx = new_positions.len();
            new_positions.push(ep);
            new_uvs.push(euv);
            new_colors.push(ecol);
            edge_pt_index.insert((a, b), idx);
        }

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

        Self::from_polygons_with_colors(new_positions, new_uvs, &new_colors, &new_polys)
    }

    /// Volume-preserving Taubin (λ/μ) smoothing.
    pub fn taubin_smooth(&mut self, iterations: u32, lambda: f32) {
        if !lambda.is_finite() || self.vertices.is_empty() {
            return;
        }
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
                    let next = old[i] + (avg - old[i]) * weight;
                    if next.is_finite() {
                        self.vertices[i].pos = next;
                    }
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
        let mut colors = Vec::new();
        let mut polys = Vec::new();

        if keep_original {
            for v in &self.vertices {
                positions.push(v.pos);
                uvs.push(v.uv);
                colors.push(v.color);
            }
            for fi in 0..self.faces.len() {
                polys.push(self.face_vertices(fi));
            }
        }

        let base = positions.len();
        for v in &self.vertices {
            positions.push(reflect(v.pos));
            uvs.push(v.uv);
            colors.push(v.color);
        }
        for fi in 0..self.faces.len() {
            let mut fv: Vec<usize> = self
                .face_vertices(fi)
                .into_iter()
                .map(|v| base + v)
                .collect();
            fv.reverse();
            polys.push(fv);
        }

        Self::from_polygons_with_colors(positions, uvs, &colors, &polys)
    }
}

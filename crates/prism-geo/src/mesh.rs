use bytemuck::{Pod, Zeroable};
use prism_math::{Aabb, Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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

impl Vertex {
    #[inline]
    pub fn new(pos: Vec3, normal: Vec3, uv: Vec2) -> Self {
        Self {
            position: pos.to_array(),
            normal: normal.normalize_or(Vec3::Y).to_array(),
            tangent: [1.0, 0.0, 0.0, 1.0],
            uv: uv.to_array(),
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
        Aabb::from_points(self.vertices.iter().map(|v| v.pos()))
    }

    /// Recompute smooth area-weighted vertex normals from triangle geometry.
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
            let n = (p1 - p0).cross(p2 - p0);
            accum[i0] += n;
            accum[i1] += n;
            accum[i2] += n;
        }
        for (v, n) in self.vertices.iter_mut().zip(accum.into_iter()) {
            v.normal = n.normalize_or(Vec3::Y).to_array();
        }
        self.recompute_tangents();
        self.bump_generation();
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
            let n = (v1.pos() - v0.pos())
                .cross(v2.pos() - v0.pos())
                .normalize_or(Vec3::Y)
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

            let e1 = v1 - v0;
            let e2 = v2 - v0;
            let d1 = w1 - w0;
            let d2 = w2 - w0;

            let det = d1.x * d2.y - d2.x * d1.y;
            if det.abs() < 1e-8 {
                continue;
            }
            let r = 1.0 / det;
            let sdir = (e1 * d2.y - e2 * d1.y) * r;
            let tdir = (e2 * d1.x - e1 * d2.x) * r;

            tan1[i0] += sdir;
            tan1[i1] += sdir;
            tan1[i2] += sdir;
            tan2[i0] += tdir;
            tan2[i1] += tdir;
            tan2[i2] += tdir;
        }

        for i in 0..n_verts {
            let n = self.vertices[i].norm().normalize_or(Vec3::Y);
            let t = tan1[i];
            let ortho = (t - n * n.dot(t)).normalize_or_zero();
            if ortho.length_squared() < 1e-6 {
                let up = if n.y.abs() < 0.99 { Vec3::Y } else { Vec3::X };
                let fallback = up.cross(n).normalize_or(Vec3::X);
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
            v.normal = [-v.normal[0], -v.normal[1], -v.normal[2]];
        }
        self.recompute_tangents();
        self.bump_generation();
    }

    /// Apply an affine matrix to all vertices & normals in place.
    pub fn transform_in_place(&mut self, mat: Mat4) {
        let normal_mat = mat.inverse().transpose();
        let det = mat.determinant();
        for v in &mut self.vertices {
            let p = mat.transform_point3(v.pos());
            let n = normal_mat.transform_vector3(v.norm()).normalize_or(Vec3::Y);
            v.position = p.to_array();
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

    /// Inspect mesh edge topology by quantized spatial vertex keys so split UV seams
    /// still count cleanly as shared geometric edges.
    pub fn topology_stats(&self) -> MeshTopologyStats {
        let quantize = |p: [f32; 3]| -> (i64, i64, i64) {
            (
                (p[0] * 1e4).round() as i64,
                (p[1] * 1e4).round() as i64,
                (p[2] * 1e4).round() as i64,
            )
        };
        let mut edge_counts: HashMap<((i64, i64, i64), (i64, i64, i64)), usize> = HashMap::new();
        let mut degenerate_triangles = 0usize;

        for tri in self.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= self.vertices.len() || i1 >= self.vertices.len() || i2 >= self.vertices.len()
            {
                degenerate_triangles += 1;
                continue;
            }
            let p0 = self.vertices[i0].pos();
            let p1 = self.vertices[i1].pos();
            let p2 = self.vertices[i2].pos();
            if (p1 - p0).cross(p2 - p0).length_squared() < 1e-12 {
                degenerate_triangles += 1;
                continue;
            }
            let q = [
                quantize(self.vertices[i0].position),
                quantize(self.vertices[i1].position),
                quantize(self.vertices[i2].position),
            ];
            for (a, b) in [(q[0], q[1]), (q[1], q[2]), (q[2], q[0])] {
                let key = if a < b { (a, b) } else { (b, a) };
                *edge_counts.entry(key).or_insert(0) += 1;
            }
        }

        let mut boundary_edges = 0usize;
        let mut non_manifold_edges = 0usize;
        for &count in edge_counts.values() {
            if count == 1 {
                boundary_edges += 1;
            } else if count > 2 {
                non_manifold_edges += 1;
            }
        }

        MeshTopologyStats {
            vertex_count: self.vertices.len(),
            triangle_count: self.triangle_count(),
            boundary_edges,
            non_manifold_edges,
            degenerate_triangles,
        }
    }
}

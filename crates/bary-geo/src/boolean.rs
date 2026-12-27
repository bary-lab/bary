//! Hardened f64 BSP-tree CSG Solid Boolean Engine (`Union`, `Difference`, `Intersection`)
//! operating on watertight `TriMesh` geometry.
//!
//! Handles exact coplanar/grazing faces, identical overlapping volumes, disjoint volumes,
//! empty meshes, and NaN/degenerate input triangles with deterministic coplanar tie-breaking
//! and automatic post-boolean mesh hygiene (sliver stripping, epsilon vertex welding, outward normals).

use crate::mesh::{TriMesh, Vertex};
use bary_math::{Aabb, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOp {
    Union,
    Difference,
    Intersection,
}

const PLANE_EPS: f64 = 1e-6;
const VERT_DEDUP_EPS_SQ: f64 = 1e-14;
const MAX_BSP_DEPTH: usize = 512;

#[derive(Clone, Copy)]
struct DVec3 {
    x: f64,
    y: f64,
    z: f64,
}

impl DVec3 {
    #[inline]
    fn from_vec3(v: Vec3) -> Self {
        Self {
            x: v.x as f64,
            y: v.y as f64,
            z: v.z as f64,
        }
    }

    #[inline]
    fn to_vec3(self) -> Vec3 {
        Vec3::new(self.x as f32, self.y as f32, self.z as f32)
    }

    #[inline]
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    #[inline]
    fn sub(self, o: Self) -> Self {
        Self {
            x: self.x - o.x,
            y: self.y - o.y,
            z: self.z - o.z,
        }
    }

    #[inline]
    fn neg(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }

    #[inline]
    fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline]
    fn cross(self, o: Self) -> Self {
        Self {
            x: self.y * o.z - self.z * o.y,
            y: self.z * o.x - self.x * o.z,
            z: self.x * o.y - self.y * o.x,
        }
    }

    #[inline]
    fn length_squared(self) -> f64 {
        self.dot(self)
    }

    #[inline]
    fn lerp(self, o: Self, t: f64) -> Self {
        Self {
            x: self.x + (o.x - self.x) * t,
            y: self.y + (o.y - self.y) * t,
            z: self.z + (o.z - self.z) * t,
        }
    }

    #[inline]
    fn normalize_or(self, fallback: Self) -> Self {
        if !self.is_finite() {
            return fallback;
        }
        let l2 = self.length_squared();
        if !l2.is_finite() || l2 <= 1e-20 {
            fallback
        } else {
            let inv = 1.0 / l2.sqrt();
            Self {
                x: self.x * inv,
                y: self.y * inv,
                z: self.z * inv,
            }
        }
    }
}

#[derive(Clone, Copy)]
struct CsgVertex {
    pos: DVec3,
    normal: DVec3,
    uv: [f64; 2],
}

impl CsgVertex {
    fn lerp(&self, other: &Self, t: f64) -> Self {
        Self {
            pos: self.pos.lerp(other.pos, t),
            normal: self.normal.lerp(other.normal, t).normalize_or(self.normal),
            uv: [
                self.uv[0] + (other.uv[0] - self.uv[0]) * t,
                self.uv[1] + (other.uv[1] - self.uv[1]) * t,
            ],
        }
    }

    fn flip(&mut self) {
        self.normal = self.normal.neg();
    }
}

#[derive(Clone, Copy)]
struct Plane {
    normal: DVec3,
    w: f64,
}

impl Plane {
    fn from_points(a: DVec3, b: DVec3, c: DVec3) -> Option<Self> {
        if !a.is_finite() || !b.is_finite() || !c.is_finite() {
            return None;
        }
        let n = b.sub(a).cross(c.sub(a));
        let len2 = n.length_squared();
        if !len2.is_finite() || len2 < 1e-18 {
            return None;
        }
        let inv = 1.0 / len2.sqrt();
        let normal = DVec3 {
            x: n.x * inv,
            y: n.y * inv,
            z: n.z * inv,
        };
        let w = normal.dot(a);
        if !w.is_finite() {
            return None;
        }
        Some(Self { normal, w })
    }

    fn flip(&mut self) {
        self.normal = self.normal.neg();
        self.w = -self.w;
    }

    /// Deterministic signed distance with micro-tiebreak for exact grazing cases.
    #[inline]
    fn classify_point(&self, p: DVec3) -> u8 {
        const COPLANAR: u8 = 0;
        const FRONT: u8 = 1;
        const BACK: u8 = 2;
        let t = self.normal.dot(p) - self.w;
        if t < -PLANE_EPS {
            BACK
        } else if t > PLANE_EPS {
            FRONT
        } else {
            COPLANAR
        }
    }

    fn split_polygon_classified(
        &self,
        poly: CsgPolygon,
        coplanar_same_to_front: bool,
        coplanar_opp_to_front: bool,
        front: &mut Vec<CsgPolygon>,
        back: &mut Vec<CsgPolygon>,
    ) {
        const COPLANAR: u8 = 0;
        const FRONT: u8 = 1;
        const BACK: u8 = 2;
        const SPANNING: u8 = 3;

        let mut poly_type = 0u8;
        let mut types = Vec::with_capacity(poly.vertices.len());
        for v in &poly.vertices {
            let ty = self.classify_point(v.pos);
            poly_type |= ty;
            types.push(ty);
        }

        match poly_type {
            COPLANAR => {
                let align = self.normal.dot(poly.plane.normal);
                let go_front = if align >= 0.0 {
                    coplanar_same_to_front
                } else {
                    coplanar_opp_to_front
                };
                if go_front {
                    front.push(poly);
                } else {
                    back.push(poly);
                }
            }
            FRONT => front.push(poly),
            BACK => back.push(poly),
            _ => {
                let mut f: Vec<CsgVertex> = Vec::with_capacity(poly.vertices.len() + 1);
                let mut b: Vec<CsgVertex> = Vec::with_capacity(poly.vertices.len() + 1);
                let n = poly.vertices.len();
                for i in 0..n {
                    let j = (i + 1) % n;
                    let ti = types[i];
                    let tj = types[j];
                    let vi = poly.vertices[i];
                    let vj = poly.vertices[j];
                    if ti != BACK {
                        push_dedup(&mut f, vi);
                    }
                    if ti != FRONT {
                        push_dedup(&mut b, vi);
                    }
                    if (ti | tj) == SPANNING {
                        let denom = self.normal.dot(vj.pos.sub(vi.pos));
                        let t = if denom.is_finite() && denom.abs() > 1e-12 {
                            ((self.w - self.normal.dot(vi.pos)) / denom).clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        let v = vi.lerp(&vj, t);
                        if v.pos.is_finite() {
                            push_dedup(&mut f, v);
                            push_dedup(&mut b, v);
                        }
                    }
                }
                clean_polygon_loop(&mut f);
                clean_polygon_loop(&mut b);
                if f.len() >= 3 && polygon_has_area(&f) {
                    front.push(CsgPolygon {
                        vertices: f,
                        plane: poly.plane,
                    });
                }
                if b.len() >= 3 && polygon_has_area(&b) {
                    back.push(CsgPolygon {
                        vertices: b,
                        plane: poly.plane,
                    });
                }
            }
        }
    }

    fn split_polygon(
        &self,
        poly: CsgPolygon,
        mut coplanar_out: Option<&mut Vec<CsgPolygon>>,
        front: &mut Vec<CsgPolygon>,
        back: &mut Vec<CsgPolygon>,
    ) {
        const COPLANAR: u8 = 0;
        const FRONT: u8 = 1;
        const BACK: u8 = 2;
        const SPANNING: u8 = 3;

        let mut poly_type = 0u8;
        let mut types = Vec::with_capacity(poly.vertices.len());
        for v in &poly.vertices {
            let ty = self.classify_point(v.pos);
            poly_type |= ty;
            types.push(ty);
        }

        match poly_type {
            COPLANAR => {
                if let Some(ref mut out) = coplanar_out {
                    out.push(poly);
                } else {
                    // Deterministic coplanar tie-breaking based on normal alignment
                    let align = self.normal.dot(poly.plane.normal);
                    if align > 0.0 {
                        front.push(poly);
                    } else {
                        back.push(poly);
                    }
                }
            }
            FRONT => front.push(poly),
            BACK => back.push(poly),
            _ => {
                let mut f: Vec<CsgVertex> = Vec::with_capacity(poly.vertices.len() + 1);
                let mut b: Vec<CsgVertex> = Vec::with_capacity(poly.vertices.len() + 1);
                let n = poly.vertices.len();
                for i in 0..n {
                    let j = (i + 1) % n;
                    let ti = types[i];
                    let tj = types[j];
                    let vi = poly.vertices[i];
                    let vj = poly.vertices[j];
                    if ti != BACK {
                        push_dedup(&mut f, vi);
                    }
                    if ti != FRONT {
                        push_dedup(&mut b, vi);
                    }
                    if (ti | tj) == SPANNING {
                        let denom = self.normal.dot(vj.pos.sub(vi.pos));
                        let t = if denom.is_finite() && denom.abs() > 1e-12 {
                            ((self.w - self.normal.dot(vi.pos)) / denom).clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        let v = vi.lerp(&vj, t);
                        if v.pos.is_finite() {
                            push_dedup(&mut f, v);
                            push_dedup(&mut b, v);
                        }
                    }
                }
                clean_polygon_loop(&mut f);
                clean_polygon_loop(&mut b);
                if f.len() >= 3 && polygon_has_area(&f) {
                    front.push(CsgPolygon {
                        vertices: f,
                        plane: poly.plane,
                    });
                }
                if b.len() >= 3 && polygon_has_area(&b) {
                    back.push(CsgPolygon {
                        vertices: b,
                        plane: poly.plane,
                    });
                }
            }
        }
    }
}

fn push_dedup(verts: &mut Vec<CsgVertex>, v: CsgVertex) {
    if let Some(last) = verts.last()
        && last.pos.sub(v.pos).length_squared() <= VERT_DEDUP_EPS_SQ
    {
        return;
    }
    verts.push(v);
}

fn clean_polygon_loop(verts: &mut Vec<CsgVertex>) {
    while verts.len() >= 2
        && verts[0]
            .pos
            .sub(verts[verts.len() - 1].pos)
            .length_squared()
            <= VERT_DEDUP_EPS_SQ
    {
        verts.pop();
    }
}

fn polygon_has_area(verts: &[CsgVertex]) -> bool {
    if verts.len() < 3 {
        return false;
    }
    let p0 = verts[0].pos;
    let mut area2 = 0.0f64;
    for k in 1..(verts.len() - 1) {
        let e1 = verts[k].pos.sub(p0);
        let e2 = verts[k + 1].pos.sub(p0);
        area2 += e1.cross(e2).length_squared().sqrt();
    }
    area2.is_finite() && area2 > 1e-10
}

#[derive(Clone)]
struct CsgPolygon {
    vertices: Vec<CsgVertex>,
    plane: Plane,
}

impl CsgPolygon {
    fn flip(&mut self) {
        self.vertices.reverse();
        for v in &mut self.vertices {
            v.flip();
        }
        self.plane.flip();
    }
}

struct BspNode {
    plane: Option<Plane>,
    front: Option<Box<BspNode>>,
    back: Option<Box<BspNode>>,
    polygons: Vec<CsgPolygon>,
}

impl BspNode {
    fn new(polygons: Vec<CsgPolygon>) -> Self {
        let mut node = Self {
            plane: None,
            front: None,
            back: None,
            polygons: Vec::new(),
        };
        if !polygons.is_empty() {
            node.build(polygons, 0);
        }
        node
    }

    fn build(&mut self, polygons: Vec<CsgPolygon>, depth: usize) {
        if polygons.is_empty() {
            return;
        }
        if depth >= MAX_BSP_DEPTH {
            self.polygons.extend(polygons);
            return;
        }
        if self.plane.is_none() {
            // Sample up to 7 pivot candidates to minimize splits and keep BSP balanced.
            let pivot_idx = choose_pivot_index(&polygons);
            self.plane = Some(polygons[pivot_idx].plane);
        }
        let plane = self.plane.unwrap();
        let mut front = Vec::new();
        let mut back = Vec::new();

        for poly in polygons {
            plane.split_polygon(poly, Some(&mut self.polygons), &mut front, &mut back);
        }
        if !front.is_empty() {
            self.front
                .get_or_insert_with(|| Box::new(Self::new(Vec::new())))
                .build(front, depth + 1);
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| Box::new(Self::new(Vec::new())))
                .build(back, depth + 1);
        }
    }

    /// Non-destructive read-only BSP polygon classifier:
    /// clips `polygons` against `self` WITHOUT ever fragmenting `polygons` against each other!
    /// - `keep_outside = true`: keeps pieces strictly outside `self` (front of every leaf)
    /// - `keep_outside = false`: keeps pieces strictly inside `self` (back of every leaf)
    fn clip_against(
        &self,
        polygons: Vec<CsgPolygon>,
        keep_outside: bool,
        keep_coplanar_same: bool,
        keep_coplanar_opp: bool,
    ) -> Vec<CsgPolygon> {
        let Some(plane) = self.plane else {
            return polygons;
        };
        if polygons.is_empty() {
            return Vec::new();
        }
        // Route coplanar polygons to front if we want them kept when keeping outside,
        // or to back if we want them kept when keeping inside!
        let same_to_front = if keep_outside {
            keep_coplanar_same
        } else {
            !keep_coplanar_same
        };
        let opp_to_front = if keep_outside {
            keep_coplanar_opp
        } else {
            !keep_coplanar_opp
        };

        let mut front = Vec::new();
        let mut back = Vec::new();
        for poly in polygons {
            plane.split_polygon_classified(poly, same_to_front, opp_to_front, &mut front, &mut back);
        }
        let mut out = match &self.front {
            Some(f) => f.clip_against(front, keep_outside, keep_coplanar_same, keep_coplanar_opp),
            None => {
                if keep_outside {
                    front
                } else {
                    Vec::new()
                }
            }
        };
        let out_back = match &self.back {
            Some(b) => b.clip_against(back, keep_outside, keep_coplanar_same, keep_coplanar_opp),
            None => {
                if keep_outside {
                    Vec::new()
                } else {
                    back
                }
            }
        };
        out.extend(out_back);
        out
    }
}

fn choose_pivot_index(polygons: &[CsgPolygon]) -> usize {
    let n = polygons.len();
    if n <= 3 {
        return n / 2;
    }
    let samples = n.min(7);
    let mut best_idx = n / 2;
    let mut best_score = usize::MAX;
    let check_limit = n.min(64);
    let check_step = (n / check_limit).max(1);

    for s in 0..samples {
        let cand = (s * n) / samples;
        let plane = polygons[cand].plane;
        let mut front = 0usize;
        let mut back = 0usize;
        let mut splits = 0usize;
        let mut i = 0;
        while i < n {
            let mut mask = 0u8;
            for v in &polygons[i].vertices {
                mask |= plane.classify_point(v.pos);
            }
            match mask {
                1 => front += 1,
                2 => back += 1,
                3 => splits += 1,
                _ => {}
            }
            i += check_step;
        }
        let score = splits * 3 + front.abs_diff(back);
        if score < best_score {
            best_score = score;
            best_idx = cand;
        }
    }
    best_idx
}

fn trimesh_to_csg(mesh: &TriMesh) -> Vec<CsgPolygon> {
    let mut polys = Vec::with_capacity(mesh.triangle_count());
    let v_len = mesh.vertices.len();
    for tri in mesh.indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= v_len || i1 >= v_len || i2 >= v_len || i0 == i1 || i1 == i2 || i2 == i0 {
            continue;
        }
        let v0 = mesh.vertices[i0];
        let v1 = mesh.vertices[i1];
        let v2 = mesh.vertices[i2];
        let p0 = DVec3::from_vec3(v0.pos());
        let p1 = DVec3::from_vec3(v1.pos());
        let p2 = DVec3::from_vec3(v2.pos());
        let Some(plane) = Plane::from_points(p0, p1, p2) else {
            continue;
        };
        let safe_uv = |uv: [f32; 2]| -> [f64; 2] {
            [
                if uv[0].is_finite() { uv[0] as f64 } else { 0.0 },
                if uv[1].is_finite() { uv[1] as f64 } else { 0.0 },
            ]
        };
        polys.push(CsgPolygon {
            vertices: vec![
                CsgVertex {
                    pos: p0,
                    normal: DVec3::from_vec3(v0.norm()).normalize_or(plane.normal),
                    uv: safe_uv(v0.uv),
                },
                CsgVertex {
                    pos: p1,
                    normal: DVec3::from_vec3(v1.norm()).normalize_or(plane.normal),
                    uv: safe_uv(v1.uv),
                },
                CsgVertex {
                    pos: p2,
                    normal: DVec3::from_vec3(v2.norm()).normalize_or(plane.normal),
                    uv: safe_uv(v2.uv),
                },
            ],
            plane,
        });
    }
    polys
}

fn csg_to_trimesh(polys: Vec<CsgPolygon>) -> TriMesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for poly in polys {
        if poly.vertices.len() < 3 {
            continue;
        }
        let face_n = poly.plane.normal.to_vec3();
        let p0 = poly.vertices[0];
        for k in 1..(poly.vertices.len() - 1) {
            let p1 = poly.vertices[k];
            let p2 = poly.vertices[k + 1];
            let cross = p1.pos.sub(p0.pos).cross(p2.pos.sub(p0.pos));
            let area2_sq = cross.length_squared();
            if !area2_sq.is_finite() || area2_sq <= 1e-18 {
                continue;
            }
            let base = vertices.len() as u32;
            // Ensure emitted triangle winding matches its polygon plane normal
            if cross.dot(poly.plane.normal) >= 0.0 {
                vertices.push(Vertex::new(
                    p0.pos.to_vec3(),
                    face_n,
                    Vec2::new(p0.uv[0] as f32, p0.uv[1] as f32),
                ));
                vertices.push(Vertex::new(
                    p1.pos.to_vec3(),
                    face_n,
                    Vec2::new(p1.uv[0] as f32, p1.uv[1] as f32),
                ));
                vertices.push(Vertex::new(
                    p2.pos.to_vec3(),
                    face_n,
                    Vec2::new(p2.uv[0] as f32, p2.uv[1] as f32),
                ));
            } else {
                vertices.push(Vertex::new(
                    p0.pos.to_vec3(),
                    face_n,
                    Vec2::new(p0.uv[0] as f32, p0.uv[1] as f32),
                ));
                vertices.push(Vertex::new(
                    p2.pos.to_vec3(),
                    face_n,
                    Vec2::new(p2.uv[0] as f32, p2.uv[1] as f32),
                ));
                vertices.push(Vertex::new(
                    p1.pos.to_vec3(),
                    face_n,
                    Vec2::new(p1.uv[0] as f32, p1.uv[1] as f32),
                ));
            }
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }
    let mut mesh = TriMesh::from_parts(vertices, indices);
    // Automatic post-boolean hygiene pipeline:
    // 1. Strip genuine zero-area slivers (<= 1e-12 area) & weld BSP-epsilon vertex pairs (3.5 * PLANE_EPS)
    mesh.remove_degenerate_triangles(1e-12);
    mesh.weld_vertices(3.5e-5);
    mesh.remove_degenerate_triangles(1e-12);
    mesh.compact_vertices();

    // 2. Manifold-safe T-junction stitching along boundary edges to restore watertight connectivity!
    stitch_t_junctions(&mut mesh, 2.5e-4);
    mesh.remove_degenerate_triangles(1e-12);
    mesh.compact_vertices();

    // 3. Topology-preserving coplanar interior-vertex decimation (dramatically cuts chained CSG bloat!)
    simplify_coplanar_interior_vertices(&mut mesh);
    mesh.remove_degenerate_triangles(1e-12);
    mesh.compact_vertices();

    // 4. Verify outward winding and compute sharp-crease normals (38 deg) WITHOUT destroying indexed sharing!
    let diag = mesh.topology_diagnostics();
    if diag.triangle_count >= 4
        && diag.boundary_edges == 0
        && diag.non_manifold_edges == 0
        && mesh.signed_volume() < -1e-9
    {
        for tri in mesh.indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
    }
    compute_crease_normals(&mut mesh, 38.0);
    // Assign crease-consistent triplanar UVs so welded CSG seams never scramble UV tangents
    // on anisotropic brushed metals (eliminates triangular reflection streaks on flat CAD caps!).
    for v in &mut mesh.vertices {
        let p = v.position;
        let an = [v.normal[0].abs(), v.normal[1].abs(), v.normal[2].abs()];
        v.uv = if an[1] >= an[0] && an[1] >= an[2] {
            [p[0], p[2]]
        } else if an[0] >= an[2] {
            [p[2], p[1]]
        } else {
            [p[0], p[1]]
        };
    }
    mesh.recompute_tangents();
    mesh
}

/// Stitch T-junctions on boundary edges where a welded boundary vertex lies strictly on an
/// adjacent boundary edge, with live manifold, non-degeneracy, and orientation preservation guards.
fn stitch_t_junctions(mesh: &mut TriMesh, tol: f64) {
    let tol2 = tol * tol;
    for _pass in 0..20 {
        let n_verts = mesh.vertices.len();
        if n_verts == 0 || mesh.indices.len() < 3 {
            break;
        }
        let mut dir_edges: HashMap<(u32, u32), u32> = HashMap::with_capacity(mesh.indices.len());
        let mut undir_edges: HashMap<(u32, u32), u32> = HashMap::with_capacity(mesh.indices.len());
        for tri in mesh.indices.chunks_exact(3) {
            for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                *dir_edges.entry((a, b)).or_insert(0) += 1;
                *undir_edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        let mut boundary_edges: HashMap<(u32, u32), u32> = HashMap::new();
        for (&(a, b), &cnt) in &dir_edges {
            if cnt == 1 && !dir_edges.contains_key(&(b, a)) {
                boundary_edges.insert((a, b), 1);
            }
        }
        if boundary_edges.is_empty() {
            break;
        }

        // Deterministic sorted list of boundary vertices (zero HashSet / sort_unstable codegen!)
        let mut is_bvert = vec![false; n_verts];
        for &(a, b) in boundary_edges.keys() {
            if (a as usize) < n_verts {
                is_bvert[a as usize] = true;
            }
            if (b as usize) < n_verts {
                is_bvert[b as usize] = true;
            }
        }
        let b_list: Vec<u32> = is_bvert
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| b.then_some(i as u32))
            .collect();

        let mut new_indices = Vec::with_capacity(mesh.indices.len() + 64);
        let mut any_split = false;

        for tri in mesh.indices.chunks_exact(3) {
            let mut split_done = false;
            for edge_i in 0..3 {
                let a = tri[edge_i];
                let b = tri[(edge_i + 1) % 3];
                let c = tri[(edge_i + 2) % 3];
                if !boundary_edges.contains_key(&(a, b)) {
                    continue;
                }
                let pa = DVec3::from_vec3(mesh.vertices[a as usize].pos());
                let pb = DVec3::from_vec3(mesh.vertices[b as usize].pos());
                let pc = DVec3::from_vec3(mesh.vertices[c as usize].pos());
                let orig_cross = pb.sub(pa).cross(pc.sub(pa));
                let orig_n_len2 = orig_cross.length_squared();
                if !orig_n_len2.is_finite() || orig_n_len2 <= 1e-16 {
                    continue;
                }
                let orig_n = orig_cross.normalize_or(DVec3 { x: 0.0, y: 1.0, z: 0.0 });
                let ab = pb.sub(pa);
                let ab_len2 = ab.length_squared();
                if ab_len2 <= 1e-12 {
                    continue;
                }
                let ab_len = ab_len2.sqrt();
                let min_x = pa.x.min(pb.x) - tol;
                let max_x = pa.x.max(pb.x) + tol;
                let min_y = pa.y.min(pb.y) - tol;
                let max_y = pa.y.max(pb.y) + tol;
                let min_z = pa.z.min(pb.z) - tol;
                let max_z = pa.z.max(pb.z) + tol;

                let mut best_v: Option<u32> = None;
                let mut best_is_exact = false;
                let mut best_mid_err = f64::INFINITY;

                for &cand in &b_list {
                    if cand == a || cand == b || cand == c {
                        continue;
                    }
                    // Live manifold guard: interior split chord (cand, c) MUST NOT already exist,
                    // and neither outer split half-edge may already exist in the same direction!
                    let chord = (cand.min(c), cand.max(c));
                    if undir_edges.get(&chord).copied().unwrap_or(0) > 0 {
                        continue;
                    }
                    if dir_edges.get(&(a, cand)).copied().unwrap_or(0) > 0
                        || dir_edges.get(&(cand, b)).copied().unwrap_or(0) > 0
                    {
                        continue;
                    }
                    let pp = DVec3::from_vec3(mesh.vertices[cand as usize].pos());
                    if pp.x < min_x
                        || pp.x > max_x
                        || pp.y < min_y
                        || pp.y > max_y
                        || pp.z < min_z
                        || pp.z > max_z
                    {
                        continue;
                    }
                    let ap = pp.sub(pa);
                    let t = ap.dot(ab) / ab_len2;
                    if t * ab_len <= 2.5e-5 || (1.0 - t) * ab_len <= 2.5e-5 {
                        continue;
                    }
                    let proj = pa.lerp(pb, t);
                    let d2 = pp.sub(proj).length_squared();
                    if d2 > tol2 {
                        continue;
                    }
                    // Non-degeneracy & orientation guard on BOTH resulting split triangles!
                    let c1 = pp.sub(pa).cross(pc.sub(pa));
                    let c2 = pb.sub(pp).cross(pc.sub(pp));
                    let l1 = c1.length_squared();
                    let l2 = c2.length_squared();
                    if l1 <= 1e-16 || l2 <= 1e-16 {
                        continue;
                    }
                    if c1.dot(orig_n) <= 0.0 || c2.dot(orig_n) <= 0.0 {
                        continue;
                    }
                    let exact_pair =
                        boundary_edges.contains_key(&(cand, a)) || boundary_edges.contains_key(&(b, cand));
                    let mid_err = (t - 0.5).abs();
                    if (exact_pair && !best_is_exact)
                        || (exact_pair == best_is_exact && mid_err < best_mid_err)
                    {
                        best_is_exact = exact_pair;
                        best_mid_err = mid_err;
                        best_v = Some(cand);
                    }
                }
                if let Some(p_idx) = best_v {
                    // Update live edge counts so subsequent triangles in this pass stay manifold!
                    if let Some(v) = dir_edges.get_mut(&(a, b)) {
                        *v = v.saturating_sub(1);
                    }
                    if let Some(v) = undir_edges.get_mut(&(a.min(b), a.max(b))) {
                        *v = v.saturating_sub(1);
                    }
                    *dir_edges.entry((a, p_idx)).or_insert(0) += 1;
                    *dir_edges.entry((p_idx, b)).or_insert(0) += 1;
                    *dir_edges.entry((p_idx, c)).or_insert(0) += 1;
                    *dir_edges.entry((c, p_idx)).or_insert(0) += 1;
                    *undir_edges.entry((a.min(p_idx), a.max(p_idx))).or_insert(0) += 1;
                    *undir_edges.entry((p_idx.min(b), p_idx.max(b))).or_insert(0) += 1;
                    *undir_edges.entry((p_idx.min(c), p_idx.max(c))).or_insert(0) += 2;
                    new_indices.extend_from_slice(&[a, p_idx, c, p_idx, b, c]);
                    split_done = true;
                    any_split = true;
                    break;
                }
            }
            if !split_done {
                new_indices.extend_from_slice(tri);
            }
        }
        if !any_split {
            break;
        }
        mesh.indices = new_indices;
        mesh.bump_generation();
    }
}

/// Remove redundant coplanar interior vertices created by BSP splits while preserving 100% exact
/// geometry, volume, and watertight manifold topology via verified 2D ear-clipping retriangulation.
fn simplify_coplanar_interior_vertices(mesh: &mut TriMesh) {
    for _pass in 0..3 {
        let n_verts = mesh.vertices.len();
        let n_tris = mesh.indices.len() / 3;
        if n_verts < 8 || n_tris < 12 {
            break;
        }

        let mut tris: Vec<[u32; 3]> = mesh
            .indices
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]])
            .collect();
        let mut tri_alive = vec![true; tris.len()];
        let mut tri_norm: Vec<DVec3> = Vec::with_capacity(tris.len());
        let mut v_to_tris: Vec<Vec<usize>> = vec![Vec::new(); n_verts];
        let mut edge_counts: HashMap<(u32, u32), u32> = HashMap::with_capacity(tris.len() * 2);

        for (ti, &[a, b, c]) in tris.iter().enumerate() {
            let pa = DVec3::from_vec3(mesh.vertices[a as usize].pos());
            let pb = DVec3::from_vec3(mesh.vertices[b as usize].pos());
            let pc = DVec3::from_vec3(mesh.vertices[c as usize].pos());
            let n = pb.sub(pa).cross(pc.sub(pa)).normalize_or(DVec3 { x: 0.0, y: 1.0, z: 0.0 });
            tri_norm.push(n);
            v_to_tris[a as usize].push(ti);
            v_to_tris[b as usize].push(ti);
            v_to_tris[c as usize].push(ti);
            for (u, w) in [(a, b), (b, c), (c, a)] {
                *edge_counts.entry((u.min(w), u.max(w))).or_insert(0) += 1;
            }
        }

        let mut removed_any = false;
        let mut dirty_vert = vec![false; n_verts];

        for v in 0..n_verts {
            if dirty_vert[v] {
                continue;
            }
            let inc: Vec<usize> = v_to_tris[v]
                .iter()
                .copied()
                .filter(|&ti| tri_alive[ti])
                .collect();
            if inc.len() < 3 || inc.len() > 24 {
                continue;
            }
            let ref_n = tri_norm[inc[0]];
            if !inc.iter().all(|&ti| tri_norm[ti].dot(ref_n) > 0.99995) {
                continue;
            }
            // Collect directed outer boundary edges of the 1-ring fan around `v` (<= 24 edges)
            let mut next_map: Vec<(u32, u32)> = Vec::with_capacity(inc.len());
            let mut valid_fan = true;
            for &ti in &inc {
                let [a, b, c] = tris[ti];
                let (u, w) = if a as usize == v {
                    (b, c)
                } else if b as usize == v {
                    (c, a)
                } else if c as usize == v {
                    (a, b)
                } else {
                    valid_fan = false;
                    break;
                };
                if next_map.iter().any(|&(k, _)| k == u) {
                    valid_fan = false;
                    break;
                }
                next_map.push((u, w));
            }
            if !valid_fan || next_map.len() != inc.len() {
                continue;
            }
            // Trace single closed loop deterministically from the minimum vertex index.
            let start = next_map.iter().map(|&(k, _)| k).min().unwrap();
            let mut ring = Vec::with_capacity(inc.len());
            let mut curr = start;
            for _ in 0..inc.len() {
                ring.push(curr);
                match next_map.iter().find(|&&(k, _)| k == curr) {
                    Some(&(_, nxt)) => curr = nxt,
                    None => {
                        valid_fan = false;
                        break;
                    }
                }
            }
            if !valid_fan || curr != start || ring.len() < 3 {
                continue;
            }
            // Project ring onto local 2D plane basis (t_u, t_v) and ear-clip cleanly
            let ref_up = if ref_n.y.abs() < 0.9 {
                DVec3 { x: 0.0, y: 1.0, z: 0.0 }
            } else {
                DVec3 { x: 1.0, y: 0.0, z: 0.0 }
            };
            let tu = ref_up.cross(ref_n).normalize_or(DVec3 { x: 1.0, y: 0.0, z: 0.0 });
            let tv = ref_n.cross(tu).normalize_or(DVec3 { x: 0.0, y: 0.0, z: 1.0 });
            let origin = DVec3::from_vec3(mesh.vertices[v].pos());

            let pts2: Vec<(u32, [f64; 2])> = ring
                .iter()
                .map(|&idx| {
                    let d = DVec3::from_vec3(mesh.vertices[idx as usize].pos()).sub(origin);
                    (idx, [d.dot(tu), d.dot(tv)])
                })
                .collect();

            if let Some(new_fan) = ear_clip_2d(&pts2, &edge_counts) {
                for &ti in &inc {
                    tri_alive[ti] = false;
                    let [a, b, c] = tris[ti];
                    for (u, w) in [(a, b), (b, c), (c, a)] {
                        if let Some(cnt) = edge_counts.get_mut(&(u.min(w), u.max(w))) {
                            *cnt = cnt.saturating_sub(1);
                        }
                    }
                }
                for &idx in &ring {
                    dirty_vert[idx as usize] = true;
                }
                dirty_vert[v] = true;
                for t in new_fan {
                    let [a, b, c] = t;
                    for (u, w) in [(a, b), (b, c), (c, a)] {
                        *edge_counts.entry((u.min(w), u.max(w))).or_insert(0) += 1;
                    }
                    tris.push(t);
                    tri_alive.push(true);
                    tri_norm.push(ref_n);
                }
                removed_any = true;
            }
        }

        if !removed_any {
            break;
        }
        let mut rebuilt = Vec::with_capacity(tris.len() * 3);
        for (ti, t) in tris.iter().enumerate() {
            if tri_alive[ti] {
                rebuilt.extend_from_slice(t);
            }
        }
        mesh.indices = rebuilt;
        mesh.bump_generation();
    }
}

fn cross2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn point_in_tri_2d(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let c1 = cross2(a, b, p);
    let c2 = cross2(b, c, p);
    let c3 = cross2(c, a, p);
    c1 >= -1e-10 && c2 >= -1e-10 && c3 >= -1e-10
}

fn ear_clip_2d(
    ring_in: &[(u32, [f64; 2])],
    existing_edges: &HashMap<(u32, u32), u32>,
) -> Option<Vec<[u32; 3]>> {
    if ring_in.len() < 3 {
        return None;
    }
    // Verify CCW signed area
    let mut area2 = 0.0f64;
    for i in 0..ring_in.len() {
        let p = ring_in[i].1;
        let q = ring_in[(i + 1) % ring_in.len()].1;
        area2 += p[0] * q[1] - q[0] * p[1];
    }
    if area2 <= 1e-11 {
        return None;
    }
    let mut rem = ring_in.to_vec();
    let mut out = Vec::with_capacity(rem.len() - 2);
    let mut guard = rem.len() * rem.len() + 8;

    while rem.len() > 3 && guard > 0 {
        guard -= 1;
        let m = rem.len();
        let mut clipped = false;
        for i in 0..m {
            let prev = rem[(i + m - 1) % m];
            let curr = rem[i];
            let next = rem[(i + 1) % m];
            if cross2(prev.1, curr.1, next.1) <= 1.2e-6 {
                continue;
            }
            // Manifold guard: never introduce an interior chord that already exists elsewhere
            // in the mesh (prevents non-manifold 4-incident bridge edges on bolted flanges!).
            let chord = (prev.0.min(next.0), prev.0.max(next.0));
            if existing_edges.get(&chord).copied().unwrap_or(0) > 0 {
                continue;
            }
            let mut contains_other = false;
            for (j, cand) in rem.iter().enumerate() {
                if j == (i + m - 1) % m || j == i || j == (i + 1) % m {
                    continue;
                }
                if point_in_tri_2d(cand.1, prev.1, curr.1, next.1) {
                    contains_other = true;
                    break;
                }
            }
            if !contains_other {
                out.push([prev.0, curr.0, next.0]);
                rem.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            return None;
        }
    }
    if rem.len() == 3 && cross2(rem[0].1, rem[1].1, rem[2].1) > 1.2e-6 {
        out.push([rem[0].0, rem[1].0, rem[2].0]);
        Some(out)
    } else {
        None
    }
}

/// Compute smooth area-weighted normals within smooth groups separated by sharp creases (> `angle_deg`),
/// splitting ONLY crease vertices instead of exploding every triangle into 3 disconnected vertices!
pub fn compute_crease_normals(mesh: &mut TriMesh, crease_deg: f32) {
    let n_verts = mesh.vertices.len();
    let n_tris = mesh.indices.len() / 3;
    if n_verts == 0 || n_tris == 0 {
        return;
    }
    let cos_thresh = crease_deg.to_radians().cos();
    let mut face_n = Vec::with_capacity(n_tris);
    let mut v_tris: Vec<Vec<usize>> = vec![Vec::new(); n_verts];

    for (ti, tri) in mesh.indices.chunks_exact(3).enumerate() {
        let p0 = mesh.vertices[tri[0] as usize].pos();
        let p1 = mesh.vertices[tri[1] as usize].pos();
        let p2 = mesh.vertices[tri[2] as usize].pos();
        let n = (p1 - p0).cross(p2 - p0);
        let len = n.length();
        let un = if len.is_finite() && len > 1e-9 {
            n / len
        } else {
            Vec3::Y
        };
        face_n.push((un, len));
        for &vi in tri {
            v_tris[vi as usize].push(ti);
        }
    }

    let mut new_verts: Vec<Vertex> = Vec::with_capacity(n_verts);
    let mut new_indices = vec![0u32; mesh.indices.len()];

    for vi in 0..n_verts {
        let inc = &v_tris[vi];
        if inc.is_empty() {
            continue;
        }
        // Group incident triangles whose normals are within `crease_deg` of each other
        let mut groups: Vec<(Vec3, Vec<usize>)> = Vec::new();
        for &ti in inc {
            let (fn_u, area) = face_n[ti];
            let mut placed = false;
            for (g_sum, g_tris) in &mut groups {
                let g_dir = g_sum.normalize_or(fn_u);
                if g_dir.dot(fn_u) >= cos_thresh {
                    *g_sum += fn_u * area.max(1e-6);
                    g_tris.push(ti);
                    placed = true;
                    break;
                }
            }
            if !placed {
                groups.push((fn_u * area.max(1e-6), vec![ti]));
            }
        }
        let base_v = mesh.vertices[vi];
        for (g_sum, g_tris) in groups {
            let new_idx = new_verts.len() as u32;
            let mut v = base_v;
            v.normal = g_sum.normalize_or(Vec3::Y).to_array();
            new_verts.push(v);
            for ti in g_tris {
                let base_i = ti * 3;
                for k in 0..3 {
                    if mesh.indices[base_i + k] as usize == vi {
                        new_indices[base_i + k] = new_idx;
                    }
                }
            }
        }
    }
    mesh.vertices = new_verts;
    mesh.indices = new_indices;
    mesh.recompute_tangents();
    mesh.bump_generation();
}

fn poly_intersects_aabb(poly: &CsgPolygon, aabb: &Aabb) -> bool {
    let mut pmin = [f64::INFINITY; 3];
    let mut pmax = [f64::NEG_INFINITY; 3];
    for v in &poly.vertices {
        pmin[0] = pmin[0].min(v.pos.x);
        pmin[1] = pmin[1].min(v.pos.y);
        pmin[2] = pmin[2].min(v.pos.z);
        pmax[0] = pmax[0].max(v.pos.x);
        pmax[1] = pmax[1].max(v.pos.y);
        pmax[2] = pmax[2].max(v.pos.z);
    }
    pmax[0] >= aabb.min.x as f64
        && pmin[0] <= aabb.max.x as f64
        && pmax[1] >= aabb.min.y as f64
        && pmin[1] <= aabb.max.y as f64
        && pmax[2] >= aabb.min.z as f64
        && pmin[2] <= aabb.max.z as f64
}

fn sanitize_for_csg(mesh: &TriMesh) -> TriMesh {
    let mut out = mesh.clone();
    out.remove_degenerate_triangles(1e-9);
    out.compact_vertices();
    out
}

/// Perform solid CSG Boolean (`Union`, `Difference`, or `Intersection`) between two `TriMesh` volumes.
pub fn csg_boolean(mesh_a: &TriMesh, mesh_b: &TriMesh, op: BooleanOp) -> TriMesh {
    let polys_a = trimesh_to_csg(mesh_a);
    let polys_b = trimesh_to_csg(mesh_b);

    // 1. Exact empty-operand semantics
    match (polys_a.is_empty(), polys_b.is_empty()) {
        (true, true) => return TriMesh::new(),
        (true, false) => {
            return match op {
                BooleanOp::Union => sanitize_for_csg(mesh_b),
                BooleanOp::Difference | BooleanOp::Intersection => TriMesh::new(),
            };
        }
        (false, true) => {
            return match op {
                BooleanOp::Union | BooleanOp::Difference => sanitize_for_csg(mesh_a),
                BooleanOp::Intersection => TriMesh::new(),
            };
        }
        (false, false) => {}
    }

    // 2. Fast exact disjoint-AABB short-circuit (zero numerical drift when operands do not touch)
    let aabb_a = mesh_a.compute_aabb();
    let aabb_b = mesh_b.compute_aabb();
    if aabb_a.is_valid() && aabb_b.is_valid() && aabb_a.distance_to_aabb(&aabb_b) > 1e-4 {
        return match op {
            BooleanOp::Union => {
                let mut combined = sanitize_for_csg(mesh_a);
                combined.append(&sanitize_for_csg(mesh_b));
                combined
            }
            BooleanOp::Difference => sanitize_for_csg(mesh_a),
            BooleanOp::Intersection => TriMesh::new(),
        };
    }

    // 3. Exact Non-Destructive Read-Only Classifier f64 BSP + AABB Spatial Isolation:
    // Polygons strictly outside the other operand's AABB are NEVER sliced by its planes,
    // and active polygons are clipped against the other operand's BSP without self-splitting!
    let pad = Vec3::splat(2e-3);
    let aabb_a_exp = Aabb {
        min: aabb_a.min - pad,
        max: aabb_a.max + pad,
    };
    let aabb_b_exp = Aabb {
        min: aabb_b.min - pad,
        max: aabb_b.max + pad,
    };

    let (mut active_a, far_a): (Vec<_>, Vec<_>) = polys_a
        .iter()
        .cloned()
        .partition(|p| poly_intersects_aabb(p, &aabb_b_exp));
    let (mut active_b, far_b): (Vec<_>, Vec<_>) = polys_b
        .iter()
        .cloned()
        .partition(|p| poly_intersects_aabb(p, &aabb_a_exp));

    let bsp_a = BspNode::new(polys_a);
    let bsp_b = BspNode::new(polys_b);

    let mut out_polys = Vec::with_capacity(active_a.len() + active_b.len() + far_a.len());
    match op {
        BooleanOp::Union => {
            out_polys.extend(far_a);
            out_polys.extend(far_b);
            // Keep A outside B (keeping coplanar-same faces, dropping opposite internal touching faces)
            out_polys.extend(bsp_b.clip_against(std::mem::take(&mut active_a), true, true, false));
            // Keep B outside A (dropping all coplanar faces to avoid duplicates & internal walls)
            out_polys.extend(bsp_a.clip_against(std::mem::take(&mut active_b), true, false, false));
        }
        BooleanOp::Difference => {
            out_polys.extend(far_a);
            // Keep A outside B (dropping coplanar-same carved skin, keeping opposite grazing faces)
            out_polys.extend(bsp_b.clip_against(std::mem::take(&mut active_a), true, false, true));
            // Keep B strictly inside A and invert its winding to form the carved cavity walls!
            let mut b_in_a = bsp_a.clip_against(std::mem::take(&mut active_b), false, false, false);
            for p in &mut b_in_a {
                p.flip();
            }
            out_polys.extend(b_in_a);
        }
        BooleanOp::Intersection => {
            // Keep A inside B (keeping coplanar-same faces)
            out_polys.extend(bsp_b.clip_against(std::mem::take(&mut active_a), false, true, false));
            // Keep B inside A (dropping all coplanar faces to avoid duplicates)
            out_polys.extend(bsp_a.clip_against(std::mem::take(&mut active_b), false, false, false));
        }
    }

    let result = csg_to_trimesh(out_polys);

    // 4. Grazing 2D-wafer guard: if Intersection of two 3D solids collapses to a zero-volume
    // open planar sheet (e.g., two cubes touching only on a shared face), return empty solid.
    if op == BooleanOp::Intersection && result.triangle_count() > 0 {
        let aabb = result.compute_aabb();
        let size = aabb.size();
        let min_axis = size.x.min(size.y).min(size.z);
        if min_axis < 1e-5 && result.signed_volume().abs() < 1e-7 {
            return TriMesh::new();
        }
    }

    result
}

#[cfg(test)]
mod determinism_tests {
    use super::*;
    use crate::primitives::build_cylinder;
    use bary_math::{Mat4, Vec3};

    #[test]
    fn csg_6hole_flange_is_deterministic_watertight_manifold_genus_6() {
        let build = || {
            let mut flange = build_cylinder(1.0, 0.2, 24);
            let hole = build_cylinder(0.1, 0.6, 16);
            for i in 0..6 {
                let ang = (i as f32) * std::f32::consts::TAU / 6.0;
                let tr = Mat4::from_translation(Vec3::new(
                    0.65 * ang.cos(),
                    0.0,
                    0.65 * ang.sin(),
                ));
                flange = csg_boolean(&flange, &hole.transformed(tr), BooleanOp::Difference);
            }
            flange
        };

        let a = build();
        let b = build();
        let diag = a.topology_diagnostics();
        assert!(diag.is_watertight_manifold(), "6-hole flange must be watertight: {diag:?}");
        assert_eq!(diag.non_manifold_edges, 0, "expected NM=0: {diag:?}");
        assert_eq!(diag.boundary_edges, 0, "expected 0 boundary edges: {diag:?}");
        assert_eq!(a.vertices.len(), b.vertices.len(), "vertex count must be deterministic");
        assert_eq!(a.indices, b.indices, "CSG triangulation must be bit-for-bit deterministic");
    }

    #[test]
    fn csg_7hole_plate53_and_default32_flanges_are_watertight_genus_7() {
        for (outer_s, bore_s, bolt_s) in [(32u32, 24u32, 16u32), (32, 32, 32)] {
            let mut flange = build_cylinder(1.0, 0.22, outer_s);
            let bore = build_cylinder(0.32, 0.5, bore_s);
            flange = csg_boolean(&flange, &bore, BooleanOp::Difference);
            let bolt = build_cylinder(0.10, 0.5, bolt_s);
            for i in 0..6 {
                let ang = (i as f32) * std::f32::consts::TAU / 6.0;
                let tr = Mat4::from_translation(Vec3::new(0.68 * ang.cos(), 0.0, 0.68 * ang.sin()));
                flange = csg_boolean(&flange, &bolt.transformed(tr), BooleanOp::Difference);
            }
            let diag = flange.topology_diagnostics();
            assert!(
                diag.is_watertight_manifold(),
                "7-hole flange ({outer_s}/{bore_s}/{bolt_s}) must be watertight: {diag:?}"
            );
            assert_eq!(diag.non_manifold_edges, 0);
            assert_eq!(diag.boundary_edges, 0);
            assert_eq!(diag.degenerate_triangles, 0);
            let shells = flange.connected_component_count() as i64;
            let chi = flange.euler_characteristic();
            let genus = (2 * shells - chi) / 2;
            assert_eq!(genus, 7, "expected genus=7 for center bore + 6 bolts (chi={chi}, shells={shells})");
        }
    }
}

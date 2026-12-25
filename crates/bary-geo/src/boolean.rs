//! Hardened f64 BSP-tree CSG Solid Boolean Engine (`Union`, `Difference`, `Intersection`)
//! operating on watertight `TriMesh` geometry.
//!
//! Handles exact coplanar/grazing faces, identical overlapping volumes, disjoint volumes,
//! empty meshes, and NaN/degenerate input triangles with deterministic coplanar tie-breaking
//! and automatic post-boolean mesh hygiene (sliver stripping, epsilon vertex welding, outward normals).

use crate::mesh::{TriMesh, Vertex};
use bary_math::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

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

    fn invert(&mut self) {
        for p in &mut self.polygons {
            p.flip();
        }
        if let Some(ref mut pl) = self.plane {
            pl.flip();
        }
        if let Some(ref mut f) = self.front {
            f.invert();
        }
        if let Some(ref mut b) = self.back {
            b.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    fn clip_polygons(&self, polygons: Vec<CsgPolygon>) -> Vec<CsgPolygon> {
        let Some(plane) = self.plane else {
            return polygons;
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for poly in polygons {
            plane.split_polygon(poly, None, &mut front, &mut back);
        }
        let mut out_front = match &self.front {
            Some(f) => f.clip_polygons(front),
            None => front,
        };
        let out_back = match &self.back {
            Some(b) => b.clip_polygons(back),
            None => Vec::new(),
        };
        out_front.extend(out_back);
        out_front
    }

    fn clip_to(&mut self, other: &BspNode) {
        self.polygons = other.clip_polygons(std::mem::take(&mut self.polygons));
        if let Some(ref mut f) = self.front {
            f.clip_to(other);
        }
        if let Some(ref mut b) = self.back {
            b.clip_to(other);
        }
    }

    fn all_polygons(&self, out: &mut Vec<CsgPolygon>) {
        out.extend(self.polygons.iter().cloned());
        if let Some(ref f) = self.front {
            f.all_polygons(out);
        }
        if let Some(ref b) = self.back {
            b.all_polygons(out);
        }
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
            if !area2_sq.is_finite() || area2_sq <= 1e-16 {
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
    // Automatic post-boolean cleanup: remove micro-slivers, weld within epsilon, verify outward winding
    mesh.remove_degenerate_triangles(1e-8);
    mesh.weld_vertices(1e-5);
    mesh.remove_degenerate_triangles(1e-8);
    mesh.compact_vertices();
    // Preserve crisp flat face normals on CSG hard surfaces while verifying outward orientation!
    let diag = mesh.topology_diagnostics();
    if diag.triangle_count >= 4
        && diag.boundary_edges == 0
        && diag.non_manifold_edges == 0
        && mesh.signed_volume() < -1e-9
    {
        mesh.flip_normals();
    } else {
        mesh.make_flat_shaded();
    }
    mesh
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

    // 3. Exact f64 BSP solid boolean
    let mut a = BspNode::new(polys_a);
    let mut b = BspNode::new(polys_b);

    match op {
        BooleanOp::Union => {
            a.clip_to(&b);
            b.clip_to(&a);
            b.invert();
            b.clip_to(&a);
            b.invert();
            let mut b_polys = Vec::new();
            b.all_polygons(&mut b_polys);
            a.build(b_polys, 0);
        }
        BooleanOp::Difference => {
            a.invert();
            a.clip_to(&b);
            b.clip_to(&a);
            b.invert();
            b.clip_to(&a);
            b.invert();
            let mut b_polys = Vec::new();
            b.all_polygons(&mut b_polys);
            a.build(b_polys, 0);
            a.invert();
        }
        BooleanOp::Intersection => {
            a.invert();
            b.clip_to(&a);
            b.invert();
            a.clip_to(&b);
            b.clip_to(&a);
            let mut b_polys = Vec::new();
            b.all_polygons(&mut b_polys);
            a.build(b_polys, 0);
            a.invert();
        }
    }

    let mut out_polys = Vec::new();
    a.all_polygons(&mut out_polys);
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

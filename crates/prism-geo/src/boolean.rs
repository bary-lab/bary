//! Exact BSP-tree CSG Solid Boolean Engine (`Union`, `Difference`, `Intersection`)
//! operating on watertight `TriMesh` geometry.

use crate::mesh::{TriMesh, Vertex};
use prism_math::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOp {
    Union,
    Difference,
    Intersection,
}

const PLANE_EPS: f32 = 1e-4;

#[derive(Clone)]
struct CsgVertex {
    pos: Vec3,
    normal: Vec3,
    uv: Vec2,
}

impl CsgVertex {
    fn lerp(&self, other: &Self, t: f32) -> Self {
        Self {
            pos: self.pos.lerp(other.pos, t),
            normal: self.normal.lerp(other.normal, t).normalize_or(self.normal),
            uv: self.uv.lerp(other.uv, t),
        }
    }

    fn flip(&mut self) {
        self.normal = -self.normal;
    }
}

#[derive(Clone)]
struct Plane {
    normal: Vec3,
    w: f32,
}

impl Plane {
    fn from_points(a: Vec3, b: Vec3, c: Vec3) -> Option<Self> {
        let n = (b - a).cross(c - a);
        let len = n.length();
        if len < 1e-7 {
            return None;
        }
        let normal = n / len;
        Some(Self {
            normal,
            w: normal.dot(a),
        })
    }

    fn flip(&mut self) {
        self.normal = -self.normal;
        self.w = -self.w;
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
            let t = self.normal.dot(v.pos) - self.w;
            let ty = if t < -PLANE_EPS {
                BACK
            } else if t > PLANE_EPS {
                FRONT
            } else {
                COPLANAR
            };
            poly_type |= ty;
            types.push(ty);
        }

        match poly_type {
            COPLANAR => {
                if let Some(ref mut out) = coplanar_out {
                    out.push(poly);
                } else if self.normal.dot(poly.plane.normal) > 0.0 {
                    front.push(poly);
                } else {
                    back.push(poly);
                }
            }
            FRONT => front.push(poly),
            BACK => back.push(poly),
            SPANNING | _ => {
                let mut f = Vec::new();
                let mut b = Vec::new();
                let n = poly.vertices.len();
                for i in 0..n {
                    let j = (i + 1) % n;
                    let ti = types[i];
                    let tj = types[j];
                    let vi = &poly.vertices[i];
                    let vj = &poly.vertices[j];
                    if ti != BACK {
                        f.push(vi.clone());
                    }
                    if ti != FRONT {
                        b.push(vi.clone());
                    }
                    if (ti | tj) == SPANNING {
                        let denom = self.normal.dot(vj.pos - vi.pos);
                        let t = if denom.abs() > 1e-8 {
                            ((self.w - self.normal.dot(vi.pos)) / denom).clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        let v = vi.lerp(vj, t);
                        f.push(v.clone());
                        b.push(v);
                    }
                }
                if f.len() >= 3 {
                    front.push(CsgPolygon {
                        vertices: f,
                        plane: poly.plane.clone(),
                    });
                }
                if b.len() >= 3 {
                    back.push(CsgPolygon {
                        vertices: b,
                        plane: poly.plane,
                    });
                }
            }
        }
    }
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
        if depth > 4096 {
            self.polygons.extend(polygons);
            return;
        }
        if self.plane.is_none() {
            // Choose middle polygon as pivot to keep tree balanced on ordered primitives
            self.plane = Some(polygons[polygons.len() / 2].plane.clone());
        }
        let plane = self.plane.clone().unwrap();
        let mut front = Vec::new();
        let mut back = Vec::new();

        for poly in polygons {
            plane.split_polygon(
                poly,
                Some(&mut self.polygons),
                &mut front,
                &mut back,
            );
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
        let Some(ref plane) = self.plane else {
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

fn trimesh_to_csg(mesh: &TriMesh) -> Vec<CsgPolygon> {
    let mut polys = Vec::with_capacity(mesh.triangle_count());
    for tri in mesh.indices.chunks_exact(3) {
        let v0 = mesh.vertices[tri[0] as usize];
        let v1 = mesh.vertices[tri[1] as usize];
        let v2 = mesh.vertices[tri[2] as usize];
        let Some(plane) = Plane::from_points(v0.pos(), v1.pos(), v2.pos()) else {
            continue;
        };
        polys.push(CsgPolygon {
            vertices: vec![
                CsgVertex {
                    pos: v0.pos(),
                    normal: v0.norm(),
                    uv: Vec2::from_array(v0.uv),
                },
                CsgVertex {
                    pos: v1.pos(),
                    normal: v1.norm(),
                    uv: Vec2::from_array(v1.uv),
                },
                CsgVertex {
                    pos: v2.pos(),
                    normal: v2.norm(),
                    uv: Vec2::from_array(v2.uv),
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
        let base = vertices.len() as u32;
        for v in &poly.vertices {
            vertices.push(Vertex::new(v.pos, poly.plane.normal, v.uv));
        }
        for k in 1..(poly.vertices.len() - 1) {
            indices.extend_from_slice(&[base, base + k as u32, base + k as u32 + 1]);
        }
    }
    TriMesh::from_parts(vertices, indices)
}

/// Perform solid CSG Boolean (`Union`, `Difference`, or `Intersection`) between two `TriMesh` volumes.
pub fn csg_boolean(mesh_a: &TriMesh, mesh_b: &TriMesh, op: BooleanOp) -> TriMesh {
    let mut a = BspNode::new(trimesh_to_csg(mesh_a));
    let mut b = BspNode::new(trimesh_to_csg(mesh_b));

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
    csg_to_trimesh(out_polys)
}

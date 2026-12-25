use crate::mesh::{TriMesh, Vertex};
use prism_math::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// Parametric primitive specifications with sensible defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrimitiveSpec {
    Cube {
        #[serde(default = "default_one_vec3")]
        size: [f32; 3],
    },
    UvSphere {
        #[serde(default = "default_half")]
        radius: f32,
        #[serde(default = "default_32")]
        segments: u32,
        #[serde(default = "default_16")]
        rings: u32,
    },
    IcoSphere {
        #[serde(default = "default_half")]
        radius: f32,
        #[serde(default = "default_2")]
        subdivisions: u32,
    },
    Cylinder {
        #[serde(default = "default_half")]
        radius: f32,
        #[serde(default = "default_one")]
        height: f32,
        #[serde(default = "default_32")]
        segments: u32,
    },
    Cone {
        #[serde(default = "default_half")]
        radius: f32,
        #[serde(default = "default_one")]
        height: f32,
        #[serde(default = "default_32")]
        segments: u32,
    },
    Torus {
        #[serde(default = "default_06")]
        major_radius: f32,
        #[serde(default = "default_02")]
        minor_radius: f32,
        #[serde(default = "default_48")]
        major_segments: u32,
        #[serde(default = "default_24")]
        minor_segments: u32,
    },
    Plane {
        #[serde(default = "default_two")]
        width: f32,
        #[serde(default = "default_two")]
        depth: f32,
        #[serde(default = "default_one_u32")]
        subdivisions_x: u32,
        #[serde(default = "default_one_u32")]
        subdivisions_z: u32,
    },
    Capsule {
        #[serde(default = "default_035")]
        radius: f32,
        #[serde(default = "default_one")]
        height: f32,
        #[serde(default = "default_32")]
        segments: u32,
        #[serde(default = "default_8")]
        rings: u32,
    },
}

fn default_one_vec3() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
fn default_one() -> f32 {
    1.0
}
fn default_two() -> f32 {
    2.0
}
fn default_half() -> f32 {
    0.5
}
fn default_06() -> f32 {
    0.6
}
fn default_02() -> f32 {
    0.2
}
fn default_035() -> f32 {
    0.35
}
fn default_one_u32() -> u32 {
    1
}
fn default_2() -> u32 {
    2
}
fn default_8() -> u32 {
    8
}
fn default_16() -> u32 {
    16
}
fn default_24() -> u32 {
    24
}
fn default_32() -> u32 {
    32
}
fn default_48() -> u32 {
    48
}

impl PrimitiveSpec {
    pub fn build(&self) -> TriMesh {
        match *self {
            PrimitiveSpec::Cube { size } => build_cube(Vec3::from_array(size)),
            PrimitiveSpec::UvSphere {
                radius,
                segments,
                rings,
            } => build_uv_sphere(radius.max(1e-4), segments.max(3), rings.max(2)),
            PrimitiveSpec::IcoSphere {
                radius,
                subdivisions,
            } => build_icosphere(radius.max(1e-4), subdivisions.min(7)),
            PrimitiveSpec::Cylinder {
                radius,
                height,
                segments,
            } => build_cylinder(radius.max(1e-4), height.max(1e-4), segments.max(3)),
            PrimitiveSpec::Cone {
                radius,
                height,
                segments,
            } => build_cone(radius.max(1e-4), height.max(1e-4), segments.max(3)),
            PrimitiveSpec::Torus {
                major_radius,
                minor_radius,
                major_segments,
                minor_segments,
            } => build_torus(
                major_radius.max(1e-4),
                minor_radius.max(1e-4),
                major_segments.max(3),
                minor_segments.max(3),
            ),
            PrimitiveSpec::Plane {
                width,
                depth,
                subdivisions_x,
                subdivisions_z,
            } => build_plane(
                width.max(1e-4),
                depth.max(1e-4),
                subdivisions_x.max(1),
                subdivisions_z.max(1),
            ),
            PrimitiveSpec::Capsule {
                radius,
                height,
                segments,
                rings,
            } => build_capsule(
                radius.max(1e-4),
                height.max(1e-4),
                segments.max(3),
                rings.max(2),
            ),
        }
    }
}

pub fn build_cube(size: Vec3) -> TriMesh {
    let h = size * 0.5;
    let faces: [([Vec3; 4], Vec3); 6] = [
        // +Z front
        (
            [
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
            ],
            Vec3::Z,
        ),
        // -Z back
        (
            [
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
            ],
            Vec3::NEG_Z,
        ),
        // +X right
        (
            [
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, h.z),
            ],
            Vec3::X,
        ),
        // -X left
        (
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::NEG_X,
        ),
        // +Y top
        (
            [
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::Y,
        ),
        // -Y bottom
        (
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(-h.x, -h.y, h.z),
            ],
            Vec3::NEG_Y,
        ),
    ];

    let uvs = [
        Vec2::new(0.0, 1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(0.0, 0.0),
    ];

    let mut vertices = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (corners, normal) in faces {
        let base = vertices.len() as u32;
        for (pos, uv) in corners.into_iter().zip(uvs) {
            vertices.push(Vertex::new(pos, normal, uv));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    TriMesh::from_parts(vertices, indices)
}

pub fn build_uv_sphere(radius: f32, segments: u32, rings: u32) -> TriMesh {
    let mut vertices = Vec::with_capacity(((rings + 1) * (segments + 1)) as usize);
    let mut indices = Vec::with_capacity((rings * segments * 6) as usize);

    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let phi = v * PI;
        let sin_phi = phi.sin();
        let cos_phi = phi.cos();

        for s in 0..=segments {
            let u = s as f32 / segments as f32;
            let theta = u * TAU;
            let n = Vec3::new(sin_phi * theta.cos(), cos_phi, sin_phi * theta.sin());
            vertices.push(Vertex::new(n * radius, n, Vec2::new(u, v)));
        }
    }

    let stride = segments + 1;
    for r in 0..rings {
        for s in 0..segments {
            let i0 = r * stride + s;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            if r > 0 {
                indices.extend_from_slice(&[i0, i1, i2]);
            }
            if r < rings - 1 {
                indices.extend_from_slice(&[i1, i3, i2]);
            }
        }
    }
    TriMesh::from_parts(vertices, indices)
}

pub fn build_icosphere(radius: f32, subdivisions: u32) -> TriMesh {
    let t = (1.0 + 5.0_f32.sqrt()) * 0.5;
    let mut positions = vec![
        Vec3::new(-1.0, t, 0.0).normalize(),
        Vec3::new(1.0, t, 0.0).normalize(),
        Vec3::new(-1.0, -t, 0.0).normalize(),
        Vec3::new(1.0, -t, 0.0).normalize(),
        Vec3::new(0.0, -1.0, t).normalize(),
        Vec3::new(0.0, 1.0, t).normalize(),
        Vec3::new(0.0, -1.0, -t).normalize(),
        Vec3::new(0.0, 1.0, -t).normalize(),
        Vec3::new(t, 0.0, -1.0).normalize(),
        Vec3::new(t, 0.0, 1.0).normalize(),
        Vec3::new(-t, 0.0, -1.0).normalize(),
        Vec3::new(-t, 0.0, 1.0).normalize(),
    ];

    let mut tris: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];

    for _ in 0..subdivisions {
        let mut midpoint_cache: HashMap<(u32, u32), u32> = HashMap::new();
        let mut next_tris = Vec::with_capacity(tris.len() * 4);
        let mut get_mid = |a: u32, b: u32, positions: &mut Vec<Vec3>| -> u32 {
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(&idx) = midpoint_cache.get(&key) {
                return idx;
            }
            let mid = (positions[a as usize] + positions[b as usize]).normalize();
            let idx = positions.len() as u32;
            positions.push(mid);
            midpoint_cache.insert(key, idx);
            idx
        };

        for [a, b, c] in tris {
            let ab = get_mid(a, b, &mut positions);
            let bc = get_mid(b, c, &mut positions);
            let ca = get_mid(c, a, &mut positions);
            next_tris.push([a, ab, ca]);
            next_tris.push([b, bc, ab]);
            next_tris.push([c, ca, bc]);
            next_tris.push([ab, bc, ca]);
        }
        tris = next_tris;
    }

    let vertices = positions
        .into_iter()
        .map(|n| {
            let u = 0.5 + n.z.atan2(n.x) / TAU;
            let v = 0.5 - n.y.asin() / PI;
            Vertex::new(n * radius, n, Vec2::new(u, v))
        })
        .collect();
    let mut indices = Vec::with_capacity(tris.len() * 3);
    for [a, b, c] in tris {
        indices.extend_from_slice(&[a, b, c]);
    }
    TriMesh::from_parts(vertices, indices)
}

pub fn build_cylinder(radius: f32, height: f32, segments: u32) -> TriMesh {
    let half_h = height * 0.5;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    // Side wall
    let side_base = vertices.len() as u32;
    for s in 0..=segments {
        let u = s as f32 / segments as f32;
        let theta = u * TAU;
        let (ct, st) = (theta.cos(), theta.sin());
        let n = Vec3::new(ct, 0.0, st);
        vertices.push(Vertex::new(
            Vec3::new(radius * ct, -half_h, radius * st),
            n,
            Vec2::new(u, 1.0),
        ));
        vertices.push(Vertex::new(
            Vec3::new(radius * ct, half_h, radius * st),
            n,
            Vec2::new(u, 0.0),
        ));
    }
    for s in 0..segments {
        let b = side_base + s * 2;
        indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
    }

    // Top cap (+Y)
    let top_center = vertices.len() as u32;
    vertices.push(Vertex::new(
        Vec3::new(0.0, half_h, 0.0),
        Vec3::Y,
        Vec2::new(0.5, 0.5),
    ));
    let top_ring = vertices.len() as u32;
    for s in 0..=segments {
        let theta = (s as f32 / segments as f32) * TAU;
        let (ct, st) = (theta.cos(), theta.sin());
        vertices.push(Vertex::new(
            Vec3::new(radius * ct, half_h, radius * st),
            Vec3::Y,
            Vec2::new(0.5 + 0.5 * ct, 0.5 + 0.5 * st),
        ));
    }
    for s in 0..segments {
        indices.extend_from_slice(&[top_center, top_ring + s + 1, top_ring + s]);
    }

    // Bottom cap (-Y)
    let bot_center = vertices.len() as u32;
    vertices.push(Vertex::new(
        Vec3::new(0.0, -half_h, 0.0),
        Vec3::NEG_Y,
        Vec2::new(0.5, 0.5),
    ));
    let bot_ring = vertices.len() as u32;
    for s in 0..=segments {
        let theta = (s as f32 / segments as f32) * TAU;
        let (ct, st) = (theta.cos(), theta.sin());
        vertices.push(Vertex::new(
            Vec3::new(radius * ct, -half_h, radius * st),
            Vec3::NEG_Y,
            Vec2::new(0.5 + 0.5 * ct, 0.5 - 0.5 * st),
        ));
    }
    for s in 0..segments {
        indices.extend_from_slice(&[bot_center, bot_ring + s, bot_ring + s + 1]);
    }

    TriMesh::from_parts(vertices, indices)
}

pub fn build_cone(radius: f32, height: f32, segments: u32) -> TriMesh {
    let half_h = height * 0.5;
    let slope = radius / height;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for s in 0..segments {
        let u0 = s as f32 / segments as f32;
        let u1 = (s + 1) as f32 / segments as f32;
        let t0 = u0 * TAU;
        let t1 = u1 * TAU;
        let tm = 0.5 * (t0 + t1);

        let n0 = Vec3::new(t0.cos(), slope, t0.sin()).normalize();
        let n1 = Vec3::new(t1.cos(), slope, t1.sin()).normalize();
        let nm = Vec3::new(tm.cos(), slope, tm.sin()).normalize();

        let base = vertices.len() as u32;
        vertices.push(Vertex::new(
            Vec3::new(0.0, half_h, 0.0),
            nm,
            Vec2::new(0.5 * (u0 + u1), 0.0),
        ));
        vertices.push(Vertex::new(
            Vec3::new(radius * t1.cos(), -half_h, radius * t1.sin()),
            n1,
            Vec2::new(u1, 1.0),
        ));
        vertices.push(Vertex::new(
            Vec3::new(radius * t0.cos(), -half_h, radius * t0.sin()),
            n0,
            Vec2::new(u0, 1.0),
        ));
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    // Bottom cap
    let center = vertices.len() as u32;
    vertices.push(Vertex::new(
        Vec3::new(0.0, -half_h, 0.0),
        Vec3::NEG_Y,
        Vec2::new(0.5, 0.5),
    ));
    let ring = vertices.len() as u32;
    for s in 0..=segments {
        let theta = (s as f32 / segments as f32) * TAU;
        let (ct, st) = (theta.cos(), theta.sin());
        vertices.push(Vertex::new(
            Vec3::new(radius * ct, -half_h, radius * st),
            Vec3::NEG_Y,
            Vec2::new(0.5 + 0.5 * ct, 0.5 - 0.5 * st),
        ));
    }
    for s in 0..segments {
        indices.extend_from_slice(&[center, ring + s, ring + s + 1]);
    }

    TriMesh::from_parts(vertices, indices)
}

pub fn build_torus(
    major_radius: f32,
    minor_radius: f32,
    major_segments: u32,
    minor_segments: u32,
) -> TriMesh {
    let mut vertices = Vec::with_capacity(((major_segments + 1) * (minor_segments + 1)) as usize);
    let mut indices = Vec::with_capacity((major_segments * minor_segments * 6) as usize);

    for i in 0..=major_segments {
        let u = i as f32 / major_segments as f32;
        let theta = u * TAU;
        let (ct, st) = (theta.cos(), theta.sin());
        let center = Vec3::new(major_radius * ct, 0.0, major_radius * st);

        for j in 0..=minor_segments {
            let v = j as f32 / minor_segments as f32;
            let phi = v * TAU;
            let (cp, sp) = (phi.cos(), phi.sin());
            let normal = Vec3::new(ct * cp, sp, st * cp).normalize();
            let pos = center + normal * minor_radius;
            vertices.push(Vertex::new(pos, normal, Vec2::new(u, v)));
        }
    }

    let stride = minor_segments + 1;
    for i in 0..major_segments {
        for j in 0..minor_segments {
            let a = i * stride + j;
            let b = (i + 1) * stride + j;
            let c = (i + 1) * stride + j + 1;
            let d = i * stride + j + 1;
            indices.extend_from_slice(&[a, d, b, b, d, c]);
        }
    }

    TriMesh::from_parts(vertices, indices)
}

pub fn build_plane(width: f32, depth: f32, sub_x: u32, sub_z: u32) -> TriMesh {
    let mut vertices = Vec::with_capacity(((sub_x + 1) * (sub_z + 1)) as usize);
    let mut indices = Vec::with_capacity((sub_x * sub_z * 6) as usize);

    for iz in 0..=sub_z {
        let v = iz as f32 / sub_z as f32;
        let z = (v - 0.5) * depth;
        for ix in 0..=sub_x {
            let u = ix as f32 / sub_x as f32;
            let x = (u - 0.5) * width;
            vertices.push(Vertex::new(Vec3::new(x, 0.0, z), Vec3::Y, Vec2::new(u, v)));
        }
    }

    let stride = sub_x + 1;
    for iz in 0..sub_z {
        for ix in 0..sub_x {
            let a = iz * stride + ix;
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    TriMesh::from_parts(vertices, indices)
}

pub fn build_capsule(radius: f32, height: f32, segments: u32, rings: u32) -> TriMesh {
    let half_cyl = (height * 0.5 - radius).max(0.0);
    let total_rings = rings * 2 + 1;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for r in 0..=total_rings {
        let (phi, y_offset, v) = if r <= rings {
            let frac = r as f32 / rings as f32;
            (frac * (PI * 0.5), half_cyl, frac * 0.4)
        } else {
            let frac = (r - rings - 1) as f32 / rings as f32;
            (PI * 0.5 + frac * (PI * 0.5), -half_cyl, 0.6 + frac * 0.4)
        };
        let sin_p = phi.sin();
        let cos_p = phi.cos();
        for s in 0..=segments {
            let u = s as f32 / segments as f32;
            let theta = u * TAU;
            let n = Vec3::new(sin_p * theta.cos(), cos_p, sin_p * theta.sin());
            let pos = n * radius + Vec3::new(0.0, y_offset, 0.0);
            vertices.push(Vertex::new(pos, n, Vec2::new(u, v)));
        }
    }

    let stride = segments + 1;
    for r in 0..total_rings {
        for s in 0..segments {
            let i0 = r * stride + s;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            if r > 0 {
                indices.extend_from_slice(&[i0, i1, i2]);
            }
            if r < total_rings - 1 {
                indices.extend_from_slice(&[i1, i3, i2]);
            }
        }
    }
    TriMesh::from_parts(vertices, indices)
}

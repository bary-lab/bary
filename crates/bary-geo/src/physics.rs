//! Real-Time Physics Simulation Engine:
//! 1. Sequential-Impulse Rigid Body Dynamics (Sphere/Box/Ground collisions, restitution, friction)
//! 2. Parallel Extended Position-Based Dynamics (XPBD) Cloth & Soft-Body Draping Solver
//!
//! Hardened against zero/negative/huge `dt`, zero-mass & coincident XPBD constraints,
//! and NaN/Inf velocity or position propagation.

use crate::mesh::TriMesh;
use bary_math::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyMotion {
    Static,
    Dynamic,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum ColliderShape {
    Sphere { radius: f32 },
    Box { half_extents: [f32; 3] },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RigidBodyState {
    pub motion: BodyMotion,
    pub collider: ColliderShape,
    pub mass: f32,
    pub restitution: f32,
    pub friction: f32,
    #[serde(default)]
    pub velocity: [f32; 3],
    #[serde(default)]
    pub angular_velocity: [f32; 3],
}

impl Default for RigidBodyState {
    fn default() -> Self {
        Self {
            motion: BodyMotion::Dynamic,
            collider: ColliderShape::Sphere { radius: 0.5 },
            mass: 1.0,
            restitution: 0.45,
            friction: 0.5,
            velocity: [0.0; 3],
            angular_velocity: [0.0; 3],
        }
    }
}

/// Lightweight rigid-body snapshot used by the physics solver step.
pub struct SolverBody {
    pub id: u64,
    pub pos: Vec3,
    pub vel: Vec3,
    pub inv_mass: f32,
    pub restitution: f32,
    pub friction: f32,
    pub collider: ColliderShape,
}

#[inline]
fn sanitize_vec3(v: Vec3) -> Vec3 {
    Vec3::new(
        if v.x.is_finite() { v.x } else { 0.0 },
        if v.y.is_finite() { v.y } else { 0.0 },
        if v.z.is_finite() { v.z } else { 0.0 },
    )
}

#[inline]
fn sanitize_collider(c: ColliderShape) -> ColliderShape {
    match c {
        ColliderShape::Sphere { radius } => ColliderShape::Sphere {
            radius: if radius.is_finite() && radius > 0.0 {
                radius
            } else {
                0.0
            },
        },
        ColliderShape::Box { half_extents } => ColliderShape::Box {
            half_extents: [
                if half_extents[0].is_finite() && half_extents[0] > 0.0 {
                    half_extents[0]
                } else {
                    0.0
                },
                if half_extents[1].is_finite() && half_extents[1] > 0.0 {
                    half_extents[1]
                } else {
                    0.0
                },
                if half_extents[2].is_finite() && half_extents[2] > 0.0 {
                    half_extents[2]
                } else {
                    0.0
                },
            ],
        },
    }
}

/// Step rigid bodies forward by `dt` seconds with gravity, ground plane (`y = floor_y`),
/// and pairwise Sphere/Box collision impulses.
pub fn step_rigid_bodies(bodies: &mut [SolverBody], gravity: Vec3, floor_y: f32, dt: f32) {
    if !dt.is_finite() || dt <= 0.0 || bodies.is_empty() {
        return;
    }

    let safe_gravity = sanitize_vec3(gravity);
    let has_floor = floor_y.is_finite();
    let clamped_dt = dt.min(0.05);
    let substeps = 4u32;
    let h = clamped_dt / substeps as f32;
    if !h.is_finite() || h <= 1e-7 {
        return;
    }

    // Sanitize incoming body states so NaN/Inf never propagates through pairwise contacts
    for b in bodies.iter_mut() {
        b.pos = sanitize_vec3(b.pos);
        b.vel = sanitize_vec3(b.vel);
        b.inv_mass = if b.inv_mass.is_finite() && b.inv_mass > 0.0 {
            b.inv_mass
        } else {
            0.0
        };
        b.restitution = if b.restitution.is_finite() {
            b.restitution.clamp(0.0, 1.0)
        } else {
            0.0
        };
        b.friction = if b.friction.is_finite() {
            b.friction.clamp(0.0, 2.0)
        } else {
            0.5
        };
        b.collider = sanitize_collider(b.collider);
    }

    for _ in 0..substeps {
        // 1. Integrate forces & positions
        for b in bodies.iter_mut() {
            if b.inv_mass <= 0.0 {
                continue;
            }
            let next_vel = (b.vel + safe_gravity * h) * (1.0 - 0.04 * h).max(0.0);
            if next_vel.is_finite() {
                b.vel = next_vel.clamp(Vec3::splat(-1e4), Vec3::splat(1e4));
            }
            let next_pos = b.pos + b.vel * h;
            if next_pos.is_finite() {
                b.pos = next_pos;
            }

            // Ground plane contact
            if has_floor {
                let bottom_extent = match b.collider {
                    ColliderShape::Sphere { radius } => radius,
                    ColliderShape::Box { half_extents } => half_extents[1],
                };
                let pen = (floor_y + bottom_extent) - b.pos.y;
                if pen > 0.0 && pen.is_finite() {
                    b.pos.y += pen;
                    if b.vel.y < 0.0 {
                        b.vel.y = if b.vel.y.abs() > 0.25 {
                            -b.vel.y * b.restitution
                        } else {
                            0.0
                        };
                        let damp = (1.0 - b.friction * 8.0 * h).clamp(0.0, 1.0);
                        b.vel.x *= damp;
                        b.vel.z *= damp;
                    }
                }
            }
        }

        // 2. Pairwise Sequential Impulse collisions (Sphere-Sphere, Sphere-Box, Box-Box AABB)
        let n = bodies.len();
        for i in 0..n {
            for j in (i + 1)..n {
                let (left, right) = bodies.split_at_mut(j);
                let a = &mut left[i];
                let b = &mut right[0];
                let total_inv = a.inv_mass + b.inv_mass;
                if !total_inv.is_finite() || total_inv <= 1e-8 {
                    continue;
                }
                if let Some((normal, penetration)) = compute_contact(a, b) {
                    if !normal.is_finite() || !penetration.is_finite() || penetration <= 0.0 {
                        continue;
                    }
                    // Positional correction (Baumgarte)
                    let corr = normal * (penetration * 0.85 / total_inv);
                    if corr.is_finite() {
                        a.pos -= corr * a.inv_mass;
                        b.pos += corr * b.inv_mass;
                    }

                    // Relative velocity along contact normal
                    let rel_v = b.vel - a.vel;
                    let vn = rel_v.dot(normal);
                    if vn.is_finite() && vn < 0.0 {
                        let e = a.restitution.min(b.restitution);
                        let j_imp = -(1.0 + e) * vn / total_inv;
                        if j_imp.is_finite() {
                            let impulse = normal * j_imp;
                            a.vel -= impulse * a.inv_mass;
                            b.vel += impulse * b.inv_mass;

                            // Tangential friction
                            let tangent = rel_v - normal * vn;
                            let t_len = tangent.length();
                            if t_len.is_finite() && t_len > 1e-5 {
                                let t_dir = tangent / t_len;
                                let mu = (a.friction + b.friction) * 0.5;
                                let jt =
                                    (-rel_v.dot(t_dir) / total_inv).clamp(-j_imp * mu, j_imp * mu);
                                if jt.is_finite() {
                                    a.vel -= t_dir * (jt * a.inv_mass);
                                    b.vel += t_dir * (jt * b.inv_mass);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn compute_contact(a: &SolverBody, b: &SolverBody) -> Option<(Vec3, f32)> {
    match (a.collider, b.collider) {
        (ColliderShape::Sphere { radius: ra }, ColliderShape::Sphere { radius: rb }) => {
            let diff = b.pos - a.pos;
            let dist = diff.length();
            let sum_r = ra + rb;
            if dist.is_finite() && dist < sum_r {
                let normal = if dist > 1e-5 { diff / dist } else { Vec3::Y };
                Some((normal, sum_r - dist))
            } else {
                None
            }
        }
        (ColliderShape::Box { half_extents: ha }, ColliderShape::Box { half_extents: hb }) => {
            let ha = Vec3::from_array(ha);
            let hb = Vec3::from_array(hb);
            let d = b.pos - a.pos;
            let ox = (ha.x + hb.x) - d.x.abs();
            let oy = (ha.y + hb.y) - d.y.abs();
            let oz = (ha.z + hb.z) - d.z.abs();
            if ox > 0.0 && oy > 0.0 && oz > 0.0 {
                let sx = if d.x >= 0.0 { 1.0 } else { -1.0 };
                let sy = if d.y >= 0.0 { 1.0 } else { -1.0 };
                let sz = if d.z >= 0.0 { 1.0 } else { -1.0 };
                if ox <= oy && ox <= oz {
                    Some((Vec3::new(sx, 0.0, 0.0), ox))
                } else if oy <= oz {
                    Some((Vec3::new(0.0, sy, 0.0), oy))
                } else {
                    Some((Vec3::new(0.0, 0.0, sz), oz))
                }
            } else {
                None
            }
        }
        (ColliderShape::Sphere { radius }, ColliderShape::Box { half_extents }) => {
            let he = Vec3::from_array(half_extents);
            let local = a.pos - b.pos;
            let closest = local.clamp(-he, he);
            let diff = local - closest;
            let dist = diff.length();
            if dist.is_finite() && dist < radius {
                let n_b_to_a = if dist > 1e-5 { diff / dist } else { Vec3::Y };
                Some((-n_b_to_a, radius - dist))
            } else {
                None
            }
        }
        (ColliderShape::Box { half_extents }, ColliderShape::Sphere { radius }) => {
            let he = Vec3::from_array(half_extents);
            let local = b.pos - a.pos;
            let closest = local.clamp(-he, he);
            let diff = local - closest;
            let dist = diff.length();
            if dist.is_finite() && dist < radius {
                let normal = if dist > 1e-5 { diff / dist } else { Vec3::Y };
                Some((normal, radius - dist))
            } else {
                None
            }
        }
    }
}

/// XPBD Cloth constraint between vertex pair `(i, j)`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ClothConstraint {
    pub a: u32,
    pub b: u32,
    pub rest_len: f32,
    pub compliance: f32,
}

/// Extended Position-Based Dynamics (XPBD) Cloth & Soft-Body state attached to a mesh entity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClothState {
    pub positions: Vec<[f32; 3]>,
    pub prev_positions: Vec<[f32; 3]>,
    pub inv_masses: Vec<f32>,
    pub constraints: Vec<ClothConstraint>,
    pub wind: [f32; 3],
    pub damping: f32,
    pub sim_time: f32,
}

impl ClothState {
    /// Build an XPBD cloth simulation directly from any `TriMesh` (e.g. a subdivided plane),
    /// extracting all structural edge constraints and optionally pinning top/corner vertices.
    pub fn from_mesh(mesh: &TriMesh, pinned_vertices: &[u32], stiffness: f32) -> Self {
        let positions: Vec<[f32; 3]> = mesh
            .vertices
            .iter()
            .map(|v| sanitize_vec3(v.pos()).to_array())
            .collect();
        let prev_positions = positions.clone();
        let mut inv_masses = vec![1.0f32; positions.len()];
        for &pin in pinned_vertices {
            if (pin as usize) < inv_masses.len() {
                inv_masses[pin as usize] = 0.0;
            }
        }

        let safe_stiffness = if stiffness.is_finite() {
            stiffness.clamp(0.05, 0.999)
        } else {
            0.9
        };
        let compliance = (1.0 - safe_stiffness) * 0.002;
        let mut edges: HashMap<(u32, u32), f32> = HashMap::new();
        let n_pos = positions.len();
        for tri in mesh.indices.chunks_exact(3) {
            for (u, v) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                if u == v || (u as usize) >= n_pos || (v as usize) >= n_pos {
                    continue;
                }
                let key = if u < v { (u, v) } else { (v, u) };
                edges.entry(key).or_insert_with(|| {
                    let d = Vec3::from_array(positions[key.0 as usize])
                        .distance(Vec3::from_array(positions[key.1 as usize]));
                    if d.is_finite() { d } else { 0.0 }
                });
            }
        }
        let constraints: Vec<ClothConstraint> = edges
            .into_iter()
            .filter(|&(_, rest_len)| rest_len.is_finite() && rest_len > 1e-7)
            .map(|((a, b), rest_len)| ClothConstraint {
                a,
                b,
                rest_len,
                compliance,
            })
            .collect();

        Self {
            positions,
            prev_positions,
            inv_masses,
            constraints,
            wind: [0.8, 0.0, 0.3],
            damping: 0.985,
            sim_time: 0.0,
        }
    }

    /// Step the XPBD cloth solver in world/local space, colliding against a floor and sphere obstacles!
    pub fn step(
        &mut self,
        mesh: &mut TriMesh,
        gravity: Vec3,
        floor_y: f32,
        sphere_obstacles: &[(Vec3, f32)],
        dt: f32,
    ) {
        if !dt.is_finite() || dt <= 0.0 || self.positions.is_empty() {
            return;
        }
        let n_pos = self.positions.len();
        if self.prev_positions.len() < n_pos {
            self.prev_positions.resize(n_pos, [0.0; 3]);
        }
        if self.inv_masses.len() < n_pos {
            self.inv_masses.resize(n_pos, 1.0);
        }

        let safe_gravity = sanitize_vec3(gravity);
        let safe_wind = sanitize_vec3(Vec3::from_array(self.wind));
        let safe_damping = if self.damping.is_finite() {
            self.damping.clamp(0.0, 1.0)
        } else {
            0.985
        };
        let has_floor = floor_y.is_finite();
        let clamped_dt = dt.min(0.04);
        let substeps = 6u32;
        let h = clamped_dt / substeps as f32;
        if !h.is_finite() || h <= 1e-7 {
            return;
        }
        let h2 = h * h;
        let alpha_scale = 1.0 / h2;

        // Sanitize incoming state to prevent NaN/Inf contamination across vertices
        for i in 0..n_pos {
            let p = sanitize_vec3(Vec3::from_array(self.positions[i]));
            let prev = Vec3::from_array(self.prev_positions[i]);
            self.positions[i] = p.to_array();
            self.prev_positions[i] = if prev.is_finite() {
                prev.to_array()
            } else {
                p.to_array()
            };
            if !self.inv_masses[i].is_finite() || self.inv_masses[i] < 0.0 {
                self.inv_masses[i] = 0.0;
            }
        }
        if !self.sim_time.is_finite() {
            self.sim_time = 0.0;
        }

        for _ in 0..substeps {
            self.sim_time += h;
            let gust = safe_wind * (0.65 + 0.35 * (self.sim_time * 3.1).sin());

            // 1. Predict positions via Verlet / XPBD
            for i in 0..n_pos {
                if self.inv_masses[i] <= 0.0 {
                    continue;
                }
                let p = Vec3::from_array(self.positions[i]);
                let prev = Vec3::from_array(self.prev_positions[i]);
                let vel = ((p - prev) * safe_damping).clamp(Vec3::splat(-50.0), Vec3::splat(50.0));
                self.prev_positions[i] = self.positions[i];
                let next = p + vel + (safe_gravity + gust) * h2;
                if next.is_finite() {
                    self.positions[i] = next.to_array();
                }
            }

            // 2. Solve distance constraints (Gauss-Seidel XPBD) with strict denominator guard
            for c in &self.constraints {
                let ia = c.a as usize;
                let ib = c.b as usize;
                if ia >= n_pos || ib >= n_pos || ia == ib {
                    continue;
                }
                if !c.rest_len.is_finite() || c.rest_len < 0.0 || !c.compliance.is_finite() {
                    continue;
                }
                let wa = self.inv_masses[ia];
                let wb = self.inv_masses[ib];
                let w_sum = wa + wb;
                if !w_sum.is_finite() || w_sum <= 1e-8 {
                    continue;
                }
                let pa = Vec3::from_array(self.positions[ia]);
                let pb = Vec3::from_array(self.positions[ib]);
                let diff = pb - pa;
                let len = diff.length();
                if !len.is_finite() || len <= 1e-6 {
                    continue;
                }
                let alpha = c.compliance.max(0.0) * alpha_scale;
                let denom = len * (w_sum + alpha);
                if !denom.is_finite() || denom <= 1e-8 {
                    continue;
                }
                let err = len - c.rest_len;
                let corr = diff * (err / denom);
                if !corr.is_finite() {
                    continue;
                }
                if wa > 0.0 {
                    let na = pa + corr * wa;
                    if na.is_finite() {
                        self.positions[ia] = na.to_array();
                    }
                }
                if wb > 0.0 {
                    let nb = pb - corr * wb;
                    if nb.is_finite() {
                        self.positions[ib] = nb.to_array();
                    }
                }
            }

            // 3. Floor & sphere obstacle collisions
            for i in 0..n_pos {
                if self.inv_masses[i] <= 0.0 {
                    continue;
                }
                let mut p = Vec3::from_array(self.positions[i]);
                if has_floor && p.y < floor_y + 0.015 {
                    p.y = floor_y + 0.015;
                }
                for &(center, radius) in sphere_obstacles {
                    if !center.is_finite() || !radius.is_finite() || radius < 0.0 {
                        continue;
                    }
                    let d = p - center;
                    let dist = d.length();
                    let min_r = radius + 0.03;
                    if dist.is_finite() && dist < min_r {
                        let n = if dist > 1e-5 { d / dist } else { Vec3::Y };
                        p = center + n * min_r;
                    }
                }
                if p.is_finite() {
                    self.positions[i] = p.to_array();
                }
            }
        }

        // Write simulated cloth vertices back to `TriMesh` and recompute smooth normals
        for (v, &p) in mesh.vertices.iter_mut().zip(&self.positions) {
            if Vec3::from_array(p).is_finite() {
                v.position = p;
            }
        }
        mesh.recompute_normals();
    }
}

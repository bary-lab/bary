//! Procedural Geometry Node Graph (`GeoNodeGraph`) — deterministic DAG evaluator
//! supporting Primitives, Transforms, Catmull-Clark Subdivision, Bevel, 3D FBM Noise Displacement,
//! Linear & Radial Arrays, Surface Point Scattering, Instancing, CSG Booleans, Smooth, and Merge!

use crate::boolean::{BooleanOp, csg_boolean};
use crate::half_edge::HalfEdgeMesh;
use crate::mesh::TriMesh;
use crate::primitives::PrimitiveSpec;
#[cfg(feature = "full")]
use noise::{NoiseFn, Perlin};
use bary_math::{Mat4, Quat, Transform, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GeoNodeError {
    #[error("geometry node {0} not found")]
    NodeNotFound(u32),
    #[error("cycle detected in geometry node graph at node {0}")]
    CycleDetected(u32),
    #[error("no output node found in geometry node graph")]
    NoOutputNode,
    #[error("missing required input '{port}' on node {node_id}")]
    MissingInput { node_id: u32, port: &'static str },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GeoNodeKind {
    Primitive {
        spec: PrimitiveSpec,
    },
    Transform {
        #[serde(default)]
        translation: [f32; 3],
        #[serde(default)]
        rotation_deg: [f32; 3],
        #[serde(default = "default_one3")]
        scale: [f32; 3],
    },
    Subdivide {
        #[serde(default = "default_1")]
        iterations: u32,
    },
    Bevel {
        #[serde(default = "default_bevel")]
        width: f32,
        #[serde(default = "default_1")]
        segments: u32,
    },
    DisplaceNoise {
        #[serde(default = "default_freq")]
        frequency: f32,
        #[serde(default = "default_amp")]
        amplitude: f32,
        #[serde(default = "default_octaves")]
        octaves: u32,
        #[serde(default)]
        seed: u32,
        /// If true, displace purely along Y (ideal for terrains); otherwise displace along vertex normal.
        #[serde(default)]
        vertical_only: bool,
    },
    ArrayLinear {
        #[serde(default = "default_5")]
        count: u32,
        #[serde(default = "default_offset")]
        offset: [f32; 3],
        #[serde(default)]
        rotation_step_deg: [f32; 3],
    },
    ArrayRadial {
        #[serde(default = "default_8")]
        count: u32,
        #[serde(default = "default_radius")]
        radius: f32,
        #[serde(default = "default_true")]
        align_tangent: bool,
    },
    ScatterPoints {
        #[serde(default = "default_24")]
        count: u32,
        #[serde(default = "default_42")]
        seed: u32,
    },
    InstanceOnPoints {
        #[serde(default = "default_smin")]
        scale_min: f32,
        #[serde(default = "default_smax")]
        scale_max: f32,
        #[serde(default = "default_true")]
        align_normal: bool,
        #[serde(default = "default_42")]
        seed: u32,
    },
    Boolean {
        op: BooleanOp,
    },
    Smooth {
        #[serde(default = "default_2")]
        iterations: u32,
        #[serde(default = "default_04")]
        factor: f32,
    },
    /// Helical twist deformation around axis (`0=X, 1=Y, 2=Z`) across the mesh's axis span.
    Twist {
        #[serde(default = "default_1_u8")]
        axis: u8,
        #[serde(default = "default_twist_deg")]
        angle_deg: f32,
    },
    /// Linear cross-section taper/flare along axis (`0=X, 1=Y, 2=Z`; `factor = -0.5` halves top width).
    Taper {
        #[serde(default = "default_1_u8")]
        axis: u8,
        #[serde(default = "default_taper")]
        factor: f32,
    },
    /// Procedural `COLOR_0` vertex coloring (uniform `color`, or linear gradient to `top_color` along `axis`).
    SetVertexColor {
        #[serde(default = "default_white4")]
        color: [f32; 4],
        #[serde(default)]
        top_color: Option<[f32; 4]>,
        #[serde(default = "default_1_u8")]
        axis: u8,
    },
    Merge,
    Output,
}

fn default_1_u8() -> u8 {
    1
}
fn default_twist_deg() -> f32 {
    90.0
}
fn default_taper() -> f32 {
    -0.5
}
fn default_white4() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_one3() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
fn default_1() -> u32 {
    1
}
fn default_2() -> u32 {
    2
}
fn default_5() -> u32 {
    5
}
fn default_8() -> u32 {
    8
}
fn default_24() -> u32 {
    24
}
fn default_42() -> u32 {
    42
}
fn default_octaves() -> u32 {
    4
}
fn default_bevel() -> f32 {
    0.12
}
fn default_freq() -> f32 {
    0.8
}
fn default_amp() -> f32 {
    0.55
}
fn default_04() -> f32 {
    0.4
}
fn default_radius() -> f32 {
    2.5
}
fn default_offset() -> [f32; 3] {
    [1.4, 0.0, 0.0]
}
fn default_smin() -> f32 {
    0.7
}
fn default_smax() -> f32 {
    1.3
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoNode {
    pub id: u32,
    pub name: String,
    pub kind: GeoNodeKind,
    /// Visual 2D canvas coordinates for the Workbench Geometry Node Editor.
    #[serde(default)]
    pub ui_pos: [f32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeoLink {
    pub from_node: u32,
    pub to_node: u32,
    /// Target input port name (`"geometry"`, `"mesh_a"`, `"mesh_b"`, `"points"`, `"instance"`).
    #[serde(default = "default_geom_port")]
    pub to_port: String,
}

fn default_geom_port() -> String {
    "geometry".into()
}

/// Complete non-destructive procedural geometry DAG attached to an entity.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GeoNodeGraph {
    pub name: String,
    pub nodes: BTreeMap<u32, GeoNode>,
    pub links: Vec<GeoLink>,
}

#[derive(Clone)]
struct ScatterPoint {
    pos: Vec3,
    normal: Vec3,
}

#[derive(Clone)]
enum GeoValue {
    Mesh(TriMesh),
    Points(Vec<ScatterPoint>),
}

impl GeoNodeGraph {
    /// Create a new empty procedural geometry DAG.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            nodes: BTreeMap::new(),
            links: Vec::new(),
        }
    }

    /// Append a node with an auto-assigned unique `u32` ID and return that ID.
    pub fn add_node(&mut self, name: impl Into<String>, kind: GeoNodeKind) -> u32 {
        let id = self.nodes.keys().next_back().map_or(1, |&k| k + 1);
        self.nodes.insert(
            id,
            GeoNode {
                id,
                name: name.into(),
                kind,
                ui_pos: [(id as f32) * 180.0, 80.0],
            },
        );
        id
    }

    /// Connect output of `from_node` to input `to_port` on `to_node`.
    pub fn connect(&mut self, from_node: u32, to_node: u32, to_port: impl Into<String>) {
        self.links.push(GeoLink {
            from_node,
            to_node,
            to_port: to_port.into(),
        });
    }

    /// Preset 1: Procedural Multi-Octave Alpine Terrain (`Plane` -> `DisplaceNoise` -> `Output`).
    pub fn preset_procedural_terrain() -> Self {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            1,
            GeoNode {
                id: 1,
                name: "TerrainGrid".into(),
                kind: GeoNodeKind::Primitive {
                    spec: PrimitiveSpec::Plane {
                        width: 8.0,
                        depth: 8.0,
                        subdivisions_x: 48,
                        subdivisions_z: 48,
                    },
                },
                ui_pos: [40.0, 80.0],
            },
        );
        nodes.insert(
            2,
            GeoNode {
                id: 2,
                name: "FBM Mountain".into(),
                kind: GeoNodeKind::DisplaceNoise {
                    frequency: 0.45,
                    amplitude: 1.35,
                    octaves: 5,
                    seed: 1337,
                    vertical_only: true,
                },
                ui_pos: [270.0, 80.0],
            },
        );
        nodes.insert(
            3,
            GeoNode {
                id: 3,
                name: "Group Output".into(),
                kind: GeoNodeKind::Output,
                ui_pos: [520.0, 80.0],
            },
        );
        Self {
            name: "Procedural Terrain".into(),
            nodes,
            links: vec![
                GeoLink {
                    from_node: 1,
                    to_node: 2,
                    to_port: "geometry".into(),
                },
                GeoLink {
                    from_node: 2,
                    to_node: 3,
                    to_port: "geometry".into(),
                },
            ],
        }
    }

    /// Preset 2: Radial Classical Colonnade (`Cylinder` -> `Bevel` -> `ArrayRadial` -> `Output`).
    pub fn preset_radial_temple() -> Self {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            1,
            GeoNode {
                id: 1,
                name: "Column".into(),
                kind: GeoNodeKind::Primitive {
                    spec: PrimitiveSpec::Cylinder {
                        radius: 0.22,
                        height: 2.2,
                        segments: 16,
                    },
                },
                ui_pos: [40.0, 60.0],
            },
        );
        nodes.insert(
            2,
            GeoNode {
                id: 2,
                name: "Radial Ring".into(),
                kind: GeoNodeKind::ArrayRadial {
                    count: 10,
                    radius: 2.4,
                    align_tangent: true,
                },
                ui_pos: [260.0, 60.0],
            },
        );
        nodes.insert(
            3,
            GeoNode {
                id: 3,
                name: "Ring Roof".into(),
                kind: GeoNodeKind::Primitive {
                    spec: PrimitiveSpec::Torus {
                        major_radius: 2.4,
                        minor_radius: 0.26,
                        major_segments: 48,
                        minor_segments: 16,
                    },
                },
                ui_pos: [40.0, 210.0],
            },
        );
        nodes.insert(
            4,
            GeoNode {
                id: 4,
                name: "Lift Roof".into(),
                kind: GeoNodeKind::Transform {
                    translation: [0.0, 1.15, 0.0],
                    rotation_deg: [0.0, 0.0, 0.0],
                    scale: [1.0, 1.0, 1.0],
                },
                ui_pos: [260.0, 210.0],
            },
        );
        nodes.insert(
            5,
            GeoNode {
                id: 5,
                name: "Merge Pavilion".into(),
                kind: GeoNodeKind::Merge,
                ui_pos: [490.0, 120.0],
            },
        );
        nodes.insert(
            6,
            GeoNode {
                id: 6,
                name: "Group Output".into(),
                kind: GeoNodeKind::Output,
                ui_pos: [690.0, 120.0],
            },
        );
        Self {
            name: "Radial Temple".into(),
            nodes,
            links: vec![
                GeoLink { from_node: 1, to_node: 2, to_port: "geometry".into() },
                GeoLink { from_node: 3, to_node: 4, to_port: "geometry".into() },
                GeoLink { from_node: 2, to_node: 5, to_port: "geometry".into() },
                GeoLink { from_node: 4, to_node: 5, to_port: "geometry".into() },
                GeoLink { from_node: 5, to_node: 6, to_port: "geometry".into() },
            ],
        }
    }

    /// Preset 3: Scattered Asteroid/Crystal Field (Terrain + ScatterPoints + InstanceOnPoints + Merge).
    pub fn preset_scattered_crystals() -> Self {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            1,
            GeoNode {
                id: 1,
                name: "Base Island".into(),
                kind: GeoNodeKind::Primitive {
                    spec: PrimitiveSpec::Plane {
                        width: 5.0,
                        depth: 5.0,
                        subdivisions_x: 20,
                        subdivisions_z: 20,
                    },
                },
                ui_pos: [30.0, 40.0],
            },
        );
        nodes.insert(
            2,
            GeoNode {
                id: 2,
                name: "Hill Noise".into(),
                kind: GeoNodeKind::DisplaceNoise {
                    frequency: 0.6,
                    amplitude: 0.45,
                    octaves: 3,
                    seed: 7,
                    vertical_only: true,
                },
                ui_pos: [220.0, 40.0],
            },
        );
        nodes.insert(
            3,
            GeoNode {
                id: 3,
                name: "Scatter Surface".into(),
                kind: GeoNodeKind::ScatterPoints {
                    count: 28,
                    seed: 99,
                },
                ui_pos: [410.0, 40.0],
            },
        );
        nodes.insert(
            4,
            GeoNode {
                id: 4,
                name: "Crystal Spire".into(),
                kind: GeoNodeKind::Primitive {
                    spec: PrimitiveSpec::Cone {
                        radius: 0.14,
                        height: 0.65,
                        segments: 6,
                    },
                },
                ui_pos: [220.0, 200.0],
            },
        );
        nodes.insert(
            5,
            GeoNode {
                id: 5,
                name: "Instance Crystals".into(),
                kind: GeoNodeKind::InstanceOnPoints {
                    scale_min: 0.6,
                    scale_max: 1.5,
                    align_normal: true,
                    seed: 101,
                },
                ui_pos: [590.0, 110.0],
            },
        );
        nodes.insert(
            6,
            GeoNode {
                id: 6,
                name: "Merge Scene".into(),
                kind: GeoNodeKind::Merge,
                ui_pos: [780.0, 80.0],
            },
        );
        nodes.insert(
            7,
            GeoNode {
                id: 7,
                name: "Group Output".into(),
                kind: GeoNodeKind::Output,
                ui_pos: [950.0, 80.0],
            },
        );
        Self {
            name: "Scattered Crystal Field".into(),
            nodes,
            links: vec![
                GeoLink { from_node: 1, to_node: 2, to_port: "geometry".into() },
                GeoLink { from_node: 2, to_node: 3, to_port: "geometry".into() },
                GeoLink { from_node: 3, to_node: 5, to_port: "points".into() },
                GeoLink { from_node: 4, to_node: 5, to_port: "instance".into() },
                GeoLink { from_node: 2, to_node: 6, to_port: "geometry".into() },
                GeoLink { from_node: 5, to_node: 6, to_port: "geometry".into() },
                GeoLink { from_node: 6, to_node: 7, to_port: "geometry".into() },
            ],
        }
    }

    /// Evaluate the DAG from its `Output` node, with full cycle detection & memoization.
    pub fn evaluate(&self) -> Result<TriMesh, GeoNodeError> {
        let out_id = self
            .nodes
            .values()
            .find(|n| matches!(n.kind, GeoNodeKind::Output))
            .map(|n| n.id)
            .ok_or(GeoNodeError::NoOutputNode)?;

        let mut cache: HashMap<u32, GeoValue> = HashMap::new();
        let mut visiting: HashSet<u32> = HashSet::new();
        match self.eval_node(out_id, &mut cache, &mut visiting)? {
            GeoValue::Mesh(m) => Ok(m),
            GeoValue::Points(_) => Ok(TriMesh::new()),
        }
    }

    fn eval_node(
        &self,
        id: u32,
        cache: &mut HashMap<u32, GeoValue>,
        visiting: &mut HashSet<u32>,
    ) -> Result<GeoValue, GeoNodeError> {
        if let Some(val) = cache.get(&id) {
            return Ok(val.clone());
        }
        if !visiting.insert(id) {
            return Err(GeoNodeError::CycleDetected(id));
        }
        let node = self
            .nodes
            .get(&id)
            .ok_or(GeoNodeError::NodeNotFound(id))?;

        let inputs_for = |port: &str| -> Vec<u32> {
            self.links
                .iter()
                .filter(|l| l.to_node == id && l.to_port == port)
                .map(|l| l.from_node)
                .collect()
        };

        let result = match &node.kind {
            GeoNodeKind::Primitive { spec } => GeoValue::Mesh(spec.build()),
            GeoNodeKind::Output => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                self.eval_node(src, cache, visiting)?
            }
            GeoNodeKind::Transform {
                translation,
                rotation_deg,
                scale,
            } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let mut m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let tf = Transform::from_euler_deg(
                    Vec3::from_array(*translation),
                    Vec3::from_array(*rotation_deg),
                    Vec3::from_array(*scale),
                );
                m.transform_in_place(tf.to_mat4());
                GeoValue::Mesh(m)
            }
            GeoNodeKind::Subdivide { iterations } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let he = HalfEdgeMesh::from_trimesh(&m, true);
                let sub = he.catmull_clark_subdivide(*iterations);
                GeoValue::Mesh(sub.to_trimesh(false))
            }
            GeoNodeKind::Bevel { width, segments } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let he = HalfEdgeMesh::from_trimesh(&m, true);
                let bev = he.bevel(*width, *segments);
                GeoValue::Mesh(bev.to_trimesh(true))
            }
            GeoNodeKind::DisplaceNoise {
                frequency,
                amplitude,
                octaves,
                seed,
                vertical_only,
            } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let mut m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                #[cfg(feature = "full")]
                let perlin = Perlin::new(*seed);
                let octs = (*octaves).clamp(1, 8);
                for v in &mut m.vertices {
                    let p = v.pos();
                    let mut freq = *frequency as f64;
                    let mut amp = 1.0f64;
                    let mut total = 0.0f64;
                    let mut norm_sum = 0.0f64;
                    for _ in 0..octs {
                        #[cfg(feature = "full")]
                        let sample = perlin.get([p.x as f64 * freq, p.y as f64 * freq, p.z as f64 * freq]);
                        #[cfg(not(feature = "full"))]
                        let sample = lite_value_noise3(p.x as f64 * freq, p.y as f64 * freq, p.z as f64 * freq, *seed);
                        total += sample * amp;
                        norm_sum += amp;
                        freq *= 2.05;
                        amp *= 0.5;
                    }
                    let val = (total / norm_sum.max(1e-6)) as f32 * *amplitude;
                    let dir = if *vertical_only { Vec3::Y } else { v.norm() };
                    v.position = (p + dir * val).to_array();
                }
                m.recompute_normals();
                GeoValue::Mesh(m)
            }
            GeoNodeKind::ArrayLinear {
                count,
                offset,
                rotation_step_deg,
            } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let base = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let mut out = TriMesh::new();
                let n = (*count).clamp(1, 500);
                let off = Vec3::from_array(*offset);
                let rstep = Vec3::from_array(*rotation_step_deg);
                for i in 0..n {
                    let k = i as f32;
                    let tf = Transform::from_euler_deg(off * k, rstep * k, Vec3::ONE);
                    out.append(&base.transformed(tf.to_mat4()));
                }
                GeoValue::Mesh(out)
            }
            GeoNodeKind::ArrayRadial {
                count,
                radius,
                align_tangent,
            } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let base = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let mut out = TriMesh::new();
                let n = (*count).clamp(1, 500);
                for i in 0..n {
                    let angle = (i as f32 / n as f32) * std::f32::consts::TAU;
                    let pos = Vec3::new(angle.cos() * *radius, 0.0, angle.sin() * *radius);
                    let rot = if *align_tangent {
                        Quat::from_rotation_y(-angle)
                    } else {
                        Quat::IDENTITY
                    };
                    let tf = Transform::from_trs(pos, rot, Vec3::ONE);
                    out.append(&base.transformed(tf.to_mat4()));
                }
                GeoValue::Mesh(out)
            }
            GeoNodeKind::ScatterPoints { count, seed } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let pts = scatter_on_mesh(&m, (*count).clamp(1, 5000) as usize, *seed);
                GeoValue::Points(pts)
            }
            GeoNodeKind::InstanceOnPoints {
                scale_min,
                scale_max,
                align_normal,
                seed,
            } => {
                let pts_src = inputs_for("points")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "points",
                    })?;
                let inst_src = inputs_for("instance")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "instance",
                    })?;
                let pts = match self.eval_node(pts_src, cache, visiting)? {
                    GeoValue::Points(p) => p,
                    GeoValue::Mesh(m) => scatter_on_mesh(&m, 20, *seed),
                };
                let inst = expect_mesh(self.eval_node(inst_src, cache, visiting)?)?;
                let mut rng = SimpleRng::new(*seed as u64 + 1);
                let mut out = TriMesh::new();
                for sp in pts {
                    let s = scale_min + (scale_max - scale_min) * rng.next_f32();
                    let yaw = Quat::from_rotation_y(rng.next_f32() * std::f32::consts::TAU);
                    let align = if *align_normal {
                        Quat::from_rotation_arc(Vec3::Y, sp.normal.normalize_or(Vec3::Y))
                    } else {
                        Quat::IDENTITY
                    };
                    let mat = Mat4::from_scale_rotation_translation(
                        Vec3::splat(s.max(0.01)),
                        align * yaw,
                        sp.pos,
                    );
                    out.append(&inst.transformed(mat));
                }
                GeoValue::Mesh(out)
            }
            GeoNodeKind::Boolean { op } => {
                let a_id = inputs_for("mesh_a")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "mesh_a",
                    })?;
                let b_id = inputs_for("mesh_b")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "mesh_b",
                    })?;
                let ma = expect_mesh(self.eval_node(a_id, cache, visiting)?)?;
                let mb = expect_mesh(self.eval_node(b_id, cache, visiting)?)?;
                GeoValue::Mesh(csg_boolean(&ma, &mb, *op))
            }
            GeoNodeKind::Smooth { iterations, factor } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let mut he = HalfEdgeMesh::from_trimesh(&m, false);
                he.taubin_smooth(*iterations, *factor);
                GeoValue::Mesh(he.to_trimesh(false))
            }
            GeoNodeKind::Twist { axis, angle_deg } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let mut m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let ax = (*axis).min(2) as usize;
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for v in &m.vertices {
                    let c = v.position[ax];
                    if c.is_finite() {
                        lo = lo.min(c);
                        hi = hi.max(c);
                    }
                }
                let span = (hi - lo).max(1e-6);
                let total_rad = if angle_deg.is_finite() { angle_deg.to_radians() } else { 0.0 };
                let (u_ax, v_ax) = match ax {
                    0 => (1usize, 2usize),
                    2 => (0usize, 1usize),
                    _ => (0usize, 2usize),
                };
                for v in &mut m.vertices {
                    let t = ((v.position[ax] - lo) / span - 0.5).clamp(-0.5, 0.5);
                    let ang = t * total_rad;
                    let (s, c) = ang.sin_cos();
                    let pu = v.position[u_ax];
                    let pv = v.position[v_ax];
                    v.position[u_ax] = pu * c - pv * s;
                    v.position[v_ax] = pu * s + pv * c;
                }
                m.recompute_normals();
                GeoValue::Mesh(m)
            }
            GeoNodeKind::Taper { axis, factor } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let mut m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let ax = (*axis).min(2) as usize;
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for v in &m.vertices {
                    let c = v.position[ax];
                    if c.is_finite() {
                        lo = lo.min(c);
                        hi = hi.max(c);
                    }
                }
                let span = (hi - lo).max(1e-6);
                let fac = if factor.is_finite() { factor.clamp(-0.99, 10.0) } else { 0.0 };
                let (u_ax, v_ax) = match ax {
                    0 => (1usize, 2usize),
                    2 => (0usize, 1usize),
                    _ => (0usize, 2usize),
                };
                for v in &mut m.vertices {
                    let t = ((v.position[ax] - lo) / span).clamp(0.0, 1.0);
                    let sc = (1.0 + fac * t).max(0.01);
                    v.position[u_ax] *= sc;
                    v.position[v_ax] *= sc;
                }
                m.recompute_normals();
                GeoValue::Mesh(m)
            }
            GeoNodeKind::SetVertexColor { color, top_color, axis } => {
                let src = inputs_for("geometry")
                    .into_iter()
                    .next()
                    .ok_or(GeoNodeError::MissingInput {
                        node_id: id,
                        port: "geometry",
                    })?;
                let mut m = expect_mesh(self.eval_node(src, cache, visiting)?)?;
                let c0 = [
                    color[0].clamp(0.0, 1.0),
                    color[1].clamp(0.0, 1.0),
                    color[2].clamp(0.0, 1.0),
                    color[3].clamp(0.0, 1.0),
                ];
                if let Some(tc) = top_color {
                    let ax = (*axis).min(2) as usize;
                    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                    for v in &m.vertices {
                        let c = v.position[ax];
                        if c.is_finite() {
                            lo = lo.min(c);
                            hi = hi.max(c);
                        }
                    }
                    let span = (hi - lo).max(1e-6);
                    let c1 = [
                        tc[0].clamp(0.0, 1.0),
                        tc[1].clamp(0.0, 1.0),
                        tc[2].clamp(0.0, 1.0),
                        tc[3].clamp(0.0, 1.0),
                    ];
                    for v in &mut m.vertices {
                        let t = ((v.position[ax] - lo) / span).clamp(0.0, 1.0);
                        v.color = [
                            c0[0] + (c1[0] - c0[0]) * t,
                            c0[1] + (c1[1] - c0[1]) * t,
                            c0[2] + (c1[2] - c0[2]) * t,
                            c0[3] + (c1[3] - c0[3]) * t,
                        ];
                    }
                } else {
                    for v in &mut m.vertices {
                        v.color = c0;
                    }
                }
                m.bump_generation();
                GeoValue::Mesh(m)
            }
            GeoNodeKind::Merge => {
                let srcs: Vec<u32> = self
                    .links
                    .iter()
                    .filter(|l| l.to_node == id)
                    .map(|l| l.from_node)
                    .collect();
                let mut merged = TriMesh::new();
                for s in srcs {
                    if let GeoValue::Mesh(m) = self.eval_node(s, cache, visiting)? {
                        merged.append(&m);
                    }
                }
                GeoValue::Mesh(merged)
            }
        };

        visiting.remove(&id);
        cache.insert(id, result.clone());
        Ok(result)
    }
}

fn expect_mesh(v: GeoValue) -> Result<TriMesh, GeoNodeError> {
    match v {
        GeoValue::Mesh(m) => Ok(m),
        GeoValue::Points(_) => Ok(TriMesh::new()),
    }
}

struct SimpleRng(u64);
impl SimpleRng {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 32) as u32
    }
    fn next_f32(&mut self) -> f32 {
        (self.next_u32() as f32) / (u32::MAX as f32)
    }
}

fn scatter_on_mesh(mesh: &TriMesh, count: usize, seed: u32) -> Vec<ScatterPoint> {
    let vlen = mesh.vertices.len();
    let mut valid_tris: Vec<[usize; 3]> = Vec::new();
    let mut cdf = Vec::new();
    let mut total_area = 0.0f32;
    for tri in mesh.indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 >= vlen || i1 >= vlen || i2 >= vlen {
            continue;
        }
        let p0 = mesh.vertices[i0].pos();
        let p1 = mesh.vertices[i1].pos();
        let p2 = mesh.vertices[i2].pos();
        if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
            continue;
        }
        let area = 0.5 * (p1 - p0).cross(p2 - p0).length();
        if area.is_finite() && area > 1e-10 {
            total_area += area;
            cdf.push(total_area);
            valid_tris.push([i0, i1, i2]);
        }
    }
    if valid_tris.is_empty() || total_area <= 1e-8 {
        return Vec::new();
    }

    let mut rng = SimpleRng::new(seed as u64 + 17);
    let mut pts = Vec::with_capacity(count);
    for _ in 0..count {
        let target = rng.next_f32() * total_area;
        let ti = cdf
            .binary_search_by(|a| a.partial_cmp(&target).unwrap_or(std::cmp::Ordering::Less))
            .unwrap_or_else(|i| i.min(valid_tris.len() - 1));
        let [i0, i1, i2] = valid_tris[ti];
        let v0 = &mesh.vertices[i0];
        let v1 = &mesh.vertices[i1];
        let v2 = &mesh.vertices[i2];
        let r1 = rng.next_f32().sqrt();
        let r2 = rng.next_f32();
        let a = 1.0 - r1;
        let b = r1 * (1.0 - r2);
        let c = r1 * r2;
        let pos = v0.pos() * a + v1.pos() * b + v2.pos() * c;
        let normal = (v0.norm() * a + v1.norm() * b + v2.norm() * c).normalize_or(Vec3::Y);
        pts.push(ScatterPoint { pos, normal });
    }
    pts
}

/// Pure-Rust zero-dependency 3D smooth value noise used when `bary-geo` is built without
/// the `full` feature (e.g. Sub-1MB `bary-lite`), returning values in `[-1, 1]`.
#[cfg(not(feature = "full"))]
fn lite_value_noise3(x: f64, y: f64, z: f64, seed: u32) -> f64 {
    #[inline]
    fn hash3(ix: i32, iy: i32, iz: i32, seed: u32) -> f64 {
        let mut h = (ix as u32)
            .wrapping_mul(374_761_393)
            .wrapping_add((iy as u32).wrapping_mul(668_265_263))
            .wrapping_add((iz as u32).wrapping_mul(2_147_483_647))
            .wrapping_add(seed.wrapping_mul(1_274_126_177));
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        h ^= h >> 16;
        (h as f64) * (2.0 / 4_294_967_295.0) - 1.0
    }
    #[inline]
    fn fade(t: f64) -> f64 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }
    #[inline]
    fn lerp(a: f64, b: f64, t: f64) -> f64 {
        a + (b - a) * t
    }
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let iz = z.floor() as i32;
    let u = fade(x - ix as f64);
    let v = fade(y - iy as f64);
    let w = fade(z - iz as f64);

    let c000 = hash3(ix, iy, iz, seed);
    let c100 = hash3(ix + 1, iy, iz, seed);
    let c010 = hash3(ix, iy + 1, iz, seed);
    let c110 = hash3(ix + 1, iy + 1, iz, seed);
    let c001 = hash3(ix, iy, iz + 1, seed);
    let c101 = hash3(ix + 1, iy, iz + 1, seed);
    let c011 = hash3(ix, iy + 1, iz + 1, seed);
    let c111 = hash3(ix + 1, iy + 1, iz + 1, seed);

    let x00 = lerp(c000, c100, u);
    let x10 = lerp(c010, c110, u);
    let x01 = lerp(c001, c101, u);
    let x11 = lerp(c011, c111, u);
    lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
}

//! Skeletal Rigging (`SkeletonRig`, `Bone`, `SkinWeights`) & Parallel Linear Blend Skinning (LBS).

use bary_geo::TriMesh;
use bary_math::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    /// Local rest offset relative to parent bone (or entity origin for root bone).
    pub rest_offset: Vec3,
    /// Current animated local pose rotation (XYZ Euler degrees).
    #[serde(default)]
    pub pose_rotation_deg: Vec3,
    /// Current animated local pose translation offset.
    #[serde(default)]
    pub pose_translation: Vec3,
    /// Cached inverse bind-pose world matrix (mesh local space -> bone space).
    pub inverse_bind_matrix: Mat4,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SkinWeights {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

/// Skeletal rig attached to an entity; deforms `bind_mesh` cleanly via Linear Blend Skinning.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkeletonRig {
    pub bones: Vec<Bone>,
    pub bind_mesh: TriMesh,
    pub weights: Vec<SkinWeights>,
}

impl SkeletonRig {
    /// Automatically create a vertical/custom bone chain and compute smooth inverse-distance skin weights!
    pub fn auto_bind_chain(mesh: &TriMesh, bone_world_positions: &[(String, Vec3)]) -> Self {
        let mut bones = Vec::with_capacity(bone_world_positions.len());
        let mut rest_world = Vec::with_capacity(bone_world_positions.len());

        for (i, (name, pos)) in bone_world_positions.iter().enumerate() {
            let parent = if i == 0 { None } else { Some(i - 1) };
            let rest_offset = match parent {
                Some(p) => *pos - rest_world[p],
                None => *pos,
            };
            rest_world.push(*pos);
            let bind_mat = Mat4::from_translation(*pos);
            bones.push(Bone {
                name: name.clone(),
                parent,
                rest_offset,
                pose_rotation_deg: Vec3::ZERO,
                pose_translation: Vec3::ZERO,
                inverse_bind_matrix: bind_mat.inverse(),
            });
        }

        // Compute smooth automatic weights for every vertex based on closest bone segments
        let mut weights = Vec::with_capacity(mesh.vertices.len());
        for v in &mesh.vertices {
            let p = v.pos();
            let mut j = [0u16; 4];
            let mut w = [0.0f32; 4];
            let mut count = 0usize;
            for bi in 0..bones.len() {
                let a = rest_world[bi];
                let b = if bi + 1 < rest_world.len() {
                    rest_world[bi + 1]
                } else {
                    a + Vec3::new(0.0, 0.25, 0.0)
                };
                let d = point_to_segment_distance(p, a, b);
                let wt = 1.0 / (d * d * 8.0 + 0.02);
                if count < 4 {
                    j[count] = bi as u16;
                    w[count] = wt;
                    count += 1;
                } else {
                    let mut min_k = 0;
                    for k in 1..4 {
                        if w[k] < w[min_k] {
                            min_k = k;
                        }
                    }
                    if wt > w[min_k] {
                        j[min_k] = bi as u16;
                        w[min_k] = wt;
                    }
                }
            }
            let sum: f32 = w[..count].iter().sum::<f32>().max(1e-6);
            for slot in &mut w[..count] {
                *slot /= sum;
            }
            weights.push(SkinWeights { joints: j, weights: w });
        }

        Self {
            bones,
            bind_mesh: mesh.clone(),
            weights,
        }
    }

    /// Compute current hierarchical bone skinning matrices (`pose_world * inverse_bind`).
    pub fn skin_matrices(&self) -> Vec<Mat4> {
        let mut world = vec![Mat4::IDENTITY; self.bones.len()];
        for (i, b) in self.bones.iter().enumerate() {
            let rad = b.pose_rotation_deg * std::f32::consts::PI / 180.0;
            let q = Quat::from_euler(EulerRot::XYZ, rad.x, rad.y, rad.z);
            let local = Mat4::from_rotation_translation(q, b.rest_offset + b.pose_translation);
            world[i] = match b.parent {
                Some(p) if p < i => world[p] * local,
                _ => local,
            };
        }
        world
            .into_iter()
            .zip(&self.bones)
            .map(|(w, b)| w * b.inverse_bind_matrix)
            .collect()
    }

    /// Evaluate Linear Blend Skinning (LBS) over `bind_mesh`, producing a GPU-ready deformed `TriMesh`.
    pub fn evaluate_skinned_mesh(&self) -> TriMesh {
        let mats = self.skin_matrices();
        let mut out = self.bind_mesh.clone();
        for (v, sw) in out.vertices.iter_mut().zip(&self.weights) {
            let p0 = v.pos();
            let n0 = v.norm();
            let mut p = Vec3::ZERO;
            let mut n = Vec3::ZERO;
            for k in 0..4 {
                let w = sw.weights[k];
                if w <= 1e-6 {
                    continue;
                }
                let j = (sw.joints[k] as usize).min(mats.len().saturating_sub(1));
                p += mats[j].transform_point3(p0) * w;
                n += mats[j].transform_vector3(n0) * w;
            }
            v.position = p.to_array();
            v.normal = n.normalize_or(Vec3::Y).to_array();
        }
        out.bump_generation();
        out
    }
}

fn point_to_segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-8 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

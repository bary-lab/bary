//! Autonomous AI Scene Quality Auditor (`ai_audit_scene` / `verify-3d`) &
//! Deterministic Scene Auto-Fixer (`ai_autofix_scene`):
//! Inspects mesh penetrations (with MTV separation vectors), floating ungrounded entities
//! (with exact drop delta), non-manifold edges & degenerate zero-area triangles,
//! negative-determinant / non-finite transforms, camera frustum clipping / out-of-view entities,
//! and lighting / GPU exposure luminance.

use crate::state::SharedEngine;
use bary_command::CommandSource;
use bary_math::{Aabb, Mat4, Vec3, Vec4};
use crate::render_types::{OffscreenRenderRequest, ShadingMode};
use bary_scene::{EntityId, Light, Scene};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditIssue {
    pub severity: &'static str,
    pub category: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtv: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_delta: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Value>,
    pub suggestion: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutofixOptions {
    pub check_render_exposure: bool,
    pub fix_floating: bool,
    pub fix_overlaps: bool,
    pub fix_transforms: bool,
    pub fix_degenerate_triangles: bool,
    pub fix_lighting: bool,
    pub fix_camera: bool,
    pub max_penetration_separation: f32,
}

impl Default for AutofixOptions {
    fn default() -> Self {
        Self {
            check_render_exposure: false,
            fix_floating: true,
            fix_overlaps: true,
            fix_transforms: true,
            fix_degenerate_triangles: true,
            fix_lighting: true,
            fix_camera: true,
            max_penetration_separation: 2.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutofixAction {
    pub category: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<u64>,
    pub description: String,
}

fn is_env_or_ground_exempt(tags: &[String]) -> bool {
    tags.iter().any(|t| {
        matches!(
            t.as_str(),
            "environment"
                | "floor"
                | "floating"
                | "light"
                | "assembly"
                | "mechanical"
                | "horology"
                | "architecture"
                | "structure"
                | "column"
                | "dome"
                | "gear"
                | "ring"
                | "orbit"
                | "planet"
                | "celestial"
                | "orrery"
                | "glass"
                | "liquid"
                | "nested"
                | "trim"
                | "ceiling"
                | "hanging"
                | "lamp"
                | "window"
                | "blind"
                | "curtain"
        )
    })
}

fn is_assembly_contact_exempt(scene: &Scene, ea: EntityId, eb: EntityId) -> bool {
    let (Some(a), Some(b)) = (scene.entities.get(&ea), scene.entities.get(&eb)) else {
        return false;
    };
    // 1. Direct parent-child assemblies intentionally touch/interlock
    if a.parent == Some(eb) || b.parent == Some(ea) {
        return true;
    }
    // 2. Any entity with transparent dielectric glass/liquid material intentionally encloses interior geometry
    for ent in [a, b] {
        if let Some(mid) = ent.material_id
            && let Some(mat) = scene.materials.get(&mid)
            && mat.transmission > 0.35
        {
            return true;
        }
    }
    // 3. Explicit mechanical / architectural / celestial assembly tags
    let is_asm_tag = |tags: &[String]| {
        tags.iter().any(|t| {
            matches!(
                t.as_str(),
                "assembly"
                    | "mechanical"
                    | "horology"
                    | "architecture"
                    | "structure"
                    | "column"
                    | "dome"
                    | "gear"
                    | "ring"
                    | "orbit"
                    | "planet"
                    | "celestial"
                    | "orrery"
                    | "glass"
                    | "liquid"
                    | "nested"
                    | "trim"
                    | "window"
                    | "blind"
                    | "lamp"
            )
        })
    };
    is_asm_tag(&a.tags) || is_asm_tag(&b.tags)
}

fn is_env_or_floor(tags: &[String]) -> bool {
    tags.iter().any(|t| t == "environment" || t == "floor")
}

fn aabb_is_finite(b: &Aabb) -> bool {
    b.is_valid() && b.min.is_finite() && b.max.is_finite()
}

/// Compute the highest supporting surface Y directly beneath `b` (floor y = 0.0 or another entity's max.y).
fn compute_support_y(
    eid: EntityId,
    b: &Aabb,
    all_boxes: &[(EntityId, String, Vec<String>, Aabb)],
) -> f32 {
    let mut support_y = 0.0_f32;
    for (oid, _, _, ob) in all_boxes {
        if *oid == eid {
            continue;
        }
        let xz_overlap = b.min.x < ob.max.x
            && b.max.x > ob.min.x
            && b.min.z < ob.max.z
            && b.max.z > ob.min.z;
        if xz_overlap && ob.max.y <= b.min.y + 0.02 && ob.max.y > support_y {
            support_y = ob.max.y;
        }
    }
    support_y
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrustumStatus {
    Visible,
    NearClipped,
    OutOfView,
}

fn classify_aabb_in_frustum(vp: Mat4, b: &Aabb) -> FrustumStatus {
    let corners = [
        Vec3::new(b.min.x, b.min.y, b.min.z),
        Vec3::new(b.max.x, b.min.y, b.min.z),
        Vec3::new(b.min.x, b.max.y, b.min.z),
        Vec3::new(b.max.x, b.max.y, b.min.z),
        Vec3::new(b.min.x, b.min.y, b.max.z),
        Vec3::new(b.max.x, b.min.y, b.max.z),
        Vec3::new(b.min.x, b.max.y, b.max.z),
        Vec3::new(b.max.x, b.max.y, b.max.z),
    ];
    let mut out_left = 0u8;
    let mut out_right = 0u8;
    let mut out_bottom = 0u8;
    let mut out_top = 0u8;
    let mut behind_near = 0u8;
    let mut beyond_far = 0u8;

    for c in corners {
        let clip = vp * Vec4::new(c.x, c.y, c.z, 1.0);
        if clip.x < -clip.w {
            out_left += 1;
        }
        if clip.x > clip.w {
            out_right += 1;
        }
        if clip.y < -clip.w {
            out_bottom += 1;
        }
        if clip.y > clip.w {
            out_top += 1;
        }
        if clip.z < 0.0 || clip.w <= 0.0 {
            behind_near += 1;
        }
        if clip.z > clip.w {
            beyond_far += 1;
        }
    }

    if out_left == 8
        || out_right == 8
        || out_bottom == 8
        || out_top == 8
        || behind_near == 8
        || beyond_far == 8
    {
        FrustumStatus::OutOfView
    } else if behind_near > 0 {
        FrustumStatus::NearClipped
    } else {
        FrustumStatus::Visible
    }
}

pub fn audit_scene_snapshot(scene: &Scene, exposure_lum: Option<f32>) -> Value {
    let mut issues: Vec<AuditIssue> = Vec::new();
    let mut score: i32 = 100;
    let mut has_error = false;

    // 1. Transform finite / NaN / degenerate / negative-determinant scale audit
    for ent in scene.entities.values() {
        let t = ent.transform;
        if !t.is_finite() {
            score -= 25;
            has_error = true;
            issues.push(AuditIssue {
                severity: "error",
                category: "transform_non_finite",
                message: format!(
                    "'{}' (#{}) has non-finite transform values or zero-length quaternion",
                    ent.name, ent.id
                ),
                entity_id: Some(ent.id.0),
                mtv: None,
                drop_delta: None,
                metrics: Some(json!({
                    "translation_finite": t.translation.is_finite(),
                    "rotation_finite": t.rotation.is_finite(),
                    "rotation_len_sq": t.rotation.length_squared(),
                    "scale_finite": t.scale.is_finite(),
                })),
                suggestion: format!(
                    "Run ai_autofix_scene or reset transform on entity {} to finite values",
                    ent.id
                ),
            });
            continue;
        }
        if t.has_degenerate_scale() {
            score -= 15;
            has_error = true;
            issues.push(AuditIssue {
                severity: "error",
                category: "transform_degenerate_scale",
                message: format!(
                    "'{}' (#{}) has zero or near-zero scale {:?}",
                    ent.name,
                    ent.id,
                    t.scale.to_array()
                ),
                entity_id: Some(ent.id.0),
                mtv: None,
                drop_delta: None,
                metrics: Some(json!({ "scale": t.scale.to_array() })),
                suggestion: format!(
                    "Normalize scale on entity {} away from zero (e.g. via ai_autofix_scene)",
                    ent.id
                ),
            });
        }
        let world_det = scene.world_matrix(ent.id).determinant();
        if t.has_negative_scale() || world_det < 0.0 {
            score -= 10;
            issues.push(AuditIssue {
                severity: "warning",
                category: "negative_scale",
                message: format!(
                    "'{}' (#{}) has negative-determinant scale (det={:.4}, scale={:?})",
                    ent.name,
                    ent.id,
                    world_det,
                    t.scale.to_array()
                ),
                entity_id: Some(ent.id.0),
                mtv: None,
                drop_delta: None,
                metrics: Some(json!({
                    "determinant": world_det,
                    "scale": t.scale.to_array(),
                })),
                suggestion: format!(
                    "Use positive scale on entity {} or mirror geometry cleanly via mesh_mirror",
                    ent.id
                ),
            });
        }
    }

    // 2. Mesh penetration / overlap audit with MTV separation vector (assembly & enclosure-aware!)
    let overlaps = scene.check_overlaps(0.012, true);
    let mut assembly_contacts = 0usize;
    for ov in &overlaps {
        if is_assembly_contact_exempt(scene, ov.entity_a, ov.entity_b) {
            assembly_contacts += 1;
            continue;
        }
        score -= 10;
        let sev = if ov.penetration_depth > 0.1 {
            "error"
        } else {
            "warning"
        };
        if sev == "error" {
            has_error = true;
        }
        issues.push(AuditIssue {
            severity: sev,
            category: "overlap",
            message: format!(
                "'{}' (#{}) penetrates '{}' (#{}) by {:.4}m (volume {:.4} m³, MTV={:?})",
                ov.name_a, ov.entity_a, ov.name_b, ov.entity_b, ov.penetration_depth, ov.overlap_volume, ov.mtv
            ),
            entity_id: Some(ov.entity_a.0),
            mtv: Some(ov.mtv),
            drop_delta: None,
            metrics: Some(json!({
                "other_entity_id": ov.entity_b.0,
                "other_entity_name": ov.name_b,
                "overlap_size": ov.overlap_size,
                "overlap_volume": ov.overlap_volume,
                "penetration_depth": ov.penetration_depth,
            })),
            suggestion: format!(
                "Translate entity {} by MTV {:?} or run ai_autofix_scene to separate cleanly",
                ov.entity_a, ov.mtv
            ),
        });
    }
    let _ = assembly_contacts;

    // 3. Floating ungrounded entities with exact drop delta
    let all_boxes: Vec<(EntityId, String, Vec<String>, Aabb)> = scene
        .entities
        .values()
        .filter(|e| scene.is_effectively_visible(e.id) && e.mesh_id.is_some() && e.transform.is_finite())
        .filter_map(|e| {
            scene
                .world_aabb(e.id)
                .filter(aabb_is_finite)
                .map(|b| (e.id, e.name.clone(), e.tags.clone(), b))
        })
        .collect();

    for (eid, name, tags, b) in &all_boxes {
        if is_env_or_ground_exempt(tags) {
            continue;
        }
        let support_y = compute_support_y(*eid, b, &all_boxes);
        let gap = b.min.y - support_y;
        if gap > 0.08 {
            score -= 8;
            issues.push(AuditIssue {
                severity: "warning",
                category: "floating",
                message: format!(
                    "'{}' (#{}) hovers {:.3}m above support (y={:.3}m)",
                    name, eid, gap, support_y
                ),
                entity_id: Some(eid.0),
                mtv: None,
                drop_delta: Some(-gap),
                metrics: Some(json!({
                    "height_above_support": gap,
                    "support_y": support_y,
                    "aabb_min_y": b.min.y,
                })),
                suggestion: format!(
                    "Drop entity {} by {:.4}m along Y (spatial_place_relative align_ground or ai_autofix_scene)",
                    eid, -gap
                ),
            });
        }
    }

    // 4. Topology audit: non-manifold edges & degenerate zero-area triangles (exact counts per entity)
    let mut topology_per_entity: Vec<Value> = Vec::new();
    for ent in scene.entities.values() {
        if !scene.is_effectively_visible(ent.id) {
            continue;
        }
        if let Some(mid) = ent.mesh_id
            && let Some(asset) = scene.meshes.get(&mid)
        {
                let stats = asset.mesh.topology_stats();
                topology_per_entity.push(json!({
                    "entity_id": ent.id.0,
                    "name": ent.name,
                    "vertex_count": stats.vertex_count,
                    "triangle_count": stats.triangle_count,
                    "boundary_edges": stats.boundary_edges,
                    "non_manifold_edges": stats.non_manifold_edges,
                    "degenerate_triangles": stats.degenerate_triangles,
                }));
                if stats.non_manifold_edges > 0 {
                    score -= 10;
                    issues.push(AuditIssue {
                        severity: "warning",
                        category: "topology_non_manifold",
                        message: format!(
                            "'{}' (#{}) has {} non-manifold edges",
                            ent.name, ent.id, stats.non_manifold_edges
                        ),
                        entity_id: Some(ent.id.0),
                        mtv: None,
                        drop_delta: None,
                        metrics: Some(json!({
                            "non_manifold_edges": stats.non_manifold_edges,
                            "boundary_edges": stats.boundary_edges,
                            "triangle_count": stats.triangle_count,
                        })),
                        suggestion: "Rebuild or clean mesh topology before subdivision or 3D printing".into(),
                    });
                }
                if stats.degenerate_triangles > 0 {
                    score -= 10;
                    issues.push(AuditIssue {
                        severity: "warning",
                        category: "topology_degenerate_triangles",
                        message: format!(
                            "'{}' (#{}) has {} degenerate zero-area triangles",
                            ent.name, ent.id, stats.degenerate_triangles
                        ),
                        entity_id: Some(ent.id.0),
                        mtv: None,
                        drop_delta: None,
                        metrics: Some(json!({
                            "degenerate_triangles": stats.degenerate_triangles,
                            "triangle_count": stats.triangle_count,
                        })),
                        suggestion: "Run ai_autofix_scene to strip zero-area triangles and recompute normals".into(),
                    });
                }
                if stats.triangle_count > 250_000 {
                    issues.push(AuditIssue {
                        severity: "info",
                        category: "performance",
                        message: format!(
                            "'{}' (#{}) is very dense ({} triangles)",
                            ent.name, ent.id, stats.triangle_count
                        ),
                        entity_id: Some(ent.id.0),
                        mtv: None,
                        drop_delta: None,
                        metrics: Some(json!({ "triangle_count": stats.triangle_count })),
                        suggestion: "Consider keeping realtime assets under 250k triangles or enabling LOD".into(),
                    });
                }
        }
    }

    // 5. Camera frustum clipping & out-of-view entity check
    let vp = scene.active_camera().view_proj(16.0 / 9.0);
    for (eid, name, tags, b) in &all_boxes {
        if is_env_or_floor(tags) {
            continue;
        }
        match classify_aabb_in_frustum(vp, b) {
            FrustumStatus::OutOfView => {
                score -= 6;
                issues.push(AuditIssue {
                    severity: "warning",
                    category: "camera_out_of_view",
                    message: format!(
                        "'{}' (#{}) lies completely outside the active camera frustum",
                        name, eid
                    ),
                    entity_id: Some(eid.0),
                    mtv: None,
                    drop_delta: None,
                    metrics: Some(json!({
                        "aabb_min": b.min.to_array(),
                        "aabb_max": b.max.to_array(),
                    })),
                    suggestion: "Call camera_frame_targets or ai_autofix_scene to frame visible hero entities".into(),
                });
            }
            FrustumStatus::NearClipped => {
                score -= 8;
                issues.push(AuditIssue {
                    severity: "warning",
                    category: "camera_near_clip",
                    message: format!(
                        "'{}' (#{}) intersects the active camera near clipping plane",
                        name, eid
                    ),
                    entity_id: Some(eid.0),
                    mtv: None,
                    drop_delta: None,
                    metrics: Some(json!({
                        "camera_near": scene.active_camera().near,
                    })),
                    suggestion: "Pull active camera back or call camera_frame_targets".into(),
                });
            }
            FrustumStatus::Visible => {}
        }
    }

    // 6. Lighting presence & exposure sanity check
    let active_lights: Vec<&Light> = scene
        .lights
        .values()
        .filter(|l| l.enabled && l.intensity > 0.0)
        .collect();
    let total_light_intensity: f32 = active_lights.iter().map(|l| l.intensity).sum();
    if active_lights.is_empty() {
        score -= 15;
        issues.push(AuditIssue {
            severity: "warning",
            category: "lighting",
            message: "Scene has zero enabled lights".into(),
            entity_id: None,
            mtv: None,
            drop_delta: None,
            metrics: Some(json!({ "active_lights": 0 })),
            suggestion: "Add a directional key light via light_create or run ai_autofix_scene".into(),
        });
    } else if scene.environment.exposure < 0.2
        || (total_light_intensity < 0.15 && scene.environment.ambient_intensity < 0.1)
    {
        score -= 10;
        issues.push(AuditIssue {
            severity: "warning",
            category: "lighting_dark",
            message: format!(
                "Scene lighting/exposure is severely dark (exposure={:.2}, total_intensity={:.2})",
                scene.environment.exposure, total_light_intensity
            ),
            entity_id: None,
            mtv: None,
            drop_delta: None,
            metrics: Some(json!({
                "exposure": scene.environment.exposure,
                "total_light_intensity": total_light_intensity,
                "ambient_intensity": scene.environment.ambient_intensity,
            })),
            suggestion: "Raise environment exposure or light intensity".into(),
        });
    } else if scene.environment.exposure > 4.0 || total_light_intensity > 500.0 {
        score -= 10;
        issues.push(AuditIssue {
            severity: "warning",
            category: "lighting_overexposed",
            message: format!(
                "Scene lighting/exposure is severely overexposed (exposure={:.2}, total_intensity={:.2})",
                scene.environment.exposure, total_light_intensity
            ),
            entity_id: None,
            mtv: None,
            drop_delta: None,
            metrics: Some(json!({
                "exposure": scene.environment.exposure,
                "total_light_intensity": total_light_intensity,
            })),
            suggestion: "Lower environment exposure or light intensity".into(),
        });
    }

    if let Some(lum) = exposure_lum {
        if lum < 0.08 {
            score -= 15;
            issues.push(AuditIssue {
                severity: "warning",
                category: "exposure",
                message: format!("Rendered viewport is severely underexposed (mean luminance={lum:.3})"),
                entity_id: None,
                mtv: None,
                drop_delta: None,
                metrics: Some(json!({ "mean_luminance": lum })),
                suggestion: "Increase light intensity or environment exposure".into(),
            });
        } else if lum > 0.88 {
            score -= 10;
            issues.push(AuditIssue {
                severity: "warning",
                category: "exposure",
                message: format!("Rendered viewport is overexposed/clipped (mean luminance={lum:.3})"),
                entity_id: None,
                mtv: None,
                drop_delta: None,
                metrics: Some(json!({ "mean_luminance": lum })),
                suggestion: "Lower environment exposure or directional light intensity".into(),
            });
        }
    }

    let clamped = score.clamp(0, 100);
    json!({
        "quality_score": clamped,
        "passed": clamped >= 80 && !has_error,
        "entity_count": scene.entities.len(),
        "total_triangles": scene.total_triangles(),
        "active_lights": active_lights.len(),
        "mean_luminance": exposure_lum,
        "issue_count": issues.len(),
        "issues": issues,
        "topology_per_entity": topology_per_entity,
    })
}

pub fn run_scene_audit(shared: &SharedEngine, check_render_exposure: bool) -> Result<Value, String> {
    let scene: Scene = {
        let eng = shared.engine.lock().map_err(|e| e.to_string())?;
        eng.scene().clone()
    };

    let exposure_lum = if check_render_exposure {
        shared
            .viewport
            .render_offscreen(
                &scene,
                &OffscreenRenderRequest {
                    width: 256,
                    height: 160,
                    shading: ShadingMode::Pbr,
                    show_grid: false,
                    ..Default::default()
                },
            )
            .ok()
            .map(|f| f.mean_luminance())
    } else {
        None
    };

    Ok(audit_scene_snapshot(&scene, exposure_lum))
}

fn translate_entity_world(scene: &mut Scene, eid: EntityId, world_delta: Vec3) {
    let parent_inv = scene
        .entities
        .get(&eid)
        .and_then(|e| e.parent)
        .map(|pid| {
            let m = scene.world_matrix(pid);
            if m.determinant().abs() > 1e-8 {
                m.inverse()
            } else {
                Mat4::IDENTITY
            }
        })
        .unwrap_or(Mat4::IDENTITY);
    let local_delta = parent_inv.transform_vector3(world_delta);
    if let Some(ent) = scene.entities.get_mut(&eid) {
        ent.transform.translation += local_delta;
    }
}

/// Deterministically repair scene defects (non-finite/negative transforms, degenerate zero-area triangles,
/// floating entities, mild penetrations via MTV, lighting & camera framing) as a single undoable transaction,
/// returning before/after audit scores and applied actions.
pub fn run_scene_autofix(shared: &SharedEngine, opts: AutofixOptions) -> Result<Value, String> {
    let audit_before = run_scene_audit(shared, opts.check_render_exposure)?;
    let score_before = audit_before["quality_score"].as_i64().unwrap_or(0);

    let mut actions: Vec<AutofixAction> = Vec::new();
    {
        let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
        let mut staged = eng.scene().clone();

        // 1. Normalize non-finite, zero-scale, and negative-determinant transforms
        if opts.fix_transforms {
            let entity_ids: Vec<EntityId> = staged.entities.keys().copied().collect();
            for eid in entity_ids {
                let Some(ent) = staged.entities.get_mut(&eid) else {
                    continue;
                };
                let orig = ent.transform;
                let mut fixed = orig;
                let mut changed = false;

                if !fixed.is_finite() || fixed.has_degenerate_scale() {
                    fixed = fixed.sanitized();
                    changed = true;
                }
                if fixed.has_negative_scale() {
                    fixed.scale = Vec3::new(
                        fixed.scale.x.abs().max(1e-3),
                        fixed.scale.y.abs().max(1e-3),
                        fixed.scale.z.abs().max(1e-3),
                    );
                    changed = true;
                }
                if changed {
                    let name = ent.name.clone();
                    ent.transform = fixed;
                    actions.push(AutofixAction {
                        category: "transform",
                        entity_id: Some(eid.0),
                        description: format!(
                            "Normalized degenerate/non-finite/negative transform on '{}'",
                            name
                        ),
                    });
                }
            }
        }

        // 2. Strip degenerate zero-area triangles from meshes
        if opts.fix_degenerate_triangles {
            let mesh_entities: Vec<(EntityId, String, bary_scene::MeshId)> = staged
                .entities
                .values()
                .filter_map(|e| e.mesh_id.map(|mid| (e.id, e.name.clone(), mid)))
                .collect();
            for (eid, name, mid) in mesh_entities {
                if let Some(asset) = staged.meshes.get_mut(&mid) {
                    let stats = asset.mesh.topology_stats();
                    if stats.degenerate_triangles > 0 {
                        let vlen = asset.mesh.vertices.len();
                        let mut clean_indices = Vec::with_capacity(asset.mesh.indices.len());
                        let mut removed = 0usize;
                        for tri in asset.mesh.indices.chunks_exact(3) {
                            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                            if i0 >= vlen || i1 >= vlen || i2 >= vlen {
                                removed += 1;
                                continue;
                            }
                            let p0 = asset.mesh.vertices[i0].pos();
                            let p1 = asset.mesh.vertices[i1].pos();
                            let p2 = asset.mesh.vertices[i2].pos();
                            if (p1 - p0).cross(p2 - p0).length_squared() < 1e-12 {
                                removed += 1;
                                continue;
                            }
                            clean_indices.extend_from_slice(tri);
                        }
                        if removed > 0 {
                            asset.mesh.indices = clean_indices;
                            asset.mesh.recompute_normals();
                            actions.push(AutofixAction {
                                category: "topology_degenerate_triangles",
                                entity_id: Some(eid.0),
                                description: format!(
                                    "Removed {} degenerate zero-area triangle(s) from '{}'",
                                    removed, name
                                ),
                            });
                        }
                    }
                }
            }
        }

        // 3. Ground floating ungrounded entities (lowest first so stacked items settle cleanly)
        if opts.fix_floating {
            let mut candidates: Vec<(EntityId, String, f32)> = staged
                .entities
                .values()
                .filter(|e| {
                    staged.is_effectively_visible(e.id)
                        && e.mesh_id.is_some()
                        && !is_env_or_ground_exempt(&e.tags)
                })
                .filter_map(|e| {
                    staged
                        .world_aabb(e.id)
                        .filter(aabb_is_finite)
                        .map(|b| (e.id, e.name.clone(), b.min.y))
                })
                .collect();
            candidates.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)));

            for (eid, name, _) in candidates {
                let all_boxes: Vec<(EntityId, String, Vec<String>, Aabb)> = staged
                    .entities
                    .values()
                    .filter(|e| staged.is_effectively_visible(e.id) && e.mesh_id.is_some())
                    .filter_map(|e| {
                        staged
                            .world_aabb(e.id)
                            .filter(aabb_is_finite)
                            .map(|b| (e.id, e.name.clone(), e.tags.clone(), b))
                    })
                    .collect();
                let Some(cur_box) = staged.world_aabb(eid).filter(aabb_is_finite) else {
                    continue;
                };
                let support_y = compute_support_y(eid, &cur_box, &all_boxes);
                let gap = cur_box.min.y - support_y;
                if gap > 0.08 {
                    translate_entity_world(&mut staged, eid, Vec3::new(0.0, -gap, 0.0));
                    actions.push(AutofixAction {
                        category: "floating",
                        entity_id: Some(eid.0),
                        description: format!(
                            "Grounded '{}' by {:.3}m onto y={:.3}m",
                            name, -gap, support_y
                        ),
                    });
                }
            }
        }

        // 4. Separate mild penetrations using MTV (iteratively up to 6 passes)
        if opts.fix_overlaps {
            let margin = 0.008_f32;
            for _pass in 0..6 {
                let overlaps = staged.check_overlaps(0.005, true);
                if overlaps.is_empty() {
                    break;
                }
                let mut moved_any = false;
                for ov in overlaps {
                    if ov.penetration_depth > opts.max_penetration_separation {
                        continue;
                    }
                    let mut sep = Vec3::from_array(ov.mtv);
                    // Avoid shoving an object beneath the ground plane y=0
                    if sep.y < -1e-4
                        && let (Some(ba), Some(bb)) =
                            (staged.world_aabb(ov.entity_a), staged.world_aabb(ov.entity_b))
                        && ba.min.y + sep.y < -0.005
                    {
                        let ox = ov.overlap_size[0];
                        let oz = ov.overlap_size[2];
                        let d = ba.center() - bb.center();
                        if ox <= oz && ox <= opts.max_penetration_separation {
                            let sign = if d.x >= 0.0 { 1.0 } else { -1.0 };
                            sep = Vec3::new(sign * ox, 0.0, 0.0);
                        } else if oz <= opts.max_penetration_separation {
                            let sign = if d.z >= 0.0 { 1.0 } else { -1.0 };
                            sep = Vec3::new(0.0, 0.0, sign * oz);
                        } else {
                            // Lift A cleanly on top of B
                            sep = Vec3::new(0.0, bb.max.y - ba.min.y, 0.0);
                        }
                    }
                    let dir = sep.normalize_or(Vec3::X);
                    let delta = sep + dir * margin;
                    translate_entity_world(&mut staged, ov.entity_a, delta);
                    actions.push(AutofixAction {
                        category: "overlap",
                        entity_id: Some(ov.entity_a.0),
                        description: format!(
                            "Separated '{}' from '{}' by [{:.3}, {:.3}, {:.3}]m",
                            ov.name_a, ov.name_b, delta.x, delta.y, delta.z
                        ),
                    });
                    moved_any = true;
                    break; // recompute overlaps cleanly after each separation
                }
                if !moved_any {
                    break;
                }
            }
        }

        // 5. Restore balanced lighting if dark/missing or overexposed
        if opts.fix_lighting {
            let active_lights = staged
                .lights
                .values()
                .filter(|l| l.enabled && l.intensity > 0.0)
                .count();
            if active_lights == 0 {
                let lid = staged.alloc_light_id();
                staged.lights.insert(
                    lid,
                    Light::directional(
                        lid,
                        "AutofixSunKey",
                        Vec3::new(-0.55, -0.78, -0.35),
                        [1.0, 0.96, 0.90],
                        3.2,
                    ),
                );
                actions.push(AutofixAction {
                    category: "lighting",
                    entity_id: None,
                    description: "Added balanced directional key light 'AutofixSunKey'".into(),
                });
            }
            if staged.environment.exposure < 0.2 || staged.environment.exposure > 4.0 {
                let old = staged.environment.exposure;
                staged.environment.exposure = old.clamp(0.5, 2.0);
                actions.push(AutofixAction {
                    category: "lighting",
                    entity_id: None,
                    description: format!(
                        "Clamped extreme environment exposure from {:.2} to {:.2}",
                        old, staged.environment.exposure
                    ),
                });
            }
        }

        // 6. Frame active camera if any hero entity is clipped or outside frustum
        if opts.fix_camera {
            let vp = staged.active_camera().view_proj(16.0 / 9.0);
            let needs_reframe = staged
                .entities
                .values()
                .filter(|e| {
                    staged.is_effectively_visible(e.id)
                        && e.mesh_id.is_some()
                        && !is_env_or_floor(&e.tags)
                })
                .filter_map(|e| staged.world_aabb(e.id).filter(aabb_is_finite))
                .any(|b| classify_aabb_in_frustum(vp, &b) != FrustumStatus::Visible);
            if needs_reframe {
                let bounds = staged.scene_bounds(false);
                if aabb_is_finite(&bounds) {
                    let cam = staged.active_camera_mut();
                    let dir = (cam.position - cam.target)
                        .normalize_or(Vec3::new(0.6, 0.45, 0.7).normalize());
                    cam.frame_aabb(bounds, dir, 1.45);
                    actions.push(AutofixAction {
                        category: "camera",
                        entity_id: None,
                        description: "Reframed active camera to fit all visible hero entities cleanly".into(),
                    });
                }
            }
        }

        if !actions.is_empty() {
            eng.commit_external_mutation(
                format!("AI Autofix ({} fix(es))", actions.len()),
                CommandSource::Mcp,
                |scene| {
                    *scene = staged;
                    Ok(())
                },
            )
            .map_err(|e| e.to_string())?;
        }
    }

    if !actions.is_empty() {
        shared.notify_changed();
    }

    let audit_after = run_scene_audit(shared, opts.check_render_exposure)?;
    let score_after = audit_after["quality_score"].as_i64().unwrap_or(0);

    Ok(json!({
        "fix_count": actions.len(),
        "fixes_applied": actions,
        "score_before": score_before,
        "score_after": score_after,
        "score_delta": score_after - score_before,
        "audit_before": audit_before,
        "audit_after": audit_after,
    }))
}

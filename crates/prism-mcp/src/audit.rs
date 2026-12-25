//! Autonomous AI Scene Quality Auditor (`ai_audit_scene`):
//! Inspects overlaps, floating entities, mesh topology defects, camera framing,
//! and real GPU exposure luminance to give AI agents self-correcting quality feedback!

use crate::state::SharedEngine;
use prism_render::{OffscreenRenderRequest, ShadingMode};
use prism_scene::Scene;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditIssue {
    pub severity: &'static str,
    pub category: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<u64>,
    pub suggestion: String,
}

pub fn run_scene_audit(shared: &SharedEngine, check_render_exposure: bool) -> Result<Value, String> {
    let scene: Scene = {
        let eng = shared.engine.lock().map_err(|e| e.to_string())?;
        eng.scene().clone()
    };

    let mut issues: Vec<AuditIssue> = Vec::new();
    let mut score: i32 = 100;

    // 1. Overlap / interpenetration audit
    let overlaps = scene.check_overlaps(0.005, true);
    for ov in &overlaps {
        score -= 10;
        issues.push(AuditIssue {
            severity: "warning",
            category: "overlap",
            message: format!(
                "'{}' (#{}) overlaps '{}' (#{}) by volume {:.4} m³",
                ov.name_a, ov.entity_a, ov.name_b, ov.entity_b, ov.overlap_volume
            ),
            entity_id: Some(ov.entity_a.0),
            suggestion: format!(
                "Use spatial_place_relative on entity {} relative to {} with gap >= 0.0",
                ov.entity_a, ov.entity_b
            ),
        });
    }

    // 2. Floating entity check (hero/prop entities hovering > 0.08m above y=0 with nothing underneath)
    let all_boxes: Vec<_> = scene
        .entities
        .values()
        .filter(|e| scene.is_effectively_visible(e.id) && e.mesh_id.is_some())
        .filter_map(|e| scene.world_aabb(e.id).map(|b| (e.id, e.name.clone(), e.tags.clone(), b)))
        .collect();

    for (eid, name, tags, b) in &all_boxes {
        if tags.iter().any(|t| t == "environment" || t == "floor" || t == "floating" || t == "light") {
            continue;
        }
        if b.min.y > 0.08 {
            // Check if another entity sits directly underneath within 0.08m
            let supported = all_boxes.iter().any(|(oid, _, _, ob)| {
                oid != eid
                    && (b.min.y - ob.max.y).abs() <= 0.12
                    && b.min.x < ob.max.x
                    && b.max.x > ob.min.x
                    && b.min.z < ob.max.z
                    && b.max.z > ob.min.z
            });
            if !supported {
                score -= 6;
                issues.push(AuditIssue {
                    severity: "info",
                    category: "floating",
                    message: format!(
                        "'{}' (#{}) hovers {:.2}m above ground with no support below",
                        name, eid, b.min.y
                    ),
                    entity_id: Some(eid.0),
                    suggestion: format!(
                        "Call spatial_place_relative(entity_id={}, relation='align_ground') if unintended",
                        eid
                    ),
                });
            }
        }
    }

    // 3. Topology & triangle budget audit
    for ent in scene.entities.values() {
        if !scene.is_effectively_visible(ent.id) {
            continue;
        }
        if let Some(mid) = ent.mesh_id {
            if let Some(asset) = scene.meshes.get(&mid) {
                let stats = asset.mesh.topology_stats();
                if stats.non_manifold_edges > 0 {
                    score -= 8;
                    issues.push(AuditIssue {
                        severity: "warning",
                        category: "topology",
                        message: format!(
                            "'{}' (#{}) has {} non-manifold edges",
                            ent.name, ent.id, stats.non_manifold_edges
                        ),
                        entity_id: Some(ent.id.0),
                        suggestion: "Rebuild or clean mesh topology before 3D printing or subdivision".into(),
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
                        suggestion: "Consider keeping realtime assets under 250k triangles or enabling LOD".into(),
                    });
                }
            }
        }
    }

    // 4. Lighting presence check
    let active_lights = scene.lights.values().filter(|l| l.enabled && l.intensity > 0.0).count();
    if active_lights == 0 {
        score -= 15;
        issues.push(AuditIssue {
            severity: "warning",
            category: "lighting",
            message: "Scene has zero enabled lights".into(),
            entity_id: None,
            suggestion: "Add a directional key light via light_create".into(),
        });
    }

    // 5. Optional real GPU exposure & framing check
    let mut exposure_lum: Option<f32> = None;
    if check_render_exposure {
        if let Ok(frame) = shared.viewport.render_offscreen(
            &scene,
            &OffscreenRenderRequest {
                width: 256,
                height: 160,
                shading: ShadingMode::Pbr,
                show_grid: false,
                ..Default::default()
            },
        ) {
            let lum = frame.mean_luminance();
            exposure_lum = Some(lum);
            if lum < 0.08 {
                score -= 15;
                issues.push(AuditIssue {
                    severity: "warning",
                    category: "exposure",
                    message: format!("Rendered viewport is severely underexposed (mean luminance={lum:.3})"),
                    entity_id: None,
                    suggestion: "Increase light intensity or environment exposure".into(),
                });
            } else if lum > 0.88 {
                score -= 10;
                issues.push(AuditIssue {
                    severity: "warning",
                    category: "exposure",
                    message: format!("Rendered viewport is overexposed/clipped (mean luminance={lum:.3})"),
                    entity_id: None,
                    suggestion: "Lower environment exposure or directional light intensity".into(),
                });
            }
        }
    }

    Ok(json!({
        "quality_score": score.clamp(0, 100),
        "entity_count": scene.entities.len(),
        "total_triangles": scene.total_triangles(),
        "active_lights": active_lights,
        "mean_luminance": exposure_lum,
        "issue_count": issues.len(),
        "issues": issues,
    }))
}

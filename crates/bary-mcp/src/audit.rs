//! Autonomous AI Scene Quality Auditor (`ai_audit_scene` / `verify-3d`) &
//! Deterministic Scene Auto-Fixer (`ai_autofix_scene`):
//! Inspects mesh penetrations (with MTV separation vectors), floating ungrounded entities
//! (with exact drop delta), non-manifold edges & degenerate zero-area triangles,
//! negative-determinant / non-finite transforms, camera frustum clipping / out-of-view entities,
//! and lighting / GPU exposure luminance.

use crate::state::SharedEngine;
use bary_command::CommandSource;
use bary_geo::{MeshBvh, meshes_penetrate_bvh, raycast_world_mesh_bvh};
use bary_math::{Aabb, Mat4, Vec3, Vec4};
use crate::render_types::{OffscreenRenderRequest, ShadingMode};
use bary_scene::{EntityId, Light, MeshId, Scene};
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
    #[serde(default)]
    pub recompute_normals: bool,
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
            recompute_normals: false,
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

const ASM_TAGS: &[&str] = &[
    "assembly",
    "mechanical",
    "horology",
    "architecture",
    "structure",
    "column",
    "dome",
    "gear",
    "ring",
    "orbit",
    "planet",
    "celestial",
    "orrery",
    "glass",
    "liquid",
    "nested",
    "trim",
    "window",
    "blind",
    "lamp",
];

const GROUND_ONLY_EXEMPT_TAGS: &[&str] = &[
    "environment",
    "floor",
    "floating",
    "light",
    "ceiling",
    "hanging",
    "curtain",
];

#[inline(never)]
fn has_any_tag(tags: &[String], set: &[&str]) -> bool {
    for t in tags {
        for &s in set {
            if t == s {
                return true;
            }
        }
    }
    false
}

#[inline(never)]
fn push_issue(
    issues: &mut Vec<AuditIssue>,
    severity: &'static str,
    category: &'static str,
    entity_id: Option<u64>,
    message: String,
    metrics: Option<Value>,
    suggestion: String,
) {
    issues.push(AuditIssue {
        severity,
        category,
        message,
        entity_id,
        mtv: None,
        drop_delta: None,
        metrics,
        suggestion,
    });
}

fn is_env_or_ground_exempt(tags: &[String]) -> bool {
    has_any_tag(tags, ASM_TAGS) || has_any_tag(tags, GROUND_ONLY_EXEMPT_TAGS)
}

fn is_ancestor(scene: &Scene, ancestor: EntityId, mut node: EntityId) -> bool {
    for _ in 0..64 {
        let Some(ent) = scene.entities.get(&node) else {
            return false;
        };
        let Some(p) = ent.parent else {
            return false;
        };
        if p == ancestor {
            return true;
        }
        node = p;
    }
    false
}

#[inline(never)]
fn contains_any_keyword(haystack: &str, keywords: &[&str]) -> bool {
    for &kw in keywords {
        if haystack.contains(kw) {
            return true;
        }
    }
    false
}

fn is_ceiling_or_pendant_name(name: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "pendant",
        "chandelier",
        "ceiling",
        "hanging",
        "sconce",
        "canopy",
        "cord",
        "cable",
        "lamp",
        "shade",
        "bulb",
        "fixture",
        "wall_mount",
        "wallmount",
        "neon",
        "lightbar",
        "beam",
        "rafter",
        "roof",
    ];
    let lower = name.to_ascii_lowercase();
    contains_any_keyword(&lower, KEYWORDS)
}

struct CachedMeshBvh {
    bvh: MeshBvh,
    is_closed: bool,
}

type BvhCache = Vec<(MeshId, CachedMeshBvh)>;

fn build_scene_bvh_cache(scene: &Scene) -> BvhCache {
    // `scene.meshes` is a sorted `BTreeMap<MeshId, MeshAsset>`, so pushing in order yields
    // a sorted `Vec` with O(log M) lookup and zero HashMap monomorphization overhead.
    let mut cache = Vec::with_capacity(scene.meshes.len());
    for (&mid, asset) in &scene.meshes {
        let stats = asset.mesh.topology_stats();
        let bvh = MeshBvh::build(&asset.mesh);
        cache.push((
            mid,
            CachedMeshBvh {
                bvh,
                is_closed: stats.triangle_count >= 4 && stats.boundary_edges == 0,
            },
        ));
    }
    cache
}

#[inline]
fn lookup_bvh_cache(cache: &[(MeshId, CachedMeshBvh)], mid: MeshId) -> Option<&CachedMeshBvh> {
    cache.binary_search_by_key(&mid, |&(m, _)| m).ok().map(|i| &cache[i].1)
}

fn narrowphase_pair_penetrates(
    scene: &Scene,
    ea: EntityId,
    eb: EntityId,
    bvh_cache: &[(MeshId, CachedMeshBvh)],
    eps: f32,
) -> (bool, usize) {
    let (Some(a), Some(b)) = (scene.entities.get(&ea), scene.entities.get(&eb)) else {
        return (false, 0);
    };
    let (Some(ma), Some(mb)) = (a.mesh_id, b.mesh_id) else {
        return (false, 0);
    };
    let (Some(asset_a), Some(asset_b)) = (scene.meshes.get(&ma), scene.meshes.get(&mb)) else {
        return (false, 0);
    };
    let (Some(ca), Some(cb)) = (lookup_bvh_cache(bvh_cache, ma), lookup_bvh_cache(bvh_cache, mb)) else {
        return (false, 0);
    };
    let res = meshes_penetrate_bvh(
        &asset_a.mesh,
        scene.world_matrix(ea),
        &ca.bvh,
        ca.is_closed,
        &asset_b.mesh,
        scene.world_matrix(eb),
        &cb.bvh,
        cb.is_closed,
        eps,
    );
    (res.penetrates(), res.intersecting_pairs)
}

fn is_assembly_contact_exempt(scene: &Scene, ea: EntityId, eb: EntityId) -> bool {
    let (Some(a), Some(b)) = (scene.entities.get(&ea), scene.entities.get(&eb)) else {
        return false;
    };
    // 1. Any ancestor-descendant hierarchy pair intentionally touches/interlocks
    if is_ancestor(scene, ea, eb) || is_ancestor(scene, eb, ea) {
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
    has_any_tag(&a.tags, ASM_TAGS) || has_any_tag(&b.tags, ASM_TAGS)
}

fn is_env_or_floor(tags: &[String]) -> bool {
    tags.iter().any(|t| t == "environment" || t == "floor")
}

fn aabb_is_finite(b: &Aabb) -> bool {
    b.is_valid() && b.min.is_finite() && b.max.is_finite()
}

type EntityBoxEntry = (EntityId, String, Vec<String>, Aabb, Mat4, Mat4);

/// Compute the highest supporting surface Y directly beneath `b` via exact downward BVH raycasts
/// (falling back to floor y = 0.0 when open space lies underneath).
///
/// For each candidate lower entity `ob` that overlaps `b` in XZ, we probe directly through the
/// XZ overlap footprint `(b ∩ ob)` (center + 4 inset corners) in addition to `b`'s own footprint,
/// so wide tabletops/shelves resting on narrow corner legs are accurately recognized as supported.
fn compute_support_y_bvh(
    scene: &Scene,
    eid: EntityId,
    b: &Aabb,
    all_boxes: &[EntityBoxEntry],
    bvh_cache: &[(MeshId, CachedMeshBvh)],
) -> f32 {
    let cx = 0.5 * (b.min.x + b.max.x);
    let cz = 0.5 * (b.min.z + b.max.z);
    let hx = (b.max.x - b.min.x) * 0.42;
    let hz = (b.max.z - b.min.z) * 0.42;
    let probe_y = b.min.y + 0.025;
    let base_probes = [
        Vec3::new(cx, probe_y, cz),
        Vec3::new(cx - hx, probe_y, cz - hz),
        Vec3::new(cx + hx, probe_y, cz - hz),
        Vec3::new(cx - hx, probe_y, cz + hz),
        Vec3::new(cx + hx, probe_y, cz + hz),
    ];

    let mut support_y = 0.0_f32;
    for (oid, _, _, ob, world_o, inv_o) in all_boxes {
        if *oid == eid || is_ancestor(scene, *oid, eid) {
            continue;
        }
        // Allow a child/descendant entity (e.g. Dining_TableLeg_* parented under Dining_TableTop)
        // to support its parent ONLY when the descendant physically sits underneath and reaches
        // near ground/support, preventing a tabletop from being shoved down through its own legs.
        if is_ancestor(scene, eid, *oid) && ob.max.y > b.min.y + 0.03 {
            continue;
        }
        let ix_min = b.min.x.max(ob.min.x);
        let ix_max = b.max.x.min(ob.max.x);
        let iz_min = b.min.z.max(ob.min.z);
        let iz_max = b.max.z.min(ob.max.z);
        if ix_min > ix_max + 1e-3 || iz_min > iz_max + 1e-3 || ob.min.y > probe_y {
            continue;
        }
        let Some(ent_o) = scene.entities.get(oid) else {
            continue;
        };
        let Some(mid_o) = ent_o.mesh_id else {
            continue;
        };
        let (Some(asset_o), Some(cached_o)) =
            (scene.meshes.get(&mid_o), lookup_bvh_cache(bvh_cache, mid_o))
        else {
            continue;
        };

        // Probe inside the XZ overlap region (center + 4 inset corners + 4 thin-rim cardinal points
        // so both narrow corner legs AND thin-walled hollow rims like tumbler/vase lips are caught!)
        let ocx = 0.5 * (ix_min + ix_max);
        let ocz = 0.5 * (iz_min + iz_max);
        let span_x = (ix_max - ix_min).max(0.0);
        let span_z = (iz_max - iz_min).max(0.0);
        let ohx = span_x * 0.25;
        let ohz = span_z * 0.25;
        let rim_x = span_x * 0.47;
        let rim_z = span_z * 0.47;
        let overlap_probes = [
            Vec3::new(ocx, probe_y, ocz),
            Vec3::new(ocx - ohx, probe_y, ocz - ohz),
            Vec3::new(ocx + ohx, probe_y, ocz - ohz),
            Vec3::new(ocx - ohx, probe_y, ocz + ohz),
            Vec3::new(ocx + ohx, probe_y, ocz + ohz),
            Vec3::new(ocx - rim_x, probe_y, ocz),
            Vec3::new(ocx + rim_x, probe_y, ocz),
            Vec3::new(ocx, probe_y, ocz - rim_z),
            Vec3::new(ocx, probe_y, ocz + rim_z),
        ];
        let max_ray_t = (probe_y - ob.min.y).max(0.05) + 0.05;

        for &orig in overlap_probes.iter().chain(base_probes.iter()) {
            if orig.x < ob.min.x - 1e-3
                || orig.x > ob.max.x + 1e-3
                || orig.z < ob.min.z - 1e-3
                || orig.z > ob.max.z + 1e-3
            {
                continue;
            }
            if let Some(t) = raycast_world_mesh_bvh(
                orig,
                Vec3::NEG_Y,
                0.0,
                max_ray_t,
                &asset_o.mesh,
                *world_o,
                *inv_o,
                &cached_o.bvh,
            ) {
                let hit_y = probe_y - t;
                if hit_y <= b.min.y + 0.025 && hit_y > support_y {
                    support_y = hit_y;
                }
            }
        }
    }
    support_y
}

/// Detect ceiling/pendant/wall-mounted fixtures via upward BVH raycasts, parent contact, or naming.
fn has_overhead_or_parent_support(
    scene: &Scene,
    eid: EntityId,
    name: &str,
    b: &Aabb,
    all_boxes: &[EntityBoxEntry],
    bvh_cache: &[(MeshId, CachedMeshBvh)],
) -> bool {
    if is_ceiling_or_pendant_name(name) {
        return true;
    }
    // Check if an ancestor is named as a pendant/ceiling/wall fixture or physically contacts this child
    let mut cur = eid;
    for _ in 0..32 {
        let Some(p) = scene.entities.get(&cur).and_then(|e| e.parent) else {
            break;
        };
        if let Some(pe) = scene.entities.get(&p) {
            if is_ceiling_or_pendant_name(&pe.name) || is_env_or_ground_exempt(&pe.tags) {
                return true;
            }
            if let Some(pb) = scene.world_aabb(p).filter(aabb_is_finite) {
                let expanded = Aabb::new(pb.min - Vec3::splat(0.04), pb.max + Vec3::splat(0.04));
                if b.overlaps(&expanded, 0.0) {
                    return true;
                }
            }
        }
        cur = p;
    }

    // Cast upward BVH rays from top face to detect objects hanging from a ceiling/beam/canopy
    let cx = 0.5 * (b.min.x + b.max.x);
    let cz = 0.5 * (b.min.z + b.max.z);
    let hx = ((b.max.x - b.min.x) * 0.3).min(0.35);
    let hz = ((b.max.z - b.min.z) * 0.3).min(0.35);
    let probe_y = b.max.y - 0.02;
    let probes = [
        Vec3::new(cx, probe_y, cz),
        Vec3::new(cx - hx, probe_y, cz),
        Vec3::new(cx + hx, probe_y, cz),
        Vec3::new(cx, probe_y, cz - hz),
        Vec3::new(cx, probe_y, cz + hz),
    ];

    for (oid, _, _, ob, world_o, inv_o) in all_boxes {
        if *oid == eid {
            continue;
        }
        if ob.max.y < probe_y || ob.min.y > b.max.y + 0.05 {
            continue;
        }
        let xz_overlap = b.min.x <= ob.max.x + 1e-3
            && b.max.x >= ob.min.x - 1e-3
            && b.min.z <= ob.max.z + 1e-3
            && b.max.z >= ob.min.z - 1e-3;
        if !xz_overlap {
            continue;
        }
        let Some(mid_o) = scene.entities.get(oid).and_then(|e| e.mesh_id) else {
            continue;
        };
        let (Some(asset_o), Some(cached_o)) =
            (scene.meshes.get(&mid_o), lookup_bvh_cache(bvh_cache, mid_o))
        else {
            continue;
        };
        for &orig in &probes {
            if let Some(t) = raycast_world_mesh_bvh(
                orig,
                Vec3::Y,
                0.0,
                0.07,
                &asset_o.mesh,
                *world_o,
                *inv_o,
                &cached_o.bvh,
            ) && t <= 0.065
            {
                return true;
            }
        }
    }
    false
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

#[inline(never)]
fn j_obj(pairs: &[(&str, Value)]) -> Value {
    let mut m = serde_json::Map::with_capacity(pairs.len());
    for (k, v) in pairs {
        m.insert((*k).into(), v.clone());
    }
    Value::Object(m)
}

#[inline(never)]
fn j_f3(v: [f32; 3]) -> Value {
    Value::Array(vec![Value::from(v[0]), Value::from(v[1]), Value::from(v[2])])
}

fn env_has_physical_dome(env: &bary_scene::EnvironmentSettings) -> bool {
    if env.ambient_intensity < 0.15 {
        return false;
    }
    if env.hdri_path.as_deref().is_some_and(|p| !p.trim().is_empty()) {
        return true;
    }
    match env.sky_model {
        bary_scene::SkyModel::StudioSoftboxDome => true,
        bary_scene::SkyModel::NishitaPhysical => env.sun_elevation_deg >= -4.0,
        _ => false,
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
            push_issue(
                &mut issues,
                "error",
                "transform_non_finite",
                Some(ent.id.0),
                format!("'{}' (#{}) has non-finite transform values or zero-length quaternion", ent.name, ent.id),
                Some(j_obj(&[
                    ("translation_finite", Value::Bool(t.translation.is_finite())),
                    ("rotation_finite", Value::Bool(t.rotation.is_finite())),
                    ("rotation_len_sq", Value::from(t.rotation.length_squared())),
                    ("scale_finite", Value::Bool(t.scale.is_finite())),
                ])),
                format!("Run ai_autofix_scene or reset transform on entity {} to finite values", ent.id),
            );
            continue;
        }
        if t.has_degenerate_scale() {
            score -= 15;
            has_error = true;
            push_issue(
                &mut issues,
                "error",
                "transform_degenerate_scale",
                Some(ent.id.0),
                format!("'{}' (#{}) has zero or near-zero scale {:?}", ent.name, ent.id, t.scale.to_array()),
                Some(j_obj(&[("scale", j_f3(t.scale.to_array()))])),
                format!("Normalize scale on entity {} away from zero (e.g. via ai_autofix_scene)", ent.id),
            );
        }
        let world_det = scene.world_matrix(ent.id).determinant();
        if t.has_negative_scale() || world_det < 0.0 {
            score -= 10;
            push_issue(
                &mut issues,
                "warning",
                "negative_scale",
                Some(ent.id.0),
                format!(
                    "'{}' (#{}) has negative-determinant scale (det={:.4}, scale={:?})",
                    ent.name, ent.id, world_det, t.scale.to_array()
                ),
                Some(j_obj(&[
                    ("determinant", Value::from(world_det)),
                    ("scale", j_f3(t.scale.to_array())),
                ])),
                format!("Use positive scale on entity {} or mirror geometry cleanly via mesh_mirror", ent.id),
            );
        }
    }

    // 2. Mesh penetration / overlap audit: broadphase AABB -> exact Triangle-BVH narrowphase!
    let bvh_cache = build_scene_bvh_cache(scene);
    let overlaps = scene.check_overlaps(0.012, true);
    let broadphase_overlaps = overlaps.len();
    let mut assembly_contacts = 0usize;
    let mut narrowphase_eliminated = 0usize;
    for ov in &overlaps {
        if is_assembly_contact_exempt(scene, ov.entity_a, ov.entity_b) {
            assembly_contacts += 1;
            continue;
        }
        let (truly_penetrates, tri_pairs) =
            narrowphase_pair_penetrates(scene, ov.entity_a, ov.entity_b, &bvh_cache, 0.002);
        if !truly_penetrates {
            narrowphase_eliminated += 1;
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
                "'{}' (#{}) penetrates '{}' (#{}) by {:.4}m ({} piercing tri pairs, MTV={:?})",
                ov.name_a, ov.entity_a, ov.name_b, ov.entity_b, ov.penetration_depth, tri_pairs, ov.mtv
            ),
            entity_id: Some(ov.entity_a.0),
            mtv: Some(ov.mtv),
            drop_delta: None,
            metrics: Some(j_obj(&[
                ("other_entity_id", Value::from(ov.entity_b.0)),
                ("other_entity_name", Value::from(ov.name_b.as_str())),
                ("overlap_size", j_f3(ov.overlap_size)),
                ("overlap_volume", Value::from(ov.overlap_volume)),
                ("penetration_depth", Value::from(ov.penetration_depth)),
                ("piercing_triangle_pairs", Value::from(tri_pairs)),
            ])),
            suggestion: format!(
                "Translate entity {} by MTV {:?} or run ai_autofix_scene to separate cleanly",
                ov.entity_a, ov.mtv
            ),
        });
    }

    // 3. Floating ungrounded entities via downward BVH raycast + overhead/pendant fixture recognition
    let all_boxes: Vec<EntityBoxEntry> = scene
        .entities
        .values()
        .filter(|e| scene.is_effectively_visible(e.id) && e.mesh_id.is_some() && e.transform.is_finite())
        .filter_map(|e| {
            let world = scene.world_matrix(e.id);
            let inv = if world.determinant().abs() > 1e-10 {
                world.inverse()
            } else {
                Mat4::IDENTITY
            };
            scene
                .world_aabb(e.id)
                .filter(aabb_is_finite)
                .map(|b| (e.id, e.name.clone(), e.tags.clone(), b, world, inv))
        })
        .collect();

    for (eid, name, tags, b, _, _) in &all_boxes {
        if is_env_or_ground_exempt(tags)
            || has_overhead_or_parent_support(scene, *eid, name, b, &all_boxes, &bvh_cache)
        {
            continue;
        }
        let support_y = compute_support_y_bvh(scene, *eid, b, &all_boxes, &bvh_cache);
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
                metrics: Some(j_obj(&[
                    ("height_above_support", Value::from(gap)),
                    ("support_y", Value::from(support_y)),
                    ("aabb_min_y", Value::from(b.min.y)),
                ])),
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
                topology_per_entity.push(j_obj(&[
                    ("entity_id", Value::from(ent.id.0)),
                    ("name", Value::from(ent.name.as_str())),
                    ("vertex_count", Value::from(stats.vertex_count)),
                    ("triangle_count", Value::from(stats.triangle_count)),
                    ("boundary_edges", Value::from(stats.boundary_edges)),
                    ("non_manifold_edges", Value::from(stats.non_manifold_edges)),
                    ("degenerate_triangles", Value::from(stats.degenerate_triangles)),
                ]));
                if stats.non_manifold_edges > 0 {
                    score -= 10;
                    push_issue(
                        &mut issues,
                        "warning",
                        "topology_non_manifold",
                        Some(ent.id.0),
                        format!("'{}' (#{}) has {} non-manifold edges", ent.name, ent.id, stats.non_manifold_edges),
                        Some(j_obj(&[
                            ("non_manifold_edges", Value::from(stats.non_manifold_edges)),
                            ("boundary_edges", Value::from(stats.boundary_edges)),
                            ("triangle_count", Value::from(stats.triangle_count)),
                        ])),
                        "Rebuild or clean mesh topology before subdivision or 3D printing".into(),
                    );
                }
                if stats.degenerate_triangles > 0 {
                    score -= 10;
                    push_issue(
                        &mut issues,
                        "warning",
                        "topology_degenerate_triangles",
                        Some(ent.id.0),
                        format!(
                            "'{}' (#{}) has {} degenerate zero-area triangles",
                            ent.name, ent.id, stats.degenerate_triangles
                        ),
                        Some(j_obj(&[
                            ("degenerate_triangles", Value::from(stats.degenerate_triangles)),
                            ("triangle_count", Value::from(stats.triangle_count)),
                        ])),
                        "Run ai_autofix_scene to strip zero-area triangles and recompute normals".into(),
                    );
                }
                if !is_env_or_floor(&ent.tags) && stats.triangle_count >= 4 {
                    run_dfm_checks(
                        scene,
                        ent.id,
                        &ent.name,
                        &asset.mesh,
                        stats.is_watertight_manifold(),
                        &mut issues,
                    );
                }
                if stats.triangle_count > 250_000 {
                    push_issue(
                        &mut issues,
                        "info",
                        "performance",
                        Some(ent.id.0),
                        format!("'{}' (#{}) is very dense ({} triangles)", ent.name, ent.id, stats.triangle_count),
                        Some(j_obj(&[("triangle_count", Value::from(stats.triangle_count))])),
                        "Consider keeping realtime assets under 250k triangles or enabling LOD".into(),
                    );
                }
        }
    }

    // 5. Camera frustum clipping & out-of-view entity check
    let cam = scene.active_camera();
    let vp = cam.view_proj(16.0 / 9.0);
    for (eid, name, tags, b, _, _) in &all_boxes {
        if is_env_or_floor(tags) || (b.size().y < 0.05 && b.max.y < cam.position.y - 0.15) {
            continue;
        }
        match classify_aabb_in_frustum(vp, b) {
            FrustumStatus::OutOfView => {
                score -= 6;
                push_issue(
                    &mut issues,
                    "warning",
                    "camera_out_of_view",
                    Some(eid.0),
                    format!("'{name}' (#{eid}) lies completely outside the active camera frustum"),
                    Some(j_obj(&[
                        ("aabb_min", j_f3(b.min.to_array())),
                        ("aabb_max", j_f3(b.max.to_array())),
                    ])),
                    "Call camera_frame_targets or ai_autofix_scene to frame visible hero entities".into(),
                );
            }
            FrustumStatus::NearClipped => {
                score -= 8;
                push_issue(
                    &mut issues,
                    "warning",
                    "camera_near_clip",
                    Some(eid.0),
                    format!("'{name}' (#{eid}) intersects the active camera near clipping plane"),
                    Some(j_obj(&[("camera_near", Value::from(scene.active_camera().near))])),
                    "Pull active camera back or call camera_frame_targets".into(),
                );
            }
            FrustumStatus::Visible => {}
        }
    }

    // 6. Lighting presence & exposure sanity check (unit-aware physical radiometric energy!)
    let active_lights: Vec<&Light> = scene
        .lights
        .values()
        .filter(|l| l.enabled && l.intensity > 0.0)
        .collect();
    let total_light_intensity: f32 = active_lights
        .iter()
        .map(|l| l.effective_radiometric_intensity())
        .sum();
    let has_physical_dome = env_has_physical_dome(&scene.environment);
    if active_lights.is_empty() && !has_physical_dome {
        score -= 15;
        push_issue(
            &mut issues,
            "warning",
            "lighting",
            None,
            "Scene has zero enabled lights".into(),
            Some(j_obj(&[("active_lights", Value::from(0u32))])),
            "Add a directional key light via light_create or run ai_autofix_scene".into(),
        );
    } else if scene.environment.exposure < 0.2
        || (total_light_intensity < 0.15 && scene.environment.ambient_intensity < 0.1)
    {
        score -= 10;
        push_issue(
            &mut issues,
            "warning",
            "lighting_dark",
            None,
            format!(
                "Scene lighting/exposure is severely dark (exposure={:.2}, total_intensity={:.2})",
                scene.environment.exposure, total_light_intensity
            ),
            Some(j_obj(&[
                ("exposure", Value::from(scene.environment.exposure)),
                ("total_light_intensity", Value::from(total_light_intensity)),
                ("ambient_intensity", Value::from(scene.environment.ambient_intensity)),
            ])),
            "Raise environment exposure or light intensity".into(),
        );
    } else if scene.environment.exposure > 4.0 || total_light_intensity > 500.0 {
        score -= 10;
        push_issue(
            &mut issues,
            "warning",
            "lighting_overexposed",
            None,
            format!(
                "Scene lighting/exposure is severely overexposed (exposure={:.2}, total_intensity={:.2})",
                scene.environment.exposure, total_light_intensity
            ),
            Some(j_obj(&[
                ("exposure", Value::from(scene.environment.exposure)),
                ("total_light_intensity", Value::from(total_light_intensity)),
            ])),
            "Lower environment exposure or light intensity".into(),
        );
    }

    if let Some(lum) = exposure_lum {
        if lum < 0.08 {
            score -= 15;
            push_issue(
                &mut issues,
                "warning",
                "exposure",
                None,
                format!("Rendered viewport is severely underexposed (mean luminance={lum:.3})"),
                Some(j_obj(&[("mean_luminance", Value::from(lum))])),
                "Increase light intensity or environment exposure".into(),
            );
        } else if lum > 0.88 {
            score -= 10;
            push_issue(
                &mut issues,
                "warning",
                "exposure",
                None,
                format!("Rendered viewport is overexposed/clipped (mean luminance={lum:.3})"),
                Some(j_obj(&[("mean_luminance", Value::from(lum))])),
                "Lower environment exposure or directional light intensity".into(),
            );
        }
    }

    let clamped = score.clamp(0, 100);
    let issues_val = serde_json::to_value(&issues).unwrap_or(Value::Array(Vec::new()));
    j_obj(&[
        ("quality_score", Value::from(clamped)),
        ("passed", Value::Bool(clamped >= 80 && !has_error)),
        ("entity_count", Value::from(scene.entities.len())),
        ("total_triangles", Value::from(scene.total_triangles())),
        ("active_lights", Value::from(active_lights.len())),
        ("mean_luminance", exposure_lum.map(Value::from).unwrap_or(Value::Null)),
        ("broadphase_overlaps", Value::from(broadphase_overlaps)),
        ("assembly_exempt_overlaps", Value::from(assembly_contacts)),
        ("narrowphase_eliminated", Value::from(narrowphase_eliminated)),
        ("issue_count", Value::from(issues.len())),
        ("issues", issues_val),
        ("topology_per_entity", Value::Array(topology_per_entity)),
    ])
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
                            if opts.recompute_normals {
                                asset.mesh.recompute_normals();
                            } else {
                                // Preserve authored/custom smooth normals; only repair non-finite/zero normals
                                for v in &mut asset.mesh.vertices {
                                    let n = Vec3::from_array(v.normal);
                                    if !n.is_finite() || n.length_squared() < 1e-8 {
                                        v.normal = [0.0, 1.0, 0.0];
                                    }
                                }
                            }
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

        // Build local BVH cache once for exact grounding & narrow-phase overlap separation
        let bvh_cache = build_scene_bvh_cache(&staged);

        // 3. Ground floating ungrounded entities (lowest first; respects ceiling/pendant/parent support!)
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
            for i in 1..candidates.len() {
                let mut j = i;
                while j > 0
                    && candidates[j - 1]
                        .2
                        .total_cmp(&candidates[j].2)
                        .then_with(|| candidates[j - 1].0.cmp(&candidates[j].0))
                        .is_gt()
                {
                    candidates.swap(j - 1, j);
                    j -= 1;
                }
            }

            for (eid, name, _) in candidates {
                let all_boxes: Vec<(EntityId, String, Vec<String>, Aabb, Mat4, Mat4)> = staged
                    .entities
                    .values()
                    .filter(|e| staged.is_effectively_visible(e.id) && e.mesh_id.is_some())
                    .filter_map(|e| {
                        let world = staged.world_matrix(e.id);
                        let inv = if world.determinant().abs() > 1e-10 {
                            world.inverse()
                        } else {
                            Mat4::IDENTITY
                        };
                        staged
                            .world_aabb(e.id)
                            .filter(aabb_is_finite)
                            .map(|b| (e.id, e.name.clone(), e.tags.clone(), b, world, inv))
                    })
                    .collect();
                let Some(cur_box) = staged.world_aabb(eid).filter(aabb_is_finite) else {
                    continue;
                };
                if has_overhead_or_parent_support(&staged, eid, &name, &cur_box, &all_boxes, &bvh_cache) {
                    continue;
                }
                let support_y = compute_support_y_bvh(&staged, eid, &cur_box, &all_boxes, &bvh_cache);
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

        // 4. Separate genuine narrow-phase penetrations using MTV (iteratively up to 6 passes)
        if opts.fix_overlaps {
            let margin = 0.008_f32;
            for _pass in 0..6 {
                let overlaps = staged.check_overlaps(0.005, true);
                if overlaps.is_empty() {
                    break;
                }
                let mut moved_any = false;
                for ov in overlaps {
                    if ov.penetration_depth > opts.max_penetration_separation
                        || is_assembly_contact_exempt(&staged, ov.entity_a, ov.entity_b)
                    {
                        continue;
                    }
                    let (truly_penetrates, _) =
                        narrowphase_pair_penetrates(&staged, ov.entity_a, ov.entity_b, &bvh_cache, 0.002);
                    if !truly_penetrates {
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

        // 5. Restore balanced lighting if dark/missing or overexposed (preserve HDRI & physical sky domes!)
        if opts.fix_lighting {
            let active_lights = staged
                .lights
                .values()
                .filter(|l| l.enabled && l.intensity > 0.0)
                .count();
            if active_lights == 0 && !env_has_physical_dome(&staged.environment) {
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

/// Deterministic Design-for-Manufacturing (DFM / 3D-Printing) critique:
/// checks disconnected shells, thin walls (`2*V/A`), >45° unsupported overhangs, and tall instability.
#[inline(never)]
fn run_dfm_checks(
    scene: &bary_scene::Scene,
    eid: EntityId,
    name: &str,
    mesh: &bary_geo::TriMesh,
    watertight: bool,
    issues: &mut Vec<AuditIssue>,
) {
    let mut push_dfm = |category: &'static str, msg: String, sug: &'static str| {
        push_issue(issues, "info", category, Some(eid.0), msg, None, sug.into());
    };

    let shells = mesh.connected_component_count();
    if shells > 1 {
        push_dfm(
            "dfm_disconnected_shells",
            format!("'{name}' (#{eid}) contains {shells} disconnected shells in one part"),
            "Boolean-union overlapping shells or split into separate named parts",
        );
    }

    let wm = mesh.transformed(scene.world_matrix(eid));
    let aabb = wm.compute_aabb();
    if !aabb.is_valid() {
        return;
    }
    let sz = aabb.size();
    let max_dim = sz.max_element();
    if max_dim < 1e-6 {
        return;
    }

    let mut total_area = 0.0f64;
    let mut overhang_area = 0.0f64;
    let bed_y = aabb.min.y + max_dim * 0.005 + 1e-4;
    let verts = &wm.vertices;
    for t in wm.indices.chunks_exact(3) {
        let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
            continue;
        }
        let (p0, p1, p2) = (verts[i0].pos(), verts[i1].pos(), verts[i2].pos());
        let cross = (p1 - p0).cross(p2 - p0);
        let len = cross.length();
        if len < 1e-10 {
            continue;
        }
        let area = 0.5 * len as f64;
        total_area += area;
        let ny = cross.y / len;
        let cy = (p0.y + p1.y + p2.y) * (1.0 / 3.0);
        if ny < -std::f32::consts::FRAC_1_SQRT_2 && cy > bed_y {
            overhang_area += area;
        }
    }

    if watertight && total_area > 1e-10 {
        let vol = wm.signed_volume().abs();
        let wall_proxy = (2.0 * vol / total_area) as f32;
        if wall_proxy < 0.0008 || (wall_proxy / max_dim) < 0.012 {
            push_dfm(
                "dfm_thin_wall",
                format!("'{name}' (#{eid}) has thin wall proxy {wall_proxy:.4}m (slender < 1.2% of span or < 0.8mm)"),
                "Thicken walls above 0.8mm / 1.5% span for reliable 3D printing",
            );
        }
    }

    if total_area > 1e-10 && (overhang_area / total_area) > 0.12 {
        let pct = (overhang_area / total_area) * 100.0;
        push_dfm(
            "dfm_overhang_45deg",
            format!("'{name}' (#{eid}) has {pct:.1}% surface area in >45° unsupported overhangs"),
            "Add 45° chamfers, re-orient part flat on build plate, or enable print supports",
        );
    }

    let base_min = sz.x.min(sz.z);
    if base_min > 1e-5 && (sz.y / base_min) > 6.0 {
        push_dfm(
            "dfm_tall_unstable",
            format!("'{name}' (#{eid}) is tall/unstable (aspect {:.1}:1 height/base)", sz.y / base_min),
            "Lay part horizontally on build plate or add a wider base flange/brim",
        );
    }
}

#[cfg(test)]
mod dfm_tests {
    use super::*;
    use crate::state::NullViewportBackend;
    use bary_command::CommandEngine;
    use bary_geo::PrimitiveSpec;
    use bary_math::{Mat4, Transform, Vec3};
    use bary_scene::{Entity, Scene};
    use std::sync::{Arc, Mutex};

    #[test]
    fn dfm_audit_catches_thin_wall_overhang_disconnected_shells_and_tall_aspect() {
        let mut scene = Scene::new_empty("DfmTest");
        // 1. Paper-thin wall (1.0 x 1.0 x 0.004m => wall_proxy ~ 0.004 < 1.2% of 1.0m)
        scene.create_primitive_entity(
            "ThinWall",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 0.004] },
            Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
            None,
            vec![],
        );
        // 2. Inverted wide mushroom cap overhang + 2 disconnected shells
        let mut cap = PrimitiveSpec::Cube { size: [0.1, 0.2, 0.1] }.build();
        cap.append(
            &PrimitiveSpec::Cube { size: [1.2, 0.08, 1.2] }
                .build()
                .transformed(Mat4::from_translation(Vec3::new(0.0, 0.14, 0.0))),
        );
        let mid_cap = scene.add_mesh("OverhangCap", cap);
        let eid_cap = scene.alloc_entity_id();
        scene.entities.insert(
            eid_cap,
            Entity {
                id: eid_cap,
                name: "OverhangCap".into(),
                parent: None,
                transform: Transform::from_translation(Vec3::new(3.0, 0.1, 0.0)),
                mesh_id: Some(mid_cap),
                material_id: None,
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: Value::Null,
            },
        );
        // 3. Tall unstable pillar (0.1 x 1.0 x 0.1 => 10:1)
        scene.create_primitive_entity(
            "TallPillar",
            PrimitiveSpec::Cube { size: [0.1, 1.0, 0.1] },
            Transform::from_translation(Vec3::new(-3.0, 0.5, 0.0)),
            None,
            vec![],
        );

        let shared = SharedEngine::new(
            Arc::new(Mutex::new(CommandEngine::new(scene))),
            Arc::new(NullViewportBackend),
            None,
        );
        let rep = run_scene_audit(&shared, false).expect("audit");
        let cats: Vec<&str> = rep["issues"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["category"].as_str())
            .collect();
        assert!(cats.contains(&"dfm_thin_wall"), "missing dfm_thin_wall in {cats:?}");
        assert!(cats.contains(&"dfm_overhang_45deg"), "missing dfm_overhang_45deg in {cats:?}");
        assert!(cats.contains(&"dfm_disconnected_shells"), "missing dfm_disconnected_shells in {cats:?}");
        assert!(cats.contains(&"dfm_tall_unstable"), "missing dfm_tall_unstable in {cats:?}");
    }

    #[test]
    fn audit_and_autofix_respect_physical_light_units_hdri_dome_and_ortho_reframe() {
        // 1. Physical Watts / Candela lights (> 500 raw) must NOT trigger false lighting_overexposed!
        let mut scene = Scene::new_empty("PhysicalUnitsAudit");
        scene.lights.clear();
        scene.create_primitive_entity(
            "Hero",
            PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] },
            Transform::from_translation(Vec3::new(0.0, 0.5, 0.0)),
            None,
            vec![],
        );
        let lid = scene.alloc_light_id();
        let mut bulb = Light::point(lid, "Bulb800cd", Vec3::new(2.0, 3.0, 2.0), [1.0, 0.98, 0.95], 800.0, 25.0);
        bulb.unit = bary_scene::LightUnit::Candela; // radiometric = 800 / 683 ≈ 1.17 W/sr
        scene.lights.insert(lid, bulb);
        let rep = audit_scene_snapshot(&scene, None);
        let cats: Vec<&str> = rep["issues"].as_array().unwrap().iter().filter_map(|i| i["category"].as_str()).collect();
        assert!(!cats.contains(&"lighting_overexposed"), "800 cd bulb must not trigger lighting_overexposed: {cats:?}");

        // 2. Pure HDRI panorama scene (0 analytic lights) must NOT trigger lighting warning or AutofixSunKey injection
        scene.lights.clear();
        scene.environment.sky_model = bary_scene::SkyModel::BlackStudio;
        scene.environment.ambient_intensity = 1.0;
        scene.environment.hdri_path = Some("studio_4k.hdr".into());
        let hdri_rep = audit_scene_snapshot(&scene, None);
        let h_cats: Vec<&str> = hdri_rep["issues"].as_array().unwrap().iter().filter_map(|i| i["category"].as_str()).collect();
        assert!(!h_cats.contains(&"lighting"), "HDRI panorama must not trigger missing light warning: {h_cats:?}");

        // 3. Orthographic camera with tiny ortho_half_height clipping an off-center hero gets reframed cleanly by ai_autofix_scene!
        scene.create_primitive_entity(
            "SideTower",
            PrimitiveSpec::Cube { size: [1.0, 2.0, 1.0] },
            Transform::from_translation(Vec3::new(3.5, 1.0, 0.0)),
            None,
            vec![],
        );
        scene.active_camera_mut().ortho_half_height = 0.15;
        let shared = SharedEngine::new(
            Arc::new(Mutex::new(CommandEngine::new(scene))),
            Arc::new(NullViewportBackend),
            None,
        );
        let _ = run_scene_autofix(&shared, AutofixOptions::default()).expect("autofix");
        let eng = shared.engine.lock().unwrap();
        assert_eq!(eng.scene().lights.len(), 0, "autofix must not inject AutofixSunKey over HDRI panorama");
        assert!(
            eng.scene().active_camera().ortho_half_height > 2.5,
            "autofix must enlarge ortho_half_height when reframing orthographic camera, got {}",
            eng.scene().active_camera().ortho_half_height
        );
    }
}

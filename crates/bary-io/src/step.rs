//! Pure-Rust ISO 10303-21 STEP AP214 (`.step` / `.stp`) CAD Solid Exporter.
//! Exports every visible scene mesh as a spec-compliant `FACETED_BREP` / `CLOSED_SHELL`
//! (valid `FACE` + `FACE_OUTER_BOUND` + `POLY_LOOP` + shared `CARTESIAN_POINT` in millimeters)
//! with automatic O(T) coplanar convex-quad merging and ISO 10303-214 `COLOUR_RGB` / `STYLED_ITEM`
//! PBR material presentation so FreeCAD, Fusion 360, SolidWorks, Rhino, and OpenCASCADE
//! open Bary CAD assemblies with clean planar faces and full material colors!

use crate::IoError;
use bary_geo::SpatialGridIndex;
use bary_math::{Mat4, Vec3};
use bary_scene::{EntityId, MaterialId, Scene};
use std::fmt::{self, Write as _};
use std::path::Path;

struct StepBuilder {
    next_id: usize,
    body: String,
    /// Maps 1-micron quantized millimeter coords -> `dense_pt_idx`.
    point_cache: SpatialGridIndex,
    point_step_ids: Vec<usize>,
}

impl StepBuilder {
    fn new() -> Self {
        Self {
            next_id: 1,
            body: String::with_capacity(16 * 1024),
            point_cache: SpatialGridIndex::new(),
            point_step_ids: Vec::new(),
        }
    }

    #[inline(never)]
    fn emit_fmt(&mut self, args: fmt::Arguments<'_>) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let _ = writeln!(self.body, "#{id}={args};");
        id
    }

    fn emit(&mut self, expr: &str) -> usize {
        self.emit_fmt(format_args!("{expr}"))
    }

    fn point_mm(&mut self, x: f64, y: f64, z: f64) -> u32 {
        // Quantize to 0.001 mm (1 micron) for shared-vertex watertight topology
        let q = (
            (x * 1000.0).round() as i64,
            (y * 1000.0).round() as i64,
            (z * 1000.0).round() as i64,
        );
        let (idx, inserted) = self.point_cache.entry_or_insert(q, self.point_step_ids.len());
        if inserted {
            let id = self.emit_fmt(format_args!("CARTESIAN_POINT('',({x:.4},{y:.4},{z:.4}))"));
            self.point_step_ids.push(id);
        }
        idx as u32
    }

    /// Emit an ISO 10303-214 `PRESENTATION_STYLE_ASSIGNMENT` for a PBR RGB color (`0..=1`)
    /// and optional transparency (`0..=0.98`) via `SURFACE_STYLE_TRANSPARENT`.
    fn emit_color_style(&mut self, name: &str, rgb: [f32; 3], transparency: f32) -> usize {
        let r = rgb[0].clamp(0.0, 1.0);
        let g = rgb[1].clamp(0.0, 1.0);
        let b = rgb[2].clamp(0.0, 1.0);
        let col = self.emit_fmt(format_args!("COLOUR_RGB('{name}',{r:.4},{g:.4},{b:.4})"));
        let fasc = self.emit_fmt(format_args!("FILL_AREA_STYLE_COLOUR('',#{col})"));
        let fas = self.emit_fmt(format_args!("FILL_AREA_STYLE('',(#{fasc}))"));
        let ssfa = self.emit_fmt(format_args!("SURFACE_STYLE_FILL_AREA(#{fas})"));
        let sss = if transparency.is_finite() && transparency > 0.02 {
            let t = transparency.clamp(0.0, 0.98);
            let sst = self.emit_fmt(format_args!("SURFACE_STYLE_TRANSPARENT({t:.4})"));
            let ssrp = self.emit_fmt(format_args!(
                "SURFACE_STYLE_RENDERING_WITH_PROPERTIES(.CONSTANT_SHADING.,#{col},(#{sst}))"
            ));
            self.emit_fmt(format_args!("SURFACE_SIDE_STYLE('',(#{ssfa},#{ssrp}))"))
        } else {
            self.emit_fmt(format_args!("SURFACE_SIDE_STYLE('',(#{ssfa}))"))
        };
        let ssu = self.emit_fmt(format_args!("SURFACE_STYLE_USAGE(.BOTH.,#{sss})"));
        self.emit_fmt(format_args!("PRESENTATION_STYLE_ASSIGNMENT((#{ssu}))"))
    }

    #[inline(never)]
    fn emit_mesh_brep(&mut self, ename: &str, wm: &bary_geo::TriMesh, ref_buf: &mut String) -> Option<usize> {
        if wm.indices.len() < 3 {
            return None;
        }
        // Reset per-part vertex cache so each shared/local PRODUCT has independent watertight vertices
        self.point_cache.clear();
        self.point_step_ids.clear();

        // 1. Collect deduplicated watertight triangles in CAD millimeter space (Z-up: x, -z, y)
        let mut tris: Vec<StepTri> = Vec::with_capacity(wm.indices.len() / 3);
        let vlen = wm.vertices.len();
        for tri in wm.indices.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= vlen || i1 >= vlen || i2 >= vlen {
                continue;
            }
            let p0 = wm.vertices[i0].pos();
            let p1 = wm.vertices[i1].pos();
            let p2 = wm.vertices[i2].pos();
            let raw_n = (p1 - p0).cross(p2 - p0);
            let n_len2 = raw_n.length_squared();
            if n_len2 < 1e-12 {
                continue;
            }
            let v0 = self.point_mm(p0.x as f64 * 1000.0, -p0.z as f64 * 1000.0, p0.y as f64 * 1000.0);
            let v1 = self.point_mm(p1.x as f64 * 1000.0, -p1.z as f64 * 1000.0, p1.y as f64 * 1000.0);
            let v2 = self.point_mm(p2.x as f64 * 1000.0, -p2.z as f64 * 1000.0, p2.y as f64 * 1000.0);
            if v0 == v1 || v1 == v2 || v2 == v0 {
                continue;
            }
            tris.push(StepTri {
                v: [v0, v1, v2],
                p: [p0, p1, p2],
                n: raw_n / n_len2.sqrt(),
            });
        }
        if tris.is_empty() {
            return None;
        }

        // 2. O(T) zero-HashMap half-edge index for coplanar adjacent triangle -> convex quad merging
        let num_pts = self.point_step_ids.len();
        let mut head = vec![u32::MAX; num_pts];
        let mut edges: Vec<(u32, u32, u8, u32)> = Vec::with_capacity(tris.len() * 3);
        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3u8 {
                let u = t.v[k as usize] as usize;
                let v = t.v[((k + 1) % 3) as usize];
                let ei = edges.len() as u32;
                edges.push((v, ti as u32, k, head[u]));
                head[u] = ei;
            }
        }

        let mut merged = vec![false; tris.len()];
        let mut face_ids = Vec::with_capacity(tris.len());
        for ti in 0..tris.len() {
            if merged[ti] {
                continue;
            }
            merged[ti] = true;
            let t1 = &tris[ti];
            let mut quad_v: Option<[u32; 4]> = None;

            'find_pair: for k1 in 0..3usize {
                let a = t1.v[k1];
                let b = t1.v[(k1 + 1) % 3];
                let c1 = t1.v[(k1 + 2) % 3];
                let mut cur = head[b as usize];
                while cur != u32::MAX {
                    let (e_end, tj_u, k2_u, nxt) = edges[cur as usize];
                    cur = nxt;
                    let tj = tj_u as usize;
                    if e_end == a && tj != ti && !merged[tj] {
                        let t2 = &tris[tj];
                        if t1.n.dot(t2.n) > 0.9999 {
                            let k2 = k2_u as usize;
                            let c2 = t2.v[(k2 + 2) % 3];
                            if c2 != c1 {
                                let q_pts = [
                                    t1.p[k1],
                                    t2.p[(k2 + 2) % 3],
                                    t1.p[(k1 + 1) % 3],
                                    t1.p[(k1 + 2) % 3],
                                ];
                                if quad_is_strictly_convex(q_pts, t1.n) {
                                    merged[tj] = true;
                                    quad_v = Some([a, c2, b, c1]);
                                    break 'find_pair;
                                }
                            }
                        }
                    }
                }
            }

            let ploop = if let Some([q0, q1, q2, q3]) = quad_v {
                let (s0, s1, s2, s3) = (
                    self.point_step_ids[q0 as usize],
                    self.point_step_ids[q1 as usize],
                    self.point_step_ids[q2 as usize],
                    self.point_step_ids[q3 as usize],
                );
                self.emit_fmt(format_args!("POLY_LOOP('',(#{s0},#{s1},#{s2},#{s3}))"))
            } else {
                let (s0, s1, s2) = (
                    self.point_step_ids[t1.v[0] as usize],
                    self.point_step_ids[t1.v[1] as usize],
                    self.point_step_ids[t1.v[2] as usize],
                );
                self.emit_fmt(format_args!("POLY_LOOP('',(#{s0},#{s1},#{s2}))"))
            };
            let bound = self.emit_fmt(format_args!("FACE_OUTER_BOUND('',#{ploop},.T.)"));
            let face = self.emit_fmt(format_args!("FACE('',(#{bound}))"));
            face_ids.push(face);
        }

        if face_ids.is_empty() {
            return None;
        }
        join_step_refs(ref_buf, &face_ids);
        let shell = self.emit_fmt(format_args!("CLOSED_SHELL('',({ref_buf}))"));
        Some(self.emit_fmt(format_args!("FACETED_BREP('{ename}',#{shell})")))
    }

    #[inline(never)]
    fn emit_product_def(
        &mut self,
        name: &str,
        suffix: Option<usize>,
        prod_ctx: usize,
        pdc: usize,
    ) -> (usize, usize) {
        let prod = match suffix {
            Some(i) => self.emit_fmt(format_args!("PRODUCT('{name}_{i}','{name}','',(#{prod_ctx}))")),
            None => self.emit_fmt(format_args!("PRODUCT('{name}','{name}','Generated by Bary CAD Engine',(#{prod_ctx}))")),
        };
        let pdf = self.emit_fmt(format_args!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
        let pd = self.emit_fmt(format_args!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
        let pds = self.emit_fmt(format_args!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
        (pd, pds)
    }

    #[inline(never)]
    fn emit_presentation(&mut self, styled_items: &[usize], geom_ctx: usize, ref_buf: &mut String) {
        if !styled_items.is_empty() {
            join_step_refs(ref_buf, styled_items);
            let _ = self.emit_fmt(format_args!(
                "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({ref_buf}),#{geom_ctx})"
            ));
        }
    }

    #[inline(never)]
    fn emit_placement_y_up_m(&mut self, name: &str, m: Mat4) -> usize {
        // Convert Bary Y-up meters rigid frame -> CAD Z-up millimeters `AXIS2_PLACEMENT_3D`:
        // R_y2z(v) = (v.x, -v.z, v.y); local CAD +X = R_y2z(col_x), local CAD +Z = R_y2z(col_y).
        let t = m.w_axis.truncate();
        let cx = m.x_axis.truncate().normalize_or(Vec3::X);
        let cy = m.y_axis.truncate().normalize_or(Vec3::Y);
        let ox = t.x as f64 * 1000.0;
        let oy = -t.z as f64 * 1000.0;
        let oz = t.y as f64 * 1000.0;
        let pt = self.emit_fmt(format_args!("CARTESIAN_POINT('',({ox:.4},{oy:.4},{oz:.4}))"));
        let z_dir = self.emit_fmt(format_args!(
            "DIRECTION('',({:.6},{:.6},{:.6}))",
            cy.x as f64, -cy.z as f64, cy.y as f64
        ));
        let x_dir = self.emit_fmt(format_args!(
            "DIRECTION('',({:.6},{:.6},{:.6}))",
            cx.x as f64, -cx.z as f64, cx.y as f64
        ));
        self.emit_fmt(format_args!("AXIS2_PLACEMENT_3D('{name}',#{pt},#{z_dir},#{x_dir})"))
    }
}

/// Returns `true` iff `m`'s upper-3x3 is a proper rigid orthonormal rotation (`det ≈ +1`, unit orthogonal axes),
/// making it lossless under ISO 10303-42 `AXIS2_PLACEMENT_3D` rigid assembly instancing.
fn is_rigid_proper_transform(m: Mat4) -> bool {
    if !m.is_finite() {
        return false;
    }
    let cx = m.x_axis.truncate();
    let cy = m.y_axis.truncate();
    let cz = m.z_axis.truncate();
    (cx.length_squared() - 1.0).abs() < 1e-3
        && (cy.length_squared() - 1.0).abs() < 1e-3
        && (cz.length_squared() - 1.0).abs() < 1e-3
        && cx.dot(cy).abs() < 1e-3
        && cy.dot(cz).abs() < 1e-3
        && cz.dot(cx).abs() < 1e-3
        && (m.determinant() - 1.0).abs() < 1e-3
}

fn sanitize_step_str(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

struct StepTri {
    v: [u32; 3], // dense point indices into StepBuilder::point_step_ids
    p: [Vec3; 3],
    n: Vec3,
}

fn join_step_refs(buf: &mut String, ids: &[usize]) {
    buf.clear();
    for (idx, id) in ids.iter().enumerate() {
        if idx > 0 {
            buf.push(',');
        }
        let _ = write!(buf, "#{id}");
    }
}

#[inline]
fn quad_is_strictly_convex(q: [Vec3; 4], n: Vec3) -> bool {
    for k in 0..4 {
        let a = q[k];
        let b = q[(k + 1) & 3];
        let c = q[(k + 2) & 3];
        if (b - a).cross(c - b).dot(n) <= 1e-10 {
            return false;
        }
    }
    true
}

/// Export all visible meshes in `scene` to an ISO-10303-21 STEP AP214 ASCII string (in mm),
/// with O(T) coplanar convex-quad merging and AP214 `COLOUR_RGB` / `STYLED_ITEM` PBR colors.
#[inline(never)]
pub fn export_step_string(scene: &Scene) -> String {
    let mut sb = StepBuilder::new();

    // Standard AP214 product & geometric representation context (millimeters)
    let app_ctx = sb.emit("APPLICATION_CONTEXT('core data for automotive mechanical design processes')");
    let _ = sb.emit_fmt(format_args!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app_ctx})"
    ));
    let prod_ctx = sb.emit_fmt(format_args!("PRODUCT_CONTEXT('',#{app_ctx},'mechanical')"));
    let name_clean = sanitize_step_str(&scene.name);
    let pdc = sb.emit_fmt(format_args!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app_ctx},'design')"));
    let (pd, pds) = sb.emit_product_def(&name_clean, None, prod_ctx, pdc);

    let len_unit = sb.emit("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let ang_unit = sb.emit("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let sol_unit = sb.emit("(NAMED_UNIT(*)SOLID_ANGLE_UNIT()SI_UNIT($,.STERADIAN.))");
    let unc = sb.emit_fmt(format_args!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-03),#{len_unit},'distance_accuracy_value','confusion accuracy')"
    ));
    let geom_ctx = sb.emit_fmt(format_args!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{unc}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{len_unit},#{ang_unit},#{sol_unit}))REPRESENTATION_CONTEXT('Bary','3D'))"
    ));

    let origin = sb.emit("CARTESIAN_POINT('',(0.,0.,0.))");
    let z_dir = sb.emit("DIRECTION('',(0.,0.,1.))");
    let x_dir = sb.emit("DIRECTION('',(1.,0.,0.))");
    let axis = sb.emit_fmt(format_args!("AXIS2_PLACEMENT_3D('',#{origin},#{z_dir},#{x_dir})"));

    let mut style_cache: Vec<u64> = Vec::new(); // stride 2: [mat_key, psa_id]
    let mut ref_buf = String::new();

    // Collect all visible mesh EntityIds (reuses Vec<EntityId> -> zero extra Vec monomorphization)
    let mut visible_eids: Vec<EntityId> = Vec::new();
    for (&eid, ent) in &scene.entities {
        if scene.is_effectively_visible(eid)
            && let Some(mid) = ent.mesh_id
            && scene.meshes.get(&mid).is_some_and(|a| a.mesh.indices.len() >= 3)
        {
            visible_eids.push(eid);
        }
    }

    let mat_key = |m: Option<MaterialId>| m.map_or(u64::MAX, |id| id.0);
    let mut get_style = |sb: &mut StepBuilder, mat_id: Option<MaterialId>| -> usize {
        let mk = mat_key(mat_id);
        for pair in style_cache.chunks_exact(2) {
            if pair[0] == mk {
                return pair[1] as usize;
            }
        }
        let (mname, rgb, trans) = mat_id
            .and_then(|id| scene.materials.get(&id))
            .map(|m| {
                let alpha_tr = if m.base_color[3].is_finite() {
                    1.0 - m.base_color[3].clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let tr = if m.transmission.is_finite() {
                    m.transmission.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (
                    sanitize_step_str(&m.name),
                    [m.base_color[0], m.base_color[1], m.base_color[2]],
                    alpha_tr.max(tr),
                )
            })
            .unwrap_or_else(|| ("DefaultClay".to_string(), [0.72, 0.75, 0.80], 0.0));
        let psa = sb.emit_color_style(&mname, rgb, trans);
        style_cache.push(mk);
        style_cache.push(psa as u64);
        psa
    };

    if visible_eids.len() <= 1 {
        let mut brep_items: Vec<usize> = vec![axis];
        let mut styled_items: Vec<usize> = Vec::new();
        if let Some(&eid) = visible_eids.first()
            && let Some(ent) = scene.entities.get(&eid)
            && let Some(mid) = ent.mesh_id
            && let Some(asset) = scene.meshes.get(&mid)
        {
            let ename = sanitize_step_str(&ent.name);
            let wm = asset.mesh.transformed(scene.world_matrix(eid));
            if let Some(brep) = sb.emit_mesh_brep(&ename, &wm, &mut ref_buf) {
                brep_items.push(brep);
                let psa_id = get_style(&mut sb, ent.material_id);
                let styled = sb.emit_fmt(format_args!("STYLED_ITEM('',(#{psa_id}),#{brep})"));
                styled_items.push(styled);
            }
        }
        join_step_refs(&mut ref_buf, &brep_items);
        let shape_rep = sb.emit_fmt(format_args!(
            "FACETED_BREP_SHAPE_REPRESENTATION('{name_clean}',({ref_buf}),#{geom_ctx})"
        ));
        let _ = sb.emit_fmt(format_args!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{shape_rep})"));
        sb.emit_presentation(&styled_items, geom_ctx, &mut ref_buf);
    } else {
        // Multi-part ISO 10303-214 Assembly: root SHAPE_REPRESENTATION + per-part PRODUCTs
        // deduplicated across rigid (MeshId, MaterialId) occurrences via NAUO + AXIS2_PLACEMENT_3D.
        let root_shape_rep = sb.emit_fmt(format_args!(
            "SHAPE_REPRESENTATION('{name_clean}',(#{axis}),#{geom_ctx})"
        ));
        let _ = sb.emit_fmt(format_args!(
            "SHAPE_DEFINITION_REPRESENTATION(#{pds},#{root_shape_rep})"
        ));

        // Flat stride-4 cache of shared rigid parts: [mid.0, mat_key, part_pd, part_shape_rep]
        let mut shared_parts: Vec<u64> = Vec::new();
        let mut styled_items: Vec<usize> = Vec::new();

        for (occ_idx, &eid) in visible_eids.iter().enumerate() {
            let Some(ent) = scene.entities.get(&eid) else {
                continue;
            };
            let Some(mid) = ent.mesh_id else {
                continue;
            };
            let Some(asset) = scene.meshes.get(&mid) else {
                continue;
            };
            let ename = sanitize_step_str(&ent.name);
            let world_m = scene.world_matrix(eid);
            let rigid = is_rigid_proper_transform(world_m);
            let mk = mat_key(ent.material_id);
            let cached = if rigid {
                shared_parts
                    .chunks_exact(4)
                    .find(|c| c[0] == mid.0 && c[1] == mk)
                    .map(|c| (c[2] as usize, c[3] as usize))
            } else {
                None
            };
            let (part_pd, part_shape_rep) = if let Some(pair) = cached {
                pair
            } else {
                let baked = (!rigid).then(|| asset.mesh.transformed(world_m));
                let mesh_ref = baked.as_ref().unwrap_or(&asset.mesh);
                let part_label = if rigid && !asset.name.is_empty() {
                    sanitize_step_str(&asset.name)
                } else {
                    ename.clone()
                };
                let Some(brep) = sb.emit_mesh_brep(&part_label, mesh_ref, &mut ref_buf) else {
                    continue;
                };
                let psa_id = get_style(&mut sb, ent.material_id);
                let styled = sb.emit_fmt(format_args!("STYLED_ITEM('',(#{psa_id}),#{brep})"));
                styled_items.push(styled);

                let (p_pd, part_pds) = sb.emit_product_def(&part_label, Some(occ_idx), prod_ctx, pdc);
                let p_sr = sb.emit_fmt(format_args!(
                    "FACETED_BREP_SHAPE_REPRESENTATION('{part_label}',(#{axis},#{brep}),#{geom_ctx})"
                ));
                let _ = sb.emit_fmt(format_args!(
                    "SHAPE_DEFINITION_REPRESENTATION(#{part_pds},#{p_sr})"
                ));
                if rigid {
                    shared_parts.extend_from_slice(&[mid.0, mk, p_pd as u64, p_sr as u64]);
                }
                (p_pd, p_sr)
            };

            let inst_axis = if rigid {
                sb.emit_placement_y_up_m(&ename, world_m)
            } else {
                axis
            };
            let nauo = sb.emit_fmt(format_args!(
                "NEXT_ASSEMBLY_USAGE_OCCURRENCE('NAUO_{occ_idx}','{ename}','',#{pd},#{part_pd},$)"
            ));
            let nauo_pds = sb.emit_fmt(format_args!("PRODUCT_DEFINITION_SHAPE('','',#{nauo})"));
            let idt = sb.emit_fmt(format_args!(
                "ITEM_DEFINED_TRANSFORMATION('','',#{axis},#{inst_axis})"
            ));
            let srr = sb.emit_fmt(format_args!(
                "(REPRESENTATION_RELATIONSHIP('','',#{part_shape_rep},#{root_shape_rep})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{idt})SHAPE_REPRESENTATION_RELATIONSHIP())"
            ));
            let _ = sb.emit_fmt(format_args!(
                "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{srr},#{nauo_pds})"
            ));
        }

        sb.emit_presentation(&styled_items, geom_ctx, &mut ref_buf);
    }

    format!(
        "ISO-10303-21;\n\
         HEADER;\n\
         FILE_DESCRIPTION(('Bary Pure-Rust CAD STEP AP214 Export'),'2;1');\n\
         FILE_NAME('{name_clean}.step','2026-12-27T00:00:00',('Bary'),('Bary Lab'),'bary-io','Bary CAD','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\n\
         ENDSEC;\n\
         DATA;\n\
         {}\
         ENDSEC;\n\
         END-ISO-10303-21;\n",
        sb.body
    )
}

/// Write an ISO-10303-21 STEP AP214 `.step` / `.stp` file to disk.
pub fn export_step(scene: &Scene, path: impl AsRef<Path>) -> Result<(), IoError> {
    let content = export_step_string(scene);
    crate::write_file_ensuring_parent(path.as_ref(), content.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::PrimitiveSpec;
    use bary_math::Transform;
    use bary_scene::{MaterialId, PbrMaterial};

    #[test]
    fn step_ap214_merges_coplanar_quads_fixes_face_entity_and_exports_pbr_colors() {
        let mut scene = Scene::new_empty("ColoredCadAssembly");
        let mut red = PbrMaterial::default_clay(MaterialId(0), "AnodizedRed");
        red.base_color = [0.85, 0.12, 0.10, 1.0];
        let red_id = scene.add_material(red);

        let mut blue = PbrMaterial::default_clay(MaterialId(0), "CobaltBlue");
        blue.base_color = [0.10, 0.35, 0.90, 1.0];
        let blue_id = scene.add_material(blue);

        // Two cubes: 12 triangles each -> must merge to exact 6 quad POLY_LOOP faces each (12 total!)
        scene.create_primitive_entity(
            "housing_base",
            PrimitiveSpec::Cube { size: [1.0, 0.5, 1.0] },
            Transform::IDENTITY,
            Some(red_id),
            vec![],
        );
        scene.create_primitive_entity(
            "housing_cap",
            PrimitiveSpec::Cube { size: [0.8, 0.3, 0.8] },
            Transform::from_translation(Vec3::new(0.0, 0.6, 0.0)),
            Some(blue_id),
            vec![],
        );

        let step = export_step_string(&scene);
        // 1. Must NEVER emit invalid null-surface `FACE_SURFACE(...,$,...)`
        assert!(!step.contains("FACE_SURFACE"), "must emit valid FACE instead of null-surface FACE_SURFACE");
        assert_eq!(step.matches("=FACE(").count(), 12, "two cubes (24 tris) must merge cleanly to exact 12 quad FACEs");
        // Verify 4-vertex POLY_LOOPs (3 commas inside vertex list)
        let quad_loops = step
            .lines()
            .filter(|l| l.contains("=POLY_LOOP(") && l.matches('#').count() == 5)
            .count();
        assert_eq!(quad_loops, 12, "all 12 cube faces must be merged 4-vertex quad POLY_LOOPs");

        // 2. Verify ISO 10303-214 AP214 PBR material colors & styled presentation
        assert!(step.contains("COLOUR_RGB('AnodizedRed',0.8500,0.1200,0.1000)"));
        assert!(step.contains("COLOUR_RGB('CobaltBlue',0.1000,0.3500,0.9000)"));
        assert_eq!(step.matches("=STYLED_ITEM(").count(), 2);
        assert!(step.contains("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION("));
        // 3. Multi-part scene emits ISO 10303-214 assembly NAUO + CDSR hierarchy
        assert_eq!(step.matches("=NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 2);
        assert_eq!(step.matches("=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(").count(), 2);
    }

    #[test]
    fn step_ap214_multi_part_assembly_deduplicates_rigid_instances_via_nauo() {
        let mut scene = Scene::new_empty("BoltFlangeAssembly");
        let steel = scene.add_material(PbrMaterial::default_clay(MaterialId(0), "StainlessSteel"));
        let base_id = scene.create_primitive_entity(
            "flange_plate",
            PrimitiveSpec::Cube { size: [1.0, 0.1, 1.0] },
            Transform {
                translation: Vec3::ZERO,
                rotation: bary_math::Quat::IDENTITY,
                scale: Vec3::new(1.5, 1.0, 1.5), // non-uniform scale -> baked uniquely
            },
            Some(steel),
            vec![],
        );
        let _ = base_id;

        // 8 identical bolts sharing 1 MeshId under rigid rotations & translations -> MUST share 1 FACETED_BREP!
        let bolt0 = scene.create_primitive_entity(
            "bolt_0",
            PrimitiveSpec::Cube { size: [0.05, 0.12, 0.05] },
            Transform::from_translation(Vec3::new(0.4, 0.05, 0.0)),
            Some(steel),
            vec![],
        );
        let bolt_mid = scene.entities[&bolt0].mesh_id.unwrap();
        for i in 1..8usize {
            let ang = (i as f32) * std::f32::consts::TAU / 8.0;
            let eid = scene.alloc_entity_id();
            let mut ent = scene.entities[&bolt0].clone();
            ent.id = eid;
            ent.name = format!("bolt_{i}");
            ent.mesh_id = Some(bolt_mid);
            ent.transform = Transform {
                translation: Vec3::new(0.4 * ang.cos(), 0.05, 0.4 * ang.sin()),
                rotation: bary_math::Quat::from_rotation_y(ang),
                scale: Vec3::ONE,
            };
            scene.entities.insert(eid, ent);
        }

        let step = export_step_string(&scene);
        // 1 flange + 1 shared bolt = EXACTLY 2 FACETED_BREPs (instead of 9 duplicated solids!)
        assert_eq!(
            step.matches("=FACETED_BREP(").count(),
            2,
            "8 rigid bolts must share 1 FACETED_BREP alongside 1 scaled flange"
        );
        // 1 flange + 8 bolts = 9 assembly occurrences with rigid AXIS2_PLACEMENT_3D transforms
        assert_eq!(step.matches("=NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 9);
        assert_eq!(step.matches("=ITEM_DEFINED_TRANSFORMATION(").count(), 9);
        assert_eq!(step.matches("=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(").count(), 9);
    }

    #[test]
    fn step_ap214_exports_surface_style_transparent_for_glass_and_alpha_materials() {
        let mut scene = Scene::new_empty("OpticalLensAssembly");
        let mut crystal = PbrMaterial::default_clay(MaterialId(0), "SapphireCrystal");
        crystal.base_color = [0.95, 0.98, 1.0, 1.0];
        crystal.transmission = 0.92;
        let crystal_id = scene.add_material(crystal);

        let mut opaque = PbrMaterial::default_clay(MaterialId(0), "TitaniumBezel");
        opaque.base_color = [0.55, 0.56, 0.58, 1.0];
        let opaque_id = scene.add_material(opaque);

        scene.create_primitive_entity(
            "crystal",
            PrimitiveSpec::Cylinder { radius: 0.02, height: 0.003, segments: 16 },
            Transform::IDENTITY,
            Some(crystal_id),
            vec![],
        );
        scene.create_primitive_entity(
            "bezel",
            PrimitiveSpec::Cube { size: [0.05, 0.01, 0.05] },
            Transform::from_translation(Vec3::new(0.0, -0.01, 0.0)),
            Some(opaque_id),
            vec![],
        );

        let step = export_step_string(&scene);
        assert!(
            step.contains("SURFACE_STYLE_TRANSPARENT(0.9200)"),
            "transmissive crystal must emit ISO 10303-214 SURFACE_STYLE_TRANSPARENT"
        );
        assert!(
            step.contains("SURFACE_STYLE_RENDERING_WITH_PROPERTIES(.CONSTANT_SHADING.,"),
            "transparent style must attach SURFACE_STYLE_RENDERING_WITH_PROPERTIES"
        );
        assert_eq!(
            step.matches("SURFACE_STYLE_TRANSPARENT(").count(),
            1,
            "opaque titanium bezel must NOT emit transparency style"
        );
    }
}

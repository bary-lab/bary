//! Pure-CPU, zero-GPU dimensioned 4-view technical CAD SVG Blueprint exporter
//! (Front / Right / Top orthographic feature-edge drawings + Shaded Isometric 3D view + Title Block).

use crate::IoError;
use bary_math::{Aabb, Vec3};
use bary_scene::{EntityId, Scene};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

#[derive(Clone, Copy)]
struct WorldTri {
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    normal: Vec3,
    color: [f32; 3],
}

fn collect_world_scene(scene: &Scene) -> (Vec<WorldTri>, Aabb, usize) {
    let mut tris = Vec::new();
    let mut bounds = Aabb::EMPTY;
    let mut visible_entities = 0usize;

    let mut entity_ids: Vec<EntityId> = scene.entities.keys().copied().collect();
    entity_ids.sort_by_key(|e| e.0);

    for eid in entity_ids {
        if !scene.is_effectively_visible(eid) {
            continue;
        }
        let Some(ent) = scene.entities.get(&eid) else {
            continue;
        };
        let Some(mid) = ent.mesh_id else { continue };
        let Some(asset) = scene.meshes.get(&mid) else {
            continue;
        };
        visible_entities += 1;
        let col = ent
            .material_id
            .and_then(|id| scene.materials.get(&id))
            .map(|m| [m.base_color[0], m.base_color[1], m.base_color[2]])
            .unwrap_or([0.72, 0.76, 0.82]);
        let wm = asset.mesh.transformed(scene.world_matrix(eid));
        let v_len = wm.vertices.len();
        for t in wm.indices.chunks_exact(3) {
            let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
            if i0 >= v_len || i1 >= v_len || i2 >= v_len {
                continue;
            }
            let p0 = wm.vertices[i0].pos();
            let p1 = wm.vertices[i1].pos();
            let p2 = wm.vertices[i2].pos();
            if !p0.is_finite() || !p1.is_finite() || !p2.is_finite() {
                continue;
            }
            bounds.expand_point(p0);
            bounds.expand_point(p1);
            bounds.expand_point(p2);
            let raw = (p1 - p0).cross(p2 - p0);
            let len2 = raw.length_squared();
            if len2 < 1e-14 {
                continue;
            }
            tris.push(WorldTri {
                p0,
                p1,
                p2,
                normal: raw / len2.sqrt(),
                color: col,
            });
        }
    }
    if !bounds.min.is_finite() || !bounds.max.is_finite() {
        bounds = Aabb::new(Vec3::splat(-0.5), Vec3::splat(0.5));
    }
    (tris, bounds, visible_entities)
}

#[inline]
fn quant_key(p: Vec3) -> (i64, i64, i64) {
    (
        (p.x * 10_000.0).round() as i64,
        (p.y * 10_000.0).round() as i64,
        (p.z * 10_000.0).round() as i64,
    )
}

/// Extract sharp crease (> 28 deg), boundary, and view-silhouette edges for crisp CAD linework.
fn extract_feature_edges(tris: &[WorldTri], view_dir: Vec3) -> Vec<(Vec3, Vec3)> {
    type EdgeKey = ((i64, i64, i64), (i64, i64, i64));
    let mut map: HashMap<EdgeKey, (Vec3, Vec3, Vec3, Option<Vec3>)> =
        HashMap::with_capacity(tris.len());
    for tri in tris {
        for (a, b) in [(tri.p0, tri.p1), (tri.p1, tri.p2), (tri.p2, tri.p0)] {
            let ka = quant_key(a);
            let kb = quant_key(b);
            let key = if ka <= kb { (ka, kb) } else { (kb, ka) };
            map.entry(key)
                .and_modify(|e| {
                    if e.3.is_none() {
                        e.3 = Some(tri.normal);
                    }
                })
                .or_insert((a, b, tri.normal, None));
        }
    }
    let mut out = Vec::with_capacity(map.len() / 2);
    for (_, (a, b, n1, n2_opt)) in map {
        let keep = match n2_opt {
            None => true, // boundary edge
            Some(n2) => {
                let crease = n1.dot(n2) < 0.88; // > ~28 deg
                let sil = n1.dot(view_dir) * n2.dot(view_dir) <= 0.0;
                crease || sil
            }
        };
        if keep {
            out.push((a, b));
        }
    }
    out
}

fn fmt_dim(meters: f32) -> String {
    if meters.abs() < 1.0 {
        format!("{:.1} mm", meters * 1000.0)
    } else {
        format!("{:.3} m", meters)
    }
}

fn svg_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Generate a crisp 1400×920 4-view dimensioned CAD SVG blueprint string.
pub fn export_svg_blueprint_string(scene: &Scene) -> String {
    let (tris, bounds, ent_count) = collect_world_scene(scene);
    let center = bounds.center();
    let size = bounds.size();
    let max_dim = size.max_element().max(0.01);

    let mut svg = String::with_capacity(64 * 1024);
    svg.push_str(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1400 920" width="1400" height="920">
  <defs>
    <pattern id="cad-grid" width="20" height="20" patternUnits="userSpaceOnUse">
      <path d="M 20 0 L 0 0 0 20" fill="none" stroke="#182436" stroke-width="0.6"/>
    </pattern>
  </defs>
  <rect width="1400" height="920" fill="#0C1420"/>
  <rect x="20" y="20" width="1360" height="880" fill="url(#cad-grid)" stroke="#38BDF8" stroke-width="1.5"/>
  <line x1="700" y1="20" x2="700" y2="820" stroke="#223552" stroke-width="1.2" stroke-dasharray="6 4"/>
  <line x1="20" y1="420" x2="1380" y2="420" stroke="#223552" stroke-width="1.2" stroke-dasharray="6 4"/>
  <line x1="20" y1="820" x2="1380" y2="820" stroke="#38BDF8" stroke-width="1.4"/>
"##,
    );

    // Helper closure to project and emit orthographic viewports
    type OrthoViewSpec<'a> = (&'a str, f32, f32, Vec3, Vec3, Vec3, f32, f32);
    let views: [OrthoViewSpec<'_>; 3] = [
        (
            "FRONT ELEVATION (XY)",
            360.0,
            220.0,
            Vec3::X,
            Vec3::Y,
            Vec3::Z,
            size.x,
            size.y,
        ),
        (
            "RIGHT ELEVATION (ZY)",
            1040.0,
            220.0,
            Vec3::NEG_Z,
            Vec3::Y,
            Vec3::X,
            size.z,
            size.y,
        ),
        (
            "TOP PLAN (XZ)",
            360.0,
            620.0,
            Vec3::X,
            Vec3::NEG_Z,
            Vec3::Y,
            size.x,
            size.z,
        ),
    ];

    let scale = 250.0 / max_dim;

    for (title, cx, cy, right, up, view_dir, dim_w, dim_h) in views {
        let _ = writeln!(
            svg,
            "  <text x=\"{:.0}\" y=\"{:.0}\" fill=\"#7DD3FC\" font-family=\"monospace\" font-size=\"13\" font-weight=\"bold\">{title}</text>",
            cx - 320.0,
            cy - 175.0
        );
        let edges = extract_feature_edges(&tris, view_dir);
        svg.push_str("  <g stroke=\"#E0F2FE\" stroke-width=\"1.05\" stroke-linecap=\"round\" fill=\"none\" opacity=\"0.92\">\n");
        let step = (edges.len() / 6500).max(1);
        for &(a, b) in edges.iter().step_by(step) {
            let da = a - center;
            let db = b - center;
            let x1 = cx + da.dot(right) * scale;
            let y1 = cy - da.dot(up) * scale;
            let x2 = cx + db.dot(right) * scale;
            let y2 = cy - db.dot(up) * scale;
            if (x1 - x2).hypot(y1 - y2) < 0.35 {
                continue;
            }
            let _ = writeln!(
                svg,
                "    <line x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\"/>"
            );
        }
        svg.push_str("  </g>\n");

        // Dimension callouts (horizontal & vertical)
        let hw = dim_w * 0.5 * scale;
        let hh = dim_h * 0.5 * scale;
        let dim_y = cy + hh + 24.0;
        let dim_x = cx + hw + 26.0;
        let w_lbl = fmt_dim(dim_w);
        let h_lbl = fmt_dim(dim_h);
        let _ = writeln!(
            svg,
            "  <g stroke=\"#38BDF8\" stroke-width=\"1\" fill=\"#38BDF8\" font-family=\"monospace\" font-size=\"11\">\n\
             \x20   <line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\"/>\n\
             \x20   <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" stroke=\"none\">{w_lbl}</text>\n\
             \x20   <line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\"/>\n\
             \x20   <text x=\"{:.1}\" y=\"{:.1}\" stroke=\"none\">{h_lbl}</text>\n\
             \x20 </g>",
            cx - hw,
            dim_y,
            cx + hw,
            dim_y,
            cx,
            dim_y + 15.0,
            dim_x,
            cy - hh,
            dim_x,
            cy + hh,
            dim_x + 6.0,
            cy + 4.0
        );
    }

    // 4th Quadrant: Shaded Isometric 3D View (Painter's depth sort)
    let iso_cx = 1040.0f32;
    let iso_cy = 620.0f32;
    let iso_dir = Vec3::new(0.68, 0.50, 0.72).normalize();
    let iso_right = Vec3::Y.cross(iso_dir).normalize();
    let iso_up = iso_dir.cross(iso_right).normalize();
    let iso_scale = 230.0 / max_dim;
    let light_dir = Vec3::new(0.45, 0.80, 0.38).normalize();

    let _ = writeln!(
        svg,
        "  <text x=\"720\" y=\"445\" fill=\"#FBBF24\" font-family=\"monospace\" font-size=\"13\" font-weight=\"bold\">ISOMETRIC 3D SHADED</text>"
    );

    let mut iso_tris: Vec<(f32, &WorldTri)> = tris
        .iter()
        .filter(|t| t.normal.dot(iso_dir) > -0.05)
        .map(|t| {
            let mid = (t.p0 + t.p1 + t.p2) * (1.0 / 3.0) - center;
            (mid.dot(iso_dir), t)
        })
        .collect();
    iso_tris.sort_by(|a, b| a.0.total_cmp(&b.0));

    let tri_step = (iso_tris.len() / 5500).max(1);
    svg.push_str("  <g stroke=\"#0F172A\" stroke-width=\"0.25\">\n");
    for &(_, t) in iso_tris.iter().step_by(tri_step) {
        let mut pts = String::new();
        for p in [t.p0, t.p1, t.p2] {
            let d = p - center;
            let x = iso_cx + d.dot(iso_right) * iso_scale;
            let y = iso_cy - d.dot(iso_up) * iso_scale;
            let _ = write!(pts, "{x:.1},{y:.1} ");
        }
        let ndl = t.normal.dot(light_dir).clamp(0.0, 1.0);
        let shade = 0.30 + 0.70 * ndl;
        let r = ((t.color[0] * shade).clamp(0.0, 1.0) * 255.0) as u8;
        let g = ((t.color[1] * shade).clamp(0.0, 1.0) * 255.0) as u8;
        let b = ((t.color[2] * shade).clamp(0.0, 1.0) * 255.0) as u8;
        let _ = writeln!(
            svg,
            "    <polygon points=\"{}\" fill=\"#{r:02X}{g:02X}{b:02X}\"/>",
            pts.trim_end()
        );
    }
    svg.push_str("  </g>\n");

    // Title Block
    let title = svg_escape(&scene.name);
    let _ = writeln!(
        svg,
        "  <g font-family=\"monospace\" fill=\"#E2E8F0\">\n\
         \x20   <text x=\"38\" y=\"855\" font-size=\"18\" font-weight=\"bold\" fill=\"#38BDF8\">BARY STUDIO · CAD BLUEPRINT</text>\n\
         \x20   <text x=\"38\" y=\"882\" font-size=\"13\" fill=\"#94A3B8\">SCENE: {title}  |  ENTITIES: {ent_count}  |  TRIANGLES: {}</text>\n\
         \x20   <text x=\"820\" y=\"855\" font-size=\"13\" fill=\"#FBBF24\">ENVELOPE (W × H × D): {} × {} × {}</text>\n\
         \x20   <text x=\"820\" y=\"882\" font-size=\"12\" fill=\"#64748B\">PROJECTION: THIRD-ANGLE ORTHOGRAPHIC + ISO · PURE-RUST ZERO-GPU</text>\n\
         \x20 </g>\n</svg>\n",
        tris.len(),
        fmt_dim(size.x),
        fmt_dim(size.y),
        fmt_dim(size.z)
    );

    svg
}

/// Export a 4-view dimensioned CAD `.svg` blueprint to disk.
pub fn export_svg_blueprint(scene: &Scene, path: impl AsRef<Path>) -> Result<(), IoError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let svg = export_svg_blueprint_string(scene);
    std::fs::write(path, svg)?;
    Ok(())
}

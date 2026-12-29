//! Pure-CPU, zero-GPU dimensioned 4-view technical CAD SVG Blueprint exporter
//! (Front / Right / Top orthographic feature-edge drawings + Shaded Isometric 3D view + Title Block).

use crate::IoError;
use bary_math::{Aabb, Vec3};
use bary_scene::Scene;
use std::fmt::Write as _;
use std::path::Path;

/// Compact O(N log N) in-place heapsort (avoids multi-KiB `driftsort`/`hashbrown` bloat in `bary-lite`).
pub(crate) fn heapsort_by<T, F: Fn(&T, &T) -> bool>(arr: &mut [T], is_gt: F) {
    let n = arr.len();
    if n < 2 {
        return;
    }
    let sift = |a: &mut [T], mut root: usize, end: usize| loop {
        let left = root * 2 + 1;
        if left >= end {
            break;
        }
        let mut max_i = root;
        if is_gt(&a[left], &a[max_i]) {
            max_i = left;
        }
        let right = left + 1;
        if right < end && is_gt(&a[right], &a[max_i]) {
            max_i = right;
        }
        if max_i == root {
            break;
        }
        a.swap(root, max_i);
        root = max_i;
    };
    for start in (0..n / 2).rev() {
        sift(arr, start, n);
    }
    for end in (1..n).rev() {
        arr.swap(0, end);
        sift(arr, 0, end);
    }
}

#[derive(Clone, Copy)]
struct WorldTri {
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    normal: Vec3,
    color: [f32; 3],
}

struct SceneMetrics {
    visible_entities: usize,
    total_volume: f64,
    total_area: f64,
    watertight_all: bool,
    total_genus: Option<i64>,
}

fn collect_world_scene(scene: &Scene) -> (Vec<WorldTri>, Aabb, SceneMetrics) {
    let mut tris = Vec::new();
    let mut bounds = Aabb::EMPTY;
    let mut visible_entities = 0usize;
    let mut total_volume = 0.0f64;
    let mut total_area = 0.0f64;
    let mut watertight_all = true;
    let mut genus_sum = 0i64;
    let mut genus_valid = true;

    for &eid in scene.entities.keys() {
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
        let diag = wm.topology_diagnostics();
        let wt = diag.is_watertight_manifold();
        let is_env = ent.tags.iter().any(|t| t == "floor" || t == "environment");
        total_area += wm.surface_area();
        if wt {
            total_volume += wm.signed_volume().abs();
            let shells = wm.connected_component_count() as i64;
            let chi = wm.euler_characteristic();
            let g2 = 2 * shells - chi;
            if g2 >= 0 && g2 % 2 == 0 {
                genus_sum += g2 / 2;
            } else {
                genus_valid = false;
            }
        } else if !is_env {
            watertight_all = false;
            genus_valid = false;
        }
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
            let c0 = wm.vertices[i0].color;
            let c1 = wm.vertices[i1].color;
            let c2 = wm.vertices[i2].color;
            let tri_col = [
                (col[0] * (c0[0] + c1[0] + c2[0]) / 3.0).clamp(0.0, 1.0),
                (col[1] * (c0[1] + c1[1] + c2[1]) / 3.0).clamp(0.0, 1.0),
                (col[2] * (c0[2] + c1[2] + c2[2]) / 3.0).clamp(0.0, 1.0),
            ];
            tris.push(WorldTri {
                p0,
                p1,
                p2,
                normal: raw / len2.sqrt(),
                color: tri_col,
            });
        }
    }
    if !bounds.min.is_finite() || !bounds.max.is_finite() {
        bounds = Aabb::new(Vec3::splat(-0.5), Vec3::splat(0.5));
    }
    let metrics = SceneMetrics {
        visible_entities,
        total_volume,
        total_area,
        watertight_all: visible_entities > 0 && watertight_all,
        total_genus: if visible_entities > 0 && genus_valid { Some(genus_sum) } else { None },
    };
    (tris, bounds, metrics)
}

#[derive(Clone, Copy)]
struct DetectedBore {
    cx: f32,
    cz: f32,
    diameter: f32,
}

/// Detect vertical cylindrical internal bores (holes) from triangle mesh walls in XZ.
fn detect_vertical_bores(tris: &[WorldTri]) -> Vec<DetectedBore> {
    // Collect horizontal-normal wall triangles and cluster connected XZ loops
    let wall_tris: Vec<&WorldTri> = tris
        .iter()
        .filter(|t| t.normal.y.abs() < 0.08 && t.normal.x.hypot(t.normal.z) > 0.92)
        .collect();
    if wall_tris.len() < 6 {
        return Vec::new();
    }
    let qxz = |p: Vec3| -> (i64, i64) { ((p.x * 2000.0).round() as i64, (p.z * 2000.0).round() as i64) };
    let mut adj: Vec<((i64, i64), usize)> = Vec::with_capacity(wall_tris.len() * 3);
    for (ti, t) in wall_tris.iter().enumerate() {
        for p in [t.p0, t.p1, t.p2] {
            adj.push((qxz(p), ti));
        }
    }
    heapsort_by(&mut adj, |a, b| a.0 > b.0);

    let mut visited = vec![false; wall_tris.len()];
    let mut bores = Vec::new();
    let mut stack = Vec::new();

    for start in 0..wall_tris.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        stack.push(start);
        let mut comp = Vec::new();
        while let Some(u) = stack.pop() {
            comp.push(u);
            let t = wall_tris[u];
            for p in [t.p0, t.p1, t.p2] {
                let k = qxz(p);
                let mut i = adj.partition_point(|e| e.0 < k);
                while i < adj.len() && adj[i].0 == k {
                    let v = adj[i].1;
                    if !visited[v] {
                        visited[v] = true;
                        stack.push(v);
                    }
                    i += 1;
                }
            }
        }
        if comp.len() < 8 {
            continue;
        }
        // Gather unique XZ ring points without a HashMap or driftsort monomorphization
        let mut ring_keys: Vec<(i64, i64)> = Vec::new();
        let mut pts: Vec<(f32, f32)> = Vec::new();
        for &ti in &comp {
            let t = wall_tris[ti];
            for p in [t.p0, t.p1, t.p2] {
                let k = qxz(p);
                if !ring_keys.contains(&k) {
                    ring_keys.push(k);
                    pts.push((p.x, p.z));
                }
            }
        }
        if pts.len() < 6 {
            continue;
        }
        // Use bounding-box center & circumscribed radius so uneven BSP split vertices along
        // chord midpoints never bias the measured bore center or shrink the true Ø diameter!
        let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
        let (mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY);
        for &(x, z) in &pts {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
        let cx = 0.5 * (min_x + max_x);
        let cz = 0.5 * (min_z + max_z);
        let radii: Vec<f32> = pts.iter().map(|p| (p.0 - cx).hypot(p.1 - cz)).collect();
        let r_max = radii.iter().copied().fold(0.0f32, f32::max);
        let r_min = radii.iter().copied().fold(f32::INFINITY, f32::min);
        if r_max < 1e-4 || (r_max - r_min) > r_max * 0.10 {
            continue;
        }
        // Check normals point INWARD toward (cx, cz) => internal hole/bore (not outer cylinder wall!)
        let mut inward_votes = 0usize;
        for &ti in &comp {
            let t = wall_tris[ti];
            let mid = (t.p0 + t.p1 + t.p2) * (1.0 / 3.0);
            let to_c = Vec3::new(cx - mid.x, 0.0, cz - mid.z);
            if t.normal.x * to_c.x + t.normal.z * to_c.z > 0.0 {
                inward_votes += 1;
            }
        }
        if inward_votes * 4 >= comp.len() * 3 {
            bores.push(DetectedBore {
                cx,
                cz,
                diameter: r_max * 2.0,
            });
        }
    }
    bores
}

struct PcdPattern {
    cx: f32,
    cz: f32,
    pcd: f32,
}

fn group_bore_callouts(bores: &[DetectedBore]) -> (Vec<PcdPattern>, Vec<String>) {
    let mut used = vec![false; bores.len()];
    let mut pcds = Vec::new();
    let mut notes = Vec::new();

    // Cluster congruent bores (within 4% diameter tolerance)
    for i in 0..bores.len() {
        if used[i] {
            continue;
        }
        let d0 = bores[i].diameter;
        let mut grp = vec![i];
        used[i] = true;
        for j in (i + 1)..bores.len() {
            if !used[j] && (bores[j].diameter - d0).abs() <= d0 * 0.04 {
                grp.push(j);
                used[j] = true;
            }
        }
        let d_avg = grp.iter().map(|&k| bores[k].diameter).sum::<f32>() / grp.len() as f32;
        if grp.len() >= 3 {
            let cx = grp.iter().map(|&k| bores[k].cx).sum::<f32>() / grp.len() as f32;
            let cz = grp.iter().map(|&k| bores[k].cz).sum::<f32>() / grp.len() as f32;
            let rs: Vec<f32> = grp.iter().map(|&k| (bores[k].cx - cx).hypot(bores[k].cz - cz)).collect();
            let r_avg = rs.iter().sum::<f32>() / rs.len() as f32;
            let r_dev = rs.iter().map(|&r| (r - r_avg).abs()).fold(0.0f32, f32::max);
            if r_avg > d_avg * 0.6 && r_dev <= r_avg * 0.04 {
                let pcd = r_avg * 2.0;
                notes.push(format!("{} × Ø{} on Ø{} PCD", grp.len(), fmt_dim(d_avg), fmt_dim(pcd)));
                pcds.push(PcdPattern { cx, cz, pcd });
                continue;
            }
        }
        if grp.len() == 1 {
            notes.push(format!("Ø{} BORE", fmt_dim(d_avg)));
        } else {
            notes.push(format!("{} × Ø{}", grp.len(), fmt_dim(d_avg)));
        }
    }
    (pcds, notes)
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
    let mut raw: Vec<(EdgeKey, Vec3, Vec3, Vec3)> = Vec::with_capacity(tris.len() * 3);
    for tri in tris {
        for (a, b) in [(tri.p0, tri.p1), (tri.p1, tri.p2), (tri.p2, tri.p0)] {
            let ka = quant_key(a);
            let kb = quant_key(b);
            let key = if ka <= kb { (ka, kb) } else { (kb, ka) };
            raw.push((key, a, b, tri.normal));
        }
    }
    heapsort_by(&mut raw, |x, y| x.0 > y.0);
    let mut out = Vec::with_capacity(raw.len() / 4);
    let mut i = 0usize;
    while i < raw.len() {
        let (key, a, b, n1) = raw[i];
        let mut n2_opt = None;
        let mut j = i + 1;
        while j < raw.len() && raw[j].0 == key {
            if n2_opt.is_none() {
                n2_opt = Some(raw[j].3);
            }
            j += 1;
        }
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
        i = j;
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

/// Generate a crisp 1400×920 4-view dimensioned CAD SVG blueprint string with
/// automatic Ø bore & bolt-circle PCD callouts, centerlines, and topological title block.
#[inline(never)]
fn push_svg_line(svg: &mut String, x1: f32, y1: f32, x2: f32, y2: f32, extra: &str) {
    let _ = writeln!(
        svg,
        "    <line x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\"{extra}/>"
    );
}

#[inline(never)]
fn push_svg_text(svg: &mut String, x: f32, y: f32, attrs: &str, body: &str) {
    let _ = writeln!(svg, "    <text x=\"{x:.1}\" y=\"{y:.1}\"{attrs}>{body}</text>");
}

#[inline(never)]
pub fn export_svg_blueprint_string(scene: &Scene) -> String {
    let (tris, bounds, metrics) = collect_world_scene(scene);
    let bores = detect_vertical_bores(&tris);
    let (pcds, bore_notes) = group_bore_callouts(&bores);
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
        push_svg_text(
            &mut svg,
            cx - 320.0,
            cy - 175.0,
            " fill=\"#7DD3FC\" font-family=\"monospace\" font-size=\"13\" font-weight=\"bold\"",
            title,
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
            push_svg_line(&mut svg, x1, y1, x2, y2, "");
        }
        svg.push_str("  </g>\n");

        // Dimension callouts with engineering extension ticks
        let hw = dim_w * 0.5 * scale;
        let hh = dim_h * 0.5 * scale;
        let dim_y = cy + hh + 24.0;
        let dim_x = cx + hw + 26.0;
        let w_lbl = fmt_dim(dim_w);
        let h_lbl = fmt_dim(dim_h);
        svg.push_str("  <g stroke=\"#38BDF8\" stroke-width=\"1\" fill=\"#38BDF8\" font-family=\"monospace\" font-size=\"11\">\n");
        push_svg_line(&mut svg, cx - hw, dim_y, cx + hw, dim_y, "");
        push_svg_line(&mut svg, cx - hw, dim_y - 6.0, cx - hw, dim_y + 4.0, " opacity=\"0.55\"");
        push_svg_line(&mut svg, cx + hw, dim_y - 6.0, cx + hw, dim_y + 4.0, " opacity=\"0.55\"");
        push_svg_text(&mut svg, cx, dim_y + 15.0, " text-anchor=\"middle\" stroke=\"none\"", &w_lbl);
        push_svg_line(&mut svg, dim_x, cy - hh, dim_x, cy + hh, "");
        push_svg_line(&mut svg, dim_x - 6.0, cy - hh, dim_x + 4.0, cy - hh, " opacity=\"0.55\"");
        push_svg_line(&mut svg, dim_x - 6.0, cy + hh, dim_x + 4.0, cy + hh, " opacity=\"0.55\"");
        push_svg_text(&mut svg, dim_x + 6.0, cy + 4.0, " stroke=\"none\"", &h_lbl);
        svg.push_str("  </g>\n");
    }

    // TOP PLAN (XZ) Engineering Overlays: dashed bolt-circle PCD rings, bore crosshairs & Ø callouts
    if !bores.is_empty() {
        let top_cx = 360.0f32;
        let top_cy = 620.0f32;
        svg.push_str("  <g stroke=\"#F59E0B\" stroke-width=\"0.9\" fill=\"none\" opacity=\"0.85\">\n");
        for pcd in &pcds {
            let px = top_cx + (pcd.cx - center.x) * scale;
            let py = top_cy + (pcd.cz - center.z) * scale;
            let pr = pcd.pcd * 0.5 * scale;
            let _ = writeln!(
                svg,
                "    <circle cx=\"{px:.1}\" cy=\"{py:.1}\" r=\"{pr:.1}\" stroke-dasharray=\"6 3\"/>"
            );
        }
        for b in &bores {
            let bx = top_cx + (b.cx - center.x) * scale;
            let by = top_cy + (b.cz - center.z) * scale;
            let tick = (b.diameter * 0.35 * scale).clamp(3.0, 9.0);
            push_svg_line(&mut svg, bx - tick, by, bx + tick, by, " stroke=\"#38BDF8\"");
            push_svg_line(&mut svg, bx, by - tick, bx, by + tick, " stroke=\"#38BDF8\"");
        }
        svg.push_str("  </g>\n");
        svg.push_str("  <g font-family=\"monospace\" font-size=\"11\" fill=\"#FBBF24\">\n");
        for (idx, note) in bore_notes.iter().take(5).enumerate() {
            push_svg_text(&mut svg, 684.0, 466.0 + idx as f32 * 16.0, " text-anchor=\"end\"", &svg_escape(note));
        }
        svg.push_str("  </g>\n");
    }

    // 4th Quadrant: Shaded Isometric 3D View (Painter's depth sort)
    let iso_cx = 1040.0f32;
    let iso_cy = 620.0f32;
    let iso_dir = Vec3::new(0.68, 0.50, 0.72).normalize();
    let iso_right = Vec3::Y.cross(iso_dir).normalize();
    let iso_up = iso_dir.cross(iso_right).normalize();
    let iso_scale = 230.0 / max_dim;
    let light_dir = Vec3::new(0.45, 0.80, 0.38).normalize();

    push_svg_text(
        &mut svg,
        720.0,
        445.0,
        " fill=\"#FBBF24\" font-family=\"monospace\" font-size=\"13\" font-weight=\"bold\"",
        "ISOMETRIC 3D SHADED",
    );

    let mut iso_tris: Vec<(f32, &WorldTri)> = tris
        .iter()
        .filter(|t| t.normal.dot(iso_dir) > -0.05)
        .map(|t| {
            let mid = (t.p0 + t.p1 + t.p2) * (1.0 / 3.0) - center;
            (mid.dot(iso_dir), t)
        })
        .collect();
    heapsort_by(&mut iso_tris, |a, b| a.0.total_cmp(&b.0).is_gt());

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

    // Title Block with Engineering Metrology & Watertight Badge
    let title = svg_escape(&scene.name);
    let wt_color = if metrics.watertight_all { "#10B981" } else { "#F59E0B" };
    let wt_badge = if metrics.watertight_all { "WATERTIGHT (NM=0)" } else { "OPEN / SHELL" };
    let _ = writeln!(
        svg,
        "  <g font-family=\"monospace\" fill=\"#E2E8F0\">\n\
         \x20   <text x=\"38\" y=\"855\" font-size=\"18\" font-weight=\"bold\" fill=\"#38BDF8\">BARY STUDIO · CAD BLUEPRINT</text>\n\
         \x20   <text x=\"38\" y=\"882\" font-size=\"12\" fill=\"#94A3B8\">SCENE: {title}  |  PARTS: {}  |  TRIS: {}  |  VOL: {:.4} m³  |  AREA: {:.3} m²  |  GENUS: {}</text>\n\
         \x20   <text x=\"860\" y=\"855\" font-size=\"13\" fill=\"#FBBF24\">ENVELOPE (W × H × D): {} × {} × {}</text>\n\
         \x20   <text x=\"860\" y=\"882\" font-size=\"12\" font-weight=\"bold\" fill=\"{wt_color}\">{wt_badge}</text>\n\
         \x20   <text x=\"1040\" y=\"882\" font-size=\"11\" fill=\"#64748B\">THIRD-ANGLE ORTHO + ISO · PURE-RUST</text>\n\
         \x20 </g>\n</svg>\n",
        metrics.visible_entities,
        tris.len(),
        metrics.total_volume,
        metrics.total_area,
        metrics.total_genus.map_or_else(|| "N/A".to_string(), |g| g.to_string()),
        fmt_dim(size.x),
        fmt_dim(size.y),
        fmt_dim(size.z)
    );

    svg
}

/// Export a 4-view dimensioned CAD `.svg` blueprint to disk.
pub fn export_svg_blueprint(scene: &Scene, path: impl AsRef<Path>) -> Result<(), IoError> {
    let svg = export_svg_blueprint_string(scene);
    crate::write_file_ensuring_parent(path.as_ref(), svg.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::{BooleanOp, PrimitiveSpec, csg_boolean};
    use bary_math::Transform;

    #[test]
    fn svg_blueprint_detects_bolt_circle_pcd_bores_and_genus() {
        let mut scene = Scene::new_empty("FlangePCDTest");
        let mut flange = PrimitiveSpec::Cylinder { radius: 1.0, height: 0.2, segments: 32 }.build();
        let hole_base = PrimitiveSpec::Cylinder { radius: 0.1, height: 0.6, segments: 12 }.build();
        for k in 0..6 {
            let th = (k as f32 / 6.0) * std::f32::consts::TAU;
            let tr = bary_math::Mat4::from_translation(Vec3::new(0.65 * th.cos(), 0.0, 0.65 * th.sin()));
            flange = csg_boolean(&flange, &hole_base.transformed(tr), BooleanOp::Difference);
        }
        let mid = scene.add_mesh("flange", flange);
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            bary_scene::Entity {
                id: eid,
                name: "flange".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(mid),
                material_id: None,
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: serde_json::Value::Null,
            },
        );
        let svg = export_svg_blueprint_string(&scene);
        assert!(svg.contains("6 × Ø200.0 mm on Ø1.300 m PCD"), "missing PCD callout in SVG!");
        assert!(svg.contains("WATERTIGHT (NM=0)"), "missing watertight badge!");
        assert!(svg.contains("GENUS: 6"), "missing genus 6!");
        assert!(svg.contains("stroke-dasharray=\"6 3\""), "missing dashed PCD ring!");
    }

    #[test]
    fn svg_blueprint_shades_isometric_view_with_vertex_colors() {
        let mut scene = Scene::new_empty("VertexColorBlueprint");
        let mut white = bary_scene::PbrMaterial::default_clay(bary_scene::MaterialId(0), "White");
        white.base_color = [1.0, 1.0, 1.0, 1.0];
        let mat_id = scene.add_material(white);

        let mut cube = PrimitiveSpec::Cube { size: [1.0, 1.0, 1.0] }.build();
        for v in &mut cube.vertices {
            v.color = [1.0, 0.0, 0.0, 1.0];
        }
        let mid = scene.add_mesh("RedCube", cube);
        let eid = scene.alloc_entity_id();
        scene.entities.insert(
            eid,
            bary_scene::Entity {
                id: eid,
                name: "RedCube".into(),
                parent: None,
                transform: Transform::IDENTITY,
                mesh_id: Some(mid),
                material_id: Some(mat_id),
                primitive: None,
                geo_node_graph: None,
                rig: None,
                rigid_body: None,
                cloth: None,
                visible: true,
                locked: false,
                tags: vec![],
                metadata: serde_json::Value::Null,
            },
        );
        let svg = export_svg_blueprint_string(&scene);
        // Pure red vertex color on white material -> isometric polygon fills have G=00, B=00 (#RR0000)!
        assert!(
            svg.contains("0000\"/>"),
            "isometric SVG shading must modulate by per-vertex COLOR_0 (expected red hex fill #RR0000)"
        );
    }
}

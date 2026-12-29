//! Self-contained, zero-external-dependency Bary Web HTML showcase exporter (`< 40 KB`).
//!
//! Embeds the canonical `bary.scene.v1` Scene IR JSON directly inside a single HTML5 file
//! alongside a real **WebGPU Cook-Torrance GGX PBR + Blender 5.3.1 25-Stop AgX Punchy +
//! Multi-Light + Full KHR PBR** interactive 3D viewport (with automatic Canvas3D AgX fallback)
//! and a live Scene Tree / Material / BarySceneIR inspector.
//!
//! The viewer template (`src/web_viewer.html`) is raw-deflated at build time via `build.rs`
//! to keep `bary` & `bary-pro` lean without changing the exported HTML output.

use crate::IoError;
use crate::bary_ir::export_scene_to_bary_ir;
use bary_scene::Scene;

const WEB_VIEWER_TMPL_Z: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/web_viewer.z"));

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Escape `<`, `>`, `&`, and JS line separators inside `<script>` JSON payloads.
fn escape_script_json(json: &str) -> String {
    json.replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

/// Export a `Scene` into a zero-dependency, `< 40 KB` self-contained interactive HTML page
/// embedding canonical `bary.scene.v1` JSON, a WebGPU Cook-Torrance GGX + Blender 5.3.1
/// AgX Punchy multi-light KHR PBR viewport (with Canvas3D fallback), and live Scene IR inspector.
pub fn export_scene_to_bary_web_html(scene: &Scene, title: &str) -> Result<String, IoError> {
    let ir = export_scene_to_bary_ir(scene);
    let compact_json = ir.to_compact_json()?;
    let safe_json = escape_script_json(&compact_json);
    let safe_title = escape_html(if title.is_empty() { &scene.name } else { title });

    let tmpl_bytes = miniz_oxide::inflate::decompress_to_vec(WEB_VIEWER_TMPL_Z)
        .map_err(|e| IoError::InvalidSceneIr(format!("embedded web viewer inflate failed: {e:?}")))?;
    let tmpl = String::from_utf8(tmpl_bytes)
        .map_err(|e| IoError::InvalidSceneIr(format!("embedded web viewer utf-8 invalid: {e}")))?;

    let mut title_parts = tmpl.split("{{TITLE}}");
    let head_prefix = title_parts.next().unwrap_or_default();
    let head_suffix = title_parts.next().unwrap_or_default();
    let rest = title_parts.next().unwrap_or_default();
    let (body_mid, script_rest) = rest
        .split_once("{{IR_JSON}}")
        .ok_or_else(|| IoError::InvalidSceneIr("embedded web viewer missing {{IR_JSON}}".into()))?;

    let cap = tmpl.len() + safe_title.len() * 2 + safe_json.len();
    let mut html = String::with_capacity(cap);
    html.push_str(head_prefix);
    html.push_str(&safe_title);
    html.push_str(head_suffix);
    html.push_str(&safe_title);
    html.push_str(body_mid);
    html.push_str(&safe_json);
    html.push_str(script_rest);

    Ok(html)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bary_geo::PrimitiveSpec;
    use bary_math::Transform;
    use bary_scene::{InterpolationMode, Keyframe, MaterialId, PbrMaterial, TrackTarget};

    #[test]
    fn bary_web_html_dispersion_live_animation_and_webgpu_depth_usage() {
        let mut scene = Scene::new_empty("DispersionAnimWeb");
        let mut diamond = PbrMaterial::default_clay(MaterialId(0), "DiamondPrism");
        diamond.base_color = [0.99, 0.99, 1.0, 1.0];
        diamond.roughness = 0.04;
        diamond.ior = 2.417;
        diamond.transmission = 0.98;
        diamond.dispersion = 0.055;
        let mid = scene.add_material(diamond);
        let mut jade = PbrMaterial::default_clay(MaterialId(0), "ImperialJade");
        jade.subsurface = 0.85;
        jade.subsurface_color = [0.25, 0.92, 0.48];
        jade.subsurface_radius = [0.35, 1.0, 0.4];
        let _jid = scene.add_material(jade);
        let eid = scene.create_primitive_entity(
            "DiamondGem",
            PrimitiveSpec::IcoSphere { radius: 0.6, subdivisions: 2 },
            Transform::IDENTITY,
            Some(mid),
            vec![],
        );
        scene.animation.duration = 3.0;
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: eid },
            Keyframe { time: 0.0, value: [0.0, 0.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );
        scene.animation.add_keyframe(
            TrackTarget::EntityRotationEuler { entity_id: eid },
            Keyframe { time: 3.0, value: [0.0, 180.0, 0.0, 0.0], interpolation: InterpolationMode::Linear },
        );

        let html = export_scene_to_bary_web_html(&scene, "Dispersion Showcase").expect("export html");
        assert!(html.contains("GPUTextureUsage.RENDER_ATTACHMENT"));
        assert!(!html.contains("GPUBufferUsage.RENDER_ATTACHMENT"));
        assert!(html.contains("let disp = f32(packed >> 14u) * 0.04;"));
        assert!(html.contains("id=\"btnAnim\""));
        assert!(html.contains("stepAnim("));
        assert!(html.contains("\"dispersion\""));
        assert!(html.contains("\"animations\""));
        assert!(html.contains("activeCam.shiftX"));
        assert!(html.contains("id=\"btnProj\""));
        assert!(html.contains("const ortho="));
        assert!(html.contains("fog:vec4f"));
        assert!(html.contains("nishSun"));
        assert!(html.contains("const lRad="));
        assert!(html.contains("fn evalSss("));
        assert!(html.contains("\"subsurface\":0.85"));
        assert!(html.contains("cm.tgt[1]+=dy*cp*sc"));
        assert!(html.contains("k==='0'"));
        assert!(html.contains("pts.size===2"));
        assert!(html.contains("id=\"bS\""));
        assert!(html.contains("toDataURL('image/png')"));
        assert!(html.contains("k==='s'"));
        assert!(html.len() < 40_000, "standalone HTML grew past 40 KB: {} B", html.len());
    }
}

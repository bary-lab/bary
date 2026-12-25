use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use prism_command::{Command, CommandEngine, CommandSource};
use prism_geo::{GeoNodeGraph, GeoNodeKind};
use prism_scene::EntityId;
use std::sync::{Arc, Mutex};

/// Draws an interactive visual Geometry Node Graph editor with draggable node cards,
/// Bezier connection wires, live parameter controls, and instant procedural mesh re-evaluation.
pub fn draw_geometry_nodes_panel(
    ui: &mut Ui,
    selected_entity: Option<EntityId>,
    engine_arc: &Arc<Mutex<CommandEngine>>,
    status_message: &mut String,
) {
    let Some(eid) = selected_entity else {
        ui.label(
            RichText::new(
                "Select any entity in the 3D Viewport or Outliner to inspect or attach a Procedural Geometry Node Graph.",
            )
            .weak(),
        );
        return;
    };

    // Preset bar
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Procedural Presets:").strong());
        for (label, preset) in [
            ("+ Alpine Terrain", GeoNodeGraph::preset_procedural_terrain()),
            ("+ Radial Temple", GeoNodeGraph::preset_radial_temple()),
            ("+ Crystal Island", GeoNodeGraph::preset_scattered_crystals()),
        ] {
            if ui.small_button(label).clicked() {
                if let Ok(mut eng) = engine_arc.lock() {
                    match eng.execute(
                        Command::SetGeoNodeGraph {
                            entity_id: eid,
                            graph: preset,
                        },
                        CommandSource::Ui,
                    ) {
                        Ok(res) => *status_message = res.summary,
                        Err(e) => *status_message = format!("GeoNode error: {e}"),
                    }
                }
            }
        }
    });
    ui.separator();

    let maybe_graph = engine_arc
        .lock()
        .ok()
        .and_then(|e| e.scene().entities.get(&eid)?.geo_node_graph.clone());

    let Some(mut graph) = maybe_graph else {
        ui.label(
            RichText::new("This entity has no Geometry Node Graph attached. Click a preset above or drive it via MCP `geo_node_graph_set`!")
                .weak(),
        );
        return;
    };

    let mut dirty = false;

    // Split left: visual node canvas | right: quick node parameter inspector
    ui.columns(2, |cols| {
        // Left column: Visual Node Graph Canvas with Bezier links & draggable cards
        let ui_canvas = &mut cols[0];
        let canvas_size = Vec2::new(ui_canvas.available_width().max(260.0), ui_canvas.available_height().max(180.0));
        let (canvas_rect, _) = ui_canvas.allocate_exact_size(canvas_size, Sense::hover());
        let painter = ui_canvas.painter_at(canvas_rect);

        // Dark dotted grid background
        painter.rect_filled(canvas_rect, 4.0, Color32::from_rgb(16, 18, 22));
        let step = 24.0;
        let mut gx = canvas_rect.left();
        while gx < canvas_rect.right() {
            painter.line_segment(
                [Pos2::new(gx, canvas_rect.top()), Pos2::new(gx, canvas_rect.bottom())],
                Stroke::new(1.0, Color32::from_rgb(24, 27, 33)),
            );
            gx += step;
        }
        let mut gy = canvas_rect.top();
        while gy < canvas_rect.bottom() {
            painter.line_segment(
                [Pos2::new(canvas_rect.left(), gy), Pos2::new(canvas_rect.right(), gy)],
                Stroke::new(1.0, Color32::from_rgb(24, 27, 33)),
            );
            gy += step;
        }

        // Draw Bezier wires for links
        let card_w = 132.0;
        let card_h = 54.0;
        let scale = 0.62;
        for link in &graph.links {
            if let (Some(src), Some(dst)) = (graph.nodes.get(&link.from_node), graph.nodes.get(&link.to_node)) {
                let p0 = canvas_rect.min + Vec2::new(src.ui_pos[0] * scale + card_w, src.ui_pos[1] * scale + card_h * 0.5);
                let p3 = canvas_rect.min + Vec2::new(dst.ui_pos[0] * scale, dst.ui_pos[1] * scale + card_h * 0.5);
                let dx = ((p3.x - p0.x).abs() * 0.45).max(32.0);
                let p1 = Pos2::new(p0.x + dx, p0.y);
                let p2 = Pos2::new(p3.x - dx, p3.y);
                let mut pts = Vec::with_capacity(17);
                for s in 0..=16 {
                    let t = s as f32 / 16.0;
                    let u = 1.0 - t;
                    let pt = Pos2::new(
                        u * u * u * p0.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * p3.x,
                        u * u * u * p0.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * p3.y,
                    );
                    pts.push(pt);
                }
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(2.0, Color32::from_rgb(242, 153, 50)),
                ));
            }
        }

        // Draw node cards
        let node_ids: Vec<u32> = graph.nodes.keys().copied().collect();
        for nid in node_ids {
            let node = graph.nodes.get_mut(&nid).unwrap();
            let pos = canvas_rect.min + Vec2::new(node.ui_pos[0] * scale, node.ui_pos[1] * scale);
            let rect = Rect::from_min_size(pos, Vec2::new(card_w, card_h));
            let header_col = match node.kind {
                GeoNodeKind::Primitive { .. } => Color32::from_rgb(46, 118, 178),
                GeoNodeKind::Output => Color32::from_rgb(180, 62, 62),
                GeoNodeKind::DisplaceNoise { .. } | GeoNodeKind::Smooth { .. } => {
                    Color32::from_rgb(138, 86, 178)
                }
                GeoNodeKind::ArrayLinear { .. }
                | GeoNodeKind::ArrayRadial { .. }
                | GeoNodeKind::ScatterPoints { .. }
                | GeoNodeKind::InstanceOnPoints { .. } => Color32::from_rgb(48, 148, 102),
                _ => Color32::from_rgb(186, 120, 42),
            };
            painter.rect_filled(rect, CornerRadius::same(6), Color32::from_rgb(32, 35, 43));
            let header_rect = Rect::from_min_size(pos, Vec2::new(card_w, 20.0));
            painter.rect_filled(header_rect, CornerRadius::same(6), header_col);
            painter.rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, Color32::from_rgb(70, 76, 90)),
                egui::StrokeKind::Outside,
            );
            painter.text(
                pos + Vec2::new(8.0, 10.0),
                egui::Align2::LEFT_CENTER,
                &node.name,
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
            painter.text(
                pos + Vec2::new(8.0, 36.0),
                egui::Align2::LEFT_CENTER,
                format!("#{} · {}", node.id, node_kind_short(&node.kind)),
                egui::FontId::monospace(10.0),
                Color32::from_rgb(185, 192, 205),
            );
            // Input & output sockets
            painter.circle_filled(
                Pos2::new(rect.left(), rect.center().y),
                4.0,
                Color32::from_rgb(90, 180, 255),
            );
            painter.circle_filled(
                Pos2::new(rect.right(), rect.center().y),
                4.0,
                Color32::from_rgb(242, 153, 50),
            );

            // Allow dragging node card
            let resp = ui_canvas.interact(rect, egui::Id::NULL.with(("gnode", eid, nid)), Sense::drag());
            if resp.dragged() {
                let d = resp.drag_delta() / scale;
                node.ui_pos[0] = (node.ui_pos[0] + d.x).max(0.0);
                node.ui_pos[1] = (node.ui_pos[1] + d.y).max(0.0);
                dirty = true;
            }
        }

        // Right column: Interactive live parameter editors
        let ui_params = &mut cols[1];
        egui::ScrollArea::vertical().show(ui_params, |ui| {
            ui.label(RichText::new(format!("Graph: {}", graph.name)).strong());
            ui.separator();
            for node in graph.nodes.values_mut() {
                match &mut node.kind {
                    GeoNodeKind::DisplaceNoise {
                        frequency,
                        amplitude,
                        octaves,
                        vertical_only,
                        ..
                    } => {
                        ui.label(RichText::new(&node.name).strong());
                        dirty |= ui.add(egui::Slider::new(frequency, 0.05..=4.0).text("Frequency")).changed();
                        dirty |= ui.add(egui::Slider::new(amplitude, 0.0..=3.0).text("Amplitude")).changed();
                        dirty |= ui.add(egui::Slider::new(octaves, 1..=7).text("Octaves")).changed();
                        dirty |= ui.checkbox(vertical_only, "Vertical Only").changed();
                        ui.separator();
                    }
                    GeoNodeKind::ArrayRadial { count, radius, align_tangent } => {
                        ui.label(RichText::new(&node.name).strong());
                        dirty |= ui.add(egui::Slider::new(count, 2..=36).text("Count")).changed();
                        dirty |= ui.add(egui::Slider::new(radius, 0.5..=8.0).text("Radius")).changed();
                        dirty |= ui.checkbox(align_tangent, "Align Tangent").changed();
                        ui.separator();
                    }
                    GeoNodeKind::ArrayLinear { count, offset, .. } => {
                        ui.label(RichText::new(&node.name).strong());
                        dirty |= ui.add(egui::Slider::new(count, 1..=30).text("Count")).changed();
                        dirty |= ui.add(egui::Slider::new(&mut offset[0], -5.0..=5.0).text("Offset X")).changed();
                        dirty |= ui.add(egui::Slider::new(&mut offset[1], -5.0..=5.0).text("Offset Y")).changed();
                        ui.separator();
                    }
                    GeoNodeKind::ScatterPoints { count, .. } => {
                        ui.label(RichText::new(&node.name).strong());
                        dirty |= ui.add(egui::Slider::new(count, 2..=200).text("Point Count")).changed();
                        ui.separator();
                    }
                    GeoNodeKind::InstanceOnPoints { scale_min, scale_max, align_normal, .. } => {
                        ui.label(RichText::new(&node.name).strong());
                        dirty |= ui.add(egui::Slider::new(scale_min, 0.1..=3.0).text("Scale Min")).changed();
                        dirty |= ui.add(egui::Slider::new(scale_max, 0.1..=4.0).text("Scale Max")).changed();
                        dirty |= ui.checkbox(align_normal, "Align Normal").changed();
                        ui.separator();
                    }
                    GeoNodeKind::Subdivide { iterations } => {
                        ui.label(RichText::new(&node.name).strong());
                        dirty |= ui.add(egui::Slider::new(iterations, 1..=4).text("Subdiv Levels")).changed();
                        ui.separator();
                    }
                    GeoNodeKind::Bevel { width, segments } => {
                        ui.label(RichText::new(&node.name).strong());
                        dirty |= ui.add(egui::Slider::new(width, 0.02..=0.42).text("Bevel Width")).changed();
                        dirty |= ui.add(egui::Slider::new(segments, 1..=3).text("Segments")).changed();
                        ui.separator();
                    }
                    _ => {}
                }
            }
        });
    });

    if dirty {
        if let Ok(mut eng) = engine_arc.lock() {
            match eng.execute(
                Command::SetGeoNodeGraph {
                    entity_id: eid,
                    graph,
                },
                CommandSource::Ui,
            ) {
                Ok(res) => *status_message = res.summary,
                Err(e) => *status_message = format!("GeoNode eval error: {e}"),
            }
        }
    }
}

fn node_kind_short(kind: &GeoNodeKind) -> &'static str {
    match kind {
        GeoNodeKind::Primitive { .. } => "Primitive",
        GeoNodeKind::Transform { .. } => "Transform",
        GeoNodeKind::Subdivide { .. } => "Catmull-Clark",
        GeoNodeKind::Bevel { .. } => "Bevel",
        GeoNodeKind::DisplaceNoise { .. } => "Noise FBM",
        GeoNodeKind::ArrayLinear { .. } => "Array Linear",
        GeoNodeKind::ArrayRadial { .. } => "Array Radial",
        GeoNodeKind::ScatterPoints { .. } => "Scatter",
        GeoNodeKind::InstanceOnPoints { .. } => "Instance",
        GeoNodeKind::Boolean { .. } => "CSG Boolean",
        GeoNodeKind::Smooth { .. } => "Smooth",
        GeoNodeKind::Merge => "Merge",
        GeoNodeKind::Output => "Output",
    }
}

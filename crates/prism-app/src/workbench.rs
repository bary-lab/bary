use crate::node_editor::draw_geometry_nodes_panel;
use crate::timeline_panel::{TimelineUiState, draw_timeline_physics_panel};
use egui::{Color32, Id, RichText, Sense, Ui, Vec2 as EguiVec2, WidgetText};
use egui_dock::{DockArea, DockState, NodeIndex, Style as DockStyle, TabViewer};
use prism_command::{Command, CommandEngine, CommandSource};
use prism_geo::{
    BooleanOp, BrushFalloff, PrimitiveSpec, SculptBrushKind, SculptStroke, apply_sculpt_stroke,
};
use prism_math::{Transform, Vec2, Vec3};
use prism_render::{GizmoAxis, GizmoMode, RenderStats, ShadingMode, pick_gizmo_axis};
use prism_scene::{EntityId, LightKind, MaterialId, ShaderNodeGraph, SpatialRelation};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DockTab {
    Viewport,
    Outliner,
    Inspector,
    Materials,
    AiActivity,
    GeometryNodes,
    TimelinePhysics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionMode {
    Object,
    Edit,
    Sculpt,
}

#[derive(Debug, Clone)]
pub struct GizmoDrag {
    pub entity_id: EntityId,
    pub axis: GizmoAxis,
    pub mode: GizmoMode,
    pub start_transform: Transform,
    pub start_axis_t: f32,
    pub start_cursor: egui::Pos2,
}

pub struct WorkbenchState {
    pub dock_state: DockState<DockTab>,
    pub selected_entity: Option<EntityId>,
    pub selected_material: Option<MaterialId>,
    pub shading: ShadingMode,
    pub gizmo_mode: GizmoMode,
    pub interaction_mode: InteractionMode,
    pub sculpt_brush: SculptBrushKind,
    pub sculpt_radius: f32,
    pub sculpt_strength: f32,
    pub sculpt_symmetry_x: bool,
    pub sculpt_pre_mesh: Option<(EntityId, prism_geo::TriMesh)>,
    pub boolean_cutter: Option<EntityId>,
    pub show_grid: bool,
    pub show_wireframe_overlay: bool,
    pub search_query: String,
    pub snapshot_name: String,
    pub export_path: String,
    pub mcp_addr: String,
    pub status_message: String,
    pub viewport_texture_id: Option<egui::TextureId>,
    pub active_viewport_tex: Option<egui::TextureId>,
    pub pathtrace_spp: u32,
    pub viewport_size_px: [u32; 2],
    pub stats: RenderStats,
    pub gizmo_drag: Option<GizmoDrag>,
    pub timeline: TimelineUiState,
    pub auto_orbit: bool,
}

impl WorkbenchState {
    pub fn new(mcp_addr: String, auto_orbit: bool) -> Self {
        let mut dock_state = DockState::new(vec![DockTab::Viewport]);
        let tree = dock_state.main_surface_mut();
        let [left_and_center, right] =
            tree.split_right(NodeIndex::root(), 0.77, vec![DockTab::Inspector]);
        let [center, _left] =
            tree.split_left(left_and_center, 0.20, vec![DockTab::Outliner]);
        let [_viewport, _bottom] = tree.split_below(
            center,
            0.72,
            vec![
                DockTab::AiActivity,
                DockTab::GeometryNodes,
                DockTab::TimelinePhysics,
            ],
        );
        let [_inspector, _materials] =
            tree.split_below(right, 0.50, vec![DockTab::Materials]);

        Self {
            dock_state,
            selected_entity: None,
            selected_material: None,
            shading: ShadingMode::Pbr,
            gizmo_mode: GizmoMode::Translate,
            interaction_mode: InteractionMode::Object,
            sculpt_brush: SculptBrushKind::Draw,
            sculpt_radius: 0.32,
            sculpt_strength: 0.08,
            sculpt_symmetry_x: true,
            sculpt_pre_mesh: None,
            boolean_cutter: None,
            show_grid: true,
            show_wireframe_overlay: false,
            search_query: String::new(),
            snapshot_name: "checkpoint_1".into(),
            export_path: "export_scene.glb".into(),
            mcp_addr,
            status_message: "Ready · Native Metal GPU & Live MCP Active".into(),
            viewport_texture_id: None,
            active_viewport_tex: None,
            pathtrace_spp: 0,
            viewport_size_px: [1280, 720],
            stats: RenderStats::default(),
            gizmo_drag: None,
            timeline: TimelineUiState::default(),
            auto_orbit,
        }
    }

    /// Build the full desktop workbench frame inside `egui::Ui` (root UI from `ctx.run_ui`).
    pub fn draw_ui(
        &mut self,
        ui: &mut Ui,
        engine_arc: &Arc<Mutex<CommandEngine>>,
    ) {
        self.handle_global_shortcuts(ui.ctx(), engine_arc);

        // Top menu & toolbar
        egui::Panel::top("prism_top_toolbar")
            .exact_size(36.0)
            .show(ui, |ui| {
                self.draw_top_bar(ui, engine_arc);
            });

        // Bottom status bar with GPU telemetry & Live MCP status
        egui::Panel::bottom("prism_status_bar")
            .exact_size(24.0)
            .show(ui, |ui| {
                self.draw_status_bar(ui, engine_arc);
            });

        // Central DockArea (Viewport + Outliner + Inspector + Materials + AI MCP Log)
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(18, 20, 24)))
            .show(ui, |ui| {
                let mut style = DockStyle::from_egui(ui.style().as_ref());
                style.tab_bar.bg_fill = Color32::from_rgb(22, 24, 29);
                style.separator.width = 2.0;
                style.separator.color_idle = Color32::from_rgb(38, 41, 49);
                style.separator.color_hovered = Color32::from_rgb(242, 153, 50);

                let mut viewer = PrismTabViewer {
                    state: self,
                    engine_arc,
                };
                // Temporarily swap dock_state out so viewer can mutably hold `&mut WorkbenchState`
                let mut dock = std::mem::replace(
                    &mut viewer.state.dock_state,
                    DockState::new(vec![]),
                );
                DockArea::new(&mut dock)
                    .style(style)
                    .show_close_buttons(false)
                    .show_inside(ui, &mut viewer);
                viewer.state.dock_state = dock;
            });
    }

    fn handle_global_shortcuts(
        &mut self,
        ctx: &egui::Context,
        engine_arc: &Arc<Mutex<CommandEngine>>,
    ) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            if cmd && i.key_pressed(egui::Key::Z) {
                if let Ok(mut eng) = engine_arc.lock() {
                    if i.modifiers.shift {
                        if let Ok(lbl) = eng.redo(CommandSource::Ui) {
                            self.status_message = format!("Redo: {lbl}");
                        }
                    } else if let Ok(lbl) = eng.undo(CommandSource::Ui) {
                        self.status_message = format!("Undo: {lbl}");
                    }
                }
                return;
            }
            if i.key_pressed(egui::Key::Space) {
                self.timeline.playing_animation = !self.timeline.playing_animation;
                self.status_message = if self.timeline.playing_animation {
                    "Playing Animation (Space)".into()
                } else {
                    "Paused Animation (Space)".into()
                };
            } else if i.key_pressed(egui::Key::Tab) {
                self.interaction_mode = match self.interaction_mode {
                    InteractionMode::Object => InteractionMode::Edit,
                    InteractionMode::Edit => InteractionMode::Sculpt,
                    InteractionMode::Sculpt => InteractionMode::Object,
                };
                self.status_message = format!("Mode: {:?} (Tab)", self.interaction_mode);
            } else if i.key_pressed(egui::Key::G) {
                self.gizmo_mode = GizmoMode::Translate;
                self.status_message = "Gizmo: Translate (G)".into();
            } else if i.key_pressed(egui::Key::R) {
                self.gizmo_mode = GizmoMode::Rotate;
                self.status_message = "Gizmo: Rotate (R)".into();
            } else if i.key_pressed(egui::Key::S) && !cmd {
                self.gizmo_mode = GizmoMode::Scale;
                self.status_message = "Gizmo: Scale (S)".into();
            } else if i.key_pressed(egui::Key::W) {
                self.show_wireframe_overlay = !self.show_wireframe_overlay;
            } else if i.key_pressed(egui::Key::F) {
                if let Ok(mut eng) = engine_arc.lock() {
                    let targets = self.selected_entity.into_iter().collect();
                    let _ = eng.execute(
                        Command::FrameTargets {
                            camera_id: None,
                            entity_ids: targets,
                            view_direction: None,
                            padding: 1.35,
                        },
                        CommandSource::Ui,
                    );
                    self.status_message = "Framed target (F)".into();
                }
            } else if i.key_pressed(egui::Key::Num1) {
                self.snap_camera_view(engine_arc, Vec3::Z, "Front View (1)");
            } else if i.key_pressed(egui::Key::Num3) {
                self.snap_camera_view(engine_arc, Vec3::X, "Right View (3)");
            } else if i.key_pressed(egui::Key::Num7) {
                self.snap_camera_view(engine_arc, Vec3::new(0.001, 1.0, 0.001), "Top View (7)");
            } else if (i.key_pressed(egui::Key::X) || i.key_pressed(egui::Key::Delete))
                && self.selected_entity.is_some()
            {
                if let Some(eid) = self.selected_entity {
                    if let Ok(mut eng) = engine_arc.lock() {
                        if eng
                            .execute(
                                Command::DeleteEntity {
                                    entity_id: eid,
                                    recursive: true,
                                },
                                CommandSource::Ui,
                            )
                            .is_ok()
                        {
                            self.selected_entity = None;
                            self.status_message = format!("Deleted entity #{eid}");
                        }
                    }
                }
            }
        });
    }

    fn snap_camera_view(
        &mut self,
        engine_arc: &Arc<Mutex<CommandEngine>>,
        dir: Vec3,
        label: &str,
    ) {
        if let Ok(mut eng) = engine_arc.lock() {
            let bounds = eng.scene().scene_bounds(false);
            eng.scene_mut().active_camera_mut().frame_aabb(bounds, dir, 1.35);
            self.status_message = label.into();
        }
    }

    fn draw_top_bar(&mut self, ui: &mut Ui, engine_arc: &Arc<Mutex<CommandEngine>>) {
        ui.horizontal_centered(|ui| {
            ui.label(
                RichText::new("PRISM3D")
                    .strong()
                    .size(14.0)
                    .color(Color32::from_rgb(242, 153, 50)),
            );
            ui.separator();

            // Interaction mode switcher (Object / Edit / Sculpt)
            for (imode, lbl) in [
                (InteractionMode::Object, "Object"),
                (InteractionMode::Edit, "Edit"),
                (InteractionMode::Sculpt, "Sculpt"),
            ] {
                if ui
                    .selectable_label(self.interaction_mode == imode, lbl)
                    .clicked()
                {
                    self.interaction_mode = imode;
                    self.status_message = format!("Switched to {lbl} Mode");
                }
            }
            ui.separator();

            // Gizmo switcher
            for (mode, label) in [
                (GizmoMode::Translate, "Move"),
                (GizmoMode::Rotate, "Rot"),
                (GizmoMode::Scale, "Scale"),
            ] {
                if ui.selectable_label(self.gizmo_mode == mode, label).clicked() {
                    self.gizmo_mode = mode;
                }
            }
            ui.separator();

            // Shading mode switcher (including Phase 3 live GPU Compute PathTrace!)
            for (mode, lbl) in [
                (ShadingMode::Pbr, "PBR"),
                (ShadingMode::PathTrace, "PathTrace"),
                (ShadingMode::Wireframe, "Wire"),
                (ShadingMode::Normals, "Norm"),
                (ShadingMode::Depth, "Depth"),
                (ShadingMode::EntityId, "ID"),
            ] {
                if ui.selectable_label(self.shading == mode, lbl).clicked() {
                    self.shading = mode;
                    self.status_message = format!("Shading Mode: {}", mode.label());
                }
            }

            ui.separator();
            ui.checkbox(&mut self.show_grid, "Grid");
            ui.checkbox(&mut self.show_wireframe_overlay, "Edge");
            ui.checkbox(&mut self.auto_orbit, "Orbit");

            ui.separator();
            if ui.small_button("Undo").clicked() {
                if let Ok(mut eng) = engine_arc.lock() {
                    if let Ok(lbl) = eng.undo(CommandSource::Ui) {
                        self.status_message = format!("Undo: {lbl}");
                    }
                }
            }
            if ui.small_button("Redo").clicked() {
                if let Ok(mut eng) = engine_arc.lock() {
                    if let Ok(lbl) = eng.redo(CommandSource::Ui) {
                        self.status_message = format!("Redo: {lbl}");
                    }
                }
            }
            if ui.small_button("Reset").clicked() {
                if let Ok(mut eng) = engine_arc.lock() {
                    let _ = eng.execute(
                        Command::ClearScene { reset_studio: true },
                        CommandSource::Ui,
                    );
                    self.selected_entity = None;
                    self.status_message = "Reset to Prism3D Studio scene".into();
                }
            }

            // Right-aligned Live MCP pill
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("[MCP LIVE :{}]", self.mcp_addr.split(':').next_back().unwrap_or("3721")))
                        .small()
                        .strong()
                        .monospace()
                        .color(Color32::from_rgb(76, 217, 123)),
                );
            });
        });
    }

    fn draw_status_bar(&mut self, ui: &mut Ui, engine_arc: &Arc<Mutex<CommandEngine>>) {
        let (ents, tris, undo_d) = engine_arc
            .lock()
            .map(|e| {
                (
                    e.scene().entities.len(),
                    e.scene().total_triangles(),
                    e.undo_depth(),
                )
            })
            .unwrap_or((0, 0, 0));

        ui.horizontal_centered(|ui| {
            ui.label(RichText::new(&self.status_message).small());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} ({})  |  {:.0} FPS ({:.2} ms)  |  {} objs · {} tris · {} draws  |  Undo: {}",
                        self.stats.adapter_name,
                        self.stats.backend,
                        self.stats.fps,
                        self.stats.frame_ms,
                        ents,
                        tris,
                        self.stats.draw_calls,
                        undo_d,
                    ))
                    .small()
                    .monospace()
                    .color(Color32::from_rgb(165, 173, 186)),
                );
            });
        });
    }
}

struct PrismTabViewer<'a> {
    state: &'a mut WorkbenchState,
    engine_arc: &'a Arc<Mutex<CommandEngine>>,
}

impl<'a> TabViewer for PrismTabViewer<'a> {
    type Tab = DockTab;

    fn id(&mut self, tab: &mut Self::Tab) -> Id {
        Id::NULL.with(*tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> WidgetText {
        match tab {
            DockTab::Viewport => "3D Viewport".into(),
            DockTab::Outliner => "Outliner".into(),
            DockTab::Inspector => "Inspector".into(),
            DockTab::Materials => "Materials & World".into(),
            DockTab::AiActivity => "AI MCP & Command Log".into(),
            DockTab::GeometryNodes => "Geometry Nodes".into(),
            DockTab::TimelinePhysics => "Timeline & Physics".into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        match tab {
            DockTab::Viewport => self.draw_viewport(ui),
            DockTab::Outliner => self.draw_outliner(ui),
            DockTab::Inspector => self.draw_inspector(ui),
            DockTab::Materials => self.draw_materials(ui),
            DockTab::AiActivity => self.draw_ai_activity(ui),
            DockTab::GeometryNodes => draw_geometry_nodes_panel(
                ui,
                self.state.selected_entity,
                self.engine_arc,
                &mut self.state.status_message,
            ),
            DockTab::TimelinePhysics => draw_timeline_physics_panel(
                ui,
                &mut self.state.timeline,
                self.state.selected_entity,
                self.engine_arc,
                &mut self.state.status_message,
            ),
        }
    }
}

impl<'a> PrismTabViewer<'a> {
    fn draw_viewport(&mut self, ui: &mut Ui) {
        let avail = ui.available_size();
        let ppp = ui.ctx().pixels_per_point();
        let pw = (avail.x * ppp).round().max(64.0) as u32;
        let ph = (avail.y * ppp).round().max(64.0) as u32;
        self.state.viewport_size_px = [pw, ph];

        let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());

        if let Some(tex_id) = self
            .state
            .active_viewport_tex
            .or(self.state.viewport_texture_id)
        {
            ui.painter().image(
                tex_id,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgb(20, 22, 26));
        }

        // Camera & Gizmo viewport input handling
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
        let pointer_pos = ui.input(|i| i.pointer.interact_pos());
        let modifiers = ui.input(|i| i.modifiers);

        // Scroll zoom
        if response.hovered() {
            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 0.01 {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    let factor = (1.0 - scroll_y * 0.002).clamp(0.75, 1.35);
                    eng.scene_mut().active_camera_mut().zoom(factor);
                }
            }
        }

        // Orbit (middle or right drag or Alt+left drag) & Pan (Shift + middle/right drag)
        let middle_drag = response.dragged_by(egui::PointerButton::Middle);
        let right_drag = response.dragged_by(egui::PointerButton::Secondary);
        let alt_left_drag = modifiers.alt && response.dragged_by(egui::PointerButton::Primary);
        if middle_drag || right_drag || alt_left_drag {
            let delta = response.drag_delta();
            if let Ok(mut eng) = self.engine_arc.lock() {
                let cam = eng.scene_mut().active_camera_mut();
                if modifiers.shift {
                    cam.pan(delta.x, delta.y);
                } else {
                    cam.orbit(delta.x * 0.007, delta.y * 0.007);
                }
            }
        }

        // Primary pointer: Sculpting (in Sculpt Mode) OR Gizmo drag / BVH raycast picking
        if !modifiers.alt && self.state.interaction_mode == InteractionMode::Sculpt {
            if let (Some(pos), Some(sel_id)) = (pointer_pos, self.state.selected_entity) {
                if response.drag_started_by(egui::PointerButton::Primary) {
                    if let Ok(eng) = self.engine_arc.lock() {
                        if let Some(mid) = eng.scene().entities.get(&sel_id).and_then(|e| e.mesh_id) {
                            if let Some(asset) = eng.scene().meshes.get(&mid) {
                                self.state.sculpt_pre_mesh = Some((sel_id, asset.mesh.clone()));
                            }
                        }
                    }
                }
                if response.dragged_by(egui::PointerButton::Primary) {
                    let uv = Vec2::new(
                        (pos.x - rect.left()) / rect.width().max(1.0),
                        (pos.y - rect.top()) / rect.height().max(1.0),
                    );
                    if let Ok(mut eng) = self.engine_arc.lock() {
                        let ray = eng.scene().active_camera().ray_from_uv(uv, aspect);
                        if let Some(hit) = eng.scene_mut().raycast(&ray, 300.0) {
                            if hit.entity_id == sel_id {
                                let inv = eng.scene().world_matrix(sel_id).inverse();
                                let local_pt = inv.transform_point3(Vec3::from_array(hit.point));
                                let sign = if modifiers.ctrl { -1.0 } else { 1.0 };
                                let stroke = SculptStroke {
                                    brush: self.state.sculpt_brush,
                                    points: vec![local_pt.to_array()],
                                    radius: self.state.sculpt_radius,
                                    strength: self.state.sculpt_strength * sign,
                                    falloff: BrushFalloff::Smooth,
                                    symmetry_x: self.state.sculpt_symmetry_x,
                                    symmetry_y: false,
                                    symmetry_z: false,
                                };
                                if let Some(mid) =
                                    eng.scene().entities.get(&sel_id).and_then(|e| e.mesh_id)
                                {
                                    if let Some(asset) = eng.scene_mut().meshes.get_mut(&mid) {
                                        let r = apply_sculpt_stroke(&mut asset.mesh, &stroke);
                                        self.state.status_message = format!(
                                            "Sculpt {:?}: {} verts ({:.2} ms)",
                                            stroke.brush, r.affected_vertices, r.stroke_ms
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                if response.drag_stopped_by(egui::PointerButton::Primary) {
                    if let Some((sid, pre_mesh)) = self.state.sculpt_pre_mesh.take() {
                        if let Ok(mut eng) = self.engine_arc.lock() {
                            if let Some(mid) = eng.scene().entities.get(&sid).and_then(|e| e.mesh_id) {
                                if let Some(final_mesh) =
                                    eng.scene().meshes.get(&mid).map(|a| a.mesh.clone())
                                {
                                    if let Some(asset) = eng.scene_mut().meshes.get_mut(&mid) {
                                        asset.mesh = pre_mesh;
                                    }
                                    let _ = eng.execute(
                                        Command::ReplaceMesh {
                                            entity_id: sid,
                                            mesh: final_mesh,
                                        },
                                        CommandSource::Ui,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        } else if !modifiers.alt {
            if response.drag_started_by(egui::PointerButton::Primary) {
                if let (Some(pos), Some(sel_id)) = (pointer_pos, self.state.selected_entity) {
                    let uv = Vec2::new(
                        (pos.x - rect.left()) / rect.width().max(1.0),
                        (pos.y - rect.top()) / rect.height().max(1.0),
                    );
                    if let Ok(eng) = self.engine_arc.lock() {
                        let scene = eng.scene();
                        let cam = scene.active_camera();
                        let ray = cam.ray_from_uv(uv, aspect);
                        if let Some(ent) = scene.entities.get(&sel_id) {
                            let origin = scene.world_matrix(sel_id).transform_point3(Vec3::ZERO);
                            if let Some(axis) =
                                pick_gizmo_axis(&ray, origin, cam.position, self.state.gizmo_mode)
                            {
                                let axis_dir = match axis {
                                    GizmoAxis::X => Vec3::X,
                                    GizmoAxis::Y => Vec3::Y,
                                    GizmoAxis::Z => Vec3::Z,
                                };
                                let t0 = prism_math::closest_t_on_axis(origin, axis_dir, &ray);
                                self.state.gizmo_drag = Some(GizmoDrag {
                                    entity_id: sel_id,
                                    axis,
                                    mode: self.state.gizmo_mode,
                                    start_transform: ent.transform,
                                    start_axis_t: t0,
                                    start_cursor: pos,
                                });
                            }
                        }
                    }
                }
            }

            if response.dragged_by(egui::PointerButton::Primary) {
                if let (Some(pos), Some(drag)) = (pointer_pos, self.state.gizmo_drag.clone()) {
                    let uv = Vec2::new(
                        (pos.x - rect.left()) / rect.width().max(1.0),
                        (pos.y - rect.top()) / rect.height().max(1.0),
                    );
                    if let Ok(mut eng) = self.engine_arc.lock() {
                        let cam = eng.scene().active_camera().clone();
                        let ray = cam.ray_from_uv(uv, aspect);
                        let axis_dir = match drag.axis {
                            GizmoAxis::X => Vec3::X,
                            GizmoAxis::Y => Vec3::Y,
                            GizmoAxis::Z => Vec3::Z,
                        };
                        let origin = drag.start_transform.translation;
                        let t_now = prism_math::closest_t_on_axis(origin, axis_dir, &ray);
                        let delta_t = t_now - drag.start_axis_t;

                        if let Some(ent) = eng.scene_mut().entities.get_mut(&drag.entity_id) {
                            match drag.mode {
                                GizmoMode::Translate => {
                                    ent.transform.translation =
                                        drag.start_transform.translation + axis_dir * delta_t;
                                }
                                GizmoMode::Scale => {
                                    let factor = (1.0 + delta_t * 0.5).clamp(0.05, 20.0);
                                    let mut s = drag.start_transform.scale;
                                    match drag.axis {
                                        GizmoAxis::X => s.x *= factor,
                                        GizmoAxis::Y => s.y *= factor,
                                        GizmoAxis::Z => s.z *= factor,
                                    }
                                    ent.transform.scale = s;
                                }
                                GizmoMode::Rotate => {
                                    let dx = (pos.x - drag.start_cursor.x) * 0.6;
                                    let mut deg = drag.start_transform.euler_deg();
                                    match drag.axis {
                                        GizmoAxis::X => deg.x += dx,
                                        GizmoAxis::Y => deg.y += dx,
                                        GizmoAxis::Z => deg.z += dx,
                                    }
                                    ent.transform.set_euler_deg(deg);
                                }
                                GizmoMode::None => {}
                            }
                        }
                    }
                }
            }

            if response.drag_stopped_by(egui::PointerButton::Primary) {
                if let Some(drag) = self.state.gizmo_drag.take() {
                    // Commit final gizmo edit through CommandEngine so it gets a clean single Undo record!
                    if let Ok(mut eng) = self.engine_arc.lock() {
                        if let Some(final_tf) =
                            eng.scene().entities.get(&drag.entity_id).map(|e| e.transform)
                        {
                            // Restore pre-drag state, then execute deterministic Command
                            if let Some(ent) = eng.scene_mut().entities.get_mut(&drag.entity_id) {
                                ent.transform = drag.start_transform;
                            }
                            let _ = eng.execute(
                                Command::TransformEntity {
                                    entity_id: drag.entity_id,
                                    translation: Some(final_tf.translation.to_array()),
                                    rotation_deg: Some(final_tf.euler_deg().to_array()),
                                    scale: Some(final_tf.scale.to_array()),
                                    relative: false,
                                },
                                CommandSource::Ui,
                            );
                            self.state.status_message =
                                format!("Transformed entity #{} (undoable)", drag.entity_id);
                        }
                    }
                }
            }

            if response.clicked_by(egui::PointerButton::Primary) {
                if let Some(pos) = pointer_pos {
                    let uv = Vec2::new(
                        (pos.x - rect.left()) / rect.width().max(1.0),
                        (pos.y - rect.top()) / rect.height().max(1.0),
                    );
                    if let Ok(mut eng) = self.engine_arc.lock() {
                        let ray = eng.scene().active_camera().ray_from_uv(uv, aspect);
                        let hit = eng.scene_mut().raycast(&ray, 300.0);
                        match hit {
                            Some(h) => {
                                self.state.selected_entity = Some(h.entity_id);
                                self.state.status_message = format!(
                                    "Selected '{}' (#{}) at dist {:.2}m",
                                    h.entity_name, h.entity_id, h.distance
                                );
                            }
                            None => {
                                self.state.selected_entity = None;
                            }
                        }
                    }
                }
            }
        }

        // Floating HUD overlay inside viewport (top-left quick camera pills)
        let hud_rect = egui::Rect::from_min_size(
            rect.min + EguiVec2::new(10.0, 10.0),
            EguiVec2::new(340.0, 28.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(hud_rect), |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(16, 18, 22, 195))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui.small_button("Persp").clicked() {
                            self.state.snap_camera_view(
                                self.engine_arc,
                                Vec3::new(0.6, 0.45, 0.72),
                                "Perspective View",
                            );
                        }
                        if ui.small_button("Front").clicked() {
                            self.state
                                .snap_camera_view(self.engine_arc, Vec3::Z, "Front View");
                        }
                        if ui.small_button("Right").clicked() {
                            self.state
                                .snap_camera_view(self.engine_arc, Vec3::X, "Right View");
                        }
                        if ui.small_button("Top").clicked() {
                            self.state.snap_camera_view(
                                self.engine_arc,
                                Vec3::new(0.001, 1.0, 0.001),
                                "Top View",
                            );
                        }
                        ui.separator();
                        let hud_stat = if self.state.shading == ShadingMode::PathTrace {
                            format!("GPU PT · {} SPP", self.state.pathtrace_spp)
                        } else {
                            format!("{} FPS", self.state.stats.fps.round())
                        };
                        ui.label(
                            RichText::new(hud_stat)
                                .small()
                                .monospace()
                                .color(Color32::from_rgb(242, 153, 50)),
                        );
                    });
                });
        });
    }

    fn draw_outliner(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.add(
                egui::TextEdit::singleline(&mut self.state.search_query)
                    .desired_width(ui.available_width()),
            );
        });

        ui.horizontal_wrapped(|ui| {
            let mut spawn = |name: &str, prim: PrimitiveSpec, y: f32| {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    let count = eng.scene().entities.len() + 1;
                    if let Ok(res) = eng.execute(
                        Command::CreatePrimitive {
                            name: format!("{name}_{count}"),
                            primitive: prim,
                            translation: [0.0, y, 0.0],
                            rotation_deg: [0.0; 3],
                            scale: [1.0; 3],
                            material_id: None,
                            parent: None,
                            tags: vec!["user".into()],
                            metadata: serde_json::Value::Null,
                        },
                        CommandSource::Ui,
                    ) {
                        self.state.selected_entity = res.entity_id;
                        self.state.status_message = res.summary;
                    }
                }
            };

            if ui.small_button("+ Cube").clicked() {
                spawn("Cube", PrimitiveSpec::Cube { size: [1.0; 3] }, 0.5);
            }
            if ui.small_button("+ Sphere").clicked() {
                spawn(
                    "Sphere",
                    PrimitiveSpec::UvSphere {
                        radius: 0.55,
                        segments: 36,
                        rings: 18,
                    },
                    0.55,
                );
            }
            if ui.small_button("+ Torus").clicked() {
                spawn(
                    "Torus",
                    PrimitiveSpec::Torus {
                        major_radius: 0.6,
                        minor_radius: 0.22,
                        major_segments: 40,
                        minor_segments: 20,
                    },
                    0.6,
                );
            }
            if ui.small_button("+ Cylinder").clicked() {
                spawn(
                    "Cylinder",
                    PrimitiveSpec::Cylinder {
                        radius: 0.45,
                        height: 1.2,
                        segments: 32,
                    },
                    0.6,
                );
            }
            if ui.small_button("+ Cone").clicked() {
                spawn(
                    "Cone",
                    PrimitiveSpec::Cone {
                        radius: 0.5,
                        height: 1.2,
                        segments: 32,
                    },
                    0.6,
                );
            }
            if ui.small_button("+ Light").clicked() {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    let light_num = eng.scene().lights.len() + 1;
                    let _ = eng.execute(
                        Command::CreateLight {
                            name: format!("PointLight_{light_num}"),
                            kind: LightKind::Point,
                            position: [2.0, 3.5, 2.0],
                            direction: [0.0, -1.0, 0.0],
                            color: [1.0, 0.92, 0.80],
                            intensity: 16.0,
                            range: 20.0,
                            cast_shadows: false,
                        },
                        CommandSource::Ui,
                    );
                }
            }
        });
        ui.separator();

        let query = self.state.search_query.to_ascii_lowercase();
        let rows: Vec<(EntityId, String, bool, usize)> = self
            .engine_arc
            .lock()
            .map(|e| {
                e.scene()
                    .entities
                    .values()
                    .filter(|ent| query.is_empty() || ent.name.to_ascii_lowercase().contains(&query))
                    .map(|ent| {
                        let tris = ent
                            .mesh_id
                            .and_then(|mid| e.scene().meshes.get(&mid))
                            .map(|m| m.mesh.triangle_count())
                            .unwrap_or(0);
                        (ent.id, ent.name.clone(), ent.visible, tris)
                    })
                    .collect()
            })
            .unwrap_or_default();

        egui::ScrollArea::vertical().show(ui, |ui| {
            for (eid, name, visible, tris) in rows {
                ui.horizontal(|ui| {
                    let eye = if visible { "V" } else { "-" };
                    if ui.small_button(eye).clicked() {
                        if let Ok(mut eng) = self.engine_arc.lock() {
                            let _ = eng.execute(
                                Command::SetVisibility {
                                    entity_id: eid,
                                    visible: !visible,
                                },
                                CommandSource::Ui,
                            );
                        }
                    }
                    let selected = self.state.selected_entity == Some(eid);
                    let short_name = if name.chars().count() > 15 {
                        format!("{}..", name.chars().take(13).collect::<String>())
                    } else {
                        name.clone()
                    };
                    if ui
                        .selectable_label(selected, format!("{short_name} #{eid}"))
                        .clicked()
                    {
                        self.state.selected_entity = Some(eid);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{tris}t")).small().monospace().weak());
                    });
                });
            }
        });
    }

    fn draw_inspector(&mut self, ui: &mut Ui) {
        let Some(eid) = self.state.selected_entity else {
            ui.label(RichText::new("Click any object in the 3D viewport or Outliner to inspect.").weak());
            return;
        };

        let snapshot = self.engine_arc.lock().ok().and_then(|eng| {
            let ent = eng.scene().entities.get(&eid)?.clone();
            let bounds = eng.scene().world_aabb(eid);
            let mats: Vec<(MaterialId, String)> = eng
                .scene()
                .materials
                .values()
                .map(|m| (m.id, m.name.clone()))
                .collect();
            Some((ent, bounds, mats))
        });

        let Some((ent, bounds, mats)) = snapshot else {
            self.state.selected_entity = None;
            return;
        };

        ui.heading(format!("{}  (#{})", ent.name, ent.id));
        ui.separator();

        let mut pos = ent.transform.translation.to_array();
        let mut rot = ent.transform.euler_deg().to_array();
        let mut scl = ent.transform.scale.to_array();
        let mut changed = false;

        egui::Grid::new("transform_grid")
            .num_columns(4)
            .spacing([6.0, 6.0])
            .show(ui, |ui| {
                ui.label("Location");
                for v in &mut pos {
                    changed |= ui.add(egui::DragValue::new(v).speed(0.05).fixed_decimals(2)).changed();
                }
                ui.end_row();

                ui.label("Rotation°");
                for v in &mut rot {
                    changed |= ui.add(egui::DragValue::new(v).speed(1.0).fixed_decimals(1)).changed();
                }
                ui.end_row();

                ui.label("Scale");
                for v in &mut scl {
                    changed |= ui
                        .add(
                            egui::DragValue::new(v)
                                .speed(0.02)
                                .range(0.01..=100.0)
                                .fixed_decimals(2),
                        )
                        .changed();
                }
                ui.end_row();
            });

        if changed {
            if let Ok(mut eng) = self.engine_arc.lock() {
                let _ = eng.execute(
                    Command::TransformEntity {
                        entity_id: eid,
                        translation: Some(pos),
                        rotation_deg: Some(rot),
                        scale: Some(scl),
                        relative: false,
                    },
                    CommandSource::Ui,
                );
            }
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Material:");
            let cur_mat_name = ent
                .material_id
                .and_then(|mid| mats.iter().find(|(id, _)| *id == mid).map(|(_, n)| n.as_str()))
                .unwrap_or("None");
            egui::ComboBox::from_id_salt("entity_mat_combo")
                .selected_text(cur_mat_name)
                .show_ui(ui, |ui| {
                    for (mid, mname) in &mats {
                        if ui
                            .selectable_label(ent.material_id == Some(*mid), mname)
                            .clicked()
                        {
                            if let Ok(mut eng) = self.engine_arc.lock() {
                                let _ = eng.execute(
                                    Command::AssignMaterial {
                                        entity_id: eid,
                                        material_id: *mid,
                                    },
                                    CommandSource::Ui,
                                );
                            }
                        }
                    }
                });
        });

        if let Some(b) = bounds {
            let sz = b.size();
            ui.label(
                RichText::new(format!(
                    "Bounds: {:.2} × {:.2} × {:.2} m",
                    sz.x, sz.y, sz.z
                ))
                .small()
                .monospace()
                .weak(),
            );
        }

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Align Ground").clicked() {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    let _ = eng.execute(
                        Command::PlaceRelative {
                            entity_id: eid,
                            target_id: None,
                            relation: SpatialRelation::AlignGround,
                            gap: 0.0,
                        },
                        CommandSource::Ui,
                    );
                }
            }
            if ui.button("Duplicate").clicked() {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    if let Ok(res) = eng.execute(
                        Command::DuplicateEntity {
                            entity_id: eid,
                            new_name: None,
                            offset: [1.5, 0.0, 0.0],
                        },
                        CommandSource::Ui,
                    ) {
                        self.state.selected_entity = res.entity_id;
                    }
                }
            }
            if ui.button("Delete").clicked() {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    let _ = eng.execute(
                        Command::DeleteEntity {
                            entity_id: eid,
                            recursive: true,
                        },
                        CommandSource::Ui,
                    );
                    self.state.selected_entity = None;
                }
            }
        });

        // Phase 2: Half-Edge Modeling, CSG Boolean & Sculpting Controls
        ui.separator();
        ui.label(RichText::new("Half-Edge Modeling (Phase 2)").strong());
        ui.horizontal_wrapped(|ui| {
            let mut run_cmd = |cmd: Command| {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    match eng.execute(cmd, CommandSource::Ui) {
                        Ok(r) => self.state.status_message = r.summary,
                        Err(e) => self.state.status_message = format!("Edit error: {e}"),
                    }
                }
            };
            if ui.small_button("Extrude Top").clicked() {
                run_cmd(Command::MeshExtrude {
                    entity_id: eid,
                    face_indices: vec![],
                    normal_filter: Some([0.0, 1.0, 0.0]),
                    min_dot: 0.85,
                    distance: 0.45,
                    direction: None,
                });
            }
            if ui.small_button("Inset Top").clicked() {
                run_cmd(Command::MeshInset {
                    entity_id: eid,
                    face_indices: vec![],
                    normal_filter: Some([0.0, 1.0, 0.0]),
                    min_dot: 0.85,
                    thickness: 0.25,
                    depth: 0.0,
                });
            }
            if ui.small_button("Bevel").clicked() {
                run_cmd(Command::MeshBevel {
                    entity_id: eid,
                    width: 0.14,
                    segments: 1,
                });
            }
            if ui.small_button("Subdivide (CC)").clicked() {
                run_cmd(Command::MeshSubdivide {
                    entity_id: eid,
                    iterations: 1,
                });
            }
            if ui.small_button("Smooth").clicked() {
                run_cmd(Command::MeshSmooth {
                    entity_id: eid,
                    iterations: 3,
                    factor: 0.4,
                });
            }
            if ui.small_button("Mirror X").clicked() {
                run_cmd(Command::MeshMirror {
                    entity_id: eid,
                    axis: 0,
                    keep_original: true,
                });
            }
        });

        // CSG Boolean quick panel
        let other_ents: Vec<(EntityId, String)> = self
            .engine_arc
            .lock()
            .map(|e| {
                e.scene()
                    .entities
                    .values()
                    .filter(|x| x.id != eid && x.mesh_id.is_some())
                    .map(|x| (x.id, x.name.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if !other_ents.is_empty() {
            if self.state.boolean_cutter.is_none() || self.state.boolean_cutter == Some(eid) {
                self.state.boolean_cutter = Some(other_ents[0].0);
            }
            ui.horizontal(|ui| {
                ui.label("CSG Cutter:");
                let cname = self
                    .state
                    .boolean_cutter
                    .and_then(|cid| other_ents.iter().find(|(i, _)| *i == cid).map(|(_, n)| n.as_str()))
                    .unwrap_or("Pick");
                egui::ComboBox::from_id_salt("csg_cutter_combo")
                    .selected_text(cname)
                    .show_ui(ui, |ui| {
                        for (cid, name) in &other_ents {
                            ui.selectable_value(&mut self.state.boolean_cutter, Some(*cid), name);
                        }
                    });
            });
            if let Some(cutter_id) = self.state.boolean_cutter {
                ui.horizontal(|ui| {
                    for (lbl, op) in [
                        ("Union", BooleanOp::Union),
                        ("Diff", BooleanOp::Difference),
                        ("Intersect", BooleanOp::Intersection),
                    ] {
                        if ui.small_button(lbl).clicked() {
                            if let Ok(mut eng) = self.engine_arc.lock() {
                                if let Ok(r) = eng.execute(
                                    Command::MeshBoolean {
                                        target_entity_id: eid,
                                        cutter_entity_id: cutter_id,
                                        boolean_op: op,
                                        delete_cutter: false,
                                    },
                                    CommandSource::Ui,
                                ) {
                                    self.state.status_message = r.summary;
                                }
                            }
                        }
                    }
                });
            }
        }

        // Sculpt Brush Settings (shown cleanly whenever in Sculpt Mode)
        if self.state.interaction_mode == InteractionMode::Sculpt {
            ui.separator();
            ui.label(RichText::new("Sculpt Brushes (Drag on Mesh)").strong().color(Color32::from_rgb(242, 153, 50)));
            ui.horizontal_wrapped(|ui| {
                for (b, lbl) in [
                    (SculptBrushKind::Draw, "Draw"),
                    (SculptBrushKind::Clay, "Clay"),
                    (SculptBrushKind::Smooth, "Smooth"),
                    (SculptBrushKind::Inflate, "Inflate"),
                    (SculptBrushKind::Pinch, "Pinch"),
                    (SculptBrushKind::Crease, "Crease"),
                ] {
                    ui.selectable_value(&mut self.state.sculpt_brush, b, lbl);
                }
            });
            ui.add(egui::Slider::new(&mut self.state.sculpt_radius, 0.05..=2.0).text("Radius"));
            ui.add(egui::Slider::new(&mut self.state.sculpt_strength, 0.01..=0.4).text("Strength"));
            ui.checkbox(&mut self.state.sculpt_symmetry_x, "X Symmetry");
        }
    }

    fn draw_materials(&mut self, ui: &mut Ui) {
        let mats = self
            .engine_arc
            .lock()
            .map(|e| e.scene().materials.values().cloned().collect::<Vec<_>>())
            .unwrap_or_default();

        ui.horizontal(|ui| {
            ui.heading("Materials");
            if ui.small_button("+ New PBR").clicked() {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    if let Ok(res) = eng.execute(
                        Command::CreateMaterial {
                            name: format!("Material_{}", mats.len() + 1),
                            base_color: [0.85, 0.35, 0.25, 1.0],
                            metallic: 0.2,
                            roughness: 0.3,
                            emissive: [0.0; 3],
                            emissive_strength: 0.0,
                            ior: 1.5,
                            transmission: 0.0,
                            clearcoat: 0.0,
                        },
                        CommandSource::Ui,
                    ) {
                        self.state.selected_material = res.material_id;
                    }
                }
            }
        });

        if self.state.selected_material.is_none() {
            self.state.selected_material = mats.first().map(|m| m.id);
        }

        ui.horizontal_wrapped(|ui| {
            for m in &mats {
                let sel = self.state.selected_material == Some(m.id);
                if ui.selectable_label(sel, &m.name).clicked() {
                    self.state.selected_material = Some(m.id);
                }
            }
        });

        if let Some(mid) = self.state.selected_material {
            if let Some(mut mat) = mats.into_iter().find(|m| m.id == mid) {
                ui.separator();
                let mut changed = false;
                let mut rgb = [mat.base_color[0], mat.base_color[1], mat.base_color[2]];
                ui.horizontal(|ui| {
                    ui.label("Base Color:");
                    if ui.color_edit_button_rgb(&mut rgb).changed() {
                        mat.base_color[0] = rgb[0];
                        mat.base_color[1] = rgb[1];
                        mat.base_color[2] = rgb[2];
                        changed = true;
                    }
                });
                changed |= ui
                    .add(egui::Slider::new(&mut mat.metallic, 0.0..=1.0).text("Metallic"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut mat.roughness, 0.04..=1.0).text("Roughness"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut mat.clearcoat, 0.0..=1.0).text("Clearcoat"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut mat.transmission, 0.0..=1.0).text("Glass"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut mat.emissive_strength, 0.0..=10.0).text("Emission"))
                    .changed();
                if mat.emissive_strength > 0.0 && mat.emissive == [0.0, 0.0, 0.0] {
                    mat.emissive = [mat.base_color[0], mat.base_color[1], mat.base_color[2]];
                }
                if changed {
                    if let Ok(mut eng) = self.engine_arc.lock() {
                        let _ = eng.execute(
                            Command::UpdateMaterial {
                                material_id: mid,
                                name: None,
                                base_color: Some(mat.base_color),
                                metallic: Some(mat.metallic),
                                roughness: Some(mat.roughness),
                                emissive: Some(mat.emissive),
                                emissive_strength: Some(mat.emissive_strength),
                                ior: Some(mat.ior),
                                transmission: Some(mat.transmission),
                                clearcoat: Some(mat.clearcoat),
                            },
                            CommandSource::Ui,
                        );
                    }
                }

                // Phase 3: Procedural PBR Shader Node Graph presets
                ui.separator();
                ui.label(RichText::new("Procedural Shader Nodes (Albedo+Normal+MR)").small().strong());
                ui.horizontal_wrapped(|ui| {
                    for (lbl, preset) in [
                        ("Marble", ShaderNodeGraph::preset_marble()),
                        ("Wood", ShaderNodeGraph::preset_wood()),
                        ("Checker", ShaderNodeGraph::preset_checker()),
                        ("Cyber", ShaderNodeGraph::preset_cyber_grid()),
                        ("Brushed", ShaderNodeGraph::preset_brushed_metal()),
                    ] {
                        if ui.small_button(lbl).clicked() {
                            if let Ok(mut eng) = self.engine_arc.lock() {
                                if let Ok(r) = eng.execute(
                                    Command::SetShaderNodeGraph {
                                        material_id: mid,
                                        graph: preset,
                                    },
                                    CommandSource::Ui,
                                ) {
                                    self.state.status_message = r.summary;
                                }
                            }
                        }
                    }
                });
            }
        }

        ui.separator();
        ui.heading("Studio World");
        if let Ok(mut eng) = self.engine_arc.lock() {
            let env = &mut eng.scene_mut().environment;
            ui.add(egui::Slider::new(&mut env.exposure, 0.2..=3.0).text("Exposure"));
            ui.add(egui::Slider::new(&mut env.ambient_intensity, 0.0..=2.0).text("IBL Ambient"));
        }
    }

    fn draw_ai_activity(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Live MCP Endpoint:")
                    .strong()
                    .color(Color32::from_rgb(76, 217, 123)),
            );
            ui.monospace(format!("http://{}/mcp", self.state.mcp_addr));
            ui.separator();
            ui.label("Snapshot:");
            ui.add(
                egui::TextEdit::singleline(&mut self.state.snapshot_name).desired_width(110.0),
            );
            if ui.small_button("Save").clicked() {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    eng.create_snapshot(self.state.snapshot_name.clone());
                    self.state.status_message =
                        format!("Saved snapshot '{}'", self.state.snapshot_name);
                }
            }
            if ui.small_button("Restore").clicked() {
                if let Ok(mut eng) = self.engine_arc.lock() {
                    let _ = eng.restore_snapshot(&self.state.snapshot_name, CommandSource::Ui);
                }
            }
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut self.state.export_path).desired_width(130.0));
            if ui.small_button("Export GLB/OBJ/USD").clicked() {
                if let Ok(eng) = self.engine_arc.lock() {
                    match prism_io::export_asset(eng.scene(), &self.state.export_path) {
                        Ok(()) => {
                            self.state.status_message =
                                format!("Exported {}", self.state.export_path);
                        }
                        Err(e) => {
                            self.state.status_message = format!("Export failed: {e}");
                        }
                    }
                }
            }
        });
        ui.separator();

        let entries: Vec<_> = self
            .engine_arc
            .lock()
            .map(|e| e.recent_log().iter().rev().take(40).cloned().collect())
            .unwrap_or_default();

        egui::ScrollArea::vertical().show(ui, |ui| {
            if entries.is_empty() {
                ui.label(
                    RichText::new(
                        "No commands yet. Connect any MCP AI agent (Antigravity / Claude / Cursor) to drive this viewport live!",
                    )
                    .weak(),
                );
            }
            for item in entries {
                ui.horizontal(|ui| {
                    let (badge, col) = match item.source {
                        CommandSource::Mcp => ("[MCP]", Color32::from_rgb(242, 153, 50)),
                        CommandSource::Ui => ("[UI] ", Color32::from_rgb(90, 170, 255)),
                        CommandSource::Script => ("[SCR]", Color32::from_rgb(175, 130, 255)),
                        CommandSource::System => ("[SYS]", Color32::from_rgb(140, 150, 165)),
                    };
                    ui.label(RichText::new(format!("#{:03}", item.seq)).small().monospace().weak());
                    ui.label(RichText::new(badge).small().monospace().strong().color(col));
                    ui.label(RichText::new(&item.label).small());
                    if item.steps > 1 {
                        ui.label(
                            RichText::new(format!("({} atomic steps)", item.steps))
                                .small()
                                .weak(),
                        );
                    }
                });
            }
        });
    }
}

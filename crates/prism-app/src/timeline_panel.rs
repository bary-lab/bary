use egui::{Color32, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use prism_command::{Command, CommandEngine, CommandSource};
use prism_geo::{BodyMotion, ColliderShape, PrimitiveSpec, RigidBodyState};
use prism_scene::{EntityId, InterpolationMode, TrackTarget};
use std::sync::{Arc, Mutex};

pub struct TimelineUiState {
    pub playing_animation: bool,
    pub simulating_physics: bool,
    pub audit_summary: String,
}

impl Default for TimelineUiState {
    fn default() -> Self {
        Self {
            playing_animation: false,
            simulating_physics: false,
            audit_summary: String::new(),
        }
    }
}

/// Draws the Phase 4 Timeline / Dope Sheet, Physics Simulation controls, Skeletal Rigging quick-bind,
/// and AI Scene Quality Audit bar.
pub fn draw_timeline_physics_panel(
    ui: &mut Ui,
    tl: &mut TimelineUiState,
    selected_entity: Option<EntityId>,
    engine_arc: &Arc<Mutex<CommandEngine>>,
    status_message: &mut String,
) {
    let (mut cur_time, duration, fps, kf_times, track_count) = engine_arc
        .lock()
        .map(|e| {
            let a = &e.scene().animation;
            (a.current_time, a.duration, a.fps, a.keyframe_times(), a.tracks.len())
        })
        .unwrap_or((0.0, 5.0, 30.0, vec![], 0));

    // Row 1: Playback + Keyframe + Physics Controls
    ui.horizontal_wrapped(|ui| {
        let play_lbl = if tl.playing_animation {
            "Pause"
        } else {
            "Play Anim"
        };
        if ui.button(play_lbl).clicked() {
            tl.playing_animation = !tl.playing_animation;
            if tl.playing_animation {
                tl.simulating_physics = false;
            }
        }
        if ui.small_button("|< 0s").clicked() {
            tl.playing_animation = false;
            if let Ok(mut eng) = engine_arc.lock() {
                eng.scene_mut().evaluate_animation(0.0);
            }
        }
        ui.label(
            RichText::new(format!("{:.2}s / {:.1}s ({:.0} fps · {} tracks)", cur_time, duration, fps, track_count))
                .small()
                .monospace(),
        );

        ui.separator();
        if ui.small_button("+ Keyframe (I)").clicked() {
            if let Some(eid) = selected_entity {
                if let Ok(mut eng) = engine_arc.lock() {
                    if let Some(ent) = eng.scene().entities.get(&eid).cloned() {
                        let t = eng.scene().animation.current_time;
                        let p = ent.transform.translation.to_array();
                        let r = ent.transform.euler_deg().to_array();
                        let s = ent.transform.scale.to_array();
                        let _ = eng.execute_batch(
                            vec![
                                Command::AnimAddKeyframe {
                                    target: TrackTarget::EntityTranslation { entity_id: eid },
                                    time: t,
                                    value: [p[0], p[1], p[2], 0.0],
                                    interpolation: InterpolationMode::CubicBezier,
                                },
                                Command::AnimAddKeyframe {
                                    target: TrackTarget::EntityRotationEuler { entity_id: eid },
                                    time: t,
                                    value: [r[0], r[1], r[2], 0.0],
                                    interpolation: InterpolationMode::CubicBezier,
                                },
                                Command::AnimAddKeyframe {
                                    target: TrackTarget::EntityScale { entity_id: eid },
                                    time: t,
                                    value: [s[0], s[1], s[2], 0.0],
                                    interpolation: InterpolationMode::CubicBezier,
                                },
                            ],
                            format!("Keyframe #{eid} @{t:.2}s"),
                            CommandSource::Ui,
                            false,
                        );
                        *status_message = format!("Keyframed #{eid} at {t:.2}s");
                    }
                }
            }
        }

        ui.separator();
        let phys_lbl = if tl.simulating_physics {
            "Stop Physics"
        } else {
            "Live Physics"
        };
        if ui.button(phys_lbl).clicked() {
            tl.simulating_physics = !tl.simulating_physics;
            if tl.simulating_physics {
                tl.playing_animation = false;
                *status_message = "Live Rigid-Body & XPBD Cloth simulation running (60 Hz)".into();
            }
        }
        if ui.small_button("+ Drop Rigid Sphere").clicked() {
            if let Ok(mut eng) = engine_arc.lock() {
                let n = eng.scene().entities.len() + 1;
                if let Ok(res) = eng.execute(
                    Command::CreatePrimitive {
                        name: format!("PhysBall_{n}"),
                        primitive: PrimitiveSpec::UvSphere {
                            radius: 0.42,
                            segments: 28,
                            rings: 14,
                        },
                        translation: [((n as f32 * 0.7).sin()) * 0.8, 3.8, ((n as f32 * 1.1).cos()) * 0.6],
                        rotation_deg: [0.0; 3],
                        scale: [1.0; 3],
                        material_id: None,
                        parent: None,
                        tags: vec!["physics".into()],
                        metadata: serde_json::Value::Null,
                    },
                    CommandSource::Ui,
                ) {
                    if let Some(eid) = res.entity_id {
                        let _ = eng.execute(
                            Command::PhysicsSetRigidBody {
                                entity_id: eid,
                                body: Some(RigidBodyState {
                                    motion: BodyMotion::Dynamic,
                                    collider: ColliderShape::Sphere { radius: 0.42 },
                                    mass: 1.0,
                                    restitution: 0.65,
                                    friction: 0.35,
                                    velocity: [0.0; 3],
                                    angular_velocity: [0.0; 3],
                                }),
                            },
                            CommandSource::Ui,
                        );
                        tl.simulating_physics = true;
                        *status_message = format!("Dropped dynamic rigid body #{eid}");
                    }
                }
            }
        }
        if ui.small_button("+ Spawn XPBD Cloth").clicked() {
            if let Ok(mut eng) = engine_arc.lock() {
                let mat_id = eng
                    .execute(
                        Command::CreateMaterial {
                            name: "SilkCloth".into(),
                            base_color: [0.88, 0.22, 0.34, 1.0],
                            metallic: 0.05,
                            roughness: 0.55,
                            emissive: [0.0; 3],
                            emissive_strength: 0.0,
                            ior: 1.45,
                            transmission: 0.0,
                            clearcoat: 0.15,
                        },
                        CommandSource::Ui,
                    )
                    .ok()
                    .and_then(|r| r.material_id);
                if let Ok(res) = eng.execute(
                    Command::CreatePrimitive {
                        name: "SilkClothDrape".into(),
                        primitive: PrimitiveSpec::Plane {
                            width: 2.6,
                            depth: 2.6,
                            subdivisions_x: 18,
                            subdivisions_z: 18,
                        },
                        translation: [0.0, 2.5, 0.0],
                        rotation_deg: [0.0; 3],
                        scale: [1.0; 3],
                        material_id: mat_id,
                        parent: None,
                        tags: vec!["cloth".into(), "physics".into()],
                        metadata: serde_json::Value::Null,
                    },
                    CommandSource::Ui,
                ) {
                    if let Some(eid) = res.entity_id {
                        let _ = eng.execute(
                            Command::PhysicsAttachCloth {
                                entity_id: eid,
                                pinned_vertices: vec![],
                                stiffness: 0.92,
                                wind: [0.5, 0.0, 0.2],
                            },
                            CommandSource::Ui,
                        );
                        tl.simulating_physics = true;
                        *status_message = "Spawned live XPBD Cloth drape!".into();
                    }
                }
            }
        }
        if ui.small_button("Bake Physics").clicked() {
            if let Ok(mut eng) = engine_arc.lock() {
                if let Ok(r) = eng.execute(
                    Command::PhysicsBakeToKeyframes {
                        frames: 90,
                        fps: 30.0,
                    },
                    CommandSource::Ui,
                ) {
                    tl.simulating_physics = false;
                    *status_message = r.summary;
                }
            }
        }
        if ui.small_button("AI Audit").clicked() {
            if let Ok(eng) = engine_arc.lock() {
                let ov = eng.scene().check_overlaps(0.005, true).len();
                let tris = eng.scene().total_triangles();
                let lights = eng.scene().lights.values().filter(|l| l.enabled).count();
                let score = (100i32 - (ov as i32) * 10 - if lights == 0 { 15 } else { 0 }).clamp(0, 100);
                tl.audit_summary = format!("Score: {score}/100 · {ov} overlaps · {lights} lights · {tris} tris");
                *status_message = format!("AI Audit -> {}", tl.audit_summary);
            }
        }
        if !tl.audit_summary.is_empty() {
            ui.label(
                RichText::new(&tl.audit_summary)
                    .small()
                    .color(Color32::from_rgb(76, 217, 123)),
            );
        }
    });

    ui.separator();

    // Row 2: Visual Timeline Scrubber Bar with Amber Keyframe Diamonds
    let bar_w = ui.available_width().max(200.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(bar_w, 34.0), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(18, 20, 25));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, Color32::from_rgb(48, 52, 62)),
        egui::StrokeKind::Outside,
    );

    // Tick marks every 0.5s
    let steps = (duration * 2.0).ceil().max(2.0) as i32;
    for s in 0..=steps {
        let t = s as f32 * 0.5;
        let x = rect.left() + (t / duration.max(0.1)).clamp(0.0, 1.0) * rect.width();
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.top() + 8.0)],
            Stroke::new(1.0, Color32::from_rgb(80, 86, 100)),
        );
        if s % 2 == 0 {
            painter.text(
                Pos2::new(x + 3.0, rect.top() + 3.0),
                egui::Align2::LEFT_TOP,
                format!("{:.0}s", t),
                egui::FontId::monospace(9.5),
                Color32::from_rgb(130, 138, 152),
            );
        }
    }

    // Keyframe amber diamonds
    for kt in kf_times {
        let x = rect.left() + (kt / duration.max(0.1)).clamp(0.0, 1.0) * rect.width();
        let cy = rect.center().y + 5.0;
        let r = 5.0;
        let pts = vec![
            Pos2::new(x, cy - r),
            Pos2::new(x + r, cy),
            Pos2::new(x, cy + r),
            Pos2::new(x - r, cy),
        ];
        painter.add(egui::Shape::convex_polygon(
            pts,
            Color32::from_rgb(242, 153, 50),
            Stroke::NONE,
        ));
    }

    // Playhead line
    let play_x = rect.left() + (cur_time / duration.max(0.1)).clamp(0.0, 1.0) * rect.width();
    painter.line_segment(
        [Pos2::new(play_x, rect.top()), Pos2::new(play_x, rect.bottom())],
        Stroke::new(2.0, Color32::from_rgb(76, 217, 123)),
    );

    if resp.clicked() || resp.dragged() {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            let frac = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
            cur_time = frac * duration;
            if let Ok(mut eng) = engine_arc.lock() {
                eng.scene_mut().evaluate_animation(cur_time);
            }
        }
    }
}

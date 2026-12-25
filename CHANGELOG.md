# Changelog

All notable changes to **Bary Studio** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.2.0] - 2026-12-25

### Added
- **Bi-Directional `BarySceneIR v1` Interchange (`crates/bary-io/src/bary_ir.rs`)**:
  - Full lossless export and import matching the shared cross-repo `bary.scene.v1` camelCase contract (`schema: "bary.scene.v1"`, `version: "1.0.0"`) for 1:1 parity with [`bary`](https://github.com/bary-lab/bary).
  - Preserves stable IDs, transforms (`position`, `rotationQuat`, `scale`), parent hierarchies, PBR materials (`baseColor`, `metallic`, `roughness`, `emissive`, `emissiveStrength`, `ior`, `transmission`, `alphaMode`, `alphaCutoff`, `doubleSided`), lights, cameras, physics metadata, exact local AABB bounds (`boundsMin`/`boundsMax`), and both parametric primitives and `meshInline` geometry.
  - Deterministic key ordering (`BTreeMap` parameter maps, signed-zero normalization, ID-sorted collections) for razor-clean `.bary.json` Git diffs.
- **Self-Contained Bary Web HTML Exporter (`crates/bary-io/src/web_export.rs`)**:
  - `export_scene_to_bary_web_html(&Scene, title)` produces a zero-external-dependency, `< 40 KB` single-file HTML5 showcase embedding canonical `bary.scene.v1` JSON, an interactive 3D orbit/wireframe viewport, and a live Scene IR tree & JSON inspector.
- **Scene Graph Safety & Undo Memory Governance**:
  - `Scene::set_parent` hierarchy cycle guard rejecting self-parenting, nonexistent parents, and arbitrary-depth cycles (`A -> B -> ... -> A`) with typed `SceneError::ParentCycle` / `SceneError::EntityNotFound`, plus visited-set cycle breaking in `world_matrix` and `is_effectively_visible`.
  - `Transform::validate()` / `Transform::sanitized()` and `Scene::set_entity_transform` rejecting non-finite (`NaN`/`Inf`) positions, scales, and zero-length quaternions across both `bary-scene` and `bary-command`.
  - Configurable `CommandEngine` Undo/Redo memory cap (`DEFAULT_MAX_HISTORY_DEPTH = 200`, `with_max_history_depth`, `max_history_depth`, `set_max_history_depth`) to prevent unbounded RAM growth during autonomous AI agent sessions.
  - Added `AlphaMode` (`Opaque`, `Mask`, `Blend`) and `alpha_cutoff` to `PbrMaterial`.
- **Hardened `verify-3d` Audit, Deterministic Auto-Fix & 4 New MCP Tools (72 Total)**:
  - Upgraded `ai_audit_scene` to detect and score mesh penetrations with exact MTV separation vectors, floating ungrounded entities with exact Y drop deltas, per-entity non-manifold edges and degenerate zero-area triangle counts, negative-determinant scales and non-finite transforms, camera frustum near-plane clipping / out-of-view entities, and dark/overexposed lighting.
  - Added `ai_autofix_scene` MCP tool to deterministically repair transforms, strip degenerate zero-area triangles, ground floating entities, separate mild penetrations via MTV, fix lighting/camera framing in one undoable transaction, and report before/after quality scores.
  - Added `export_bary_ir`, `import_bary_ir` (undoable via command bus), and `export_bary_web_html` MCP tools.
- **Three-Layer Open-Core & Dual-License Governance**:
  - Added [`ARCHITECTURE.md`](./ARCHITECTURE.md), [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md), [`CONTRIBUTING.md`](./CONTRIBUTING.md), [`SECURITY.md`](./SECURITY.md), and `CHANGELOG.md`.

### Changed
- Standardized all 8 acyclic workspace crates (`bary-math` → `bary-app`) on version `0.2.0`.
- Extended `OverlapReport` with `mtv` (Minimum Translation Vector) and `penetration_depth`.

---

## [0.1.0] - 2026-12-25

### Added
- Initial **Bary Studio** 8-crate pure-Rust 3D creation engine & desktop workbench (`wgpu` + `egui_dock`).
- Cinema GPU Compute Path Tracer (Principled BSDF v2, physical area lights, RIS+MIS, Nishita sky, heterogeneous volumetric fog, SVGF temporal + À-Trous denoiser, AgX Punchy bloom, 6-channel AOVs).
- Half-Edge topological modeling, exact CSG Booleans, Rayon multi-core sculpting, visual Geometry Nodes & Shader Nodes, keyframe animation, LBS skeletal rigging, Rigid-Body & XPBD Cloth physics.
- Industrial I/O for glTF 2.0 (`.glb`/`.gltf`), Pixar OpenUSD (`.usda`), Wavefront (`.obj`), and `.barys` project files.
- Native JSON-RPC 2.0 MCP Server (stdio + Streamable HTTP) with 68 structured tools.

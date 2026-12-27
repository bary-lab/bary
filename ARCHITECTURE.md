# Bary Architecture & Open-Core Governance

Bary (`v2.4.48`) is an **AI-native, headless-first, pure-Rust 3D creation engine** shipped as a 3-tier binary line (`bary-lite` `849 KiB` zero-GPU CAD + Multi-Core CPU Path Tracer, `bary` `3.67 MiB` standalone GPU Path Tracer + ReSTIR DI, and `bary-pro` `53 MiB` self-contained Cinema Pro with Apache-2.0 Intel OIDN 2.5), designed for deterministic multi-agent collaboration, Cycles-class native GPU path tracing, and lossless 1:1 WebGPU handoff to [`bary-web`](https://github.com/bary-lab/bary-web).

---

## 1. Acyclic 7-Crate Rust Workspace

Bary strictly enforces a single-direction, acyclic 7-crate dependency graph so every lower-level core crate remains lightweight, headless, embeddable, and testable without GPU or windowing dependencies:

```text
bary-math
   │
   ▼
bary-geo
   │
   ▼
bary-scene
   │
   ├──────────────┐
   ▼              ▼
bary-command    bary-io        bary-render
   │              │               │
   └──────────────┼───────────────┘
                  ▼
               bary-mcp
```

| Crate | Responsibility | GPU Required? |
| :--- | :--- | :---: |
| `bary-math` | SIMD `glam` wrappers, `Transform` finite/negative-scale guards, `Aabb`, `Ray`, wgpu `[0, 1]` projections | No |
| `bary-geo` | Parametric primitives, SAH BVH2, Half-Edge mesh topology, CSG Booleans, Rayon sculpting, Geometry Nodes DAG, Rigid-Body & XPBD Cloth | No |
| `bary-scene` | Stable-ID Scene Graph (`EntityId`, `MaterialId`, `LightId`, `CameraId`), Principled BSDF v2 + `AlphaMode`, cycle-safe hierarchy & world transforms, animation & LBS rigging | No |
| `bary-command` | Single Command Bus, atomic `scene_batch` with `dry_run` & rollback, bounded Undo/Redo memory cap (`max_history_depth`), checkpoints, `.barys` persistence | No |
| `bary-io` | ISO-10303-21 STEP AP214 (`.step`), STL, 3MF, 4-View SVG Blueprint, Multi-Core SAH-BVH2 CPU Path Tracer, Pure-Rust PNG encoder, glTF 2.0 (`.glb`/`.gltf`), OpenUSD (`.usda`), Wavefront (`.obj`), Float32 OpenEXR / `.npy`, lossless `BarySceneIR v1` (`bary.scene.v1`), and `< 40 KB` Bary Web HTML showcase | No |
| `bary-render` | `wgpu` (Metal / Vulkan / DX12) 4× MSAA PBR viewport, WGSL Compute Cinema Path Tracer (TLAS/BLAS, Unbiased Spatiotemporal ReSTIR DI, Equi-Angular Fog, Sky 2D CDF, Transmission Virtual G-Buffer, 5×5 B3-Spline SVGF, 25-stop Blender 5.3.1 AgX), 6-channel AOVs, optional Apache-2.0 Intel OIDN 2.x C-ABI dynamic loader (`oidn` feature) | GPU |
| `bary-mcp` | Native JSON-RPC 2.0 MCP server (`stdio` + Streamable HTTP, Slim 5-tool default / 78 full tools), `Bary-Pipe` DSL, deterministic `verify-3d` audit & autofix, and `bary-lite` / `bary` / `bary-pro` CLI binaries | Abstracted via `ViewportBackend` |

---

## 2. Licensing & Extension Boundary

**All crates** (`bary-math`, `bary-geo`, `bary-scene`, `bary-command`, `bary-io`, `bary-render`, `bary-mcp`) are licensed under permissive **MIT OR Apache-2.0** (see [`LICENSE`](./LICENSE), [`LICENSE-APACHE`](./LICENSE-APACHE)). There is no copyleft layer and no feature gating in the open crates.

- **Goal**: Maximize developer adoption, third-party tool integration, and AI agent interoperability with zero friction.
- **Standardized Contract**: Canonical `bary.scene.v1` JSON IR (`BarySceneIR`) is permanently open and shared 1:1 with the `bary` TypeScript/WebGPU engine.
- **Determinism & Safety**: All scene mutations route through `CommandEngine`, enforcing finite/NaN transform rejection, cycle-safe hierarchy reparenting, and bounded undo history depth (`DEFAULT_MAX_HISTORY_DEPTH = 200`).

### Paid Services & Extension Points (built on top, not forked from, the open crates)

Commercial offerings plug into clean Rust trait and HTTP middleware boundaries; see [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md).

1. **Cloud Render Farm Dispatch (`ViewportBackend` Trait)**:
   - `bary-mcp` renders exclusively through `bary_mcp::ViewportBackend`.
   - Local headless runs use `GpuViewportBackend`; hosted clusters implement a remote `ViewportBackend` dispatching `PathTraceConfig` jobs across distributed GPU worker pools with zero changes to scene graph or MCP tool schemas.
2. **Vertical Industry Asset & Material Packs**:
   - Domain-specific parametric libraries (ArchViz, Automotive, Luxury Packaging, Robotics) plug into `bary-geo` / `bary-scene` via versioned pack manifests and canonical `bary.scene.v1` bundles.
3. **Enterprise Auth, RBAC & Audit Compliance (MCP HTTP Middleware)**:
   - `bary_mcp::serve_http` builds on `axum`, allowing enterprise deployments to layer OIDC/SSO JWT verification, per-tool RBAC policy gates, rate limits, and immutable command-bus audit log sinks onto the Streamable HTTP transport.

---

## 3. Cross-Repo Interoperability Contract (`bary.scene.v1`)

`bary` (Rust headless engine + offline GPU path tracer, `bary-lab/bary`) and `bary-web` (TypeScript/WebGPU browser runtime, `bary-lab/bary-web`) communicate losslessly via `BarySceneIR v1`:

- **Canonical Schema**: `schema: "bary.scene.v1"`, `version: "1.0.0"`, right-handed Y-up coordinate system in meters.
- **Git-Diff Determinism**: All parameter maps use `BTreeMap`, signed zero (`-0.0`) is normalized to `0.0`, and `cameras`, `lights`, `materials`, and `nodes` are deterministically sorted by stable ID.
- **Round-Trip Parity**:
  - `bary` → `export_bary_ir` → `.bary.json` → `bary-web` WebGPU runtime (or `export_bary_web_html` single-file `< 40 KB` interactive showcase)
  - `bary-web` WebGPU runtime → `.bary.json` → `import_bary_ir` (undoable through `CommandEngine`) → `bary` GPU Path Tracer / AOV export.

---

## 4. Core Safety & Memory Invariants

1. **Single Command Bus**: Every MCP tool and API call mutates `Scene` through `CommandEngine`, ensuring atomic `scene_batch` rollback and single-step `Undo`/`Redo`.
2. **Hierarchy Cycle Guard**: `Scene::set_parent` rejects self-parenting, nonexistent parents, and arbitrary-depth cycles (`A -> B -> ... -> A`) with typed `SceneError::ParentCycle` / `SceneError::EntityNotFound`. `Scene::world_matrix` and `Scene::is_effectively_visible` additionally guard traversal with visited-set tracking against corrupted project files.
3. **Transform Finite / NaN Guard**: `Transform::validate()` and command handlers reject `NaN`/`Inf` positions, rotations, scales, and zero-length quaternions cleanly; `Transform::sanitized()` provides deterministic recovery for `ai_autofix_scene`.
4. **Bounded Undo Memory Governance**: `CommandEngine` enforces a configurable `max_history_depth` (default `200`) with immediate eviction on resize (`set_max_history_depth`) so long autonomous AI sessions running thousands of MCP tool calls cannot leak unbounded RAM.
5. **Deterministic `verify-3d` QA Loop**: `ai_audit_scene` quantifies mesh penetrations (with exact MTV separation vectors), floating ungrounded entities (with exact Y drop deltas), per-entity non-manifold edge and degenerate zero-area triangle counts, negative-determinant/non-finite transforms, camera frustum clipping/out-of-view entities, and lighting/exposure anomalies; `ai_autofix_scene` deterministically repairs them in one undoable transaction.

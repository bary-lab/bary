# Bary Studio Architecture & Three-Layer Open-Core Governance

Bary Studio (`v0.2.0`) is an **AI-native, headless-first, pure-Rust 3D creation engine and desktop workbench** designed for deterministic multi-agent collaboration, Cycles-class native GPU path tracing, and lossless 1:1 WebGPU handoff to [`bary`](https://github.com/bary-lab/bary).

---

## 1. Acyclic 8-Crate Rust Workspace

Bary Studio strictly enforces a single-direction, acyclic 8-crate dependency graph so every lower-level core crate remains lightweight, headless, embeddable, and testable without GPU or windowing dependencies:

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
                  │
                  ▼
               bary-app  (bary-studio desktop binary + CLI)
```

| Crate | Responsibility | GPU / UI Required? |
| :--- | :--- | :---: |
| `bary-math` | SIMD `glam` wrappers, `Transform` finite/negative-scale guards, `Aabb`, `Ray`, wgpu `[0, 1]` projections | No |
| `bary-geo` | Parametric primitives, SAH BVH2, Half-Edge mesh topology, CSG Booleans, Rayon sculpting, Geometry Nodes DAG, Rigid-Body & XPBD Cloth | No |
| `bary-scene` | Stable-ID Scene Graph (`EntityId`, `MaterialId`, `LightId`, `CameraId`), Principled BSDF v2 + `AlphaMode`, cycle-safe hierarchy & world transforms, animation & LBS rigging | No |
| `bary-command` | Single Command Bus, atomic `scene_batch` with `dry_run` & rollback, bounded Undo/Redo memory cap (`max_history_depth`), checkpoints, `.barys` persistence | No |
| `bary-io` | Lossless bi-directional `BarySceneIR v1` (`bary.scene.v1`), self-contained `< 40 KB` Bary Web HTML showcase, glTF 2.0 (`.glb`/`.gltf`), OpenUSD (`.usda`), Wavefront (`.obj`) | No |
| `bary-render` | `wgpu` (Metal / Vulkan / DX12) 4× MSAA PBR viewport, quad-view, gizmos, WGSL Compute Cinema Path Tracer, SVGF + À-Trous denoiser, 6-channel AOVs, AgX Punchy bloom | GPU |
| `bary-mcp` | Native JSON-RPC 2.0 MCP server (`stdio` + Streamable HTTP), deterministic `verify-3d` audit (`ai_audit_scene`), deterministic `ai_autofix_scene`, `BarySceneIR v1` & Web HTML tools | Abstracted via `ViewportBackend` |
| `bary-app` | `winit` + `egui_dock` native desktop workbench, live embedded MCP HTTP bridge, headless CLI renderer | UI / GPU |

---

## 2. Three-Layer Open-Core & Dual-License Boundary

Bary Studio separates open ecosystem standards, core desktop/renderer governance, and commercial enterprise extensions into three explicit architectural layers:

### Layer 1 — Open-Core Engine, Interchange Standards & AI Protocol (Permissive MIT / Apache-2.0)

**Crates**: `bary-math`, `bary-geo`, `bary-scene`, `bary-command`, `bary-io`, `bary-mcp`

- **Goal**: Maximize developer adoption, third-party tool integration, and AI agent interoperability with zero friction.
- **Standardized Contract**: Canonical `bary.scene.v1` JSON IR (`BarySceneIR`) is permanently open and shared 1:1 with the [`bary`](https://github.com/bary-lab/bary) TypeScript/WebGPU engine.
- **Determinism & Safety**: All scene mutations route through `CommandEngine`, enforcing finite/NaN transform rejection, cycle-safe hierarchy reparenting, and bounded undo history depth (`DEFAULT_MAX_HISTORY_DEPTH = 200`).

### Layer 2 — Desktop Workbench & Cinema GPU Path Tracer (Dual-License Path)

**Crates**: `bary-render`, `bary-app`

- **Community / Open-Source Path**: Freely available for individual artists, researchers, open-source studios, and local workflows. Future hosted/SaaS derivative redistribution follows an **AGPLv3 / Commercial Dual-License** governance model so network-hosted derivatives contribute improvements back to the community.
- **Commercial / OEM Path**: Proprietary SaaS platforms, white-label CAD/DCC integrations, closed-source enterprise redistribution, and SLA-backed deployments license under [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md).

### Layer 3 — Pro & Enterprise Extension Points (Trait & Transport Boundaries)

Layer 3 capabilities plug into clean Rust trait and HTTP middleware boundaries without polluting or forking Open-Core crates:

1. **Cloud Render Farm Dispatch (`ViewportBackend` Trait)**:
   - `bary-mcp` renders exclusively through `bary_mcp::ViewportBackend`.
   - Local desktop and headless runs use `GpuViewportBackend`; Pro/Enterprise clusters implement a remote `ViewportBackend` dispatching `PathTraceConfig` jobs across distributed GPU worker pools (CUDA / Metal / Vulkan headless nodes) with zero changes to scene graph or MCP tool schemas.
2. **Vertical Industry Asset & Material Packs**:
   - Domain-specific parametric libraries (Architecture / BIM, Automotive Class-A, Luxury Packaging, Industrial Robotics) plug into `bary-geo` / `bary-scene` via versioned pack manifests and canonical `bary.scene.v1` bundles.
3. **Enterprise Auth, RBAC & Audit Compliance (MCP HTTP Middleware)**:
   - `bary_mcp::serve_http` builds on `axum`, allowing enterprise deployments to layer OIDC/SSO JWT verification, per-tool RBAC policy gates, rate limits, and immutable command-bus audit log sinks directly onto the Streamable HTTP transport.

---

## 3. Cross-Repo Interoperability Contract (`bary.scene.v1`)

`bary-studio` (Rust desktop + offline GPU path tracer) and `bary` (TypeScript/WebGPU browser runtime) communicate losslessly via `BarySceneIR v1`:

- **Canonical Schema**: `schema: "bary.scene.v1"`, `version: "1.0.0"`, right-handed Y-up coordinate system in meters.
- **Git-Diff Determinism**: All parameter maps use `BTreeMap`, signed zero (`-0.0`) is normalized to `0.0`, and `cameras`, `lights`, `materials`, and `nodes` are deterministically sorted by stable ID.
- **Round-Trip Parity**:
  - Studio → `export_bary_ir` → `.bary.json` → `bary` WebGPU runtime (or `export_bary_web_html` single-file `< 40 KB` interactive showcase)
  - `bary` WebGPU runtime → `.bary.json` → `import_bary_ir` (undoable through `CommandEngine`) → Bary Studio GPU Path Tracer / AOV export.

---

## 4. Core Safety & Memory Invariants

1. **Single Command Bus**: Both UI and MCP mutate `Scene` through `CommandEngine`, ensuring atomic `scene_batch` rollback and single-step `Undo`/`Redo`.
2. **Hierarchy Cycle Guard**: `Scene::set_parent` rejects self-parenting, nonexistent parents, and arbitrary-depth cycles (`A -> B -> ... -> A`) with typed `SceneError::ParentCycle` / `SceneError::EntityNotFound`. `Scene::world_matrix` and `Scene::is_effectively_visible` additionally guard traversal with visited-set tracking against corrupted project files.
3. **Transform Finite / NaN Guard**: `Transform::validate()` and command handlers reject `NaN`/`Inf` positions, rotations, scales, and zero-length quaternions cleanly; `Transform::sanitized()` provides deterministic recovery for `ai_autofix_scene`.
4. **Bounded Undo Memory Governance**: `CommandEngine` enforces a configurable `max_history_depth` (default `200`) with immediate eviction on resize (`set_max_history_depth`) so long autonomous AI sessions running thousands of MCP tool calls cannot leak unbounded RAM.
5. **Deterministic `verify-3d` QA Loop**: `ai_audit_scene` quantifies mesh penetrations (with exact MTV separation vectors), floating ungrounded entities (with exact Y drop deltas), per-entity non-manifold edge and degenerate zero-area triangle counts, negative-determinant/non-finite transforms, camera frustum clipping/out-of-view entities, and lighting/exposure anomalies; `ai_autofix_scene` deterministically repairs them in one undoable transaction.

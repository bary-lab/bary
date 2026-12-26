# Bary Studio `v2.0.0`

**`2.2 MiB` Zero-GPU Pure-Rust CAD · `3.7 MiB` Headless GPU Cinema Path-Tracer & MCP Server (`2×–6×` faster than Blender 5.3.1 Cycles) · `12.5 MiB` Full Native Desktop 3D Workbench.**

*One pure-Rust codebase. Zero Python, zero C++, zero 1.3 GB runtime bloat. Author CAD parts, CSG assemblies, 2D-textured PBR scenes, 60-frame path-traced cinema videos, 3D-printable `STL`/`3MF`, dimensioned 4-view `SVG` blueprints, and `< 40 KB` interactive Web HTML in a single `Bary-Pipe` command or via 73 deterministic MCP tools.*

[简体中文](./README.zh-CN.md) · [`v2.0.0` Release Notes](./docs/RELEASE_NOTES_v2.0.0.md) · [Architecture & Governance](./ARCHITECTURE.md) · [Changelog](./CHANGELOG.md) · [Commercial License](./LICENSE-COMMERCIAL.md) · [Contributing](./CONTRIBUTING.md) · [Security](./SECURITY.md)

---

## 3-Tier Ultra-Light Native Binaries (Verified on macOS arm64, `fat LTO + strip`)

| Binary Tier | Measured Binary Size | GPU Required? | What's Included | Ideal For |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** | **`2.18 MiB`** *(2.28 MB)* | **No (Pure CPU)** | Full CAD + `f64` CSG + Half-Edge + `Bary-Pipe` DSL + 73 MCP tools + **STL / 3MF / GLB / OBJ / OpenUSD / 4-View SVG Blueprint / HTML / CPU Studio PNG** | Containers, CI/CD, SSH servers, 3D printing, ultra-light AI CAD agents |
| **`bary-mcp`** *(default)* | **`3.74 MiB`** *(3.92 MB)* | **Metal / Vulkan / DX12** *(auto CPU fallback)* | Everything in `bary-lite` **+ Native WGSL Compute Cinema Path Tracer** (2D PBR textures, Principled BSDF v2, SVGF denoiser, AgX Punchy, 6-ch AOVs, 60fps video sequences) | **Claude Code, Cursor, Codex, Antigravity**, headless cinema render farms |
| **`bary-studio`** | **`12.45 MiB`** *(13.06 MB)* | **Metal / Vulkan / DX12** | Everything in `bary-mcp` **+ Native `egui_dock` Desktop 3D Workbench**, live viewport path tracing, visual Geometry & Shader Nodes, physics, rigging & HTTP MCP bridge | Interactive 3D artists & hybrid Human + AI live co-creation |
| *Blender 5.3.1 (reference)* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *Full DCC suite (~350× larger than `bary-mcp`)* | *Traditional desktop DCC* |

---

## 10-Second Quick Start

### Install Prebuilt Binaries (macOS Apple Silicon & Linux x86_64)

```bash
# Default: install bary-mcp (3.74 MiB GPU Cinema Path Tracer + 73 MCP Tools)
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh

# Or install the zero-GPU 2.18 MiB CAD engine / full 12.45 MiB desktop workbench / all 3 tiers:
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh -s -- --tier lite
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh -s -- --tier studio
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh -s -- --tier all
```

### Connect to Claude Code / Cursor / Antigravity in 1 Line

```bash
claude mcp add bary -- ~/.local/bin/bary-mcp
```

*(See [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json) for JSON config including `bary-lite` and live Desktop Bridge mode.)*

---

## `Bary-Pipe`: Declarative 1-Command 3D, CAD & Cinema DSL

Run the **exact same `.bary` pipe script** via `bary-mcp run` (Metal/Vulkan/DX12 GPU Cinema Path Tracer), `bary-lite run` (zero-GPU pure CPU in `0.12 s`), or the **`bary_run`** MCP tool (#73):

```bash
# 25-line Swiss Chronometer Pedestal -> CSG + Involute Gears + Hairspring + Lathe Bezel
# Exports STL + 3MF + 4-View SVG Blueprint + GLB + HTML + 1280x720 @ 96 SPP Metal GPU Hero PNG (~2.7s!)
bary-mcp run -f examples/showcase_chronometer.bary

# 12-line CNC Servo Mounting Flange -> Pure CPU in 0.12s (zero GPU!) -> STL + 3MF + SVG Blueprint + Quad PNG
bary-lite run -f examples/cad_bracket.bary
```

```text
clear()
$plinth = bevel_box(2.5, 0.24, 1.9, r=0.025) | ground() | mat("nero_marble", rough=0.14)
$cradle = bevel_box(1.2, 0.14, 1.2, r=0.02) | cut(cyl(r=0.45, h=0.26)) | place(on="$plinth.top") | mat("brushed_titanium")
$bezel  = lathe(profile=[[0.45,0],[0.54,0],[0.58,0.04],[0.58,0.18],[0.54,0.22],[0.46,0.22],[0.45,0.18],[0.45,0]], flutes=72, amp=0.008, cap=false) | place(on="$cradle.top") | mat("rose_gold")
$gear   = gear(teeth=40, r=0.40, thick=0.05, spokes=5) | place(on="$cradle.top", dy=0.02) | mat("brushed_gold")
$spring = spring(turns=5.0, r0=0.065, r1=0.23, wire=0.01) | place(on="$gear.top", gap=0.012) | mat("blued_steel")
env("luxury_studio", exp=0.40); cam(pos=[-1.45, 1.72, 1.98], target=[0, 0.40, 0.04], fov=34)
export("chronometer.stl"); export("chronometer.3mf"); export("chronometer_blueprint.svg")
render("chronometer_hero.png", w=1280, h=720, spp=96)
```

| `bary-mcp` (`3.74 MiB`) · 96 SPP Metal GPU Render (`2.7s`) | `bary-lite` (`2.18 MiB`) · Zero-GPU CPU Quad-View (`51.5 ms`) |
| :---: | :---: |
| ![Bary-Pipe Chronometer GPU Render](./docs/assets/v2_bary_pipe_chronometer.png) | ![Bary-Lite Servo Flange CPU Quad-View](./docs/assets/v2_bary_lite_cad_quad.png) |

---

## Same-Machine A/B Benchmarks vs Blender 5.3.1 Cycles (Apple M5 Metal GPU)

All benchmarks run on the **exact same Apple M5 (10-Core Metal GPU, macOS arm64)** at `1280×720`, identical geometry, camera pose/FOV, AgX Punchy color management, and native denoising (Bary SVGF + 5-level À-Trous vs Blender Cycles Metal + OIDN). Benchmarks #5 and #6 are **100% natively modeled inside Bary MCP in `< 52 ms`** and compared at **1.0× physically matched area-light Watts** (`W = I × π × Area`) and **1:1 Nishita solar calibration**.

### Still Cinema Frames (`1280×720`)

| Industry Benchmark Scene | SPP & Key Optics | **Blender 5.3.1 Cycles (M5 Metal)** | **Bary Studio v2.0 (M5 Metal)** | **Speedup & Denoiser Noise (`hf_med`)** |
| :--- | :--- | ---: | ---: | :--- |
| **1. Swiss Flying Tourbillon** | 96 SPP · 66k tris · Dispersive Sapphire | `8.98 s` (`hf 0.00196`) | **`3.15 s`** (`hf 0.00133`) | **2.85× faster** · **1.47× cleaner** than OIDN |
| **2. Rainy Neon Hypercar Tunnel** | 96 SPP · Volumetric Fog + Wet Asphalt | `16.98 s` (`hf 0.00154`) | **`3.84 s`** (`hf 0.00084`) | **4.42× faster** · **1.83× cleaner** than OIDN |
| **3. Classic Classroom GI** | 96 SPP · 8-Bounce Indirect Sunlight | `16.59 s` (`hf 0.00168`) | **`4.49 s`** (`hf 0.00142`) | **3.69× faster** · **1.18× cleaner** than OIDN |
| **4. Chrono-Astrolabe Observatory** | 64 SPP · 3-Stage CSG + Jade SSS | *Overexposed 1.6%* (`hf 0.00189`) | **`0.0%` clip** (`hf 0.00147`) | **1.29× cleaner** · CSG `-49.6%` verts · `.barys` `23.4×` smaller |
| **5. Pure-MCP Chronometer & Decanter** | 96 SPP · **1.0× Watts** · 48 CAD parts (`36 ms`) | `12.22 s` (`lum 0.360`) | **`6.32 s`** (`lum 0.371`) | **1.93× faster** · **1.6% physical exposure match** |
| **6. Golden-Hour Glass Villa Poolside** | 96 SPP · **1:1 Nishita** · 109 entities (`52 ms`) | `22.36 s` (`hf 0.00195`) | **`6.95 s`** (`hf 0.00133`) | **3.22× faster** · **1.47× cleaner** than OIDN |

### 60-Frame 30fps Cinema Videos (`1280×720`, SVGF Temporal Reuse vs Blender OIDN)

| Cinema Video Sequence | **Blender 5.3.1 Cycles** | **Bary Studio v2.0 (SVGF)** | **Measured Speedup & Stability** |
| :--- | ---: | ---: | :--- |
| **Tourbillon 60-Frame Gear Mesh** | `129.48 s` (`2,158 ms/f` · flicker `0.1296`) | **`26.94 s`** (`449 ms/f` · flicker **`0.0893`**) | **4.81× faster** · **1.45× lower temporal flicker** |
| **Rainy Hypercar 60-Frame Volumetric Track** | `194.90 s` (`3,248 ms/f` · flicker `0.0644`) | **`32.38 s`** (`540 ms/f` · flicker **`0.0577`**) | **6.02× faster** · **Lower temporal flicker than Blender** |

### Visual Evolution & Side-by-Side Comparison Plates

![Tourbillon 3-Way Evolution: v1.0.0 -> v2.0.0 -> Blender 5.3.1](./docs/assets/v2_triptych_tourbillon.png)

![Rainy Hypercar Tunnel 3-Way Evolution: v1.0.0 -> v2.0.0 -> Blender 5.3.1](./docs/assets/v2_triptych_hypercar.png)

![Classroom GI 3-Way Evolution: v1.0.0 -> v2.0.0 -> Blender 5.3.1](./docs/assets/v2_triptych_classroom.png)

![Pure-MCP Chronometer & Amber Decanter vs Blender 5.3.1 (1.0x Physical Watts)](./docs/assets/v2_pure_mcp_chronometer_ab.png)

![Pure-MCP Golden-Hour Glass Poolside Villa vs Blender 5.3.1 (1:1 Nishita)](./docs/assets/v2_villa_poolside_ab.png)

![Hypercar 60-Frame Volumetric Video Filmstrip: Bary v2.0 (Top) vs Blender 5.3.1 (Bottom)](./docs/assets/v2_hypercar_60f_strip.png)

---

## Core Capabilities in `v2.0.0`

1. **Cinema GPU Compute Path Tracer (`wgpu` WGSL Compute)**:
   - **Full 2D PBR Image Texture Pipeline**: GPU storage texture atlas for Albedo (sRGB→linear), tangent-space Normal maps, Metallic-Roughness, and Emissive maps + `AlphaMode::Mask` cutout & `AlphaMode::Blend`, alongside 3D procedural surfaces (`CarbonFiber`, `WaterRipples`, `GenevaStripes`, `Travertine`, `NeroMarble`, `WoodGrain`, `WetAsphalt`, etc.).
   - **Physically Calibrated Optics**: Principled BSDF v2 with Kulla-Conty/Turquin multi-scatter GGX, deterministic primary glass Fresnel split (reflection + refraction), dispersion on refraction only, dedicated `+4` transparent bounce budget, medium-aware Beer-Lambert shadow transmittance, flux-conserving area light `spread`, 1:1 Nishita physical sky, R2 QMC sampling, and 5-level SVGF + À-Trous temporal denoising + Blender-calibrated **AgX Punchy**.
   - **Metal/Vulkan Performance Architecture**: 12-Bin SAH BVH2, FMA register-spill-free WGSL traversal, half-bandwidth 48B triangle fetch, and single-CommandEncoder GPU batch submission.
2. **Industrial CAD, CSG & 3D Printing I/O**:
   - **Read-Only BSP `f64` CSG Engine** with AABB spatial isolation, T-junction stitching, and ear-clipped coplanar simplification (`-49.6%` vertex count, `36%` faster).
   - **Native Horology & Mechanical CAD Primitives**: `Lathe` (with knurling/flutes), `SplineLoft` (Catmull-Rom G2), `InvoluteGear`, `HelicalSpring`, `FacetedBlade`, and anisotropic distortion-free `BeveledBox`.
   - **Universal Formats**: Watertight **Binary & ASCII STL**, **3MF** Core Spec 1.2.3 (OPC/ZIP with sRGB `<basematerials>`), **4-View Dimensioned SVG Engineering Blueprints**, **glTF 2.0** (`.glb`/`.gltf` with 4-slot PBR textures, mesh instancing & `u16` indices), **Pixar OpenUSD** (`.usda`), **Wavefront OBJ**, transparent `gzip` **`.barys`** (`23.4×` smaller), lossless **`bary.scene.v1` JSON IR**, and **`< 40 KB` single-file Bary Web HTML**.
3. **AI-Native Engine Architecture (73 Deterministic MCP Tools + `Bary-Pipe`)**:
   - **`Bary-Pipe` DSL (`bary_run` MCP tool #73 + CLI `run`)**: Chain modeling, inline CSG, semantic anchor placement (`| place(on="$base.top")`), radial/linear arrays, lighting, audit, multi-format export, and rendering in one concise script.
   - **Single Command Bus + CoW Snapshot Pool + `$alias` Batching**: Atomic `scene_batch` with `$alias` cross-referencing, `dry_run`, rollback, hierarchy cycle guard, finite-transform guard, and Copy-on-Write bounded Undo/Redo.
   - **Autonomous Visual & Geometric QA**: 6-channel pixel-aligned AOVs, assembly-aware `ai_audit_scene`, and transactional `ai_autofix_scene`.

---

## 8-Crate Acyclic Rust Workspace (126 Automated Tests · 0 Warnings)

See [`ARCHITECTURE.md`](./ARCHITECTURE.md) for the complete dependency graph and Three-Layer Open-Core governance boundary.

```text
bary-math     -> SIMD vectors/matrices/quaternions, finite/TRS guards, AABB, Ray, wgpu [0,1] projections (6 tests)
bary-geo      -> Primitives, 5 industrial CAD generators, 12-Bin SAH BVH2, HalfEdgeMesh, f64 CSG, sculpt, GeoNodes, physics (33 tests)
bary-scene    -> Stable-ID cycle-safe Scene graph, Principled BSDF v2 + 2D PBR textures + procedural materials, Animation & Rig (6 tests)
bary-command  -> Single Command Bus, CoW snapshot pool, $alias atomic batching, bounded Undo/Redo, gzip .barys I/O (15 tests)
bary-io       -> STL, 3MF, 4-View SVG Blueprint, CPU Studio Rasterizer, glTF 2.0 (4-slot PBR), OpenUSD, OBJ, BarySceneIR v1, Web HTML (28 tests)
bary-render   -> wgpu 4x MSAA PBR viewport, WGSL Compute Cinema Path Tracer (2D textures + SVGF + AgX), 9 Naga-verified shaders (21 tests)
bary-mcp      -> JSON-RPC 2.0 MCP Server (stdio + optional HTTP), 73 tools, Bary-Pipe DSL, bary-lite (2.18 MiB) & bary-mcp (3.74 MiB) (17 tests)
bary-app      -> winit + egui_dock native desktop workbench (bary-studio, 12.45 MiB), embedded MCP HTTP server & headless CLI
```

---

## Building From Source & Verification

```bash
# Build all 3 optimized release tiers
cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
cargo build --profile release-lite -p bary-mcp --no-default-features --features gpu --bin bary-mcp
cargo build --release --bin bary-studio

# Run zero-GPU CPU tests + full workspace GPU/Naga tests (126 tests total, 0 warnings)
RUSTFLAGS="-D warnings" cargo test -p bary-mcp --no-default-features
RUSTFLAGS="-D warnings" cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# Launch Native Desktop Workbench with Live MCP Server
./target/release/bary-studio --mcp-port 3721

# Run reproducible 30-second end-to-end killer demo
cargo run --release --example killer_demo_30s
```

---

## License & Open-Core Governance

Bary Studio uses a **Three-Layer Open-Core & Dual-License** model (see [`ARCHITECTURE.md`](./ARCHITECTURE.md)):
- **Open-Core Engine & Standards** (`bary-math`, `bary-geo`, `bary-scene`, `bary-command`, `bary-io`, `bary-mcp`): Dual-licensed under permissive **[MIT](./LICENSE) OR Apache-2.0**.
- **Commercial / OEM Licensing & Enterprise Extensions**: See [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md).

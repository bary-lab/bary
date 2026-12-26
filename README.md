# Bary `v2.1.0`

**`2.2 MiB` Zero-GPU Pure-Rust CAD · `3.8 MiB` Headless GPU Cinema Path-Tracer & Slim MCP Server (`< 1k` tokens, `2×–6×` faster than Blender 5.3.1 Cycles). Headless-first: AI authors, humans review in [`bary-web`](https://github.com/bary-lab/bary-web).**

*One pure-Rust codebase. Zero Python, zero C++, zero desktop GUI bloat, zero 1.3 GB runtime. Author CAD parts, CSG assemblies, 2D-textured PBR scenes, 60-frame path-traced cinema videos, 3D-printable `STL`/`3MF`, dimensioned 4-view `SVG` blueprints, and `< 40 KB` interactive Web HTML in a single `Bary-Pipe` command or via Slim MCP (5 tools, `< 2 KB` schema; `--full-tools` for all 78 tools).*

[简体中文](./README.zh-CN.md) · [`v2.0.0` Release Notes](./docs/RELEASE_NOTES_v2.0.0.md) · [Architecture & Governance](./ARCHITECTURE.md) · [Changelog](./CHANGELOG.md) · [Licensing & Monetization](./LICENSE-COMMERCIAL.md) · [Contributing](./CONTRIBUTING.md) · [Security](./SECURITY.md)

---

## 2-Tier Ultra-Light Native Binaries (Verified on macOS arm64, `fat LTO + strip`)

| Binary Tier | Measured Binary Size | GPU Required? | What's Included | Ideal For |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** | **`2.24 MiB`** | **No (Pure CPU)** | Full CAD + `f64` CSG + Half-Edge + Triangle-BVH `verify-3d` + `Bary-Pipe v2.1` DSL + Multi-Session Slim/Full MCP + **STL / 3MF / GLB / OBJ / OpenUSD / 4-View SVG Blueprint / Binary `.barys` v3 / HTML / CPU Studio PNG** | Containers, CI/CD, SSH servers, 3D printing, ultra-light AI CAD agents |
| **`bary`** *(default)* | **`3.83 MiB`** | **Metal / Vulkan / DX12** *(lazy init + CPU fallback)* | Everything in `bary-lite` **+ Native WGSL Compute Cinema Path Tracer** (True TLAS/BLAS, Emissive Mesh Light CDF + Veach MIS, 2D PBR textures, Principled BSDF v2, SVGF denoiser, AgX Punchy, Float32 **OpenEXR** & **NumPy `.npy`** 6-AOVs, 60fps video) | **Claude Code, Cursor, Codex, Antigravity**, AI world-model datasets, headless render farms |
| *Blender 5.3.1 (reference)* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *Full DCC suite (~350× larger than `bary`)* | *Traditional desktop DCC* |

---

## 10-Second Quick Start

### Install Prebuilt Binaries (macOS Apple Silicon & Linux x86_64)

```bash
# Default: install bary (~3.8 MiB GPU Cinema Path Tracer + Slim MCP)
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh

# Or install the zero-GPU ~2.2 MiB CAD engine / both tiers:
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier all   # bary + bary-lite
```

### Connect to Claude Code / Cursor / Antigravity in 1 Line

```bash
claude mcp add bary -- ~/.local/bin/bary mcp
```

*(Default Slim MCP advertises 5 compact tools (`< 2 KB` / `< 1k` tokens); pass `--full-tools` to advertise all 78 tools. See [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json) for JSON config including `bary-lite`; for human review use the Web HTML exporter / [`bary-web`](https://github.com/bary-lab/bary-web).)*

---

## `Bary-Pipe`: Declarative 1-Command 3D, CAD & Cinema DSL

Run the **exact same `.bary` pipe script** via `bary run` (Metal/Vulkan/DX12 GPU Cinema Path Tracer), `bary-lite run` (zero-GPU pure CPU in `0.12 s`), or the **`bary_run`** MCP tool:

```bash
# 25-line Swiss Chronometer Pedestal -> CSG + Involute Gears + Hairspring + Lathe Bezel
# Exports STL + 3MF + 4-View SVG Blueprint + GLB + HTML + 1280x720 @ 96 SPP Metal GPU Hero PNG (~2.7s!)
bary run -f examples/showcase_chronometer.bary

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

## Core Capabilities in `v2.1.0`

1. **Cinema GPU Compute Path Tracer (`wgpu` WGSL Compute)**:
   - **True Two-Level TLAS/BLAS + Emissive Mesh Light CDF**: Per-mesh `BlasKey`-cached SAH BLAS with zero CPU mesh flattening or BLAS rebuilds across animated transforms, plus Emissive Mesh Triangle Light CDF with exact Veach MIS alongside analytic area/point/spot/directional lights.
   - **Full 2D PBR Image Texture Pipeline**: GPU storage texture atlas for Albedo (sRGB→linear), tangent-space Normal maps, Metallic-Roughness, and Emissive maps + `AlphaMode::Mask` cutout & `AlphaMode::Blend`, alongside 3D procedural surfaces (`CarbonFiber`, `WaterRipples`, `GenevaStripes`, `Travertine`, `NeroMarble`, `WoodGrain`, `WetAsphalt`, etc.).
   - **Physically Calibrated Optics & Float32 AOV Pipeline**: Principled BSDF v2 with Kulla-Conty/Turquin multi-scatter GGX, deterministic primary glass Fresnel split (reflection + refraction), dispersion on refraction only, dedicated `+4` transparent bounce budget, medium-aware Beer-Lambert shadow transmittance, flux-conserving area light `spread`, 1:1 Nishita physical sky, R2 QMC sampling, 5-level SVGF + À-Trous temporal denoising, Blender-calibrated **AgX Punchy**, and zero-dependency **IEEE-754 Float32 OpenEXR (`.exr`) + NumPy (`.npy`) 6-AOV export** (verified in Blender 5.3.1 C++ OpenEXR & Compositor).
2. **Industrial CAD, CSG & 3D Printing I/O**:
   - **Read-Only BSP `f64` CSG Engine** with AABB spatial isolation, T-junction stitching, and ear-clipped coplanar simplification (`-49.6%` vertex count, `36%` faster).
   - **Native Horology & Mechanical CAD Primitives**: `Lathe` (with knurling/flutes), `SplineLoft` (Catmull-Rom G2), `InvoluteGear`, `HelicalSpring`, `FacetedBlade`, and anisotropic distortion-free `BeveledBox`.
   - **Universal Formats**: Watertight **Binary & ASCII STL**, **3MF** Core Spec 1.2.3 (OPC/ZIP with sRGB `<basematerials>`), **4-View Dimensioned SVG Engineering Blueprints**, **glTF 2.0** (`.glb`/`.gltf` with 4-slot PBR textures, mesh instancing & `u16` indices), **Pixar OpenUSD** (`.usda`), **Wavefront OBJ**, **Binary `.barys` v3** (`BARYS3\0\0`, `53×` faster multi-texture saves at `102.5 ms`), lossless **`bary.scene.v1` JSON IR**, and **`< 40 KB` single-file Bary Web HTML**.
3. **AI-Native Engine Architecture (Slim 5-Tool Default / 78 Full MCP Tools + `Bary-Pipe v2.1`)**:
   - **`Bary-Pipe` DSL (`bary_run` MCP tool + CLI `run`)**: Chain modeling, inline CSG, semantic anchor placement (`| place(on="$base.top")`), radial/linear arrays, lighting, audit, multi-format export, and rendering in one concise script.
   - **Multi-Session Concurrent HTTP Pool + CoW Snapshot Pool + `$alias` Batching**: Isolated concurrent rollouts via `Mcp-Session-Id` (`GET /mcp/sessions`, `DELETE /mcp/sessions/{id}`), atomic `scene_batch` with `$alias` cross-referencing, `dry_run`, rollback, hierarchy cycle guard, finite-transform guard, and Copy-on-Write bounded Undo/Redo.
   - **Triangle-BVH `verify-3d` Autonomous QA**: Dual-tree BVH narrow-phase penetration filtering (zero hollow-arch false positives), downward BVH grounding over XZ footprints & hollow rims, ceiling/pendant fixture preservation, opt-in normal recomputation, and transactional `ai_autofix_scene`.
   - **Cross-Platform & Container Ready**: Native macOS arm64, Linux x86_64, Windows x86_64 builds + multi-stage Linux Vulkan/Mesa Lavapipe/NVIDIA [`Dockerfile`](./Dockerfile).

---

## 7-Crate Acyclic Rust Workspace (0 Warnings)

See [`ARCHITECTURE.md`](./ARCHITECTURE.md) for the complete dependency graph and licensing boundaries.

```text
bary-math     -> SIMD vectors/matrices/quaternions, finite/TRS guards, AABB, Ray, wgpu [0,1] projections
bary-geo      -> Primitives, 5 industrial CAD generators, 12-Bin SAH BVH2, HalfEdgeMesh, f64 CSG, sculpt, GeoNodes, physics
bary-scene    -> Stable-ID cycle-safe Scene graph, Principled BSDF v2 + 2D PBR textures + procedural materials, Animation & Rig
bary-command  -> Single Command Bus, CoW snapshot pool, $alias atomic batching, bounded Undo/Redo, .barys I/O
bary-io       -> STL, 3MF, 4-View SVG Blueprint, CPU Studio Rasterizer, glTF 2.0 (4-slot PBR), OpenUSD, OBJ, BarySceneIR v1, Web HTML
bary-render   -> wgpu 4x MSAA PBR viewport, WGSL Compute Cinema Path Tracer (2D textures + SVGF + AgX), 9 Naga-verified shaders
bary-mcp      -> JSON-RPC 2.0 MCP Server (Slim 5-tool default / 78 full tools), Bary-Pipe v2.1 DSL, bary-lite & bary binaries
```

---

## Building From Source & Verification

```bash
# Build both optimized release tiers
cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
cargo build --profile release-lite -p bary-mcp --no-default-features --features gpu --bin bary

# Run zero-GPU CPU tests + full workspace GPU/Naga tests (0 warnings)
RUSTFLAGS="-D warnings" cargo test -p bary-mcp --no-default-features
RUSTFLAGS="-D warnings" cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# Run reproducible 30-second end-to-end killer demo
cargo run --release --example killer_demo_30s
```

---

## License

Everything in this repository is dual-licensed under **[MIT](./LICENSE) OR [Apache-2.0](./LICENSE-APACHE)** — all crates, including the `bary-render` GPU path tracer. No copyleft, no CLA, no feature gating in the open crates.

Bary Lab sustains the project through optional paid **services** built *on top of* the open engine (hosted Cloud GPU Render API, Web 3D hosting & review, enterprise private clusters, support/SLA). See [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md).

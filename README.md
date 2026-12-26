# Bary `v2.4.47`

**Starts at `849 KiB` (`bary-lite` Zero-GPU CAD + Multi-Core CPU Path Tracer) · `3.67 MiB` Standalone GPU Path Tracer (`bary`) · `53 MiB` Cycles-Class Neural-Denoised Cinema Pro (`bary-pro`, `< 100 MB`). Headless-first: AI authors, humans review in [`bary-web`](https://github.com/bary-lab/bary-web).**

*One pure-Rust codebase. Zero Python, zero desktop GUI bloat, zero 1.3 GiB runtime. Pick the exact tier for your workflow: beat **`bob v1.3.1` (`1.18 MiB`) by `-29.6%`** and **`sculta v0.5.1` (`5.29 MiB`) by `6.38×`** in binary footprint while shipping a full **Multi-Core SAH-BVH2 CPU Path Tracer + ISO STEP AP214 + DFM/PCD Blueprints** inside **`849 KiB`** (`bary-lite`); run zero-dependency Metal/Vulkan/DX12 **ReSTIR DI + Deep SAH TLAS + Single-Pass Transparent Shadows + 5×5 SVGF** in **`3.67 MiB`** (`bary`, still `30.5%` smaller than `sculta`); or match/beat **Blender 5.3.1 Cycles** across **53 visually verified open-source scenes (`51/53` faster, median `4.38×`, up to `14.91×`, including 8.73M-tri Blender 3.3 Splash!)** and **10 animated comparison videos (`10/10` faster, `1.24×–10.49×`)** inside a self-contained `53 MiB` bundle (`bary-pro`).*

[简体中文](./README.zh-CN.md) · [**53-Plate & 10-Video Open-Source Gallery**](./docs/SHOWCASE_50_GALLERY.md) · [Evolution v0.1 → v2.4.47](./docs/EVOLUTION_v0.1_to_v2.4.md) · [Benchmark Report](./benchmarks/BENCHMARK_REPORT.md) · [Architecture & Governance](./ARCHITECTURE.md) · [Changelog](./CHANGELOG.md) · [Licensing](./LICENSE-COMMERCIAL.md)

---

## Live Open-Source Animated Comparison Showcases *(`10 / 10` Videos Beat Blender 5.3.1 Cycles · `1.24×–10.49×` Faster on Apple M5 Metal)*

> **100% Mature Open-Source Assets Only** (Khronos `glTF-Sample-Assets`, Poly Haven 2K CC0, Official Blender `.blend` Demos, `a1studmuffin/SpaceshipGenerator`, Official `Bndrwe/bob` `.pipe` & `wrong-nebula/sculta` CAD benchmarks). Side-by-side animated WebPs: **Left = `bary-pro` (`53 MiB`) · Right = Blender 5.3.1 Cycles (`~1.30 GiB`)**. See all **10 videos + 53 plates** in [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md).

| **Khronos `SciFiHelmet`** · `6.82×` Faster (`35.34 dB` / `0.9964` SSIM) | **Khronos `BrainStem` 57-Bone Mech** · `4.45×` Faster (Native glTF Skinning) |
| :---: | :---: |
| ![SciFiHelmet animated comparison: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/01_scifi_helmet_cyber_orbit.webp) | ![BrainStem 57-bone skeletal animated comparison: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/02_brainstem_mech_skeletal_action.webp) |
| *23.4k tris · 48 frames · `188.9 ms/f` vs Cycles `1,288.7 ms/f` (`6.82×` faster)* | *61.7k tris · 48 frames · `274.6 ms/f` vs Cycles `1,222.2 ms/f` (`4.45×` faster)* |

| **`SpaceshipGenerator` Dreadnought Titan (152k)** · `8.59×` Faster (`0.9915` SSIM) | **Khronos `DragonDispersion` Spectral Glass** · `1.41×` Faster (`0.9829` SSIM) |
| :---: | :---: |
| ![Dreadnought Titan 152k sci-fi warship flyby: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/03_dreadnought_starship_flyby.webp) | ![DragonDispersion spectral glass turntable: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/05_dragon_dispersion_crystal.webp) |
| *152.2k tris · 48 frames · `141.4 ms/f` vs Cycles `1,214.9 ms/f` (`8.59×` faster)* | *135.0k tris · 48 frames · `922.4 ms/f` vs Cycles `1,300.3 ms/f` (`1.41×` faster)* |

| **Official Blender `BMW27` (699k tris)** · `1.24×` Faster (`0.9922` SSIM) | **4-Engine Showdown: Official `bob` Gear Train** · `8.31×` Faster vs Cycles |
| :---: | :---: |
| ![Official BMW27 699k turntable: bary-pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/videos/06_bmw27_official_turntable.webp) | ![4-Engine Gear Train Turntable: bob v1.3.1 vs bary-lite 849 KiB vs bary-pro vs Blender 5.3.1](./docs/assets/showcase_v24/videos/10_4engine_bob_bary_blender_gear_train.webp) |
| *699.6k tris · 48 frames · `1,162.7 ms/f` vs Cycles `1,436.7 ms/f` (`1.24×` faster)* | *`bary-lite` (`849 KiB` CPU) `13.6 ms/f` · `bary-pro` `88.0 ms/f` · `bob` `167.0 ms/f` · Cycles `731.3 ms/f`* |

---

## 3-Tier Native Binary Architecture (Verified Same-Machine on macOS arm64, `fat LTO + strip`)

| Engine / Tier | Measured Footprint | GPU Required? | What's Included | Ideal For |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** *(Ultra-Light)* | **`849.05 KiB`** (`869,424 B`, 48 pages) | **No (Pure CPU)** | **Sub-850 KiB** single binary (**`-29.6%`** smaller than `bob v1.3.1` & **`6.38×`** smaller than `sculta v0.5.1`) · Full Parametric CAD + Manifold-Guarded `f64` CSG + Bishop-Frame `tube()`/`pipe()` + Concave `extrude2d()` + DFM 3D-Print Critique + `Bary-Pipe` DSL + **Multi-Core `CpuTlas` SAH-BVH2 CPU Path Tracer** (Heitz GGX VNDF, Area-Light MIS, QMC Light Stratification, Adaptive Sampling, Tent AA, Blender 5.3.1 AgX) + **ISO STEP AP214** / STL / 3MF / GLB / OBJ / **Auto Ø Bore & PCD SVG Blueprints** + Slim 5-Tool MCP | Containers, CI/CD, SSH servers, 3D printing, CAD/CAM (`STEP`), ultra-light AI agents |
| *`bob v1.3.1` (competitor)* | *`1.18 MiB`* (`1,235,072 B`) | *Metal / CPU* | *`.pipe` procedural modeling & GPU preview (no STEP, no DFM critique, no PCD SVG)* | *Competitor reference* |
| **`bary`** *(Standard, default)* | **`3.67 MiB`** (`3,853,232 B`) | **Metal / Vulkan / DX12** *(lazy init + CPU fallback)* | Still **`30.5%` smaller than `sculta v0.5.1`** with zero runtime deps · Full 78-tool MCP + Slim 5-tool default (deflate-compressed catalog & WGSL) + **WGSL Compute GPU Path Tracer** (Deep Depth-15 SAH TLAS + 48B Hot/Cold SoA + Unified Stack-36 TLAS/BLAS, Single-Pass Transparent Shadows, O(1) Walker-Vose Alias Table, Instance-Silhouette Adaptive Sampling, **Unbiased Spatiotemporal ReSTIR DI**, M=8 Equi-Angular Fog, 256×128 Area-Averaged Sky CDF MIS, Full glTF 2.0 Skinning + KHR Optics, **5×5 SVGF**, Linear-Display **Blender 5.3.1 AgX**, Float32 OpenEXR / `.npy` 6-AOVs, OpenUSD, `.barys` v3) | **Claude Code, Cursor, Codex, Antigravity**, AI world-model datasets, headless render farms |
| *`sculta v0.5.1` (competitor)* | *`5.29 MiB`* (`5,547,664 B`) | *No* | *Flat-shaded CAD preview & critique (no path tracer, no GPU, `+5.10 MiB` separate MCP binary)* | *Competitor reference* |
| **`bary-pro`** *(Cinema Pro)* | **`53.05 MiB`** *(binary `6.37 MiB` + OIDN)* | **Metal / Vulkan / DX12** | Everything in `bary` **+ Bundled Apache-2.0 Intel OpenImageDenoise 2.5.1** (resolution-cached Metal/CPU buffers, zero-copy Apple Silicon unified memory, `cleanAux = true`, 96-SPP AA albedo/normal refinement, unclipped pre-OIDN HDR) | Direct **Blender Cycles parity & `1.1×–14.9×` speed wins** on up to **8.73M-triangle** official Blender scenes & animations |
| *Blender 5.3.1 (reference)* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *Full desktop DCC (`24.5×` larger than `bary-pro`, `354×` larger than `bary`, **`1,568×`** larger than `bary-lite`)* | *Traditional desktop DCC* |

---

## 10-Second Quick Start

### Install Prebuilt Binaries (macOS Apple Silicon & Linux x86_64)

```bash
# Default: install bary (~3.67 MiB zero-dependency GPU Cinema Path Tracer + Slim MCP)
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh

# Or pick the exact tier for your workflow:
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite   # 849 KiB pure-CPU CAD + CPU Path Tracer + STEP
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier pro    # 53 MiB self-contained Cinema Pro + Apache-2.0 OIDN 2.5
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier all    # Install all 3 tiers
```

### Connect to Claude Code / Cursor / Antigravity in 1 Line

```bash
claude mcp add bary -- ~/.local/bin/bary mcp
# Or ultra-light 849 KiB pure-CPU tier:
claude mcp add bary-lite -- ~/.local/bin/bary-lite mcp
```

*(Default Slim MCP advertises 5 compact tools (`< 2 KB` / `< 720` tokens); pass `--full-tools` to `bary`/`bary-pro` to advertise all 78 tools. See [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json).)*

---

## `Bary-Pipe`: Declarative 1-Command 3D, CAD & Cinema DSL

Run the **exact same `.bary` pipe script** across all three tiers (`bary-lite`, `bary`, `bary-pro`) or via the **`bary_run`** MCP tool. Both official examples pass `bary-lite eval` at **`100 / 100` (`passed: true`, `watertight: true`)**:

```bash
# 849 KiB bary-lite: Zero-GPU Multi-Core CPU Path Tracer + ISO STEP AP214 / STL / 3MF / Auto-PCD SVG Blueprint!
bary-lite eval examples/cad_bracket.bary
bary-lite render examples/showcase_chronometer.bary -o chronometer_cpu.png --w 960 --h 540 --spp 32
bary-lite export examples/cad_bracket.bary -o servo_flange.step

# 3.67 MiB bary / 53 MiB bary-pro: Metal/Vulkan/DX12 GPU Cinema Path Tracer + ReSTIR DI + OIDN
bary-pro run -f examples/showcase_chronometer.bary
```

```text
clear()
$plinth = bevel_box(2.5, 0.24, 1.9, r=0.025) | ground() | mat("nero_marble", rough=0.14)
$cradle = bevel_box(1.2, 0.14, 1.2, r=0.02) | cut(cyl(r=0.45, h=0.26)) | place(on="$plinth.top") | mat("brushed_titanium")
$bezel  = lathe(profile=[[0.45,0],[0.54,0],[0.58,0.04],[0.58,0.18],[0.54,0.22],[0.46,0.22],[0.45,0.18],[0.45,0]], flutes=72, amp=0.008, cap=false) | place(on="$cradle.top") | mat("rose_gold")
$gear   = gear(teeth=40, r=0.40, thick=0.05, spokes=5) | place(on="$cradle.top", dy=0.02) | mat("brushed_gold")
$spring = spring(turns=5.0, r0=0.065, r1=0.23, wire=0.01) | place(on="$gear.top", gap=0.012) | mat("blued_steel")
env("luxury_studio", exp=0.40); cam(pos=[-1.45, 1.72, 1.98], target=[0, 0.40, 0.04], fov=34)
export("chronometer.step"); export("chronometer.stl"); export("chronometer.3mf"); export("chronometer_blueprint.svg")
render("chronometer_hero.png", w=1280, h=720, spp=96)
```

### `bary-lite` (`849 KiB` Sub-850 KiB Single Binary) — Built-in Multi-Core CPU Path Tracer Showcase

![bary-lite 849 KiB Multi-Core CPU Path Tracer: Chronometer (Left, 4.56s) & Watertight Genus-5 CNC Bracket (Right, 0.76s)](./docs/assets/v3_bary_lite_cpu_pt.png)

*Rendered 100% pure-CPU by the `849.05 KiB` `bary-lite` binary (`960×540 @ 32 SPP` — Heitz GGX VNDF, Area-Light MIS, QMC light stratification, adaptive sampling, Tent AA, 3-pass À-Trous denoiser, Blender 5.3.1 AgX). Both scripts score **`100 / 100` (`watertight: true`)** in `bary-lite eval` (`4.56 s` Chronometer · `0.76 s` CNC Bracket).*

---

## Same-Machine 4-Engine A/B Benchmarks (Apple M5 Metal GPU)

All 53 plates & 10 videos run on the **exact same Apple M5 (10-Core Metal GPU, macOS arm64)** at `1280×720`, identical geometry, camera pose/FOV/near/shift, and Blender 5.3.1 calibrated **AgX Punchy** color management. Full tables & 19 inline hero plates in [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md) and [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md).

### Flagship Benchmarks Across All Asset Classes (`1280×720 @ 96 SPP`)

| Benchmark Scene & Source | Geometry & Key Optics | **Blender 5.3.1 Cycles (`~1.3 GiB`)** | **`bary-pro` `v2.4.47` (`53 MiB`)** | **Verified Speedup & Quality** |
| :--- | :--- | ---: | ---: | :--- |
| **26-Asset Khronos + Poly Haven Suite** | Metallic, Glass, Dispersion, Beer-Lambert, Anisotropy, Iridescence, Sheen, Skinning | `2.46–8.25 s` | **`0.45–1.64 s`** | **Mean `38.45 dB` PSNR · `0.9895` SSIM** · **`2.5×–12.4×` faster** (peak `43.42 dB`, `0.9960` SSIM) |
| **Khronos `ABeautifulGame`** *(Chess)* | **1,498,828 tris** · Glass, wood, marble, 4K PBR | `8.25 s` | **`0.67 s`** | **`12.40×` faster** · **`39.64 dB` PSNR** · **`0.9903` SSIM** |
| **Official Blender `BMW27`** *(Mike Pan)* | **699,578 tris** · Energy-conserving clearcoat, headlamps, studio | `7.65 s` | **`4.25 s`** | **`1.80×` faster** · **`31.07 dB` PSNR** · **`0.9774` SSIM** |
| **Official Blender 3.3 Splash** *(Island City)* | **8,727,929 tris** · 854 instances, 1 GiB Metal storage | `23.18 s` | **`20.75 s`** | **`1.12×` faster than Cycles on 8.73M triangles!** |
| **Official Blender `Classroom`** *(C. Seux)* | **604,794 tris** · 1,222 instances, 10 lights, ReSTIR DI | `8.75 s` | **`7.77 s`** | **`1.13×` faster than Cycles** |
| **Official Blender `Barcelona Pavilion`** | **145,459 tris** · Architectural sun/pool interior | `6.68 s` | **`4.99 s`** | **`1.34×` faster** · **`24.85 dB` PSNR** · **`0.9158` SSIM** |
| **Golden-Hour Glass Poolside Villa** | 60.8k tris · 1:1 Nishita sun + glass + capillary water | `22.36 s` | **`5.35 s`** | **`4.18×` faster** · **`22.45 dB` PSNR** (`+2.49 dB` vs v2.4.0) · **`0.8231` SSIM** |
| **Rainy Neon Hypercar Tunnel** | 26.0k tris · M=8 Equi-Angular fog + 32 neon lights + wet asphalt | `16.98 s` | **`4.85 s`** | **`3.50×` faster** · **`21.03 dB` PSNR** (`+1.34 dB` vs v2.4.0) · **`0.8321` SSIM** |
| **Official `bob` v1.3.1 Suite** *(8 `.pipe` scenes)* | `v8_engine`, `gear_train`, `camera_lens`, `bicycle`, etc. | `1.31–3.14 s` | **`88–964 ms`** (`lite`: **`21–415 ms`**) | **`3.26×–14.91×` faster** vs Cycles · `bary-lite` CPU beats `bob` GPU on all 8! |
| **Official `sculta` v0.5.1 Suite** *(4 CAD + PCD)* | `flange72`, `hinge`, `mill_slots_bores`, `bracket_agent` | `1.55–1.87 s` | **`246–280 ms`** (`lite`: **`61–89 ms`**) | **`6.09×–7.17×` faster** vs Cycles · full path trace + auto Ø/PCD SVG in `849 KiB` |

### Selected Side-by-Side Visual Verification Plates *(Full 53-Plate Gallery → [`docs/SHOWCASE_50_GALLERY.md`](./docs/SHOWCASE_50_GALLERY.md))*

![Official Blender BMW27 (699,578 tris): Bary Pro Left (4.25s, 1.80x faster, 31.07 dB / 0.9774 SSIM) vs Blender 5.3.1 Cycles Right (7.65s)](./docs/assets/showcase_v24/plates/37_official_bmw27.webp)

![Official Blender 3.3 Splash Island Fortress City (8.73M tris, 854 instances): Bary Pro Left (20.75s, 1.12x faster) vs Blender 5.3.1 Cycles Right (23.18s)](./docs/assets/showcase_v24/plates/31_blender_splash_33.webp)

![Official Blender Lone Monk (1.69M tris, 1,615 instances, near=1.12, shift_y=0.071): Bary Pro Left vs Blender 5.3.1 Cycles Right](./docs/assets/showcase_v24/plates/32_blender_lone_monk.webp)

![Golden-Hour Glass Villa Poolside: Bary Pro Left (5.35s, 4.18x faster, 22.45 dB) vs Blender 5.3.1 Cycles Right (22.36s)](./docs/assets/showcase_v24/plates/38_cinema_villa_poolside.webp)

![Rainy Neon Hypercar Tunnel: Bary Pro Left (4.85s, 3.50x faster, 21.03 dB) vs Blender 5.3.1 Cycles Right (16.98s)](./docs/assets/showcase_v24/plates/39_cinema_hypercar.webp)

![4-Engine Showdown on Official Bob v8_engine.pipe: Bob v1.3.1 vs bary-lite 849 KiB vs bary-pro vs Blender 5.3.1](./docs/assets/showcase_v24/plates/41_bob_v8_engine.webp)

![Native Bary-Pipe Genus-7 Bolted Flange + Auto Ø1.360 m PCD SVG Blueprint + 4-Engine Comparison](./docs/assets/showcase_v24/plates/53_bary_pipe_flange_pcd_blueprint.webp)

---

## Core Technical Highlights

1. **Cinema GPU Compute Path Tracer (`wgpu` WGSL Compute)**:
   - **High-Occupancy Metal/Vulkan/DX12 Ray Tracing**: Depth-15 16-bin/object-sweep SAH TLAS + **48B Hot/Cold SoA `tri_data`** + **Unified Single-Loop Stack-36 TLAS/BLAS** traversal + `std::thread::scope` parallel BLAS (`4×` faster cold build), **Single-Pass Any-Hit Transparent Shadows**, packed instance opacity bits, O(1) Walker-Vose Alias Table, and **Instance-Silhouette Adaptive Sampling**.
   - **Full glTF 2.0 & Blender 5.3.1 Optical Fidelity**: Linear-display **Blender 5.3.1 OCIO AgX** (`RMSE 0.0118`), scale-adaptive `20 µm` `offset_ray`, exact `KHR_materials_volume` (stateful Beer-Lambert), `KHR_materials_dispersion` (cyclic RGB), `KHR_materials_anisotropy` (UV-tangent texture/rotation), `KHR_materials_iridescence` (Belcour-Barla thin-film Airy), `KHR_materials_specular` + Kutz F82-Tint, `KHR_materials_sheen`, `KHR_lights_punctual`, `EXT_mesh_gpu_instancing`, full **skeletal LBS skinning + dynamic `anim_time`**, chromatic `sss_radius` Random-Walk SSS, **physical camera `near`/`far` clipping & `shift_x`/`shift_y` architectural lens shift**, **Unbiased Spatiotemporal ReSTIR DI**, M=8 Equi-Angular volumetric fog RIS, and 256×128 area-averaged HDRI/Sky 2D CDF MIS.
   - **Dual Denoiser Architecture**: Zero-dependency **5×5 B3-Spline SVGF + Temporal Reprojection** in `bary` (`3.67 MiB`), and **Apache-2.0 Intel OpenImageDenoise 2.5.1** (resolution-cached Metal/CPU buffers, zero-copy unified memory, `cleanAux = true`, 96-SPP AA albedo/normal refinement) in `bary-pro` (`53.05 MiB` portable bundle).
2. **Sub-850 KiB Zero-GPU Pure-Rust CAD + CPU Path Tracer (`bary-lite`, `849 KiB`)**:
   - **Multi-Core `CpuTlas` SAH-BVH2 CPU Path Tracer**: Heitz GGX VNDF, area-light MIS, deterministic glass Fresnel, QMC light stratification, adaptive sky/matte sampling, work-stealing `std::thread::scope`, parallel specular-preserving À-Trous denoiser, and Blender 5.3.1 AgX — all inside an **`849.05 KiB`** zero-GPU executable.
   - **Industrial CAD, DFM Critique & Metrology SVG**: Manifold-guarded `f64` CSG with T-junction stitching (`genus-7` watertight verified), Bishop-frame `tube()`/`pipe()` sweeps, concave beveled `extrude2d()`, Half-Edge ops, 5 mechanical generators (`Lathe`, `SplineLoft`, `InvoluteGear`, `HelicalSpring`, `FacetedBlade`), deterministic 3D-printing/DFM audit (`eval`), **ISO-10303-21 STEP AP214**, STL, 3MF, and **Auto Ø Bore & Bolt-Circle PCD Dimensioned 4-View SVG Blueprints**.
3. **AI-Native Engine Architecture (Slim 5-Tool Default / 78 Full MCP Tools + `Bary-Pipe`)**:
   - Deflate-compressed MCP schema catalog & WGSL shaders, direct typed `Bary-Pipe` dispatch, multi-session HTTP `SessionPool`, atomic `scene_batch` with `$alias` bindings & CoW Undo/Redo, and `.barys` v3 (`53×` faster saves).

---

## 7-Crate Acyclic Rust Workspace (144 Unit Tests · 0 Warnings)

```text
bary-math     -> SIMD vectors/matrices/quaternions, finite/TRS guards, AABB, Ray, wgpu [0,1] off-axis projections
bary-geo      -> Primitives, 7 industrial CAD generators (Lathe/Loft/Gear/Spring/Blade/SweptTube/Extrude2D), 12-Bin SAH BVH2, HalfEdgeMesh, manifold-guarded f64 CSG, sculpt, GeoNodes, physics
bary-scene    -> Stable-ID cycle-safe Scene graph, Principled BSDF v2 + full KHR PBR extensions + procedural materials, skeletal Animation & Rig, physical near/shift Camera
bary-command  -> Single Command Bus, CoW snapshot pool, $alias atomic batching, bounded Undo/Redo, .barys v3 I/O
bary-io       -> STEP AP214, STL, 3MF, Auto-PCD 4-View SVG, Multi-Core CpuTlas CPU Path Tracer, Pure-Rust PNG, glTF 2.0 (LBS skinning + KHR optics/lights/instancing), OpenUSD, OBJ, OpenEXR/NPY, BarySceneIR v1, Web HTML
bary-render   -> wgpu 4x MSAA PBR viewport, WGSL Compute Cinema Path Tracer (Deep SAH TLAS + 48B SoA + Single-Pass Shadows + ReSTIR DI + Adaptive Sampling + 5x5 SVGF + AgX), cached Apache-2.0 OIDN 2.x loader
bary-mcp      -> JSON-RPC 2.0 MCP Server (Slim 5-tool default / 78 full tools), Bary-Pipe DSL, DFM/3D-Print Audit, bary-lite / bary / bary-pro binaries
```

---

## Building From Source & Verification

```bash
# Build all 3 optimized release tiers (0 warnings)
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --bin bary
RUSTFLAGS="-D warnings" cargo build --release -p bary-mcp --features pro --bin bary-pro

# Package self-contained < 100 MB bary-pro bundle (bundles Apache-2.0 OIDN dylibs with @loader_path)
./scripts/package_pro.sh

# Run full test suites & dual Clippy across all tiers (144 unit tests, 0 warnings)
cargo test --workspace --lib --features bary-render/oidn
cargo clippy --workspace --all-targets -- -D warnings -A clippy::chunks_exact_to_as_chunks
cargo clippy -p bary-mcp --no-default-features --bin bary-lite -- -D warnings -A clippy::chunks_exact_to_as_chunks
```

---

## License

Everything in this repository is dual-licensed under **[MIT](./LICENSE) OR [Apache-2.0](./LICENSE-APACHE)** — all crates, including the `bary-render` GPU path tracer and `bary-pro` Intel OpenImageDenoise (Apache-2.0) integration. No copyleft, no CLA, no feature gating in the open crates. See [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md) for optional hosted services built on top of the open engine.

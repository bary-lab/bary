# Bary Studio Full-History Evolution & Quantitative Retrospective (`v0.1.0` → `v2.4.47`)

> An honest, measurement-backed engineering retrospective across **65 verified releases** — from the initial `v0.1.0` desktop prototype (`~19 MiB`) through the `v2.3.1–v2.4.0` consolidation and the **47-release `v2.4.1–v2.4.47` continuous optimization marathon** (`849 KiB` `bary-lite` · `3.67 MiB` `bary` · `53.05 MiB` `bary-pro` · **53 verified plates + 10 animated comparison videos**).

---

## 1. Master Release Timeline (`v0.1.0` → `v2.4.47`)

| Era / Releases | Theme | Binary Footprint (macOS arm64) | Tests | Key Breakthroughs & Quantified Impact |
| :--- | :--- | :--- | ---: | :--- |
| **`v0.1.0` → `v1.0.0`** | 8-Crate GUI Prototype → Production 1.0 | `18.86 MiB` (`bary-studio`) | `30 → 103` | Core `wgpu` Metal PBR + first WGSL path tracer, Half-Edge, `f64` CSG, glTF/USD/OBJ, 72 MCP tools, zero-warning Clippy, chaos & adversarial JSON-RPC tests |
| **`v2.0.0` → `v2.2.0`** | Headless-First, Sub-1MB `bary-lite` & `bary-pro` OIDN | `898 KiB` · `3.83 MiB` · `53.05 MiB` | `136+` | Dropped desktop GUI (`-80%` size), dual MIT/Apache-2.0 license, `Bary-Pipe` DSL, ISO STEP AP214, True TLAS/BLAS, ReSTIR DI, 5×5 SVGF, multi-core CPU Path Tracer inside `< 1 MiB` `bary-lite`, Apache-2.0 Intel OIDN 2.5.1 in `bary-pro` |
| **`v2.3.1` → `v2.4.0`** | 10-Version Sharpness, Optics & Speed Consolidation | `898 KiB` · `3.82 MiB` · `53.05 MiB` | `171` | Tent AA, multi-sample normal G-buffer, OIDN `cleanAux = true`, exact Nishita azimuth (`Villa +4.56 dB`), wet asphalt & Fresnel clearcoat (`Hypercar +2.35 dB`), O(1) Alias Table, unified TLAS/BLAS, adaptive sampling (`BMW27 6.54 s`, `30.79 dB / 0.9716 SSIM`) |
| **`v2.4.1` → `v2.4.7`** | Color Science, Volumetric RIS & Khronos GLB Parity | `898 KiB` · `3.82 MiB` · `53.05 MiB` | `136+` | M=8 Equi-Angular fog RIS (`Hypercar -22%` worst-tile RMSE), exact Veach Sky MIS (`BMW27 +1.09 dB`, `Villa +2.11 dB`), linear-display AgX outset (`2.5×` lower RMSE), `KHR_materials_volume`/`dispersion`/`sheen`, `512 MiB` 4K texture auto-guard + bilinear HDRI, `20 µm` `offset_ray` (`GlassHurricane +8.13 dB` → `35.31 dB`!) |
| **`v2.4.8` → `v2.4.13`** | Full glTF 2.0 Optics, Skinning & Official Blender Sanitizer | `898 KiB` · `3.85 MiB` · `53.05 MiB` | `138` | `256×128` area-averaged HDRI CDF + bitangent fix (`BoomBox +12.12 dB`, `WaterBottle 43.20 dB`), skeletal LBS skinning (`BrainStem +5.28 dB`), UV-tangent `anisotropy` & Belcour-Barla `iridescence` (`BarnLamp +12.55 dB` → `40.97 dB`), dielectric-only transmission + Kutz F82-Tint (`bronze_shark +10.22 dB` → `41.29 dB`), `KHR_lights_punctual` + `EXT_mesh_gpu_instancing`, Blender 5.x `texCoord:-1` sanitizer + Random-Walk SSS |
| **`v2.4.14` → `v2.4.19`** | Multi-Million-Triangle GPU & OIDN Metal Breakthrough | `898 KiB` · `3.86 MiB` · `53.05 MiB` | `140` | 48B Hot/Cold SoA `tri_data` (`-57%` cache footprint), parallel BLAS (`4×` faster), cached Metal OIDN + zero-copy unified memory (**OIDN `391 → 51 ms` = `7.7×` faster!**, `ABeautifulGame` 1.5M tris in `0.67 s` = **`12.40×` faster than Cycles!**), stateful Beer-Lambert (`MosquitoInAmber +4.13 dB` → `38.86 dB`), glTF `default_scene()` (`Barcelona +13.15 dB` → `24.85 dB`), ReSTIR SSS bypass, **1 GiB buffer/Metal scaling** (**8.73M-tri Blender 3.3 Splash!**) |
| **`v2.4.20` → `v2.4.30`** | `bary-lite` CPU Engine Overhaul, Industrial CAD & Diet #1–#3 | `898 KiB` · `3.74 MiB` · `53.05 MiB` | `141` | `inv_dir + stack_t` BVH2, `CpuTlas`, Heitz GGX VNDF, work-stealing CPU PT; deflate-compressed WGSL (`-80.6 KiB`) & MCP schema (`-50 KiB`) + typed `Bary-Pipe` dispatch (`-33.4 KiB`); Bishop-frame `tube()`/`pipe()`, concave beveled `extrude2d()`, manifold CSG T-junction stitching (`genus-6`), auto Ø/PCD SVG blueprints, DFM 3D-print critique, OIDN `cleanAux` & 96-SPP AA albedo/normal refinement |
| **`v2.4.31` → `v2.4.42`** | CSG Watertightness, Single-Pass Shadows, CPU MIS & Diet #4 | `865 KiB` · `3.69 MiB` · `53.05 MiB` | `142` | Submesh group propagation, monotonic `scene.version` GPU cache fix, CSG triplanar UVs, `38°` crease normals, dynamic `anim_time` skeletal video playback, `1.70×` faster curved crystal glass, `genus-7` manifold-guarded CSG, sort/`serde_json` dedup (`bary-lite 865 KiB`, `bary 3.69 MiB`), packed opacity bits, single-pass transparent shadows, CPU PT area-light MIS + QMC stratification + adaptive sampling, CLI `--help`/`-p` & JSON stdout fix |
| **`v2.4.43` → `v2.4.47`** | Physical `near`/Shift Lens, Deep TLAS, Sub-850 KiB Diet #5 & 53+10 Showcase | **`849 KiB` · `3.67 MiB` · `53.05 MiB`** | **`144` (0 warn)** | Physical camera `near`/`far` & architectural `shift_x`/`shift_y` (fixed `Lone Monk`), depth-15 SAH TLAS + stack-36 + instance-silhouette adaptive sampling (`Splash 3.3` 8.73M tris **`1.12×` faster than Cycles!**, `Classroom` **`1.13×`**), Diet #5 smashing **`bary-lite` to `849.05 KiB` (48 pages!)** and **`bary` to `3.67 MiB`**, pole-sliver elimination + **`100/100` watertight official examples**, and complete **53-plate (`51/53` faster, median `4.38×`) + 10-video (`10/10` faster, `1.24×–10.49×`)** open-source gallery |

---

## 2. Quantitative Progression Across Key Dimensions

### A. Binary Size Discipline (Massive Feature Expansion While Continuously *Shrinking* Binaries)

| Binary Tier | `v1.0.0` | `v2.0.0` | `v2.2.0` | `v2.4.0` | **`v2.4.47`** | Net Change |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| **`bary-lite`** (Zero-GPU CAD + CPU PT + STEP + PCD SVG) | — | `2.18 MiB` | `898.1 KiB` | `898.1 KiB` | **`849.05 KiB`** (`869,424 B`, 48 pages) | **`-62.0%` vs v2.0** (`-49.0 KiB` vs v2.4.0 while adding `CpuTlas`, GGX VNDF, MIS, `tube()`, `extrude2d()`, DFM audit, Auto-PCD SVG, `near`/`shift`!) |
| **`bary`** (Headless Metal/Vulkan/DX12 GPU Engine) | `18.86 MiB` *(GUI)* | `3.74 MiB` *(no HTTP)* | `3.83 MiB` | `3.82 MiB` | **`3.67 MiB`** (`3,853,232 B`) | **`-80.5%` vs v1.0** (`-146.0 KiB` vs v2.4.0 despite adding full glTF skinning, KHR optics, 48B SoA, Single-Pass Shadows, Depth-15 TLAS, `near`/`shift`!) |
| **`bary-pro`** (Self-Contained Cinema + OIDN 2.5) | — | — | `53.05 MiB` | `53.05 MiB` | **`53.05 MiB`** (`6.37 MiB` bin + OIDN) | **`24.5×` smaller than Blender 5.3.1 (`~1.30 GiB`)** |

### B. Optical Parity & Render Speed Leap (`v2.2.0` → `v2.4.0` → `v2.4.47`, Apple M5 Metal)

| Benchmark Scene | Metric | `v2.2.0` | `v2.4.0` | **`v2.4.47` (`bary-pro`)** | Blender 5.3.1 Cycles | Total Gain |
| :--- | :--- | ---: | ---: | ---: | ---: | :--- |
| **Official `BMW27`** *(699,578 tris)* | Render Time | `6.49 s` | `6.54 s` | **`4.25 s`** | `7.65 s` | **`1.80×` faster than Cycles** (`-2.29 s` since v2.4.0) |
| | PSNR / SSIM | `28.62 dB` / `0.9596` | `30.79 dB` / `0.9716` | **`31.07 dB` / `0.9774`** | *(ref)* | **`+2.45 dB` PSNR · `+0.0178` SSIM** |
| **Glass Villa Poolside** *(60.8k tris)* | Render Time | `12.25 s` | `10.20 s` | **`5.35 s`** | `22.36 s` | **`4.18×` faster than Cycles** (`-6.90 s` since v2.2!) |
| | PSNR / SSIM | `15.40 dB` / `0.6436` | `19.96 dB` / `0.7924` | **`22.45 dB` / `0.8231`** | *(ref)* | **`+7.05 dB` PSNR · `+0.1795` SSIM** |
| **Rainy Neon Hypercar** *(32 lights)* | Render Time | `7.60 s` | `5.91 s` | **`4.85 s`** | `16.98 s` | **`3.50×` faster than Cycles** (`-2.75 s` since v2.2!) |
| | PSNR / SSIM | `17.34 dB` / `0.7447` | `19.69 dB` / `0.8149` | **`21.03 dB` / `0.8321`** | *(ref)* | **`+3.69 dB` PSNR · `+0.0874` SSIM** |
| **26-Asset Khronos + Poly Haven** | Mean Parity | — | — | **`38.45 dB` / `0.9895` SSIM** | *(ref)* | **`2.54×–12.40×` faster than Cycles** |
| **53-Plate / 10-Video Open-Source Suite** | Win Rate | — | — | **`51/53` plates · `10/10` videos** | *(ref)* | **Median `4.38×` plates · `1.24×–10.49×` videos** |

---

## 3. Core Architectural Lessons Learned (`v0.1` → `v2.4.47`)

1. **Test on Real Dirty Open-Source Assets Early and Often**: Nearly every high-impact breakthrough in `v2.4.1–v2.4.46` (`+12.55 dB` anisotropy, `+12.12 dB` sub-mm normals, `+13.15 dB` multi-scene glTF, `+10.22 dB` dielectric-only transmission, `+8.13 dB` 20-micron ray offsets, `near`/`shift` camera clipping, 1 GiB Metal storage, `genus-7` CSG T-junction stitching) was uncovered by testing against real Khronos, Poly Haven, Blender Foundation, Bob, and Sculta assets rather than synthetic spheres.
2. **Rust Binary Footprint Is Won by Controlling Monomorphization & Metadata, Not Cutting Features**: Across 47 releases we added `CpuTlas`, GGX VNDF, area-light MIS, `tube()`, `extrude2d()`, DFM critique, auto-PCD SVG blueprints, glTF skinning, KHR optics, and physical `near`/`shift` cameras while **shrinking `bary-lite` by `-49 KiB` (`898 → 849 KiB`) and `bary` by `-146 KiB` (`3.82 → 3.67 MiB`)** via deflate-compressed WGSL/schemas, direct typed DSL dispatch, and eliminating redundant `DriftSort`/`BTreeMap`/`serde_json` generic instantiations.
3. **Cache-Line Discipline & Single-Pass Traversal Beat Micro-Tweaks**: Splitting `GpuTri` into 48B hot/cold SoA, caching Metal OIDN buffers (`391 → 51 ms`), packing static opacity bits into `GpuInstance::info.w`, single-pass transparent shadows, and depth-15 SAH TLAS let pure-WGSL software ray tracing beat Apple M5 Hardware RT in Blender Cycles on **`51 / 53` plates** (including **8.73M-triangle** Blender 3.3 Splash!) and **`10 / 10` videos**.
4. **Honest Measurement Prevents Regressions**: Every patch was gated on real measured metrics (PSNR/SSIM/speed/bytes/144 unit tests/dual Clippy); experiments that regressed VGPR occupancy or crossed a Mach-O page boundary were immediately reverted or reworked.

---

## 4. Next-Generation Roadmap (`v2.5+`)

- **Hardware RT Pipeline (`ray_query` / Metal 3 Acceleration Structures)** once exposed stably in `wgpu` for an additional `2×–4×` speedup on extreme overlap foliage/cloister scenes (`30_blender_splash_40`, `32_blender_lone_monk`).
- **Multi-Bounce Path Guiding (ReSTIR GI)** for caustics and deeply occluded interiors.
- **Native OpenColorIO LUT & ACES 2.0 Loader** alongside the calibrated Blender 5.3.1 AgX curve.
- **Live Shared-Memory / WebRTC Framebuffer Bridge** into `bary-web` for sub-50ms interactive AI co-authoring.

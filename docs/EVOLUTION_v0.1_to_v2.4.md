# Bary Studio Full-History Evolution & Quantitative Retrospective (`v0.1.0` → `v2.4.0`)

> An honest, measurement-backed engineering analysis of every milestone from the initial `v0.1.0` desktop prototype (`18.86 MiB`) through the `v2.3.1–v2.3.10` 10-version optimization marathon to the **`v2.4.0`** 3-tier headless cinema & CAD release (`898 KiB` `bary-lite` · `3.82 MiB` `bary` · `53.05 MiB` `bary-pro`).

---

## 1. Master Release Timeline (`v0.1.0` → `v2.4.0`, 18 Milestones)

| Version | Era / Theme | Binary Footprint (macOS arm64) | Test Suite | Key Breakthroughs & Quantified Impact |
| :--- | :--- | :--- | ---: | :--- |
| **`v0.1.0`** | Initial 8-Crate Prototype | `~19 MiB` (`bary-studio` GUI) | `30` | Core `wgpu` Metal PBR + first WGSL compute path tracer, Half-Edge, CSG, sculpting, GeoNodes, XPBD cloth, glTF/USD/OBJ, 68 MCP tools |
| **`v0.2.0`** | Interop & Governance | `~19 MiB` | `35` | Bi-directional `BarySceneIR v1`, `< 40 KB` single-file Web HTML exporter, scene-graph cycle guard, bounded undo, `ai_autofix_scene`, 72 MCP tools |
| **`v0.3.0`** | Industrial Hardening | `~19 MiB` | `81` | `f64` coplanar CSG, non-manifold Half-Edge defense, IEEE-754 bitcast NaN-free WGSL path tracer/SVGF, glTF negative-scale determinant factoring, concave ear-clipping USD/OBJ |
| **`v1.0.0`** | Production 1.0 Baseline | `18.86 MiB` (`bary-studio`) | `103` | Zero-warning Clippy (`-95` warnings), 51k-tri BVH & 320-cmd undo chaos suites, 55+ adversarial MCP JSON-RPC tests, `0.981 s` 30s killer demo, GitHub Actions CI |
| **`v2.0.0`** | 3-Tier Diet & `Bary-Pipe` | `2.18 MiB` lite · `3.74 MiB` mcp · `12.45 MiB` studio | `126 + 17` | 8-iteration optics/CSG overhaul (`1.93×–4.42×` faster stills, `4.81×–6.02×` faster videos vs Blender 5.3.1), 2D PBR textures, CoW undo, `$alias` batching, `Bary-Pipe` DSL, STL/3MF/4-View SVG, 5 industrial CAD primitives, `install.sh` |
| **`v2.1.0`** | Headless-First & True TLAS/BLAS | `2.24 MiB` lite · `3.83 MiB` bary | `135 + 21` | Dropped desktop GUI (`bary-app`), unified **MIT OR Apache-2.0** license, Triangle-BVH narrow-phase `verify-3d`, multi-session HTTP `SessionPool`, `.barys` v3 (`53×` faster save), True Two-Level TLAS/BLAS + Emissive Mesh Light CDF, zero-dep Float32 **OpenEXR & NumPy** 6-AOVs, Docker & Windows CI |
| **`v2.2.0`** | Sub-1MB `bary-lite` & `bary-pro` OIDN | **`898 KiB`** lite · `3.83 MiB` bary · `53.05 MiB` pro | `136 + 25 + 10` | Broke `< 1 MiB` on `bary-lite` (smaller than `bob` ~1.1 MB & `sculta` ~1.2–1.7 MB) WITH built-in multi-core CPU Path Tracer & ISO STEP AP214; added **Unbiased Spatiotemporal ReSTIR DI**, Equi-Angular Fog, Sky 2D CDF, 25-stop Blender 5.3.1 AgX, 5×5 SVGF, glTF sRGB fix, and Apache-2.0 **Intel OIDN 2.5.1** (`bary-pro`, BMW27 `SSIM 0.960`, `6.49 s`) |
| **`v2.3.1`** | Global Sharpness & OIDN Precision | `898 KiB` · `3.83 MiB` · `53.05 MiB` | `136 + 25 + 10` | Tent AA filter (`r = 0.65 px`), multi-sample normal G-buffer (`sum_nrm`), OIDN `cleanAux = true` + single-submission batched 3-AOV GPU readback (`-620 ms`), tighter bloom knee (`0.25×`); visibly sharper BMW27 spokes & headlights |
| **`v2.3.2`** | Villa Sun, Horizon & Water Parity | `898 KiB` · `3.83 MiB` · `53.05 MiB` | `136 + 25 + 10` | Fixed `NishitaPhysical` horizontal X-axis mirror sign to match Blender Cycles 1:1, removed horizon brightness step discontinuity, upgraded `WaterRipples` to Gerstner + multi-octave capillary fbm; Villa **`PSNR +4.59 dB`** (`15.40 → 19.99 dB`), **`SSIM +0.150`** (`0.644 → 0.794`) |
| **`v2.3.3`** | Hypercar Wet Tarmac & Clearcoat | `898 KiB` · `3.83 MiB` · `53.05 MiB` | `136 + 25 + 10` | Scale-normalized `WetAsphalt` bump + zero puddle bump + `0.08` dry clearcoat (100% eliminated white gravel sparkles); Fresnel-driven energy-conserving Clearcoat BSDF; Hypercar **`PSNR +2.33 dB`** (`17.34 → 19.67 dB`), **`SSIM +0.070`** (`0.745 → 0.815`) |
| **`v2.3.4`** | GPU Speed #1: O(1) Alias Table | `898 KiB` · `3.83 MiB` · `53.05 MiB` | `136 + 25 + 10` | Replaced O(log N) binary light search with zero-extra-byte **O(1) Walker-Vose Alias Table**, hoisted opaque shadow exit; **BMW27 jumped to `PSNR 30.88 dB` (`+2.23 dB`) & `SSIM 0.9706`** (`7.06 s`) |
| **`v2.3.5`** | GPU Speed #2: Unified TLAS+BLAS | `898 KiB` · `3.83 MiB` · `53.05 MiB` | `136 + 25 + 10` | Upgraded TLAS to 8-bin SAH (1-instance leaves) and collapsed dual-stack nested BVH loops into a **single-loop unified `stack[32]`**; bit-exact speedup: **Villa `13.34 s → 10.18 s` (`1.31×`)**, **Hypercar `8.08 s → 6.29 s` (`1.29×`)** |
| **`v2.3.6`** | GPU Speed #3: Adaptive Sampling | `898 KiB` · `3.83 MiB` · `53.05 MiB` | `136 + 25 + 10` | Zero-extra-buffer variance-guided adaptive sampling (`32 SPP` warmup, normal-coherence & albedo-edge guarded, ReSTIR synchronized); **BMW27 `6.54 s` (`SSIM 0.9716`, 192 SPP `-1.48 s`)**, **Hypercar `5.91 s` (`2.87×` faster than Cycles!)** |
| **`v2.3.7`** | Binary Size Diet Round 2 | **`898 KiB`** · **`3.82 MiB`** · `53.05 MiB` | `136 + 25 + 10` | OS-gated `wgpu` backends (`macos: metal`, `linux: vulkan`, `windows: dx12+vulkan`), slim `axum`/`tokio`, dropped `tracing`, full operator-level WGSL minifier (`-17.3 KiB`), de-monomorphized `bary-io`/`bary-command` path writers; **`bary` dropped to `4,002,672 B` (`3.817 MiB`)** |
| **`v2.3.8`** | Sci-Fi Animated WebP #1 | `898 KiB` · `3.82 MiB` · `53.05 MiB` | `136 + 25 + 10` | Reproducible `examples/scifi_cyber_fish.py` ("AURELIA-IX": 131 CAD parts, 70.5k tris, articulated swimming wave + spinning gears + dispersive sapphire fins) → `36f` in `26.4 s` (`0.73 s/f`), **`700.5 KiB`** animated WebP |
| **`v2.3.9`** | Sci-Fi Animated WebP #2 & #3 | `898 KiB` · `3.82 MiB` · `53.05 MiB` | `136 + 25 + 10` | `VALKYRIE-07` Cyberpunk Mecha (`100` parts, `36f` in `21.7 s` / `0.60 s/f`, **`805 KiB`** WebP) + Hypercar 30f side-by-side tracking A/B vs Blender 5.3.1 (`16.6 s` / `0.55 s/f`, **`795 KiB`** WebP) |
| **`v2.3.10`** | `bary-lite` CPU PT & Docs Overhaul | `898 KiB` · `3.82 MiB` · `53.05 MiB` | `136 + 25 + 10` | Upgraded `bary-lite` CPU Path Tracer with Tent AA + multi-sample aux normals (`6.92 s` Chronometer, zero byte growth); embedded all animated WebPs & updated `v2.3.x` plates across bilingual READMEs |
| **`v2.4.0`** | **Grand Consolidation Release** | **`898 KiB` · `3.82 MiB` · `53.05 MiB`** | **`171` total (0 warn)** | Verified **10/10 Dirty GLB Suite** (`Hero Textured Studio`: `PSNR 26.57 dB` `+1.50 dB`, `SSIM 0.9207`, `3.72×` faster than Cycles), verified self-contained `< 54 MiB` `bary-pro` bundle, full historical retrospective & release packaging |

---

## 2. Quantitative Progression Across Key Dimensions

### A. Binary Size Discipline (Feature Explosion While *Shrinking* Binaries)

| Binary Tier | `v1.0.0` | `v2.0.0` | `v2.1.0` | `v2.2.0` | **`v2.4.0`** | Net Change vs First Release |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| **`bary-lite`** (Zero-GPU CAD + CPU PT + STEP) | — | `2.18 MiB` | `2.24 MiB` | `898 KiB` | **`898.08 KiB`** (`919,632 B`) | **`-59.8%`** (added CPU PT + STEP!) |
| **`bary`** (Headless Metal/Vulkan/DX12 GPU Engine) | `18.86 MiB` *(GUI)* | `3.74 MiB` *(no HTTP)* | `3.83 MiB` | `3.83 MiB` | **`3.817 MiB`** (`4,002,672 B`) | **`-79.8%` vs v1.0** (`-16.6 KiB` vs v2.1 despite ReSTIR/Sky CDF/Adaptive/OIDN!) |
| **`bary-pro`** (Self-Contained Cinema + OIDN 2.5) | — | — | — | `53.05 MiB` | **`53.05 MiB`** (`< 100 MiB`) | **`24.5×` smaller than Blender 5.3.1 (`~1.3 GB`)** |

### B. Optical Parity & Render Speed vs Blender 5.3.1 Cycles (`1280×720 @ 96 SPP`, Apple M5 Metal)

| Benchmark Scene | Metric | `v2.1.0 / v2.2.0` | **`v2.4.0` (`bary-pro`)** | Blender 5.3.1 Cycles | Improvement (`v2.2 → v2.4`) |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **Official `BMW27`** *(699,578 tris)* | Render Time | `6.49 s` | **`6.54 s`** *(std `6.28 s`)* | `7.65 s` | `1.17×–1.22×` faster than Cycles (192 SPP `-2.95 s`) |
| | PSNR / SSIM vs 512 GT | `28.62 dB` / `0.9596` | **`30.79 dB` / `0.9716`** | `44.97 dB` / `0.9958` | **`+2.17 dB` PSNR · `+0.0120` SSIM** |
| | HF Noise (`hf_med`) | `0.00055` | **`0.00042`** | `0.00154` | **`3.67×` cleaner than Cycles** |
| **Glass Villa Poolside** *(109 ents)* | Render Time | `12.25 s` | **`10.20 s`** | `22.36 s` | **`-2.05 s` (`2.19×` faster than Cycles)** |
| | PSNR / SSIM vs Cycles | `15.40 dB` / `0.6436` | **`19.96 dB` / `0.7924`** | *(ref)* | **`+4.56 dB` PSNR · `+0.1488` SSIM** |
| **Rainy Neon Hypercar** *(32 lights)* | Render Time | `7.60 s` | **`5.91 s`** | `16.98 s` | **`-1.69 s` (`2.87×` faster than Cycles)** |
| | PSNR / SSIM vs Cycles | `17.34 dB` / `0.7447` | **`19.69 dB` / `0.8149`** | *(ref)* | **`+2.35 dB` PSNR · `+0.0702` SSIM** |
| **15-Texture Hero Studio** *(Dirty GLB)* | Render Time | `2.39 s` | **`2.40 s`** | `8.94 s` | **`3.72×` faster than Cycles** |
| | PSNR / SSIM vs Cycles | `25.07 dB` / `0.9077` | **`26.57 dB` / `0.9207`** | *(ref)* | **`+1.50 dB` PSNR · `+0.0130` SSIM** |

---

## 3. Core Architectural Lessons Learned (`v0.1` → `v2.4`)

1. **Headless-First Architecture Unlocked Everything**: Dropping `egui`/`winit` in `v2.1.0` shrank the binary by `5×` (`18.86 → 3.82 MiB`), eliminated cross-platform GUI CI friction, and positioned Bary cleanly as an AI-first 3D engine paired with `bary-web` for human review.
2. **Every Visual Gap Had an Exact Physical Root Cause**:
   - *Soft fine detail* came from box AA jitter + single-sample normal G-buffer (`s == 0u`) + OIDN `cleanAux = false` (`v2.3.1`).
   - *Villa lighting mismatch* came from a single flipped `-cos(az)` horizontal sign in Nishita sun azimuth (`v2.3.2`, instant `+4.59 dB` PSNR).
   - *Hypercar tarmac sparkles & car-paint variance* came from un-normalized procedural bump gradients + fixed `0.28` clearcoat sampling probability (`v2.3.3`, `+2.33 dB` Hypercar & `+2.23 dB` BMW27!).
3. **Metal SIMD-32 Occupancy Matters More Than Micro-Tactics**: Flattening the dual-stack nested TLAS/BLAS loops into a single unified flat `while` loop (`v2.3.5`) delivered an instant **`1.29×–1.31×` bit-exact GPU speedup** on complex multi-instance scenes (`Villa -3.16 s`, `Hypercar -1.80 s`) while *reducing* shader code length.
4. **Honest 3-Tier Packaging Beats Compromising Either Extreme**: Rather than bloating `bary-lite` with GPU/OIDN or starving `bary-pro` of neural denoising, keeping **`bary-lite` (`898 KiB`)**, **`bary` (`3.82 MiB`)**, and **`bary-pro` (`53 MiB`)** cleanly separated from one Rust workspace lets users choose the exact footprint while showcasing transparent, reproducible `bary-pro` quality.

---

## 4. Next-Generation Roadmap (`v2.5+`)

- **Hardware RT Pipeline (`ray_query` / Metal 3 Acceleration Structures)** as an optional fast-path when exposed through `wgpu` for an additional `2×–4×` traversal speedup on 1M+ triangle scenes.
- **Multi-Bounce Specular & Path Guiding (ReSTIR GI)** for caustics and heavily occluded architectural interiors.
- **Native ACES 2.0 & OpenColorIO LUT Loader** alongside the built-in 25-stop Blender 5.3.1 AgX curve.
- **Live Streaming WebRTC / Shared-Memory Framebuffer Bridge** into `bary-web` for sub-50ms interactive AI co-authoring.

# Bary Studio `v2.4.0` Release Notes

**10 Iterative Quality, Speed & Size Breakthroughs Consolidated (`v2.3.1 → v2.3.10 → v2.4.0`)**

Bary `v2.4.0` marks a major leap in visual fidelity, Apple Metal / Vulkan / DX12 path-tracing throughput, binary compactness, and live sci-fi showcase tooling across all three native tiers:

- **`bary-lite` (`898 KiB` / `919,632 B`, Sub-1MB, Zero-GPU)**: Pure-Rust CAD, `f64` CSG, Half-Edge, `Bary-Pipe` DSL, ISO STEP AP214 / STL / 3MF / SVG / GLB / OBJ, Slim 5-tool MCP, and a sharpened **Tent-AA Multi-Core CPU Path Tracer** with multi-sample auxiliary normals & Blender 5.3.1 AgX.
- **`bary` (`3.82 MiB` / `4,002,672 B`, Zero External Dependencies)**: Smaller than `v2.1.0` & `v2.2.0` (`-16.5 KiB`) while adding O(1) Walker-Vose light sampling, Unified Single-Loop TLAS+BLAS traversal, 8-bin SAH TLAS, zero-extra-buffer Variance-Guided Adaptive Sampling, Fresnel-driven energy-conserving Clearcoat, and exact Blender Nishita sun parity.
- **`bary-pro` (`53.05 MiB` Self-Contained `< 100 MB` Bundle)**: Bundled Apache-2.0 **Intel OpenImageDenoise 2.5.1** upgraded to `cleanAux = true` with single-submission batched 3-AOV GPU readback.

---

## Highlights vs `v2.2.0`

### 1. Visual Clarity & Blender 5.3.1 Cycles Parity Leap
- **Official Blender `BMW27` (699,578 tris, `1280×720 @ 96 SPP`)**:
  - **`bary-pro`**: `PSNR` **`28.62 → 30.79 dB` (`+2.17 dB`)**, **`SSIM` `0.9596 → 0.9716`** (`0.9724` @ 192 SPP), **`6.54 s`** vs Blender 5.3.1 Cycles `7.65 s` (**`1.17×` faster**, **`3.67×` lower HF noise**, **`4.86×` faster GLB import**).
  - **`bary` (3.82 MiB)**: `PSNR` **`27.37 → 29.06 dB`**, `SSIM` **`0.9186 → 0.9308`**, **`6.28 s`** (`1.22×` faster than Cycles).
- **Golden-Hour Glass Villa Poolside (`1280×720 @ 96 SPP`)**:
  - Fixed Nishita sun azimuth mirror sign, horizon scattering continuity, and upgraded `WaterRipples` to directional Gerstner + multi-octave capillary detail: **`PSNR` `15.40 → 19.96 dB` (`+4.56 dB`)**, **`SSIM` `0.6436 → 0.7924` (`+0.149`)**, render time **`12.25 s → 10.20 s`** (**`2.19×` faster** than Cycles `22.36 s`).
- **Rainy Neon Hypercar Tunnel (`1280×720 @ 96 SPP`)**:
  - Eliminated foreground dry-tarmac white gravel sparkles (`WetAsphalt` scale-normalized bump + smooth mirror puddles) and added Fresnel-driven energy-conserving automotive Clearcoat: **`PSNR` `17.34 → 19.69 dB` (`+2.35 dB`)**, **`SSIM` `0.7447 → 0.8149` (`+0.070`)**, render time **`7.60 s → 5.91 s`** (**`2.87×` faster** than Cycles `16.98 s`).
- **10-Asset Dirty GLB QA Stress Suite**: **`10/10 (100%)` PASS**, `15-Texture Hero Studio` `PSNR` **`25.07 → 26.57 dB` (`+1.50 dB`)**, `SSIM` **`0.9207`**, **`2.40 s` vs Cycles `8.94 s` (`3.72×` faster)**.

### 2. Three-Stage GPU Throughput Engine (`v2.3.4` – `v2.3.6`)
- **O(1) Walker-Vose Alias Table**: Zero-extra-byte single-read light selection replacing O(log N) binary search across 700+ emissive mesh lights & ReSTIR candidates.
- **8-Bin SAH TLAS + Unified Single-Loop Stack TLAS+BLAS**: Single flat `stack[32]` traversal loop maximizes Apple Metal SIMD-32 occupancy (`-3.16 s` Villa, `-1.80 s` Hypercar, bit-exact).
- **Zero-Extra-Buffer Variance-Guided Adaptive Sampling**: Mandatory `32 SPP` warmup (`48 SPP` glossy/glass) with normal-coherence (`> 0.994`) & albedo-edge guards, synchronized cleanly with `cs_restir_spatial`.

### 3. Binary Size Diet Round 2 (`v2.3.7`)
- OS-specific `wgpu` backend gating (`macos: metal`, `linux: vulkan`, `windows: dx12 + vulkan`), slim `axum` & `tokio` feature sets, removed unused `tracing` crate, lexer-safe full operator/punctuation WGSL minifier (`-17.3 KiB`), and de-monomorphized `bary-io`/`bary-command` path writers.
- Final macOS arm64 `release-lite` footprints: **`bary-lite` `898.08 KiB`** (`919,632 B`) · **`bary` `3.817 MiB`** (`4,002,672 B`) · **`bary-pro` portable bundle `53.05 MiB`**.

### 4. Reproducible Sci-Fi Animated WebP Showcases (`v2.3.8` – `v2.3.9`)
- [`docs/assets/v24_cyber_fish_pro.webp`](./assets/v24_cyber_fish_pro.webp) — **AURELIA-IX** Mechanical Cyber-Fish (`131` articulated CAD parts, `36f` in `26.4 s` / `0.73 s/f`, `700.5 KiB`) via [`examples/scifi_cyber_fish.py`](../examples/scifi_cyber_fish.py).
- [`docs/assets/v24_cyber_mech_pro.webp`](./assets/v24_cyber_mech_pro.webp) — **VALKYRIE-07** Cyberpunk Mecha (`100` articulated CAD parts, `36f` in `21.7 s` / `0.60 s/f`, `805.0 KiB`) via [`examples/scifi_cyber_mech.py`](../examples/scifi_cyber_mech.py).
- [`docs/assets/v24_hypercar_vs_blender.webp`](./assets/v24_hypercar_vs_blender.webp) — **Rainy Hypercar 30f Side-by-Side A/B** (`bary-pro` `16.6 s` / `0.55 s/f` vs Blender 5.3.1 Cycles, `794.7 KiB`) via [`examples/compose_hypercar_comparison_webp.py`](../examples/compose_hypercar_comparison_webp.py).

### 5. Complete Historical Retrospective
See [`docs/EVOLUTION_v0.1_to_v2.4.md`](./EVOLUTION_v0.1_to_v2.4.md) for the full 18-release engineering analysis from `v0.1.0` through `v2.4.0`.

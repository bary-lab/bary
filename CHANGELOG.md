# Changelog

All notable changes to **Bary Studio** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [2.5.85] - 2026-12-29

### Added — Official 85th-Patch Release: Standalone HTML 2-Finger Touch Pinch/Pan & Synchronous PNG Snapshot (`v2.5.81 → v2.5.85` Milestone)
- **Mobile Multi-Touch & Instant PNG Capture (`crates/bary-io/src/{web_viewer.html,web_export.rs}`)**:
  - Upgraded the zero-CDN `<40 KB` interactive HTML viewer from single-pointer drag to full multi-pointer tracking (`Map`), enabling smooth 2-finger pinch-zoom (perspective & orthographic) and 2-finger camera-basis pan on touch devices plus clean `pointercancel` handling.
  - Added synchronous post-render PNG snapshot capture (`PNG` toolbar button & hotkey `S`) triggered immediately after `dev.queue.submit()` (WebGPU) and `ctx.fill()` (Canvas3D fallback) for crisp 1-click screenshots, achieving 1:1 parity with `bary-web v2.4.85` while keeping `killer_demo_30s` HTML `< 40 KB` (`0` CDN).
- **Cumulative `v2.5.81 → v2.5.85` Official 85th-Patch Release Highlights**:
  - **CPU Preview `COLOR_0`/Perspective-Correct/Ortho/Mask Parity & `driftsort` Elimination (`v2.5.81`)**: Perspective-correct barycentric interpolation, `COLOR_0` vertex colors, `AlphaMode::Mask` cutout discard, unlit emissive, true orthographic `--quad` views, and elimination of 6 `driftsort` calls in `bary-io`.
  - **10-Brush High-Poly Parallel Sculpt Engine (`v2.5.82`)**: Added `Flatten`, `Scrape`, and symmetrical `Paint` (`COLOR_0`) parallel sculpt brushes.
  - **Procedural `GeoNodeGraph` Deformers & Color Nodes (`v2.5.83`)**: Added `GeoNodeKind::Twist`, `Taper`, `SetVertexColor` plus `scatter_on_mesh()` OOB/NaN safety guard.
  - **Bary-Pipe DSL `| twist()` / `| taper()` & Axis-Selectable `| color()` (`v2.5.84`)**: Copy-on-write `| twist(deg, axis=...)` & `| taper(factor, axis=...)` modifiers plus X/Y/Z gradient axes on `| color()`, sharing zero-duplication kernels with `bary-geo`.

## [2.5.84] - 2026-12-29

### Added — Bary-Pipe DSL `| twist()` & `| taper()` Deformers + Axis-Selectable `| color(..., axis="x"|"y"|"z")`
- **Shared Mesh Deformer & Vertex-Color Kernels (`crates/bary-geo/src/{nodes.rs,lib.rs}`)**:
  - Extracted zero-duplication `deform_twist_mesh()`, `deform_taper_mesh()`, and `set_mesh_vertex_color()` kernels shared between `GeoNodeGraph` and `Bary-Pipe` DSL.
- **Declarative Pipe Deformers (`crates/bary-mcp/src/{dsl.rs,lib.rs}`)**:
  - Wired copy-on-write `| twist(deg, axis="y")` and `| taper(factor, axis="y")` modifiers plus `axis="x"|"y"|"z"` gradient support on `| color()` via shared `mutate_mesh_cow()` and `parse_axis_arg()` (`dsl_twist_taper_and_color_axis_preserve_shared_mesh_cow`), keeping `bary-lite <= 850.00 KiB` & `bary <= 3.80 MiB`.

## [2.5.83] - 2026-12-29

### Added & Fixed — `GeoNodeGraph` `Twist`, `Taper` & `SetVertexColor` Procedural Nodes + `scatter_on_mesh` Safety Guard
- **Procedural Deformer & Color Nodes (`crates/bary-geo/src/{nodes.rs,lib.rs}`)**:
  - Added `GeoNodeKind::Twist` (helical twist along X/Y/Z axis span with normal/tangent recomputation), `GeoNodeKind::Taper` (linear cross-section taper/flare along X/Y/Z), and `GeoNodeKind::SetVertexColor` (uniform or axis-gradient `COLOR_0` vertex coloring directly inside procedural DAGs).
  - Hardened `scatter_on_mesh()` against out-of-bounds triangle indices and non-finite vertex positions (`geo_nodes_twist_taper_vertex_color_and_scatter_safety`).

## [2.5.82] - 2026-12-29

### Added — High-Poly Parallel Sculpt Engine `Flatten`, `Scrape` & Symmetrical `Paint` (`COLOR_0`) Brushes
- **Expanded Sculpt Brush Suite (`crates/bary-geo/src/{sculpt.rs,lib.rs}`)**:
  - Added `SculptBrushKind::Flatten` (projects vertices smoothly onto the local average tangent plane `(avg_pos, avg_normal)`), `SculptBrushKind::Scrape` (shaves raised peaks above the local plane for positive strength or fills valleys below for negative strength), and `SculptBrushKind::Paint` (symmetrical XYZ vertex-color `COLOR_0` painting via `SculptStroke.color: Option<[f32; 4]>` with smooth falloff and zero geometry distortion).
  - Updated `sculpt_all_ten_brushes_and_flatten_scrape_paint_behavior` covering all 10 parallel brushes across `bary-geo`, `bary-command`, and MCP `sculpt_stroke`.

## [2.5.81] - 2026-12-29

### Fixed & Optimized — Zero-GPU CPU Preview `COLOR_0`/Perspective-Correct/Ortho/Mask Parity & `driftsort` Elimination
- **Pure-CPU Studio Preview Rasterizer (`crates/bary-io/src/cpu_preview.rs`)**:
  - Added perspective-correct barycentric interpolation for world position, surface normals, and per-vertex `COLOR_0` RGBA colors (previously dropped in `bary-lite --preview`).
  - Added `AlphaMode::Mask` (`alpha_cutoff`) fragment discard, preserved `emissive` on `unlit` materials, fixed orthographic camera parallel view direction, and upgraded 2×2 `--quad` Front/Right/Top engineering panels to true parallel orthographic projections (`cpu_preview_renders_vertex_colors_alpha_mask_and_ortho_quad`).
- **Binary Footprint Optimization (`crates/bary-io/src/{bary_ir.rs,aov_io.rs}`)**:
  - Replaced all 6 remaining `std::slice::sort_by*` (`driftsort`) calls in `bary_ir.rs` & `aov_io.rs` with shared `heapsort_by`, reclaiming Mach-O `__TEXT` headroom in `bary`.

## [2.5.80] - 2026-12-29

### Fixed & Added — Official 80th-Patch Release: Standalone HTML Camera-Basis Top-Down Pan & CAD ViewCube Hotkeys (`v2.5.76 → v2.5.80` Milestone)
- **Standalone `<40 KB` Interactive HTML Viewer Camera Ergonomics (`crates/bary-io/src/{web_viewer.html,web_export.rs}`)**:
  - Fixed top-down pan bug in the offline single-file HTML viewer where vertical Shift/Right-drag pan moved world `+Y` instead of the camera's true screen-up axis (`[-sin(pt)*sin(yw), cos(pt), -sin(pt)*cos(yw)]`), enabling smooth XZ floor-plane panning from Top view.
  - Added CAD ViewCube keyboard hotkeys (`1` Front, `2` Right, `3` Top, `0` Isometric, `P` Persp/Ortho, `T` Tone Mapper, `W` Wireframe, `G` Grid, `O` Auto-Orbit, `R` Reset, `Space` Play/Pause), matching `bary-web v2.4.80` 1:1 while keeping `killer_demo_30s` HTML `< 40 KB` (`0` CDN).
- **Cumulative `v2.5.76 → v2.5.80` Official 80th-Patch Release Highlights**:
  - **Wavefront `.obj`/`.mtl` Vertex Colors & Subsurface Round-Trip (`v2.5.76`)**: Blender/ZBrush/MeshLab `v x y z r g b [a]` per-vertex `COLOR_0` import/export plus `.mtl` `Psub`/`Psubc`/`Psubr` subsurface scattering round-trip.
  - **Bidirectional 3MF 1.2.3 + Materials Extension `<m:colorgroup>` (`v2.5.77`)**: Conditional `<m:colorgroup>` per-vertex `COLOR_0` export across all tiers plus zero-dependency EOCD/Central-Directory `.3mf` importer (`full-io`, wired into `import_asset()`).
  - **Bary-Pipe DSL Camera `ortho`/DoF, `sss_radius`/`normal_scale` & `| color()` Pipe (`v2.5.78`)**: Unified `ortho`/DoF options across `cam("auto")` and manual `cam(...)`, wired `subsurface_radius` & `normal_scale`, added copy-on-write `| color()` vertex-color pipe modifier, and deduplicated `commit_external_mutation` & lock/error shims.
  - **STEP AP214 Transparency, SVG Blueprint `COLOR_0` Shading & `ipnsort`/`driftsort` Elimination (`v2.5.79`)**: ISO 10303-214 `SURFACE_STYLE_TRANSPARENT` for glass/translucent CAD solids, vertex-colored SVG isometric fills, and shared heapsort keeping `bary-lite = 848.95 KiB` & `bary = 3.79 MiB`.

## [2.5.79] - 2026-12-29

### Added — ISO 10303-214 STEP AP214 Glass/Alpha Transparency & SVG Technical Blueprint `COLOR_0` Shading
- **STEP AP214 Material Transparency (`crates/bary-io/src/step.rs`)**:
  - Added ISO 10303-214 `SURFACE_STYLE_TRANSPARENT` + `SURFACE_STYLE_RENDERING_WITH_PROPERTIES` emission for transmissive (`transmission > 0.02`) and translucent (`base_color[3] < 0.98`) materials so glass canopies, sapphire watch crystals, and transparent housings render authentically in FreeCAD, SolidWorks, Fusion 360, Rhino, and OpenCASCADE (`step_ap214_exports_surface_style_transparent_for_glass_and_alpha_materials`).
- **4-View SVG Technical Blueprint Per-Vertex Color Shading (`crates/bary-io/src/svg_blueprint.rs`)**:
  - Modulated isometric shaded triangle fills by average per-vertex `COLOR_0` RGB so vertex-colored CAD parts and thermal/height gradients display accurately in 4-view technical drawings (`svg_blueprint_shades_isometric_view_with_vertex_colors`).

## [2.5.78] - 2026-12-29

### Fixed & Added — Bary DSL Camera `ortho`/DoF Parity, `subsurface_radius`/`normal_scale` Wiring & `| color()` Vertex-Color Pipe Modifier
- **DSL Camera Optics & Orthographic Parity (`crates/bary-mcp/src/dsl.rs`)**:
  - Added `ortho` / `ortho_half_height` support to `cam(...)` / `camera(...)` and fixed `cam("auto", ...)` silently dropping `ortho`, `focus`/`focus_distance`, `aperture`/`dof`, and `fstop`/`f_stop` parameters.
- **Material & Vertex Color Parity (`crates/bary-mcp/src/{dsl.rs,tools.rs,lib.rs}`)**:
  - Fixed `| mat(...)` hardcoding `subsurface_radius: None` (now parses `sss_radius` / `subsurface_radius`) and wired `norm_scale` / `normal_scale` in both DSL `| mat(...)` and MCP `cinema_create_material`.
  - Added `| color(...)` / `| vertex_color(...)` pipe modifier supporting uniform RGB/RGBA/hex colors and vertical `bottom`/`top` linear gradients with copy-on-write mesh isolation for direct `COLOR_0` export to `.glb`, `.obj`, `.3mf`, `.usda`, and HTML (`dsl_camera_ortho_material_sss_radius_and_vertex_color_pipe`).

## [2.5.77] - 2026-12-29

### Added — Full Bidirectional 3MF 1.2.3 Import/Export & Materials Extension `<m:colorgroup>` Per-Vertex `COLOR_0` Support
- **3MF Materials Extension Per-Vertex Color Export (`crates/bary-io/src/threemf.rs`)**:
  - Added conditional 3MF Materials and Properties Extension 1.2.1 (`xmlns:m`, `<m:colorgroup>`, `<m:color>`) export whenever meshes carry non-white `Vertex.color` (`COLOR_0`), modulating by material `base_color`, deduplicating sRGB color palettes, emitting compact flat `p1` or gradient `p1`/`p2`/`p3` triangle indices (with mirrored winding swap), and keeping uncolored meshes pure Core Spec 1.2.3.
- **Zero-Dependency `.3mf` Importer (`crates/bary-io/src/{threemf.rs,lib.rs}`)**:
  - Added `import_3mf` / `import_3mf_bytes` (`full-io`, wired into `import_asset()` for `.3mf` in `bary` & `bary-pro` while keeping `bary-lite <= 850 KiB`) with EOCD/Central-Directory ZIP parsing (Stored & Deflate with 64 MiB decompression cap), all 3MF length units (`micron`..`meter`), `<basematerials>` + `<m:colorgroup>` per-vertex `COLOR_0` preservation (splitting vertices cleanly at sharp face-color seams), and `<build><item transform="..."/>` instancing (`threemf_vertex_color_colorgroup_and_full_import_roundtrip`).

## [2.5.76] - 2026-12-29

### Added — Wavefront `.obj` Per-Vertex Color (`v x y z r g b`) & `.mtl` Subsurface Scattering (`Psub`/`Psubc`/`Psubr`) Bidirectional Round-Trip
- **Wavefront OBJ/MTL Color & Subsurface Parity (`crates/bary-io/src/obj.rs`)**:
  - Added import & export of the Blender/ZBrush/MeshLab Wavefront `.obj` per-vertex color extension (`v x y z r g b [a]`), preserving `Vertex.color` (`COLOR_0`) across `.obj` round-trips while keeping uncolored meshes compact (`v x y z`).
  - Added lossless `.mtl` subsurface scattering round-trip (`Psub`, `Psubc`, `Psubr`) (`obj_mtl_vertex_colors_and_subsurface_roundtrip`, `81/81` `bary-io` tests).

## [2.5.75] - 2026-12-29

### Added — Official 75th-Patch Release: Zero-Stride Subsurface Scattering in `<40 KB` Standalone HTML Viewer (`v2.5.71 → v2.5.75` Milestone)
- **Standalone Interactive HTML Viewer Subsurface Scattering (`crates/bary-io/src/{web_viewer.html,web_export.rs}`)**:
  - Packed MFP-weighted Principled Subsurface Scattering (`subsurface`, `subsurfaceColor`, `subsurfaceRadius`) into the unused negative-`w` half of `@location(7) vol` with **0 extra vertex bytes** (preserving the 120 B vertex stride and `< 40 KB` zero-CDN single-file HTML budget) and added `evalSss()` wrap-diffuse, view-dependent backlit translucency, and back-hemisphere IBL scatter in the WebGPU shader, matching `bary-web v2.4.75` 1:1.
- **Cumulative `v2.5.71 → v2.5.75` Official 75th-Patch Release Highlights**:
  - **Real-Time PBR Viewport Subsurface Scattering (`v2.5.71`)**: Added MFP-weighted wrap-diffuse, view-dependent backlit translucency, and back-hemisphere IBL scatter in `pbr.wgsl` (`MaterialUniform = 224 B`, `53/53` live Apple M5 Metal GPU tests).
  - **`BarySceneIR v1` & OpenUSD Subsurface Parity + `serde_json::value::Serializer` Elimination (`v2.5.72`)**: Full wire round-trip across `.bary.json` & `.usda`, plus dead-code elimination of `serde_json::value::Serializer` shaving **-26 KiB** of `__TEXT` (`bary` `3.79 MiB -> 3.77 MiB`).
  - **glTF 2.0 `.glb` Subsurface Round-Trip & Pure-CPU Path Tracer Subsurface Translucency (`v2.5.73`)**: Lossless `extras.bary` & `KHR_materials_subsurface` `.glb` round-trip plus wrap-diffuse & backlit translucency in `bary --cpu` / `bary-lite` (**0 B** Mach-O growth in `bary-lite`).
  - **`bary-geo` `HalfEdgeMesh` & CSG Boolean `COLOR_0` Vertex Color Preservation (`v2.5.74`)**: Preserves & smoothly interpolates per-vertex RGBA colors across `extrude`, `inset`, `bevel`, `catmull_clark_subdivide`, `mirror`, and BSP `csg_boolean` (`38/38` `bary-geo` tests).

## [2.5.74] - 2026-12-29

### Fixed — `bary-geo` `HalfEdgeMesh` & CSG Boolean `COLOR_0` Vertex Color Preservation and Smooth Interpolation
- **Lossless Vertex Color Pipeline Across Modeling & Booleans (`crates/bary-geo/src/{half_edge.rs,boolean.rs,lib.rs}`)**:
  - Fixed a real modeling data-loss bug where `HalfEdgeMesh` (`from_trimesh`, `extrude_faces`, `inset_faces`, `bevel`, `catmull_clark_subdivide`, `mirror`, `to_trimesh`) and BSP CSG booleans (`csg_boolean`) silently reset `Vertex.color` (`COLOR_0`) to opaque white.
  - Added `HeVertex.color` (`[f32; 4]`) and `CsgVertex.color` with smooth bilinear/barycentric interpolation across Catmull-Clark face/edge points, bevel/inset chamfers, and BSP plane splits (`half_edge_and_csg_boolean_preserve_and_interpolate_vertex_colors`, `38/38` `bary-geo` tests).

## [2.5.73] - 2026-12-29

### Added — glTF 2.0 `.glb` Subsurface Scattering Round-Trip & Pure-CPU Path Tracer Subsurface Wrap/Backlit Translucency (`0 B` in `bary-lite`)
- **Lossless `.glb` Subsurface Scattering (`crates/bary-io/src/gltf_io.rs`)**:
  - Exported `extras.bary` (`subsurface`, linear RGB `subsurfaceColor`, `subsurfaceRadius`) whenever `mat.subsurface > 1e-4`, matching `bary-web v2.4.73` `extractGlbMaterialExtras()` 1:1 on the wire.
  - Imported both `KHR_materials_subsurface` (`subsurface`/`subsurfaceFactor`, `subsurfaceColor`, `subsurfaceRadius`) and `extras.bary` / `extras` with exact linear-to-sRGB conversion (`glb_subsurface_scattering_roundtrips_extras_and_khr_extension`).
- **Pure-CPU Path Tracer Subsurface Scattering (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Added MFP-weighted wrap-diffuse and view-dependent backlit translucency to `ggx_eval()` and NEE direct-light sampling so `bary --cpu` and `bary-lite` match the Metal GPU path tracer, PBR viewport, and `bary-web` on translucent jade, wax, marble, and skin (`cpu_pathtracer_subsurface_scattering_wrap_and_backlit_translucency`, `80/80` `bary-io` tests, **0 B** Mach-O page growth in `bary-lite` & `bary`).

## [2.5.72] - 2026-12-29

### Added & Optimized — `BarySceneIR v1` & OpenUSD Subsurface Scattering Parity + `serde_json::value::Serializer` Elimination (`bary` `-16.8 KiB` -> `3.77 MiB`)
- **Cross-Repo & OpenUSD Subsurface Round-Trip (`crates/bary-io/src/{bary_ir.rs,usd.rs}`)**:
  - Added `subsurface` (`[0, 1]`), `subsurfaceColor`, and `subsurfaceRadius` (`>= 0`) with strict validation to `BaryMaterial` in `BarySceneIR v1`, achieving 1:1 wire parity with `bary-web v2.4.72`.
  - Added lossless `bary:subsurface` / `bary:subsurfaceColor` / `bary:subsurfaceRadius` round-trip in OpenUSD `.usda` export & import (`78/78` `bary-io` tests, `0 B` in `bary-lite`).
- **Architectural Binary-Size Optimization (`crates/bary-mcp/src/{tools.rs,audit.rs,server.rs,cli.rs,dsl.rs}`)**:
  - Replaced all 18 production `serde_json::to_value()` & remaining `json!()` calls with a single shared `to_vec -> from_slice::<Value>` bridge (`to_json_val`), dead-code-eliminating `serde_json::value::Serializer` monomorphizations across `BarySceneIR`, `Entity`, `PbrMaterial`, `GeoNodeGraph`, and MCP structs — shaving **-26 KiB** of `__TEXT` code (reclaiming 2 full 16 KiB Mach-O pages: `bary` `3.79 MiB -> 3.77 MiB`, `bary-lite` `848.89 KiB`).

## [2.5.71] - 2026-12-29

### Added — Real-Time PBR Viewport Subsurface Scattering (Wrap-Diffuse, View-Dependent Backlit Translucency & Back-Hemisphere IBL) (`gpu` only — `0 B` in `bary-lite`)
- **Principled Subsurface Scattering Parity in `--preview` Viewport (`crates/bary-render/src/{types.rs,shaders/pbr.wgsl,shaders/shadow.wgsl,lib.rs}`)**:
  - Added `sss_params` (`linear subsurface_color * normalized subsurface_radius` + `subsurface` weight) to `MaterialUniform`, matching the GPU path tracer's mean-free-path color shift.
  - Added energy-conserving wrap-diffuse terminator softening, view-dependent backlit translucency lobe (`dot(V, -(L + N*0.45))^3`) across all direct lights even when purely backlit, and soft back-hemisphere IBL scatter for wax, jade, marble, foliage, skin, and ruby jewels (`53/53` live Metal GPU tests, `0 B` in `bary-lite`).

## [2.5.70] - 2026-12-29

### Added — Official 70th-Patch Release: `BarySceneIR v1` `normalScale` & `anisotropyTextureId` Wire Parity (`v2.5.66 → v2.5.70` Milestone, `0 B` in `bary-lite` & `bary`)
- **`BarySceneIR v1` Material Map & Normal Strength Parity (`crates/bary-io/src/bary_ir.rs`)**:
  - Added `normalScale` (with strict `[0.0, 10.0]` validation) and `anisotropyTextureId` (with dangling texture ID rejection) on `BaryMaterial`, matching `bary-web v2.4.70` 1:1 on the wire (`77/77` `bary-io` tests, `0 B` in `bary-lite` & `bary`).
- **Cumulative `v2.5.66 → v2.5.70` Official 70th-Patch Release Highlights**:
  - **Pixel-Accurate `AlphaMode::Mask` Cutout Shadows & Clear Glass Shadow Transmittance in Real-Time PBR Viewport (`v2.5.66`)**: Two-tier `shadow_mask_pipeline` for `AlphaMode::Mask` cutouts across CSM & spot shadows while keeping opaque meshes on early-Z depth paths (`52/52` live Metal GPU tests).
  - **Pure-CPU Path Tracer `AlphaMode::Mask` Cutout, `AlphaMode::Blend` Stochastic Transparency & Shadow Ray Alpha Transmittance (`v2.5.67`)**: Full RGBA texture + vertex `COLOR_0` alpha evaluation in zero-GPU `bary-lite` & `bary`.
  - **Full Bary-Pipe `env(...)` Cinema Optics & `mat(...)` Principled BSDF v2 Parity + Zero-Slice `CallExpr` Optimization (`v2.5.68`)**: Wired 26 missing optics/fog/PBR/alpha/iridescence kwargs into Bary-Pipe while eliminating 188 static `&[&str]` slice tables to reclaim a full 16 KiB Mach-O `__DATA_CONST` page (`0 B` net growth on `bary-lite`).
  - **OpenUSD `UsdLux` Physical Radiometric Export, `DiffuseTex.outputs:a` Alpha Wiring & `AlphaMode::Blend` vs Glass Disambiguation (`v2.5.69`)**: Exported `light.effective_radiometric_intensity()` for Watts/Candela/Lux `UsdLux` lights, wired `DiffuseTex.outputs:a -> inputs:opacity.connect` for textured cutouts/blends, and preserved `AlphaMode::Blend` + `unlit` round-trips cleanly.

## [2.5.69] - 2026-12-29

### Fixed — OpenUSD `UsdLux` Physical Radiometric Export, `DiffuseTex.outputs:a` Alpha Wiring & `AlphaMode::Blend` vs Glass Disambiguation (`full-io` — `0 B` in `bary-lite` & `bary`)
- **OpenUSD Physical Radiometry & Cutout/Blend Material Fidelity (`crates/bary-io/src/usd.rs`)**:
  - Exported `light.effective_radiometric_intensity()` for `UsdLux` lights so Blender `Watts` area/point lights and glTF `KHR_lights_punctual` `Candela`/`Lux` lights convert cleanly into Pixar OpenUSD radiometric `inputs:intensity` instead of 683× overexposed raw photometric values.
  - Wired `float inputs:opacity.connect = </World/Materials/.../DiffuseTex.outputs:a>` and `float outputs:a` on `UsdUVTexture` for textured `AlphaMode::Mask` and `AlphaMode::Blend` materials (native Quick Look / RealityKit / Blender USD cutout support).
  - Disambiguated `AlphaMode::Blend` translucent decals from dielectric refractive glass (`transmission`) and preserved `unlit` flags across `.usda` export/import round-trips while remaining 100% backward-compatible with third-party USD glass files (`76/76` `bary-io` tests, `0 B` in `bary-lite` & `bary`).

## [2.5.68] - 2026-12-29

### Added — Full Bary-Pipe `env(...)` Cinema Optics & `mat(...)` Principled BSDF v2 Parameter Parity (`bary-lite` & `bary`)
- **Complete `env(...)` Atmosphere & Camera Optics Wiring (`crates/bary-mcp/src/dsl.rs`)**:
  - Wired all previously unexposed `SetCinemaEnvironment` fields directly into Bary-Pipe: `tm`/`tonemap`/`tone_mapper` (`agx_punchy`, `agx`/`agx_base`, `aces`/`aces_filmic`, `neutral`), `turbidity`, `ozone`, `fog_falloff`/`fog_height_falloff`, `fog_g`/`fog_anisotropy`, `fog_color`/`fog_albedo`, `bloom_thresh`/`bloom_threshold`, `ca`/`chromatic_aberration`, `grain`/`film_grain`, `bokeh`/`bokeh_blades`, and `shutter`/`shutter_angle`.
- **Complete `mat(...)` Principled BSDF v2 & glTF 2.0 Alpha/Iridescence Wiring (`crates/bary-mcp/src/dsl.rs`)**:
  - Wired `cc_rough`/`clearcoat_roughness`, `sss`/`subsurface`, `sss_color`/`subsurface_color`, `aniso`/`anisotropy`, `aniso_rot`/`anisotropy_rotation`, `sheen`, `sheen_color`/`sheen_tint`, `sheen_rough`/`sheen_roughness`, `abs_color`/`absorption_color`, `abs_dist`/`absorption_distance`, `alpha`/`opacity` (auto-promoting to `AlphaMode::Blend` when `< 1.0` unless overridden), `alpha_mode` (`opaque`/`mask`/`blend`), `alpha_cutoff`/`cutoff`, `double_sided`, `irid`/`iridescence`, `irid_ior`/`iridescence_ior`, and `irid_nm`/`iridescence_thickness_nm` (with full preset-cache invalidation on any override and unit-test verification across `25/25` `bary-mcp` tests).

## [2.5.67] - 2026-12-28

### Added — Pure-CPU Path Tracer `AlphaMode::Mask` Cutout, `AlphaMode::Blend` Stochastic Transparency & Shadow Ray Alpha Transmittance (`bary-lite` & `bary`)
- **Full Alpha Cutout & Blend Parity in Zero-GPU CPU Path Tracer (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Upgraded `sample_tex_rgba` & `eval_cpu_surface` to decode full RGBA textures and interpolate vertex `COLOR_0` alpha (`base_alpha * vtx_alpha * tex_alpha`).
  - Added exact `AlphaMode::Mask` (`alpha < alpha_cutoff`) pass-through and `AlphaMode::Blend` stochastic transparency on both primary/secondary path rays and direct-light shadow rays (`is_occluded_cpu`), matching GPU `pathtrace.wgsl` and PBR viewport cutout shadows across both `bary-lite` (`849 KiB`) and `bary` (`75/75` `bary-io` tests).

## [2.5.66] - 2026-12-28

### Fixed — Pixel-Accurate `AlphaMode::Mask` Cutout Shadows & Clear Glass Shadow Transmittance in Real-Time PBR Viewport (`gpu` only — `0 B` in `bary-lite`)
- **Two-Tier Viewport Shadow Pass (`crates/bary-render/src/shaders/shadow.wgsl`, `renderer.rs`, `lib.rs`)**:
  - Added a dedicated `shadow_mask_pipeline` (`vs_mask` / `fs_mask`) reusing `shadow.wgsl` and `material_bgl` for `AlphaMode::Mask` cutout geometry (sampling `albedo_tex.a * base_color.a * vert_color.a` against `alpha_cutoff`) across both the 2-cascade directional shadow atlas and perspective spot shadow map, while keeping opaque geometry on the fast depth-only `shadow_pipeline` for hardware early-Z speed.
  - Stopped highly transmissive dielectric glass (`transmission > 0.45`) and faint `AlphaMode::Blend` surfaces (`alpha < 0.35`) from writing solid-black opaque blockers into viewport depth shadow maps, bringing `--preview` shadows into parity with the GPU path tracer (`52/52` live Metal GPU tests, `0 B` in `bary-lite`).

## [2.5.65] - 2026-12-28

### Fixed & Added — Official 65th-Patch Release: Strict `BarySceneIR v1` Physical Light Unit Validation & Standalone HTML Radiometric Parity (`v2.5.61 → v2.5.65` Milestone)
- **Strict `BarySceneIR v1` Physical Light Unit Validation & Standalone HTML Radiometric Parity (`crates/bary-io/src/{bary_ir.rs,web_viewer.html,web_export.rs}`)**:
  - Updated `import_bary_ir_to_scene` to strictly reject unknown `BaryLight.unit` strings with `IoError::InvalidSceneIr` (matching `bary-web v2.4.65` `INVALID_LIGHT_UNIT` 1:1) instead of silently falling back to `LightUnit::Legacy`.
  - Added exact physical unit conversion (`lRad` supporting `watts`, `candela`, `lux`, and `legacy` across all 5 light kinds) to the `< 40 KB` zero-CDN standalone HTML exporter (`web_viewer.html`, `full-io` gated — `0 B` in `bary-lite`), ensuring Blender Watts and glTF `KHR_lights_punctual` Candela/Lux scenes render with exact radiometric exposure across both WebGPU WGSL and Canvas2D (`74/74` `bary-io` tests).
- **Cumulative `v2.5.61 → v2.5.65` Official 65th-Patch Release Highlights**:
  - **Shared Hardened Radiance `.hdr` Decoder, Pure-CPU HDRI IBL + Yaw (`bary-lite` & `bary`) & OpenUSD `DomeLight` `xformOp:rotateY` (`v2.5.61`)**: Hoisted bounds-checked `.hdr` decoding (`<= 16384×8192`) into `bary-scene`, enabled real equirectangular `.hdr` skybox/IBL + yaw in zero-GPU `bary-lite`, and added OpenUSD `DomeLight` yaw round-trip.
  - **Pure-CPU Path Tracer Analytical Height Fog, All 4 Tone Mappers & Cinema Vignette (`v2.5.62`)**: Brought closed-form exponential height fog + Henyey-Greenstein sun aureole, all 4 `ToneMapper` display modes, and radial vignette to pure-CPU path tracing (`bary-lite` & `bary`).
  - **Unit-Aware Physical Light Audit, HDRI/Nishita Dome Autofix Preservation, Ortho `Camera::frame_aabb` & Shared `miniz_oxide` `.barys` (`v2.5.63`)**: Eliminated false `lighting_overexposed` on Watts/Candela/Lux lights, stopped `ai_autofix_scene` from clobbering HDRI/Nishita domes, fixed orthographic camera framing, and unified `.barys` compression on `miniz_oxide` (reclaiming a full 16 KiB Mach-O page on `bary`).
  - **Standalone HTML Analytical Height Fog & Nishita Auto-Sun (`v2.5.64`)**: Added closed-form exponential height fog and Nishita directional sun transmittance inside `web_viewer.html` while staying `< 40 KB`.

## [2.5.64] - 2026-12-28

### Added — Analytical Exponential Height Fog & Nishita Physical Auto-Sun in Zero-CDN `< 40 KB` Standalone HTML Exporter (`full-io` gated — `0 B` in `bary-lite`)
- **Standalone HTML Viewer Atmosphere Parity (`crates/bary-io/src/web_viewer.html`, `web_export.rs`)**:
  - Added closed-form analytical exponential height fog (`fogDensity`, `fogHeightFalloff`, `fogColor`) across both the embedded WebGPU WGSL shader (`u.fog`) and the Canvas2D fallback path.
  - Synthesized physical Nishita directional sun direction & golden-hour air-mass transmittance when exporting `nishita_physical` / `sunElevationDeg` / `sunAzimuthDeg` scenes with zero explicit directional lights (1:1 parity with `bary-web 2.4.64`), while compacting template CSS/JS to keep standalone showcase exports strictly `< 40 KB` (`73/73` `bary-io` tests, `0 B` in `bary-lite`).

## [2.5.63] - 2026-12-28

### Fixed — Unit-Aware Physical Light Audit, HDRI/Nishita Dome Autofix Preservation & Orthographic `Camera::frame_aabb`
- **Fixed False `lighting_overexposed` on Physical Watts / Candela / Lux Lights (`crates/bary-mcp/src/audit.rs`)**:
  - Updated `audit_scene_snapshot` to sum `light.effective_radiometric_intensity()` instead of raw unit-dependent `light.intensity`, eliminating false overexposure flags on Blender Watts and glTF `KHR_lights_punctual` Candela/Lux lights.
- **Fixed HDRI Panorama & Physical Sky Dome Clobbering in `ai_autofix_scene` (`crates/bary-mcp/src/audit.rs`, `full-tools` gated — 0 B in `bary-lite`)**:
  - Shared `env_has_physical_dome()` across both `audit_scene_snapshot` and `run_scene_autofix` so scenes illuminated by Radiance `.hdr` panoramas, `StudioSoftboxDome`, or sunlit `NishitaPhysical` skies are neither falsely flagged as unlit nor overwritten with an injected `AutofixSunKey`.
- **Fixed Orthographic Framing in `Camera::frame_aabb` (`crates/bary-scene/src/camera.rs`)**:
  - Updated `Camera::frame_aabb` to resize `ortho_half_height` (and clear stale `shift_x`/`shift_y`) when framing orthographic CAD cameras across `camera_frame_targets` and `ai_autofix_scene` (`24/24` `bary-mcp` tests).
- **Unified `.barys` Compression on Shared `miniz_oxide` (`crates/bary-command/`)**:
  - Replaced duplicate `flate2`/`crc32fast` dependency in `bary-command` with workspace-shared `miniz_oxide` (preserving 100% backward compatibility with legacy RFC 1952 gzip `.barys` v2 and binary `.barys` v3), permanently slimming `bary` (`16/16` `bary-command` tests).

## [2.5.62] - 2026-12-28

### Added — Pure-CPU Path Tracer Analytical Height Fog, All 4 Display Tone Mappers & Cinema Vignette Parity (`bary-lite` & `bary`)
- **CPU Path Tracer Atmospheric & Display Parity (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Implemented closed-form analytical exponential height fog with Henyey-Greenstein sun aureole (`fog_density`, `fog_height_falloff`, `fog_anisotropy`, `fog_albedo`) on primary geometry and sky rays matching GPU `pbr.wgsl`/`sky.wgsl` 1:1.
  - Added full 4-mode `ToneMapper` support (`AgxPunchy`, `AgxBase`, `AcesFilmic`, `Neutral`) and radial cinema `vignette` so zero-GPU `bary-lite` (`849 KiB`) matches GPU color management and mood (`73/73` `bary-io` tests).
- **Binary Size Slimming (`crates/bary-mcp/src/tools.rs`)**:
  - Replaced 6 additional `json!()` macros in `tools.rs` to keep both stripped binaries comfortably below budget (`bary-lite <= 850 KiB`, `bary <= 3.80 MiB`).

## [2.5.61] - 2026-12-28

### Added & Hardened — Shared Bounds-Checked Radiance `.hdr` Decoder, Pure-CPU HDRI Equirectangular IBL + Yaw (`bary-lite` & `bary`) & OpenUSD `DomeLight` `xformOp:rotateY`
- **Hardened Shared Radiance `.hdr` Decoder (`crates/bary-scene/src/light.rs`, `crates/bary-render/src/pathtracer.rs`)**:
  - Hoisted the pure-Rust RLE & uncompressed RGBE `.hdr` decoder into `bary_scene::decode_radiance_hdr`, adding strict dimension caps (`<= 16384×8192`) and truncated-RLE bounds guards to eliminate OOM/panic risks on malformed inputs while removing duplicated decoder code from `bary-render`.
- **Pure-CPU Path Tracer Radiance `.hdr` Skybox & IBL + Yaw Parity (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Enabled `bary-lite` (`849 KiB`) and headless CPU path tracing to sample real equirectangular `.hdr` panoramas with bilinear interpolation and `background_rotation` yaw matching GPU `pathtrace.wgsl` / `sky.wgsl` / `pbr.wgsl` 1:1 (`72/72` `bary-io` tests).
- **Pixar OpenUSD `UsdLux DomeLight` Yaw Round-Trip (`crates/bary-io/src/usd.rs`, `full-io` gated — 0 B in `bary-lite`)**:
  - Exported `float xformOp:rotateY` + `xformOpOrder` on `DomeLight` when `background_rotation != 0` and imported `xformOp:rotateY` / `xformOp:rotateXYZ` back into `scene.environment.background_rotation`.

## [2.5.60] - 2026-12-28

### Added — Official 60th-Patch Release: `BarySceneIR v1` Camera Thin-Lens DoF Parity (`v2.5.56 → v2.5.60` Milestone)
- **`BarySceneIR v1` Camera Thin-Lens Depth-of-Field Interop (`crates/bary-io/src/bary_ir.rs`)**:
  - Added validated optional `dofFocusDistance` (`> 0` m) and `dofFStop` (`[0.5, 64]` photography / OpenUSD f-stop) on `BaryCamera`, converting losslessly with `Camera::{f_stop_to_aperture_radius, aperture_radius_to_f_stop, effective_focus_distance}` for 1:1 cross-engine camera DoF parity with `bary-web v2.4.60` (`71/71` `bary-io` tests).
- **Cumulative `v2.5.56 → v2.5.60` Official 60th-Patch Release Highlights**:
  - **Real-Time PBR Viewport Cinema Vignette & Film Grain Parity (`v2.5.56`)**: Unified `apply_cinema_vignette()` & `apply_cinema_grain()` across `pbr.wgsl`, `sky.wgsl`, and `postprocess.wgsl` + serialized macOS CI Metal GPU tests.
  - **Scene Camera Thin-Lens DoF, OpenUSD `focusDistance`/`fStop` Round-Trip & GPU Path Tracer Auto-Inheritance (`v2.5.57`)**: Added `Camera.{dof_focus_distance, dof_aperture}`, Pixar OpenUSD `UsdGeomCamera` bidirectional DoF round-trip, and automatic GPU path-tracer inheritance.
  - **Pure-CPU Path Tracer Thin-Lens DoF (`bary-lite` & `bary`) + Bary-Pipe `cam()` DoF Authoring (`v2.5.58`)**: Added planar-focus thin-lens bokeh to the zero-GPU CPU path tracer (`bary-lite = 849 KiB`) and `focus=`/`fstop=`/`aperture=` to Bary-Pipe `cam(...)`.
  - **Synchronized HDRI Yaw (`background_rotation`) Across GPU Path Tracer, PBR Viewport & `BarySceneIR v1` (`v2.5.59`)**: Wired `EnvironmentSettings.background_rotation` across `pathtrace.wgsl` (including sky-CDF MIS), `sky.wgsl`, `pbr.wgsl` IBL, Bary-Pipe `env(hdri_rot=...)`, and `BarySceneIR v1` (`51/51` live Metal GPU tests).

## [2.5.59] - 2026-12-28

### Fixed & Added — Synchronized HDRI Yaw Rotation (`background_rotation`) Across GPU Path Tracer, Real-Time PBR Viewport & `BarySceneIR v1`
- **Scene Environment & `BarySceneIR v1` Parity (`crates/bary-scene/src/light.rs`, `crates/bary-io/src/bary_ir.rs`)**:
  - Added backward-compatible `EnvironmentSettings.background_rotation` (Y-axis yaw in radians) and wired lossless bidirectional `export_scene_to_bary_ir` / `import_bary_ir_to_scene` sync matching `bary-web`'s `IREnvironment.backgroundRotation` 1:1.
- **GPU Path Tracer + MIS CDF + Real-Time PBR Viewport Lockstep (`crates/bary-render/src/{pathtracer,renderer}.rs`, `shaders/{sky,pbr}.wgsl`, `lib.rs`)**:
  - Replaced the hardcoded `0.0` placeholder in `GpuPathTracer` `fog_albedo[3]` with `scene.environment.background_rotation` (activating `pathtrace.wgsl`'s equirectangular lookup & sky-CDF importance sampling rotation) and hashed it into `compute_scene_signature` to invalidate temporal accumulation on yaw changes.
  - Packed `background_rotation` into `CameraUniform.params[3]` (zero uniform buffer growth) and rotated both `sky.wgsl` and `pbr.wgsl` `sample_sky_ibl`, verified by live Metal GPU test `headless_metal_hdri_background_rotation_syncs_pathtracer_and_viewport` (`51/51` Metal GPU tests).
- **Bary-Pipe `env()` HDRI Rotation & Binary Slimming (`crates/bary-mcp/src/{dsl,tools}.rs`)**:
  - Added `hdri_rot=` / `bg_rot=` / `hdri_rot_deg=` to Bary-Pipe `env(...)` and replaced 7 additional `json!()` macros in `tools.rs` to keep both stripped binaries comfortably under budget (`bary-lite <= 850 KiB`, `bary <= 3.80 MiB`).

## [2.5.58] - 2026-12-28

### Added — Pure-CPU Path Tracer Thin-Lens Depth of Field (`bary-lite` & `bary`) + Bary-Pipe `cam()` DoF Authoring
- **Multi-Core CPU Path Tracer Thin-Lens Bokeh (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Implemented true planar-focus thin-lens Depth of Field (`camera.dof_aperture` & `camera.effective_focus_distance()`) inside the zero-GPU multi-core CPU path tracer powering `bary-lite` (`849 KiB`) and headless CPU renders, guarding adaptive sky early-exit when `dof_aperture > 0` so bokeh fringes never clip (`70/70` `bary-io` tests).
- **Bary-Pipe `cam(...)` Cinema Lens Parameters (`crates/bary-mcp/src/dsl.rs`)**:
  - Added `focus=` / `focus_distance=`, `aperture=` / `dof=`, and `fstop=` / `f_stop=` arguments to `cam(...)` so AI agents can author physical lens DoF once and share it automatically across `bary-lite` CPU path tracing, `bary` GPU path tracing, and Pixar OpenUSD `.usda` export.

## [2.5.57] - 2026-12-28

### Added — Scene Camera Thin-Lens Depth of Field, Pixar OpenUSD `focusDistance`/`fStop` Round-Trip & Path-Tracer Auto-Inheritance (`full-io`/`gpu` gated)
- **Physical Camera DoF Attributes (`crates/bary-scene/src/camera.rs`)**:
  - Added backward-compatible `dof_focus_distance` and `dof_aperture` fields on `Camera` alongside `effective_focus_distance()`, `f_stop_to_aperture_radius()`, and `aperture_radius_to_f_stop()`.
- **Pixar OpenUSD `UsdGeomCamera` `focusDistance` & `fStop` Round-Trip (`crates/bary-io/src/usd.rs`, `full-io` gated — 0 B in `bary-lite`)**:
  - Exported standard OpenUSD `float focusDistance` and `float fStop` properties and imported them back into `Camera.{dof_focus_distance, dof_aperture}` using thin-lens optics (`radius_m = (focal_mm * 0.001) / (2 * f_stop)`, `69/69` `bary-io` tests).
- **GPU Path Tracer Camera DoF Inheritance (`crates/bary-render/src/pathtracer.rs`, `lib.rs`)**:
  - Updated `GpuPathTracer::dispatch_internal` to inherit `camera.dof_aperture` and `camera.effective_focus_distance()` automatically when `PathTraceConfig.aperture <= 0`, while keeping explicit per-render `cfg.aperture` overrides authoritative (`50/50` live Metal GPU tests).

## [2.5.56] - 2026-12-28

### Added & Fixed — Real-Time PBR Viewport Cinema Vignette & Film Grain Parity + macOS CI Metal Stability (`gpu` gated — 0 B in `bary-lite`)
- **Single-Source-of-Truth Optical Vignette & Film Grain (`crates/bary-render/src/shaders/{procedural_common,pbr,sky,postprocess}.wgsl`, `types.rs`, `renderer.rs`)**:
  - Unified `apply_cinema_vignette()` and `apply_cinema_grain()` into `procedural_common.wgsl` and wired `scene.environment.{vignette, film_grain}` via `CameraUniform.post_params` across both opaque/transmissive PBR geometry and skybox rendering (preserving diagnostic `Normals`/`Depth`/`EntityId`/`Unlit` modes untouched), eliminating framing/grain discontinuities between real-time `--preview` and offline GPU path tracing (`49/49` live Metal GPU tests, **0 B in `bary-lite`**).
- **Fixed macOS GitHub Actions CI Metal Queue Contention (`.github/workflows/ci.yml`)**:
  - Serialized `bary-render` Metal GPU tests (`--test-threads=1`), separated core workspace tests, and added `timeout-minutes: 25` so macOS CI no longer stalls on parallel virtualized Metal queues.

## [2.5.55] - 2026-12-28

### Added — Official 55th-Patch Release: `BarySceneIR v1` Cinema Optics, HDRI Yaw & Nishita Sun Parity (`v2.5.51 → v2.5.55` Milestone)
- **`BarySceneIR v1` Cinema Optics & Physical Sun Interop (`crates/bary-io/src/bary_ir.rs`)**:
  - Added validated optional `chromaticAberration` (`[0, 0.05]`), `filmGrain` (`[0, 1]`), `backgroundRotation` (finite radians passthrough), `sunElevationDeg` (`[-15, 90]`), and `sunAzimuthDeg` (`[-360, 360]`) on `BaryEnvironment` with lossless bidirectional sync into `scene.environment` and automatic spherical `sun_direction` alignment (1:1 cross-repo parity with `bary-web v2.4.55`, `68/68` `bary-io` tests).
- **Cumulative `v2.5.51 → v2.5.55` Official 55th-Patch Release Highlights**:
  - **OpenUSD `UsdGeomPointInstancer` Deduplicated Round-Trip (`v2.5.51`)**: Auto-groups shared `(mesh_id, material_id)` instances under `def Scope "Prototypes"` + `def PointInstancer` and imports multi-prototype instancers sharing a single `MeshId`.
  - **Real-Time PBR Viewport Multiple-Scattering Nishita Sky & Auto-Sun (`v2.5.52`)**: Unified `eval_nishita_sky_core()` across path tracer and real-time PBR viewport, auto-injected Nishita directional sun into 2-cascade CSM shadows, and packed all 9 WGSL shaders into one solid LZ77 archive (`all_shaders.pack.z`).
  - **Khronos `KHR_materials_pbrSpecularGlossiness` Conversion (`v2.5.53`)**: Full analytical quadratic Metallic-Roughness conversion plus per-pixel `diffuseTexture` + `specularGlossinessTexture` synthesis and `KHR_texture_transform` support.
  - **Wavefront OBJ/MTL 4-Channel PBR Texture Round-Trip (`v2.5.54`)**: Full `map_Kd`, `map_Bump -bm`, `map_Kn`, `map_Pr`, `map_Pm`, and `map_Ke` import/export with packed ORM synthesis.
  - **GitHub Actions Cloud Release Pipeline**: Migrated to `macos-latest` + `workflow_dispatch` tag support for native 3-OS (`macos-arm64`, `linux-x86_64`, `windows-x86_64`) 10-asset releases.

## [2.5.54] - 2026-12-28

### Added — Wavefront OBJ/MTL Full 4-Channel PBR Texture Round-Trip (`map_Kd`, `map_Bump -bm`, `map_Pr`, `map_Pm`, `map_Ke`, `full-io` gated — 0 B in `bary-lite`)
- **Full PBR `.mtl` Texture Export & Import (`crates/bary-io/src/obj.rs`)**:
  - Extended `parse_mtl_str` to import Blender/Maya/Substance `map_Pr` (roughness) and `map_Pm` (metallic) textures and automatically pack them (with resolution resampling and scalar fallback) into `bary`'s linear ORM `metallic_roughness_texture`, plus `map_Kn` normal-map alias and `-bm <scale>` normal-strength parsing.
  - Extended `export_obj` to persist sidecar PNG texture maps (`textures/obj_tex_*.png`, `obj_pr_*.png`, `obj_pm_*.png`) via the built-in PNG encoder and emit `map_Kd`, `map_Bump -bm`, `map_Pr`, `map_Pm`, and `map_Ke` in the companion `.mtl` library (`67/67` `bary-io` tests, **0 B in `bary-lite`**).

## [2.5.53] - 2026-12-28

### Added — Full Khronos `KHR_materials_pbrSpecularGlossiness` -> Metallic-Roughness PBR Conversion (`full-io` gated — 0 B in `bary-lite`)
- **Official Khronos Specular-Glossiness Converter (`crates/bary-io/src/gltf_io.rs`)**:
  - Added full analytical conversion (`spec_gloss_to_metal_rough`) from legacy Sketchfab/Khronos `KHR_materials_pbrSpecularGlossiness` (`diffuseFactor`, `specularFactor`, `glossinessFactor`, `diffuseTexture`, `specularGlossinessTexture`) into Metallic-Roughness PBR (`base_color`, `metallic`, `roughness`) with per-pixel `albedo_texture` + packed linear `metallic_roughness_texture` synthesis and `KHR_texture_transform` support (`66/66` `bary-io` tests, **0 B in `bary-lite`**).

## [2.5.52] - 2026-12-28

### Added — Real-Time PBR Viewport Multiple-Scattering Nishita Physical Sky, IBL & Auto-Sun Parity (`gpu` gated — 0 B in `bary-lite`)
- **Single-Source-of-Truth Nishita Rayleigh + Mie Physical Atmosphere (`crates/bary-render/src/shaders/{procedural_common,pathtrace,pbr,sky}.wgsl`)**:
  - Extracted `eval_nishita_sky_core()` into `procedural_common.wgsl` shared across `pathtrace.wgsl`, `pbr.wgsl`, and `sky.wgsl`, bringing physically accurate daylight & golden-hour Rayleigh + Mie scattering, ozone absorption, turbidity, and solar disk rendering into the 60+ FPS real-time PBR viewport (`0 B` `CameraUniform` growth via `fog_params.w`/`fog_albedo.w`, **0 B in `bary-lite`**).
- **Physical Nishita Auto-Sun Direction, Shadows & Air-Mass Attenuation (`crates/bary-render/src/{types,renderer,lib}.rs`)**:
  - Wired `nishita_sun_to_light(scene)` into `compute_shadow_cascades()` and auto-injected the air-mass-attenuated Nishita directional sun in `build_gpu_lights()` when `SkyModel::NishitaPhysical` is active without an explicit directional light, closing the lighting/shadow gap between real-time `--preview` and GPU path tracing (`48/48` live Metal GPU tests).

## [2.5.51] - 2026-12-28

### Added — Pixar OpenUSD `UsdGeomPointInstancer` Round-Trip & macOS CI Runner Upgrade (`full-io` gated — 0 B in `bary-lite`)
- **OpenUSD `UsdGeomPointInstancer` Deduplicated Export & Multi-Prototype Import (`crates/bary-io/src/usd.rs`)**:
  - Automatically groups static visible entities sharing `(mesh_id, material_id)` (count `>= 2`) into a single prototype under `def Scope "Prototypes"` and emits a standard Pixar `def PointInstancer` (`rel prototypes`, `int[] protoIndices`, `point3f[] positions`, scalar-first `quath[] orientations`, `float3[] scales`), cutting `.usda` file size proportionally for instanced assemblies while keeping singletons and animated meshes as direct `def Mesh` prims.
  - Added full `def PointInstancer` import supporting single/multi-prototype `rel prototypes`, parent `xformOp` transform composition, `quath[]`/`quatf[]`/`quatd[]` scalar-first quaternion orientations, optional `scales`, and shared-`MeshId` deduplication in `Scene.meshes` without spawning prototype meshes as visible entities (`65/65` `bary-io` tests, **0 B in `bary-lite`**).
- **GitHub Actions macOS Runner Migration (`.github/workflows/{ci,release}.yml`)**:
  - Migrated retired `macos-14` runner labels to `macos-latest` across CI and release workflows so native Apple Silicon CI and prebuilt binary pipelines stay green.

## [2.5.50] - 2026-12-28

### Added — Official 50th-Patch Release: `BarySceneIR v1` Post-Process Optics & Height-Fog Parity (`v2.5.46 → v2.5.50` Milestone)
- **`BarySceneIR v1` Optics & Height-Fog Interop (`crates/bary-io/src/bary_ir.rs`, `full-io` gated — 0 B in `bary-lite`)**:
  - Added validated optional `fogHeightFalloff`, `fogAnisotropy`, `bloomIntensity`, `bloomThreshold`, and `vignette` fields on `BaryEnvironment` with lossless bidirectional round-trip into `scene.environment` (1:1 cross-repo parity with `bary-web v2.4.50`, `64/64` `bary-io` tests).
- **Cumulative `v2.5.46 → v2.5.50` Official 50th-Patch Release Highlights**:
  - **Real-Time Viewport 12-Mode Procedural Micro-Surfaces & Glass Height Fog (`v2.5.46`)**: Single-source-of-truth `procedural_common.wgsl` shared across `pbr.wgsl` and `pathtrace.wgsl` (`0 B` binary growth!) bringing live veined marble, travertine, Geneva stripes, brushed titanium, oak wood, carbon fiber, wet asphalt, and procedural bump normals into 60+ FPS real-time previews, plus height-fog fix for transmissive glass.
  - **Focus-Aware Closest SpotLight Shadow Selection & Seamless Sky Horizon Height Fog (`v2.5.47`)**: Dynamic spotlight shadow targeting by `camera.target` proximity + closed-form infinite-horizon exponential height fog & Henyey-Greenstein sun aureole in `sky.wgsl`.
  - **Pixar OpenUSD `UsdUVTexture` 2D PBR Texture Round-Trip (`v2.5.48`)**: Full `UsdPrimvarReader_float2` + `UsdUVTexture` export/import for albedo, normal, packed ORM metallic/roughness, and emissive maps with sidecar PNG persistence.
  - **Khronos glTF 2.0 `occlusionTexture` Packed-ORM & Real-Time Viewport Ambient Occlusion (`v2.5.49`)**: Lossless packed-ORM & separate strength-weighted occlusion import/export + zero-binding `mr.r` ambient occlusion in `pbr.wgsl`.
  - **End-to-End `BarySceneIR v1` Optics & Height-Fog Parity (`v2.5.50`)**: Verified across all 3 binaries (`bary-lite <= 850 KiB`, `bary <= 3.80 MiB`, `bary-pro` with OIDN 2.5.1), `killer_demo_30s` (`< 40 KB` HTML), `47/47` live Metal GPU tests, and live Metal visual inspection.

## [2.5.49] - 2026-12-28

### Added — Khronos glTF 2.0 `occlusionTexture` Packed-ORM Round-Trip & Real-Time Viewport Ambient Occlusion (`full-io` / `gpu` gated — 0 B in `bary-lite`)
- **Khronos glTF 2.0 `occlusionTexture` ORM Import & Export (`crates/bary-io/src/gltf_io.rs`)**:
  - Imported glTF 2.0 `occlusionTexture` (both shared ORM images with zero copy and separate occlusion maps with `strength` weighting + dimension resampling) into packed linear ORM (`R = AO`, `G = Roughness`, `B = Metallic`) without mutating non-occlusion MR textures (`64/64` `bary-io` tests).
  - Emitted `occlusionTexture` on `.glb` export whenever packed-ORM AO modulation is present for lossless round-trip with Blender, Three.js, and `bary-web`.
- **Zero-Binding Real-Time Viewport Ambient Occlusion (`crates/bary-render/src/{renderer.rs,shaders/pbr.wgsl,lib.rs}`)**:
  - Wired packed ORM `mr.r` ambient occlusion into `pbr.wgsl` (`bit 2` of `aniso_params.w` -> **0 B `MaterialUniform` growth, 0 extra GPU texture bindings, 0 B in `bary-lite`**), guarding legacy all-zero R-channel MR textures against accidental darkening (`47/47` live Metal GPU tests).

## [2.5.48] - 2026-12-28

### Added — Pixar OpenUSD `UsdUVTexture` 2D PBR Texture Round-Trip (`full-io` gated — 0 B in `bary-lite`)
- **OpenUSD `UsdUVTexture` + `UsdPrimvarReader_float2` Material Graph (`crates/bary-io/src/usd.rs`)**:
  - Extended `export_usda_string` and `export_usda` to emit full standard OpenUSD `UsdPrimvarReader_float2` (`st`) + `UsdUVTexture` shader networks (`DiffuseTex` sRGB, `NormalTex` raw with `(2,2,2,1)` scale / `(-1,-1,-1,0)` bias, `MetalRoughTex` ORM `outputs:g`/`outputs:b`, `EmissiveTex` sRGB) and write sidecar PNG maps (`textures/tex_*.png`) using the built-in zero-bloat PNG encoder.
  - Extended `import_usda` to parse connected `UsdUVTexture` channels, load relative PNG/JPEG assets with deduplication into `Scene.textures`, and hardened `parse_paren_nums` / `parse_rel_path` against `.connect` token collisions (`63/63` `bary-io` tests, **0 B in `bary-lite`**).

## [2.5.47] - 2026-12-28

### Added — Focus-Aware Closest SpotLight Shadow Selection & Analytical Sky Horizon Height Fog (`gpu` gated — 0 B in `bary-lite`)
- **Focus-Aware Closest-Active SpotLight Shadow Selection (`crates/bary-render/src/{types,renderer,lib}.rs`)**:
  - Added `compute_spot_shadow_matrix_for_focus(scene, camera.target)` (and updated `compute_spot_shadow_matrix(scene)` to default to `scene.active_camera().target`) so multi-room / multi-hero scenes dynamically shift the 1024×1024 perspective PCF8 spotlight shadow map to the active shadow-casting spotlight closest to the viewer's focus (1:1 cross-repo parity with `bary-web 2.4.47`).
- **Seamless Analytical Infinite-Distance Sky Horizon Height Fog (`crates/bary-render/src/shaders/sky.wgsl`)**:
  - Integrated closed-form exponential height-fog optical depth ($\tau_\infty = d \cdot e^{-k y_0} / (k y)$) + Henyey-Greenstein sun forward scattering directly into `sky.wgsl`, eliminating the sharp horizon seam between foggy terrain (`pbr.wgsl`) and background sky while keeping high zenith skies clear (`46/46` live Metal GPU tests, **0 B in `bary-lite`**).

## [2.5.46] - 2026-12-28

### Added & Fixed — Real-Time PBR Viewport 12-Mode Procedural Micro-Surfaces & Transmissive Glass Height Fog (`gpu` gated — 0 B in `bary-lite`)
- **Single-Source-of-Truth 12-Mode Procedural Micro-Surface Shader (`crates/bary-render/src/{shaders/procedural_common.wgsl,shaders/pbr.wgsl,shaders/pathtrace.wgsl,types.rs,pathtracer.rs,renderer.rs,build.rs,lib.rs}`)**:
  - Extracted the full 12-mode GPU 3D procedural micro-surface library (`MarbleVeins`, `OakWood`, `BrushedMetal`, `WetAsphalt`, `PlasterStucco`, `FabricWeave`, `MicroScratches`, `CarbonFiber`, `WaterRipples`, `GenevaStripes`, `IndustrialPanel`, `LunarRegolith`) into `procedural_common.wgsl` compressed once at build time and shared by BOTH `pbr.wgsl` and `pathtrace.wgsl`, plus a single shared `pack_procedural_surface()` Rust helper (**0 B duplicated WGSL / 0 B in `bary-lite`**).
  - Real-time Metal/Vulkan/DX12 viewport renders (`bary render --preview`) now display live Nero Marquina gold veins, travertine stone, Côtes de Genève stripes, brushed titanium, oak planks, twill carbon fiber, wet asphalt puddles, and procedural bump normals at 60+ FPS with 1:1 parity against the GPU path tracer.
- **Transmissive Glass Atmospheric Height-Fog Fix (`crates/bary-render/src/shaders/pbr.wgsl`)**:
  - Fixed a bug where screen-space refracted glass (`transmission > 0.01 && has_opaque_backdrop`) returned early before applying `compute_height_fog`, bypassing atmospheric height fog entirely. Verified via new live headless Metal GPU test `headless_metal_viewport_procedural_surfaces_and_glass_height_fog` (`45/45` Metal GPU tests).

## [2.5.45] - 2026-12-28

### Added — Official 45th-Patch Release: `BarySceneIR v1` Atmospheric Fog Parity (`v2.5.41 → v2.5.45` Milestone)
- **`BarySceneIR v1` Atmospheric Fog Interop (`crates/bary-io/src/bary_ir.rs`, `full-io` gated — 0 B in `bary-lite`)**:
  - Added optional `environment.fogColor` and `environment.fogDensity` with strict finite/non-negative validation and lossless bidirectional round-trip into `scene.environment.{fog_albedo, fog_density}` for 1:1 cross-repo parity with `bary-web v2.4.45` (`62/62` `bary-io` tests).
- **Cumulative `v2.5.41 → v2.5.45` Official Release Highlights**:
  - **Real-Time PBR Viewport Equirectangular HDRI Skybox & Mipmapped IBL (`v2.5.41`)**: Shared `load_radiance_hdr` + pure-Rust `f32 -> f16` (`Rgba16Float`) wrap-around mipmap pyramid (`0 B` `CameraUniform` growth), fixed orthographic sky rays & `KHR_materials_iridescence` nanometer threshold, eliminated `HashMap` from `bary-render`, `BTreeSet` from `gltf_io`, and added debug-only `wgpu` labels.
  - **Full Khronos glTF 2.0 Morph Targets (`v2.5.42`)**: `POSITION`/`NORMAL` morph deltas (dense + sparse targets), `node.weights` override, `STEP`/`LINEAR`/`CUBICSPLINE` animated `weights` channels evaluated before skinning, and morph-weight cache isolation.
  - **Real-Time Viewport Analytical Height Fog, `KHR_materials_anisotropy` Texture & Exact IEC sRGB EOTF (`v2.5.43`)**: Closed-form height-fog transmittance with Henyey-Greenstein sun scattering, `@binding(6) aniso_tex`, and exact `srgb_to_linear()` base color (`44/44` live Metal GPU tests).
  - **Pixar OpenUSD `UsdLuxDomeLight` HDRI & `inputs:exposure` EV Scaling (`v2.5.44`)**: Bidirectional `DomeLight` (`@env.hdr@`, `latlong`, relative path resolution) and `2^exposure` light energy scaling across all `UsdLux` lights.
  - **End-to-End `BarySceneIR v1` Atmospheric Fog Parity (`v2.5.45`)**: Verified across all 3 binaries (`bary-lite <= 850 KiB`, `bary <= 3.80 MiB`, `bary-pro` with OIDN 2.5.1), `killer_demo_30s` (`< 40 KB` HTML), `44/44` live Metal GPU tests, and live Metal visual inspection.

## [2.5.44] - 2026-12-28

### Added & Fixed — Pixar OpenUSD `UsdLuxDomeLight` (`.hdr` HDRI Round-Trip) & `UsdLux` `inputs:exposure` EV Scaling (`full-io` gated — 0 B in `bary-lite`)
- **OpenUSD `UsdLuxDomeLight` Environment Round-Trip (`crates/bary-io/src/usd.rs`)**:
  - Exported `def DomeLight "EnvironmentDome"` with `asset inputs:texture:file = @<hdri>@`, `token inputs:texture:format = "latlong"`, and `inputs:intensity` whenever `scene.environment.hdri_path` is set, and imported both textured HDRI and untextured color/intensity `DomeLight` blocks (automatically resolving relative `@env.hdr@` paths against the `.usda` file's parent directory in `import_usda`).
- **Pixar OpenUSD `UsdLuxLightAPI` `inputs:exposure` EV Scaling (`crates/bary-io/src/usd.rs`)**:
  - Applied exact `intensity * 2^exposure` scaling across `DomeLight`, `DistantLight`, `SphereLight`, `RectLight`, and `DiskLight` during `.usda` import, fixing dark imports from Blender/Houdini Solaris USD scenes that encode light energy via `inputs:exposure`.
  - Added regression test `usda_domelight_hdri_and_usdlux_exposure_roundtrip` (`61/61` `bary-io` tests).

## [2.5.43] - 2026-12-28

### Added & Fixed — Real-Time PBR Viewport Analytical Height Fog, `KHR_materials_anisotropy` Texture & Exact IEC sRGB EOTF (`gpu` gated — 0 B in `bary-lite`)
- **Real-Time Viewport Analytical Exponential Height Fog (`crates/bary-render/src/{types.rs,renderer.rs,shaders/pbr.wgsl,shaders/sky.wgsl,lib.rs}`)**:
  - Wired `scene.environment.{fog_density, fog_height_falloff, fog_anisotropy, fog_albedo}` into `CameraUniform` (`fog_params` + linear `fog_albedo`, 16-byte aligned) and added closed-form analytical height-fog transmittance (`exp(-density * dist * avg_exp)`) with Henyey-Greenstein forward sun in-scattering + ambient horizon glow in linear HDR before tone mapping (`0` runtime overhead when `fog_density == 0`).
- **Real-Time Viewport `KHR_materials_anisotropy` Texture Map (`crates/bary-render/src/{types.rs,renderer.rs,shaders/pbr.wgsl}`)**:
  - Bound `@group(2) @binding(6) aniso_tex` and packed `has_emissive_tex | (has_aniso_tex << 1)` into `MaterialUniform.aniso_params.w` (**0 B uniform struct growth**), sampling RG tangent direction + B strength mask rotated by `anisotropy_rotation` to match `pathtrace.wgsl` 1:1.
- **Exact IEC 61966-2-1 `srgb_to_linear` Base-Color Fix (`crates/bary-render/src/shaders/pbr.wgsl`)**:
  - Replaced approximate `pow(base_color.rgb, 2.2)` with exact IEC 61966-2-1 `srgb_to_linear()` in `pbr.wgsl`, eliminating up to 3.7× dark-material luminance discrepancies on obsidian/anodized-black/dark-leather surfaces relative to the GPU path tracer and `bary-web`.
  - Added live Metal GPU regression test `headless_metal_viewport_height_fog_and_anisotropy_texture` (`44/44` Metal GPU tests).

## [2.5.42] - 2026-12-28

### Added — Full Khronos glTF 2.0 Morph Targets (`POSITION` / `NORMAL` Deltas, Sparse Targets & Animated `weights` Channels, `full-io` gated — 0 B in `bary-lite`)
- **glTF 2.0 Morph Targets & Animated Blendshapes (`crates/bary-io/src/gltf_io.rs`)**:
  - Implemented `gltf::animation::Property::MorphTargetWeights` evaluation inside `evaluate_gltf_pose` across all 3 glTF 2.0 interpolation modes (`STEP`, `LINEAR`, and `CUBICSPLINE` Hermite tangents) at `anim_time`, with `node.weights()` overriding `mesh.weights()` per glTF 2.0 §3.7.2.1.
  - Applied weighted morph target `POSITION` and `NORMAL` deltas (supporting both dense buffers and `accessor.sparse` facial/blendshape targets without base `bufferView`s) strictly BEFORE Linear Blend Skinning (`JOINTS_0`/`WEIGHTS_0`) and re-normalized morphed normals cleanly.
  - Keyed `imported_mesh_cache` with a 64-bit FNV-1a morph-weight fingerprint so multiple nodes sharing a `gltf::Mesh` with different `node.weights` or animated weights remain cleanly isolated while identical-weight clones still share GPU geometry.
  - Added regression test `glb_morph_targets_static_node_override_sparse_and_animated_weights` (`60/60` `bary-io` tests).

## [2.5.41] - 2026-12-28

### Added, Fixed & Optimized — Real-Time PBR Viewport Equirectangular HDRI Skybox + Mipmapped IBL, Orthographic Sky Fix & Zero-HashMap PathTracer Caches (`gpu` gated — 0 B in `bary-lite`)
- **Real-Time Viewport Equirectangular HDRI Skybox & Prefiltered Mipmapped IBL (`crates/bary-render/src/{renderer.rs,pathtracer.rs,shaders/sky.wgsl,shaders/pbr.wgsl,lib.rs}`)**:
  - Shared `pub(crate) load_radiance_hdr` from `pathtracer.rs` into `BaryRenderer` with a zero-dependency IEEE-754 `f32 -> f16` (`Rgba16Float`) uploader and wrap-around 2×2 mipmap pyramid generator (`mip_level_count = max(w, h).ilog2() + 1`, clamped safely to `[0, 65000]` so extreme HDRI solar spikes never overflow to `Inf`/`NaN`).
  - Extended `camera_bgl` with `@binding(7) hdri_tex` and `@binding(8) hdri_sampler` (`Repeat` U / `ClampToEdge` V, trilinear filtering) and packed `hdri_max_mip` into the free `CameraUniform.sun_dir_color.w` slot (**0 B uniform struct growth**; lazy 1×1 dummy fallback when `hdri_path` is unset).
  - Upgraded `sky.wgsl` and `pbr.wgsl` `sample_sky_ibl(dir, roughness)` to sample the exact same equirectangular longitude/latitude convention as `pathtrace.wgsl`, giving real-time HDRI skybox backdrops, glossy-to-rough prefiltered reflections, smooth diffuse HDRI irradiance, and refracted glass HDRI parity.
  - Added live Metal GPU regression test `headless_metal_viewport_hdri_skybox_and_ibl_reflections` (`43/43` Metal GPU tests).
- **Real-Time Viewport Orthographic Sky Ray & `KHR_materials_iridescence` Nanometer Fix (`crates/bary-render/src/shaders/{sky.wgsl,pbr.wgsl}`)**:
  - Fixed `sky.wgsl` ray reconstruction to use `normalize(far_pt - near_pt)` so orthographic CAD views render exact parallel sky/HDRI rays without perspective radial warping.
  - Fixed `pbr.wgsl` `eval_iridescence` thin-film fade threshold from `0.03` (micrometers) to `30.0` (nanometers), matching `pathtrace.wgsl` and Khronos `KHR_materials_iridescence` 1:1.
- **Zero-HashMap PathTracer & Zero-BTreeSet glTF Diet (`crates/bary-render/src/pathtracer.rs`, `crates/bary-io/src/{gltf_io.rs,bary_ir.rs}`)**:
  - Replaced the last two `HashMap`s in `bary-render` (`prev_transforms` and `blas_cache`) with sorted `Vec` + `binary_search_by_key`, replaced `BTreeSet<usize>` node trackers in `gltf_io.rs` with O(1) `Vec<bool>`, and switched `BaryGeometry::params` to `serde_json::Map` to eliminate redundant monomorphizations and keep both `bary-lite` and `bary` lean under their hard ceilings.

## [2.5.40] - 2026-12-28

### Added — Official 40th-Patch Release: `BarySceneIR v1` `environment.toneMapping` & Standalone HTML 4-Mode Tone-Mapper Parity (`v2.5.36 → v2.5.40` Milestone)
- **`BarySceneIR v1` `environment.toneMapping` & Zero-CDN HTML 4-Mode Tone-Mapper (`crates/bary-io/src/{bary_ir.rs,web_viewer.html}`, `full-io` gated — 0 B in `bary-lite`)**:
  - Added lossless `environment.toneMapping` (`agx-punchy` / `agx` / `aces` / `neutral`) serialization and import (accepting both canonical kebab-case and snake_case aliases) for 1:1 cross-repo color-management interop with `bary-web v2.4.40`.
  - Upgraded the build-time-deflated standalone zero-CDN HTML 3D viewer (`web_viewer.html`, `< 40 KB` `killer_demo_30s`) with an interactive `btnTm` 4-mode tone-mapper switcher (`AgX Punchy` / `AgX` / `ACES` / `Neutral`) packed into the free `u.env.z` uniform float across both WebGPU GGX·AgX and Canvas3D fallback.
- **Cumulative `v2.5.36 → v2.5.40` Official Release Highlights**:
  - **Real-Time PBR Viewport `SkyModel` Procedural IBL & Skybox Parity (`v2.5.36`)**: Added `StudioSoftboxDome`, `NightCityGlow`, `NishitaPhysical`, and `BlackStudio` procedural IBL & skybox matching the GPU path tracer and `bary-web` (`0 B` extra uniforms) + zero-HashMap OpenUSD diet.
  - **Pixar OpenUSD `.usda` Production Pipeline Parity (`v2.5.37`)**: Added `primvars:displayColor`/`displayOpacity` (`COLOR_0` 4-format round-trip), orthographic `UsdGeomCamera`, aperture lens shift, gridded `RectLight`/`DiskLight` `ShapingAPI`, and prefix-safe `parse_scalar`.
  - **Unified 4-Mode Tone-Mapper Across PBR Viewport & Skybox (`v2.5.38`)**: Synced `AgxPunchy` / `AgxBase` / `AcesFilmic` / `Neutral` + IEC sRGB across `pbr.wgsl` and `sky.wgsl` (`0 B` extra uniforms) + 8-HashMap `pathtracer.rs` SwissTable diet.
  - **Real-Time PBR Viewport Perspective Spot-Light Shadow Maps (`v2.5.39`)**: Lazy `1024×1024 Depth32Float` perspective spot shadow pass, uniform-control-flow 8-tap IGN Vogel Disk PCF (`42/42` live Metal GPU tests), and zero-HashMap `BaryRenderer` cache diet.
  - **End-to-End `BarySceneIR v1` & HTML 4-Mode Tone-Mapper Parity (`v2.5.40`)**: Verified across all 3 binaries (`bary-lite <= 850 KiB`, `bary <= 3.80 MiB`, `bary-pro` with OIDN 2.5.1), `42/42` live Metal GPU tests, and live Metal visual inspection.

## [2.5.39] - 2026-12-28

### Added & Optimized — Real-Time PBR Viewport Perspective Spot-Light Shadow Maps & Zero-HashMap Renderer Cache Diet (`gpu` gated — 0 B in `bary-lite`)
- **Real-Time Perspective Spot-Light Shadow Maps (`crates/bary-render/src/{types.rs,renderer.rs,shaders/pbr.wgsl,lib.rs}`)**:
  - Added `compute_spot_shadow_matrix()` building a tight WebGPU `[0, 1]` perspective frustum matching the first enabled shadow-casting `LightKind::Spot`'s outer cone and attenuation range (`1024×1024 Depth32Float`, lazily allocated only when a shadow-casting spotlight is active so scenes without spot shadows pay 0 extra VRAM and 0 extra shadow passes).
  - Bound `@group(0) @binding(6) spot_shadow_map` and added uniform-control-flow 8-tap IGN-rotated Vogel Disk PCF (`sample_spot_shadow_pcf8`) with normal-slope bias in `pbr.wgsl` — 1:1 visual parity with `bary-web 2.4.39`.
  - Added live Metal GPU regression test `headless_metal_viewport_spot_light_casts_perspective_shadow` (`42/42` Metal GPU tests).
- **Zero-HashMap Renderer Resource Cache Diet (`crates/bary-render/src/renderer.rs`)**:
  - Replaced `mesh_cache: HashMap<MeshId, GpuMesh>` and `texture_cache: HashMap<TextureId, GpuTexture>` with binary-searched sorted `Vec` caches, removing both SwissTable monomorphizations from `bary` (`release-lite`).

## [2.5.38] - 2026-12-28

### Added & Optimized — Real-Time PBR Viewport & Skybox 4-Mode Tone-Mapper Parity (`AgxPunchy`/`AgxBase`/`AcesFilmic`/`Neutral`) & `pathtracer.rs` SwissTable Diet
- **Unified 4-Mode Tone Mapping Across `pbr.wgsl` & `sky.wgsl` (`crates/bary-render/src/{renderer.rs,shaders/pbr.wgsl,shaders/sky.wgsl}`, `gpu` gated — 0 B in `bary-lite`)**:
  - Packed `scene.environment.tone_mapper` into the free padding float `cam.ground_color.w` (**0 extra GPU uniform bytes**!) so the real-time PBR viewport and sky backdrop now honor all 4 color-management modes (`AgxPunchy`, `AgxBase`, `AcesFilmic`, `Neutral`) bit-for-bit with `postprocess.wgsl` and `bary-web`.
  - Upgraded `sky.wgsl` from legacy hardcoded ACES + `pow(1/2.2)` to exact Blender 5.3.1 AgX / ACES / Neutral + IEC 61966-2-1 sRGB, eliminating color-management seams between sky backdrop and PBR meshes.
  - Added live Metal GPU regression test `headless_metal_viewport_honors_all_four_tone_mappers_in_pbr_and_sky` (`41/41` Metal GPU tests).
- **`pathtracer.rs` Zero-Overhead SwissTable `HashMap` Diet (`crates/bary-render/src/pathtracer.rs`)**:
  - Eliminated 8 single-pass `HashMap` monomorphizations (`mat_map`, `tex_map`, `seen`, `missing_seen`, `unique_blas_set`, `blas_root_offsets`, `emissive_by_mat`, `tex_mean_cache`) in favor of sorted `Vec` binary search and O(1) BLAS array indexing, reclaiming substantial binary headroom in `bary`.

## [2.5.37] - 2026-12-28

### Added — Pixar OpenUSD `.usda` Production Interop: `primvars:displayColor`/`displayOpacity` (`COLOR_0`), Orthographic Camera, Lens Shift & Gridded Softboxes (`full-io` gated — 0 B in `bary-lite`)
- **OpenUSD `.usda` Studio Pipeline Parity (`crates/bary-io/src/usd.rs`)**:
  - **Per-Vertex Colors (`primvars:displayColor` & `primvars:displayOpacity`)**: Exports and imports linear per-vertex RGBA colors (`interpolation = "vertex"`) with zero extra output for unpainted meshes, achieving 4-format lossless `COLOR_0` round-trip across `.glb`, `BarySceneIR v1`, Standalone HTML, and Pixar OpenUSD `.usda`.
  - **CAD Orthographic Camera & Architectural Lens Shift (`UsdGeomCamera`)**: Exports and recovers `token projection = "orthographic"` (`verticalAperture = 20 × ortho_half_height`) alongside `horizontalApertureOffset` / `verticalApertureOffset` (`shift_x` / `shift_y`).
  - **Gridded Studio Softbox Beam Shaping (`UsdLux` `ShapingAPI`)**: Preserves `spread_deg` on `RectLight` and `DiskLight` via `inputs:shaping:cone:angle = spread_deg / 2`.
  - **Fixed USD Scalar Prefix Collision Bug (`parse_scalar`)**: Required whitespace/`=` delimiter after key names so attributes sharing a prefix (e.g. `horizontalAperture` vs `horizontalApertureOffset`, `inputs:opacity` vs `inputs:opacityThreshold`) never collide regardless of attribute ordering.
  - Added round-trip unit test `usda_vertex_colors_orthographic_lens_shift_and_gridded_softbox_roundtrip` (`58/58` `bary-io` tests).

## [2.5.36] - 2026-12-28

### Added — Real-Time PBR Viewport `SkyModel` Procedural IBL & Skybox Parity (`StudioSoftboxDome`, `NightCityGlow`, `NishitaPhysical`, `BlackStudio`) & Zero-HashMap OpenUSD Diet
- **Real-Time PBR Viewport `SkyModel` IBL Parity (`crates/bary-render/src/{renderer.rs,shaders/pbr.wgsl,shaders/sky.wgsl}`, `gpu` gated — 0 B in `bary-lite`)**:
  - Packed `SkyModel` into the free padding float `cam.sky_horizon.w` (**0 extra GPU uniform bytes**!) and synced `sky.wgsl`'s `CameraUniform` with `light_view_proj_near`:
    - **`StudioSoftboxDome`**: Dark charcoal cyc + 3 roughness-broadened photographic softbox reflection panels (overhead bank, warm key strip, cool rim strip — 1:1 parity with `bary-web 2.4.36` `'studio'` & `pathtrace.wgsl`), illuminating metallic gold/titanium/chrome and sapphire glass in real-time `--preview`.
    - **`NightCityGlow`**: Midnight zenith + roughness-broadened cyan/magenta/amber urban neon skyline reflection bands (1:1 parity with `bary-web 2.4.36` `'tokyo-night'`).
    - **`NishitaPhysical` & `BlackStudio`**: Physical Rayleigh/Mie warm horizon scatter and dark controlled studio backdrop parity.
  - Added live Metal GPU regression test `headless_metal_viewport_sky_models_drive_studio_softbox_and_night_neon_ibl` (`40/40` Metal GPU tests).
- **Zero-HashMap OpenUSD `.usda` Binary Diet (`crates/bary-io/src/usd.rs`, `full-io` gated)**:
  - Replaced both `HashMap<MaterialId, String>` and `HashMap<String, MaterialId>` in OpenUSD export/import with sorted `Vec` binary search / scan, reclaiming binary headroom in `bary` with zero behavioral change.

## [2.5.35] - 2026-12-28

### Added — Official 35th-Patch Release: `BarySceneIR v1` & Zero-CDN HTML Viewer Per-Vertex `COLOR_0` Parity (`v2.5.31 → v2.5.35` Milestone)
- **Bidirectional `BarySceneIR v1` `meshInline` `params.colors` (`COLOR_0`) & Standalone HTML Rendering (`crates/bary-io/src/{bary_ir.rs,web_viewer.html}`, `full-io` gated — 0 B in `bary-lite`)**:
  - Extended `bary_ir.rs` to export per-vertex linear RGBA `params.colors` on `meshInline` geometry whenever any vertex carries non-white `COLOR_0` (automatically falling through painted primitives so vertex colors are never lost, while emitting **0 extra bytes** for unpainted meshes) and import both 3-component RGB and 4-component RGBA `params.colors` losslessly.
  - Upgraded the build-time-deflated standalone zero-CDN HTML 3D viewer (`web_viewer.html`, `< 40 KB` raw) to multiply `baseColor * vertColor` across both the WebGPU GGX·AgX pipeline and Canvas3D fallback (preserving flat-normal expansion and per-triangle alpha-mask fidelity), achieving 1:1 cross-repo `COLOR_0` interop with `bary-web v2.4.35`.
  - Added round-trip regression test `bary_ir_v1_and_html_preserve_mesh_inline_color0_vertex_colors`.
- **Fixed Real-Time PBR Viewport Transmissive Glass Diffuse Leak (`crates/bary-render/src/shaders/pbr.wgsl`, `gpu` gated — 0 B in `bary-lite`)**:
  - Split direct illumination into `lo_diff` and `lo_spec` and tightened `kd` to exact glTF 2.0 `(1.0 - transmission)` so highly transmissive sapphire/crystal materials (`transmission ~ 0.98`) no longer blend 15% opaque Lambertian diffuse over refracted geometry in screen-space refraction.
- **Cumulative `v2.5.31 → v2.5.35` Official Release Highlights**:
  - **Real-Time PBR Viewport Screen-Space Opaque Refraction & Transparent Sorting (`v2.5.31`)**: Back-to-front transparent pass (`depth_write_enabled: false`) + lazy `OpaqueBackdropCache` refraction with 3-channel RGB dispersion, 5-tap frosted blur, Beer-Lambert absorption, and single-tonemap compositing.
  - **Real-Time PBR Viewport 2-Cascade CSM (`4096×2048`) & Macro-to-City Adaptive Shadow Bounds (`v2.5.32`)**: Texel-snapped `0.28×` near hero cascade, IGN-dithered transitions, adaptive `[0.25, 250.0] m` bounds (`>24×` sharper macro watch shadows), and zero-`BTreeMap` glTF export diet.
  - **Full glTF 2.0 `COLOR_0` Across GPU Path Tracer, ReSTIR DI, Viewport & `.glb` Export (`v2.5.33`)**: Cold `GpuTriShade` `pack4x8unorm` vertex colors (keeping hot 48-byte BVH `GpuTriGeom` untouched!), fixed viewport double-gamma bug, and compact normalized U8 `.glb` `COLOR_0` export.
  - **Zero-GPU CPU Path Tracer Orthographic Camera & Oriented Gridded Softbox Parity (`v2.5.34`)**: Full 3-renderer parity across Metal Viewport, GPU Compute Path Tracer + ReSTIR DI, and `849 KiB` `bary-lite` pure-CPU Path Tracer.
  - **End-to-End `BarySceneIR v1` + Zero-CDN HTML Viewer `COLOR_0` Parity (`v2.5.35`)**: Verified across all 3 binaries (`bary-lite <= 850 KiB`, `bary <= 3.80 MiB`, `bary-pro` with OIDN 2.5.1), `39/39` live Metal GPU tests, and live Metal visual inspection.

## [2.5.34] - 2026-12-28

### Added — Zero-GPU CPU Path Tracer Orthographic Camera & Oriented Gridded Studio Softbox Parity (`bary-lite` & `bary`)
- **Zero-GPU CPU Path Tracer CAD Orthographic Projection (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Added parallel orthographic primary ray generation (`camera.is_orthographic()` / `ortho_half_height`) with optical lens shift (`shift_x`/`shift_y`) and near-plane clipping to `render_cpu_pathtrace`, bringing all three `bary` renderers (Real-Time Metal Viewport, GPU Compute Path Tracer + ReSTIR DI, and zero-GPU `bary-lite` CPU Path Tracer) to 100% 1:1 orthographic parity!
- **Oriented `RectArea` `up` Basis & Gridded `spread_deg` Softboxes (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Updated `build_cpu_lights`, NEE area-light sampling, and `intersect_cpu_area_lights` to honor `Light.up` softbox roll orientation and smoothstep `spread_deg` gridded beam shaping (1:1 physical parity with `bary`'s GPU path tracer, real-time PBR viewport, and `bary-web`).
  - Added regression test `cpu_orthographic_camera_and_gridded_rect_area_softbox_parity`.

## [2.5.33] - 2026-12-28

### Fixed & Added — Full glTF 2.0 `COLOR_0` Per-Vertex Color Support Across GPU Path Tracer, ReSTIR DI, Viewport Linear Color Space & `.glb` Export
- **GPU Compute Path Tracer & ReSTIR DI `COLOR_0` Parity (`crates/bary-render/src/{pathtracer.rs,shaders/pathtrace.wgsl}`, `gpu` gated — 0 B in `bary-lite`)**:
  - Fixed silent dropping of per-vertex `COLOR_0` in GPU path tracing: packed triangle vertex colors (`pack4x8unorm`) into the cold `GpuTriShade` block (keeping the hot 48-byte `GpuTriGeom` BVH traversal block untouched!) and interpolated `hit.vert_color` across barycentrics in `cs_pathtrace`, glass secondary reflections, ReSTIR DI initial sampling, and alpha-mask/transparent shadow rays.
  - **Fixed Viewport `pbr.wgsl` `COLOR_0` Double-Gamma Bug**: Applied `pow(2.2)` strictly to sRGB `mat.base_color.rgb` before multiplying by already-linear `in.vert_color.rgb` per **glTF 2.0 §3.7.2.1** (exact parity with `cpu_pathtrace.rs`, `pathtrace.wgsl`, and `bary-web 2.4.33`).
  - Added live Metal GPU regression test `pathtracer_and_restir_render_per_vertex_color0_linear_rgba`.
- **Compact Normalized U8 `COLOR_0` glTF 2.0 `.glb` Export & Color-Seam Deduplication (`crates/bary-io/src/gltf_io.rs`)**:
  - Added vertex color packing to `deduplicate_gltf_mesh` so vertices sharing a position/normal/UV across a hard color seam are never merged.
  - Exported compact 4-byte normalized `UNSIGNED_BYTE` (`5121`) `VEC4` `"COLOR_0"` attributes whenever a mesh carries non-white vertex colors (0 extra bytes for default-white meshes), achieving 1:1 round-trip parity with `bary-web 2.4.33` and Blender.

## [2.5.32] - 2026-12-28

### Added — Real-Time PBR Viewport 2-Cascade Directional Shadow Atlas (`4096×2048` CSM) & Macro-to-City Adaptive Shadow Bounds (`gpu` gated — 0 B in `bary-lite`)
- **2-Cascade Directional Shadow Maps (`crates/bary-render/src/{types.rs,renderer.rs,shaders/pbr.wgsl}`)**:
  - Upgraded `bary`'s real-time PBR viewport shadow map to a **2-Cascade `4096×2048` side-by-side `Depth32Float` atlas** rendered in a single GPU pass via `set_viewport` / `set_scissor_rect` (1:1 parity with `bary-web 2.4.32`):
    - **Cascade 0 (Near Hero)**: Texel-snapped `0.28×` tight frustum centered on `camera.target` (**3.57× higher shadow texel density** around the hero subject with `0.0035 m` near normal offset eliminating Peter Panning).
    - **Cascade 1 (Far World)**: Full scene-bounds shadow cascade with IGN-dithered Cascade 0 → 1 boundary transition and strict half-atlas UV clamping (`[0.0005, 0.4995]` vs `[0.5005, 0.9995]`) preventing mid-atlas seam bleed.
  - **Fixed Macro & Megascale Shadow Clamping Bug (`compute_shadow_cascades`)**: Replaced the hardcoded `[6.0, 45.0] m` scene-radius clamp with adaptive `[0.25, 250.0] m` bounds so macro product shots (e.g., `0.05 m` mechanical watch dials) gain **>24× shadow resolution** while large architectural/city scenes no longer clip distant shadows beyond `45 m`.
  - Added live Metal GPU regression test `headless_metal_viewport_2cascade_csm_casts_crisp_macro_and_far_shadows` in `crates/bary-render/src/lib.rs`.
- **Zero-`BTreeMap` glTF Export Tree Diet (`crates/bary-io/src/gltf_io.rs`)**:
  - Replaced `BTreeMap<EntityId, Vec<EntityId>>` in glTF hierarchy export with a sorted `Vec` binary-search table, reclaiming multi-KiB Mach-O `__TEXT` headroom across both `bary-lite` and `bary` with zero functional change.

## [2.5.31] - 2026-12-28

### Fixed & Upgraded — Real-Time PBR Viewport Back-to-Front Transparent Sorting & Screen-Space Opaque Background Transmission Refraction (`gpu` gated — 0 B in `bary-lite`)
- **Fixed Transparent Depth-Write Occlusion & Arbitrary Draw-Order Bug (`crates/bary-render/src/renderer.rs`)**:
  - Partitioned real-time PBR viewport draws into an opaque depth-writing pass (`depth_write_enabled: true`) followed by a deterministic back-to-front sorted transparent/transmissive pass (`pbr_blend_pipeline` / `pbr_blend_double_sided_pipeline` with `depth_write_enabled: false`), eliminating opaque geometry erasure behind translucent planes and guaranteeing order-independent compositing across entity `HashMap` iteration orders.
- **Real-Time Viewport Screen-Space Opaque Background Transmission Refraction (`crates/bary-render/src/{renderer.rs,shaders/pbr.wgsl}`)**:
  - Upgraded `KHR_materials_transmission` in `bary`'s real-time PBR viewport from sky-only IBL to **true screen-space opaque scene refraction** (1:1 parity with `bary-web 2.4.31`): lazily allocates an `Rgba8Unorm` opaque backdrop copy (`opaque_backdrop`, **0 extra VRAM & 0 texture copies** on opaque-only frames), resolves the 4× MSAA opaque scene + infinite grid between passes, and samples refracted opaque geometry in `pbr.wgsl` via `project_refracted_uv` (`world_pos + (refr_dir + v) * refr_dist`), 3-channel RGB chromatic dispersion, 5-tap roughness-scaled frosted-glass blur, Beer-Lambert volume absorption, and single-tonemap linear display compositing without double-tonemapping.
  - Added live Metal GPU regression test `headless_metal_viewport_refracts_opaque_backdrop_and_sorts_transparent_back_to_front` in `crates/bary-render/src/lib.rs`.

## [2.5.30] - 2026-12-28

### Added — Official 30th-Patch Release: Standalone HTML Orthographic View (`Persp/Ortho` Toggle) & MCP `camera_update` `ortho_half_height` (`v2.5.26 → v2.5.30` Milestone)
- **Standalone HTML Orthographic Projection & Live `Persp/Ortho` Toggle (`crates/bary-io/src/{web_viewer.html,web_export.rs}`, `full-io` gated — 0 B in `bary-lite`)**:
  - Added exact WebGPU `[0, 1]` `ortho(hh, asp, nr, fr, sx, sy)` projection and an interactive `btnProj` (`Persp` / `Ortho`) toolbar toggle with orthographic wheel-zoom & pan scaling across both WebGPU GGX·AgX and Canvas3D fallback paths, matching `bary-web v2.4.30` 1:1 while keeping `killer_demo_30s` HTML cleanly `< 39 KB` (`< 40 KB` budget)!
- **MCP `camera_update` `ortho_half_height` Support (`crates/bary-mcp/src/tools.rs`, `schemas/tools_full.json`, `full-tools` gated — 0 B in `bary-lite`)**:
  - Exposed optional `ortho_half_height` (`0` = perspective, `> 0` = orthographic vertical half-height in meters) on `camera_update` so AI agents can render exact CAD elevations, plans, and isometric path-traced cutaways via MCP.
- **Cumulative `v2.5.26 → v2.5.30` Official Release Highlights**:
  - **glTF 2.0 Keyframe `animations` Binary Export & HTML Lens Shift (`v2.5.26`)**: Spec-compliant `STEP`/`LINEAR`/`CUBICSPLINE` glTF animation export preserving animated target nodes alongside static `EXT_mesh_gpu_instancing` compaction, plus off-axis `shiftX`/`shiftY` in standalone HTML.
  - **Real-Time PBR Viewport `RectArea`/`DiskArea` Softboxes, `emissive_texture` & Binary Diet (`v2.5.27`)**: Frostbite solid-angle + Karis (2013) Representative Point area lights, zero-growth `emissive_tex` PBR sampling, and build-time deflate compression of `web_viewer.html` (`-32 KiB` in `bary`, bringing standard binary to `3.76 MiB`).
  - **Lossless Studio Area Lights Across `BarySceneIR v1`, glTF `.glb` & Standalone HTML (`v2.5.28`)**: Native `rectArea`/`diskArea` round-trip (1:1 with `bary-web 2.4.28`) + flux-conserving glTF export & recovery + zero-HashMap `bary_ir.rs`.
  - **CAD Orthographic Camera Across Viewport, GPU Path Tracer, ReSTIR DI, glTF & IR (`v2.5.29`)**: Zero-uniform-growth orthographic primary rays in `pathtrace.wgsl`, glTF `orthographic` round-trip, `BarySceneIR v1` parity with `bary-web 2.4.29`, and `~37 KB` compact HTML viewer.
  - **Interactive Orthographic HTML Toggle & MCP `ortho_half_height` (`v2.5.30`)**: Full 3-tier verified release (`bary-lite 848.96 KiB`, `bary 3.76 MiB`, `36/36` live Metal GPU tests, visual Metal path-trace verified).

## [2.5.29] - 2026-12-28

### Added — CAD / Architectural Orthographic Camera Projection Across Real-Time Viewport, GPU Compute Path Tracer, ReSTIR DI, glTF 2.0 & `BarySceneIR v1`
- **Zero-Overhead Orthographic Projection (`crates/bary-scene/src/camera.rs`, `bary-render/src/{pathtracer.rs,shaders/pathtrace.wgsl}`)**:
  - Added compact `ortho_half_height: f32` (`0.0` = perspective, `> 0.0` = orthographic) on `Camera` with `is_orthographic()` and exact `orthographic_rh` + optical lens-shift (`shift_x`/`shift_y`) projection matrices, upgrading the real-time PBR viewport and UV picking automatically.
  - Added parallel orthographic primary ray generation to BOTH `cs_pathtrace` and `cs_restir_di_initial` in `pathtrace.wgsl` (packed into free bit `0x40000` of `PtParams.counts.w` — **0 extra GPU uniform bytes**!) with sub-pixel Tent AA jitter and exact near-plane clipping.
- **glTF 2.0 & `BarySceneIR v1` Orthographic Camera Interop (`crates/bary-io/src/{gltf_io,bary_ir}.rs`)**:
  - Added symmetric glTF 2.0 `orthographic` (`xmag`/`ymag`/`znear`/`zfar`) import & export and `BarySceneIR v1` `projection: "orthographic"` + `orthoHalfHeight` round-trip — 1:1 cross-repo parity with `bary-web 2.4.29`!

## [2.5.28] - 2026-12-28

### Added — Lossless `RectArea` / `DiskArea` Studio Softboxes Across `BarySceneIR v1`, glTF 2.0 `.glb` & Standalone HTML Viewer
- **`BarySceneIR v1` Physical Area Lights (`crates/bary-io/src/bary_ir.rs`, `full-io` gated — 0 B in `bary-lite`)**:
  - Replaced the previous lossy `Spot` downgrade with native `rectArea` / `diskArea` light kinds preserving exact `size: [w, h]`, `up`, and `spreadDeg` on both export and import — 1:1 lossless cross-repo interop with `bary-web 2.4.28`!
- **glTF 2.0 `.glb` Physical Area Light Export & Recovery (`crates/bary-io/src/gltf_io.rs`, `full-io` gated)**:
  - Fixed silent dropping of `LightKind::RectArea` / `LightKind::DiskArea` on glTF export: studio softboxes now export as flux-conserving `KHR_lights_punctual` directional cones (`radiance · area · 683 lm/W`) for universal viewer compatibility, with `extras.baryAreaLight` metadata enabling lossless round-trip recovery back into `RectArea` / `DiskArea` on import.
- **Standalone HTML Studio Softbox Lighting (`crates/bary-io/src/web_viewer.html`)**:
  - Wired `rectArea` and `diskArea` IR lights into the zero-CDN `< 40 KB` WebGPU & Canvas3D viewer's local light rig with area-flux scaling and oriented spread cones so studio softbox scenes render brightly out of the box.

## [2.5.27] - 2026-12-28

### Upgraded & Optimized — Real-Time PBR Viewport `RectArea` / `DiskArea` Studio Softboxes, `emissive_texture` Parity & Build-Time HTML Template Compression
- **Real-Time PBR Viewport Physical Area Lights (`crates/bary-render/src/{types.rs,shaders/pbr.wgsl}`)**:
  - Replaced the placeholder omnidirectional point-light fallback for `LightKind::RectArea` (`kind = 3`) & `LightKind::DiskArea` (`kind = 4`) with full oriented studio softboxes matching `bary`'s GPU path tracer: emitter orthonormal `(U, V, N)` basis, strict front-side emission (zero back-bleed behind softboxes), gridded softbox `spread_deg` beam shaping, Frostbite bounded solid-angle diffuse irradiance, and Karis (2013) Representative Point specular highlights with energy-conserving roughness normalization.
- **Real-Time PBR Viewport `emissive_texture` Support (`crates/bary-render/src/{types.rs,renderer.rs,shaders/pbr.wgsl}`)**:
  - Added `emissive_tex` binding (`@group(2) @binding(5)`) and zero-growth `has_emissive_tex` uniform packing (`aniso_params.w`) so glTF 2.0 / PBR textured self-illumination (cockpit instruments, watch lume dials, neon signage) renders accurately in both PBR and Unlit real-time viewport modes.
- **Standard Binary Footprint Diet (`crates/bary-io/{build.rs,src/web_viewer.html,src/web_export.rs}`)**:
  - Raw-deflated the embedded standalone HTML/WebGPU viewer template at build time via `miniz_oxide` (`full-io` gated — `0 B` impact on `bary-lite`), cutting `~25 KiB` of static ASCII from `bary` & `bary-pro` with zero functional change.

## [2.5.26] - 2026-12-28

### Added — glTF 2.0 Keyframe `animations` Binary Export (`STEP` / `LINEAR` / `CUBICSPLINE`) & Standalone HTML Optical Lens Shift (`shiftX` / `shiftY`)
- **Spec-Compliant glTF 2.0 Keyframe `animations` Export (`crates/bary-io/src/gltf_io.rs`, `full-io` gated — 0 B in `bary-lite`)**:
  - Exported `Scene::animation` tracks (`EntityTranslation`, `EntityRotationEuler` -> hemisphere-aligned normalized `VEC4` quaternions, `EntityScale`) into standard glTF 2.0 binary `animations` (`SCALAR` timestamps with exact spec-required `min`/`max`, `STEP` / `LINEAR` / zero-tangent Hermite `CUBICSPLINE` matching `bary-scene`'s `CubicBezier` 1:1).
  - Automatically excludes animated entities from `EXT_mesh_gpu_instancing` leaf compaction so animated nodes preserve dedicated glTF target indices while remaining static siblings (`>= 4`) still batch into a single instanced draw call — interoperates 1:1 with `bary-web`'s Rust WASM `parseGLB` + `AnimationPlayer` and Blender 5.3.1!
- **Standalone HTML Optical Lens Shift (`crates/bary-io/src/web_export.rs`)**:
  - Wired `activeCam.shiftX` / `activeCam.shiftY` into both WebGPU and Canvas3D off-axis perspective projection in `< 40 KB` standalone HTML exports, matching `bary-web 2.4.26` and Blender architectural framing 1:1.

## [2.5.25] - 2026-12-28

### Added & Fixed — Official 25th-Patch Release: Standalone HTML Dispersion + Live Animation, WebGPU Depth-Texture Fix & OpenUSD `timeSamples` (`v2.5.21 → v2.5.25` Milestone)
- **Standalone HTML `KHR_materials_dispersion`, Live Keyframe Animation & Real WebGPU Depth Fix (`crates/bary-io/src/web_export.rs`, `full-io` gated — 0 B in `bary-lite`)**:
  - **Fixed real WebGPU bug**: replaced `GPUBufferUsage.RENDER_ATTACHMENT` (undefined in WebGPU!) with `GPUTextureUsage.RENDER_ATTACHMENT` on the depth-buffer creation path so standalone exported `.html` showcases initialize live WebGPU GGX·AgX cleanly in Chrome/Safari/Edge instead of falling back to Canvas2D!
  - Packed `KHR_materials_dispersion` cleanly into the upper bits of `i.cc.w` (`(dispQ << 14) | ((nodeIdx & 4095) << 2) | flags`, **0 B GPU vertex stride growth** — stays `120 B`) and wired 3-channel Fraunhofer RGB Snell refraction with TIR fallback into `BARY_WEB_PBR_WGSL` (zero extra `envDome` lookups when `dispersion == 0`), plus surfaced `dispersion` in the sidebar inspector.
  - Added live **`BarySceneIR v1` Keyframe Animation Playback** (`step` / `linear` / Hermite `cubic` + shortest-path SLERP, Play/Pause toolbar toggle, automatic world-matrix & GPU vertex buffer updates for animated scenes; zero per-frame copy overhead on static scenes), keeping standalone HTML `< 40 KB` raw!
- **Pixar OpenUSD `.usda` `timeSamples` Keyframe Animation Export & Import (`crates/bary-io/src/usd.rs`, `full-io` gated)**:
  - Exported `startTimeCode`, `endTimeCode`, `framesPerSecond`, `timeCodesPerSecond`, and per-mesh `xformOp:translate.timeSamples` / `xformOp:rotateXYZ.timeSamples` / `xformOp:scale.timeSamples` when `scene.animation.tracks` is populated, and implemented symmetric `timeSamples` import back into `Scene::animation`.
- **Cumulative `v2.5.21 → v2.5.25` Official Release Highlights**:
  - **11/11 Khronos PBR Next (`v2.5.21`)**: Real-time viewport `KHR_materials_dispersion` (zero-growth `160 B` `MaterialUniform`) & lossless `BarySceneIR v1` dispersion parity with `bary-web 2.4.21`.
  - **Automatic glTF 2.0 `EXT_mesh_gpu_instancing` Export (`v2.5.22`)**: Zero-HashMap sibling compaction into single-draw-call WebGPU instancing (1:1 interop with `bary-web 2.4.22`).
  - **ISO 10303-214 STEP AP214 Multi-Part Assembly & `SpatialGridIndex` (`v2.5.23`)**: Spec-compliant AP214 `NAUO` + `AXIS2_PLACEMENT_3D` rigid-part instancing (~8–10× smaller CAD assemblies) + compact zero-SwissTable `SpatialGridIndex` keeping stripped macOS arm64 `bary-lite` at **`848.94 KiB`** (`<= 850 KiB`).
  - **`BarySceneIR v1` Keyframe Animation Tracks (`v2.5.24`)**: Lossless bidirectional Rust ↔ TypeScript animation clip export/import (1:1 interop with `bary-web 2.4.24`).
  - **Standalone HTML Dispersion + Live Animation & OpenUSD `timeSamples` (`v2.5.25`)**: Complete offline `< 40 KB` animated 11/11 Khronos PBR WebGPU viewer + animated `.usda` exchange.

## [2.5.24] - 2026-12-28

### Added — `BarySceneIR v1` Keyframe Animation Tracks Parity (1:1 Interop with `bary-web 2.4.24`)
- **Lossless Keyframe Animation Export & Import (`crates/bary-io/src/bary_ir.rs`, `full-io` gated — 0 B in `bary-lite`)**:
  - Added `BaryAnimationClip`, `BaryAnimationChannel`, `BaryAnimationPath` (`translation` | `rotation` | `scale`), and `BaryAnimationInterpolation` (`linear` | `step` | `cubic`) to `BarySceneIR v1` (`animations?: IRAnimationClip[]`), matching `bary-web 2.4.24` 1:1.
  - Exported `Scene::animation` tracks (`EntityTranslation`, `EntityRotationEuler` -> hemisphere-aligned unit quaternions for shortest-path SLERP, `EntityScale`) with canonical channel sorting, and implemented validated bidirectional import back into `Scene::animation` (strict finite/monotonic timestamp, stride, and `nodeId` guards).

## [2.5.23] - 2026-12-28

### Upgraded — ISO 10303-214 STEP AP214 Multi-Part Assembly Hierarchy & Shared-Part Rigid Instancing
- **True AP214 Product Assembly Tree & Shared-Part Instancing (`crates/bary-io/src/step.rs`)**:
  - Upgraded multi-part `.step` exports from a single flat `FACETED_BREP_SHAPE_REPRESENTATION` to a spec-compliant ISO 10303-214 assembly hierarchy (`NEXT_ASSEMBLY_USAGE_OCCURRENCE` + `ITEM_DEFINED_TRANSFORMATION` + `CONTEXT_DEPENDENT_SHAPE_REPRESENTATION` + per-part `PRODUCT` nodes), preserving every individual named CAD part when opened in SolidWorks, FreeCAD, Fusion 360, Onshape, and OpenCASCADE.
  - Deduplicated repeated rigid (`det = +1`, orthonormal) parts sharing `(MeshId, MaterialId)` (e.g., `radial(12)` bolt circles and watch indices) into **1 shared local-space `FACETED_BREP`** placed via exact Y-up meters → Z-up millimeters `AXIS2_PLACEMENT_3D` rigid frames — reducing `.step` file size by up to **~8–10×** on bolt-pattern CAD assemblies while safely baking non-uniformly scaled/mirrored solids into dedicated part definitions.
- **Zero-SwissTable `SpatialGridIndex` Across Geometry & CAD (`crates/bary-geo/src/{mesh,primitives,boolean,half_edge}.rs`, `crates/bary-io/src/step.rs`)**:
  - Replaced `HashMap<(i64, i64, i64), usize>`, 48-byte quantized-edge `HashMap`s, and `HashMap<(u32, u32), u32>` with a compact FNV-1a open-addressing `SpatialGridIndex` (zero SipHash entropy syscalls), keeping stripped macOS arm64 `bary-lite` at **`848.95 KiB`** (`869,328 B <= 850 KiB`) and `bary` at **`3.75 MiB`**.

## [2.5.22] - 2026-12-28

### Added — Automatic glTF 2.0 `EXT_mesh_gpu_instancing` Export Compaction (1:1 Interop with `bary-web 2.4.22`)
- **Zero-HashMap Sibling GPU Instancing Export (`crates/bary-io/src/gltf_io.rs`)**:
  - Automatically detects repeated leaf sibling entities (`>= 4` instances sharing identical `(MeshId, MaterialId, winding_parity)`, such as `radial()` / `array()` CAD bolt circles, watch indices, or urban building arrays) and compacts them into a single glTF 2.0 node carrying Khronos **`EXT_mesh_gpu_instancing`** (`TRANSLATION` VEC3, `ROTATION` VEC4, `SCALE` VEC3 binary bufferViews with spec-compliant omitted `target`).
  - Pairs 1:1 with `bary-web 2.4.22` (`EXT_mesh_gpu_instancing` WASM parser) so exported `.glb` assemblies render in a single WebGPU instanced draw call while keeping `bary-lite` cleanly `<= 850.00 KiB`.

## [2.5.21] - 2026-12-28

### Added — Full 11/11 Khronos PBR Next Parity: `KHR_materials_dispersion` in Real-Time Viewport Rasterizer & `BarySceneIR v1`
- **Real-Time Viewport Chromatic Glass Dispersion (`crates/bary-render/src/{types.rs,shaders/pbr.wgsl}`)**:
  - Packed `dispersion` cleanly into `MaterialUniform::irid_params.w` (**0 B GPU struct growth** — stays `160 B`) and implemented 3-channel RGB Snell refraction with front/back `eta` switching and per-channel TIR fallback in `pbr.wgsl` (zero extra sky evaluations when `dispersion == 0`), matching `pathtrace.wgsl` and `bary-web 2.4.21` 1:1.
- **`BarySceneIR v1` `KHR_materials_dispersion` Cross-Repo Round-Trip (`crates/bary-io/src/bary_ir.rs`)**:
  - Added Khronos-spec `dispersion` (`20 / AbbeNumber`) to `BaryMaterial` (`full-io`-gated — **0 B in `bary-lite`**!) with exact bidirectional conversion `(ior - 1) * khr_disp / 40` so diamond/sapphire/crystal dispersion round-trips losslessly between `bary 2.5.21` and `bary-web 2.4.21` across BOTH `.glb` and `.bary.json`.

## [2.5.20] - 2026-12-28

### Added — Official 20th-Patch Release: Full 10/10 Khronos PBR `BarySceneIR v1` & Standalone HTML Beer-Lambert Parity (`v2.5.16 → v2.5.20` Milestone)
- **Lossless `BarySceneIR v1` `KHR_materials_volume` Round-Trip (`crates/bary-io/src/bary_ir.rs`)**:
  - Added `thicknessFactor`, `attenuationDistance`, and `attenuationColor` to `BaryMaterial` (`#[serde(rename_all = "camelCase")]`, `full-io`-gated — **0 B added to `bary-lite`**!) with lossless export/import round-trip matching `bary-web v2.4.20` 1:1 across **all 10/10 core Khronos PBR extensions** in both `.glb` and `.bary.json`.
- **Standalone HTML Beer-Lambert Colored Glass (`crates/bary-io/src/web_export.rs`)**:
  - Extended `BARY_WEB_PBR_WGSL` (`@location(7) vol: vec4f`, `120 B` vertex stride) and the Canvas3D fallback with physical Beer-Lambert volumetric glass absorption (`exp(log(attenuationColor) * min(opticalDepth / max(ndv, 0.35), 24.0))`) and surfaced volume properties in the sidebar material inspector.
- **Cumulative `v2.5.16 → v2.5.20` Release Highlights**:
  - **Standalone HTML Cinema Upgrade (`v2.5.16`)**: Real WebGPU Cook-Torrance GGX + Blender 5.3.1 25-Stop AgX Punchy + 8 local Point/Spot lights + GPU grid/wireframe + Fresnel selection highlight + DOM XSS fix (`< 40 KB` single-file HTML).
  - **3MF Core Spec 1.2.3 Resource Instancing & Exact IEC sRGB (`v2.5.17`)**: Shared `<object>` deduplication + positive-determinant mirrored `<item transform>` + exact linear-to-sRGB `displaycolor`, plus intrusive-chain zero-bucket `weld_vertices`.
  - **Viewport Rasterizer Full 10/10 Khronos PBR Parity (`v2.5.18`)**: `160 B` `MaterialUniform` adding Belcour–Barla `KHR_materials_iridescence`, Heitz/Burley `KHR_materials_anisotropy` + Filament bent-normal IBL, and Beer-Lambert volume glass (`34/34` live Metal GPU tests PASS).
  - **Zero-GPU CPU Path Tracer KHR Parity (`v2.5.19`)**: Exact Khronos dielectric `KHR_materials_ior` / `KHR_materials_specular` `F0`/`F90` + Estevez–Kulla Charlie microfiber sheen in `bary-lite` while keeping stripped macOS arm64 `bary-lite` at **`848.95 KiB`** (`<= 850 KiB`) and `bary` at **`3.74 MiB`** (`<= 3.80 MiB`).
  - **Full 10/10 Khronos `BarySceneIR v1` & HTML Beer-Lambert Parity (`v2.5.20`)**: End-to-end headless-to-browser pipeline parity with `bary-web v2.4.20`.

## [2.5.19] - 2026-12-28

### Fixed & Added — Zero-GPU CPU Path Tracer `KHR_materials_ior`, `KHR_materials_specular` & Charlie `KHR_materials_sheen` Parity
- **Physical Dielectric IOR & `KHR_materials_specular` F0/F90 (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Replaced hardcoded `F0 = 0.04` in both direct NEE (`ggx_eval`) and indirect VNDF bounce sampling with exact Khronos dielectric `F0 = min(iorF0 * specular_color, 1) * specular_factor` and `F90 = lerp(specular_factor, 1, metallic)` — bringing `bary-lite` CPU renders into 1:1 physical parity with GPU `pathtrace.wgsl` on gemstones (`ior = 1.77..2.42`), ultra-matte plaster/chalk (`specular_factor = 0` with zero wasted plastic specular rays), and tinted dielectrics.
- **Estevez–Kulla Charlie Microfiber Sheen (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Wired energy-conserving Charlie microfiber sheen (`sheen`, `sheen_tint`, `sheen_roughness`) across both direct NEE and indirect grazing GI bounces so plush velvet and cloth render with realistic grazing rims even in zero-GPU `bary-lite` (`<= 850 KiB`).
- **Zero-Growth Binary Diet (`crates/bary-io/src/gltf_io.rs`, `crates/bary-command/src/snapshot_pool.rs`)**:
  - Eliminated `BTreeSet<&str>` / `BTreeSet<EntityId>` monomorphizations in GLB export and `HashMap` bucket instantiations in the undo snapshot pool, bringing stripped macOS arm64 `bary-lite` down to **`848.95 KiB`** (`869,328 B`) and `bary` to **`3.74 MiB`** (`3,919,632 B`).

## [2.5.18] - 2026-12-28

### Added — Real-Time Viewport Rasterizer Full 10/10 Khronos PBR Parity (`Iridescence` + `Anisotropy` + `Beer-Lambert Volume Glass`)
- **Viewport Rasterizer Cinema Material Upgrade (`crates/bary-render/src/{types.rs,shaders/pbr.wgsl}`)**:
  - Expanded `MaterialUniform` cleanly to `160 B` (`10 × vec4<f32>`, matching `bary-web 2.4.18` 1:1) and wired **Belcour & Barla (2017) `KHR_materials_iridescence`** thin-film Airy interference across direct specular & studio IBL.
  - Added **Khronos/Heitz/Burley `KHR_materials_anisotropy`** (`distribution_ggx_aniso`, height-correlated Smith `visibility_ggx_aniso`, tangent-space rotation, and Filament `aniso_bent_reflect` IBL) so brushed titanium, machined steel, and spun-gold watch dials look crisp in real-time viewport preview.
  - Added **Beer-Lambert Volumetric Absorption** (`absorption_color`, `absorption_distance`) with grazing optical-depth boost on transmitted dielectric glass (`amber_whisky`, `rose_perfume`, emerald/sapphire crystal) and hardened `agx_curve_1d_scalar` table indexing (`var tbl`) — with **0 B added to `bary-lite`** (`gpu`-only).

## [2.5.17] - 2026-12-28

### Upgraded & Fixed — 3MF Core Spec 1.2.3 Shared `<object>` Resource Deduplication, `<item transform>` Instancing & Exact IEC sRGB `displaycolor`
- **Shared `<object>` Instancing & Positive-Determinant Mirrored Winding (`crates/bary-io/src/threemf.rs`)**:
  - Deduplicated repeated `(MeshId, MaterialId, mirrored)` parts into shared local-space `<object>` resources referenced via 3MF Core Spec §4.1.2 `<item objectid="..." transform="..."/>` Z-up millimeter row-vector matrices — dramatically reducing `.3mf` XML/ZIP sizes on repeated CAD bolts, columns, and multi-part assemblies with **zero HashMap bloat in `bary-lite`**.
  - Handled negatively-scaled mirrored CAD entities (`det < 0`) cleanly by emitting a winding-flipped X-mirrored `<object>` paired with a strictly positive-determinant `<item transform>` so Bambu Studio, PrusaSlicer, OrcaSlicer, and Cura never report inverted manifold normals.
- **Fixed 3MF `displaycolor` Linear-to-sRGB Encoding (`crates/bary-io/src/threemf.rs`)**:
  - Encoded Bary linear `base_color` RGB through exact IEC 61966-2-1 sRGB transfer before formatting `#RRGGBBAA` per 3MF Core Spec §5.1.1 (fixing darkened midtone slicer preview colors).

## [2.5.16] - 2026-12-28

### Upgraded & Fixed — Standalone HTML Exporter WebGPU Cinema Upgrade (`Cook-Torrance GGX` + `AgX Punchy` + Multi-Light + XSS Fix)
- **Real WebGPU Cook-Torrance GGX + Blender 5.3.1 AgX Punchy Viewport (`crates/bary-io/src/web_export.rs`)**:
  - Upgraded `export_scene_to_bary_web_html` from a flat-Lambert Canvas2D-only viewer to a real **WebGPU Cook-Torrance GGX PBR + Multi-Scatter GGX + Blender 5.3.1 25-Stop AgX Punchy + IEC 61966-2-1 sRGB** renderer (1:1 parity with `bary-web 2.4.16`) with automatic Canvas3D AgX fallback, GPU `line-list` ground grid & wireframe overlay, auto-orbit/pan controls, and zero-rebuild GPU Fresnel selection highlight.
  - Added **multi-light shading** (directional key + up to 8 local `point`/`spot` lights with Khronos smooth inverse-square distance attenuation & spot cone falloff) and full standalone Khronos material support (`unlit`, `clearcoat`, Charlie `sheen`, `specularFactor`, `ior`, Snell `transmission` alpha-blended pass, `alphaMode: 'mask'`, `doubleSided`).
  - **Fixed DOM XSS & Tone-Mapping Bugs**: replaced unsafe `d.innerHTML = ... ${n.name}` with safe `document.createTextNode(n.name)`, hardened `<script>` JSON escaping (`\u003c`/`\u003e`/`\u0026`/`\u2028`/`\u2029`), and fixed Canvas3D dumping un-tonemapped linear RGB directly to 8-bit sRGB — staying comfortably `< 40 KB` with **0 B added to `bary-lite`** (`full-io` gated) and live Naga WGSL compilation verification.

## [2.5.15] - 2026-12-28

### Added — Official 15th-Patch Release: Standard glTF 2.0 `cameras` Bidirectional Interop + Cumulative `v2.5.11 → v2.5.15` Milestone
- **Standard glTF 2.0 `cameras` Export & Import (`crates/bary-io/src/gltf_io.rs`)**:
  - `export_glb_bytes` now emits standard glTF 2.0 `"cameras"` (`perspective` `yfov`/`znear`/`zfar`) and a right-handed Y-up `-Z`-forward camera node, and `import_gltf_bytes` restores the camera framing (`name`, `position`, look direction, `up`, `fov_y_deg`, `near`, `far`) losslessly when exchanging `.glb` assets with Blender, Three.js, and `bary-web`.
- **Cumulative `v2.5.11 → v2.5.15` Official Release Highlights** (multi-platform prebuilt binaries for macOS arm64, Linux x86_64, Windows x86_64 + Homebrew & Scoop):
  - **Complete `KHR_materials_sheen` `sheen_roughness` Pipeline + 0 B GPU Bit-Packing (`v2.5.11`)**: dedicated `sheen_roughness` across `PbrMaterial`, glTF `sheenRoughnessFactor`, `BarySceneIR v1`, Wavefront `.mtl` `Psr`, and GPU `alpha_meta[1]`.
  - **Full Pixar OpenUSD `.usda` `UsdLux` Aim/ShapingAPI, `Camera` & `UsdPreviewSurface` Parity (`v2.5.12`)**: fixed missing `xformOp:rotateXYZ` on directional/rect/disk/spot lights, added `ShapingAPI` cones + Pass-3 light import + Pass-4 `Camera` round-trip + clearcoat/`opacityThreshold`/`doubleSided`.
  - **Direct-Lighting & ReSTIR DI `KHR_materials_iridescence` Fix + Full 7-KHR `BarySceneIR v1` Parity (`v2.5.13`)**: fixed Belcour–Barla Airy thin-film interference missing from direct NEE/RIS/Sky-NEE & ReSTIR DI.
  - **Real-Time Viewport Rasterizer Cinema Parity (`v2.5.14`)**: uniform-control-flow **PCSS Soft Shadows**, **Blender 5.3.1 25-Stop AgX Punchy + IEC sRGB**, Multi-Scatter GGX, `KHR_materials_unlit`, `AlphaMode::Mask`, Charlie sheen & `KHR_materials_specular`.
  - **Footprint Discipline**: Stripped `bary-lite <= 850 KiB`, `bary = 3.72 MiB` (`<= 3.80 MiB`), **161/161 workspace tests PASS, 0 Clippy warnings**.

## [2.5.14] - 2026-12-28

### Added & Fixed — Real-Time Viewport Rasterizer Cinema Parity: Uniform-Control-Flow PCSS, Blender 5.3.1 AgX Punchy & Full KHR PBR
- **Uniform-Control-Flow Contact-Hardening PCSS (`crates/bary-render/src/shaders/pbr.wgsl`)**:
  - Replaced legacy `sample_shadow_pcf` (which called `textureSampleCompare` after a non-uniform early return) with a strict uniform-control-flow **Fernando (2005) PCSS** kernel (8-tap IGN Vogel blocker search + orthographic contact-hardening penumbra + 12-tap Vogel Disk PCF).
- **Blender 5.3.1 25-Stop AgX Punchy + IEC 61966-2-1 sRGB (`crates/bary-render/src/shaders/pbr.wgsl`)**:
  - Upgraded viewport tone mapping from legacy ACES + `pow(1/2.2)` to exact 25-stop AgX Punchy + IEC sRGB matching `postprocess.wgsl` and `bary-web` 1:1.
- **Full Viewport KHR PBR Parity (`crates/bary-render/src/{types.rs,shaders/pbr.wgsl}`)**:
  - Expanded `MaterialUniform` (`112 B`, 16-byte aligned) and wired `KHR_materials_unlit`, `AlphaMode::Mask` cutout discard, `normal_scale`, `KHR_materials_specular` (`F0`/`F90`), `KHR_materials_sheen` (Charlie microfiber), clearcoat base attenuation, and Turquin Multi-Scattering GGX energy compensation — with **0 B added to `bary-lite`**.

## [2.5.13] - 2026-12-28

### Fixed & Added — Direct-Lighting & ReSTIR DI `KHR_materials_iridescence` Fix + `BarySceneIR v1` Full 7-KHR Material Parity
- **Fixed Missing Thin-Film Iridescence on Direct Lighting & ReSTIR DI (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - Previously `eval_iridescence` (Belcour & Barla 2017 Airy thin-film interference) was evaluated only on indirect specular bounces and glass Fresnel — completely missing from `eval_principled_bsdf` (direct analytic NEE, multi-light RIS, Sky-CDF NEE, and glass reflection splits) AND omitted from `restir_skip_material` (causing ReSTIR DI to strip iridescence on primary hits in multi-light scenes).
  - Wired exact `vdoth` thin-film interference directly into `eval_principled_bsdf` with energy-conserving diffuse attenuation and routed iridescent materials cleanly through inline RIS via `restir_skip_material`.
  - Added GPU test `iridescence_shifts_direct_specular_hue_under_analytic_light_and_restir` verifying chromatic thin-film highlights under both 1-light NEE and 4-light ReSTIR DI.
- **Cross-Repo `BarySceneIR v1` Full 7-KHR Parity (`crates/bary-io/src/bary_ir.rs`)**:
  - Added optional backward-compatible `specularFactor`, `specularColor`, `iridescence`, `iridescenceIor`, and `iridescenceThickness` fields to `BaryMaterial` (**0 B added to `bary-lite`**).

## [2.5.12] - 2026-12-28

### Added & Fixed — Full Pixar OpenUSD (`.usda`) `UsdLux` Aim/ShapingAPI, `Camera`, and `UsdPreviewSurface` Clearcoat/AlphaMask/DoubleSided Parity
- **Fixed `UsdLux` Light Orientation & Added Bidirectional Light Import (`crates/bary-io/src/usd.rs`)**:
  - Fixed a real OpenUSD export bug where `DistantLight`, `RectLight`, `DiskLight`, and `Spot` lights emitted `xformOp:translate` without `xformOp:rotateXYZ` or `xformOpOrder` (leaving every exported light aimed along world `-Z` in Blender, Houdini, Maya, and Omniverse), omitted area `inputs:width`/`inputs:height`/`inputs:radius`, omitted `ShapingAPI` spotlight cones, and exported disabled lights.
  - Added full Pass-3 `UsdLux` import reconstructing `DistantLight`, `SphereLight`, `Spot` (`ShapingAPI` `cone:angle`/`cone:softness`), `RectLight`, and `DiskLight` with exact world aim directions and physical dimensions.
- **Added OpenUSD `Camera` Bidirectional Export & Import (`crates/bary-io/src/usd.rs`)**:
  - Exports and imports `def Camera` with full look-at transform, 35mm full-frame aperture (`36×24 mm`), exact `focalLength ↔ fov_y_deg` conversion, and `clippingRange`.
- **Extended `UsdPreviewSurface` PBR Parity (`crates/bary-io/src/usd.rs`)**:
  - Added bidirectional support for `inputs:clearcoat`, `inputs:clearcoatRoughness`, `inputs:opacityThreshold` (`AlphaMode::Mask`), and mesh `uniform bool doubleSided` — with **0 B added to `bary-lite`** (`full-io` gated).

## [2.5.11] - 2026-12-28

### Added & Fixed — Complete `KHR_materials_sheen` `sheen_roughness` Pipeline + Zero-Overhead GPU Packing
- **Material Model (`crates/bary-scene/src/material.rs`)**:
  - Added dedicated `PbrMaterial::sheen_roughness: f32` (default `0.5`, matching Blender 5.3.1 Principled BSDF v2; tuned `0.30` for plush `velvet` and `0.75` for matte `linen_fabric` presets).
- **glTF 2.0 / `BarySceneIR v1` / Wavefront `.mtl` Interoperability (`crates/bary-io`)**:
  - Fixed `crates/bary-io/src/gltf_io.rs` which previously ignored `KHR_materials_sheen.sheenRoughnessFactor` on import and omitted it on export (causing glTF viewers to default sheen roughness to `0.0`). Both import (Khronos spec default `0.0` when extension object omits it) and export now round-trip `sheenRoughnessFactor` losslessly.
  - Wired exact `sheen_roughness` in `BarySceneIR v1` (`bary_ir.rs`, replacing the previous `roughness` approximation) and Wavefront PBR `.mtl` (`obj.rs`, `Psr`).
- **GPU Path Tracer (`crates/bary-render/src/{pathtracer.rs,shaders/pathtrace.wgsl}`)**:
  - Packed `sheen_roughness` into unused bits `8..15` of `GpuPtMaterial::alpha_meta[1]` (**0 B GPU struct growth**), hashed it in `compute_scene_fingerprint`, and replaced surface-roughness fallback in `charlie_sheen_alpha` with exact Khronos quadratic mapping (`clamp(sheen_rough, 0.12, 1.0)^2`) across direct RIS, Sky NEE, specular attenuation, and indirect GI bounces.

## [2.5.10] - 2026-12-27

### Added — Official 10th-Patch Release: Full KHR PBR `BarySceneIR v1` Parity + Cumulative `v2.5.1 → v2.5.10` Milestone
- **Cross-Repo `BarySceneIR v1` Full KHR PBR Parity (`crates/bary-io/src/bary_ir.rs`)**:
  - Extended canonical `BaryMaterial` (`bary.scene.v1`, 100% backward-compatible with `skip_serializing_if`) to round-trip `unlit` (`KHR_materials_unlit`), `sheen` / `sheenColor` / `sheenRoughness` (`KHR_materials_sheen`, with automatic Khronos `sheenColorFactor` ↔ `sheen + sheen_tint` bidirectional mapping for `bary-web v2.4.10`), and `anisotropy` / `anisotropyRotation` (`KHR_materials_anisotropy`) with **0 B added to `bary-lite`** (`849.03 KiB`).
- **Cumulative `v2.5.1 → v2.5.10` Release Highlights** (multi-platform binaries for macOS arm64, Linux x86_64, Windows x86_64 + Homebrew & Scoop):
  - **5-Octave Resolution-Independent Cinema Bloom Pyramid** + continuous 24-tap anamorphic streaks (`v2.5.2`)
  - **Energy-Conserving Soft-Knee Multi-Bounce Diffuse GI** (`+4.20 dB` vs Blender 5.3.1 Cycles, `v2.5.3`)
  - **Native Physical Light Units (`Watts` / `Candela` / `Lux`, CIE `683 lm/W`)** aligned 1:1 with Blender Cycles & glTF `KHR_lights_punctual` (`v2.5.4`)
  - **Full ReSTIR DI KHR Material Parity + Complete Scene Fingerprinting** (`v2.5.5`)
  - **ISO 10303-214 STEP AP214 Valid `FACE`, `-44.5%` Coplanar Quad Merging & PBR `COLOUR_RGB` Export** (`v2.5.6`)
  - **Full `KHR_materials_unlit` across GPU PT, CPU PT, CPU Preview, glTF & DSL + `macos-15` CI** (`v2.5.7`)
  - **Full Wavefront `.obj` + PBR `.mtl` Bidirectional Interop & Multi-Material `usemtl` Splitting** (`v2.5.8`)
  - **Physical Estevez–Kulla Charlie Microfiber Sheen (Direct + Indirect GI) & CPU Multi-Scatter GGX** (`v2.5.9`)
  - **Zero-Bloat Footprint Discipline**: Stripped `bary-lite` shrunk to **`849.03 KiB`** (`<= 850 KiB`), `bary` **`3.71 MiB`** (`<= 3.80 MiB`), **156/156 tests PASS, 0 Clippy warnings**.

## [2.5.9] - 2026-12-27

### Added & Fixed — Physical Charlie Microfiber Sheen (`KHR_materials_sheen` Direct + Indirect GI) & CPU Multi-Scatter GGX Energy Compensation
- **GPU Path Tracer (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - Replaced the ad-hoc non-energy-conserving sheen term with the physically based **Estevez & Kulla (SIGGRAPH 2017) Charlie Microfiber NDF + Neubelt–Pettineo visibility** (`eval_charlie_sheen`) and directional-albedo energy conservation (`sheen_base_scale = 1 - sheen * max3(tint) * E_sheen`), matching Blender 5.3.1 Principled BSDF v2 and Khronos `KHR_materials_sheen`.
  - **Fixed Missing Indirect-Bounce Sheen**: Previously, sheen was omitted from indirect cosine-hemisphere bounces (leaving velvet/cloth/fabric spheres completely flat under HDRI/sky lighting). Now both direct lighting (RIS / Sky NEE) and indirect GI bounces evaluate exact energy-conserving Charlie microfiber sheen with zero white-furnace energy gain.
- **CPU Path Tracer (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Added **Turquin / Kulla–Conty Multi-Scattering GGX Energy Compensation** (`ggx_ess_approx` + `ggx_multiscatter_comp`) to both direct NEE (`ggx_eval`) and indirect Heitz VNDF specular bounces, plus clearcoat Fresnel base attenuation — eliminating the ~35–45% rough-metal darkening on brushed gold/titanium/copper in `bary-lite` while keeping stripped `bary-lite <= 850 KiB`.
- **Tests (`crates/bary-render/src/lib.rs`, `crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Added GPU test `charlie_sheen_conserves_energy_and_creates_grazing_velvet_rim_under_sky_gi` and CPU test `cpu_multiscatter_ggx_preserves_rough_metal_energy`.

## [2.5.8] - 2026-12-27

### Added — Full Wavefront `.obj` + PBR `.mtl` Bidirectional Interoperability & Multi-Material `usemtl` Splitting
- **Wavefront `.obj` + PBR `.mtl` Exporter (`crates/bary-io/src/obj.rs`)**:
  - `export_obj` now writes a companion PBR `.mtl` material library alongside `.obj` with `mtllib` and per-entity `usemtl` bindings, serializing `Kd`, `Ka`, `Ks`, `Ns`, Blender/PBR `Pr` (roughness), `Pm` (metallic), `Pc`/`Pcr` (clearcoat), `Ps` (sheen), `aniso`/`anisor` (anisotropy), HDR `Ke` (`emissive * emissive_strength`), `Ni` (IOR), `d` (opacity), `Tf` (transmission), and `illum` with deterministic deduplicated material identifiers.
- **Wavefront `.obj` + PBR `.mtl` Importer (`crates/bary-io/src/obj.rs`)**:
  - Added `parse_mtl_str` and `import_obj_with_base_dir` parsing `mtllib`, `usemtl` (including mid-object multi-material face splitting so single-mesh multi-material OBJ exports from Blender/Sketchfab retain every material cleanly!), `Kd`, HDR `Ke` (recovering `emissive_strength > 1.0`), `Pr` (with legacy Phong `Ns` roughness fallback), `Pm`, `Pc`, `Pcr`, `Ps`, `aniso`/`anisor`, `Ni`, `d`/`Tr`, `Tf`, `illum`, plus `map_Kd`/`map_Ke`/`map_Bump`/`bump`/`norm` texture loading under `full-io`.
  - Implemented with zero `HashMap`/`HashSet` monomorphizations, plus eliminated 5 redundant SwissTable monomorphizations in `dsl.rs` (`StrMap`), `state.rs` (sorted session `Vec`), `scene.rs` (`bvh_cache`), and `gltf_io.rs` (open-addressing FNV-1a dedup), shrinking stripped `bary-lite` to **`849.03 KiB`** (`+1,104 B` headroom below 850 KiB) and `bary` to **`3.71 MiB`**.

## [2.5.7] - 2026-12-27

### Added & Fixed — Full glTF 2.0 `KHR_materials_unlit` Support (GPU/CPU Path Tracers, glTF Import/Export & DSL) + `macos-15` CI Runner Migration
- **Scene & glTF 2.0 `KHR_materials_unlit` (`crates/bary-scene/src/material.rs`, `crates/bary-io/src/gltf_io.rs`)**:
  - Added `PbrMaterial::unlit: bool` (`#[serde(default)]`) with full bidirectional Khronos `KHR_materials_unlit` glTF 2.0 import and export (`extensionsUsed` + `"KHR_materials_unlit": {}`), achieving 1:1 parity with `bary-web`.
- **GPU, CPU Path Tracer & CPU Studio Preview (`crates/bary-render/src/{pathtracer.rs,shaders/pathtrace.wgsl}`, `crates/bary-io/src/{cpu_pathtrace.rs,cpu_preview.rs}`)**:
  - Packed `KHR_materials_unlit` into bit 1 of `GpuPtMaterial.alpha_meta[1]` (zero struct size growth, preserving bit 0 for emissive CDF MIS) and hashed `m.unlit` in `compute_scene_fingerprint`.
  - Implemented shadeless constant-color evaluation (`throughput * albedo`, skipping direct lighting & ReSTIR DI) identically across all three renderers: GPU path tracer (`bary`/`bary-pro`), pure-CPU path tracer (`bary-lite`), and Zero-GPU studio preview rasterizer (`cpu_preview`).
- **Bary-Pipe DSL (`crates/bary-mcp/src/dsl.rs`)**: Added `unlit=true` keyword support in `mat(...)`.
- **Zero-HashMap Lookup & Binary Hygiene (`crates/bary-mcp/src/audit.rs`, `crates/bary-io/src/gltf_io.rs`)**: Replaced `HashMap<MeshId, CachedMeshBvh>` in `audit.rs` with sorted `Vec` binary search and dense-index glTF image/material/UV-transform `HashMap<usize, ...>` tables with O(1) `Vec` indexing, keeping stripped `bary-lite` at **`849.11 KiB`** (`<= 850 KiB`) and `bary` at **`3.69 MiB`**.
- **CI Reliability (`.github/workflows/{ci,release}.yml`)**: Migrated macOS runner label from congested `macos-latest` (`macos-26` queue timeouts) to stable Apple Silicon `macos-15`.

## [2.5.6] - 2026-12-27

### Added & Fixed — ISO 10303-214 STEP AP214 Valid `FACE` Topology, Coplanar Quad Merging & PBR `COLOUR_RGB` Material Styles
- **STEP AP214 CAD Solid Exporter (`crates/bary-io/src/step.rs`)**:
  - **Fixed ISO 10303-42 `FACETED_BREP` Schema Bug**: Replaced invalid `FACE_SURFACE('',(#bound),$,.T.)` (null `$` surface violating non-optional `face_geometry: surface` in OpenCASCADE/FreeCAD/SolidWorks) with spec-compliant `FACE('',(#bound))`.
  - **O(T) Coplanar Convex-Quad Merging**: Added a zero-HashMap half-edge index merging coplanar adjacent triangles (`n1·n2 > 0.9999`) with strictly convex union into 4-vertex `POLY_LOOP` quads, cutting STEP face count by **`50%` on boxes/prisms** and eliminating diagonal seam lines in CAD tools.
  - **ISO 10303-214 AP214 PBR Material Color Export**: Emits deduplicated `COLOUR_RGB`, `FILL_AREA_STYLE_COLOUR`, `SURFACE_STYLE_FILL_AREA`, `PRESENTATION_STYLE_ASSIGNMENT`, `STYLED_ITEM`, and `MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION` chains so multi-part colored Bary assemblies open in full PBR color inside FreeCAD, Fusion 360, SolidWorks, Rhino, and OpenCASCADE.
  - **Zero-Allocation `StepBuilder::emit_fmt`**: Eliminated per-entity `format!()` heap allocations while keeping `bary-lite` locked at **`<= 849.08 KiB`**.

## [2.5.5] - 2026-12-27

### Fixed & Optimized — ReSTIR DI Full KHR Material Fidelity, Complete GPU Cache Fingerprinting & `849 KiB` `bary-lite` Footprint Recovery
- **GPU Path Tracer & ReSTIR DI (`crates/bary-render/src/shaders/pathtrace.wgsl`, `pathtracer.rs`)**:
  - **Fixed Silent Drop of 4 glTF KHR Material Extensions under Multi-Light ReSTIR DI (`light_count > 2`)**: Previously, `cs_restir_init` and `cs_restir_spatial` hardcoded `anisotropy = 0.0`, `sheen = 0.0`, and `spec_tint = vec3(1.0)` (ignoring `KHR_materials_anisotropy`, `KHR_materials_sheen`, `KHR_materials_specular`, and non-default `KHR_materials_ior` dielectric F0 on primary direct lighting whenever a scene had `>= 3` lights!). Added a shared `restir_skip_material(mat, metallic)` predicate synchronized identically across `cs_pathtrace` and `cs_restir_init`, routing primary direct lighting on anisotropic/sheen/tinted-specular/custom-IOR/transmissive/SSS hits cleanly to exact inline per-sample Principled BSDF RIS with zero double-counting while retaining full-speed ReSTIR DI on standard surfaces.
  - **Fixed Stale GPU Material & Light Cache Bug (`compute_scene_fingerprint`)**: Extended `compute_scene_fingerprint` in `pathtracer.rs` to hash all Principled v2 / KHR material attributes (`sheen`, `sheen_tint`, `anisotropy`, `anisotropy_rotation`, `specular_factor`, `specular_color`, `subsurface*`, `absorption*`, `dispersion`, `iridescence*`, `emissive_strength`, `clearcoat_roughness`, `alpha_mode`, `alpha_cutoff`, `normal_scale`, texture IDs) and light attributes (`kind`, `unit`, `size`, `spread_deg`, cones, `visible_to_camera`), preventing stale GPU buffer reuse across edits or `scene.version` collisions. Added GPU regression test `restir_preserves_khr_anisotropy_sheen_ior_and_specular_factor`.
  - **Fast Single-Texel Inner-BVH Alpha Cutout & 16-SPP Empty-Sky Early-Exit**: Added `sample_pt_alpha_fast` in `trace_ray`, `trace_shadow_anyhit`, and `cs_restir_init` (replacing 4-tap bilinear sRGB texture fetches during inner-BVH `AlphaMode::Mask` alpha tests), and synchronized 16-SPP empty-sky adaptive early-exit across `cs_pathtrace` and `cs_restir_init` (`Eiffel` 549K tris `1,080.0 ms → 1,047.3 ms`, `-3.0%` at `77.29 dB` parity).
- **Binary Footprint Optimization (`crates/bary-io/src/svg_blueprint.rs`, `gltf_io.rs`)**:
  - Eliminated the last remaining `core::slice::sort::unstable::quicksort` (`driftsort`) monomorphization (`-2.6 KiB`) and redundant `HashMap` monomorphizations (`svg_blueprint.rs` bore/edge tables, `gltf_io.rs` texture/material/mesh/exportability caches) in favor of compact shared in-place heapsort and sorted `Vec`/`BTreeSet` lookups.
  - **Restored `bary-lite` stripped binary from `865.25 KiB` back down to `849.08 KiB` (`869,456 B`, `-16.17 KiB`, 48 Mach-O `__TEXT` pages)** and **`bary` from `3.71 MiB` to `3.69 MiB` (`3,869,792 B`)** with 100% feature parity (including `v2.5.4` native Watts/Candela/Lux physical light units!).

## [2.5.4] - 2026-12-27

### Added — Native Physical Light Units (`Watts` / `Candela` / `Lux`) Aligned 1:1 with Blender Cycles & glTF `KHR_lights_punctual` (P0-3)
- **Scene & Radiometry (`crates/bary-scene/src/light.rs`)**:
  - Added `LightUnit` (`Legacy` default for 100% backward compatibility, `Watts`, `Candela`, `Lux`) and `LUMENS_PER_WATT = 683.0` (CIE 1979 standard luminous efficacy).
  - Implemented `Light::effective_radiometric_intensity()` converting physical Watts (`Area: P/(π·A)`, `Point/Spot: P/(4π)`, `Directional: P` W/m²) and glTF Candela/Lux (`cd / 683`, `lx / 683`) directly to exact path-tracer radiance/intensity/irradiance, plus `Light::to_khr_punctual_intensity()` for lossless Khronos glTF 2.0 light export.
- **Renderers, glTF I/O, Scene IR, DSL & MCP**:
  - Wired `effective_radiometric_intensity()` through GPU path tracer (`pathtracer.rs`), rasterizer (`types.rs`), and CPU path tracer (`cpu_pathtrace.rs`).
  - Updated glTF 2.0 `KHR_lights_punctual` import (`gltf_io.rs`) to tag imported Directional lights as `LightUnit::Lux` and Point/Spot lights as `LightUnit::Candela`, eliminating manual multiplier hacks when importing Blender-exported `.glb` scenes!
  - Extended Bary-Pipe `light(...)` (`dsl.rs`) with `watts=`, `candela=`, `lux=`, `unit=`, and `kind="point"|"spot"|"sun"|"rect"|"disk"`, plus optional `unit` in MCP `light_create` / `cinema_create_area_light` and `BarySceneIR`.
  - **Verified Live Zero-Tuning 1:1 Radiometric A/B vs Blender 5.3.1 Cycles**:
    - Direct Watts (`800 W` RectArea + `180 W` Point + `300 W` Spot, zero multipliers): **`0.98%` luminance diff | `31.63 dB` PSNR**.
    - Blender 5.3.1 exported `.glb` (`KHR_lights_punctual`: `220 W` Point + `300 W` Spot + `1.5 W/m²` Sun, zero-tuning drag-and-drop import): **`0.70%` luminance diff | `34.27 dB` PSNR**.

## [2.5.3] - 2026-12-27

### Improved — Multi-Bounce Diffuse GI Energy Conservation & Soft-Knee Firefly Compression (P0-2)
- **GPU Path Tracer (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - **Energy-Conserving Rational Soft-Knee Firefly Compressor**: Replaced the hard `INDIRECT_FIREFLY_CLAMP = 24.0` luminance wall and `64.0` per-sample radiance cap with a strictly linear-below-knee rational soft-knee roll-off (`knee = 32.0` indirect → `96.0` asymptotic ceiling; `knee = 96.0` sample → `288.0` ceiling; matching channel-symmetric soft-knee for spectral dispersion glass). Preserves full luminous multi-bounce indirect lighting while smoothly taming extreme caustic spikes.
  - **Deep Diffuse & Glossy Bounce Budget**: Raised `max_diffuse_bounces` and `max_glossy_bounces` from hard-capped `min(max_bounces, 4u)` to `min(max_bounces, 8u)`, relying on unbiased Russian Roulette (`opaque_bounces >= 3u`) to terminate dark paths while letting bright enclosed plaster/steel architecture carry full 5–8 bounce GI.
  - **Unbiased Russian Roulette & Dielectric Energy Balance**: Raised Russian Roulette throughput ceiling (`5.0 → 12.0` non-spectral, `14.0 → 20.0` spectral), lowered matte dielectric specular sampling floor (`0.12 → 0.04` in both `eval_principled_bsdf` and BSDF sampling for lower diffuse GI variance), added GGX directional albedo `E_ss` dielectric diffuse energy recovery, and increased diffuse-bounce Proxy RIS candidates (`3/1 → 4/2`).
  - **Verified Apple M5 A/B vs Blender 5.3.1 Cycles (256 SPP Unclamped 8-Bounce Enclosed GI Bay)**:
    - Pure multi-bounce `LeftGI` luminance ratio vs Cycles: **`78.3% → 95.9%`** (`+17.6 pp`).
    - Overhead truss `UpperGI` ratio vs Cycles: **`83.8% → 96.9%`** (`+13.1 pp`).
    - Rough brushed-gold sphere under pure GI: **`72.9% → 92.1%`** (`+19.2 pp`).
    - Direct bounce wall parity: **`98.1% → 99.5%`**.
    - Full-frame PSNR vs Cycles: **`23.08 dB → 27.28 dB` (`+4.20 dB`, MSE cut `2.63×`)**; pure Left-GI zone PSNR: **`21.52 dB → 25.92 dB` (`+4.40 dB`, MSE cut `2.75×`)**.
- **CPU Path Tracer Parity (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Added matching `soft_clamp_fireflies` (`32.0` indirect / `96.0` sample), removed hard 3-bounce NEE / 4-bounce diffuse truncations to honor `max_bounces`, lowered matte `spec_p` floor (`0.12 → 0.04`), and kept `bary-lite` locked under **`850 KiB`**.

## [2.5.2] - 2026-12-27

### Improved — Resolution-Independent 5-Octave Cinema Fog-Glow Pyramid & Continuous Anamorphic Streaks (P0-1)
- **5-Octave Mipmap Bloom Pyramid (`crates/bary-render/src/shaders/postprocess.wgsl`, `pathtracer.rs`)**:
  - Replaced single-level fixed `±22 px` separable Gaussian blur (which collapsed to half screen-width at 4K) with a **Jimenez 13-tap Karis-weighted anti-firefly Downsample + 9-tap 3×3 Tent Upsample 5-octave pyramid (`1/2 → 1/32`)** with automatic high-DPI anti-aliased pre-octaves (`4K` → 6 mips, `8K` → 7 mips solving on the exact same `960×540 → 60×34` normalized grid as 1080p!).
  - Replaced sparse 6-tap horizontal streak sampling (which caused discrete circular ghost beads on small bright lights at 4K) with a **continuous 24-tap resolution-scaled exponential anamorphic flare**.
  - Eliminated full-resolution `bloom_b` ping-pong buffer (**saving `88 MiB` VRAM at 4K** while accelerating post-processing!).
  - **Verified Apple M5 A/B Metrics (1080p vs 4K HDR Beacon)**:
    - Vertical Fog-Glow extent (`>=1%`): `v2.5.1` collapsed `5.37%H (1080p) → 4.40%H (4K)` → **`v2.5.2` expanded & locked at `11.11%H (1080p)` vs `11.16%H (4K)` (`1.005×`, `0.05%` drift!)**.
    - Horizontal Anamorphic Streak (`>=5%`): `v2.5.1` shrank `5.36%W → 3.65%W` → **`v2.5.2` locked at `6.88%W (132px)` vs `6.88%W (264px)` (`1.000×` exact!)**.
    - Scene energy conservation: `mean_luminance = 0.02327 (1080p)` vs `0.02329 (4K)` (`0.07%` diff).
    - Render speed: `142.1 ms → 124.5 ms` (`1080p`) and `513.1 ms → 479.9 ms` (`4K`, **`6.5%` faster**).
    - Non-bloom regression parity: `49.39 dB` (`MSE = 0.748`); stripped binary footprints unchanged (`bary-lite` `849.08 KiB` `+0 B`, `bary` `3.69 MiB` `+16 B`).
- **CI Reliability (`.github/workflows/ci.yml`)**: Removed duplicate `tags: ["v*"]` trigger from `Bary CI` so release pushes no longer spawn competing simultaneous macOS runners against `Release Prebuilt Binaries`.

## [2.5.1] - 2026-12-27

### Added & Fixed — CPU Path Tracer Full PBR Texture + Spot Cone Parity & GPU Volumetric Dual-Domain RIS
- **CPU Path Tracer (`crates/bary-io/src/cpu_pathtrace.rs`, shared by `849 KiB` `bary-lite` & `bary --cpu`)**:
  - **Fixed `LightKind::Spot` cone bug**: Replaced omnidirectional point fallback with dedicated physical spotlight cone evaluation (`cos_inner`/`cos_outer` Hermite smoothstep + solid-angle power weighting matching GPU `pathtrace.wgsl`).
  - **Added zero-copy bilinear UV texture sampling & vertex colors**: Samples `albedo_texture`, `metallic_roughness_texture` (glTF `G=roughness, B=metallic`), `emissive_texture`, tangent-space `normal_texture` (`normal_scale`), interpolated vertex colors (`COLOR_0`), and per-material `clearcoat_roughness`.
  - **Verified A/B gain**: On Track C Khronos Chronograph Watch (`106,491` tris, 4K dial textures), CPU vs GPU PSNR jumped **`+6.08 dB`** (`11.16 dB -> 17.24 dB`, MSE cut **`4.05×`**) while render time improved (`5,480 ms -> 5,298 ms`) and stripped `bary-lite` stayed at **`849.08 KiB`** (`869,456 B`, only `+48 B` vs `v2.5.0`!).
- **CPU Studio Preview (`crates/bary-io/src/cpu_preview.rs`)**: Deduplicated tonemapper and sRGB encoder to share exact Blender 5.3.1 AgX Punchy display transform with `cpu_pathtrace.rs`.
- **GPU Path Tracer & Postprocess (`crates/bary-render/src/shaders/{pathtrace,postprocess}.wgsl`)**:
  - **Unbiased Dual-Domain Kulla-Fajardo Equi-Angular Volumetric Light RIS**: Splits analytic lights (`kind < 5`) and emissive mesh triangles (`kind == 5`) into dedicated non-overlapping RIS domains so floodlight/headlight volumetric beams are never starved by dense emissive meshes.
  - **3D Ridged-Multifractal `LunarRegolith`**: Full 3D `(gx, gy, gz)` relief gradients for steep crater walls & ridges.
  - **ReSTIR DI & Optical Anamorphic Streak Glare**: Upgraded ReSTIR initial candidates `M = 12 -> 16` (`120.0` firefly ceiling) and added optical horizontal anamorphic streaks strictly on blazing HDR bloom peaks (`> 1.65`) when bloom is enabled (`52.38 dB` zero-regression parity on non-bloom scenes).

## [2.5.0] - 2026-12-27

### Added — Enterprise 4K UHD & 20-Second 6-Shot Cinema Trilogy + Official GitHub Pages Showcase
- **3-Track Enterprise 4K Showcase (`docs/SHOWCASE_4K_ENTERPRISE.md`, `docs/assets/enterprise_4k/`)**:
  - **Track A · World Landmark** (*Paris Eiffel Tower, 549,159 tris, CC-BY-4.0*): Native 4K (`3840×2160 @ 96 SPP`) `32.04–33.47 dB` / `0.9821–0.9848 wSSIM`, `15.3×` faster GLB import (`84.3 ms` vs `1,291.5 ms`), and **20.0s 6-shot `3840×1080` cinema film `1.30×` faster** than Blender 5.3.1 Cycles (peak `2.44×`).
  - **Track B · Enterprise Urban Planning** (*Lower Manhattan & Brooklyn Bridge, 974,433 tris, real live OpenStreetMap `ODbL` GIS: 3,605 3D buildings/parts, 1,880 roads, 40 piers*): `22.7×` faster GLB import (`79.5 ms` vs `1,804.4 ms`), dual Clay Masterplan vs PBR 4K, `849 KiB` `bary-lite` CPU `1.02 s` 1080p blueprint, and **20.0s 6-shot drone film `1.38×` faster** than Cycles (5/6 shots won, peak `2.30×`).
  - **Track C · Commercial Flagship Product & 13-Layer Exploded CAD** (*Khronos Gold & Carbon-Fiber Chronograph Watch, 106,414 tris, CC-BY-4.0*): **9/10 native 4K studio/exploded views faster (`1.22×–3.38×`)**, 13-layer exploded CAD `2.54×` faster (`30.56 dB`), and **20.0s 6-shot commercial film `2.17×` faster** than Cycles (**6/6 shots won**, peak `3.14×`).
- **Official Interactive GitHub Pages Showcase Site (`site/index.html`, `.github/workflows/pages.yml`)**: Deployed `https://bary-lab.github.io/bary/` with 3-track 20s cinema viewers, interactive Clay ↔ 4K PBR drag sliders, binary footprint visualizer, and 1-click install tabs (curl / PowerShell / Homebrew / Scoop / MCP).
- **CI Hardening (`.github/workflows/ci.yml`, `crates/bary-mcp/src/lib.rs`)**: Properly gated `full-tools` MCP tests for `--no-default-features` (`bary-lite`), normalized Windows OBJ DSL paths, and streamlined macOS CI to pass cleanly across all 3 platforms (Linux, macOS, Windows).

## [2.4.48] - 2026-12-27

### Added
- Bundled Apache-2.0 Intel OIDN 2.5.1 in `bary-pro` release CI, added native Windows `install.ps1`, and polished launch README.

---

## [2.4.47] - 2026-12-27

### Added & Published — 53-Plate & 10-Video Open-Source Showcase Milestone
- **Curated Open-Source Visual Showcase (`docs/SHOWCASE_50_GALLERY.md`, `docs/assets/showcase_v24/`)**:
  - Published the complete machine-verified **53-Plate & 10-Video 4-Engine Benchmark Gallery** (100% mature open-source assets: Khronos `glTF-Sample-Assets`, Poly Haven 2K CC0, Official Blender `.blend` demos & splash screens up to **8.73M tris**, `a1studmuffin/SpaceshipGenerator`, Official `Bndrwe/bob` `.pipe`, Official `wrong-nebula/sculta` CAD benchmarks, and Native `Bary-Pipe` Genus-7 PCD Blueprints).
  - Embedded all **10 animated comparison `.webp` videos (`10/10` faster than Blender 5.3.1 Cycles at `1.24×–10.49×`)** and **19 curated hero comparison `.webp` plates** directly in-repo (`51/53` plates faster than Cycles, median `4.38×`, up to `14.91×`; 26-asset Khronos+Poly Haven mean `38.45 dB` PSNR / `0.9895` SSIM).
  - Refreshed `docs/assets/v3_bary_lite_cpu_pt.png` with fresh `v2.4.46+` `849 KiB` pure-CPU renders of `100/100` watertight `showcase_chronometer.bary` (`4,562 ms`) & `cad_bracket.bary` (`755 ms`), and synchronized all READMEs, `BENCHMARK_REPORT.md`, `EVOLUTION_v0.1_to_v2.4.md`, `install.sh`, `cli.rs`, and MCP config templates to verified **`849 KiB` / `3.67 MiB` / `53 MiB`** footprints.

---

## [2.4.46] - 2026-12-27

### Fixed
- **Zero-Area Pole Sliver Elimination (`bary-geo/src/assets.rs`)**: Fixed `revolve_profile` emitting collapsed zero-area pole triangles (`r == 0`), removing `1,408` degenerate triangles on `FlutedBackdrop` plus pole slivers on `SculptedVase`, `JadeBowl`, and `PerfumeFlacon` (`144` unit tests).
- **Audit Sky/Floor False Positives & `100/100` Watertight Official Examples (`bary-mcp/src/audit.rs`, `examples/`)**: Skipped `camera_near_clip` false positives on thin ground planes below the camera, recognized `StudioSoftboxDome`/`NishitaPhysical` (`ambient >= 0.15`) as primary lighting, and fixed genuine bolt/bore geometry in `examples/cad_bracket.bary` & floor/backdrop tags in `examples/showcase_chronometer.bary` — both score `100 / 100` (`passed: true`, `watertight: true`). New all-time record binary low: **`bary-lite` `869,424 B` (`849.05 KiB`, 48 Mach-O pages)**, **`bary` `3,853,232 B` (`3.67 MiB`)**.

---

## [2.4.45] - 2026-12-27

### Improved
- **Binary Size Diet Part 5 (`bary-lite` Sub-850 KiB / 48 Pages, `bary` `3.67 MiB`, Zero Feature Cuts)**: Replaced `BTreeMap::from_iter` DriftSort/QuickSort & 5 `BarySceneIR::sort_deterministically` sort monomorphizations with a compact shared heapsort, factored shared helpers across `audit.rs`, `tools.rs`, `svg_blueprint.rs`, `gltf_io.rs`, `cli.rs`, and `dsl.rs`, and gated unreachable lite-only arms. Shrank `bary-lite` by **`-16.3 KiB`** (`865.3 → 849.06 KiB`) and `bary` by **`-32.5 KiB`** (`3.70 → 3.67 MiB`).

---

## [2.4.44] - 2026-12-27

### Improved
- **Deep SAH TLAS (`depth 11 → 15`, `stack 32 → 36`) & Instance-Silhouette Adaptive Sampling (`pathtracer.rs`, `pathtrace.wgsl`)**: Kept full 16-bin + exact object-sweep SAH active to single-instance leaves on `1,000–2,000+` instance scenes and replaced shading-normal coherence with exact `same_inst` + geometric-normal + dark-converged guards. **`32_blender_lone_monk` `13.76 → 11.66 s` (`1.18×`)**, **`31_blender_splash_33` (8.73M tris) `22.14 → 20.75 s` (`1.12×` faster than Cycles!)**, **`33_blender_classroom` `7.93 → 7.77 s` (`1.13×` faster than Cycles!)**.

---

## [2.4.43] - 2026-12-27

### Added & Fixed
- **Physical Camera Near-Plane Clipping (`near`/`far`) & Architectural Lens Shift (`shift_x`/`shift_y`)**: Wired across `Camera`, off-axis `proj_matrix`, `PtParams::cam_clip`, `cs_pathtrace`/`cs_restir_init`, `cpu_pathtrace.rs`, `bary_ir.rs`, `UpdateCamera`, MCP `camera_update`/`pathtrace_render`, and `Bary-Pipe` `cam(...)`; lowered default `near` `0.05 → 0.005` for macro scenes. Fixed **`32_blender_lone_monk`** from 100% rear-wall occlusion to subpixel-aligned Blender Cycles parity (`near=1.12, shift_y=0.071`).

---

## [2.4.42] - 2026-12-27

### Fixed
- **CLI Ergonomics & `5.6 MB` JSON Stdout Blowup (`bary-mcp/src/cli.rs`, `dsl.rs`)**: Added `--help` & `-p`/`--project` flags on `render`/`export`, fixed `bary.json` echoing megabytes of embedded base64/mesh payloads to stdout, and aligned CLI metadata.

---

## [2.4.41] - 2026-12-27

### Improved
- **CPU Path Tracer Upgrade (`bary-io/src/cpu_pathtrace.rs`)**: Added Area-Light MIS, deterministic glass Fresnel splitting, QMC light stratification, and adaptive sky/matte sampling inside `865.3 KiB` `bary-lite` (`2×–10×` faster pure-CPU renders beating `bob` GPU on all 8 official `.pipe` scenes).

---

## [2.4.40] - 2026-12-27

### Improved
- **Single-Pass Any-Hit Transparent Shadows, Depth-Budget Balanced BVH & Stratified Sky-CDF MIS (`bary-geo/src/bvh.rs`, `pathtrace.wgsl`)**: Replaced 4-restart shadow loops with single-pass any-hit transparent shadow traversal (preserving exact stateful Beer-Lambert fallback on colored volumes), added depth-budget balanced BVH splits for multi-million-triangle meshes, and stratified Sky-CDF NEE when analytic lights are present.

---

## [2.4.39] - 2026-12-27

### Improved
- **Packed Instance Opacity Bits, Thin-Pane Exit Reflection Cache & ReSTIR Adaptive Sync (`pathtracer.rs`, `pathtrace.wgsl`)**: Packed static opacity/alpha/volume-absorption flags into `GpuInstance::info.w` (zero VRAM material lookup in opaque shadow hits), cached thin parallel window exit reflections, and synchronized `cs_restir_init` with converged pixel flags.

---

## [2.4.38] - 2026-12-27

### Improved
- **Binary Size Diet Part 4 (`bary-lite` `865.4 KiB` `-32.6 KiB`, `bary` `3.69 MiB` `-97.5 KiB`)**: Deduplicated generic sort monomorphizations and `serde_json` deserializers across workspace crates with zero feature reductions.

---

## [2.4.37] - 2026-12-27

### Fixed
- **Manifold-Guarded CSG T-Junction Stitching & `10 µm` / `1e-18` Topology Audit (`bary-geo/src/csg.rs`, `audit.rs`)**: Fixed non-manifold edge flips during coplanar CSG T-junction stitching; verified watertight `genus-7` bolted flanges.

---

## [2.4.36] - 2026-12-27

### Improved
- **`1.70×` Faster Refractive Glass, Post-Glass Sky-CDF NEE & Curvature-Aware Virtual G-Buffer (`pathtrace.wgsl`)**: Replaced expensive exit-face deterministic splitting on thick curved crystals with unbiased stochastic reflection, unlocked Sky-CDF NEE on opaque surfaces seen through smooth glass, and preserved outer crystal normals in OIDN G-buffers (`DragonDispersion` `1.70×` faster + sharper scales).

---

## [2.4.35] - 2026-12-27

### Added
- **Dynamic `anim_time` on `io_import` & `Bary-Pipe` `import()`**: Zero-restart skeletal animation playback across frames (`BrainStem` 57-bone mech 48-frame video at `4.45×` Cycles speed).

---

## [2.4.34] - 2026-12-27

### Fixed
- **`SweptTube` Outward Winding/Normals & `38°` Crease Normals on STL/OBJ/`Extrude2D` (`bary-geo`, `bary-io`)**: Fixed inverted Bishop-frame tube winding and eliminated faceting/shading bleed on imported CAD meshes.

---

## [2.4.33] - 2026-12-27

### Fixed
- **CSG Triplanar UVs, Sharp `SweptTube` End Caps & Metal Preset Aliases (`bary-geo`, `bary-mcp`)**: Eliminated stretched anisotropic streaks on CSG cut faces, split hard normal seams on swept tube caps, and added ergonomic material aliases.

---

## [2.4.32] - 2026-12-27

### Fixed
- **Stale GPU BVH/Mesh Cache Collision Across `scene_clear` (`bary-scene`, `bary-render`, `bary-command`)**: Enforced monotonic `scene.version` and geometry-fingerprinted `BlasKey` so clearing and re-importing scenes in long-lived MCP sessions never renders stale GPU geometry.

---

## [2.4.31] - 2026-12-27

### Fixed
- **Multi-Primitive Imported Submesh Group Propagation (`bary-mcp/src/dsl.rs`)**: Propagated transforms and materials across ALL submeshes returned by `Bary-Pipe` `import()` rather than only the first child.

---

## [2.4.30] - 2026-12-27

### Fixed
- **Deterministic Manifold-Safe Coplanar CSG Simplification & `Vec<bool>` T-Junction Stitching (`bary-geo/src/csg.rs`)**: Eliminated hash-order non-determinism and sped up CSG T-junction stitching.

---

## [2.4.29] - 2026-12-27

### Improved
- **Binary Size Diet Part 3 — Deflate-Compressed Cached MCP Schema Catalog (`-50 KiB` `bary`, `-182 KiB` `bary-pro`)**: Compressed embedded `tools_full.json` at build time via `miniz_oxide` with `OnceLock` runtime cache and zero-alloc `is_known_tool`.

---

## [2.4.28] - 2026-12-27

### Fixed
- **OIDN `cleanAux` Contract, 96-SPP AA Albedo Refinement, Glass G-Buffer Lock & Unclipped Pre-OIDN HDR (`pathtracer.rs`, `pathtrace.wgsl`, `oidn.rs`)**: Fixed albedo/normal AA mismatch across chunks and removed premature HDR clipping before OIDN denoising.

---

## [2.4.27] - 2026-12-27

### Added
- **Deterministic 3D-Printing & DFM Manufacturing Critique (`bary-mcp/src/audit.rs`)**: Added wall-thickness, overhang, manifoldness, build-volume, and clearance checks matching & surpassing Sculta CAD critique inside `bary-lite`.

---

## [2.4.26] - 2026-12-27

### Added
- **Metrology-Grade Auto Ø Bore & Bolt-Circle PCD SVG Blueprints (`bary-io/src/svg_blueprint.rs`)**: Automatic cylindrical bore detection, center crosshairs, Ø diameter callouts, bolt-circle PCD rings, and ISO engineering title blocks.

---

## [2.4.25] - 2026-12-27

### Fixed
- **CSG T-Junction Sliver-Hole Bug (`genus-6` Watertight) & Group-Aware `array`/`radial` (`bary-geo/src/csg.rs`, `dsl.rs`)**: Stitched collinear split vertices on CSG boundaries to guarantee manifold watertight STL/STEP exports.

---

## [2.4.24] - 2026-12-27

### Added
- **Watertight Bishop-Frame `tube()`/`pipe()` Spline Sweep & Concave Beveled `extrude2d()` (`bary-geo`, `bary-mcp`)**: Added industrial CAD pipe sweeps and beveled 2D profile extrusion to `Bary-Pipe`.

---

## [2.4.23] - 2026-12-27

### Improved
- **Binary Size Diet Part 2 — Direct Typed `Bary-Pipe` Command Dispatch (`-33.4 KiB` → `bary-lite` `881.7 KiB`)**: Replaced JSON round-tripping in `dsl.rs` with direct typed `Command` construction.

---

## [2.4.22] - 2026-12-27

### Improved
- **Binary Size Diet Part 1 — Deflate-Compressed WGSL Shaders (`-80.6 KiB` `bary`), Command Label Diet & Nishita Rig Fix (`bary-render/build.rs`, `bary-command`)**: Build-time minified + raw-deflate compressed WGSL shaders and fixed Nishita environment rig handling.

---

## [2.4.21] - 2026-12-27

### Improved
- **CPU Path Tracer Optics Parity (`bary-io/src/cpu_pathtrace.rs`)**: Added Heitz GGX VNDF importance sampling, `O(log N)` `CpuTlas`, Nishita sun parity, and specular-preserving À-Trous denoiser.

---

## [2.4.20] - 2026-12-27

### Improved
- **CPU Path Tracer Engine Acceleration (`bary-geo/src/bvh.rs`, `bary-io/src/cpu_pathtrace.rs`)**: Fast `inv_dir + stack_t` BVH2, any-hit shadows, work-stealing `std::thread::scope`, and parallel denoiser (`3×–5×` faster `bary-lite` CPU renders).

---

## [2.4.19] - 2026-12-26

### Improved
- **1 GiB glTF Buffer & Metal GPU Storage Scaling (`bary-io/src/gltf_io.rs`, `bary-render/src/renderer.rs`)**: Raised buffer limits from `256 MiB / 512 MiB` to `1 GiB` (adapter-clamped), unlocking **8.73M-triangle** official Blender 3.3 Splash & **1.14M-triangle** Blender 4.0 Splash scenes.

---

## [2.4.18] - 2026-12-26

### Fixed
- **Chromatic `sss_radius` SSS, ReSTIR DI SSS Bypass, Full `material_update` & Area-Light `up` Roll (`pathtrace.wgsl`, `bary-mcp`)**: Bypassed ReSTIR DI on SSS surfaces, wired chromatic `sss_radius` attenuation & full cinema PBR fields into `material_update`, and honored explicit area-light `up` roll.

---

## [2.4.17] - 2026-12-26

### Fixed
- **glTF 2.0 §3.5 Multi-Scene Import (`bary-io/src/gltf_io.rs`)**: Imported `default_scene()` only instead of stacking all scenes in multi-scene Blender exports — **`Barcelona Pavilion` jumped `+13.15 dB` (`11.70 → 24.85 dB`, `2.47×` faster)** and unblocked `Classroom`.

---

## [2.4.16] - 2026-12-26

### Fixed
- **Stateful Beer-Lambert Interior Medium Absorption & Back-Side Random-Walk SSS Direct NEE (`pathtrace.wgsl`)**: Tracked per-ray `in_dielectric`/`medium_sigma_a` across embedded opaque geometry & shadow rays — **`MosquitoInAmber` jumped `+4.13 dB` (`34.73 → 38.86 dB`, `0.9800` SSIM, `3.54×` faster than Cycles)**.

---

## [2.4.15] - 2026-12-26

### Improved
- **Cached OIDN 2.x Buffers/Filters, Auto-Metal Priority & Persistent GPU Staging (`oidn.rs`, `pathtracer.rs`)**: Eliminated per-frame 44 MiB OIDN/staging reallocations and prioritized Metal GPU OIDN with zero-copy unified memory — **OIDN dropped `391 → 51 ms` (`7.7×` faster!)**, **`ABeautifulGame` (1.5M tris) `0.67 s` (`12.40×` faster than Cycles!)**.

---

## [2.4.14] - 2026-12-26

### Improved
- **Hot/Cold 48B SoA Triangle Buffer, Zero-Spill BVH Pop Culling, Parallel BLAS & Exact-Sweep TLAS SAH (`pathtracer.rs`, `pathtrace.wgsl`)**: Split triangle traversal geometry (48B) from cold shading attributes (48B) (`-57%` cache footprint, `-14.3%` VRAM), added zero-register pop culling & `order_key` enclosing-box ordering, and parallelized BLAS builds (`4.0×` faster cold BVH).

---

## [2.4.13] - 2026-12-26

### Fixed
- **Blender 5.x `texCoord: -1` glTF Sanitizer & Volumetric Chromatic Random-Walk SSS (`gltf_io.rs`, `pathtrace.wgsl`)**: Auto-sanitized invalid negative `texCoord` indices emitted by Blender 5.x glTF exports and upgraded SSS to chromatic Random-Walk attenuation.

---

## [2.4.12] - 2026-12-26

### Added
- **glTF 2.0 `KHR_lights_punctual` Import/Export & `EXT_mesh_gpu_instancing` Shared-BLAS Import (`bary-io/src/gltf_io.rs`)**: Full lossless roundtrip of punctual lights and shared-`MeshId` GPU instancing.

---

## [2.4.11] - 2026-12-26

### Fixed
- **Dielectric-Only `(1 - metallic)` Transmission, `KHR_materials_specular` + Kutz F82-Tint & `normalTexture.scale` (`gltf_io.rs`, `pathtrace.wgsl`)**: Stopped solid metals with `transmissionFactor=1` from turning translucent and added Kutz et al. (2021) conductor F82-Tint — **`bronze_shark` jumped `+10.22 dB` (`31.07 → 41.29 dB`, `0.9921` SSIM)** and **`Lantern_01` `+4.67 dB` (`2.1×` faster)**.

---

## [2.4.10] - 2026-12-26

### Added & Fixed
- **UV-Tangent `KHR_materials_anisotropy` Texture/Rotation & Belcour-Barla `KHR_materials_iridescence` (`gltf_io.rs`, `pathtrace.wgsl`)**: Implemented exact UV-tangent anisotropic brushing and thin-film Airy interference with zero `GpuPtMaterial` struct bloat — **`AnisotropyBarnLamp` jumped `+12.55 dB` (`28.42 → 40.97 dB`, `0.9937` SSIM, `5.83×` faster than Cycles)**.

---

## [2.4.9] - 2026-12-26

### Added
- **glTF 2.0 Skeletal Linear Blend Skinning (`JOINTS_0`/`WEIGHTS_0`/`inverseBindMatrices`) & Keyframe Animation Pose (`bary-io/src/gltf_io.rs`)**: Unlocked rigged glTF characters — **`BrainStem` jumped `+5.28 dB` (`27.51 → 32.79 dB`, `0.9822` SSIM)** and **`IridescentDish` `+6.84 dB`**.

---

## [2.4.8] - 2026-12-26

### Fixed
- **Scale-Invariant `safe_normalize`, `256×128` Area-Averaged HDRI CDF & glTF Bitangent Sign (`pathtracer.rs`, `pathtrace.wgsl`)**: Fixed sub-mm geometric normal collapse, point-sampled HDRI energy loss on sharp lights, and inverted `+V` glTF normal-map bitangents — **`BoomBox` `+12.12 dB` (`26.04 → 38.16 dB`)**, **`Lantern` `+6.95 dB` (`40.02 dB`)**, **`DamagedHelmet` `+4.28 dB` (`36.01 dB`)**, **`ABeautifulGame` `39.57 dB`**, **`WaterBottle` `43.20 dB`**.

---

## [2.4.7] - 2026-12-26

### Fixed
- **Scale-Adaptive Ray Origin Offset & Sub-Millimeter Triangle Precision (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - Replaced all 18 hardcoded `1.2–1.8 mm` (`0.0012–0.0018 m`) ray origin offsets with scale-adaptive **`offset_ray(p, n)`** (`max(max(|p|) * 1.5e-4, 2.0e-5)` — `20-micron` precision on miniature & thin-glass models while preserving full stability on 100m architectural scenes).
  - Tightened Möller–Trumbore grazing-area tolerance (`1e-8 → 1e-12`) and `t_min` (`0.00025 → 1e-5`) to prevent skipping millimeter-thin inner glass walls and grazing micro-triangles, and lowered the shader Beer-Lambert `abs_dist` floor (`0.005 → 0.0005 m`) so `1 mm` optical absorption distances (e.g. blown colored glass) render accurately.
  - **Verified on `GlassHurricaneCandleHolder.glb` (`bary-pro` vs Blender 5.3.1 Cycles, 1280×720 @ 96 SPP)**: **`PSNR 27.18 → 35.31 dB` (`+8.13 dB`!!)**, **`SSIM 0.9745 → 0.9882`**, mean luma `0.6573` vs `0.6583`, **`1.13 s` vs `6.39 s` (`5.63×` faster)**!

---

## [2.4.6] - 2026-12-26

### Fixed
- **Symmetric Entry+Exit Surface Transmission Tint with Active Volume Absorption (`pathtrace.wgsl`)**:
  - Removed the `hit.front_face && no_vol_abs` restriction on glass transmission tinting so closed transmissive solids consistently apply `sqrt(albedo)` on both entry & exit (`albedo^1.0` exact Cycles/glTF `KHR_materials_transmission` parity) AND preserve printed `baseColorTexture` decals even when `KHR_materials_volume` is simultaneously active (plus textured glass tint in `trace_shadow_transmittance`).
  - **`MosquitoInAmber.glb`** jumped **`+5.40 dB`** (`PSNR 29.33 → 34.73 dB`, `SSIM 0.9607 → 0.9689`, `3.90×` faster than Cycles); **`GlassHurricaneCandleHolder.glb`** restored its green printed `glTF` glass logo (`PSNR 26.67 → 27.18 dB`, `6.06×` faster).
- **Modern `KHR_*` `extensionsRequired` Support (`crates/bary-io/src/gltf_io.rs`)**:
  - Fixed `gltf::Gltf::from_slice` rejecting real-world Khronos/Sketchfab/Blender GLBs that list supported extensions (`KHR_texture_transform`, `KHR_materials_sheen`, `KHR_materials_volume`, etc.) inside `extensionsRequired`, while still cleanly rejecting unsupported geometry compression extensions (`KHR_draco_mesh_compression` / `EXT_meshopt_compression`) with zero binary-size growth.
  - Unlocked 100% (`15/15`) of the Khronos museum GLB suite: **`GlamVelvetSofa` `33.93 dB` (`3.79×`)**, **`SheenChair` `36.91 dB` (`5.07×`)**, **`WaterBottle` `41.10 dB` (`4.99×`)**, **`MaterialsVariantsShoe` `41.03 dB` (`4.84×`)**, **`CesiumMilkTruck` `41.05 dB` (`4.38×`)**, **`Lantern` `33.07 dB` (`6.00×`)**.

---

## [2.4.5] - 2026-12-26

### Fixed
- **4K/8K Multi-Texture Asset GPU Limit Crash Fix (`crates/bary-render/src/renderer.rs`, `pathtracer.rs`)**:
  - Real-world 4K PBR testing on Khronos `MosquitoInAmber.glb` (`184 MiB` of 4K textures) exposed a hard `wgpu` validation panic because `GpuContext` left `max_storage_buffer_binding_size` at WebGPU's `128 MiB` default and `pack_pt_textures` had no hardware budget guard.
  - Raised requested `max_storage_buffer_binding_size` & `max_buffer_size` up to `512 MiB` (clamped to `adapter.limits()`) so Apple Silicon/Vulkan/DX12 render 4K cinema assets at full native resolution, AND added automatic iterative `2×2` box-downsampling inside `pack_pt_textures` whenever total packed texels would exceed the active GPU's binding limit (zero panics on any GPU).
- **Wrap-Around Bilinear Equirectangular HDRI Filtering (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - Replaced nearest-neighbor HDRI sampling in `eval_hdri` (which caused visible pixelated blocks behind `DamagedHelmet.glb` at telephoto FOV) with seamless wrap-around bilinear interpolation (`(x0 + 1) % hw`, clamped Y, pixel-center aligned).
- **Verified Museum-Grade Khronos GLB Parity (`bary-pro` vs Blender 5.3.1 Cycles, 1280×720 @ 96 SPP)**:
  - `DamagedHelmet.glb` + `shanghai_bund_2k.hdr`: **`PSNR 31.73 dB` / `SSIM 0.9800`**, **`0.64 s` vs Cycles `4.14 s` (`6.48×` faster)**!
  - `DragonDispersion.glb` (`135k` tris, chromatic dispersion): **`PSNR 33.10 dB` / `SSIM 0.9866`**, **`1.73 s` vs Cycles `5.24 s` (`3.03×` faster)**!
  - `MosquitoInAmber.glb` (`184 MiB` 4K textures): **`PSNR 29.33 dB` / `SSIM 0.9607`**, **`1.52 s` vs Cycles `6.06 s` (`3.99×` faster)**!
  - `ABeautifulGame.glb` (`1,498,828` tris, `41 MB` chess set): **`PSNR 36.70 dB` / `SSIM 0.9868`**, **`0.95 s` vs Cycles `5.34 s` (`5.62×` faster)**!

---

## [2.4.4] - 2026-12-26

### Fixed
- **Full Khronos glTF 2.0 Optical Extensions (`KHR_materials_volume`, `KHR_materials_dispersion`, `KHR_materials_sheen` sRGB) (`crates/bary-io/src/gltf_io.rs`)**:
  - Audited 15 real-world Khronos museum-grade GLBs (`DragonDispersion`, `MosquitoInAmber`, `ABeautifulGame`, `GlamVelvetSofa`, `SheenChair`, `GlassHurricaneCandleHolder`) and implemented lossless import & export of **`KHR_materials_volume`** (`attenuationColor` linear↔sRGB + `attenuationDistance` down to `0.001 m`) and **`KHR_materials_dispersion`** (`dispersion = 20 / V_d` ↔ spectral `delta_ior = (ior - 1) * dispersion / 40`).
  - Fixed a double-gamma darkening bug in **`KHR_materials_sheen`** where linear `sheenColorFactor` was stored raw without `lin_to_srgb`, and added lossless `KHR_materials_sheen` export.
- **glTF Transmissive Glass `baseColor` Tint Fix (`pathtrace.wgsl`, `pathtracer.rs`)**:
  - Fixed a subtle interaction where `PbrMaterial::default_clay`'s default `absorption_distance = 1.0` + white `absorption_color = [1, 1, 1]` caused `mat.sheen_abs.w > 15.0` to evaluate false on all imported glTF transmissive materials, silently stripping `baseColorFactor` / `baseColorTexture` glass tinting. Now checks white/inactive volume absorption properly (`min(sheen_abs.rgb) > 0.985 || sheen_abs.w > 15.0`) and lowers `absorption_distance` floor from `0.005 → 0.001 m` for miniature amber/gemstone volumes.

---

## [2.4.3] - 2026-12-26

### Fixed
- **Exact Linear-Display AgX Outset & 14-Stop `AgX - Punchy` Parity (`postprocess.wgsl`, `bary-io/src/cpu_pathtrace.rs`)**:
  - Diagnosed a core color-science ordering bug where the AgX outset matrix (`agx_mat_inv`) was applied in gamma-encoded `Rec.1886` space BEFORE `pow(y, 2.4)` instead of linear display space, causing up to **`+0.103` chroma-leak desaturation** on saturated reds/oranges/blues and `-0.021` mid-gray error against Blender 5.3.1.
  - Re-calibrated inset, 23-knot sigmoid, linear-display outset, and `AgX - Punchy` GradingTone+CDL parameters across 656 full-gamut + HDR swatches against Blender 5.3.1 (both GPU `postprocess.wgsl` and `bary-lite` CPU `cpu_pathtrace.rs`): AgX Base RMSE plunged **`2.5×` (`0.02919 → 0.01176`)**, saturated orange `(0.6, 0.06, 0.018)` blue leak dropped **`+0.1031 → 0.0000`**, and neutral 14-stop tracking tightened to **`±0.002`**.
- **Deterministic Exit-Face Glass Fresnel Splitting (`pathtrace.wgsl`)**:
  - Extended `do_det_split` cleanly to thin-pane glass exit faces (`!gbuf_recorded && glass_passes <= 2u && !hit.front_face`) with single-layer exterior passthrough, eliminating high-frequency Fresnel reflection speckle on grazing architectural sliding doors and double-walled glass.
- **Verified Benchmarks (`bary-pro` vs Blender 5.3.1 Cycles, 1280×720 @ 96 SPP)**:
  - `Cinema Hypercar`: **`PSNR 20.23 → 20.88 dB` (`+0.65 dB`)**, **`SSIM 0.8244 → 0.8254`**, `5.62 s` (`3.02×` faster than Cycles).
  - `Villa Poolside`: **`PSNR 22.07 → 22.50 dB` (`+0.43 dB`)**, mean luma `0.3287` vs Blender `0.326`.
  - `Official BMW27`: orange car flanks eliminated from top error tiles (`mean R = 0.3129` vs GT `0.3140`); `bary` `3.82 MiB` SVGF **`SSIM 0.9375 → 0.9436`** (`5.95 s`), `bary-pro` **`PSNR 31.09 dB / SSIM 0.9771`** (`6.40 s`).

---

## [2.4.2] - 2026-12-26

### Fixed
- **Sky 2D CDF Veach MIS Double-Counting Bug (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - Fixed a subtle energy-conservation bug where `sky_nee_was_active` checked `opaque_bounces == 0u` AFTER `opaque_bounces += 1u` had already incremented on the primary vertex, causing `sky_mis = 1.0` on bounce-1 BSDF sky hits and double-counting sky lighting by ~`1.5×` on diffuse surfaces. Added explicit per-bounce `prev_sky_nee_active` tracking for exact unbiased Veach MIS parity.
- **Principled BSDF `(1 - transmission)` Direct Lighting Parity (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - Raised the direct light & Sky CDF NEE cutoff on transmissive materials from `transmission < 0.85` → `transmission < 0.995` (while keeping ReSTIR scoped to `< 0.85`), restoring physically exact Cycles Principled BSDF `(1 - T)` sunlit shading on architectural glazing (`ArchCurtainGlass 0.94`), smoked canopies (`0.86`), and pool water (`0.95`).
- **Nishita Physical Sky Lower-Hemisphere & Upper-Sky Calibration (`pathtrace.wgsl`, `pathtracer.rs`)**:
  - Fixed over-bright `cos_theta < 0` ground washout (`+0.288` error) with a crisp atmospheric horizon transition into physically calibrated earth/ocean albedo + matching Sky CDF lower-hemisphere weight (`0.04`), and calibrated upper Rayleigh/Mie multiple scattering to match Blender 5.3.1.
- **Scale-Normalized Procedural Bump & `FabricWeave` Anti-Aliasing (`pathtrace.wgsl`)**:
  - Normalized generic 3D procedural bump gradients by `1 / max(scale * 0.35, 1.0)` and refined `FabricWeave` amplitude, eliminating corrugated zebra-stripe aliasing on high-scale linen cushions (`scale = 34`) and carbon-fiber trims.
- **Verified Benchmarks (`bary-pro` vs Blender 5.3.1 Cycles, 1280×720 @ 96 SPP)**:
  - `Official BMW27` (`bary-pro` 96 SPP): **`PSNR 30.79 → 31.88 dB` (`+1.09 dB`!)**, **`SSIM 0.9716 → 0.9775`**, **`6.38 s`** (`1.20×` faster than Cycles `7.65 s`, mean luma `0.2695` vs GT `0.2663`).
  - `Official BMW27` (`bary` `3.82 MiB` SVGF 96 SPP): **`PSNR 29.06 → 29.72 dB` (`+0.66 dB`!)**, **`SSIM 0.9308 → 0.9375`**, **`5.97 s`** (`-310 ms`).
  - `Villa Poolside`: **`PSNR 19.96 → 22.07 dB` (`+2.11 dB`!)**, **`SSIM 0.7924 → 0.8282` (`+0.0358`!)**, mean luma `0.3215` (vs Blender `0.326`).
  - `Cinema Hypercar`: **`PSNR 20.17 → 20.23 dB`**, **`SSIM 0.8211 → 0.8244`** (`5.64 s`, `3.01×` faster than Cycles).

---

## [2.4.1] - 2026-12-26

### Fixed
- **M=8 Equi-Angular Volumetric Light RIS (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - Replaced single-light blind CDF sampling + destructive `8.0` clamp in `eval_volumetric_fog` (which discarded ~85% of forward-scattered neon/softbox volumetric halos in multi-light scenes) with **unbiased M=8 Kulla-Fajardo Equi-Angular Volumetric Light RIS** (zero extra shadow rays: pure-ALU reservoir selection sampling exact light-surface points first, exact midpoint height-falloff transmittance, raised `64.0` clamp, and removing premature `INDIRECT_FIREFLY_CLAMP` on primary camera-ray single-scatter fog).
  - Measured on `Cinema Hypercar` (`1280×720 @ 96 SPP`, `bary-pro` vs Blender 5.3.1 Cycles): **`PSNR 19.69 → 20.17 dB` (`+0.48 dB`)**, **`SSIM 0.8149 → 0.8211`**, worst 64×64 tile RMSE plunged **`0.2333 → 0.1820` (`-22%`)**, and render time dropped **`5.91 s → 5.57 s` (`-340 ms`, `3.05×` faster than Cycles)**.
- **ReSTIR DI Tent AA Filter Alignment (`crates/bary-render/src/shaders/pathtrace.wgsl`)**:
  - Fixed subpixel AA mismatch where `cs_restir_init` still used uniform `[0, 1]` box jitter while `cs_pathtrace` used **Tent AA (`r = 0.65 px`)**, aligning direct lighting and indirect/G-buffer subpixel footprints cleanly across thin silhouettes and spokes.

---

## [2.4.0] - 2026-12-26

### Summary — Grand Consolidation Milestone (`v2.3.1 → v2.3.10 → v2.4.0`)
Consolidates the 10-version sharpness, optical-parity, GPU-acceleration, binary-diet, and animated sci-fi showcase campaign into the official **`v2.4.0`** release, verified end-to-end across all 3 native tiers (`bary-lite` `898 KiB` · `bary` `3.82 MiB` · `bary-pro` `53.05 MiB` portable bundle).

### Added & Consolidated
- **Complete Historical Retrospective & Release Docs (`docs/EVOLUTION_v0.1_to_v2.4.md`, `docs/RELEASE_NOTES_v2.4.0.md`)**:
  - Full 18-release quantitative audit from `v0.1.0` (`18.86 MiB`, 30 tests) through `v2.4.0` (`898 KiB` / `3.82 MiB` / `53.05 MiB`, 171 zero-warning tests).
- **10-Asset Dirty GLB QA & Self-Contained Bundle Verification**:
  - Verified **`10/10 (100%)`** pass rate on the real-world dirty GLB stress suite (`10_hero_textured_studio.glb`: **`PSNR 26.57 dB`** `+1.50 dB`, **`SSIM 0.9207`**, **`2.40 s` vs Blender 5.3.1 Cycles `8.94 s` = `3.72×` faster**, `2.20×` cleaner).
  - Synchronized tier footprint copy across `install.sh`, `README.md`, `README.zh-CN.md`, `benchmarks/BENCHMARK_REPORT.md`, and CLI docstrings; verified self-contained `< 54 MiB` `./scripts/package_pro.sh` bundle and all feature-matrix Clippy targets (`--workspace`, `--no-default-features`, `--features gpu`, `--features pro`).

---

## [2.3.10] - 2026-12-26

### Improved
- **`bary-lite` (`898 KiB`) CPU Path Tracer Sharpening (`crates/bary-io/src/cpu_pathtrace.rs`)**:
  - Upgraded the pure-CPU SAH-BVH2 path tracer from uniform pixel box jitter + single-sample aux G-buffer to **Tent importance-sampled AA (`radius = 0.65 px`)** + **multi-sample normal & albedo accumulation** (`sum_nrm`, `sum_alb`), sharpening fine gear teeth, hairspring coils, and CNC chamfers with zero byte growth (`bary-lite` unchanged at `919,632 B` / `898.08 KiB`; Chronometer 32 SPP in **`6.92 s`**, CNC Bracket in **`1.72 s`**).
- **Documentation & Showcase Overhaul (`README.md`, `README.zh-CN.md`, `benchmarks/BENCHMARK_REPORT.md`)**:
  - Embedded all three animated Sci-Fi WebP showcases (`v24_cyber_fish_pro.webp`, `v24_cyber_mech_pro.webp`, `v24_hypercar_vs_blender.webp`) with transparent `bary-pro` rendering labels alongside the 3-tier `898 KiB` / `3.82 MiB` / `53.05 MiB` footprint matrix and verified `v2.3.x` parity tables.

---

## [2.3.9] - 2026-12-26

### Added
- **Sci-Fi Animated WebP Showcase #2 — Cyberpunk Recon Mecha `VALKYRIE-07` (`examples/scifi_cyber_mech.py`, `docs/assets/v24_cyber_mech_pro.webp`)**:
  - Built 100% natively through Bary Studio MCP (`100` articulated parts, `67,650` tris built in `114 ms`): pearl-ceramic & carbon-fiber exo-armor, counter-rotating dual rose-gold involute-gear gyro chest reactor, scanning crimson panoramic visor, swept dorsal wings, twin-rail plasma cannon, and dispersive sapphire hexagonal energy buckler shield inside a rain-slicked neon cyber-corridor.
  - Rendered **36 seamless loop frames (`720×405 @ 36 SPP`)** via `bary-pro` in **`21.7 s` (`0.60 s/frame`)**, encoded to **`805.0 KiB`** animated WebP.
- **Side-by-Side Animated Tracking Comparison WebP vs Blender 5.3.1 (`examples/compose_hypercar_comparison_webp.py`, `docs/assets/v24_hypercar_vs_blender.webp`)**:
  - Rendered **30 exact camera- & wheel-synced Hypercar tracking frames (`640×360 @ 32 SPP` + Intel OIDN 2.5.1)** with `bary-pro` in **`16.6 s` (`0.55 s/frame`)** and composed side-by-side (`1280×360`) against Blender 5.3.1 Cycles (`794.7 KiB` animated WebP).

---

## [2.3.8] - 2026-12-26

### Added
- **Sci-Fi Animated WebP Showcase #1 — Precision Articulated Mechanical Cyber-Fish (`examples/scifi_cyber_fish.py`, `docs/assets/v24_cyber_fish_pro.webp`)**:
  - Built 100% natively through Bary Studio MCP (`131` articulated CAD parts, `70,506` tris built in `171 ms`): 13 spline-lofted alternating aerospace-titanium & gunmetal armored vertebrae, carbon-fiber underbelly, counter-rotating rose-gold involute micro-gears, glowing bionic optical eye & gill vents, dispersive sapphire-crystal dorsal/pectoral/forked-caudal hydrofoils, and volumetric cyber-tank stage.
  - Rendered **36 seamless loop frames (`720×405 @ 36 SPP`)** with **`bary-pro`** (Apple Metal + zero-BLAS-rebuild TLAS refit + Intel OIDN 2.5.1 + Blender 5.3.1 AgX Punchy) in **`26.4 s` (`0.73 s/frame`)**, encoded as a crisp **`700.5 KiB`** looping animated WebP ready for `README.md` and GitHub Pages.

---

## [2.3.7] - 2026-12-26

### Improved
- **Binary Size Diet Round 2 (`Cargo.toml`, `bary-render/Cargo.toml`, `bary-render/build.rs`, `bary-io`, `bary-command`, `bary-mcp`)**:
  - Target-gated `wgpu` graphics backends per OS (`macos` → `metal`, `linux` → `vulkan`, `windows` → `dx12 + vulkan`), eliminating dead cross-platform shader/HAL backend code on every platform.
  - Slimmed `axum` (`default-features = false, features = ["http1", "json", "tokio"]`) and `tokio` (`default-features = false, features = ["rt-multi-thread", "macros", "net"]`), and dropped the unused `tracing` crate from `bary-mcp`.
  - Upgraded compile-time WGSL minifier (`crates/bary-render/build.rs`) to lexer-safe full operator/punctuation & line compaction (`-17,280 B` inside `__TEXT.__const`) and dropped unused `denoise.wgsl` from embedded build outputs.
  - De-monomorphized `impl AsRef<Path>` writers across `bary-io` (`import_asset`, `export_asset`, `stl`, `step`, `svg_blueprint`, `threemf`, `obj`, `gltf_io`) and `bary-command` (`save_project`, `load_project`), plus tightened `BARY_PIPE_SPEC` (~720 LLM tokens).
- **Verified Strict Size Shrinkage (macOS arm64 `release-lite`, zero features removed)**:
  - **`bary`**: `4,019,216 B → 4,002,672 B` (**`3.817 MiB`**, `-16.5 KiB` — now smaller than `v2.1.0` & `v2.2.0` despite ReSTIR DI, Sky CDF, OIDN, Walker-Vose Alias Table, Unified TLAS+BLAS & Adaptive Sampling!).
  - **`bary-pro` binary**: `4,035,872 B → 4,019,328 B` (**`-16.5 KiB`**).
  - **`bary-lite`**: **`898.08 KiB`** (`919,632 B`, `__TEXT` down to `819,088 B`).

---

## [2.3.6] - 2026-12-26

### Added & Improved
- **Zero-Extra-Buffer Variance-Guided Adaptive Sampling (`pathtrace.wgsl`, `svgf.wgsl`)**:
  - Added Blender Cycles-grade adaptive convergence detection after a mandatory `32 SPP` warmup (`48 SPP` for low-roughness specular/glass), using online per-chunk luminance variance (`rel_err < 0.011`), normal coherence (`> 0.994`), and albedo stability (`< 0.03`) stored in bit 1 of `gbuf_motion.w`.
  - Synchronized `cs_restir_spatial` final shading & shadow ray skip directly with `accum_buf.w` so converged pixels skip both multi-bounce path tracing and final ReSTIR shadow rays with exact zero-bias energy conservation, while geometric edges, wheel spokes, text, glass, and shadows receive full `100%` SPP.
- **Verified Cross-Scene Speedup & Higher SSIM (`1280×720 @ 96 SPP`, Apple M5 Metal)**:
  - **`BMW27` `bary-pro`**: **`7.00 s → 6.54 s`** (`-459 ms`, **`1.17×` faster** than Blender 5.3.1's `7.65 s`), **`SSIM 0.9716`** (`0.9724` @ 192 SPP in **`11.79 s`**, `-1.48 s`!).
  - **`BMW27` `bary` (3.83 MiB)**: **`6.50 s → 6.28 s`**, **`SSIM 0.9308`**.
  - **`Cinema Hypercar` `bary-pro`**: **`6.29 s → 5.91 s`** (**sub-6-second, `2.87×` faster** than Blender 5.3.1's `16.98 s`), **`PSNR 19.69 dB`**.
  - **`Villa Poolside` `bary-pro`**: **`10.20 s`** (**`2.19×` faster** than Blender 5.3.1's `22.36 s`), `PSNR 19.96 dB / SSIM 0.7924`.

---

## [2.3.5] - 2026-12-26

### Improved
- **Unified Single-Loop TLAS+BLAS Stack Traversal (`pathtrace.wgsl`)**:
  - Collapsed the nested TLAS/BLAS dual-stack loops (`tlas_stack[14]` + `blas_stack[24]`) into a single unified flat `while` loop with one compact `stack[32]` and unified AABB traversal block, maximizing Apple M5 Metal SIMD-32 occupancy and eliminating nested-loop warp divergence.
- **8-Bin Surface Area Heuristic (SAH) TLAS (`pathtracer.rs`)**:
  - Upgraded `build_tlas_bvh` from longest-axis midpoint split (`leaf <= 2`) to true 8-bin SAH across all 3 axes with 1-instance leaves, preventing large enclosing floors/walls from inflating small-prop TLAS leaf AABBs.
- **Verified Bit-Exact GPU Speed Surge (`1280×720 @ 96 SPP`, Apple M5 Metal)**:
  - **`Villa Poolside` `bary-pro`**: **`13.34 s → 10.18 s`** (**`1.31×` faster**, now **`2.20×` faster** than Blender 5.3.1's `22.36 s`) with identical `PSNR 19.96 dB / SSIM 0.7925`.
  - **`Cinema Hypercar` `bary-pro`**: **`8.08 s → 6.29 s`** (**`1.29×` faster**, now **`2.70×` faster** than Blender 5.3.1's `16.98 s`) with identical `PSNR 19.67 dB / SSIM 0.8151`.
  - **`BMW27` `bary-pro` / `bary`**: **`7.00 s`** / **`6.50 s`** (`13.27 s` @ 192 SPP) with identical `PSNR 30.88 dB / SSIM 0.9706`.
  - Binary sizes steady/smaller: `bary-lite` `898.08 KiB` (`919,632 B`) · `bary` `3.83 MiB` (`4,019,200 B`, -16 B) · `bary-pro` `3.83 MiB` (`4,019,344 B`).

---

## [2.3.4] - 2026-12-26

### Improved
- **O(1) Walker-Vose Alias Table Light Sampling (`pathtracer.rs`, `pathtrace.wgsl`)**:
  - Replaced O(log N) binary search in `pick_light_by_cdf` with an exact O(N)-built, **O(1) single-read Walker-Vose Alias Table** packed into existing `GpuPtLight.params` (`params.x = alias_prob`, `params.w = (alias_idx << 1) | visible_bit`) — zero extra buffers and zero extra bytes!
- **Hoisted Opaque Shadow Fast-Exit & ReSTIR Candidate Tuning (`pathtrace.wgsl`)**:
  - Hoisted per-instance material/alpha/opaque flags out of the inner BLAS triangle loop with immediate early return for opaque shadow rays, and tuned ReSTIR initial candidates `M = 16 → 12` (still `2,592` effective light evaluations/px at 96 SPP).
- **Verified Cross-Scene Speedup & Official `BMW27` Breakthrough (`1280×720 @ 96 SPP`, Apple M5 Metal)**:
  - **`BMW27` `bary-pro`**: **`7.06 s`** (`-255 ms`, faster than Blender 5.3.1's `7.65 s`), **`PSNR 30.88 dB` (+2.23 dB!)**, **`SSIM 0.9706`** (`0.9719` @ 192 SPP), `3.67×` lower HF noise!
  - **`BMW27` `bary` (3.83 MiB)**: **`6.63 s`** (`-242 ms`), **`PSNR 29.12 dB`**, **`SSIM 0.9302`**.
  - **`Hypercar` `bary-pro`**: **`8.08 s`** (`-202 ms`); **`Villa` `bary-pro`**: **`13.34 s`** (`-50 ms`).
  - Binary sizes steady: `bary-lite` `898.08 KiB` (`919,632 B`) · `bary` `3.83 MiB` (`4,019,216 B`) · `bary-pro` `3.83 MiB` (`4,019,344 B`).

---

## [2.3.3] - 2026-12-26

### Fixed & Improved
- **Silky `WetAsphalt` Micro-Surface & Puddle Mirror Parity (`pathtrace.wgsl`)**:
  - Normalized procedural asphalt bump gradient by world-space frequency (`1 / max(scale * 0.38, 1.0)`), eliminated bump inside puddles (`(1 - puddle)^2`), and lowered dry-tarmac clearcoat (`0.35 → 0.08`) to completely remove foreground dry-gravel white specular sparkles while restoring liquid-mirror puddle reflections.
- **Fresnel-Driven Energy-Conserving Clearcoat BSDF (`pathtrace.wgsl`)**:
  - Replaced constant `clearcoat * 0.28` lobe sampling probability with Fresnel-driven `clamp(clearcoat * (0.05 + 0.85 * f_cc_v), 0.02, 0.45)` and physical coat transmission attenuation `(1 - clearcoat * f_cc)` on underlying metallic/diffuse layers, cutting variance by >3× on automotive clearcoat paint and matching Blender 5.3.1 Principled BSDF.
- **Verified Cinema Hypercar Parity Leap (`1280×720 @ 96 SPP`, `bary-pro` vs Blender 5.3.1)**:
  - **`PSNR`: `17.34 dB → 19.67 dB` (`+2.33 dB`)**, **`SSIM`: `0.7447 → 0.8152` (`+0.0705`)**, **`2.44×` lower HF noise** (`0.00063` vs `0.00154`), `2.05×` faster than Blender (`8.29 s` vs `16.98 s`).
  - Binary sizes **strictly flat/shrinking**: `bary-lite` `898.08 KiB` (`919,632 B`) · `bary` `3.83 MiB` (`4,019,184 B`, -16 B) · `bary-pro` `3.83 MiB` (`4,019,328 B`, -16 B).

---

## [2.3.2] - 2026-12-26

### Fixed & Improved
- **Exact Nishita Sun Azimuth Parity vs Blender 5.3.1 (`pathtracer.rs`)**:
  - Fixed horizontal X-axis mirror sign in `NishitaPhysical` sun vector (`to_sun = (-cos(e)*cos(az), sin(e), +cos(e)*sin(az))`), aligning shadow angles, direct golden-hour glazing reflections, and interior sunlit projections 1:1 with Blender Cycles `ShaderNodeTexSky`.
- **Nishita Horizon Continuity & Capillary `WaterRipples` (`pathtrace.wgsl`)**:
  - Removed the hard `cos_theta < -0.02` horizon brightness step in `eval_nishita_sky` in favor of a smooth Rayleigh+Mie silvery-warm atmospheric horizon glow and seamless ground fade.
  - Upgraded procedural `WaterRipples` (`kind == 9`) from broad low-frequency sine waves to directional Gerstner swell + multi-octave capillary `fbm3d` micro-ripples for realistic shimmering pool reflections.
- **Verified Villa Poolside Parity Leap (`1280×720 @ 96 SPP`, `bary-pro` vs Blender 5.3.1)**:
  - **`PSNR`: `15.40 dB → 19.99 dB` (`+4.59 dB`)**, **`SSIM`: `0.6436 → 0.7936` (`+0.1500`)**, **`1.38×` lower HF noise** (`0.00141` vs `0.00195`).
  - Zero binary size growth (`bary-lite` `898.08 KiB` · `bary` `3.83 MiB` · `bary-pro` `3.83 MiB`).

---

## [2.3.1] - 2026-12-26

### Improved
- **Global Crispness & OIDN Auxiliary Precision (`pathtrace.wgsl`, `oidn.rs`, `pathtracer.rs`, `postprocess.wgsl`)**:
  - Replaced uniform box pixel jitter with **Tent importance-sampled AA filtering** (`radius = 0.65 px`) to eliminate box-filter edge softness.
  - Added multi-sample normal accumulation (`sum_nrm`) with weighted cross-chunk blending into `gbuf_normal` (previously only recorded single jittered sample `s == 0u`), producing anti-aliased auxiliary normals for both SVGF and Intel OIDN 2.5.1.
  - Switched Intel OIDN 2.5.1 beauty pass to **`cleanAux = true`** (with adaptive `OIDN_QUALITY_BALANCED` aux prefiltering at `< 24 SPP` and direct clean multi-sample AOVs at `>= 24 SPP`) plus single-submission batched 3-AOV GPU readback (`readback_three_vec4_buffers`), saving `620 ms` while visibly sharpening BMW27 wheel spokes, headlight rings, and tire lettering (`PSNR 28.65 dB`, `SSIM 0.9594`, `3.67×` lower HF noise than Blender 5.3.1).
  - Tightened bloom soft-knee (`0.50 → 0.25 × threshold`) to prevent midtone haze around chrome and headlights.
- **Zero Size Growth**: `bary-lite` **`898.08 KiB`** (`919,632 B`, unchanged), `bary` **`3.83 MiB`** (`4,019,200 B`), `bary-pro` **`3.83 MiB`** (`4,019,344 B`).

---

## [2.2.0] - 2026-12-26

### Added
- **3-Tier Native Binary Line (`bary-lite` `898 KiB` · `bary` `3.83 MiB` · `bary-pro` `53.05 MiB`)**:
  - **`bary-lite` (`898 KiB` / `919,632 B`, Sub-1MB, zero GPU)**: Slimmed below `bob` (~1.1 MB) and `sculta` (~1.2–1.7 MB) via zero-dep `miniz_oxide` PNG/3MF encoding (`crates/bary-io/src/png_enc.rs`), feature-gated `bary-geo`/`bary-command`/`bary-io`/`bary-mcp`, and direct Rust command construction in `Bary-Pipe` (`dsl.rs`). Includes a brand-new **Multi-Core SAH-BVH2 CPU Path Tracer** (`crates/bary-io/src/cpu_pathtrace.rs`: GGX Principled BSDF, glass refraction + Beer-Lambert, soft area lights, 3-pass 5×5 À-Trous denoiser, Blender 5.3.1 AgX Punchy) and **ISO-10303-21 STEP AP214** exporter (`crates/bary-io/src/step.rs`).
  - **`bary-pro` (`53.05 MiB` portable bundle, strictly `< 100 MB`)**: Added zero-Cargo-dep pure-Rust C-ABI loader (`crates/bary-render/src/oidn.rs`, `oidn` / `pro` features, `crates/bary-mcp/src/bin/bary_pro.rs`, `--oidn` / `--svgf` CLI flags) running Apache-2.0 **Intel OpenImageDenoise 2.5.1** on Linear HDR Beauty + Demodulated Albedo + World Normal AOVs before GPU Bloom & AgX resolve, plus self-contained `@loader_path` bundler [`scripts/package_pro.sh`](./scripts/package_pro.sh).
  - Updated [`install.sh`](./install.sh) to support `--tier lite|standard|pro|all`.
- **Unbiased Spatiotemporal ReSTIR DI, Equi-Angular Volumetric Fog & Sky 2D CDF MIS (`crates/bary-render/src/shaders/pathtrace.wgsl`, `pathtracer.rs`)**:
  - Added GPU ReSTIR DI (`cs_restir_init` + 2-pass GRIS pairwise MIS spatial reuse + temporal & visibility reuse) within the 16-storage-buffer WebGPU/Metal budget.
  - Added Kulla-Fajardo Equi-Angular Volumetric Fog sampling and 64×32 Equirectangular Sky/HDRI 2D CDF Importance Sampling with Veach MIS.
  - Added **Transmission Virtual G-Buffer** behind smooth glass refraction and removed glass double attenuation while upgrading deterministic primary glass reflection to a true 2nd bounce.
- **Official Blender `BMW27` Benchmark Parity (`1280×720 @ 96 SPP`, 699,578 tris, Apple M5 Metal)**:
  - `bary-pro` (`53.05 MiB`): **`6.49 s`** vs Blender 5.3.1 Cycles `7.65 s` (**`1.18×` faster**), **`SSIM 0.960`**, `PSNR 28.62 dB`, **`2.80×` lower HF noise**, and **`4.4×` faster asset import** (`152 ms` vs `670 ms`).
  - Re-verified `villa_poolside` (`12.25 s` vs `22.36 s`, `1.83×` faster, `1.64×` cleaner, zero glass speckles) and `cinema_hypercar` (`7.60 s` vs `16.98 s`, `2.23×` faster, `2.00×` cleaner).

### Changed & Fixed
- **25-Stop Blender 5.3.1 Calibrated AgX (`crates/bary-render/src/shaders/postprocess.wgsl`)**: Empirically fitted 25-stop OCIO AgX 1D LUT + `M_in`/`M_out` + AgX Log Punchy shadow toe + CDL + Rec.1886 → IEC sRGB (reducing RMSE vs Blender 5.3.1 from `0.0497` → `0.019` Base / `0.027` Punchy).
- **5×5 B3-Spline SVGF (`crates/bary-render/src/shaders/svgf.wgsl`)**: Upgraded À-Trous filter kernel from `3×3` to `5×5` B3-Spline with relaxed albedo & roughness-adaptive normal edge-stopping.
- **Khronos glTF 2.0 Color Space Conformance (`crates/bary-io/src/gltf_io.rs`)**: Fixed linear-vs-sRGB conversion for `baseColorFactor` and `emissiveFactor` on both glTF import and GLB export (+10 dB PSNR improvement on real-world glTF assets).
- **Binary Size Guard & Cross-Platform CI (`crates/bary-render/build.rs`, `Cargo.toml`, `.github/workflows/{ci,release}.yml`, `crates/bary-mcp/src/lib.rs`)**: Added compile-time WGSL comment/whitespace minifier and trimmed unused `wgpu` features (`gles`/`webgpu`), shrinking `bary` back to `3.83 MiB` (`4,019,184 B`, smaller than `v2.1.0` despite ReSTIR/Sky CDF/AgX/OIDN); fixed Windows backslash path escaping in `Bary-Pipe` test and updated CI/Release to build all 3 tiers (`bary-lite`, `bary`, `bary-pro`).

---

## [2.1.0] - 2026-12-26

### Added
- **Triangle-BVH Narrow-Phase `verify-3d` & Safe Auto-Fix (`crates/bary-geo/src/collision.rs`, `crates/bary-mcp/src/audit.rs`)**:
  - Dual-tree BVH triangle-triangle narrow-phase penetration detector (`triangles_strictly_intersect`, `point_inside_closed_mesh_bvh`, `meshes_penetrate_bvh`) eliminating hollow/concave AABB false positives (e.g., `05_concave_arch_gallery.glb` `100/100`, `0` false overlaps) while strictly catching true piercing & enclosed solids.
  - Ancestor-descendant assembly contact exemption, exact downward BVH raycast grounding over XZ overlap footprints & hollow rims (`06_pendant_lamp_room.glb` cup grounded to tabletop at `y = 0.780 m`, descendant table legs honored), and upward/parent/name pendant & ceiling fixture preservation (`Pendant_LampShade` preserved at `y = 1.92 m`).
  - Opt-in `AutofixOptions.recompute_normals` (default `false`) preserving artist/CAD custom normals unless explicitly requested.
- **Multi-Session Concurrent MCP HTTP Server (`crates/bary-mcp/src/state.rs`, `server.rs`)**:
  - Added `SessionPool` (`RwLock<HashMap<String, SharedEngine>>`) with `Mcp-Session-Id` header routing plus `GET /mcp/sessions` and `DELETE /mcp/sessions/{id}` endpoints for isolated concurrent RL/agent rollouts.
- **Binary `.barys` v3 Project Format (`crates/bary-command/src/snapshot_pool.rs`)**:
  - Magic `BARYS3\0\0`: deflate-fast JSON metadata + packed little-endian `Vertex`/`u32`/raw RGBA8 binary blobs with mesh & texture deduplication. Backward-compatible with v2 gzip and v1 JSON.
  - Cuts real 15-texture hero GLB `.barys` save time from `5,450 ms` → **`102.5 ms` (`53×` faster)**; 40× identical spheres compress `213×` smaller than plain JSON (`33.4 KB`).
- **True Two-Level TLAS/BLAS + Emissive Mesh Light CDF (`crates/bary-render/src/pathtracer.rs`, `pathtrace.wgsl`)**:
  - Per-mesh `BlasKey`-cached SAH BLAS with zero-copy `tri_buf` reuse across animation frames (`0` BLAS rebuilds on transform animation) and compact SAH TLAS over visible instances.
  - Unified Emissive Mesh Triangle Light CDF (`kind == 5`) with Veach MIS (`alpha_meta.y == 1`) illuminating dark scenes with zero analytic lights while maintaining `3.75×` warm speedup (`2.39 s` vs Blender 5.3.1 Cycles `8.94 s`, PSNR `25.07 dB`, SSIM `0.9077`) on the 15-texture Hero Studio benchmark.
- **Zero-Dependency Float32 OpenEXR (`.exr`) & NumPy (`.npy`) 6-AOV Export (`crates/bary-io/src/aov_io.rs`, `crates/bary-mcp/src/tools.rs`)**:
  - Extended `cinema_render_aov` with `format: "png" | "exr" | "npy" | "all"` outputting linear HDR `beauty_hdr`, `albedo`, `normal`, metric `depth`, `motion`, and `uint32` `entity_id` in both IEEE-754 float32 `.npy` tensors and OpenEXR 2.0 (5 single-layer `.exr` files + combined 6-pass multi-layer `aovs_float32.exr`, verified in Blender 5.3.1 C++ OpenEXR & Compositor).
- **Linux Vulkan/Lavapipe Docker & Windows x86_64 Targets (`Dockerfile`, `.github/workflows/{ci,release}.yml`)**:
  - Added multi-stage `Dockerfile` (`bary-lite` zero-GPU + `bary` Vulkan/Mesa Lavapipe/NVIDIA ICD), Linux Mesa Lavapipe GPU CI tests, and `windows-x86_64` CI + `.zip` release artifacts.

### Removed
- **Desktop workbench**: removed the `bary-app` crate (`bary-studio` binary) and the `winit`, `egui`, `egui-wgpu`, `egui-winit`, `egui_dock` dependencies. The project is now headless-first: AI authors via `bary` / `bary-lite`, humans review through the Web HTML exporter and `bary-web`.
- Release tier `bary-studio` from CI, `release.yml`, and `install.sh` (`--tier studio`); Linux windowing headers no longer installed in CI.
- `examples/02_live_workbench_director.py` and the `bary-studio-live` MCP config entry.

### Changed
- **Licensing unified to MIT OR Apache-2.0 for all crates**, including `bary-render`; added `LICENSE-APACHE`. The previous AGPLv3 / commercial dual-license wording is removed. `LICENSE-COMMERCIAL.md` now describes paid services (cloud render, web hosting, enterprise cluster, support) instead of code licensing.
- Examples `cinema_benchmarks`, `killer_demo_30s`, `rust_sdk_pathtrace` moved to `crates/bary-mcp/examples` (require the `gpu` feature).
- Workspace tests expanded to **135** full-workspace tests + **21** zero-GPU `--no-default-features` tests (0 warnings with `RUSTFLAGS="-D warnings"`). Verified `release-lite` macOS arm64 sizes: `bary-lite` **`2.24 MiB`**, `bary` **`3.83 MiB`**.

## [2.0.0] - 2026-12-26

### Added
- **3-Tier Ultra-Light Native Binaries & LTO Slimming Profiles**:
  - `bary-lite` (`2.18 MiB`, `--no-default-features --profile release-lite`): Pure-CPU zero-GPU headless CAD, `Bary-Pipe` DSL, 73 MCP tools, Binary/ASCII STL, 3MF, 4-view dimensioned SVG blueprints, GLB/OBJ/OpenUSD/HTML, and CPU Studio Rasterizer (zero `wgpu`/`naga`/`egui`/`winit`/`tokio`/`axum`).
  - `bary-mcp` (`3.74 MiB`, `--no-default-features --features gpu --profile release-lite`): Headless Metal/Vulkan/DX12 GPU Cinema Path Tracer + 73 MCP tools + `Bary-Pipe` CLI with automatic CPU fallback when no GPU is available.
  - `bary-studio` (`12.45 MiB`, `-34%` vs `18.86 MiB` in `v1.0.0`): Full native `egui_dock` Desktop 3D Workbench compiled with `lto = "fat"`, `strip = "symbols"`, `panic = "abort"`, plus `bary-studio run` CLI command.
- **`Bary-Pipe` Declarative One-Line 3D/CAD/Cinema Pipe DSL (`crates/bary-mcp/src/dsl.rs`)**:
  - Added MCP tool #73 **`bary_run`** and CLI `run` subcommand across `bary-lite`, `bary-mcp`, and `bary-studio` supporting primitives, 5 industrial CAD generators (`lathe`, `gear`, `spring`, `blade`, `fluted_wall`, `vase`, `bowl`, `cyclorama`), inline & named CSG (`| cut(...)`, `| union(...)`, `| intersect(...)`), semantic bounding-box placement (`| place(on="$target.top"|".bottom"|".center"|".front"|".back"|".left"|".right")`), `| array(...)`, `| radial(...)`, 23+ material presets + `#RRGGBB` hex colors, `env(...)`, `light(...)`, `cam(...)`, `orbit(...)`, `audit(...)`, `export(...)`, `render(...)`, and `render_video(...)`.
  - Added reproducible showcase scripts [`examples/showcase_chronometer.bary`](./examples/showcase_chronometer.bary) and [`examples/cad_bracket.bary`](./examples/cad_bracket.bary).
- **Industrial 3D Printing, CAD Blueprint & Zero-GPU Preview (`crates/bary-io/`)**:
  - Binary & ASCII **STL** importer/exporter (`stl.rs`).
  - **3MF** Core Spec 1.2.3 OPC/ZIP exporter (`threemf.rs`) with zero-dep Deflate PKZIP writer, `<basematerials>` sRGB colors, and millimeter Z-up slicer scaling.
  - Pure-CPU **4-View Dimensioned SVG CAD Blueprint** exporter (`svg_blueprint.rs`: Front, Right, Top feature linework + shaded Isometric 3D + dimensions + title block).
  - Pure-Rust **Zero-GPU CPU Studio Rasterizer** (`cpu_preview.rs`) with single-view & 2×2 quad-view rendering, smooth normals, 3-point studio lighting, and filmic tonemapping.
- **2D PBR Image Texture Pipeline, CoW Undo Pool & `$alias` Atomic Batching**:
  - Full 4-slot 2D PBR image texture sampling in WGSL Compute Path Tracer (`albedo` sRGB→linear, tangent-space `normal`, `metallic_roughness`, `emissive`) + `AlphaMode::Mask`/`Blend` cutout & transparency, with full glTF 2.0 (`.glb`/`.gltf`) and `BarySceneIR v1` round-trip.
  - Copy-on-Write (`snapshot_pool.rs`) Undo/Redo snapshot pool and cross-command `$alias` referencing (`batch_alias.rs`) inside atomic `scene_batch` transactions.
- **5 Native Industrial CAD Primitives & 3 GPU 3D Procedural Materials**:
  - Added `Lathe` (with knurling/fluting), `SplineLoft` (Catmull-Rom G2), `InvoluteGear`, `HelicalSpring`, and `FacetedBlade` in `bary-geo/src/assets.rs` and `cinema_create_asset`.
  - Added `CarbonFiber` (2×2 twill), `WaterRipples` (5-wave Gerstner/capillary), and `GenevaStripes` procedural GPU shaders.
- **Zero-Friction Distribution**:
  - Added one-line [`install.sh`](./install.sh), cross-platform release workflow [`.github/workflows/release.yml`](./.github/workflows/release.yml), upgraded [`.github/workflows/ci.yml`](./.github/workflows/ci.yml) to verify all 3 build tiers, and published [`docs/RELEASE_NOTES_v2.0.0.md`](./docs/RELEASE_NOTES_v2.0.0.md).

### Changed & Improved (8-Iteration Cinema Optics, CSG & Metal GPU Evolution)
- **Physical Optics & Color Management (`pathtrace.wgsl`, `pathtracer.rs`, `postprocess.wgsl`, `svgf.wgsl`)**:
  - Calibrated AgX Punchy and `Rec.1886 → sRGB` curve against Blender 5.3.1 OCIO; fixed dielectric reflection dispersion bug (wavelength splitting now strictly on refraction); added Kulla-Conty/Turquin multi-scatter GGX, deterministic primary glass Fresnel reflection/refraction split, dedicated `+4` transparent bounce budget, medium-aware Beer-Lambert shadow transmittance, flux-conserving area-light `spread`, 1:1 Nishita physical sky calibration, R2 QMC sampling, volumetric fog routed through 5-level SVGF À-Trous denoising with albedo edge-stopping (`w_alb`), and Salvi `1.75σ` temporal clamping.
- **Metal/Vulkan GPU Throughput & BVH2 (`bvh.rs`, `pathtracer.rs`, `pathtrace.wgsl`)**:
  - Upgraded to 12-Bin SAH BVH2 with exact leaf-cost termination, single-CommandEncoder GPU batching for all 11 post/SVGF passes, FMA register-spill-free traversal, and 48B half-bandwidth triangle fetches (`1.93×–4.42×` faster than Blender 5.3.1 Cycles on still renders and `4.81×–6.02×` faster on 60-frame videos on Apple M5 Metal).
- **CSG Engine & Asset Compression (`boolean.rs`, `assets.rs`, `bary-command`, `gltf_io.rs`, `audit.rs`)**:
  - Rewrote CSG engine with read-only BSP classification, AABB spatial isolation, T-junction boundary stitching, and ear-clipped coplanar simplification (`-49.6%` vertex count, `36%` faster).
  - Fixed anisotropic distortion in `build_beveled_box` on thin/wide panels; added transparent `flate2` gzip compression to `.barys` (`23.4×` smaller, backward-compatible); added mesh instancing + vertex dedup + `u16` indices in glTF export (`2.07×` smaller); upgraded `ai_audit_scene` with assembly & transparent shell awareness.
- **Test Coverage**: Expanded workspace test suite from **103 → 126 passing tests** (plus 17/17 zero-GPU `--no-default-features` tests), all passing with `RUSTFLAGS="-D warnings"`.

---

## [1.0.0] - 2026-12-25

### Added
- **Reproducible 30-Second Killer Demo (`crates/bary-app/examples/killer_demo_30s.rs`)**:
  - Programmatically builds an Industrial Robotic Display Pedestal scene via `CommandEngine` with intentional penetration (`InspectionHousing`) and floating (`CalibrationBlock`) defects, verifies `ai_audit_scene` detection (`82/100`), applies transactional `ai_autofix_scene` (`82 → 100/100`), renders a live headless `1280×720` 4× MSAA PBR frame via `BaryRenderer`, and exports canonical `bary.scene.v1` JSON (`11.14 KB`), binary `.glb` (`65.58 KB`), and single-file interactive Bary Web HTML (`19.93 KB < 40 KB`) to `std::env::temp_dir()` (or `--out <DIR>`). Measured end-to-end wall time on Apple M1 Metal: **`0.981 s`**.
- **Production Stress & Chaos Verification Suites (`81 → 103` Passing Workspace Tests)**:
  - `bary-geo` (`+5`, 30 tests): **51,712-triangle UV sphere** and **51,200-triangle displaced procedural terrain** `clean_mesh` + `topology_diagnostics` + `MeshBvh::build` + **2,000 raycasts** (0 NaNs, finite bounds); SAH BVH vs brute-force exactness check; GeoNodeGraph BVH pipeline; 24-body rigid + 20×20 XPBD cloth multi-step stability.
  - `bary-command` (`+5`, 10 tests): **320+ mixed-command Undo/Redo Chaos Suite** (create, transform, reparent, CSG, material edit, delete) asserting strict `max_history_depth` enforcement, 100% step-by-step deterministic undo/redo fingerprints, 0 orphans, and 0 cycles; interleaved failing batches & snapshots; dynamic history cap resizing; CSG `delete_cutter` child-reparenting; atomic batch rejection of NaNs and cycles.
  - `bary-mcp` (`+6`, 16 tests): **55+ payload Adversarial MCP JSON-RPC 2.0 Chaos Suite** asserting 0 panics and exact `-32700` / `-32600` / `-32601` / `-32602` error codes; notification silence & ID echo; 72-tool schema completeness & uniqueness; industrial pedestal audit/autofix workflow; 4-thread concurrent dispatcher stress; JSON-RPC `scene_batch` `dry_run` & rollback.
  - `bary-math` (`+2`, 6 tests), `bary-scene` (`+2`, 6 tests), `bary-io` (`+2`, 23 tests): `Transform::validate`/`sanitized` recovery, `wgpu` `[0,1]` orthographic NDC, 32-link deep hierarchy cycle stress, MTV separation accuracy, `BarySceneIR v1` signed-zero determinism, and pedestal IR/GLB/HTML round-trip.
- **Cross-Platform GitHub Actions CI (`.github/workflows/ci.yml`)**:
  - Enforces `cargo check --workspace --all-targets`, zero-warning `cargo clippy --workspace --all-targets -- -D warnings`, headless Linux core tests, full macOS Metal GPU workspace tests, `cargo build --release --bin bary-studio`, and `killer_demo_30s` smoke testing.
- **Bilingual Public Release Documentation**:
  - Polished English-first [`README.md`](./README.md), complete Simplified Chinese [`README.zh-CN.md`](./README.zh-CN.md), and detailed [`docs/RELEASE_NOTES_v1.0.0.md`](./docs/RELEASE_NOTES_v1.0.0.md) backed strictly by verified local metrics (`18.86 MiB` release binary, `103` passing tests, `0.981 s` killer demo).

### Fixed
- **Strict Zero-Warning Clippy Hygiene**: Eliminated all 95 Clippy warnings across all 8 workspace crates, `bary-studio` binary, examples, and tests so `cargo clippy --workspace --all-targets -- -D warnings` exits `0`.
- **CSG `delete_cutter` Orphan & Self-Delete Guard (`crates/bary-command/src/lib.rs`)**: `Command::MeshBoolean { delete_cutter: true }` now promotes any children of the deleted cutter entity to the cutter's parent before removal and guards against deleting `target_entity_id` when `cutter_entity_id == target_entity_id`.
- **Spec-Compliant MCP JSON-RPC 2.0 Error Handling (`crates/bary-mcp/src/server.rs`, `tools.rs`)**: Properly distinguishes malformed JSON syntax (`-32700`), invalid JSON-RPC 2.0 request objects (`-32600`), unknown methods (`-32601`), invalid `tools/call` / `resources/read` parameters and unknown tool names (`-32602`), and runtime tool execution errors (`result.isError: true`).

### Changed
- Bumped workspace package version across all 8 crates from `0.3.0` to **`1.0.0`** (with `Cargo.lock` synchronized).

---

## [0.3.0] - 2026-12-25

### Fixed & Hardened
- **`bary-geo` — Coplanar CSG Booleans, Non-Manifold BMesh, SAH BVH, XPBD Physics & Sculpting**:
  - **f64 Coplanar & Grazing CSG Engine (`crates/bary-geo/src/boolean.rs`)**: Upgraded internal BSP plane classification and polygon splitting from `f32` to `f64` with deterministic coplanar normal-alignment tie-breaking, balanced 7-candidate pivot selection, exact fast-paths for empty and disjoint operands (fixing historical empty-operand inversion bugs in `Difference`/`Intersection`), zero-volume 2D grazing-sheet suppression on face-touching `Intersection`, and automatic post-boolean mesh cleanup (sliver stripping, epsilon vertex welding, outward winding verification).
  - **Production Mesh Hygiene (`crates/bary-geo/src/mesh.rs`)**: Added `TriMesh::weld_vertices(eps)` (27-neighbor metric spatial hash immune to grid-seam misses), `remove_degenerate_triangles(area_eps)`, `recalculate_normals_outward()` (finite-safe normalization with closed-manifold signed-volume orientation repair), `clean_mesh(weld_eps, area_eps) -> MeshCleanReport`, `compact_vertices()`, and `topology_diagnostics() -> TopologyReport` (counting boundary edges, non-manifold edges `>= 3` faces, degenerate triangles, non-finite vertices, and out-of-bounds indices).
  - **Non-Manifold Half-Edge Defense (`crates/bary-geo/src/half_edge.rs`)**: Added `HalfEdgeMesh::from_mesh`, `try_from_mesh`, `from_trimesh_checked`, and `from_polygons_checked` with `HalfEdgeBuildDiagnostics` & `HalfEdgeBuildError`. Rejects duplicate directed half-edges, edges with 3+ incident faces, out-of-bounds indices, NaN vertices, and zero-area polygons so half-edge twin symmetry can never be corrupted and `validate_topology()` always holds. Restricted coplanar quad merging to strictly 2-incident manifold diagonals.
  - **SAH BVH Degenerate Centroid Guard (`crates/bary-geo/src/bvh.rs`)**: Filtered non-finite and out-of-bounds triangles prior to build, added an immediate leaf fallback when centroid bounding boxes collapse to zero extent (handles 2,000+ coincident-centroid triangles in 1 node with zero stack overflow), capped maximum tree depth at `26` (fitting inside both CPU and Metal GPU traversal stacks), and guarded ray traversal against NaN rays and corrupt indices.
  - **XPBD Cloth, Rigid-Body & Sculpt Stability (`crates/bary-geo/src/physics.rs`, `sculpt.rs`)**: Guarded `step_rigid_bodies` and `ClothState::step` against `dt <= 0`, non-finite/huge `dt` (substep clamping), zero-mass / coincident XPBD distance constraints (`denom <= 1e-8`), and NaN/Inf velocity/position/obstacle propagation. Guarded `apply_sculpt_stroke` against `radius <= 0` / NaN, NaN strength, empty meshes, non-finite hit points, and out-of-bounds indices.
- **`bary-render` & `bary-app` — Cycles-Class NaN-Free Path Tracer, SVGF, Dielectric TIR & `wgpu` Guards**:
  - **WGSL Fast-Math-Immune NaN/Inf Sanitization (`pathtrace.wgsl`, `svgf.wgsl`, `denoise.wgsl`, `pbr.wgsl`, `postprocess.wgsl`)**: Added IEEE-754 `bitcast<u32>` finite guards (`is_finite_f32`, `sanitize_f32`, `sanitize_vec3`, `safe_normalize`) across BSDF evaluation (fixing backlit `wo + wi == 0` NaN), tangent/ONB construction, indirect accumulation, SVGF temporal blending, À-Trous denoiser weights, and AgX/ACES post-processing to eliminate NaN tile poisoning.
  - **Indirect Firefly Clamping, Dielectric TIR & Double-Sided Normals**: Added bounce-aware indirect firefly clamping (`bounce >= 1`) preserving full direct emission dynamic range, explicit front/back `eta` switching with Total Internal Reflection (`sin²θ_t >= 1.0`) reflection guard without `sqrt` NaN, and accurate `front_facing` backface normal flipping in both `pbr.wgsl` and `pathtrace.wgsl`.
  - **Bounded GPU BVH Traversal Cap**: Added `MAX_BVH_ITERS = 2048` and strict buffer-index bounds checks inside WGSL `trace_ray` to prevent infinite loops or GPU TDR timeouts on degenerate BVH data.
  - **`wgpu` 16-Byte Alignment & Zero-Size (`0×0`) Surface Guards (`types.rs`, `renderer.rs`, `pathtracer.rs`, `bary-app/src/app.rs`)**: Added compile-time `const _: () = assert!(size_of::<...>() % 16 == 0)` checks for every GPU uniform and storage struct (`CameraUniform`, `ShadowUniform`, `GpuLight`, `ModelUniform`, `MaterialUniform`, `BvhNode`, `PtParams`, `GpuInstance`, `GpuTri`, `GpuPtMaterial`, `GpuPtLight`, `SvgpParams`, `PostParams`). Added `0×0` render-target and window-minimization guards across `ViewportTarget::resize`, `BaryRenderer`, `GpuPathTracer`, and `BaryDesktopApp`, plus trailing-index and empty-scene protections.
- **`bary-io` — glTF 2.0, OpenUSD & Wavefront OBJ Production Conformance**:
  - **glTF 2.0 (`crates/bary-io/src/gltf_io.rs`)**: Added exact negative-scale determinant factoring (`M = (M * F) * F`) preserving outward CCW winding & normals across single, nested, and double-mirrored node hierarchies on both import and export; full bounds-checked `accessor.sparse` patching with and without base `bufferView`; round-trip conformance for `doubleSided`, `alphaMode` (`OPAQUE`/`MASK`/`BLEND`), `alphaCutoff`, `KHR_materials_emissive_strength`, `KHR_materials_transmission`, and `KHR_materials_ior`; and zero-panic defensive GLB/glTF framing, overflow, and allocation-cap validation.
  - **OpenUSD (`.usda`) (`crates/bary-io/src/usd.rs`, `triangulate.rs`)**: Replaced naive triangle-fan triangulation with a 3D Newell-projected ear-clipping triangulator supporting arbitrary concave and convex N-gons; upgraded `sanitize_usd_ident` with deterministic FNV-1a disambiguation for collision-free UTF-8 / CJK prim names; added emissive/opacity round-trip support and negative/OOB/NaN array guards.
  - **Wavefront OBJ (`crates/bary-io/src/obj.rs`)**: Hardened negative relative index resolution against `i64::MIN` overflow, wired concave N-gon ear-clipping triangulation, and fixed missing-normal detection so normal-less `.obj` meshes accurately recompute geometric normals instead of inheriting default `+Y`.

### Testing
- Expanded automated workspace test coverage from **30** to **80+ passing tests**, including real `wgpu`/Naga validation of all 9 WGSL shaders on live headless Metal, coplanar/grazing/identical/empty CSG suites, non-manifold Half-Edge twin verification, 2,000-triangle coincident-centroid BVH stress tests, XPBD NaN/bad-`dt` resilience, 48+ adversarial malformed GLB/glTF mutations, concave OpenUSD/OBJ ear-clipping geometry proofs, and 36+ adversarial JSON-RPC MCP payloads.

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

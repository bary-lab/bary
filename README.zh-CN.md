# Bary `v2.4.0`

**最低仅 `898 KiB`（`bary-lite` 零 GPU CAD 与 CPU 光追）· `3.82 MiB` 零依赖无头 GPU 光追引擎（`bary`）· `53 MiB` 电影级神经降噪专业版（`bary-pro`，`< 100 MB`）。无头优先：AI 负责创作，人在 [`bary-web`](https://github.com/bary-lab/bary-web) 浏览器里审片。**

*一套纯 Rust 代码库。零 Python、零桌面 GUI 包袱、告别 1.3 GB 庞然大物。三档精准定位透明标注：极速轻量版 **`bary-lite`（`898 KiB`）** 体积比 `bob`（~1.1 MB）与 `sculta`（~1.2–1.7 MB）更轻，却自带**多核 SAH-BVH2 CPU 路径追踪器 + ISO STEP AP214 工业 CAD 导出**；正式版 **`bary`（`3.82 MiB`）** 零外部依赖集成无偏时空 **ReSTIR DI + 单循环统一栈 TLAS/BLAS + 方差自适应采样 + 5×5 SVGF**；专业版 **`bary-pro`（`53.05 MiB` 自包含）** 内置 Apache-2.0 **Intel OpenImageDenoise 2.5.1**，在 **Blender 官方 `BMW27`**（699,578 面）上达到 **`SSIM 0.9716` / `PSNR 30.79 dB` / `6.54 s`**（比 Blender 5.3.1 的 `7.65 s` 更快、噪点低 `3.67×`、资产导入快 `4.8×`），在泳池别墅与雨夜超跑上最高实现 **`2.19×–2.87×` 渲染提速**。*

[English README](./README.md) · [全版本演进分析 v0.1→v2.4](./docs/EVOLUTION_v0.1_to_v2.4.md) · [v2.4.0 发布说明](./docs/RELEASE_NOTES_v2.4.0.md) · [权威基准报告](./benchmarks/BENCHMARK_REPORT.md) · [架构与治理](./ARCHITECTURE.md) · [变更日志](./CHANGELOG.md) · [许可说明](./LICENSE-COMMERCIAL.md)

---

## 科幻实机动画展示 *（100% 原生 Bary MCP 构建 + `bary-pro` 渲染 · Apple M5 Metal `0.55–0.73 s/帧`）*

| **AURELIA-IX** · 精密关节机械科幻鱼（`bary-pro`） | **VALKYRIE-07** · 赛博朋克侦察机甲（`bary-pro`） |
| :---: | :---: |
| ![AURELIA-IX 精密机械科幻鱼 WebP 动图，bary-pro 渲染](./docs/assets/v24_cyber_fish_pro.webp) | ![VALKYRIE-07 赛博朋克机甲 WebP 动图，bary-pro 渲染](./docs/assets/v24_cyber_mech_pro.webp) |
| *131 个精密关节 CAD 部件 · 7.05 万面 `171 ms` 构建 · 36 帧无缝循环（`720×405 @ 36 SPP + OIDN 2.5.1`）耗时 **`26.4 s`（`0.73 s/帧`）** · `700 KiB` WebP（[脚本](./examples/scifi_cyber_fish.py)）* | *100 个精密关节 CAD 部件 · 6.77 万面 `114 ms` 构建 · 36 帧无缝循环（`720×405 @ 36 SPP + OIDN 2.5.1`）耗时 **`21.7 s`（`0.60 s/帧`）** · `805 KiB` WebP（[脚本](./examples/scifi_cyber_mech.py)）* |

### 实机动态追踪分屏对比：左 `bary-pro`（`0.55 s/帧`） vs 右 Blender 5.3.1 Cycles

![雨夜霓虹超跑 30 帧动态追踪分屏动图：左 bary-pro vs 右 Blender 5.3.1 Cycles](./docs/assets/v24_hypercar_vs_blender.webp)

*30 帧相机与车轮旋转严格同步（`1280×360` 左右分屏，`32 SPP` + Intel OIDN 2.5.1，镜面湿沥青反光 + 能量守恒清漆）：`bary-pro` 全程仅 **`16.6 s`（`0.55 s/帧`）**（[脚本](./examples/compose_hypercar_comparison_webp.py)）。*

---

## 三档原生二进制体系（macOS arm64 `fat LTO + strip` 实测）

| 发布档位 | 实测完整体积 | 需要 GPU？ | 内置核心能力 | 最佳适用场景 |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** *（轻量/极速版）* | **`898 KiB`**（`919,632 B`） | **不需要（纯 CPU）** | **亚 1MB** 单文件（轻于 `bob` ~1.1 MB 与 `sculta` ~1.2–1.7 MB）· 完整参数化 CAD + `f64` CSG + Half-Edge + 三角 BVH `verify-3d` + `Bary-Pipe` DSL + **多核 SAH-BVH2 CPU 路径追踪器**（Tent AA、多采样辅助法线、GGX、玻璃折射、3 阶 À-Trous 降噪、Blender 5.3.1 AgX）+ **ISO STEP AP214** / STL / 3MF / GLB / OBJ / 四视图 SVG + Slim 5 工具 MCP | Docker 容器、CI/CD、无显卡云端、3D 打印、工业 CAD（`STEP`）、极致轻量 AI Agent |
| **`bary`** *（正式版，默认）* | **`3.82 MiB`**（`4,002,672 B`） | **Metal / Vulkan / DX12** *（懒初始化 + CPU 回退）* | 零外部运行时依赖 · 全量 78 工具 + 默认 Slim 5 工具 MCP + **WGSL Compute GPU 路径追踪器**（8-Bin SAH TLAS + 单循环统一栈 TLAS/BLAS、O(1) Walker-Vose 别名表光源、**零额外缓冲方差自适应采样**、**无偏时空 ReSTIR DI**、Equi-Angular 体积雾、64×32 天空 2D CDF MIS、**5×5 B3-Spline SVGF**、25 档 **Blender 5.3.1 OCIO AgX**、Float32 OpenEXR / `.npy` 6-AOV、OpenUSD、`.barys` v3、`< 40 KB` Web HTML） | **Claude Code、Cursor、Codex、Antigravity**、AI 世界模型数据集、无头渲染农场 |
| **`bary-pro`** *（专业版）* | **`53.05 MiB`** *（自包含 `< 100 MB`）* | **Metal / Vulkan / DX12** | 包含 `bary` 全部能力 **+ 内置打包 Apache-2.0 Intel OpenImageDenoise 2.5.1** 神经降噪器（Tent AA 多采样 HDR Beauty + Albedo + Normal AOV 上 `cleanAux = true` 锐利降噪 + 单次批量 GPU 回读，默认 `--oidn`，支持 `--svgf` 切换） | 直接在**官方 Blender 场景**、商业静帧与科幻动图上实现比肩并超越 Blender Cycles 的画质与 `1.2×–2.9×` 速度优势 |
| *Blender 5.3.1（参照）* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *传统桌面 DCC 套件（约为 `bary-pro` 的 24 倍、`bary` 的 340 倍、`bary-lite` 的 1,480 倍）* | *传统桌面 DCC 制作* |

---

## 10 秒零摩擦极速上手

### 一键安装三档预编译二进制（macOS Apple Silicon & Linux x86_64）

```bash
# 默认安装 bary（3.82 MiB 零依赖 GPU 光追 + Slim MCP）
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh

# 或按需选择极速轻量版 / 电影专业版 / 全套三档：
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite   # 898 KiB 纯 CPU CAD + CPU 光追 + STEP
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier pro    # 53 MiB 自包含专业版 + Apache-2.0 OIDN 2.5
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier all    # 安装全部三档
```

### 一行接入 Claude Code / Cursor / Antigravity

```bash
claude mcp add bary -- ~/.local/bin/bary mcp
# 或接入 898 KiB 纯 CPU 极速版：
claude mcp add bary-lite -- ~/.local/bin/bary-lite mcp
```

*（默认 Slim MCP 仅暴露 5 个高频工具，`< 720` Tokens；`bary` / `bary-pro` 传入 `--full-tools` 可展开全部 78 个底层工具。完整配置见 [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json)。）*

---

## `Bary-Pipe`：一行声明式 3D / CAD / 电影渲染管道 DSL

**同一份 `.bary` 脚本**横跨三档原生二进制无缝运行：

```bash
# 898 KiB bary-lite：零 GPU 多核 CPU 路径追踪出图 + ISO STEP AP214 / STL / 3MF / SVG 工程蓝图！
bary-lite render examples/showcase_chronometer.bary -o chronometer_cpu.png --w 960 --h 540 --spp 32
bary-lite export examples/cad_bracket.bary -o servo_flange.step

# 3.82 MiB bary / 53 MiB bary-pro：Metal/Vulkan/DX12 GPU 电影级光追 + ReSTIR DI + OIDN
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

### `bary-lite`（`898 KiB` 亚兆级单文件）内置多核 CPU 路径追踪实测效果

![bary-lite 898 KiB 多核 CPU 路径追踪：瑞士计时表（左）与 CNC 伺服法兰（右）](./docs/assets/v3_bary_lite_cpu_pt.png)

*左图：`showcase_chronometer.bary`（`38.6k` 面，`960×540 @ 32 SPP` 纯 CPU — Tent AA、多采样法线、真实软阴影、玫瑰金反射、大理石纹理、蓝宝石折射与 Blender 5.3.1 AgX）。右图：`cad_bracket.bary`（`7.8k` 面纯 CPU + ISO-10303-21 `.step` 导出）。*

---

## 同机权威 A/B 对标：Bary 三档 vs Blender 5.3.1 Cycles（Apple M5 Metal GPU）

全部测试在同一台 **Apple M5（10 核 Metal GPU，macOS arm64）** 上以 `1280×720` 分辨率、完全相同几何体/相机/视场角以及 Blender 5.3.1 标定 **AgX Punchy** 执行。完整报告见 [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md)。

### 官方 Blender 演示场景与电影基准（`1280×720 @ 96 SPP`）

| 对标场景 | 三角面与核心光学 | **Blender 5.3.1 Cycles（`~1.3 GB`）** | **`bary`（`3.82 MiB`，5×5 SVGF）** | **`bary-pro`（`53 MiB`，OIDN 2.5）** | **`v2.3.x` 同机实测结论** |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **Blender 官方 `BMW27`** *（Mike Pan）* | **699,578 面** · 能量守恒金属清漆、双层车灯、棚拍地面 | `7.65 s`（`hf 0.00154`，导入 `670 ms`） | **`6.28 s`**（`hf 0.00035`，`PSNR 29.06 dB`，`SSIM 0.9308`） | **`6.54 s`**（`hf 0.00042`，**`PSNR 30.79 dB`**，**`SSIM 0.9716`**，导入 `138 ms`） | **快 1.17×–1.22×** · **噪点低 3.67×** · **导入快 4.8×** · 4× 车灯与轮辐更锐利 |
| **黄金时刻现代玻璃泳池别墅** | 109 实体 · 1:1 太阳方位角 + 大面积玻璃 + 细腻毛细水波 | `22.36 s`（`hf 0.00195`） | **`9.95 s`** | **`10.20 s`**（`hf 0.00147`，**`PSNR 19.96 dB`**，**`SSIM 0.7924`**） | **快 2.19×** · **PSNR 跃升 `+4.59 dB` / SSIM `+0.15`** · 光影方向与水波完全对齐 |
| **雨夜霓虹超跑隧道** | Equi-Angular 体积雾 + 32 霓虹灯 + 丝滑湿沥青 + 清漆 | `16.98 s`（`hf 0.00154`） | **`5.65 s`** | **`5.91 s`**（`hf 0.00063`，**`PSNR 19.69 dB`**，**`SSIM 0.8149`**） | **快 2.87×** · **噪点低 2.44×** · **PSNR `+2.35 dB`** · 彻底消除沥青白点 |
| **瑞士飞行陀飞轮腕表** *（v2 基线）* | 66k 面 · 蓝宝石光谱色散 + 5 级 SVGF | `8.98 s`（`hf 0.00196`） | **`3.15 s`**（`hf 0.00133`） | — | **快 2.85×** · **噪点低 1.47×** |
| **60 帧 30fps 视频** *（SVGF 时序复用）* | 陀飞轮 / 雨夜超跑（`1280×720`） | `129.5 s` / `194.9 s` | **`26.9 s` / `32.4 s`** | **`0.55 s/帧`** *（超跑 640×360 OIDN）* | **快 4.81×–6.02×** · 帧间闪烁更低 |

### 并排实测视觉验收图册（左：`bary-pro` 53 MiB ｜ 右：Blender 5.3.1 Cycles 1.3 GB）

![Blender 官方 BMW27（699,578 面）：左 Bary Pro 53 MiB（6.54s，SSIM 0.9716）vs 右 Blender 5.3.1 Cycles（7.65s），含 4× 车灯与轮毂放大对比](./docs/assets/v3_bmw27_pro_vs_blender.png)

![黄金时刻玻璃泳池别墅：左 Bary Pro（10.20s，精准 Nishita 太阳与毛细水波）vs 右 Blender 5.3.1 Cycles（22.36s）](./docs/assets/v3_villa_pro_vs_blender.png)

![雨夜霓虹超跑隧道：左 Bary Pro（5.91s，镜面湿沥青与清漆）vs 右 Blender 5.3.1 Cycles（16.98s）](./docs/assets/v3_hypercar_pro_vs_blender.png)

![陀飞轮三方演进：v1.0.0 -> v2.0.0 -> Blender 5.3.1](./docs/assets/v2_triptych_tourbillon.png)

---

## 核心技术突破

1. **电影级 GPU Compute 路径追踪器（`wgpu` WGSL Compute）**：
   - **极限 Metal/Vulkan/DX12 硬件吞吐**：8-Bin SAH 单实例叶子 TLAS + **单循环统一栈 TLAS/BLAS 遍历**、零额外字节 **O(1) Walker-Vose 别名表** 光源采样、实例级不透明阴影光线快退，以及**零额外缓冲区的方差自适应采样**（32 SPP 预热 + 法线/反照率边缘保护）。
   - **无偏时空 ReSTIR DI 与 Blender 5.3.1 光学对齐**：GRIS 成对 MIS 时空 ReSTIR DI、Tent AA 与多采样辅助法线、Fresnel 驱动能量守恒汽车清漆、1:1 对齐 Blender 的 Nishita 太阳方位角与 Mie 地平线辉光、毛细波纹 `WaterRipples`、丝滑镜面 `WetAsphalt`、Kulla-Fajardo Equi-Angular 体积雾、64×32 天空 2D CDF MIS 与 25 档 **Blender 5.3.1 OCIO AgX**。
   - **双轨降噪引擎**：`bary`（`3.82 MiB`）内置零依赖 **5×5 B3-Spline SVGF + 时序重投影**；`bary-pro`（`53.05 MiB` 自包含包）内置 **Apache-2.0 Intel OpenImageDenoise 2.5.1**（`cleanAux = true` 锐利神经降噪 + 单次批量三 AOV GPU 回读）。
   - **2D PBR 纹理与 Float32 AOV**：严格遵守 Khronos glTF 2.0 线性/sRGB 规范，零依赖直出 Float32 **OpenEXR（`.exr`）与 NumPy（`.npy`）** 6 通道 AOV。
2. **亚 1MB 零 GPU 纯 Rust CAD + CPU 光追引擎（`bary-lite`，`898 KiB`）**：
   - **多核 SAH-BVH2 CPU 路径追踪器（`std::thread::scope`）**：在 `898 KiB` 零 GPU 单文件内集齐 Tent AA、多采样法线、GGX Principled BSDF、玻璃折射与 Beer-Lambert 吸收、软面积光、程序化大理石/天空、3 阶 5×5 À-Trous 降噪与 Blender 5.3.1 AgX Punchy。
   - **工业级 CAD 与制造格式**：只读 BSP `f64` 精确 CSG、Half-Edge 倒角/抽壳/挤出/内插/镜像、5 大机械原生原语（`Lathe`/`SplineLoft`/`InvoluteGear`/`HelicalSpring`/`FacetedBlade`），原生导出 **ISO-10303-21 STEP AP214（`.step`/`.stp`）**、水密 **STL**、**3MF**、**四视图 SVG 蓝图**、**GLB** 与 **OBJ**。
3. **AI 原生架构（默认 Slim 5 工具 / 全量 78 MCP 工具 + `Bary-Pipe`）**：
   - 多会话 HTTP `SessionPool`（`Mcp-Session-Id`）、`$alias` 原子 `scene_batch`、CoW 有界撤销栈、二进制 `.barys` v3（保存提速 `53×`）、三角 BVH `verify-3d` 自主质检与自动修复。

---

## 7 Crate 无环 Rust 工作区（零警告）

```text
bary-math     -> SIMD 向量/矩阵/四元数、有限值/TRS 守卫、AABB、Ray、wgpu [0,1] 投影
bary-geo      -> 基础图元、5 大工业 CAD 原语、12-Bin SAH BVH2、HalfEdgeMesh、f64 CSG、雕刻、几何节点、物理
bary-scene    -> 稳定 ID 防环场景图、Principled BSDF v2 + 2D PBR 纹理 + 程序材质、动画与骨骼
bary-command  -> 单一命令总线、CoW 快照池、$alias 原子批处理、有界 Undo/Redo、.barys v3 持久化
bary-io       -> STEP AP214、STL、3MF、四视图 SVG、多核 CPU 光追、纯 Rust PNG、glTF 2.0、OpenUSD、OBJ、OpenEXR/NPY、BarySceneIR v1、Web HTML
bary-render   -> wgpu 4x MSAA PBR 视口、WGSL Compute 电影光追（统一栈 TLAS+BLAS + ReSTIR DI + 自适应采样 + 5x5 SVGF + AgX）、可选 Apache-2.0 OIDN 2.x 加载器
bary-mcp      -> JSON-RPC 2.0 MCP 服务（默认 Slim 5 工具 / 全量 78 工具）、Bary-Pipe DSL、bary-lite / bary / bary-pro 三档二进制
```

---

## 从源码构建与验证

```bash
# 构建全部三档极致优化 Release 二进制（0 警告）
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --bin bary
RUSTFLAGS="-D warnings" cargo build --profile release-lite -p bary-mcp --features pro --bin bary-pro

# 打包 < 100 MB 自包含 bary-pro（自动打包 Apache-2.0 OIDN 动态库并修正 @loader_path）
./scripts/package_pro.sh

# 运行三档全量测试（0 警告）
RUSTFLAGS="-D warnings" cargo test -p bary-mcp --no-default-features
RUSTFLAGS="-D warnings" cargo test --workspace
RUSTFLAGS="-D warnings" cargo test -p bary-render --features oidn
```

---

## 开源许可

本仓库所有 crate（包括 `bary-render` GPU 路径追踪器与 `bary-pro` Apache-2.0 Intel OpenImageDenoise 集成）统一采用 **[MIT](./LICENSE) OR [Apache-2.0](./LICENSE-APACHE)** 双许可：无 copyleft、无 CLA、开源 crate 不做功能阉割。详见 [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md)。

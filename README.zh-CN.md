# Bary `v2.1.0`

**`2.2 MiB` 零 GPU 纯 Rust CAD 引擎 · `3.8 MiB` 无头 GPU 电影级光追与极简 MCP 服务（`< 1k` Token，Apple M5 实测比 Blender 5.3.1 Cycles 快 `2×–6×`）。无头优先：AI 负责创作，人在 [`bary-web`](https://github.com/bary-lab/bary-web) 浏览器里审片。**

*一套纯 Rust 代码库。零 Python、零 C++、零桌面 GUI 包袱、告别 1.3 GB 庞然大物。用一条 `Bary-Pipe v2.1` 声明式管道或极简 Slim MCP（默认仅暴露 5 个工具，`< 2 KB` Schema；`--full-tools` 开启全量 78 工具），即可完成参数化 CAD 建模、精密 CSG 布尔装配、2D PBR 纹理光追、60 帧电影级运镜视频、3D 打印 `STL`/`3MF`、带标注四视图 `SVG` 工程蓝图以及 `< 40 KB` 单文件交互式 Web HTML 交付。*

[English README](./README.md) · [`v2.0.0` 发布说明](./docs/RELEASE_NOTES_v2.0.0.md) · [架构与治理](./ARCHITECTURE.md) · [变更日志](./CHANGELOG.md) · [许可与商业化](./LICENSE-COMMERCIAL.md) · [贡献指南](./CONTRIBUTING.md) · [安全策略](./SECURITY.md)

---

## 两档极致轻量化原生二进制（macOS arm64 `fat LTO + strip` 实测）

| 发布档位 | 实测二进制体积 | 需要 GPU？ | 内置核心能力 | 最佳适用场景 |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** | **`2.24 MiB`** | **不需要（纯 CPU）** | 完整 CAD + `f64` CSG + Half-Edge + 三角 BVH `verify-3d` + `Bary-Pipe v2.1` DSL + 多会话 Slim/Full MCP + **STL / 3MF / GLB / OBJ / OpenUSD / 四视图 SVG 蓝图 / 二进制 `.barys` v3 / HTML / CPU 棚拍 PNG** | Docker 容器、CI/CD、无显卡云端服务器、3D 打印、极致轻量 AI CAD Agent |
| **`bary`** *（默认推荐）* | **`3.83 MiB`** | **Metal / Vulkan / DX12** *（懒初始化 + 自动回退 CPU）* | 包含 `bary-lite` 全部能力 **+ 原生 WGSL Compute 电影级路径追踪器**（真双层 TLAS/BLAS、自发光网格光源 CDF + Veach MIS、2D PBR 纹理、Principled BSDF v2、SVGF 降噪、AgX Punchy、Float32 **OpenEXR** & **NumPy `.npy`** 6-AOV、60fps 视频） | **Claude Code、Cursor、Codex、Antigravity**、AI 世界模型数据集、无头渲染农场 |
| *Blender 5.3.1（参照）* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *传统桌面 DCC 套件（体积约为 `bary` 的 350 倍）* | *传统桌面 DCC 制作* |

---

## 10 秒零摩擦极速上手

### 一键安装预编译二进制（macOS Apple Silicon & Linux x86_64）

```bash
# 默认安装 bary（~3.8 MiB GPU 电影光追 + Slim MCP）
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh

# 或按需安装 ~2.2 MiB 纯 CPU CAD 引擎 / 全套两档：
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier lite
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary/main/install.sh | sh -s -- --tier all   # 同时安装 bary + bary-lite
```

### 一行接入 Claude Code / Cursor / Antigravity

```bash
claude mcp add bary -- ~/.local/bin/bary mcp
```

*（默认 Slim MCP 仅暴露 5 个高频工具，`< 1,000` Tokens；传入 `--full-tools` 可展开全部 78 个底层工具。完整 JSON 配置见 [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json)；人工审片请用 Web HTML 导出 / [`bary-web`](https://github.com/bary-lab/bary-web)。）*

---

## `Bary-Pipe`：一行声明式 3D / CAD / 电影渲染管道 DSL

**同一份 `.bary` 脚本**既可交给 `bary run`（Metal/Vulkan/DX12 GPU 电影级光追），也可交给 `bary-lite run`（零 GPU 纯 CPU `0.12 秒` 极速出图出蓝图），还可通过 MCP 工具 **`bary_run`** 直接供 AI Agent 单步调用：

```bash
# 25 行瑞士精密计时表底座 -> CSG 镂空 + 40 齿渐开线齿轮 + 游丝 + 钱币纹车削表圈
# 一键输出 STL + 3MF + 四视图 SVG 工程蓝图 + GLB + HTML + 1280x720 96 SPP Metal GPU 渲染图（~2.7s！）
bary run -f examples/showcase_chronometer.bary

# 12 行 CNC 伺服电机安装法兰 -> 零 GPU 纯 CPU 仅需 0.12 秒 -> STL + 3MF + SVG 蓝图 + 四视图 PNG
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

| `bary-mcp`（`3.74 MiB`）· 96 SPP Metal GPU 光追渲染（`2.7s`） | `bary-lite`（`2.18 MiB`）· 零 GPU 纯 CPU 四视图（`51.5 ms`） |
| :---: | :---: |
| ![Bary-Pipe 计时表 GPU 渲染](./docs/assets/v2_bary_pipe_chronometer.png) | ![Bary-Lite CNC 法兰纯 CPU 四视图](./docs/assets/v2_bary_lite_cad_quad.png) |

---

## 同机 A/B 权威对标：Bary Studio v2.0 vs Blender 5.3.1 Cycles（Apple M5 Metal GPU）

全部测试在同一台 **Apple M5（10 核 Metal GPU，macOS arm64）** 上以 `1280×720` 分辨率、完全相同几何体/相机/视场角、均采用 **AgX Punchy** 与各自原生降噪器（Bary SVGF + 5 级 À-Trous vs Blender Cycles Metal + OIDN）执行。其中场景 #5 与 #6 **100% 由 Bary MCP 在 `< 52 ms` 内纯原生生成**，并严格按 **1.0× 物理面光源瓦特**（`W = I × π × Area`）与 **1:1 Nishita 大气日光标定**对标。

### 电影级静态主帧对标（`1280×720`）

| 行业级基准场景 | 采样与核心光学特性 | **Blender 5.3.1 Cycles（M5 Metal）** | **Bary Studio v2.0（M5 Metal）** | **实测加速比与高频噪点（`hf_med`）** |
| :--- | :--- | ---: | ---: | :--- |
| **1. 瑞士飞行陀飞轮腕表** | 96 SPP · 66k 面 · 蓝宝石光谱色散 | `8.98 s` (`hf 0.00196`) | **`3.15 s`** (`hf 0.00133`) | **2.85× 更快** · 噪点低于 OIDN **1.47×** |
| **2. 雨夜霓虹超跑隧道** | 96 SPP · 体积雾丁达尔光 + 湿沥青 | `16.98 s` (`hf 0.00154`) | **`3.84 s`** (`hf 0.00084`) | **4.42× 更快** · 噪点低于 OIDN **1.83×** |
| **3. 经典 Classroom GI** | 96 SPP · 8 弹跳室内间接日光 | `16.59 s` (`hf 0.00168`) | **`4.49 s`** (`hf 0.00142`) | **3.69× 更快** · 噪点低于 OIDN **1.18×** |
| **4. 浑天仪圣殿观测台** | 64 SPP · 3 阶连锁 CSG + 玉石 SSS | *过曝 1.6%* (`hf 0.00189`) | **`0.0%` 过曝** (`hf 0.00147`) | **1.29× 更干净** · 顶点 `-49.6%` · `.barys` 压缩 `23.4×` |
| **5. 纯 MCP 怀表与琥珀醒酒器** | 96 SPP · **1.0× 真实物理瓦特** · 48 零件（`36 ms`） | `12.22 s` (`lum 0.360`) | **`6.32 s`** (`lum 0.371`) | **1.93× 更快** · **1.6% 物理曝光精准对齐** |
| **6. 黄金时刻现代玻璃泳池别墅** | 96 SPP · **1:1 Nishita** · 109 实体（`52 ms`） | `22.36 s` (`hf 0.00195`) | **`6.95 s`** (`hf 0.00133`) | **3.22× 更快** · 噪点低于 OIDN **1.47×** |

### 60 帧 30fps 电影级动态视频对标（`1280×720`，SVGF 时序复用 vs Blender OIDN）

| 电影动态运镜场景 | **Blender 5.3.1 Cycles** | **Bary Studio v2.0（SVGF）** | **实测吞吐加速比与时序稳定性** |
| :--- | ---: | ---: | :--- |
| **陀飞轮 60 帧同步齿轮啮合** | `129.48 s` (`2,158 ms/帧` · 闪烁 `0.1296`) | **`26.94 s`** (`449 ms/帧` · 闪烁 **`0.0893`**) | **4.81× 更快** · 帧间闪烁低于 Blender **1.45×** |
| **雨夜超跑 60 帧体积雾追踪** | `194.90 s` (`3,248 ms/帧` · 闪烁 `0.0644`) | **`32.38 s`** (`540 ms/帧` · 闪烁 **`0.0577`**) | **6.02× 更快** · 时序稳定性全面反超 Blender |

### 视觉演进与并排实测验收图册

![陀飞轮三方演进：v1.0.0 -> v2.0.0 -> Blender 5.3.1](./docs/assets/v2_triptych_tourbillon.png)

![雨夜超跑隧道三方演进：v1.0.0 -> v2.0.0 -> Blender 5.3.1](./docs/assets/v2_triptych_hypercar.png)

![Classroom GI 三方演进：v1.0.0 -> v2.0.0 -> Blender 5.3.1](./docs/assets/v2_triptych_classroom.png)

![纯 MCP 原生怀表与琥珀醒酒器 vs Blender 5.3.1（1.0× 物理瓦特）](./docs/assets/v2_pure_mcp_chronometer_ab.png)

![纯 MCP 黄金时刻玻璃泳池别墅 vs Blender 5.3.1（1:1 Nishita）](./docs/assets/v2_villa_poolside_ab.png)

![雨夜超跑 60 帧体积雾视频胶片带：上排 Bary v2.0 vs 下排 Blender 5.3.1](./docs/assets/v2_hypercar_60f_strip.png)

---

## `v2.1.0` 核心技术能力

1. **电影级 GPU Compute 路径追踪器（`wgpu` WGSL Compute）**：
   - **真双层 TLAS/BLAS + 自发光网格光源 CDF**：按 `BlasKey` 缓存每网格 SAH BLAS，动画变换期间 **0 次 BLAS 重建 / 0 CPU 拍平**，并支持自发光网格三角形统一功率 CDF 与严格 Veach MIS（零解析光源场景同样收敛）。
   - **完整 2D PBR 图像纹理管线**：WGSL 路径追踪器全面支持 Albedo（sRGB→线性解码）、切线空间法线贴图、Metallic-Roughness 与自发光 4 槽纹理采样 + `AlphaMode::Mask` 镂空与 `AlphaMode::Blend` 半透明，无缝融合 3D 程序化材质（`CarbonFiber`、`WaterRipples`、`GenevaStripes`、`Travertine`、`NeroMarble`、`WetAsphalt` 等）。
   - **物理光学标定与 Float32 AOV 管线**：Principled BSDF v2 + Kulla-Conty/Turquin 多散射 GGX、首跳主玻璃确定性 Fresnel 反射/折射分裂、仅折射路径 RGB 光谱色散、`+4` 玻璃独立透射弹跳预算、介质感知 Beer-Lambert 透明阴影、光通量守恒面光源 `spread`、1:1 Nishita 物理大气、R2 QMC 采样、5 级 SVGF + À-Trous 时空降噪、Blender 标定 **AgX Punchy**，以及零依赖 **IEEE-754 Float32 OpenEXR（`.exr`）与 NumPy（`.npy`）6 通道 AOV**（已通过 Blender 5.3.1 原生 C++ OpenEXR 与合成器节点验证）。
2. **工业级 CAD、CSG 与 3D 打印多格式 I/O**：
   - **只读 BSP `f64` 精确 CSG 布尔引擎**：AABB 空间隔离 + T-junction 边界缝合 + 2D 耳切共面顶点简化（顶点数暴降 **49.6%**，3 阶布尔提速 **36%**）。
   - **5 大精密钟表与机械 CAD 原生原语**：`Lathe`（带钱币纹滚花）、`SplineLoft`（Catmull-Rom G2 多截面放样）、`InvoluteGear`（渐开线镂空齿轮）、`HelicalSpring`（平面游丝/螺旋弹簧）、`FacetedBlade`（钻石切面表针）以及无鼓包精确物理 `BeveledBox`。
   - **全栈工业格式**：水密 **Binary/ASCII STL**、**3MF** Core Spec 1.2.3（OPC/ZIP 含 `<basematerials>`）、**四视图带标注 SVG 工程蓝图**、**glTF 2.0**（`.glb`/`.gltf` 含 4 槽 PBR 纹理、网格实例化与 `u16` 索引）、**Pixar OpenUSD**（`.usda`）、**Wavefront OBJ**、**二进制 `.barys` v3**（`BARYS3\0\0`，15 纹理场景保存提速 **53×** 至 `102.5 ms`）、无损 **`bary.scene.v1` JSON IR** 与 **`< 40 KB` 单文件 Bary Web HTML**。
3. **AI 原生架构（默认 Slim 5 工具 / 全量 78 MCP 工具 + `Bary-Pipe v2.1`）**：
   - **`Bary-Pipe` 声明式管道（`bary_run` MCP 工具 + CLI `run`）**：一条脚本串联建模、内联 CSG、语义对齐（`| place(on="$base.top")`）、环形/线性阵列、布光、审计、多格式导出与渲染。
   - **多会话并发 HTTP 池 + CoW 快照池 + `$alias` 批处理**：通过 `Mcp-Session-Id`（`GET /mcp/sessions`、`DELETE /mcp/sessions/{id}`）隔离多 Agent 并发任务，支持 `$alias` 跨指令引用的原子 `scene_batch`、`dry_run`、异常回滚、防环防 NaN 校验以及 Copy-on-Write 内存高效撤销栈。
   - **三角 BVH `verify-3d` 自主质检**：双树 BVH 精确三角穿透窄相过滤（彻底消除镂空拱门误报）、基于 XZ 交集足迹与空心杯沿的向下 BVH 贴地检测、吊灯/顶装构件自动豁免、可选法线重算与单事务 `ai_autofix_scene`。
   - **跨平台与容器化**：支持 macOS arm64、Linux x86_64、Windows x86_64 原生构建与多阶段 Linux Vulkan/Mesa Lavapipe/NVIDIA [`Dockerfile`](./Dockerfile)。

---

## 7 Crate 无环 Rust 工作区（零警告）

完整依赖拓扑与许可边界详见 [`ARCHITECTURE.md`](./ARCHITECTURE.md)。

```text
bary-math     -> SIMD 向量/矩阵/四元数、有限值/TRS 守卫、AABB、Ray、wgpu [0,1] 投影
bary-geo      -> 基础图元、5 大工业 CAD 原语、12-Bin SAH BVH2、HalfEdgeMesh、f64 CSG、雕刻、几何节点、物理
bary-scene    -> 稳定 ID 防环场景图、Principled BSDF v2 + 2D PBR 纹理 + 程序材质、动画与骨骼
bary-command  -> 单一命令总线、CoW 快照池、$alias 原子批处理、有界 Undo/Redo、.barys 持久化
bary-io       -> STL、3MF、四视图 SVG 蓝图、CPU 棚拍渲染器、glTF 2.0（4 槽 PBR）、OpenUSD、OBJ、BarySceneIR v1、Web HTML
bary-render   -> wgpu 4x MSAA PBR 视口、WGSL Compute 电影级路径追踪器（2D 纹理 + SVGF + AgX）、9 着色器 Naga 校验
bary-mcp      -> JSON-RPC 2.0 MCP 服务（默认 Slim 5 工具 / 全量 78 工具）、Bary-Pipe v2.1 DSL、bary-lite & bary 二进制
```

---

## 从源码构建与验证

```bash
# 构建两档极致优化 Release 二进制
cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
cargo build --profile release-lite -p bary-mcp --no-default-features --features gpu --bin bary

# 运行零 GPU 纯 CPU 测试 + 全工作区 GPU/Naga 测试（0 警告）
RUSTFLAGS="-D warnings" cargo test -p bary-mcp --no-default-features
RUSTFLAGS="-D warnings" cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings


# 复现 30 秒端到端杀手级演示
cargo run --release --example killer_demo_30s
```

---

## 开源许可

本仓库所有 crate（包括 `bary-render` GPU 路径追踪器）统一采用 **[MIT](./LICENSE) OR [Apache-2.0](./LICENSE-APACHE)** 双许可：无 copyleft、无 CLA、开源 crate 不做功能阉割。

Bary Lab 通过构建在开源引擎之上的可选付费**服务**来维持项目（云端 GPU 渲染 API、Web 3D 托管与审片、企业私有集群、支持与 SLA），详见 [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md)。

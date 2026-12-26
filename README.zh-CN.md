# Bary Studio `v2.0.0`

**`2.2 MiB` 零 GPU 纯 Rust CAD 引擎 · `3.7 MiB` 无头 GPU 电影级光追与 MCP 服务（Apple M5 实测比 Blender 5.3.1 Cycles 快 `2×–6×`）· `12.5 MiB` 完整原生桌面 3D 工作台。**

*一套纯 Rust 代码库。零 Python、零 C++、告别 1.3 GB 庞然大物。用一条 `Bary-Pipe` 声明式管道或 73 个确定性 MCP 工具，即可完成参数化 CAD 建模、精密 CSG 布尔装配、2D PBR 纹理光追、60 帧电影级运镜视频、3D 打印 `STL`/`3MF`、带标注四视图 `SVG` 工程蓝图以及 `< 40 KB` 单文件交互式 Web HTML 交付。*

[English README](./README.md) · [`v2.0.0` 发布说明](./docs/RELEASE_NOTES_v2.0.0.md) · [架构与 Open-Core 治理](./ARCHITECTURE.md) · [变更日志](./CHANGELOG.md) · [商业许可](./LICENSE-COMMERCIAL.md) · [贡献指南](./CONTRIBUTING.md) · [安全策略](./SECURITY.md)

---

## 三档极致轻量化原生二进制（macOS arm64 `fat LTO + strip` 实测）

| 发布档位 | 实测二进制体积 | 需要 GPU？ | 内置核心能力 | 最佳适用场景 |
| :--- | ---: | :---: | :--- | :--- |
| **`bary-lite`** | **`2.18 MiB`** *(2.28 MB)* | **不需要（纯 CPU）** | 完整 CAD + `f64` CSG + Half-Edge + `Bary-Pipe` DSL + 73 MCP 工具 + **STL / 3MF / GLB / OBJ / OpenUSD / 四视图 SVG 蓝图 / HTML / CPU 棚拍 PNG** | Docker 容器、CI/CD、无显卡云端服务器、3D 打印、极致轻量 AI CAD Agent |
| **`bary-mcp`** *（默认推荐）* | **`3.74 MiB`** *(3.92 MB)* | **Metal / Vulkan / DX12** *（无显卡自动回退 CPU）* | 包含 `bary-lite` 全部能力 **+ 原生 WGSL Compute 电影级路径追踪器**（2D PBR 纹理、Principled BSDF v2、SVGF 时空降噪、AgX Punchy、6 通道 AOV、60fps 视频） | **Claude Code、Cursor、Codex、Antigravity**，以及无头电影渲染管线 |
| **`bary-studio`** | **`12.45 MiB`** *(13.06 MB)* | **Metal / Vulkan / DX12** | 包含 `bary-mcp` 全部能力 **+ 原生 `egui_dock` 桌面 3D 工作台**、视口实时光追、可视化几何/着色器节点、物理仿真、骨骼蒙皮与实时 HTTP MCP 桥接 | 交互式 3D 设计师与「人机实时协同创作」 |
| *Blender 5.3.1（参照）* | *`~1,300 MiB`* | *Metal / CUDA / OptiX* | *传统桌面 DCC 套件（体积约为 `bary-mcp` 的 350 倍）* | *传统桌面 DCC 制作* |

---

## 10 秒零摩擦极速上手

### 一键安装预编译二进制（macOS Apple Silicon & Linux x86_64）

```bash
# 默认安装 bary-mcp（3.74 MiB GPU 电影光追 + 73 个 MCP 工具）
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh

# 或按需安装 2.18 MiB 纯 CPU CAD 引擎 / 12.45 MiB 完整桌面工作台 / 全套三档：
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh -s -- --tier lite
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh -s -- --tier studio
curl -fsSL https://raw.githubusercontent.com/bary-lab/bary-studio/main/install.sh | sh -s -- --tier all
```

### 一行接入 Claude Code / Cursor / Antigravity

```bash
claude mcp add bary -- ~/.local/bin/bary-mcp
```

*（完整 JSON 配置（含 `bary-lite` 与桌面实时联动模式）见 [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json)。）*

---

## `Bary-Pipe`：一行声明式 3D / CAD / 电影渲染管道 DSL

**同一份 `.bary` 脚本**既可交给 `bary-mcp run`（Metal/Vulkan/DX12 GPU 电影级光追），也可交给 `bary-lite run`（零 GPU 纯 CPU `0.12 秒` 极速出图出蓝图），还可通过第 73 号 MCP 工具 **`bary_run`** 直接供 AI Agent 单步调用：

```bash
# 25 行瑞士精密计时表底座 -> CSG 镂空 + 40 齿渐开线齿轮 + 游丝 + 钱币纹车削表圈
# 一键输出 STL + 3MF + 四视图 SVG 工程蓝图 + GLB + HTML + 1280x720 96 SPP Metal GPU 渲染图（~2.7s！）
bary-mcp run -f examples/showcase_chronometer.bary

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

## `v2.0.0` 核心技术能力

1. **电影级 GPU Compute 路径追踪器（`wgpu` WGSL Compute）**：
   - **完整 2D PBR 图像纹理管线**：WGSL 路径追踪器全面支持 Albedo（sRGB→线性解码）、切线空间法线贴图、Metallic-Roughness 与自发光 4 槽纹理采样 + `AlphaMode::Mask` 镂空与 `AlphaMode::Blend` 半透明，无缝融合 3D 程序化材质（`CarbonFiber`、`WaterRipples`、`GenevaStripes`、`Travertine`、`NeroMarble`、`WetAsphalt` 等）。
   - **严苛物理光学标定**：Principled BSDF v2 + Kulla-Conty/Turquin 多散射 GGX、首跳主玻璃确定性 Fresnel 反射/折射分裂、仅折射路径 RGB 光谱色散、`+4` 玻璃独立透射弹跳预算、介质感知 Beer-Lambert 透明阴影、光通量守恒面光源 `spread`、1:1 Nishita 物理大气、R2 QMC 采样、5 级 SVGF + À-Trous 时空降噪与 Blender 标定 **AgX Punchy**。
   - **Apple Silicon / Vulkan 极致吞吐架构**：12-Bin SAH BVH2、FMA 无寄存器溢出 WGSL 遍历、半带宽 48B 三角加载与单 `CommandEncoder` 批提交。
2. **工业级 CAD、CSG 与 3D 打印多格式 I/O**：
   - **只读 BSP `f64` 精确 CSG 布尔引擎**：AABB 空间隔离 + T-junction 边界缝合 + 2D 耳切共面顶点简化（顶点数暴降 **49.6%**，3 阶布尔提速 **36%**）。
   - **5 大精密钟表与机械 CAD 原生原语**：`Lathe`（带钱币纹滚花）、`SplineLoft`（Catmull-Rom G2 多截面放样）、`InvoluteGear`（渐开线镂空齿轮）、`HelicalSpring`（平面游丝/螺旋弹簧）、`FacetedBlade`（钻石切面表针）以及无鼓包精确物理 `BeveledBox`。
   - **全栈工业格式**：水密 **Binary/ASCII STL**、**3MF** Core Spec 1.2.3（OPC/ZIP 含 `<basematerials>`）、**四视图带标注 SVG 工程蓝图**、**glTF 2.0**（`.glb`/`.gltf` 含 4 槽 PBR 纹理、网格实例化与 `u16` 索引）、**Pixar OpenUSD**（`.usda`）、**Wavefront OBJ**、透明 `gzip` 压缩 **`.barys`**（体积缩小 **23.4×**）、无损 **`bary.scene.v1` JSON IR** 与 **`< 40 KB` 单文件 Bary Web HTML**。
3. **AI 原生架构（73 个确定性 MCP 工具 + `Bary-Pipe`）**：
   - **`Bary-Pipe` 声明式管道（`bary_run` 第 73 号 MCP 工具 + CLI `run`）**：一条脚本串联建模、内联 CSG、语义对齐（`| place(on="$base.top")`）、环形/线性阵列、布光、审计、多格式导出与渲染。
   - **单一命令总线 + CoW 快照池 + `$alias` 批处理**：支持 `$alias` 跨指令引用的原子 `scene_batch`、`dry_run`、异常回滚、防环防 NaN 校验以及 Copy-on-Write 内存高效撤销栈。
   - **自主几何与视觉闭环 QA**：6 通道像素对齐 AOV、装配体感知 `ai_audit_scene` 与单事务 `ai_autofix_scene`。

---

## 8 Crate 无环 Rust 工作区（126 项自动化测试 · 零警告）

完整依赖拓扑与三层 Open-Core 治理边界详见 [`ARCHITECTURE.md`](./ARCHITECTURE.md)。

```text
bary-math     -> SIMD 向量/矩阵/四元数、有限值/TRS 守卫、AABB、Ray、wgpu [0,1] 投影（6 项测试）
bary-geo      -> 基础图元、5 大工业 CAD 原语、12-Bin SAH BVH2、HalfEdgeMesh、f64 CSG、雕刻、几何节点、物理（33 项测试）
bary-scene    -> 稳定 ID 防环场景图、Principled BSDF v2 + 2D PBR 纹理 + 程序材质、动画与骨骼（6 项测试）
bary-command  -> 单一命令总线、CoW 快照池、$alias 原子批处理、有界 Undo/Redo、gzip .barys 持久化（15 项测试）
bary-io       -> STL、3MF、四视图 SVG 蓝图、CPU 棚拍渲染器、glTF 2.0（4 槽 PBR）、OpenUSD、OBJ、BarySceneIR v1、Web HTML（28 项测试）
bary-render   -> wgpu 4x MSAA PBR 视口、WGSL Compute 电影级路径追踪器（2D 纹理 + SVGF + AgX）、9 着色器 Naga 校验（21 项测试）
bary-mcp      -> JSON-RPC 2.0 MCP 服务（stdio + 可选 HTTP）、73 工具、Bary-Pipe DSL、bary-lite (2.18 MiB) & bary-mcp (3.74 MiB)（17 项测试）
bary-app      -> winit + egui_dock 原生桌面工作台（bary-studio，12.45 MiB）、内置 MCP HTTP 服务与无头 CLI
```

---

## 从源码构建与验证

```bash
# 构建三档极致优化 Release 二进制
cargo build --profile release-lite -p bary-mcp --no-default-features --bin bary-lite
cargo build --profile release-lite -p bary-mcp --no-default-features --features gpu --bin bary-mcp
cargo build --release --bin bary-studio

# 运行零 GPU 纯 CPU 测试 + 全工作区 GPU/Naga 测试（共 126 项，0 警告）
RUSTFLAGS="-D warnings" cargo test -p bary-mcp --no-default-features
RUSTFLAGS="-D warnings" cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 启动原生桌面工作台（含实时 MCP 服务）
./target/release/bary-studio --mcp-port 3721

# 复现 30 秒端到端杀手级演示
cargo run --release --example killer_demo_30s
```

---

## 开源许可与三层 Open-Core 治理

Bary Studio 采用**三层 Open-Core 与双许可**体系（详见 [`ARCHITECTURE.md`](./ARCHITECTURE.md)）：
- **第一层 Open-Core 核心引擎与协议标准**（`bary-math`、`bary-geo`、`bary-scene`、`bary-command`、`bary-io`、`bary-mcp`）：永久采用宽松的 **[MIT](./LICENSE) OR Apache-2.0** 双许可。
- **商业 / OEM 许可与企业级扩展**：详见 [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md)。

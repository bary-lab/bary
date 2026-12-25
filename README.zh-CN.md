# Bary Studio `v1.0.0`

**AI 原生、Headless 优先的纯 Rust 3D 创作引擎与桌面工作台——基于 `wgpu`（Apple Metal / Vulkan / DX12）与 `egui_dock` 构建，内置电影级 GPU Compute 路径追踪器（Apple M1 Metal 同机对标 Blender 5.3.1 Cycles 实测快 `2.59×–3.73×`）、72 个确定性 MCP 工具、`verify-3d` 自动质检与一键修复、无损 `bary.scene.v1` 跨仓场景中间表示，以及 `< 40 KB` 单文件交互式 [Bary](https://github.com/bary-lab/bary) Web HTML 导出。**

[English README](./README.md) · [`v1.0.0` 发布说明](./docs/RELEASE_NOTES_v1.0.0.md) · [架构与 Open-Core 治理](./ARCHITECTURE.md) · [变更日志](./CHANGELOG.md) · [商业许可](./LICENSE-COMMERCIAL.md) · [贡献指南](./CONTRIBUTING.md) · [安全策略](./SECURITY.md)

> **[Bary Lab](https://github.com/bary-lab) 生态成员** — 在 **Bary Studio**（`18.86 MiB` 原生 Rust 单二进制）中用 AI 完成创作与光追，通过标准 `bary.scene.v1` 无损交付至 [**Bary**](https://github.com/bary-lab/bary) WebGPU 运行时。

---

## `v1.0.0` 正式版核心亮点

- **生产级零警告质量门禁**：全工作区 8 个 Crate、所有示例与测试通过 `cargo clippy --workspace --all-targets -- -D warnings`（**0 警告**），累计 **103 项自动化测试** 100% 通过（覆盖 50,000+ 三角面 BVH 压测、320+ 步混合 Undo/Redo 混沌压测、55+ 畸形 JSON-RPC 2.0 混沌套件、以及真实 Metal GPU 下 9 个 WGSL 着色器 Naga 校验）。
- **可复现 30 秒杀手级演示（`killer_demo_30s`）**：程序化构建工业机械臂展示底座（故意植入穿模与悬空缺陷）→ `ai_audit_scene` 精准检出（`82/100`）→ `ai_autofix_scene` 单事务自动修复（`100/100`）→ `BaryRenderer` 真实 Metal GPU `1280×720` 4× MSAA 渲染 → 同步导出 `bary.scene.v1` JSON + `.glb` + `19.93 KB` 单文件交互式 Bary Web HTML——Apple M1 实测端到端总耗时仅 **`0.981 秒`**。
- **72 个确定性结构化 MCP 工具**：严格遵循 JSON-RPC 2.0 错误码规范（`-32700` / `-32600` / `-32601` / `-32602`），提供原子事务 `scene_batch`（支持 `dry_run` 与失败回滚）、可控内存上限 Undo/Redo（默认 `200` 步）、`ai_audit_scene`、`ai_autofix_scene`、`export_bary_ir`、`import_bary_ir`、`export_bary_web_html`。
- **双平台 GitHub Actions CI**：新增 [`.github/workflows/ci.yml`](./.github/workflows/ci.yml)，在 Linux 与 macOS 上自动执行全目标编译检查、零警告 Clippy、无头核心单测、macOS Metal GPU 全量测试与 release 构建。

---

## 一键复现 30 秒杀手级演示（Apple M1 Metal 实测）

单条命令即可复现完整的「程序化建模 → AI 质检 → AI 自动修复 → GPU 渲染 → 多格式导出」闭环（产物默认写入系统临时目录或 `--out <DIR>`，不污染仓库）：

```bash
cargo run --release --example killer_demo_30s
```

本机实测指标（`v1.0.0`，Apple M1 8 核 Metal GPU）：

| 流水线阶段 | 实测耗时与产物指标 |
| :--- | :--- |
| **1. 构建工业机械臂展示底座**（`8 实体, 1,700 三角面`，含预设穿模 + 悬空校准块） | `0.81 ms` |
| **2. Headless Metal GPU 上下文初始化**（`Apple M1 / Metal`） | `952.81 ms` |
| **3. `ai_audit_scene` 自动质检**（检出 `overlap` 含 MTV 分离向量 + `floating` 含落地差值） | `0.50 ms` · 评分 **`82/100`** |
| **4. `ai_autofix_scene` 自动修复**（单步可撤销事务分离穿模并落地校准块） | `1.25 ms` · 评分 **`82 → 100/100 (+18)`** |
| **5. `BaryRenderer` 4× MSAA PBR 渲染**（`1280×720` + PNG 编码） | GPU 渲染 **`9.80 ms`**（含 `103.5 KB` PNG 写入共 `18.38 ms`） |
| **6. 三格式无损导出**（`bary.scene.v1` + `.glb` + Bary Web HTML） | 合计 **`6.55 ms`**：<br>• `pedestal_scene.bary.json`：**`11,412 B`**（`11.14 KB`）<br>• `pedestal_scene.glb`：**`67,152 B`**（`65.58 KB`）<br>• `pedestal_showcase.html`：**`20,408 B`**（`19.93 KB`，远低于 `40 KB` 预算） |
| **端到端总墙钟耗时** | **`980.80 ms`（`0.981 s`）** |

---

## 同机 A/B 性能对标：Bary Studio vs Blender 5.3.1 Cycles（Apple M1 Metal GPU）

全部测试在同一台 **Apple M1（8 核 Metal GPU）** 上使用完全相同的 `.glb` 资产、相机参数、物理对等面光源与材质、同等 `1280×720` 分辨率与 SPP，均启用 **AgX Punchy** 与各自原生 GPU 降噪（Blender 仅记录预热后稳态耗时）。详见 [`benchmarks/BENCHMARK_REPORT.md`](./benchmarks/BENCHMARK_REPORT.md)。

| 对标场景（`1280×720` · 完全相同 `.glb`） | 采样与光源 | **Blender 5.3.1 Cycles (M1 Metal)** | **Bary Studio 电影引擎 (M1 Metal)** | **实测加速比** |
| :--- | :--- | ---: | ---: | ---: |
| **案例 A · 奢华商业香水棚拍** | 96 SPP · 4 盏柔光箱面光源 | `41.82s` *(首帧冷启动 188.34s)* | **`16.16s`** | **2.59× 更快** |
| **案例 B · 阳光极简建筑画廊** | 96 SPP · Nishita 物理天空 + 体积光 + SSS | `92.43s` | **`27.69s`** | **3.34× 更快** |
| **案例 C · 32 盏霓虹雨夜街景主帧** | 64 SPP · **32 盏面光源** + 体积雾 | `46.45s` | **`13.04s`** | **3.56× 更快** |
| **案例 C · 60 帧 30fps 光追运镜视频** | 24 SPP/帧 · **32 盏面光源** | `18.56s / 帧` *(共 18.6 分钟)* | **`4.97s / 帧`** *(实跑 4.99 分钟)* | **3.73× 更快** |

### 并排视觉对比与 6 通道 AOV 输出

![案例 A：Blender 5.3.1 Cycles vs Bary Studio — 奢华商业香水棚拍](./docs/assets/ab_case_a_perfume.png)

![案例 B：Blender 5.3.1 Cycles vs Bary Studio — 阳光极简建筑画廊](./docs/assets/ab_case_b_archviz.png)

![案例 C：Blender 5.3.1 Cycles vs Bary Studio — 32 盏霓虹雨夜街景](./docs/assets/ab_case_c_cyberpunk.png)

![Bary Studio — 6 通道像素对齐 AOV 总览](./docs/assets/aov_ai_director_sheet.png)

| 实时 Metal 光追工作台 | 可视化几何节点编辑器 | 刚体 / XPBD 布料仿真与 LBS 骨骼绑定 |
| :---: | :---: | :---: |
| ![Bary Studio Workbench PathTrace](./docs/assets/preview_workbench_pathtrace.png) | ![Bary Studio Geometry Nodes](./docs/assets/preview_workbench_geonodes.png) | ![Bary Studio Physics and Rigging](./docs/assets/preview_physics_rig_cloth.png) |

---

## 核心技术能力

1. **电影级 GPU Compute 路径追踪器（`wgpu` WGSL Compute）**：
   - Principled BSDF v2（GGX 高光、带全内反射 TIR 保护的介质玻璃折射与 RGB 光谱色散、Beer-Lambert 体积吸收、清漆、丝绒 Sheen、次表面散射、程序化 3D 微凹凸）。
   - 功率加权光源 CDF + RIS 多光源蓄水池重采样 + NEE/MIS、物理矩形/圆盘面光源、Nishita 物理大气与 HDRI IBL、非均匀体积雾/丁达尔光束、物理景深光圈。
   - IEEE-754 NaN/Inf 免疫的 **SVGF 时空复用 + 方差引导 À-Trous 降噪**、间接光萤火虫钳制、物理 HDR Bloom 与 **AgX Punchy** 电影色调映射。
2. **工业级加固几何、物理仿真与多格式 I/O**：
   - 4× MSAA 实时 PBR 视口、非流形防御型 Half-Edge 半边网格建模、`f64` 共面加固精确 CSG 布尔运算、Rayon 多核高精度雕刻、可视化 DAG 几何节点与程序化着色器节点、关键帧时间轴、LBS 骨骼蒙皮、NaN 免疫刚体与 XPBD 布料解算。
   - 双向无损 **`BarySceneIR v1`（`bary.scene.v1`）**、`< 40 KB` 单文件 **Bary Web HTML**、负缩放行列式守恒的 **glTF 2.0（`.glb`/`.gltf`）**（支持 `accessor.sparse` 与 KHR 材质扩展）、支持凹多边形耳切法的 **Pixar OpenUSD（`.usda`）** 与 **Wavefront（`.obj`）**、以及 `.barys` 工程快照。
3. **AI 原生架构（72 个确定性 MCP 工具）**：
   - **Headless 优先 + 单一命令总线（`CommandEngine`）**：告别脆弱的 `bpy.context` 脚本；稳定实体/材质/光源/相机 ID；`scene_batch` 原子事务（支持 `dry_run`、异常全回滚、层级环检测、非有限变换拦截与有界撤销栈）。
   - 内置 3D 空间推理（包围盒、MTV 穿透分离向量、悬空落地差值、相对摆放）、2×2 四视图与 6 通道像素对齐 AOV 反馈、自主 `ai_audit_scene` 与一键 `ai_autofix_scene`。
   - 双模式传输：无头 GPU 模式（`bary-studio mcp --stdio`）与实时桌面桥接模式（`bary-studio mcp --stdio --connect http://127.0.0.1:3721/mcp`）。

---

## 8 Crate 无环工作区架构

完整依赖图、安全不变量与三层 Open-Core 治理边界详见 [`ARCHITECTURE.md`](./ARCHITECTURE.md)。

```text
bary-math     -> SIMD 向量/矩阵/四元数、有限值/TRS 守卫、AABB、Ray、wgpu [0,1] 投影（6 项测试）
bary-geo      -> 参数化图元、SAH BVH2、HalfEdgeMesh、f64 CSG 布尔、Rayon 雕刻、几何节点、刚体/XPBD 物理（30 项测试）
bary-scene    -> 稳定 ID 防环场景图、Principled BSDF v2 + AlphaMode、光源/相机、动画与 LBS 骨骼（6 项测试）
bary-command  -> 确定性单一命令总线、原子批处理 + dry_run、有界 Undo/Redo、快照与 .barys 持久化（10 项测试）
bary-io       -> BarySceneIR v1 (bary.scene.v1)、<40 KB Bary Web HTML、glTF 2.0、OpenUSD、OBJ（23 项测试）
bary-render   -> wgpu 4x MSAA PBR 视口、Gizmo、四视图、零 NaN WGSL 光追器、SVGF + A-Trous、AgX（12 项测试）
bary-mcp      -> 规范 JSON-RPC 2.0 MCP 服务（stdio + HTTP）、72 个工具、ai_audit_scene 与 ai_autofix_scene（16 项测试）
bary-app      -> winit + egui_dock 原生桌面工作台（18.86 MiB 发布二进制）、内置 MCP HTTP 服务与无头 CLI
```

---

## 快速开始

### 1. 构建 Release 二进制
```bash
cargo build --release --bin bary-studio
```

### 2. 启动原生桌面工作台（含实时 MCP 服务）
```bash
./target/release/bary-studio --mcp-port 3721
```
- **视口操作**：右键 / 中键 / Alt+左键 旋转轨道，Shift+中键/右键 平移，滚轮缩放，左键 BVH 精确拾取与 3D Gizmo 拖拽。
- **Blender 风格快捷键**：`G` 移动 · `R` 旋转 · `S` 缩放 · `Tab` 物体/编辑/雕刻模式 · `W` 线框 · `F` 聚焦 · `1/3/7` 前/右/顶视图 · `Space` 播放/暂停 · `Cmd+Z` / `Cmd+Shift+Z` 撤销/重做。
- **实时 GPU 光追**：点击顶部工具栏 **`★ PathTrace`** 即可在视口内直接进行渐进式 Metal/Vulkan/DX12 计算路径追踪。

### 3. 无头 CLI 渲染与离线 GPU 路径追踪
```bash
# 实时 4× MSAA PBR 2×2 四视图渲染
./target/release/bary-studio render --output studio_quad.png --width 1280 --height 720 --quad-view

# 原生 GPU Compute 电影级路径追踪（64 SPP + SVGF/À-Trous 降噪）
./target/release/bary-studio pathtrace --output studio_pt.png --width 1280 --height 720 --samples 64
```

### 4. 接入 AI Agent（Antigravity / Claude Desktop / Cursor）
参考 [`examples/mcp_configs/antigravity_claude_cursor.json`](./examples/mcp_configs/antigravity_claude_cursor.json)：
- **无头 GPU 模式**：`bary-studio mcp --stdio`
- **桌面实时联动模式**：先启动 `bary-studio --mcp-port 3721`，再连接 `bary-studio mcp --stdio --connect http://127.0.0.1:3721/mcp`。

---

## 验证、示例与基准复现

```bash
# 全工作区严格零警告 Clippy 检查
cargo clippy --workspace --all-targets -- -D warnings

# 运行全部 103 项自动化测试（含真实 Metal GPU 与 WGSL Naga 校验）
cargo test --workspace

# 运行可复现 30 秒端到端杀手级演示（Apple M1 实测 < 1 秒）
cargo run --release --example killer_demo_30s

# 运行 AI Cinema Director MCP 示例（无头 GPU 工作流 + 6 通道 AOV）
python3 examples/03_ai_cinema_director_mcp.py

# 复现三大电影级场景对标 Blender Cycles
cargo run --release -p bary-app --example cinema_benchmarks -- all
blender --background --python benchmarks/render_blender_cycles.py -- all 6
python3 benchmarks/make_ab_showcase.py
```

---

## 开源许可与三层 Open-Core 治理

Bary Studio 采用**三层 Open-Core 与双许可**体系（详见 [`ARCHITECTURE.md`](./ARCHITECTURE.md)）：
- **第一层 Open-Core 核心引擎与协议标准**（`bary-math`、`bary-geo`、`bary-scene`、`bary-command`、`bary-io`、`bary-mcp`）：永久采用宽松的 **[MIT](./LICENSE) OR Apache-2.0** 双许可。
- **商业 / OEM 许可与企业级扩展**：详见 [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md)。

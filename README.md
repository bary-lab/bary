# Prism3D — 高性能 AI 原生 3D 创作引擎与工作台

**Prism3D** 是一款从零用纯 **Rust + `wgpu`（Apple Silicon Metal / Vulkan / DX12）+ `egui_dock`** 打造的现代 3D 创作引擎与原生桌面工作台，聚焦两大核心目标：
1. **原生 GPU 级创作性能**：覆盖实时 4× MSAA PBR 视口、半边网格（Half-Edge）拓扑建模、CSG 布尔运算、Rayon 多核高面数雕刻、可视化程序几何节点、原生 **WGSL Compute GPU 路径追踪渲染器（对标 Cycles）+ À-Trous 边缘保持降噪**、关键帧动画、自动权重骨骼蒙皮与刚体/XPBD 布料物理仿真。
2. **全方位超越 Blender 插件式的原生 AI / MCP 控制体验**：内置 **61 个确定性 MCP 工具**（零 `bpy.context` 隐式状态污染、显式稳定 ID、原子批处理事务 + `dry_run` 回滚、单步 Undo 聚合、3D 空间推理防穿模/防悬空、2×2 四视图与多通道 GPU 视觉反馈、AI 自主质量审计 `ai_audit_scene`），同时支持 **Headless 无头 GPU 模式** 与 **Live 桌面视口实时联动**。

---

## 架构概览（8-Crate 单向无环 Workspace）

```text
prism-math     -> SIMD 向量/矩阵/四元数、TRS、AABB、Ray、wgpu [0,1] 投影
prism-geo      -> 参数化原语、SAH BVH2、HalfEdgeMesh、CSG 布尔、多核雕刻、GeoNodeGraph、刚体/XPBD 布料
prism-scene    -> 稳定 ID 场景图、PBR 材质与 ShaderNodeGraph 烘焙、光照/相机、AnimationState、SkeletonRig (LBS)
prism-command  -> 唯一确定性命令总线、原子批处理 + dry_run、Undo/Redo 栈、命名快照、.prism 项目持久化
prism-io       -> glTF 2.0 (.glb/.gltf)、Wavefront (.obj)、Pixar OpenUSD (.usda) 双向读写
prism-render   -> wgpu 4x MSAA PBR 实时引擎、阴影、天空/IBL、无限网格、Gizmo、四视图、WGSL Compute 路径追踪与降噪
prism-mcp      -> 原生 JSON-RPC 2.0 MCP Server (stdio + Streamable HTTP)、61 个结构化工具、AI 场景审计
prism-app      -> winit + egui_dock 原生桌面工作台、实时内嵌 MCP HTTP 服务、stdio-to-HTTP 桥接与离线渲染 CLI
```

---

## 快速上手

### 1. 构建 Release 版
```bash
cargo build --release --bin prism3d
```

### 2. 启动原生桌面工作台（同时内置 Live MCP 服务）
```bash
./target/release/prism3d --mcp-port 3721
```
- **视口操控**：右键/中键/Alt+左键轨道旋转，Shift+中键/右键平移，滚轮缩放，左键 BVH 精准拾取与 3D Gizmo 拖拽。
- **Blender 兼容快捷键**：`G` 移动 / `R` 旋转 / `S` 缩放 / `Tab` 切换 Object↔Edit↔Sculpt 模式 / `W` 线框叠加 / `F` 聚焦选中 / `1/3/7` 前/右/顶视图 / `Space` 播放动画 / `Cmd+Z` / `Cmd+Shift+Z` 撤销重做。
- **实时 GPU 路径追踪**：点击顶部工具栏 **`★ PathTrace`** 即可在视口内体验渐进式 Metal Compute 路径追踪与实时降噪。

### 3. 命令行离线渲染 & GPU 路径追踪
```bash
# 实时 PBR 2x2 四视图渲染
./target/release/prism3d render --output studio_quad.png --width 1280 --height 720 --quad-view

# 原生 Metal Compute GPU 路径追踪（64 SPP + À-Trous 降噪）
./target/release/prism3d pathtrace --output studio_pt.png --width 1280 --height 720 --samples 64
```

### 4. 接入 AI Agent（Antigravity / Claude Desktop / Cursor）
配置文件见 [`examples/mcp_configs/antigravity_claude_cursor.json`](examples/mcp_configs/antigravity_claude_cursor.json)：
- **无头 GPU 模式**：`prism3d mcp --stdio`（后台独立运行，无需打开窗口即可调用 Metal GPU 渲染与建模）。
- **Live 桌面联动模式**：先启动桌面工作台 `prism3d --mcp-port 3721`，再用 `prism3d mcp --stdio --connect http://127.0.0.1:3721/mcp` 连接，AI 的每一步建模、雕刻、材质与物理操作都会**毫秒级实时显示在你的桌面 3D 视口中**！

---

## 示例代码

1. **AI 完整全流程创作示例（Headless MCP）**：
   ```bash
   python3 examples/01_ai_architectural_showcase.py
   ```
   自动演示原子批处理、几何节点神庙、半边倒角底座、CSG 布尔雕刻、程序大理石贴图、零穿模空间对齐、`ai_audit_scene` 质量体检、64 SPP GPU 路径追踪出图与 `.glb` / `.usda` 导出。

2. **AI 实时导演脚本（驱动正在运行的原生桌面工作台）**：
   ```bash
   ./target/release/prism3d --mcp-port 3721 &
   python3 examples/02_live_workbench_director.py
   ```

3. **Rust 原生 SDK 与性能基准示例**：
   ```bash
   cargo run --release --example rust_sdk_pathtrace
   ```

---

## 测试验证
```bash
cargo test --workspace
```
全部单元测试覆盖数学/变换、SAH BVH 射线检测、事务回滚/Undo-Redo、glTF/OBJ/OpenUSD 双向读写、Half-Edge 欧拉公式不变量、CSG 布尔体、高面数并行雕刻、几何节点环检测、Metal PBR 与 Compute 路径追踪出图、关键帧插值、LBS 骨骼蒙皮以及刚体与 XPBD 布料物理仿真。

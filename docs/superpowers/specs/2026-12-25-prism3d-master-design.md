# Prism3D — 高性能 AI 原生 3D 创作引擎与工作台总体设计规格书

- **日期**：2026-12-25
- **工作区路径**：`/Users/opay-20260168/Documents/trae_projects/my/prism3d`
- **目标平台**：原生桌面应用（首选 Apple Silicon macOS / Metal，通过 `wgpu` 无缝跨平台至 Vulkan / DX12），同时原生支持无头 CLI/MCP GPU 离屏运行模式
- **语言与核心技术栈**：Rust Workspace + `wgpu` + `winit` + `egui` / `egui_dock` + `glam` + `rayon` + `tokio` / `axum` + 原生 JSON-RPC 2.0 MCP Server

---

## 1. 产品定位与核心原则

**Prism3D** 是一款性能对标 Blender 关键工作流、并将 **AI 自主操控作为内核一等公民** 的现代纯 Rust 3D 创作引擎与桌面工作台。

### 核心架构铁律
1. **Headless-First（内核彻底无头化）**：场景图、几何/拓扑内核、命令总线、物理与动画、甚至 `wgpu` 离屏渲染与 GPU 路径追踪全部不依赖窗口或 UI，可在纯 CLI/MCP 进程中以本机 GPU 全速运行与自动化测试。
2. **单一状态变更通道（Single Command Bus）**：桌面工作台交互（Gizmo 拖拽、面板编辑、快捷键）、外部 MCP Agent、内置脚本全部通过 `prism-command` 的确定性命令与原子事务变更场景，天然获得全链路 Undo/Redo、快照回滚与 Live 同步。
3. **全方位超越 Blender MCP 的 AI 协议**：
   - 显式稳定 `EntityId` / `MaterialId` / `LightId` / `CameraId`（零 `bpy.context` 隐式状态污染）。
   - 原子批处理事务（`scene_batch`）+ 预检模式（`dry_run`）+ 出错自动整体回滚 + 单条 Undo 聚合。
   - 双模同步：桌面端实时内置本地 MCP HTTP/SSE 服务（同时提供 stdio 桥接模式），AI 调用立即驱动 Live 3D 视口刷新；也可无头 `prism3d mcp --stdio` 独立运行。
   - 原生 3D 空间推理（包围盒、距离、射线、穿模/悬空检测、语义相对贴合摆放）与多视角/多通道视觉反馈（PBR、线框、法线、深度、ID 与一键 2×2 四视图拼图直接返回 MCP Image）。
4. **数据导向与零拷贝 GPU 管线**：网格顶点采用紧凑 POD 结构体与增量脏区上传；BVH 加速结构在 CPU 拾取/雕刻与 GPU 路径追踪间共享统一数据结构布局。

---

## 2. Workspace 模块分层与职责边界

采用严格单向无环的 8-Crate Rust Workspace：

| Crate | 核心职责 | 允许依赖的内部 Crate |
| :--- | :--- | :--- |
| `prism-math` | SIMD 向量/矩阵/四元数（封装 `glam`）、TRS 分解、AABB/OBB、Ray/Plane/Frustum、空间相交与距离算法 | 无 |
| `prism-geo` | 参数化原语、索引三角网格 `TriMesh`、SAH BVH 加速结构；阶段 2 扩展 `HalfEdgeMesh` 拓扑编辑、CSG 布尔、高面数雕刻引擎与 `GeoNodeGraph` 程序几何 | `prism-math` |
| `prism-scene` | 无头场景容器 `Scene`（稳定 ID 分配、父子层级脏标记世界变换缓存、实体/材质/灯光/相机/语义标签）；阶段 3 扩展 `ShaderNodeGraph`；阶段 4 扩展 `AnimationClip`、`Skeleton`、`PhysicsConfig` | `prism-math`, `prism-geo` |
| `prism-command` | 确定性命令枚举 `Command`、原子事务 `CommandBatch`、`dry_run` 预检、可逆 Undo/Redo 栈、命名检查点快照、场景 Diff、`.prism` 工程文件读写 | `prism-math`, `prism-geo`, `prism-scene` |
| `prism-io` | 工业资产互操作：glTF 2.0 (`.glb` / `.gltf`) 与 Wavefront `.obj` 完整导入导出；阶段 3 扩展 OpenUSD (`.usda`) 文本读写与 PBR 贴图打包 | `prism-math`, `prism-geo`, `prism-scene` |
| `prism-render` | 原生 `wgpu` 双引擎 GPU 渲染器（Live 窗口 Surface + Headless 离屏渲染 PNG/Base64）：阶段 1 实现 PBR 实时管线、阴影、程序天空/IBL、MSAA、无限网格、AOV 调试通道、2×2 四视图与 3D Gizmo；阶段 3 叠加 WGSL Compute GPU 路径追踪器 + À-Trous 降噪 | `prism-math`, `prism-geo`, `prism-scene` |
| `prism-mcp` | 原生 MCP Server（JSON-RPC 2.0 over `stdio` 与 Streamable HTTP/SSE + Live 状态共享总线），涵盖全部 4 阶段结构化 3D/空间/视觉/拓扑/光追/动画/物理/AI 审计工具 | `prism-math`, `prism-geo`, `prism-scene`, `prism-command`, `prism-io`, `prism-render` |
| `prism-app` | 原生桌面工作台（`winit` + `egui` + `egui_dock`）与统一 CLI 入口（桌面启动、内置 Live MCP 服务、`mcp --stdio` 无头服务、离线渲染与录帧 CLI） | 全部内部 Crate |

---

## 3. 分阶段详细规格

### 阶段 1：核心引擎、实时 PBR 视口、桌面工作台与原生 MCP 底座

#### 3.1 场景与数据模型 (`prism-scene` & `prism-geo` v1)
- **稳定标识符**：`EntityId(u64)`、`MaterialId(u64)`、`MeshId(u64)`、`LightId(u64)`、`CameraId(u64)`、`TextureId(u64)`，单调递增永不复用，支持按 `name` 或 `tags` 检索。
- **变换层级**：每个实体包含局部 `Transform { translation, rotation (Quat), scale }`、父节点 `Option<EntityId>`、可见性、锁定态与自定义 `metadata`（JSON 键值对，便于 AI 写入语义描述）；脏标记传播按拓扑序计算世界矩阵与世界 AABB。
- **8 种参数化原语**：`Cube`、`UvSphere`、`IcoSphere`、`Cylinder`、`Cone`、`Torus`、`Plane`、`Capsule`，全部生成精确法线、切线与 UV 坐标，并支持参数化分段数。
- **空间推理引擎**：
  - 每个网格自动维护 SAH BVH（Bounding Volume Hierarchy），支持精确世界空间射线相交（返回命中实体、三角形索引、世界交点、法线、距离）。
  - 精确表面包围盒测量、两实体间最小距离估算、**穿模检测（Overlap Audit）** 与 **语义相对摆放求解器**（`on_top_of`、`under`、`left_of`、`right_of`、`in_front_of`、`behind`、`align_ground`、`center_on`、`look_at`，自动按真实 AABB 消除穿模与悬空）。

#### 3.2 命令总线与原子事务 (`prism-command`)
- 所有写操作均实现可序列化的 `Command` 与精确逆操作记录（状态快照或逆命令），支持：
  - `execute(cmd)` / `execute_batch(commands, label, dry_run)`：批处理中任何步骤校验失败（ID 不存在、形成父子环、非法参数）时原子回滚到执行前状态，返回精确失败步骤索引与结构化错误码。
  - `undo()` / `redo()`（默认深度 200 步，支持批处理聚合为单步撤销）。
  - `create_snapshot(name)` / `restore_snapshot(name)`：允许 AI 在探索多种构图/材质方案时自由分支回退。
  - `.prism` 工程文件：完整序列化场景树、网格、材质、灯光、相机、节点图、动画与物理配置。

#### 3.3 `wgpu` 实时 PBR 渲染管线 (`prism-render` v1)
- **后端**：`wgpu` 原生直通 macOS Metal（自动启用 `HIGH_PERFORMANCE` 适配器），同时构建 `OffscreenRenderer`（Headless 离屏渲染到 `Rgba8UnormSrgb` 纹理并拷贝回 CPU 编码 PNG）与 `SurfaceRenderer`（高帧率桌面视口）。
- **实时 PBR 着色（WGSL）**：
  - Cook-Torrance GGX 微表面 BRDF（Metallic-Roughness 工作流）：支持 `base_color`、`metallic`、`roughness`、`emissive`、`ior`、`transmission`（透射/玻璃近似）、`clearcoat`、`alpha_mode` 及 Albedo/Normal/Roughness-Metallic 纹理贴图。
  - 灯光系统：多光源 Uniform/Storage Buffer（最多 64 盏动态光源：Directional、Point、Spot），主方向光配备 **2048×2048 PCF 软阴影 Shadow Map**（带法线偏移防阴影痤疮）。
  - 环境光照：程序化物理天空盒（支持太阳方向、地平线/天顶散射、曝光控制）+ 近似三层半球/反射 IBL，开箱即有媲美影棚的默认观感。
  - 后处理与抗锯齿：4× MSAA、ACES Filmic 色调映射、sRGB 正确色彩空间转换。
  - 编辑器辅助层：抗锯齿无限地面网格（带 X 红 / Z 蓝主轴线）、选中物体轮廓高亮 / 线框叠加、**交互式 3D Transform Gizmo**（移动箭头、旋转圆环、缩放手柄，支持轴高亮与屏幕空间恒定大小）。
  - 多通道调试与 AI 视觉输出：`Pbr`、`Wireframe`、`Normals`、`Depth`、`EntityId`（用于精确像素级拾取或语义分割）、`Unlit`；支持一键生成带视角标签的 **2×2 四视图拼图（Perspective / Front / Right / Top）**。

#### 3.4 资产互操作 (`prism-io` v1)
- **glTF 2.0 (`.glb` / `.gltf`)**：导入导出节点层级、三角网格（位置/法线/UV/索引）、PBR 材质参数与嵌入贴图。
- **Wavefront `.obj`**：导入导出多组网格、法线、UV 与基础 `.mtl` 材质。

#### 3.5 原生桌面工作台 (`prism-app`)
- 基于 `winit` + `egui` + `egui_dock` 构建专业深灰 DCC 主题（参考 Blender 深色高对比审美，自定义清晰排版与图标）：
  - **可自由拖拽停靠的 Dock 布局**：中央 3D 主视口、左侧/右上场景大纲树（Outliner，支持层级树、可见性切换、搜索、新建原语/灯光/相机）、右侧属性检视器（Inspector：Transform 精确数值滑块、PBR 材质预览与参数滑块、灯光/相机属性）、底部/侧边 AI MCP 实时活动与命令历史面板、顶部主菜单与工具栏（渲染模式切换、Gizmo 模式 `G/R/S`、局部/世界坐标切换、Undo/Redo、快速保存/导出、内置 Live MCP 地址与连接状态指示灯）。
  - **Blender 友好视口操控**：中键/Alt+左键轨道旋转、Shift+中键/Alt+右键平移、滚轮缩放、左键 BVH 射线拾取物体、拖拽 Gizmo 实时变换并在释放时提交单条 Undo 命令、快捷键 `G`(移动)/`R`(旋转)/`S`(缩放)/`X`或`Delete`(删除)/`F`(聚焦选中物体)/`1/3/7`(前/右/顶视图)/`Cmd+Z`/`Cmd+Shift+Z`。
  - **实时性能监控 HUD**：FPS、帧耗时（ms）、Draw Calls、场景总顶点数/三角面数、GPU 后端型号（如 Apple M1 Metal）。

#### 3.6 原生 MCP Server (`prism-mcp` v1)
- 完整实现 **MCP 2025-03-26 / 2024-11-05 JSON-RPC 2.0 规范**（`initialize`, `notifications/initialized`, `tools/list`, `tools/call`, `resources/list`, `resources/read`）。
- **双传输通道**：
  1. `stdio` 模式（`prism3d mcp --stdio`）：纯无头启动或通过 `--connect http://127.0.0.1:3721` 代理直连正在运行的桌面工作台！
  2. 内置 **Streamable HTTP / JSON-RPC Server**（桌面启动默认监听 `127.0.0.1:3721`，可通过 `--mcp-port` 配置），使用 `Arc<Mutex<EngineState>>` + 通知信号驱动工作台下一帧立即重绘，且离屏渲染请求由工作台共享的 `wgpu::Device` 零拷贝执行！
- **阶段 1 完整工具集（30 个结构化工具）**：
  - `scene_summary`, `scene_inspect`, `scene_batch`, `scene_undo`, `scene_redo`, `scene_snapshot`, `scene_restore`, `scene_save`, `scene_load`, `scene_clear`
  - `entity_create_primitive`, `entity_transform`, `entity_duplicate`, `entity_delete`, `entity_set_parent`, `entity_set_tags`, `entity_set_visibility`
  - `material_create`, `material_update`, `material_assign`, `material_list`
  - `light_create`, `light_update`, `light_delete`
  - `camera_create`, `camera_update`, `camera_frame_targets`
  - `spatial_bounds`, `spatial_measure`, `spatial_place_relative`, `spatial_raycast`, `spatial_check_overlap`
  - `viewport_render`（支持单视角/2×2 四视图 + 6 种着色通道 + 返回原生 MCP `image` PNG）, `io_import`, `io_export`

---

### 阶段 2：专业网格建模内核、高面数雕刻与程序化几何节点

#### 2.1 半边网格拓扑内核 (`prism-geo::half_edge`)
- 完整实现 `HalfEdgeMesh`（`Vec<HeVert>`, `Vec<HalfEdge>`, `Vec<HeEdge>`, `Vec<HeFace>`，支持任意 N-gon 多边形面与流形边界），提供 `validate_topology()` 欧拉与指针一致性自检，以及与 `TriMesh` 的高速双向转换（支持耳朵裁剪三角化与折痕锐边保留）。
- **专业拓扑建模算子（全部接入 `prism-command` 支持 Undo/Redo 与 MCP）**：
  - **元素选择**：按索引、包围盒、法线朝向、面区域生长、边环（Edge Loop）选择点/边/面。
  - **Extrude Faces（面挤出）**：支持沿法线距离或任意向量挤出，自动缝合侧面与法线。
  - **Inset Faces（内插面）**：支持厚度与深度偏移。
  - **Bevel Edges（倒角）**：支持倒角宽度与圆角段数（Segments）。
  - **Subdivide & Catmull-Clark Subdivision（细分曲面）**：经典 Catmull-Clark 迭代平滑细分，保留网格拓扑流形性。
  - **Loop Cut（环切）**、**Merge / Weld Vertices（按阈值焊接顶点）**、**Laplacian / Taubin Smooth（网格平滑）**、**Flip / Recalculate Normals**、**Mirror（对称镜像）**。
- **CSG 布尔引擎 (`prism-geo::boolean`)**：基于空间加速的精确网格裁剪与内外分类，实现 `Union`、`Difference`、`Intersection`。

#### 2.2 高面数雕刻引擎 (`prism-geo::sculpt`)
- 针对数十万至上百万顶点设计：采用 **均匀空间网格 + 分块脏区（Dirty Chunk Tracking）**，笔刷作用半径内仅遍历命中区块的顶点，利用 `rayon` 多核并行计算位移与局部法线重算，仅增量更新 GPU 顶点缓冲区对应区域。
- 内置 7 种核心笔刷：`Draw`、`Clay`、`Smooth`、`Grab`、`Inflate`、`Pinch`、`Crease`，支持自定义衰减曲线（Smooth / Sharp / Linear）、强度、半径以及 X/Y/Z 镜像对称雕刻。
- 工作台新增 **Edit Mode / Sculpt Mode** 模式切换（`Tab` 键切换对象/编辑模式），视口实时绘制点/边/面高亮与雕刻笔刷圆环。

#### 2.3 程序化几何节点系统 (`prism-geo::nodes`)
- 确定性有向无环图（DAG）求值引擎，支持输入参数缓存与增量重算。
- 内置 12+ 种程序几何节点：`Primitive`、`Transform`、`Subdivide`、`Extrude`、`DisplaceNoise`（3D Simplex/FBM 噪声置换）、`ScatterPoints`（按面积均匀在网格表面撒点）、`InstanceOnPoints`（将目标网格实例化到点云，支持随机缩放/旋转种子）、`ArrayLinear`、`ArrayRadial`、`Boolean`、`Merge`、`SetMaterial`、`GroupOutput`。
- 工作台新增 **Geometry Nodes 视觉节点编辑器面板**（支持节点拖拽、端口连线、实时参数调节与即时视口刷新），同时暴露 `geo_node_*` MCP 工具让 AI 直接拼装非破坏性程序化模型！

---

### 阶段 3：GPU Compute 路径追踪渲染器、PBR 材质节点图与 OpenUSD

#### 3.1 GPU 路径追踪引擎 (`prism-render::pathtracer`)
- 直接在 `wgpu` 上通过 **WGSL Compute Shader** 运行于 Apple M1 Metal GPU（零外部依赖，彻底规避 CPU 光追慢的问题）：
  - **GPU 场景加速结构**：CPU 构建扁平化 SAH **Linear BVH2**（节点 + 三角形 + 顶点属性 + 材质表），一次性上传为 GPU Storage Buffers，支持多物体变换。
  - **物理光照传输**：Cook-Torrance GGX 镜面重要性采样 + Cosine 半球漫反射 + Dielectric 玻璃折射/透射（菲涅尔反射 + 斯涅尔折射）+ 自发光面积光（Emissive Mesh Lights）+ 物理太阳光与大气天空采样 + 俄罗斯轮盘赌（Russian Roulette）无偏终止。
  - **渐进式累积与降噪**：每一帧输出 `accum_buffer` 增量采样（相机或场景改动自动清零重新累积），并同步导出 Albedo 与 World Normal 引导缓冲，经由 **WGSL Compute À-Trous 边缘保持小波降噪器（3~5 Pass）** 快速消除噪点，在 M1 上实现低采样（16~64 SPP）即干净的高品质光追画质。
  - **双入口**：工作台视口可直接切到 **PathTrace 实时渐进渲染模式**；MCP 新增 `pathtrace_render`（支持自定义分辨率、SPP、最大弹射深度、开启/关闭降噪并回传 PNG）。

#### 3.2 PBR 程序化材质/着色器节点图 (`prism-scene::shader_nodes`)
- 支持可视化编辑与 MCP 构建的程序材质图：`TextureCoord`、`Noise3D`、`Voronoi`、`Checker`、`Wave`、`Gradient`、`ColorRamp`、`MixColor`、`Math`、`BumpToNormal`、`PrincipledBSDF`。
- 内置多线程（`rayon`）程序纹理烘焙器，将材质节点图高速编译为高分辨率 `Albedo / Roughness / Metallic / Normal / Emissive` GPU 纹理集，同时被实时 PBR 视口与 GPU 路径追踪器直接采样！

#### 3.3 OpenUSD (`.usda`) 与完整纹理打包 (`prism-io::usd`)
- 原生纯 Rust 实现 `.usda` 文本解析器与导出器：完整支持 `Xform` 层级变换、`Mesh`（点/面顶点计数/索引/法线/ST UV）、`Material` + `UsdPreviewSurface` PBR 着色绑定、`DistantLight` / `SphereLight`、`Camera`，与 Blender / Houdini / Omniverse 无缝交换场景。
- 增强 glTF 2.0 `.glb` 导出：将程序烘焙与外部纹理完整打包进二进制 Buffer。

---

### 阶段 4：关键帧动画、骨骼蒙皮、物理仿真与 AI 自主质检闭环

#### 4.1 关键帧动画与时间轴 (`prism-scene::animation`)
- `AnimationClip` + `AnimationTrack` + `Keyframe`，支持 `Step`、`Linear` 与 `CubicBezier`（含左右控制柄）插值。
- 支持对任意实体的 `Translation / Rotation (Slerp) / Scale`、材质参数（颜色/粗糙度/自发光）、灯光强度/颜色及相机焦距/位置打关键帧。
- 工作台新增底部 **Timeline / Dope Sheet 面板**：播放/暂停（`Space`）、帧拖动、关键帧菱形标记、增删关键帧（`I` 键）、循环播放与帧率设定（24/30/60 FPS）。

#### 4.2 骨骼绑定与蒙皮 (`prism-scene::rig`)
- `Skeleton` 层次骨骼系统（`Bone` 名称、父索引、静息姿态、逆绑定矩阵 `inverse_bind_matrix`、当前 Pose 变换）。
- 自动热力/反距离加权蒙皮权重生成器（每顶点最多 4 根骨骼影响，权重归一化），支持 **Linear Blend Skinning (LBS)** 并行求解更新网格顶点与法线，无缝驱动角色/机械臂动画。

#### 4.3 实时物理仿真引擎 (`prism-geo::physics`)
- **刚体动力学（Rigid Body）**：支持 `Static` / `Dynamic` / `Kinematic` 刚体与 `Box` / `Sphere` / `Plane` 碰撞体，实现重力、角速度、碰撞检测与 **Sequential Impulse 冲量求解器**（含弹性恢复系数、库仑摩擦与位置纠偏），支持多物体堆叠与掉落模拟。
- **布料 / 软体 XPBD 仿真（Cloth / Soft Body）**：基于位置动力学（Extended Position Based Dynamics），支持距离约束、弯曲约束、固定锚点（Pin Vertices）、风场与球体/平面碰撞交互，可实时演示丝滑垂坠布料并一键烘焙为关键帧。
- **粒子系统（Particle Emitter）**：可配置发射率、初速度锥角、生命周期、重力与湍流场，高效实例化渲染。

#### 4.4 AI 自主场景质检与序列出图 (`prism-mcp` v4)
- `ai_audit_scene`：自动扫描整个场景并返回结构化体检报告（穿模实体对、疑似悬空实体、非流形网格、完全黑暗/曝光过度画面直方图诊断、视野外实体列表、高面数热点与优化建议），让 AI 无需人工提示即可自我纠错。
- `viewport_render_turntable` & `anim_render_sequence`：一键批量输出 360° 环绕展示帧或完整动画序列帧（可配合 `ffmpeg` 直接合成高清演示视频）。

---

## 4. 性能目标与全自动验证体系

### 性能基准（Apple M1 实测目标）
- **实时 PBR 视口**：100,000+ 三角面动态光照场景维持 **60+ FPS**（单帧 < 16ms）。
- **高面数雕刻**：500,000 顶点细分球体单次笔刷更新耗时 **< 16ms**（rayon 并行 + 局部块上传）。
- **GPU 路径追踪**：800×600 分辨率交互式渐进采样流式更新，64 SPP + À-Trous 降噪出图耗时 **< 5 秒**。
- **MCP 响应延迟**：`scene_batch`（50 条命令）执行与提交耗时 **< 5ms**；512×512 GPU 离屏四视图渲染回传耗时 **< 150ms**。

### 四层验证门禁（每阶段完成后强制通过）
1. **单元测试与数学/拓扑不变量**：`cargo test --workspace` 覆盖数学变换、BVH 射线精确度、Undo/Redo 往返一致性、Half-Edge 欧拉公式自检、CSG 布尔体积与流形检查、节点 DAG 拓扑求值、Bezier 动画曲线、物理能量/碰撞边界测试。
2. **Headless GPU 视觉回归验证**：自动化离屏渲染典型场景（PBR 材质球、阴影、线框/法线通道、雕刻前后对比、程序建筑节点、GPU 路径追踪康奈尔盒/材质展示、布料垂坠/刚体掉落帧），程序自动校验非黑屏、亮度分布/像素差异，并由人工/视觉直接审查图像文件。
3. **真实 MCP 端到端协议测试**：通过真实子进程 `stdio` 管道与本地 HTTP 客户端发送标准 JSON-RPC 2.0 MCP 请求，完整验证 `initialize` → `tools/list` → `scene_batch` → `spatial_place_relative` → `viewport_render` 返回有效 PNG Base64 图像 → `scene_undo` 完美回滚。
4. **原生桌面端与真实录屏验证**：启动真实 macOS 原生 `Prism3D` 桌面窗口，同时运行外部 MCP Agent 实时驱动场景搭建、网格编辑、路径追踪与物理/动画播放，录制高清 `.mp4` 使用视频并抽帧视觉复检。

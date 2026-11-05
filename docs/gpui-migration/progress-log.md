# GPUI 移植进度记录

本文件按阶段记录实际完成、验证与阻塞。与 `docs/gpui-migration-agent-workflow.md` 的验收门槛逐条对应；未验证项一律保留为“待验证”。

## 更新日志约定

自 2026-11-05 起，本目录范围内的变更记录在 `docs/gpui-migration/CHANGELOG.md`；根目录 `CHANGELOG.md` 只保留一条索引行，避免应用发行日志与移植日志混排。

## P0 基线盘点 — 已完成（2026-11-05）

- 交付：`docs/gpui-migration/p0-baseline.md`、`docs/gpui-migration/function-matrix.md`。
- 记录内容：仓库与工具链状态、窗口契约、七项桌面导航、主题令牌、WebView 存储键、IndexedDB 背景库、桌面 JSON 设置、宿主内部模式。
- 结论：现有桌面的业务后端与页面契约已可定位；GPUI 迁移尚未影响旧构建。

## P1 框架与高风险能力 — 进行中（骨架已可运行）

### 已实现

- 新增独立 crate `desktop-gpui/`，依赖 `gpui 0.2.2`，独立 `Cargo.lock` 与 target 目录。
- 无边框主窗口 840×760（最小 720×520），自绘标题栏：品牌块、页面面包屑、拖动区、主题/语言按钮、最小化/最大化/关闭。
- 底部七项导航与当前页激活态；页面切换时清空搜索。
- 主题令牌模块 `theme.rs`，与 `frontend/src/theme.ts` 的浅色/深色取值一致。
- 中英文文案表 `i18n.rs`（导航、标题、按钮、确认框等）。
- IME 文本输入组件 `components/text_input.rs`：基于 gpui 官方 `examples/input.rs`（Apache-2.0）改造，支持组合输入标记、选区、光标、剪贴板、按字素移动。
- 视图：概览、订阅、模块分流、代理、连接、配置工作台、设置与日志。
- 确认弹窗 + Escape 关闭；代理列表中文筛选；明暗主题与中英文切换即时生效。
- 内部模式（`--native-backend`、`--core-watchdog`、`--core-helper`、`--restore-proxy` 等）在图形初始化前显式失败并退出码 2，避免误启动 GUI。

### 已验证（本机 Windows x64，125% 缩放）

- `cargo check`、`cargo build` 通过（2 个 dead_code 警告，来自预留文案与工具函数）。
- 原生窗口启动、七页导航、代理搜索过滤（中文）、确认框打开与 Escape 关闭、明暗主题、中英文切换均有截图证据，见 `docs/gpui-migration/evidence/README.md`。

### 未完成 / 待验证

- 托盘、单实例、后台驻留、自启：未实现。
- 真实后端服务接入、启动状态机、错误恢复：未实现（P2）。
- 玻璃模糊、图片背景、自定义配色编辑：未实现（P3）。
- 中文 IME 候选窗位置、组合取消：仅代码路径具备，未在真实输入法下验证。
- 键盘 Tab 焦点顺序、可访问名称、屏幕阅读器：未实现。
- 100%/150%/200% DPI、Linux X11/Wayland：未验证。720×520 最小窗口已在本机 125% 缩放下截图验证（内容可滚动，导航完整）。
- 语言切换后仍有硬编码中文字符串（示例卡片内容），需在 P4/P5 接入完整 locale。

### 已知视觉问题

- 英文长占位文本会撑满搜索框并在边缘截断（已加 `overflow_hidden`，仍显示为截断而非省略号）。
- 窗口标题栏按钮间距在 125% 缩放下偏紧。

## 下一步（P2 入口）

1. 复用 `src-tauri/backend` 的服务分派与 `paths.rs` 语义，在 GPUI 启动前完成内部模式分派（`--native-backend` 等）。
2. 建立 `services/` 客户端与统一错误类型；接入启动阶段（starting/ready/error）、超时、重试与退出取消。
3. 验证最终 GPUI 二进制的无界面服务模式、旧数据副本读取与 UI 偏好迁移幂等性。



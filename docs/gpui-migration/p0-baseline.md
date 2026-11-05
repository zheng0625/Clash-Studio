# P0 基线盘点（GPUI 移植）

记录日期：2026-11-05
记录者：Codex（执行 `docs/gpui-migration-agent-workflow.md`）
状态：P0 已完成；仅记录可复核事实，未进行 Windows/Linux 原生全量验收。

## 1. 仓库与环境

| 项 | 事实 | 证据 |
| --- | --- | --- |
| 仓库根 | `D:\codex\clashstudio` | 本次工作目录 |
| Git 状态 | `master` 无提交，全部文件为未跟踪（`??`） | `git status --porcelain=v1 -b` |
| 应用版本 | 1.3.0 | `src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` |
| 桌面技术栈 | Vue 3 + TypeScript + Tauri 2 + Rust 业务后端 | `frontend/src`、`src-tauri/src`、`src-tauri/backend` |
| Node / pnpm | v24.22.1 / 11.25.0 | `node --version`、`pnpm --version` |
| Rust | 本机 PATH 无 Rust；本次用 `.toolchain\cargo\bin` 引导安装 `stable-x86_64-pc-windows-msvc`（rustc 1.99.1） | `.toolchain`、`dev-env.ps1` |
| MSVC | Visual Studio 2022 BuildTools（含 VC.Tools.x86.x64） | `vswhere` 输出 |
| 磁盘 | D: 可用约 361 GiB | `Get-PSDrive D` |

`.toolchain` 是仓库自带的可选工具链目录，不属于发行依赖；构建脚本仍可使用系统 Rust。

## 2. 窗口与页面契约

- 主窗口：840×760，最小 720×520，居中，`decorations: false`，背景 `#f5f5fa`（`src-tauri/tauri.conf.json`）。
- 桌面导航为**底部七项**：概览、订阅、模块分流、代理、连接、配置工作台、设置与日志。
  - `frontend/src/Client.vue` 的 `nav` 还包含 `routing`（精确分流），但仅在 Android 显示；桌面不应显示该项。
- 页面状态保存在内存中，`restorePage()` 只在 URL `?resume=1`（Android 被系统回收）时恢复 `clash-page`；桌面正常启动回到概览。

## 3. 主题与视觉令牌

来源 `frontend/src/theme.ts`（与本次 GPUI `theme.rs` 一致）：

| 令牌 | 浅色 | 深色 |
| --- | --- | --- |
| background | `#F5F7FA` | `#101318` |
| sidebar | `#EBEFF4` | `#171B22` |
| surface | `#FFFFFF` | `#1C222B` |
| selected | `#E7EDF5` | `#262E39` |
| border | `#D7DFE9` | `#343D49` |
| text | `#182333` | `#F0F3F8` |
| secondary | `#586679` | `#A2ACBA` |
| accent | `#2563EB` | `#60A5FA` |
| success / warning / error | `#15803D` / `#A16207` / `#DC2626` | `#4ADE80` / `#F59E0B` / `#EF4444` |

主题校验规则（现状，需在 GPUI 设置页复刻）：正文/次要文字在背景、面板、选中区域对比度 ≥ 4.5:1；侧栏文字 ≥ 4.5:1；强调色与面板 ≥ 3:1；状态色与面板 ≥ 3:1。

## 4. 需要迁移的本地存储

WebView `localStorage`（逐键登记，来自前端源码检索）：

| 键 | 用途 | 迁移判断 |
| --- | --- | --- |
| `clash-studio-client-theme-v1` | 自定义配色 JSON | 必须迁移 |
| `clash-studio-theme-mode-v1` | `system` / `light` / `dark` / `custom` | 必须迁移 |
| `clash-studio-soft-background-v1` | 柔和背景开关 | 必须迁移 |
| `clash-desk-profile` | 当前订阅 ID | 必须迁移（业务相关） |
| `clash-desk-mode` | 路由模式 | 必须迁移 |
| `clash-desk-port` | 端口 | 建议迁移，需与后端校验 |
| `clash-studio-selected` | 概览选择项 | 需确认语义后迁移 |
| `clash-page` | 最后页面（仅 Android resume） | 桌面不迁移 |

IndexedDB：`clash-studio-appearance-v1` → `settings` → `background`，保存背景图原图/渲染图及裁切、缩放、比例、遮罩、模糊、面板与自动配色参数（`frontend/src/background.ts`）。不能只迁移文件名。

数据根 JSON：`desktop-settings.json`、`desktop-language.json`（`src-tauri/src/desktop.rs`）。GPUI 必须直接读取，避免界面语言与托盘语言分裂。

## 5. 桌面宿主内部模式

`src-tauri/src/main.rs`（第 283～294 行）在 Tauri、单实例与 WebView 初始化**之前**分派：

- `clash_studio_backend::service::dispatch(&args)`：`--native-backend`、`--core-watchdog` 等无界面服务模式。
- `--restore-proxy`：直接恢复系统代理后退出。
- Windows：`elevated_helper::dispatch()`（`--core-helper`）。
- 另有 `--wait-for <pid>`、`--quit`。

GPUI 宿主当前对上述模式显式报错并退出码 2（见 `desktop-gpui/src/main.rs`），**不能**在接入前启动图形界面。

## 6. 本轮未取得的环境

- Linux x64 构建与运行（无 Ubuntu 会话）。
- Windows UAC / TUN / WinINET 实机验收。
- 托盘、单实例、自启、后台驻留。
- 真实后端服务连接（GPUI 尚未接入 `src-tauri/backend`）。

以上均标记为“待验证”，未以编译通过替代。

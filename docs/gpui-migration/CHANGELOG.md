# GPUI 移植更新日志

本文件记录 `desktop-gpui/` 与 `docs/gpui-migration/` 范围内的全部功能、验证、兼容性与构建变更，按时间从新到旧排列。
应用整体的发行更新仍记录在根目录 `CHANGELOG.md`；本文件不替代根更新日志中的版本发布说明，也不作为独立版本发布说明使用。

## 未发布

- 2026-11-05：开始执行桌面 GPUI 移植。完成 P0 基线盘点，新增 `docs/gpui-migration/p0-baseline.md`、`function-matrix.md`、`progress-log.md` 与证据索引，登记七项桌面导航、窗口契约、主题令牌、WebView/IndexedDB 偏好键、桌面 JSON 设置及宿主内部模式。新增独立 `desktop-gpui/` crate（gpui 0.2.2），交付 P1 可运行骨架：无边框 840×760 主窗口、自绘标题栏与窗口控制、底部七项导航、概览/订阅/模块分流/代理/连接/配置工作台/设置七个原生页面、IME 文本输入组件、确认弹窗与 Escape、明暗主题及中英文切换；代理页提供 200 条合成节点与中文搜索过滤。内部宿主模式在接入前显式报错退出，不启动 GUI。Windows x64 本机 `cargo check`/`cargo build` 通过，原生窗口、导航、搜索、弹窗、主题与语言切换有截图证据（`docs/gpui-migration/evidence/`）。本次未接入真实后端、托盘、单实例、自启、背景图片、自定义配色与数据迁移；Linux、UAC/TUN、真实 IME 候选窗及 DPI 矩阵均待验证，不能视为 P1 阶段通过或全面移植完成。
- 2026-11-05：新增 `docs/gpui-migration-agent-workflow.md`，制定 Windows/Linux 桌面 GPUI 全面移植的 Agent 分阶段流程、功能对照矩阵、旧 UI 存储迁移、原生界面/系统集成/性能验收与打包回退要求，并提供可直接交给其他模型的任务指令。本次仅编写计划与验收标准，未实施 GPUI 移植、构建或运行验证；文中的工作量与性能阈值均为规划值。



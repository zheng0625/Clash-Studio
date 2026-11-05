# 桌面运行时 Rust 移植

当前源码已将 Windows / Linux 桌面运行时接到原生 Rust 后端：启动桌面、本地配置服务、管理员助手、Linux 内核守护和系统代理恢复均不启动 Python。前端与 Android 工程不改换技术栈。既有 Python 代码保留作差分与回归参考，构建和验证脚本仍可使用 Python。

## 运行方式与兼容数据

`src-tauri/backend` 提供原生后端库。Tauri 在单实例、托盘与 WebView 初始化前处理同一 EXE 的 `--native-backend` 内部入口，再以普通权限拥有该服务；本地服务仍绑定回环地址，保留桌面会话令牌、本地修改标识、Host/Origin 校验、请求体限制和错误信封。Windows 主进程通过 Job Object 托管服务，服务托管普通内核；TUN 通过原有原生管理员管道启动同一 EXE 的助手。Linux 使用同一 EXE 的 `--core-watchdog` 处理父服务退出。`--restore-proxy` 直接调用 Rust 适配器。

原生服务实现订阅导入/刷新、自动刷新、用量、AI 草稿、编辑预览/发布、历史恢复、令牌轮换、模块工作区、设置/DNS、防泄漏运行配置、Mihomo 校验/启停/重载/回滚、接管与路由模式、选择持久化、独立测速、连接、流量、公网 IP、内存、GeoData、托盘和只读 LAN 订阅共享。接口沿用现有 `/api/` 和 `/sub/` 路径；设置响应继续保留 `settings` 外层。

SQLite 继续使用 `studio.sqlite3` 中的 `subscriptions` / `history` 表，原有 JSON 配置与 `subscriptions/<ID>.yaml` 路径保留。数据库和 YAML 更新一起校验修订号；写盘失败回滚 SQL，提交失败恢复文件。时间戳保留带 `+00:00` 的 UTC 格式，以兼容 Python 3.10 的旧读者。未对用户真实数据执行自动转换或清空。升级前仍应关闭旧版并备份整个数据目录。

Windows 代理保留原注册表值与类型，只恢复所有权匹配的备份；部分恢复可重试。GNOME 代理逐项确认并保留所有权检查。Linux TUN 改用系统桌面已有的 polkit 认证代理与 `pkexec` / `setcap`，不再依赖 Python GTK/GI 自定义认证窗口；桌面需要提供可用的认证代理。原有 `--core-helper-compat` / Python 助手兼容模式已从桌面入口及新包中移除。

## 已完成的验证

- Windows 原生后端 17 项 Rust 测试：共享配置契约、安全解析边界、严格策略图、大型 DAG、网段格式、真实内核热重载失败回滚、停止取消、异常退出清理与设置校验。
- Ubuntu 22.04 / WSL 同一组 17 项 Rust 测试通过，含真实 Linux Mihomo 与原生内核守护。
- Windows 与 Linux 各 179 项 Python/Rust 语义差分通过，覆盖配置编译、AI 规则、模块、错误契约及 DNS/TUN/IPv6/LAN 运行配置生成。
- 原生 HTTP 验证通过：Python 创建的旧数据库、订阅/历史/令牌、数据库拒绝更新时保留 YAML、设置外层、CSRF/编码路径鉴权、LAN 仅暴露订阅、节点选择与真实 Mihomo 启停/热重载/测速内核。测试使用合成订阅、临时目录和本地 HTTP 来源。
- 最终 Windows EXE 的 `--native-backend` 入口已使用同一 HTTP 验证脚本验证；没有 Python 运行时目录也能处理上述业务。
- Windows 桌面原有 14 项 Rust 测试、前端 21 项回归、类型检查与生产构建通过。Windows Release 编译、Linux Tauri 编译检查通过；新后端在 Windows/Linux 上 Clippy 零警告。既有桌面平台限定代码仍有未使用字段提醒。

验证过程不请求 UAC、不启用 TUN、不修改主机系统代理，也不使用用户订阅。**尚未实机验收 Windows UAC/TUN、Linux 图形授权/TUN、GNOME/WinINET 实际修改与恢复、有效远程节点成功测速、公网 IP 服务、GeoData CDN 整体更新及图形窗口操作。** 没有认定原故障设备的 TUN 问题已解决，没有宣称内存或启动性能降幅。最终构建与包内容结果见本次测试产物目录的 `BUILD-REPORT.json`。

Rust YAML 序列化输出不保留原始注释、引号及排版；解析后的配置内容以差分验证为准。Rust 明确拒绝 NaN/Infinity，旧 Python 解析对这类非 JSON 数字更宽松。测试语料不覆盖全部 YAML 写法和所有真实订阅。

## 构建与验证命令

2026-11-04 的 Windows GEOIP 校验修复将传给 Mihomo 的 `\\?\` 规范路径转换为普通盘符或 UNC 路径，保留 Rust 文件包含检查；新增真实 `GEOIP,CN,DIRECT` 数据库校验、启动、热重载测试。可在下面 HTTP 验证命令追加 `--geodata` 覆盖此场景；不启用 TUN。此前不含 GEOIP 的简单配置验证不足以覆盖数据库路径兼容问题。

Windows 在配置好 MSVC/Rust 的终端执行；本机可先加载根目录 `dev-env.ps1`。

```powershell
cargo test --manifest-path src-tauri/backend/Cargo.toml --locked
cargo clippy --manifest-path src-tauri/backend/Cargo.toml --all-targets --locked -- -D warnings
cargo build --manifest-path src-tauri/backend/Cargo.toml --bins --locked
.venv/Scripts/python.exe -B scripts/verify-rust-backend.py
.venv/Scripts/python.exe -B scripts/verify-native-backend.py --real-core
pnpm --dir frontend check
cargo test --manifest-path src-tauri/Cargo.toml --release --locked
cargo build --manifest-path src-tauri/Cargo.toml --release --locked
.venv/Scripts/python.exe -B scripts/verify-native-backend.py --binary src-tauri/target/release/clash-studio.exe --real-core
```

Linux 使用自己的 Python 虚拟环境，给两个验证脚本传入实际构建的 `backend-contract` / `clash-studio-service` 路径；需要对应 `bin/mihomo-linux-amd64` 才能运行真实内核回归。Windows 使用 `bin/mihomo-windows-amd64-compatible.exe`。真实内核测试在缺少该资源时会报告跳过，不能据此记为完成真实内核验收。

新 Windows/Linux 打包流程仅安装 EXE、前端、示例、Mihomo、规则数据库和许可等运行资源，不复制 Python 解释器、`site-packages`、`run.py` 或 `server/`。对应源码 ZIP 内保留 Python 参考代码与完整 Rust crate，排除 `target/`，并包含根目录 `CHANGELOG.md`。Rust/SQLite 许可索引由 `scripts/collect-rust-notices.py` 从已下载的 Cargo 注册表源码收集。

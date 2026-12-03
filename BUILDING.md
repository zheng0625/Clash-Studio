# 从源码构建 / Building from source

Android 已接入 ARM64 代理内核和 VPN，使用独立 Android Studio 工程构建。见 [Android 工程](android/README.md) 和 [真机验收](docs/Android真机后端验收-2026-10-26.md)。

目标为 Windows x64 与 Linux x64。依赖锁文件见 `frontend/pnpm-lock.yaml`、`src-tauri/Cargo.lock`、`requirements.txt`。

当前桌面启动、配置服务及权限/恢复入口均使用 Rust；`src-tauri/backend` 是可单独测试的原生后端库。应用运行与 Rust 编译不依赖 Python，开发对照测试和现有打包脚本仍使用 Python。迁移范围与验证边界见 [Rust 后端迁移](docs/rust-backend-migration.md)。

## 准备源码和资源

```sh
git clone https://github.com/zheng0625/Clash-Studio.git
cd Clash-Studio
pnpm --dir frontend install --frozen-lockfile
pnpm --dir frontend brand:icons
```

Git 仓库不含内核和规则数据库。下载对应平台的 v0.5.17 发行包，将 `bin/` 复制到源码目录。Windows 打包还需要将 `licenses/Wintun-LICENSE.txt` 放入 `bin/wintun-package/wintun/LICENSE.txt`。保留 `bin/geodata/source.json` 与四项数据库；数据与摘要必须成套维护。

Mihomo v1.19.33 的平台来源记录见 `bin/source.json`、`bin/linux-core-source.json`；Wintun 来源为 https://www.wintun.net/builds/wintun-0.14.1.zip 。第三方许可见 THIRD_PARTY_NOTICES.md。

## Windows

应用品牌图形以 `android/app/src/main/res/drawable/ic_launcher_foreground.xml` 为来源。修改后执行 `pnpm --dir frontend brand:icons`，同步白底黑线 SVG、Windows 多尺寸 ICO、Linux PNG、安卓旧启动器及通知大图；`scripts/make_icon.py` 兼容入口调用同一生成器。安卓通知小图使用透明前景，由系统按通知栏主题着色。

编译桌面需要 Node.js / pnpm、Rust MSVC、Microsoft C++ Build Tools 与 Windows SDK。以下 `.venv` 用于 Python 旧实现回归及打包，不随应用发行：

```powershell
py -3.12 -m venv .venv
.venv\Scripts\python.exe -m pip install -r requirements.txt pytest packaging
pnpm --dir frontend build
cargo test --manifest-path src-tauri/backend/Cargo.toml --locked
cargo test --manifest-path src-tauri/Cargo.toml --release --locked
cargo build --manifest-path src-tauri/Cargo.toml --release
.venv\Scripts\python.exe -B -m pytest tests -q
.venv\Scripts\python.exe -B scripts/build-portable.py
```

Cargo 命令在配置好 MSVC 的 x64 开发终端执行。`dev-env.ps1` 和 `build-tauri.ps1` 是可选的本地工具链辅助入口，使用系统 Rust 时不需作者的 `.toolchain`。程序为 `src-tauri/target/release/clash-studio.exe`；可用 `CLASH_STUDIO_ROOT` 指定源码资源根目录。

Windows 原生管理员模式与主程序编译到同一个 EXE，入口为内部 `--core-helper` 模式，在单实例与 WebView 初始化之前分派；桌面程序向其本地服务传入自身 EXE 路径。Windows YAML 校验依赖 `serde-saphyr`，需要 Rust 1.89 或更新版本。无需单独编译管理员助手，也不应通过手动调用内部参数启动；正常在界面请求 TUN 权限即可触发 UAC。运行 `cargo test --release` 会测试与 Python `multiprocessing.connection` 的真实管道互通，不会启用 TUN 或发起 UAC。

桌面默认通过同一 EXE 的 `--native-backend` 内部模式托管本地服务，在单实例和 WebView 初始化之前分派；前端 API 与本地令牌鉴权保持。`--restore-proxy` 也由 EXE 原生处理。`--core-helper-compat` 和 `--windows-helper compat` 已移除，旧排障包的说明保留在历史更新日志中。

独立原生验证使用 `scripts/verify-native-backend.py --real-core`，默认针对开发服务二进制；传入 `--binary src-tauri/target/release/clash-studio.exe` 可验证最终 EXE 的无界面服务入口。此脚本使用合成订阅和临时目录，不请求 UAC、不启用 TUN、不修改系统代理。

安装包由 `scripts/build-windows-installer.py` 从干净便携包生成，使用 Linux / WSL 中的 Python 3 和 NSIS（`makensis`）。脚本中的 `ROOT` 应指向包含 Windows 便携包的源码目录。输出为当前用户安装包；数据位于 `%LOCALAPPDATA%\ClashStudio`，卸载保留数据。

## Linux（Ubuntu 22.04 x64 基线）

需要 Rust、C/C++ 构建工具、pkg-config、Node.js / pnpm、Python 3.10 与 venv，以及 Tauri Linux 开发库：

```sh
sudo apt install build-essential pkg-config python3-venv python3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf
python3 -m venv .venv-linux
.venv-linux/bin/pip install -r requirements.txt pytest packaging
pnpm --dir frontend build
cargo test --manifest-path src-tauri/backend/Cargo.toml --locked
cargo test --manifest-path src-tauri/Cargo.toml --release --locked
cargo build --manifest-path src-tauri/Cargo.toml --release
.venv-linux/bin/python -B -m pytest tests -q
.venv-linux/bin/python -B scripts/build-linux-portable.py
```

Linux 的 Python 虚拟环境仅用于旧实现对照和打包脚本；新发行包不再复制 Python 解释器或 site-packages。Rust 原生后端通过同一 EXE 的内核守护模式处理父进程退出；TUN 授权调用 `pkexec` / `setcap`，需要桌面已有的 polkit 认证代理。GTK/WebKit/OpenSSL 等原生动态库仍由系统提供。为减少跨挂载编译问题，WSL 可将 `CARGO_TARGET_DIR` 指向 Linux 文件系统。

运行依赖、图形认证与登录自启说明见 [Linux 指南](docs/linux-preview.md)。不要以 root/sudo 运行桌面程序；TUN 通过图形认证仅赋予内核网络能力。

## GPUI 桌面（预览，尚未取代 Tauri）

`desktop-gpui/` 是独立的 GPUI 试验宿主，当前只包含窗口骨架与样例页面，**不托管后端、内核与系统集成**，不能替代现有发行包。

```powershell
. .\dev-env.ps1
cargo check --manifest-path desktop-gpui\Cargo.toml
cargo build --manifest-path desktop-gpui\Cargo.toml
.\desktop-gpui\target\debug\clash-studio-gpui.exe
```

- 需要 Rust 1.95+ 与 MSVC x64 构建工具；首次构建会下载并编译 GPUI 依赖。
- 程序仍以 840×760 逻辑尺寸启动，底部为七项桌面导航。
- `--native-backend`、`--core-watchdog`、`--core-helper`、`--restore-proxy` 等内部模式尚未实现，调用会以退出码 2 明确失败，避免误启图形界面。
- 进度、功能矩阵与截图证据见 `docs/gpui-migration/`。
## 数据与发行

可使用 `--data-dir` 或 `CLASH_STUDIO_DATA` 指定开发数据目录。打包脚本拒绝覆盖已有发行目录；不要复制开发数据、订阅、控制密钥、日志、WebView 缓存或本机工具链。当前打包脚本产品版本为 1.5，构建版本为 1.5.0，后续版本需要同步更新。

公开发行时附带本项目对应源码、Mihomo 对应版本上游源码、许可声明及校验文件。构建通过和设备实际使用验证分别记录，见 [0.5.17 验证说明](docs/validation-0.5.17.md)。

## 更新日志维护

### 独立测试构建

Windows 可在已构建前端和 Rust 程序后，使用独立标签与目录生成测试便携包：

新 UI Windows 测试包先使用 `./build-tauri.ps1 -UiTest` 构建，覆盖配置在 `src-tauri/tauri.ui-test.conf.json`。此选项通过本次进程的 `TAURI_CONFIG` 设置独立应用标识 `studio.clash.desktop.uitest` 和窗口标题；不会更改正式配置。随后使用下方的标签打包方式生成独立便携包。测试数据保存在测试包自己的 `data/` 目录。

```powershell
.venv\Scripts\python.exe -B scripts/build-portable.py --label test-20261028 --output-dir artifacts/test-builds/1.2-audit-20261028
```

可用 `--source-archive` 指定已校验的完整对应源码 ZIP。输出目录保留现有文件；不会覆盖已发布的 1.2 包。

Linux 完成同一份当前前端与原生程序构建后，使用 `python3 -B scripts/build-linux-portable.py --label desktop-current-20261104 --binary /实际路径/clash-studio --output-dir artifacts/test-builds/linux-current-20261104` 生成独立测试 tar.gz 和 SHA256 文件。指定 `--binary` 可复用 Linux 文件系统中的 `CARGO_TARGET_DIR` 产物；源码 ZIP 和运行包均附带更新日志。远程图形验证需使用目标用户的图形会话环境，隔离测试数据、XDG 目录和 D-Bus 会话。`scripts/verify-linux-package.py --isolated-gnome` 仅允许在显式设置 `CLASH_STUDIO_ISOLATED_GNOME=1` 且 `XDG_CONFIG_HOME` 位于 `/tmp/` 的临时会话内执行。

Android 使用 `-PacceptanceBuild=true` 构建独立验收包（包名追加 `.acceptance`，本机 debug 签名），可与正式版并存。先完成一次 `pnpm --dir frontend build` 后，可通过 `-x :app:buildFrontend` 复用这一份已验证前端，执行 `:app:assembleDebug :app:testDebugUnitTest :app:lintDebug`。每次构建应检查 APK 内 UI 资源与 `frontend/dist` 的字节一致性，以及包内对应源码与当前 `src-tauri/backend/` 的一致性，并确认运行目录不含 Python 解释器、`run.py` 或 `server/`（对应源码 ZIP 内保留 Python 参考实现）。

每次更新都在 [CHANGELOG.md](CHANGELOG.md) 的“未发布”部分记录内容；发布时整理到对应版本。不要新增独立发布说明文件。源码、Windows 和 Linux 发行包统一附带更新日志。

## English

Build the Vue frontend and the Rust desktop binary, then run the Python packaging tool. The desktop backend is native Rust; Python is not bundled or used by the application. Windows uses Python 3.12 and MSVC; Linux packages use an Ubuntu 22.04 x64 / Python 3.10 baseline. Copy the matching release's `bin/` resources and retain provenance and license files. Keep personal data and development toolchains out of source and release archives.


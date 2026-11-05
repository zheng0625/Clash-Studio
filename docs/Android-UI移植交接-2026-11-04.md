# Android UI 移植交接：2026-11-04 桌面优化

## 1. 目的与交付边界

本文件将本轮 Windows UI 改动交接给 Android 开发者，供移植到共享 Vue 前端及 Android WebView。交接基线为当前工作区源码，参考构建标签为 `tun-recovery-layout-20261104`，程序版本仍为 `1.3.0`。

这是一份移植说明，不表示 Android 已完成这些视觉优化或通过真机验收。本次交接只增加文档与资料快照，没有实施新的 Android 功能，也没有生成 APK。

资料包中的 `manifest.json` 记录每个快照文件的 SHA-256。仓库版本记录不能充分区分本轮工作区改动时，以资料包源码及校验清单为基准；不要根据相同的 `1.3.0` 版本号推断代码完全相同。

### 核心结论

- `ProxyPanel.vue` 等是两端共用组件，策略组折叠、分页和节点模板变化已经进入共享源码；Android 重新构建时会带入，不能重复另写一份逻辑。
- `desktop-compact.css`、`desktop-minimum.css` 中大部分规则带有 `:root:not([data-mobile-tier])`，Android 不会命中。桌面布局完成，不等于 Android 布局完成。
- 不要通过删除这些平台限定来套用整份桌面样式。应在 Android 样式中按组件移植，并保留手机安全区、触控热区、VPN 入口和移动导航。
- Windows 的 UAC、管理员助手、Wintun、兼容助手后端及 Rust 桌面命令不属于此次 Android UI 移植。

## 2. 功能清单与平台状态

| 改动 | 当前实现位置 | Android 移植判断 |
| --- | --- | --- |
| 策略组默认折叠 | `frontend/src/ProxyPanel.vue` | 共享逻辑已存在；构建 APK 后检查实际行为 |
| 每个订阅独立保存展开状态 | 同上 | 共享逻辑已存在；不要恢复旧的全局存储键 |
| 节点名称、类型、延迟、选中状态紧凑排列 | 同上及桌面 CSS | 模板共享；Android 视觉样式仍需适配 |
| 节点分页和全局渲染上限 | 同上 | 保留，不能因改成网格而删除 |
| 代理页标题、订阅选择、搜索和筛选区压缩 | `Client.vue`、`desktop-minimum.css` | 仅桌面样式已落实；Android 按现有页面结构适配 |
| 测速面板默认收起、展开后紧凑显示 | `ProxyPanel.vue`、桌面 CSS | 状态逻辑共享；移动端面板显隐是重点待办 |
| 小窗口概览、设置保持双栏、多信息显示 | `desktop-minimum.css` | 桌面行为；手机不机械强制双栏，平板按实际可用宽度评估 |
| 订阅自动保存 YAML、打开订阅文件夹 | Python Store、Rust 命令、`Client.vue` | 桌面功能；Android 使用自己的存储和文件选择器 |
| 离开连接页释放暂停快照和详情 | `ConnectionPanel.vue` | 共享逻辑已存在；保留页面切换行为并回归 |

## 3. 关键文件地图

以下路径均相对仓库根目录，资料包按相同路径保存所含源码。

| 文件 | 交接关注点 |
| --- | --- |
| `frontend/src/ProxyPanel.vue` | 折叠状态、节点模板、筛选、分页、测速、悬浮按钮 |
| `frontend/src/Client.vue` | 代理页订阅工具条、页面结构、订阅文件夹入口的平台保护、视图状态 |
| `frontend/src/desktop-compact.css` | 桌面节点网格与紧凑布局的视觉参考 |
| `frontend/src/desktop-minimum.css` | 最近一次工具区压缩和桌面双栏规则；只作为参考 |
| `frontend/src/mobile.css` | 手机/平板分层、移动导航、安全区、节点旧布局、测速悬浮按钮 |
| `frontend/src/android-compact.css` | 现有 Android 紧凑样式；优先在此补充 Android 专属覆盖 |
| `frontend/src/ui-refinements.css` | 通用节点样式及 900px 以下的大控件/单列规则，注意级联覆盖 |
| `frontend/src/ui-workflows.css` | 设置查找区、单列筛选结果布局及其他共享控件 |
| `frontend/src/ui-diagnostics.css` | 移动滚动区域、底部渐隐与测速按钮附近的留白 |
| `frontend/src/settings-layout.css` | 设置左右栏和会在窄宽度变成单列的通用规则 |
| `frontend/src/ClientSettings.vue` | 设置分类搜索、双栏 DOM、`single-settings-column` 状态 |
| `frontend/src/KernelControl.vue` | 概览控制卡；Android VPN 与桌面接管模式有不同入口 |
| `frontend/src/ConnectionPanel.vue` | 页面离开时释放大对象，保留筛选条件 |
| `frontend/src/client-styles.ts` | 样式导入顺序，新增样式后必须检查此文件 |
| `frontend/src/mobile-tier.ts` | Android 身份、紧凑/平板分层、键盘弹出时的视口稳定策略 |
| `frontend/src/api.ts`、`frontend/src/android.ts` | Android API 桥接、桌面命令、系统 YAML 导出入口 |
| `frontend/src/locales/en.json` | 共享文案，新增 Android 文案也应补齐翻译 |
| `frontend/tests/memory-frontend.cjs` | 折叠、分页、快照释放等行为回归 |
| `scripts/verify-desktop-optimization.cjs` | 桌面预览检查参考，不能替代 Android 验收 |
| `android/app/src/main/java/studio/clash/android/NativeApi.java` | Android 的节点目录、测速等 API 实现 |
| `android/app/src/main/java/studio/clash/android/ProfileStore.java` | Android 私有订阅与状态存储，不能替换成桌面 SQLite 逻辑 |
| `android/app/src/main/java/studio/clash/android/MainActivity.java` | WebView 桥接、安全区、原生文件选择与导出结果处理 |
| `android/app/build.gradle.kts` | 前端构建、生成资源同步与更新日志打包 |

## 4. 代理组与节点：应直接复用的逻辑

### 4.1 折叠状态

当前以 `isCollapsed(name)` 判断折叠：只有显式保存为 `false` 才展开；未保存的新组默认折叠。

存储键：

```text
clash-group-folds-v2:<profileId>
```

值为“组名 → boolean”的对象，`true` 表示折叠、`false` 表示展开。读取时过滤非布尔值；非法 JSON 或存储失败不应阻断页面。内部使用无原型对象，保留对特殊组名的兼容。

移植时保留：切换订阅分别恢复、离开代理页再回来恢复、新增组默认折叠、全部展开/折叠、定位当前节点并展开目标组。不要再读取旧的全局 `clash-group-folds` 来强制展开所有组。

### 4.2 数据与内存约束

- `PAGE_SIZE = 100`，全局 `RENDER_BUDGET = 300`。
- 预算分配给当前展开的组，折叠组不生成节点卡片；实际可见节点仍要分页。
- 保留搜索、仅看已测可用、延迟排序、选中态、待确认态、不可选择的自动组、内置出口和嵌套组。
- HTTP 延迟测试最多 4 个并发、单节点超时 5 秒；端点、订阅或运行会话变化时保留已有取消和失效保护。
- 延迟缓存键为 `clash-node-delay-v2:<profileId>:<endpoint>`，不要混用不同订阅/测试端点的结果。
- 保留现有 `v-memo` 依赖；如果新增影响显示的字段，要同步加入依赖，避免渲染结果不更新。

### 4.3 节点模板变化

现在名称在 `.node-choice` 中，类型位于 `.node-measure-row .node-type`，延迟/测速入口位于同一元数据行；名称旁显示选中或等待确认图标。组标题增加 `.group-type` 与 `.group-current`。

Android 旧 CSS 对“节点名称内含类型小字”、单列卡片、元数据列反向排列等结构有假设。不能只复制新模板而保留全部旧布局规则；应补齐这些新类的字号、截断、宽度、对齐和选中样式。

长节点名保留完整 `title`，但手机不能只靠 hover 获取完整名称；建议保留可点击详情或其他可触达的完整名称展示方式。

## 5. Android 需要补做的视觉与交互

### 5.1 节点网格

桌面参考值：卡片高约 68 CSS px，网格最小列宽 170px；720px 桌面内容视口可显示三列。这些是桌面实测值，不是手机强制指标。

Android 建议先保留卡片的“名称 + 类型/延迟”层级，再评估 360–430px 手机上的两列网格。320px 或大字号下允许单列。可从最小列宽约 152px 的自适应方案开始评估，最终以名称可读、点击不误触及无溢出为准。

触控尺寸应另行设计。建议给选节点和测速操作保留约 44–48 CSS px 的可点击区域；它们是项目移植建议，不能把桌面 28px 控件直接当作手机触控规格。手机节点卡片可以比桌面高，例如名称和操作分成两个触控行，以两列减少总滚动长度。

### 5.2 截图中占面积较大的代理工具区

按以下顺序收紧，而不是整体缩放页面：

1. 保留订阅选择和刷新入口，减少重复的页面说明文字。
2. 搜索、排序和筛选允许自然换行；次要动作可收入工具菜单，保证当前订阅与节点仍可辨认。
3. 测速超时、并发等说明移入帮助/可展开说明，不长期占用独立大卡片。
4. 测速配置按需展开；可使用紧凑区块或底部面板，保留端点选择、全部测速、取消与进度。
5. 使用主题变量，保留浅色、深色、自定义背景和减少动态效果的处理。

桌面展开测速面板实测约 42px 高。Android 可以因触控区域、翻译和窄屏而增高或分行，不以复刻 42px 为验收目标。

### 5.3 必须处理的移动测速显隐问题

当前共享逻辑 `toggleBenchmark()` 会切换 `benchmarkOpen`，模板给面板设置 `.benchmark-open`，移动端有 `.delay-fab` 入口。

但 `mobile.css` 明确将移动 `.delay-toolbar` 设为 `display:none`，当前 `.benchmark-open` 的新增显示规则在桌面限定选择器下。**不能据此认定 Android 点击悬浮按钮后面板已可见。**

移植必须补上 Android 开启状态的显示规则或独立面板，并测试：首次展开、关闭、测速中取消、切换页面、切换订阅、键盘弹出、返回键和恢复视图。桌面的 `.desktop-benchmark-toggle` 在移动端隐藏，不能作为手机唯一入口。

### 5.4 概览和设置的多信息布局

本轮桌面要求是最小窗口仍显示左右两栏，避免单卡铺满。Android 应保留现有信息层级和卡片顺序，不整体重排成另一个界面。

手机窄屏可保留合理单列，通过压缩重复标题、说明、工具条、留白和折叠次要内容，让首屏显示更多信息；不要把桌面双栏硬套到 360px 手机上。平板/宽横屏若要双栏，应按可用宽度和长文本实测决定。

设置搜索只命中一侧分类时，保留 `single-settings-column` 的意图。不要用无条件双栏覆盖导致空白栏。

### 5.5 平台与样式边界

当前导入顺序：`mobile.css` → `ui-refinements.css` / `ui-workflows.css` / `ui-diagnostics.css` → `desktop-compact.css` → `desktop-minimum.css` → `android-compact.css` → `scrollbars.css`。

- 优先将 Android 专属适配放在 `android-compact.css`，或新增明确的 Android 样式文件并安排导入位置。
- 使用 `.desk[data-client-platform=android]` 及现有移动分层机制。不要让新的通用 `@media(max-width:900px)` 再次改变桌面控件或栏数。
- 注意 `:where()` 的低优先级：较晚的通用样式可能覆盖早期移动样式，必须检查计算样式而非只看源文件顺序。
- `mobile-tier.ts` 当前让 Android 通常进入 `compact`；只有宽横屏且宽度至少 960、高度至少 600 CSS px 才进入 `tablet`。1024×768 可测平板分层，768×1024 当前仍是紧凑分层。
- 保留软键盘出现时稳定分层的逻辑，不按物理分辨率或设备像素比直接决定列数。
- `component-lab/source-baseline.ts` 是布局工坊覆盖的迁移基线。不要为此次移植随意提升共享基线或清空用户覆盖；若确需迁移，只匹配明确的旧规则并先备份。

## 6. 订阅 YAML 与文件入口：只移植用户能力

Windows 的 `data/subscriptions/<订阅ID>.yaml` 是由 Python Store 同步写出的已发布副本，SQLite 保留原始内容、编辑与历史；“打开订阅文件夹”调用 Rust `open_subscription_folder`。

这套实现不在 Android APK 内执行，不能直接移植 `vendor/app/store.py`、`server/` 或 `src-tauri/`。

Android 当前事实：

- `ProfileStore.java` 使用应用私有 `noBackupFilesDir/profiles-v1.json`，另有 `client-state-v2.json` 高频状态文件。
- `frontend/src/android.ts` 的 `saveTextFile()` 已走 `POST /api/android/export`。
- `MainActivity.java` 使用 `ACTION_CREATE_DOCUMENT` 打开系统保存器，并处理保存结果、取消及状态清理。
- `Client.vue` 的桌面文件夹按钮和说明有 `v-if="isDesktop"` 保护，Android 不应调用 Tauri 命令。

建议分两步：

1. UI 阶段复用已有系统 YAML 导出，提供“导出订阅 YAML”入口，正确处理取消；保留 Android 现有存储。
2. 若另行要求持续同步到用户指定文件夹，再设计基于系统目录选择器的原生桥接、授权持久化、失效处理及写入事务。这是后续 Android 原生功能，不是本轮已完成项。

不能把应用私有路径传给外部文件管理器冒充“打开文件夹”，也不要为这个入口申请全盘文件访问权限。外部编辑的 YAML 如何重新导入必须在交互中说明。

## 7. 明确排除的 Windows 后端改动

不移植 UAC、Wintun、原生/兼容管理员助手、Windows 进程 Job、`--core-helper*` 参数、桌面系统代理或 `portable.json.windows_helper`。Android 继续使用现有 `VpnService` 授权及生命周期。

本轮目标电脑 TUN 启动失败尚未确认原因，也未确认排障包已恢复。桌面普通内核集成测试不能作为 Android VPN 正常工作的证明。

## 8. 建议执行顺序

1. 对照资料包 `manifest.json` 核对目标分支已有改动，先做差异比较，避免整目录覆盖既有 Android 工作。
2. 保留共享折叠、分页、选择、测速状态管理，确认新节点 DOM 与 Android CSS 的差异。
3. 补 Android 节点网格、组标题、元数据行及测速面板显隐；先完成代理页，再压缩设置查找区。
4. 检查概览和设置的信息层级、手机/平板布局与安全区，不全局导入桌面尺寸。
5. 如需要订阅页 YAML 入口，先连接已有系统保存器；持续目录同步单独实现。
6. 更新中文/英文文案、Android 工坊预览和根目录 CHANGELOG，执行下列验收，再构建独立验收包。

## 9. 验收清单与命令

### 共享行为回归

- [ ] 策略组首次全部折叠；单组、全部展开/折叠、定位当前均可用。
- [ ] 两个订阅中同名策略组的折叠状态互不影响；新组保持折叠。
- [ ] 250+ 节点组可以分页；全部展开仍遵守全局渲染预算。
- [ ] 搜索、过滤、排序、选中/等待确认、自动组、嵌套组和内置出口正确。
- [ ] 单节点/整组/全部测速，切换端点、取消、失败和会话变化无旧结果覆盖。
- [ ] 离开连接页释放暂停快照和详情，返回后筛选条件合理保留。

### Android 视觉与交互

- [ ] 320、360、393、421、430 CSS px 手机宽度，含 421×927 预设。
- [ ] 873×421 窄横屏、1024×768 平板分层、768×1024 竖屏；记录实际分层。
- [ ] 无节点、单节点、长中文/英文/emoji 名称、很多策略组和大字号。
- [ ] 测速浮动入口能真正打开配置，能关闭和取消；弹层不遮挡最后一项。
- [ ] 深色/浅色、自定义背景、安全区、键盘、旋转、系统返回及底部导航。
- [ ] 概览与设置首屏信息密度、卡片顺序、双栏适用范围；无横向溢出。
- [ ] Android 不显示桌面管理员、系统代理、Rust 文件夹或桌面窗口控制入口。
- [ ] YAML 导出成功/取消/失败、中文文件名；如果新增目录授权，另测授权撤销和重启。

```powershell
# 仓库根目录
pnpm --dir frontend test
pnpm --dir frontend build

# Android 目录；按本机 SDK/JDK/pnpm 环境执行
cd android
./gradlew.bat -PacceptanceBuild=true :app:assembleDebug :app:testDebugUnitTest :app:lintDebug
```

Gradle 的 `buildFrontend` / `syncFrontend` 会构建并复制前端资源，同时带入根目录更新日志。首次移植验收不要因复用旧 `dist` 而打入旧 UI；只有确认构建一致后才考虑跳过前端构建任务。

可用 `frontend/ui-component-frame.html?platform=android&component=kernel` 做隔离组件预览，或使用 Android 组件工坊；它们是模拟数据，不能代替真实桥接、VPN 和文件选择器验证。桌面检查脚本默认使用本地 5196 端口，需要另启 Vite；Android 检查应使用 Android 平台夹具和移动导航，不能沿用其桌面 Dock 断言。

## 10. 已有证据与待验收项

| 证据 | 范围与限制 |
| --- | --- |
| 前端 21 项测试、类型检查与生产构建 | 共享行为和构建通过；不是 Android 真机视觉验收 |
| 桌面 576/640/720/840/1280 五档宽度、35 个页面检查 | 概览/设置双栏、无横向溢出、测速面板约 42px；全部是桌面夹具 |
| Rust 14 项、后端 43 项 | 桌面/服务回归；不是 Android 原生测试结果 |
| 原生管理器启动真实 Mihomo | TUN 关闭、隔离回环端口；仅校验生成 TUN YAML，未启动 TUN |
| 资料包 `reference/` 截图和报告 | 全部为桌面视觉参考，不能标注为已移植 Android 效果 |

本轮没有执行 Android Gradle、APK 安装或 Android 真机验收。上述 Android 清单全部留待移植执行者填写结果。

`docs/android-ui.md` 保留早期历史状态，其中“VPN 尚未接入”等描述不能作为当前能力判断；以当前 `android/README.md`、`NativeApi.java`、`ProfileStore.java` 和 `MainActivity.java` 为准。

## 11. 交接资料使用方式

资料 ZIP 根目录有本说明、`manifest.json`、`reference/` 以及保留仓库路径的前端/Android 参考源码。它是 UI 移植参考快照，不是可直接安装的 APK，也不是完整 Android 构建环境。

解压到独立目录，对照目标工程逐项合并。不要覆盖目标工程的订阅数据、签名、`local.properties`、SDK 配置、原生依赖或用户布局记录。移植完成后把 Android 实测结果写回根目录 CHANGELOG 的“未发布”，保留本轮桌面验证边界。

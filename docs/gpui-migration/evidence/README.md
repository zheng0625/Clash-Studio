# 证据索引

所有截图均为本机 Windows x64、125% 缩放下的原生 GPUI 窗口（物理 1052×951，对应逻辑 840×760）。截图通过系统屏幕抓取获得，未使用浏览器或合成图。

| 文件 | 内容 | SHA256 |
| --- | --- | --- |
| `p1-overview-20261105.png` | 概览页（浅色、中文）：状态卡、三项指标、实时速率、配置与模块卡、底部七项导航 | `E675345FDEE71DAFC281B8596D19D68E7383CB8B87CFAAD040877F8A7B0A0851` |
| `p1-proxies-20261105.png` | 代理页（浅色、中文）：200 条合成节点、分组、延迟配色、选中态 | `D2F509C627963229C79C7820C72B1D44052BCED8F2FEC63F55306AFE3CBFDD43` |
| `p1-proxies-filter-20261105.png` | 代理页中文搜索“香港”过滤结果（40 条）与分组高亮 | `5E4CEDC3A3C8B677FFCE807C5D80F615E51CC3619A5574DB12636F2732898B42` |
| `p1-dialog-20261105.png` | 设置页删除确认框（遮罩、标题、正文、取消/删除） | `F12D9DEBAF8E36312F1FFD4F8D8320E36A7357ED00DC2D600E2381C9DA4B11E5` |
| `p1-dialog-dismissed-20261105.png` | Escape 关闭确认框后的设置页 | `335D3A887A3C2868ECE62927011B335CACD4BCF52AB576ECE0FE598CF96D62A7` |
| `p1-settings-20261105.png` | 设置页（浅色、中文）：外观与语言、网络与代理、诊断与日志 | `AF0364F0A8568F3538B97EDD587915193F345C589DC5EBBDD7EE73C30A94B04C` |
| `p1-min-window-20261105.png` | 最小窗口（约 720×520 逻辑，内容滚动，底部导航完整） | `05BBDE2A7A1B11842F0F4DC1213075117A485936209B2D2E3A6B8963A7BB5F0E` |
| `p1-dark-en-20261105.png` | 代理页（深色、英文） | `11309FE8853D42FE2FE87232CC49C879979660D67F5F4A61895B31DB14187451` |

## 复现步骤

```powershell
cd D:\codex\clashstudio
. .\dev-env.ps1
cargo build --manifest-path desktop-gpui\Cargo.toml
.\desktop-gpui\target\debug\clash-studio-gpui.exe
```

- 导航：底部七项。
- 主题/语言：标题栏右侧太阳图标与“文”按钮。
- 确认框：设置与日志 → 删除示例订阅；Escape 关闭。
- 搜索：代理页右上搜索框输入中文或英文。

## 证据边界

- 截图证明原生窗口与交互路径，不证明后端、内核、托盘、系统代理或 Linux 行为。
- 未截图的平台与环境均视为“待验证”。



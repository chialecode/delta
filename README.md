<div align="center">

<img src="crates/delta-desktop/assets/icon.svg" width="96" alt="DELTA">

# DELTA

### 行情、图表与复盘，留在本地。

**下载并增量更新 OKX 现货与永续历史 K 线，在一个安静的原生桌面窗口里自由看图与画线。**<br>
无需浏览器内核或外部运行库，桌面界面与内置命令行共用同一套本地数据集。<br>
所有行情数据、画线标注与加密凭据留在你的电脑上，零账号、零遥测。

[![License](https://img.shields.io/badge/license-MIT-111111)](LICENSE) [![CI](https://img.shields.io/github/actions/workflow/status/delta/ci.yml?label=CI&color=111111)](本地工程记录) ![Windows](https://img.shields.io/badge/Windows_10%2F11-0078D4?logo=windows&logoColor=white)

**[快速开始](#快速开始)** &nbsp;·&nbsp; **[上手指南](docs/guides/quick-start.md)** &nbsp;·&nbsp; **[参考文档](docs/reference/cli-and-packaging.md)** &nbsp;·&nbsp; **[更新日志](CHANGELOG.md)** &nbsp;·&nbsp; **讨论区** &nbsp;·&nbsp; **简体中文** · [English](README.en.md)

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-shell-dark.png">
  <img src="docs/assets/hero-shell-light.png" width="900" alt="DELTA 的 K 线图表工作台：左侧可折叠本地标的列表，中央交互蜡烛图与自定义均线、布林带、MACD、悬浮画线条和区间测距，右侧图表设置抽屉">
</picture>

</div>

<br>

## DELTA 适合你吗？

盯盘和复盘常常要在网页图表、临时导出的表格和零散脚本之间来回切换，断网就打不开历史数据，画过的关键支撑线换个周期就找不到了。DELTA 把行情拉取、交互看图和本地数据管理收进一个轻快的原生桌面工作台：

- **本地数据自己掌握**：从 OKX 拉取现货与永续历史 K 线，一键增量更新并自动去重，随时离线回看和浏览原始数据。
- **顺手的专业 K 线与画线**：拖拽平移、光标缩放与实时十字线读数，自由增删自定义指标，拖拽悬浮画线条并把关键标注自动同步到不同周期。
- **桌面与命令行同源**：喜欢点选就用双栏数据工作台，习惯批处理或自动化就用内置命令行，两边读写同一份本地数据。
- **独立安装，安静省心**：开箱即用的原生 Windows 程序，不依赖额外运行库，正式版与开发版严格隔离，升级前自动备份、绝不强杀窗口。

如果你想在 Windows 上拥有一套离线可用的本地 K 线数据工作台与专业图表工具，DELTA 适合你。如果你只需要手机端实时盯盘，或者现在就需要完整的多市场记账账本与 AI 复盘终端，相关模块仍在陆续重建中。

支持 Windows 10 和 Windows 11（64 位），提供每用户免提权安装与便携模式。

## 快速开始

**1 · 获取并启动**。当前仓库处于业务重建期，尚无公开预构建发布包，直接从源码编译即可启动桌面工作台：

```powershell
git clone 本地工程记录
cd delta
cargo run -p delta-desktop --bin delta
```

<sub>需要 Windows 10/11（64 位）、Rust `1.100.0`（由 `rust-toolchain.toml` 自动锁定）与 MSVC Build Tools。源码运行默认隔离在开发数据目录，也可用 `--data-dir`、`DELTA_DATA_DIR` 或在程序同级放置 `.delta-portable` 标记启用便携模式，绝不触碰正式版 `%LOCALAPPDATA%\delta`。本地构建每用户安装包（需 Python 3.12+ 与 NSIS 3.13）及备份恢复步骤见 [上手指南](docs/guides/quick-start.md)；通过 Windows“已安装的应用”卸载仅删除程序文件，用户数据与备份默认保留。</sub>

**2 · 拉取行情**。打开左侧 **数据** 页，选好现货或永续标的、周期与时间范围，点击 **下载历史 K 线**——切回图表页时下载会在后台继续。

**3 · 看图与画线**。在 **图表** 页切换不同周期、打开右侧 **图表设置** 抽屉定制指标，或选中画线工具直接在图上标注关键价位与涨跌区间。

也可以全程在命令行里拉取和查看本地 K 线：

```powershell
cargo run -p delta-cli -- kline symbols --market spot --online                                        # 浏览 OKX 在线现货标的
cargo run -p delta-cli -- kline download --symbol BTC-USDT --market spot --timeframe 15m --range 30d  # 拉取历史 K 线
cargo run -p delta-cli -- kline update --symbol BTC-USDT --market spot --timeframe 15m                # 增量补齐最新 K 线
cargo run -p delta-cli -- kline list                                                                  # 查看本地数据集摘要
cargo run -p delta-cli -- kline read --symbol BTC-USDT --market spot --timeframe 15m --limit 5        # 读取最近 5 根 K 线
```

## 功能

### 交互 K 线图表与画线

流畅浏览已下载的现货与永续合约行情，把常用的多周期切换、技术指标定制与价位标注收进同一个简洁工作区。

| | |
| :-- | :-- |
| **本地标的侧栏** | 可折叠的本地标的列表，支持按名称搜索、按现货或永续筛选，一键切图并同步涨跌色 |
| **多周期与定制指标** | 支持 1 分钟到 1 周共 8 种周期；主图可自由增删最多 12 条自定义颜色与线宽的均线（MA / EMA）及布林带，副图支持成交量、MACD 与 RSI |
| **悬浮画线条** | 可随意拖拽的悬浮工具栏支持水平线、趋势线与区间测距，内置 80 色与透明度、5 种线型、画线锁定及精确坐标编辑 |
| **跨周期同步** | 把关键支撑与阻力画线设为跨周期同步，切到其他时间级别依然清晰可见 |

### 双栏数据工作台

在一个页面里完成历史 K 线拉取、本地数据集管理与原始明细核对，不用再翻文件夹或手动合并表格。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/data-workbench-dark.png">
  <img src="docs/assets/data-workbench-light.png" width="900" alt="DELTA 的双栏数据工作台：左侧可折叠 OKX 现货与永续下载面板，右侧汇总卡片、本地数据集一键增量更新表与原始 OHLCV 明细预览">
</picture>

| | |
| :-- | :-- |
| **后台稳定下载** | 自动分页拉取并处理限流退避，切换页面时任务在后台保持运行，随时可安全取消 |
| **一键增量更新** | 仅补充最新缺失的 K 线并去重合并到本地数据集，省时也不留重复记录 |
| **原始明细即点即看** | 顶部汇总本地数据集数量与磁盘占用，下方直接查看最新或最早 50 条原始开高低收成交量明细 |
| **桌面与命令行互通** | 图形界面与 `delta-cli kline` 读写完全一致的本地行情目录，随时互换使用 |

### 轻快可靠的桌面体验

整套应用编译为独立原生 Windows 程序，无需额外安装运行库，日常最小化到托盘安静待命，升级和配置变更都以不丢数据为前提。

| | |
| :-- | :-- |
| **沉浸窗口与独立设置** | 深浅主题随系统或一键切换，右侧抽屉按需展开，独立设置窗口实时同步外观、涨跌配色与关闭托盘策略 |
| **开箱即用零外部依赖** | 静态打包原生程序，干净 Windows 电脑直接运行，无需预装 Python、浏览器运行环境或额外运行库 |
| **签名更新与优雅退出** | 正式版更新独立校验数字签名并在安装前自动留存数据备份；升级时请运行中窗口保存并温和退出，绝不强杀进程 |
| **布局防损坏自愈** | 窗口与图表布局原子写入，即便配置文件意外损坏也能自动回退默认设置，不卡死启动 |

### 还有

- **双通道隔离**：正式版与开发版可以同机并存，各自拥有独立的安装目录、数据目录、托盘实例与加密凭据。
- **规划与重建中**：美股 / ETF 多源行情与先进先出资产账本、交易复盘笔记与只读 AI 问答、历史 K 线遮挡训练以及策略研究正在分阶段重建合入，详见 [实施路线](docs/engineering/delivery-plan.md)。

## 文档

| | |
| :-- | :-- |
| **[快速上手指南](docs/guides/quick-start.md)** | 环境准备、本地启动、行情下载与图表体验、本地打包与备份恢复 |
| **[命令行与运维参考](docs/reference/cli-and-packaging.md)** | 启动参数、`delta-cli kline` 命令、环境变量、凭据与安装退出码 |
| **[全部文档索引](docs/README.md)** | 用户与运维文档、设计草案与 [实施路线](docs/engineering/delivery-plan.md) |
| **[架构与开发者指南](docs/design/system-architecture.md)** | 系统架构与 [贡献指南](CONTRIBUTING.md) |

## 隐私与数据

正式版的数据保存在本机 `%LOCALAPPDATA%\delta`，开发版与源码运行隔离在独立目录中，互不读写。DELTA 没有云端账号，不做任何遥测或使用行为上报；联网仅在你主动下载更新行情或正式版检查更新时发生。本机保存的外部 API 凭据按当前 Windows 用户系统加密存放，更新前的数据备份会自动排除凭据目录并校验路径安全；卸载仅删除程序文件，你的行情数据与备份默认保留。安全问题私密上报请见 [`SECURITY.md`](SECURITY.md)。

<a id="许可"></a>
## 社区与许可证

有问题、使用反馈或功能建议，欢迎到 **GitHub Discussions** 交流；参与贡献请阅读 [`CONTRIBUTING.md`](CONTRIBUTING.md)。

本项目自有源码与文档采用 **[MIT](LICENSE)** 许可证，第三方开源依赖声明见 [`THIRD-PARTY-NOTICES.txt`](THIRD-PARTY-NOTICES.txt)。代码许可不授予任何行情数据的使用或再分发权，数据来源条款见 [技术选型](docs/engineering/technology-selection.md)。

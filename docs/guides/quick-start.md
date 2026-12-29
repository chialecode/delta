# DELTA 快速上手指南

本文面向首次从源码运行、体验 OKX K 线图表与数据工作台、本地打包安装或评估 DELTA 的 Windows 用户与开发者，对应当前 `main` 上已落地的 **3 区纯 Rust NSH 工作台、K 线图表进阶、双栏数据工作台、独立设置窗口与 `delta-cli kline`**（含完整 M3 平台安全、安装与更新基线；后续美股/FIFO 账本与只读 AI 业务模块按 [实施路线](../engineering/delivery-plan.md) 逐步重建）。完整子命令与环境变量速查见 [CLI 与打包运维参考](../reference/cli-and-packaging.md)。

## 1. 环境准备（Windows 10/11 x64）

| 工具 | 要求 | 用途说明 |
| --- | --- | --- |
| **Rust 工具链** | `1.100.0`（`x86_64-pc-windows-msvc`） | 由根目录 `rust-toolchain.toml` 自动锁定，编译全部 3 个工作区 crate |
| **MSVC Build Tools** | Visual Studio Build Tools（C++ 桌面生成工具 + Windows SDK） | 提供 `x86_64-pc-windows-msvc` 链接器与静态 CRT（`+crt-static`）库 |
| **Python** | `3.12+`（仅标准库） | 仅用于仓库门禁、NSIS 拉取与截图校验脚本；应用运行时零 Python 依赖 |
| **NSIS** | `3.13`（按需本地打包时拉取） | 固定版本安装器编译器，由 `scripts/fetch_nsis.py` 校验 SHA-256 自动解压至 `.local/tools/nsis-3.13/` |

建议在仓库根目录的当前 PowerShell 会话中限制并行构建与关闭增量缓存（控制内存与 `target/` 体积）：

```powershell
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_INCREMENTAL = '0'
```

## 2. 隔离运行源码构建与体验 K 线工作台

源码构建默认编译为 `source` 通道，永远拒绝读写正式版 `%LOCALAPPDATA%\delta`；手工运行建议显式将应用数据根与用户文件根指向仓库内忽略目录 `.local/`，避免与本机已安装的 `delta-dev` 争夺 `delta.lock` 独占锁：

```powershell
$env:DELTA_DATA_DIR = Join-Path (Get-Location) '.local/demo-data'
$env:DELTA_DOCUMENTS_DIR = Join-Path (Get-Location) '.local/demo-documents'

cargo run -p delta-desktop --bin delta                             # 启动 3 区纯 Rust NSH 桌面工作台
cargo run -p delta-desktop --bin delta -- --build-info             # 输出版本、通道与源码指纹 JSON
cargo run -p delta-desktop --bin delta -- --background             # 仅驻留系统托盘，不弹出主窗口
cargo run -p delta-desktop --bin delta -- --ui-smoke               # 静音隐藏窗口自检（0 可见窗口）
```

### 快速体验 OKX K 线数据与图表进阶

桌面端与 `delta-cli kline` 读写同一 `<data_dir>\market_data\` 目录，任选一种方式即可拉取本地行情数据并在图表页交互分析：

1. **方式 A · 图形界面双栏数据工作台**：
   - 点击左侧窄图标栏的 **数据** 按钮进入双栏 Master-Detail 工作台；
   - 在左侧折叠面板选择市场（现货 / 永续）、标的（如 `BTC-USDT`）、2×4 周期（如 `15m`）与 2×2 日期范围（如最近 7 天 / 30 天），点击 **下载历史 K 线**（切换回图表页时下载仍在后台保活，顶部沉浸式标题栏会显示实时进度药丸）；
   - 下载完成后可在右侧主表一键 **增量更新**、查看下方真实 `candles.csv` 的最新/最早 50 条 OHLCV 预览，或点击 **图表** 直接打开交互 K 线页。
2. **方式 B · 命令行 `delta-cli kline`**：

```powershell
cargo run -p delta-cli -- kline symbols --market spot --online     # 查询 OKX 在线现货标的目录
cargo run -p delta-cli -- kline download --symbol BTC-USDT --market spot --timeframe 15m --range 7d
cargo run -p delta-cli -- kline update --symbol BTC-USDT --market spot --timeframe 15m
cargo run -p delta-cli -- kline list                               # 列出已下载的本地数据集与最新收盘/涨跌摘要
cargo run -p delta-cli -- kline read --symbol BTC-USDT --market spot --timeframe 15m --limit 5
```

3. **图表进阶与独立设置窗口**：
   - 在 **图表** 页可通过左侧可折叠 **本地标的** 栏快速搜索与切图；支持拖拽平移、光标锚定滚轮缩放、悬停十字线与实时 OHLCV 读数；
   - 展开右侧 **图表设置** 抽屉可自由增删最多 12 条自定义周期/颜色/线宽的 MA / EMA、开关 BOLL 与切换 Volume / MACD / RSI 副图；
   - 选中画线工具绘制水平线、趋势线或区间测距，点击选中画线后弹出可拖拽 **悬浮画线条**（10×8 80 色与透明度、1–4px 线宽、5 种线型、锁定、跨周期同步及精确坐标编辑）；
   - 点击左侧图标栏底部齿轮可打开 **独立非模态设置窗口**，实时同步外观主题（浅色/深色/跟随系统）、红涨绿跌/绿涨红跌与窗口关闭托盘策略（写入 `<data_dir>\settings\layout.json`，坏档自动自愈回退）。

## 3. 本地打包与安装 `delta-dev`（NSIS 3.13 按用户免 UAC）

本地打包需要固定版本 NSIS `3.13`（`crates/delta-cli/installer/delta.nsi` 会在编译期拒绝任何非 `v3.13` 版本），且构建过程会强制启用 `-C target-feature=+crt-static` 并执行纯 Rust PE 导入表审查，确保产物零外部 MSVC 运行库依赖：

```powershell
python -B scripts/fetch_nsis.py                                    # 校验 SHA-256 并解压 NSIS 3.13 至 .local/tools/nsis-3.13/
python scripts/local_install.py install                            # 从干净的 local 检查并更新已安装的 delta-dev
```

全新环境先确认已无旧安装和资料，再从干净的 `local` 依次运行 `cargo run -p delta-cli -- package-build` 和 `cargo run -p delta-cli -- install-dev`。核对启动后运行 `python scripts/local_install.py init` 建立基线。

关键行为说明：

- **安装位置与隔离**：`delta-dev` 固定安装至 `%LOCALAPPDATA%\Programs\delta-dev`，数据存于 `%LOCALAPPDATA%\delta-dev`，与正式版 `delta`（`%LOCALAPPDATA%\Programs\delta` / `%LOCALAPPDATA%\delta`）物理隔离、可同机并存。
- **零强杀优雅升级**：覆盖安装检测到运行中的同身份实例时，经同 SID 控制管道发送 `quit-for-update` 并最多等待 35 秒；若实例忙碌、保存失败或超时，安装器按确定退出码中止（`3`/`4`/`5`/`8`）并保留旧版本，绝不强杀进程。
- **快捷方式与卸载**：首次静默安装创建开始菜单与桌面快捷方式；覆盖升级永不重建或改写已有开始菜单快捷方式；卸载请通过 Windows “设置 → 应用 → 已安装的应用” 执行，卸载只删除程序文件，完整保留应用数据目录（含 `market_data/` 与 `settings/`）与用户文档目录。
- **临时关闭本地自动安装**：设置 `$env:DELTA_DEV_AUTO_INSTALL = '0'` 可让 `install-dev` 跳过对 `delta-dev` 的实际安装并输出跳过回执。

## 4. SmartScreen 提示与 Ed25519 更新验签

DELTA 明确分离 **Windows 系统级代码签名** 与 **应用内更新签名校验**：

- **SmartScreen 提示**：当前本地或预发布构建的 NSIS 安装包没有商业 Authenticode 代码签名。双击安装时如触发 Windows SmartScreen 警告，请先核对安装包来源与 `*.package.json` 旁车文件中的 SHA-256，确认可信后再放行。
- **Ed25519 在线更新校验**：正式版（`delta`）在线更新独立使用编译内置公钥（`crates/delta-app/src/release-signing-key.json`）校验 `latest.json` 与 `*.sig` 的 `delta-update-v1` 签名、版本号、文件大小、SHA-256 及通道匹配；`delta-dev` 与源码构建不联网检查更新。
- **本地验证与隔离演练**：

```powershell
cargo run -p delta-cli -- release-rehearse                         # 在隔离 delta-test 身份演练签名升级与篡改拒装
cargo run -p delta-cli -- release-verify --dir tests/fixtures/release/v0.1.1 --version 0.1.1  # 使用内置公钥核验离线回归夹具
```

## 5. 更新前快照备份与数据恢复

正式版应用内更新在启动新安装器前，会强制对应用数据目录执行纯文件级快照备份（见 `crates/delta-app/src/backup.rs`），备份失败会以 `UPDATE_BACKUP_FAILED` 阻止更新继续：

- **备份路径**：默认写入 `<文档>\delta\backups\pre-update-<目标版本>-<UTC时间戳>\`（开发/测试通道对应 `<文档>\delta-dev\backups\`），目录内包含 `backup-manifest.json`（记录 `BACKUP_SCHEMA_VERSION = 1`、`created_at`、`app_version` 及全部文件 SHA-256）与 `files/` 数据副本。
- **安全边界**：备份显式排除 `credentials/`（防止 DPAPI 加密凭据随快照扩散）、`backups/`、`updates/`、`delta.lock` 与 `.tmp`/`.part` 临时文件，并逐段检查路径链拒绝符号链接与 NTFS Junction 逃逸。
- **手工恢复步骤**：
  1. 从托盘菜单完全退出 DELTA，确认应用数据目录中的 `delta.lock` 已释放。
  2. 核对目标备份目录中 `backup-manifest.json` 所列文件的 SHA-256 校验值（可用 `Get-FileHash -Algorithm SHA256` 核验）。
  3. 将原数据目录重命名留底后，把 `files/` 下的 `settings/`、`market_data/` 等文件复制回 `%LOCALAPPDATA%\delta[-dev]\`。
  4. 重新启动应用；由于 `credentials/` 不随快照备份，若迁移到新目录或新机器需重新录入凭据。

## 6. 日常验证与常见排障

```powershell
python -B scripts/quick_gate.py                                    # 日常快速门禁（文档、格式、单测、按需 Cargo）
cargo test -p delta-desktop --test uishots --locked                # 运行 NSH 无头几何断言与离屏 PNG 渲染校验
python -B scripts/capture_docs_shots.py                            # 重新导出 docs/assets/{hero-shell,data-workbench}-{light,dark}.png
```

| 现象 | 常见原因与处理 |
| --- | --- |
| 启动报 `DATA_DIR_LOCK_FAILED` / `another delta instance holds exclusive lock` | 同数据目录已有 DELTA 进程（可能在托盘中）运行；从托盘退出或指定独立的 `DELTA_DATA_DIR` |
| `package-build` 提示缺少 `makensis.exe` | 先执行 `python -B scripts/fetch_nsis.py`，或将已有 NSIS `3.13` 路径写入 `$env:DELTA_MAKENSIS` |
| `install-dev` 报 `INSTALL_DEV_DOWNGRADE` | 当前已安装的 `delta-dev` 版本不低于待装包；重新执行 `package-build` 生成更新版本号或先卸载旧开发版 |
| `cargo run` 拒绝 `--channel release` | 源码构建强制隔离正式通道（`D-26`），不能读写 `%LOCALAPPDATA%\delta` |

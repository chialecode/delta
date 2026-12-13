<div align="center">

<img src="crates/delta-desktop/assets/icon.svg" width="96" alt="DELTA">

# DELTA

### Market data, charts, and review — right on your desk.

**Download and incrementally update OKX spot and perpetual historical K-lines, then chart and annotate freely in a calm native desktop window.**<br>
No browser runtime or external dependencies to install; the desktop app and built-in CLI share one local dataset store.<br>
Every candle, drawing, and encrypted credential stays on your machine — zero accounts, zero telemetry.

[![License](https://img.shields.io/badge/license-MIT-111111)](LICENSE) [![CI](https://img.shields.io/github/actions/workflow/status/delta/ci.yml?label=CI&color=111111)](本地工程记录) ![Windows](https://img.shields.io/badge/Windows_10%2F11-0078D4?logo=windows&logoColor=white)

**[Quick Start](#quick-start)** &nbsp;·&nbsp; **[Quick Start Guide (zh-CN)](docs/guides/quick-start.md)** &nbsp;·&nbsp; **[Reference (zh-CN)](docs/reference/cli-and-packaging.md)** &nbsp;·&nbsp; **[Changelog](CHANGELOG.md)** &nbsp;·&nbsp; **Discussions** &nbsp;·&nbsp; [简体中文](README.md) · **English**

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-shell-dark.png">
  <img src="docs/assets/hero-shell-light.png" width="900" alt="DELTA K-line charting workbench: collapsible local watchlist on the left, interactive candlesticks with custom MA/BOLL/MACD indicators, floating drawing toolbar and range measurement in the center, and Chart Display drawer on the right">
</picture>

</div>

<br>

## Is DELTA for you?

Charting and trade review often end up split across browser tabs, exported spreadsheets, and ad-hoc scripts — go offline and your history disappears, switch timeframes and your key levels vanish. DELTA brings market-data fetching, interactive charting, and local dataset management into one fast native desktop workspace:

- **Own your local history**: Fetch OKX spot and perpetual historical K-lines, top up new bars in one click with automatic deduplication, and inspect raw data offline anytime.
- **Responsive charting and drawings**: Drag to pan, zoom around the cursor, read live OHLCV crosshairs, customize indicators freely, and sync key support/resistance drawings across timeframes.
- **Desktop and CLI in sync**: Click through the dual-pane data workbench or script downloads with the built-in CLI — both read and write the exact same local datasets.
- **Self-contained and reliable**: Native Windows app with zero external runtimes, strict release/dev isolation, automatic pre-update backups, and graceful upgrades that never force-kill windows.

If you want an offline-capable local K-line data workbench and interactive charting app on Windows, DELTA is for you. If you only need mobile live quotes — or need a complete multi-market ledger and AI review terminal right today — those business modules are still being rebuilt step by step.

Supports Windows 10 and Windows 11 (64-bit) with non-elevated per-user installation and portable mode.

## Quick Start

**1 · Clone and launch**. DELTA is actively rebuilding its business modules with no prebuilt GitHub Releases yet — build and launch the desktop workbench straight from source:

```powershell
git clone 本地工程记录
cd delta
cargo run -p delta-desktop --bin delta
```

<sub>Requires Windows 10/11 (64-bit), Rust `1.100.0` (pinned by `rust-toolchain.toml`), and MSVC Build Tools. Source runs stay isolated in the dev data directory (or redirect with `--data-dir`, `DELTA_DATA_DIR`, or a `.delta-portable` marker next to the binary for portable mode) and never touch release data in `%LOCALAPPDATA%\delta`. See the [Quick Start Guide (zh-CN)](docs/guides/quick-start.md) for local per-user packaging (Python 3.12+ and NSIS 3.13) and backup recovery; uninstalling via Windows Installed Apps removes only program binaries and preserves your data and backups by default.</sub>

**2 · Download market data**. Open the **Data** tab on the left, choose a spot or perpetual market, symbol, timeframe, and date range, then click **Download** — downloads keep running smoothly in the background if you switch back to charts.

**3 · Chart and annotate**. Switch timeframes on the **Chart** tab, open the right **Chart Display** drawer to configure indicators, or grab a drawing tool to mark key price levels and ranges.

You can also fetch and inspect local K-lines directly from the terminal:

```powershell
cargo run -p delta-cli -- kline symbols --market spot --online                                        # Browse live OKX spot symbols
cargo run -p delta-cli -- kline download --symbol BTC-USDT --market spot --timeframe 15m --range 30d  # Download historical K-lines
cargo run -p delta-cli -- kline update --symbol BTC-USDT --market spot --timeframe 15m                # Incrementally fetch newest bars
cargo run -p delta-cli -- kline list                                                                  # List local dataset summaries
cargo run -p delta-cli -- kline read --symbol BTC-USDT --market spot --timeframe 15m --limit 5        # Read the latest 5 candles
```

## Features

### Interactive K-Line Charting & Drawings

Explore downloaded spot and perpetual datasets in a crisp native canvas with fast timeframe switching, customizable technical indicators, and persistent annotations.

| | |
| :-- | :-- |
| **Local watchlist** | Collapsible sidebar to search local datasets, filter spot or perpetual markets, and switch charts in one click with synced candle colors |
| **Timeframes & indicators** | Switch across 8 timeframes from 1m to 1w; overlay up to 12 custom-colored MA/EMA lines and Bollinger Bands, plus Volume, MACD, and RSI sub-panes |
| **Floating drawing toolbar** | Drag anywhere on the canvas to draw horizontal lines, trendlines, and range measurements with 80 colors, opacity, 5 line styles, locking, and exact coordinate editing |
| **Cross-timeframe sync** | Mark key support and resistance drawings to sync across timeframes so your levels follow you as you zoom in or out |

### Dual-Pane Data Workbench

Download historical candles, manage local datasets, and inspect raw OHLCV records in a single view without juggling folders or spreadsheets.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/data-workbench-dark.png">
  <img src="docs/assets/data-workbench-light.png" width="900" alt="DELTA Dual-Pane Data Workbench: collapsible OKX spot and perpetual download panel on the left, KPI summary strip, local dataset table with one-click incremental updates, and raw OHLCV candle preview on the right">
</picture>

| | |
| :-- | :-- |
| **Resilient background fetch** | Paginates automatically with rate-limit backoff, keeps running across page switches, and cancels cleanly at any time |
| **One-click incremental update** | Fetches only the newest missing bars and merges them into deduplicated local CSV datasets |
| **Instant candle preview** | Summarizes dataset count and disk usage at the top, with instant inspection of the latest or earliest 50 OHLCV candles below |
| **Shared CLI & desktop store** | The desktop workbench and `delta-cli kline` share the exact same local market-data store with zero extra conversion |

### Fast, Reliable Native Desktop

Compiled as a self-contained native Windows binary with zero external runtimes, built to sit quietly in your system tray and upgrade without risking your data.

| | |
| :-- | :-- |
| **Immersive shell & settings** | Light/dark themes that follow Windows or toggle in one click, collapsible side drawers, and a standalone Settings window synced live with your workspace |
| **Zero runtime setup** | Statically linked native executable that runs on a fresh Windows PC with no Python, browser engine, or extra redistributables |
| **Signed updates & graceful exit** | Release updates verify digital signatures and create a verified backup before installing, asking running windows to save and exit cleanly without ever force-killing |
| **Self-healing layout** | Window and chart preferences save atomically and recover cleanly to safe defaults if a layout file is ever corrupted |

### Also

- **Dual-channel isolation**: Release and dev builds coexist cleanly on the same machine with separate install paths, data folders, tray instances, and encrypted credentials.
- **In progress**: US equity & ETF multi-source data and FIFO asset ledger, trade review notes with read-only AI Q&A, historical K-line replay training, and strategy research are being rebuilt in stages — see the [Delivery Plan (zh-CN)](docs/engineering/delivery-plan.md).

## Documentation

| | |
| :-- | :-- |
| **[Quick Start Guide (zh-CN)](docs/guides/quick-start.md)** | Windows setup, isolated source runs, OKX K-line download and charting walkthrough, packaging, and backup recovery |
| **[CLI & Operations Reference (zh-CN)](docs/reference/cli-and-packaging.md)** | Launch flags, `delta-cli kline` commands, environment variables, credentials, and installer exit codes |
| **[Full Docs Index (zh-CN)](docs/README.md)** | User and operations docs, design drafts, and [Delivery Plan (zh-CN)](docs/engineering/delivery-plan.md) |
| **[Architecture & Developer Guide (zh-CN)](docs/design/system-architecture.md)** | System architecture and [Contributing](CONTRIBUTING.md) |

## Privacy & Data

Release data lives locally under `%LOCALAPPDATA%\delta`, while dev installs and source runs stay isolated in their own directories and never touch release data. DELTA has no cloud accounts and collects zero telemetry; network requests happen only when you explicitly download or update market data, or when release builds check for updates. Saved external API credentials are encrypted locally per Windows user via built-in Windows data protection and are excluded from pre-update backups; uninstalling removes only program binaries while keeping your market data and backups intact. See [`SECURITY.md`](SECURITY.md) for private security reporting.

## Community & License

Share questions, feedback, and ideas in **GitHub Discussions**; see [`CONTRIBUTING.md`](CONTRIBUTING.md) to contribute.

Own source code and documentation are licensed under **[MIT](LICENSE)**; third-party notices live in [`THIRD-PARTY-NOTICES.txt`](THIRD-PARTY-NOTICES.txt). The code license grants no market-data usage or redistribution rights; see [Technology Selection (zh-CN)](docs/engineering/technology-selection.md).

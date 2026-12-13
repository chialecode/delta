<div align="center">

<img src="crates/delta-desktop/assets/icon.svg" width="88" alt="DELTA">

# DELTA

### 100% Pure-Rust Native Desktop Market Charting, Data Workbench & Investment Review Terminal

**A local-first market data foundation, interactive K-line charting workbench, personal asset ledger, and trade review terminal for US equities, ETFs, and crypto spot.**<br>
Built in 100% pure Rust with static CRT (`+crt-static`) — zero Python runtime, zero QuickJS, zero WebView2.<br>
Current `main` ships the `longbridge/nsh` **3-zone immersive desktop workbench, K-Line Chart Pro (watchlist / custom indicators / floating drawing toolbar), Dual-Pane OKX Data Workbench, standalone Settings window, and `delta-cli kline`** on top of the hardened M3 security, signed-update, and NSIS installer baseline.

[![License](https://img.shields.io/badge/license-MIT-111111)](LICENSE) [![CI](https://img.shields.io/github/actions/workflow/status/delta/ci.yml?label=CI&color=111111)](本地工程记录) [![Rust](https://img.shields.io/badge/Rust-1.100.0-111111)](#architecture) [![UI](https://img.shields.io/badge/UI-longbridge%2Fnsh-111111)](#architecture) [![Stage](https://img.shields.io/badge/stage-NSH_K--Line_Chart_Pro_%2B_M3-111111)](#current-status--scope)<br>
![Windows](https://img.shields.io/badge/Windows_10%2F11_x64-0078D4?logo=windows&logoColor=white)

**[Quick Start](#quick-start)** &nbsp;·&nbsp; **[Quick Start Guide (zh-CN)](docs/guides/quick-start.md)** &nbsp;·&nbsp; **[CLI & Ops Reference (zh-CN)](docs/reference/cli-and-packaging.md)** &nbsp;·&nbsp; **[Scope](#current-status--scope)** &nbsp;·&nbsp; **[Architecture](#architecture)** &nbsp;·&nbsp; **[Docs Index (zh-CN)](docs/README.md)** &nbsp;·&nbsp; **[Changelog](CHANGELOG.md)** &nbsp;·&nbsp; **Discussions** &nbsp;·&nbsp; [简体中文](README.md) · **English**

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/hero-shell-dark.png">
  <img src="docs/assets/hero-shell-light.png" width="880" alt="DELTA 3-zone pure-Rust NSH K-Line Chart Pro preview: immersive 40pt titlebar, left icon rail, collapsible local watchlist, pure-Rust Canvas/Painter candlestick chart with MA/BOLL/MACD custom indicators, draggable floating drawing toolbar, and right Chart Display drawer">
</picture>

</div>

<br>

## Is DELTA for you?

DELTA (**Delta + Evaluation + Ledger + Training + Analyzer**) consolidates multi-source market and FX snapshots, local K-line charting, a FIFO asset ledger, trade review notes, historical K-line training, and auditable read-only AI Q&A into one local-first pure-Rust desktop application instead of scattered tabs, spreadsheets, and untraceable scripts.

- **100% Pure Rust & Zero External Runtime Dependencies ([D-22 (zh-CN)](docs/decisions/confirmed-decisions.md))**: Desktop UI runs on `longbridge/nsh` + `longbridge/nsh-longbridge` with pure-Rust `Canvas`/`Painter` candlestick, indicator, and drawing rendering; release binaries link statically via `-C target-feature=+crt-static` with a pure-Rust PE import-table audit to eliminate missing VC++ runtime crashes on clean Windows hosts.
- **Ready-to-Run OKX K-Line Chart Pro & Dual-Pane Data Workbench (Shipped)**: Paginated OKX Public v5 spot/swap K-line downloads and one-click incremental updates, deduplicated local CSV storage, collapsible symbol watchlist, customizable MA/EMA/BOLL/Volume/MACD/RSI indicator configuration, draggable floating drawing toolbar (horizontal line, trendline, measure range, 80-color matrix + opacity, 5 line styles, lock, cross-timeframe sync), dual-pane Master-Detail OHLCV preview, and shared `delta-cli kline`.
- **Production-Grade Desktop Operations & Security Baseline (Shipped)**: Physical release/dev channel isolation, Win32 system tray residency and standalone non-modal Settings window, Win32 DPAPI channel-entropy encrypted credentials, Ed25519 signed update verification, symlink-safe pre-update SHA-256 snapshot backups, pinned NSIS `3.13` per-user non-UAC installer, and zero-force-kill graceful upgrades.

If you want a local-first pure-Rust Windows K-line download and interactive charting workbench today — or want to evaluate pure-Rust native desktop architecture, signed updates, and automated gates — current `main` compiles and runs out of the box; full multi-market FIFO bookkeeping and read-only AI review modules are being rebuilt step by step across M1–M7 per [D-43 (zh-CN)](docs/decisions/confirmed-decisions.md#d-43).

## Current Status & Scope

> This repository is actively rebuilding business modules on the D-43 pure-Rust NSH architecture (the legacy `gpui-kit` frontend was retired; no public GitHub Releases yet, and earlier records live in the [Evidence Index (zh-CN)](docs/evidence/README.md)). The table below separates shipped 3-crate capabilities on `main` from planned rebuild modules (per-requirement tracking in [traceability.json (zh-CN)](docs/delivery/traceability.json): 62 `planned` / 3 `implemented`):

| Capability Domain | Status | Current Reality |
| --- | :---: | --- |
| **3-Zone Pure-Rust NSH Workbench & K-Line Chart Pro (`delta-desktop`)** | Built | Immersive `TitleBarStyle::Hidden` 40pt titlebar, 3-zone layout (left icon rail, central workspace, expandable right drawer + right icon rail), standalone non-modal Settings window; interactive `ChartPage` (collapsible local watchlist, 8 timeframes, drag pan / cursor-anchored zoom / crosshair OHLCV readout, customizable up to 12 MA/EMA lines + BOLL/Volume/MACD/RSI, draggable floating drawing toolbar with 80 colors, opacity, 5 dash styles, lock, cross-timeframe sync, and exact coordinate editor); dual-pane Master-Detail `DataPage` (collapsible download panel, KPI filter strip, one-click incremental update, `candles.csv` OHLCV preview); Win32 tray, atomic `settings/layout.json`, and headless geometry / Direct2D offscreen PNG gates |
| **OKX Market-Data Engine & Platform Security Core (`delta-app`)** | Built | `market_data` module (OKX Public v5 spot/swap paginated history fetch, rate-limit backoff, cancelable downloads persisting across page switches, incremental updates, channel-isolated deduplicated storage, and per-timeframe `drawings.json` / cross-timeframe `synced_drawings.json`); compile-time identity and version derivation, dual-channel path isolation and `delta.lock`, D-25 quiet process/window sentinels, single-instance mutex and same-SID named-pipe IPC, D-32 Win32 DPAPI channel-entropy credentials, D-41 Ed25519 signed updates, and file-level pre-update backup |
| **Market-Data CLI, Packaging & M3 Automated Gates (`delta-cli`)** | Built | `kline` subcommands (`download` / `update` / `list` / `read` / `delete` / `symbols`) backed by `delta_app::market_data`; pinned NSIS `3.13` per-user installer builds and local dev updates (`package-build` / `install-dev`), Ed25519 keygen/sign/verify/rehearse pipeline (`release-keygen\|build\|verify\|rehearse`), control pipe and credential commands, `+crt-static` PE import audit, and `verify-stage --stage M3` |
| **US Equity/ETF Multi-Source Data & SQLite FIFO Ledger (M1)** | Planned Rebuild | US equity/ETF daily bars and FX snapshots, corporate actions, FIFO cost-basis ledger, and multi-source reconciliation per [ADR-0004 (zh-CN)](docs/decisions/0004-nsh-clean-shell.md) |
| **Review Workbench & Read-Only AI Evidence Q&A (M2)** | Planned Rebuild | Period P&L attribution, trade notes, dual-protocol Rust model client, and scope-frozen read-only tool gateway |
| **K-Line Replay Training, Strategy Research & Extensions (M4–M7)** | Planned Rebuild | Visibility-cutoff historical K-line training, practice portfolio analysis, strategy backtesting, and extensions ([Delivery Plan (zh-CN)](docs/engineering/delivery-plan.md)) |

## Quick Start

**1 · Prerequisites & Isolated Source Run**

```powershell
git clone 本地工程记录
cd delta
$env:CARGO_BUILD_JOBS='4'; $env:CARGO_INCREMENTAL='0'
$env:DELTA_DATA_DIR=Join-Path (Get-Location) '.local/demo-data'
$env:DELTA_DOCUMENTS_DIR=Join-Path (Get-Location) '.local/demo-documents'
cargo run -p delta-desktop --bin delta                             # Launch isolated 3-zone pure-Rust NSH workbench
```

<sub>Prerequisites: Windows 10/11 x64, Rust `1.100.0` (pinned by `rust-toolchain.toml`), MSVC Build Tools, and Python `3.12+` (standard-library governance scripts only; zero Python runtime dependency). See [Quick Start Guide (zh-CN)](docs/guides/quick-start.md) for local NSIS `3.13` packaging, SmartScreen verification, and backup recovery; uninstalling via Windows Installed Apps preserves user data by default.</sub>

**2 · Market-Data CLI & Common Gate Commands**

```powershell
cargo run -p delta-cli -- kline download --symbol BTC-USDT --market spot --timeframe 15m --range 7d  # Download OKX K-lines
cargo run -p delta-cli -- kline update --symbol BTC-USDT --market spot --timeframe 15m               # Incrementally update bars
cargo run -p delta-cli -- kline list                                                                 # List local datasets
cargo run -p delta-desktop --bin delta -- --build-info             # Print version, install identity, and source fingerprint
python -B scripts/quick_gate.py                                    # Run everyday fast quality gate (docs/fmt/unittests/scoped Cargo)
cargo test -p delta-desktop --test uishots --locked                # Run headless NSH geometry assertions and offscreen PNG checks
```

## Architecture

The workspace converges on a clean **3-crate unidirectional dependency graph** (single source of truth for file-level inventory: [Repo Map (zh-CN)](docs/dev-rules/repo-map.md); mechanical guards block the desktop shell from pulling in retired or backend crates):

```mermaid
flowchart LR
  Desktop["crates/delta-desktop (delta.exe)<br/>3-Zone NSH Workbench · K-Line Chart Pro · Dual-Pane Data Workbench · Settings Window · Win32 Tray"] --> App["crates/delta-app<br/>market_data (OKX/CSV/drawings) · identity · paths · instance · dpapi · ed25519 · backup"]
  Cli["crates/delta-cli (delta-cli.exe)<br/>kline · package-build · install-dev · release-* · control · verify-stage"] --> App
  App --> Data["Channel-Isolated Local Data<br/>%LOCALAPPDATA%\\delta[-dev]/{market_data,settings,credentials} + delta.lock"]
  Cli --> Installer["NSIS 3.13 Per-User Installer<br/>+crt-static Zero External CRT PE Audit"]
```

## Core Capabilities

### 3-Zone Pure-Rust NSH Workbench, K-Line Chart Pro & Dual-Pane Data Workbench

`delta-desktop` drives the immersive-titlebar main workspace and standalone non-modal Settings window via pure-Rust `nsh` + `nsh-longbridge`, sharing `delta_app::market_data` and channel isolation with `delta-cli kline`.

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/data-workbench-dark.png">
  <img src="docs/assets/data-workbench-light.png" width="840" alt="DELTA Dual-Pane Master-Detail OKX K-Line Data Workbench preview: collapsible left spot/swap download configuration with 2x4 timeframe and 2x2 range grids, right KPI filter strip, Master local datasets table with one-click incremental updates, and Detail candles.csv OHLCV preview table">
</picture>
</div>

| Module | Shipped Capabilities |
| :-- | :-- |
| **3-Zone Workbench & Standalone Settings** | Immersive 40pt draggable titlebar (`TitleBarStyle::Hidden`, native Win11 caption space & light/dark sync), left narrow icon rail (Chart / Data / quick theme toggle / Settings), expandable right sidebar drawer (page-scoped tools + global local datasets), and non-modal Settings window (`Appearance` / `Window & Tray` / `Chart Display` / `Data & About`) synced live over `WorkspaceState` |
| **Interactive K-Line Chart Pro (`ChartPage`)** | Collapsible local watchlist (search, spot/swap filters, candle-color-synced change pills, one-click chart switching); pure-Rust `Canvas`/`Painter` candlesticks with 8 timeframes, drag pan, cursor-anchored wheel zoom, crosshair & live OHLCV readout; customizable MA/EMA (up to 12 lines, periods `1..=2000`, custom color & stroke width) + BOLL overlays and Volume / MACD / RSI sub-panes; draggable floating drawing toolbar with horizontal line, trendline, measure range, 10×8 80-color matrix + opacity, 1–4px widths, 5 dash styles, lock, cross-timeframe sync (`synced_drawings.json`), and exact coordinate editor |
| **Dual-Pane Data Workbench (`DataPage`)** | Collapsible left OKX Public v5 spot/swap download panel (background download persistence across page switches, cancelation, online symbol fetch, 2×4 timeframe grid, 2×2 date range grid); right KPI filter strip, Master local dataset table (one-click incremental update / open chart / delete), and Detail `candles.csv` OHLCV inspector (latest 50 / earliest 50) |
| **Tray, Fault Tolerance & Headless Checks** | Minimize-to-tray on close by default, atomic `settings/layout.json` writes with corrupt-file self-healing, `nsh-testing::Headless` multi-viewport light/dark geometry assertions, Direct2D offscreen PNG checks, and `--ui-smoke` zero-visible-window smoke verification |

### Windows Installation, Upgrade & Ed25519 Verification Contract

`delta-cli` embeds a pure-Rust PE import-table parser and end-to-end update rehearsal pipeline, paired with zero-dependency Python gate scripts for change-scoped CI and read-only weekly release checks (full flags and exit codes in [CLI & Ops Reference (zh-CN)](docs/reference/cli-and-packaging.md)).

| Dimension | Contract Behavior |
| --- | --- |
| **Per-User Non-UAC Install** | Compiles with pinned NSIS `3.13` (`!if "${NSIS_VERSION}" != "v3.13"` hard guard), installs to `%LOCALAPPDATA%\Programs\<identity>`, and refuses to overwrite directories containing another app's `Uninstall.exe` (exit code `7`) |
| **Shortcut Policy ([D-40 (zh-CN)](docs/decisions/confirmed-decisions.md#d-40))** | Silent first install creates Start Menu and Desktop shortcuts; silent overwrite upgrades never recreate or alter Start Menu shortcuts; dev silent upgrades keep Desktop shortcut update cues |
| **Zero-Force-Kill Upgrades** | Installer signals running instances via same-SID control pipe (`quit-for-update`) and waits up to 35s; aborts safely on busy, timeout, or file-lock contention (exit codes `3`/`4`/`5`/`8`) without ever killing processes |
| **SmartScreen vs. Ed25519** | Local/pre-release installers carry no Authenticode signature (旧记录 17); release in-app updates independently verify Ed25519 signatures, version, and channel against the compiled-in public key and reject tampered or cross-channel packages (offline fixtures in [PROVENANCE.md](tests/fixtures/PROVENANCE.md)) |

<details>
<summary><b>Expand: Active CLI Subcommands & Key Environment Variables</b></summary>
<br>

| Subcommand / Env Var | Description |
| --- | --- |
| `delta-cli kline download\|update\|list\|read\|delete\|symbols` | Share `delta_app::market_data` with the desktop UI to download, incrementally update, list, read, delete, and discover OKX spot/swap historical K-lines |
| `delta-cli package-build` / `install-dev` | Build pinned NSIS `3.13` per-user installer (with `+crt-static` PE audit) and silently update local `delta-dev` to tray |
| `delta-cli release-keygen\|build\|verify\|rehearse` | Generate Ed25519 keys, build signed update bundles, verify signatures, and rehearse upgrade plus tamper rejection under isolated `delta-test` |
| `delta-cli control focus\|quit-for-update` | Ask a running instance over the same-SID named pipe to focus or save-and-exit gracefully (never force-kills) |
| `delta-cli credential set\|get\|delete` | Read/write Win32 DPAPI channel-entropy encrypted credentials (`--stdin` required on write; never echoes plaintext) |
| `delta-cli verify-stage --stage M3 --plan-version 1.0` | Execute the full M3 stage gate and record source fingerprint plus reports under `.local/reports/m3/` |
| `DELTA_DATA_DIR` / `DELTA_DOCUMENTS_DIR` | Redirect runtime data and documents directories to isolated paths (never touching installed channels) |
| `DELTA_EXPORT_DOCS_SHOTS=1` / `DELTA_GATE_JOBS` | Export dual-theme Direct2D offscreen workbench PNGs / bound parallel build jobs during full gate runs |

See [CLI & Packaging Reference (zh-CN)](docs/reference/cli-and-packaging.md) for all subcommands, environment variables, and NSIS exit codes.

</details>

### Two-Tier Quality Gates & Local Verification

The repository enforces a two-tier gate model ("everyday quick gate + full stage gate", see [Quality Gates (zh-CN)](docs/dev-rules/quality-gates.md)); all automated runs follow D-25 quiet low-priority constraints (zero popups, zero focus theft, never touching installed `delta` / `delta-dev`):

| Gate Command | When & What It Covers |
| --- | --- |
| `python -B scripts/quick_gate.py` | Everyday development and pre-commit (target <= 5 min): runs `check_docs.py`, `git diff --check`, `cargo fmt --check`, scoped Python script/workflow unit tests, and reverse-dependent-scoped `cargo clippy` & `cargo test` |
| `python -B scripts/capture_docs_shots.py` | After desktop workbench, chart, or theme-token changes: runs headless `delta-desktop` geometry assertions and re-exports/verifies `docs/assets/{hero-shell,data-workbench}-{light,dark}.png` |
| `cargo run -p delta-cli --locked -- verify-stage --stage M3 --plan-version 1.0 --installer --ui-smoke` | Pre-release or packaging/install/update/signing changes: fetches pinned NSIS `3.13` via `python -B scripts/fetch_nsis.py`, audits static CRT PE imports, runs isolated test-identity install/upgrade/uninstall rehearsals, and runs hidden-window `--ui-smoke` |
| `python -B scripts/deps.py --audit` | Dependency upgrades and weekly read-only `Release Build Check`: queries OSV (RustSec) against `Cargo.lock` and checks expiry dates in `scripts/deps-exceptions.json` ([D-44 (zh-CN)](docs/decisions/confirmed-decisions.md#d-44) daily checks with no release cooldown) |
| `python -B scripts/generate_icon.py --check` | Brand icon changes: verifies `icon.svg`, `icon-dev.svg`, `icon.ico`, and `icon-dev.ico` match deterministic generator output byte for byte |

### Verified Active Stack

All production and build dependencies are locked in root `Cargo.toml` / `Cargo.lock` (15-license permissive allowlist enforced by `scripts/collect_third_party_licenses.py` and `scripts/deps.py --audit`):

| Layer | Locked Components |
| --- | --- |
| **Toolchain & Language** | Rust `1.100.0` (`rust-toolchain.toml`, `edition = "2021"`), `+crt-static` static linking |
| **Native UI & System Integration** | `longbridge/nsh`, `longbridge/nsh-longbridge`, `windows-sys 0.61.2`, `winresource 0.1` |
| **Networking, Crypto & Archive** | `tokio 1.54.1`, `reqwest 0.13.5`, `ed25519-dalek 3.0`, `sha2 0.11`, `zip =9.9.0` |
| **Installer & Governance Scripts** | NSIS `3.13` (SHA-256 verified fetch), Python `3.12+` stdlib gates and workflow contract tests |

## Documentation

| | |
| :-- | :-- |
| **[Quick Start Guide (zh-CN)](docs/guides/quick-start.md)** | Windows toolchain setup, isolated source runs, OKX K-line download & chart walkthrough, NSIS `3.13` packaging, and backup recovery |
| **[CLI & Packaging Reference (zh-CN)](docs/reference/cli-and-packaging.md)** | `delta` flags, `delta-cli kline` and packaging subcommands, `DELTA_*` env vars, DPAPI, and named-pipe IPC contracts |
| **[Docs Index (zh-CN)](docs/README.md)** | Two-tier repository documentation map separating user/ops guides from architecture & developer specs |
| **[ADR-0004 & System Architecture (zh-CN)](docs/decisions/0004-nsh-clean-shell.md)** | Pure-Rust NSH architecture decision, [System Architecture (zh-CN)](docs/design/system-architecture.md), and single-source [Repo Map (zh-CN)](docs/dev-rules/repo-map.md) |
| **[Requirements, Roadmap & Traceability (zh-CN)](docs/requirements/product-requirements.md)** | 65 FR/NFR items, [Delivery Plan & AC-01–AC-33 (zh-CN)](docs/engineering/delivery-plan.md), and [traceability.json (zh-CN)](docs/delivery/traceability.json) |
| **[Developer & Agent Entry (zh-CN)](AGENTS.md)** | [Project Baseline (zh-CN)](docs/project-baseline.md), [Quality Gates (zh-CN)](docs/dev-rules/quality-gates.md), [Review Rubric](REVIEW.md), and [Lessons](LESSONS.md) |

<details>
<summary><b>Expand: Target Business Rebuild Design Drafts (<code>draft</code>, not yet landed on <code>main</code>)</b></summary>
<br>

- [Data Model Design (zh-CN)](docs/design/data-model.md) — Target ledger, market snapshot, and immutable event storage model
- [Financial Engine & Simulation Rules (zh-CN)](docs/design/financial-engine.md) — FIFO cost basis, decimal precision, multi-currency, and historical visibility-cutoff rules
- [Unified Capabilities & Integration Contracts (zh-CN)](docs/design/integration-contracts.md) — Shared capability envelope contract for NSH desktop, CLI, and read-only AI
- [AI Design (zh-CN)](docs/design/ai-design.md) & [Rust Model Client (zh-CN)](docs/design/rust-model-client.md) — Dual-protocol SSE client, frozen scope, and read-only tool allowlist

</details>

## Data, Security & Privacy

| Identity / Channel | Install Directory | Application Data Root | Isolation & Boundary Notes |
| --- | --- | --- | --- |
| **Release (`delta`)** | `%LOCALAPPDATA%\Programs\delta` | `%LOCALAPPDATA%\delta` | Dedicated mutex, named pipe, DPAPI channel entropy, `market_data/`, and exclusive `delta.lock` |
| **Dev (`delta-dev`)** | `%LOCALAPPDATA%\Programs\delta-dev` | `%LOCALAPPDATA%\delta-dev` | Coexists side by side with release without sharing data; never checks online updates |
| **Source / Test Identities** | Uninstalled or temporary rehearsal dir | `.local/` or isolated temp dir | Source builds and `delta-test` / `delta-dev-test` never touch real channel data |

- **Zero-Plaintext Credentials (D-32 Win32 DPAPI)**: Credential files are encrypted via `CryptProtectData` (`CRYPTPROTECT_UI_FORBIDDEN`) bound to channel and slot entropy; sensitive heap buffers are zeroized (`compiler_fence(SeqCst)`), and logs/terminal output sanitize secrets and escape C0/C1 control characters.
- **Signed Updates & Symlink-Safe Backups ([D-41 (zh-CN)](docs/decisions/confirmed-decisions.md#d-41))**: Before installing an update, DELTA creates a SHA-256 file-level snapshot backup of the data directory that **explicitly excludes `credentials/`** and validates every path component against symlink/junction escapes; backup failure aborts the update, and uninstall removes only program binaries while preserving user data and backups.
- **Security Reporting**: Report credential, update-signing, or isolation issues privately via [`SECURITY.md`](SECURITY.md).

## Contributing & License

- Use **GitHub Discussions** for questions and feature ideas; collaborators follow [`CONTRIBUTING.md`](CONTRIBUTING.md) (Conventional Commits, DCO `Signed-off-by`, local `quick_gate.py`) and [`REVIEW.md`](REVIEW.md).
- A read-only `Release Build Check` runs every Monday on `main` (idle weeks with no new commits run only lightweight docs, script tests, and OSV vulnerability audits; never creates public GitHub Releases or tags automatically).
- Own source code and documentation are licensed under **[MIT](LICENSE)**; third-party dependency licenses and attributions live in [`THIRD-PARTY-NOTICES.txt`](THIRD-PARTY-NOTICES.txt). The code license grants no market-data redistribution rights; see [Technology Selection (zh-CN)](docs/engineering/technology-selection.md).

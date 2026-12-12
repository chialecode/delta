# 测试夹具来源与可复现说明（Fixtures Provenance）

更新：2026-12-08。按 [D-43](../../docs/decisions/confirmed-decisions.md#d-43)（Issue [#64](https://github.com/chialecode/delta/issues/64)）剥离前期 M1/M2/M4/M5 业务代码与测试夹具后，本目录当前仅保留 `tests/fixtures/release/v0.1.1/` 公开签名回归夹具。前期业务夹具（`calendar/`、`market_data/`、`statements/`、`libraries/`）已移出当前工作树，完整历史版本归档于 Git 提交 `ecdb9a2217e3f8cfb675ebd2933727a19271242a`。

本目录不含任何个人真实账户、私钥或私人样本。

## 1. 历史发布签名回归夹具（`tests/fixtures/release/v0.1.1/`）

| 文件 | 来源与边界 | 用途 |
| --- | --- | --- |
| `release/v0.1.1/latest.json`、`release/v0.1.1/delta-setup-0.1.1-x64.exe.sig` | 保留自早期公开构建 `v0.1.1` 的发布清单与 Ed25519 分离签名（对应历史 GitHub Release 与标签已按 [D-41](../../docs/decisions/confirmed-decisions.md#d-41) 移除；清单中安装包 `sha256` 以 `5e632cea` 开头）。只含公开清单与签名，不含私钥 | `delta-app/src/update.rs` 单元测试 `published_v0_1_1_manifest_signature_still_verifies`：在升级加密/哈希依赖（如 `ed25519-dalek`、`sha2`）后离线验证内置公钥仍能正确校验证明既有签名格式 |

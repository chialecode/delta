# DELTA 数据模型设计

> [!NOTE]
> **D-43 重建基线**：本文保留为后续业务重建的目标设计草案，当前干净 NSH 外壳尚未实现其中业务模块（见 [D-43](../decisions/confirmed-decisions.md#d-43) 与 [ADR-0004](../decisions/0004-nsh-clean-shell.md)）。

版本 0.8 · 2026-11-15 · 本文为完整产品逻辑模型；M1–M5 实际持久化子集见第 8 节与第 11 节，不能由目标表推定 M6 策略实验功能已存在。AI 会话所有权见 [上下文状态](context-state-management.md)。

## 1. 通用规则

- 内部实体使用稳定 UUID；展示代码不作为主键。`AAPL` 之类符号需要交易场所和有效期映射。
- 时间统一持久化为 UTC 时间戳，并保存来源时区、交易日期和原始精度。区间约定为 `[start, end)`。
- 金额、价格、数量、费率采用有明确精度的十进制值。SQLite 中保存规范化十进制 TEXT，金融聚合在 Rust Decimal 中执行，禁止依赖 SQLite 隐式 REAL 转换求和。排序和过滤使用受控解析或验证后的辅助索引。
- Rust Decimal 的范围有限；标的精度和数值超出支持范围时拒绝并给出原因，不能静默截断。任意链上代币精度不作为首版承诺。
- 所有派生数据带计算版本与源修订号；所有外部数据带来源、获取时间和质量状态。
- 账户拥有的资产/币种与可交易合约分开建模：USD、USDT、USDC 独立；BTC 资产与某交易所 BTC/USDT 交易对独立。

## 2. 实体关系

```mermaid
erDiagram
    ACCOUNT ||--o{ ECONOMIC_EVENT : records
    IMPORT_BATCH ||--o{ IMPORT_ROW : contains
    IMPORT_ROW }o--o| ECONOMIC_EVENT : produces
    ECONOMIC_EVENT ||--o{ POSTING : posts
    ECONOMIC_EVENT ||--o{ FILL : includes
    FILL ||--o{ FILL_FEE : charges
    INSTRUMENT ||--o{ FILL : trades
    INSTRUMENT ||--o{ BAR : quotes
    TRADE_PLAN ||--o{ PLAN_FILL_LINK : groups
    FILL ||--o{ PLAN_FILL_LINK : belongs
    JOURNAL_ENTRY ||--o{ JOURNAL_LINK : references
    JOURNAL_ENTRY ||--o{ CHART_CONTEXT : anchors
    STRATEGY_VERSION ||--o{ EXPERIMENT_RUN : executes
    DATASET_VERSION ||--o{ EXPERIMENT_RUN : supplies
    TRAINING_SESSION ||--o{ SIM_ORDER : receives
    ANALYSIS_REPORT ||--o{ EVIDENCE_REF : cites
```

图为核心关联示意；复杂关系和约束以以下表为准。

## 3. 账户、资产与范围

| 实体 | 关键字段 | 约束与含义 |
| --- | --- | --- |
| library | id, schema_version, book_currency, created_at | 记账本位币建立后固定；报表币种另设 |
| account | id, name, type, provider, external_ref, status | 真实账户实体；账户号展示脱敏 |
| portfolio / portfolio_member | id, name / portfolio_id, account_id, valid_from, valid_to | 组合内成员唯一；历史成员范围可版本化 |
| asset | id, kind, symbol, network, contract_address, precision | 法币、股票权益、加密资产等稳定身份 |
| instrument | id, kind, venue, base_asset_id, quote_asset_id, lot_size, tick_size, multiplier | 可交易标的；现货 multiplier=1 |
| instrument_alias | provider, external_symbol, instrument_id, valid_from, valid_to | 保留更名和来源映射，不按符号直接合并 |
| manual_valuation | asset_or_liability_id, account_id, value, currency, as_of, method | 其他资产和负债估值；负债符号统一处理 |
| provider_connection | id, provider, credential_ref, capabilities, status | 不保存明文秘密 |

报告必须保存账户成员快照，避免后来修改组合成员改变旧报告含义。负债在领域模型中有明确类型，禁止用户通过随意填写负资产来规避校验。

## 4. 导入与同步

| 实体 | 关键字段 | 约束与含义 |
| --- | --- | --- |
| import_batch | id, account_id, source, file_hash, mapping_version, status, counts, created_at | 同账户同文件默认幂等；重新映射走显式修订流程 |
| import_row | id, batch_id, row_no, raw_payload, normalized_payload, validation_state, event_id | 保留错误/排除原因；原始内容仅本地存储 |
| source_record | provider, account_id, record_type, external_id, revision, payload_hash | 有来源 ID 时以来源业务主键和修订号去重 |
| sync_checkpoint | provider, resource_kind, resource_key, connection_id?, cursor, last_committed_at, calendar_version? | 唯一键 `(provider, resource_kind, resource_key)`；行情 `resource_key` = instrument_id + timeframe + adjustment，汇率为货币对，账户资源为 connection_id + 资源类型；与该页记录在同一事务提交 |
| balance_snapshot | account_id, asset_id, quantity, as_of, source | 对账用，不能覆盖账本 |
| reconciliation_issue | account_id, as_of, expected, observed, reason, resolution_event_id | 未解决差异对报告质量可见 |

无可靠来源 ID 时，同文件按文件哈希与行号识别。同一时间、数量、价格的两笔真实成交可能都有效，因此跨文件内容指纹只生成疑似重复，不自动丢弃；确认后的映射决定去重。

连接器同时返回成交、资金流水和费用时，需按经济事件关联，防止同一笔交易的扣款被再次当作独立买入或出金。

## 5. 账本与成交

采用“不可变业务事件＋平衡分录＋可重建投影”。用户仍以买入、转账等业务操作输入。

| 实体 | 关键字段 | 约束与含义 |
| --- | --- | --- |
| economic_event | id, type, occurred_at, recorded_at, source_ref, correction_group_id, revision | 一个业务事实；时间相同按稳定序号排序 |
| journal_transaction | id, event_id, book_currency, posting_rule_version, reversal_of | 一笔平衡记账事务 |
| ledger_account | id, owner_account_id, category, asset_id | 现金、持仓成本、收入、权益、负债、清算等分类 |
| posting | transaction_id, ledger_account_id, native_asset_id, native_quantity, book_amount | book_amount 为有符号本位币金额，事务合计精确为零 |
| fill | id, event_id, instrument_id, side, quantity, price, quote_currency, occurred_at | 数量为正，方向单独表示；可有多个费用 |
| fill_fee | fill_id, amount, currency, category, source_ref | 币种必须明确；可以含返佣，符号和类型显式规定 |
| transfer_group | id, outbound_event_id, inbound_event_id, principal_quantity, fee_event_id, state | principal 与费用分开；未配对进入待核对 |
| cost_lot / lot_allocation | source_fill_id, remaining_quantity, remaining_cost / sell_fill_id, lot_id, quantity, cost | 派生，按指定成本算法版本重建 |
| holding_projection | account_id, asset_id, quantity, carrying_cost, ledger_revision | 缓存，不是资金事实来源 |

记账平衡在同一个资料库固定的记账本位币中检查；不能把 BTC 数量与 USD 数量直接相加。原币数量也要按事件规则守恒，例如转账本金、成交数量和费用扣款。估值属于分析投影，不能用市场价格变化直接篡改历史成本分录。

本位币折算不足时事件先进入待入账区；不能用零汇率正式入账。报表币种可以改变，并引用独立的汇率集重新计算展示。多币种现金也可能产生汇兑损益，不能仅处理股票价格变化。

已入账错误使用冲销与替代事件，一次事务完成。账本投影消费冲销分录；成本批次投影消费同一 correction_group 中的有效成交修订，避免把“冲销成交”和“删除旧成交”重复应用。两种投影必须在同一修订号完成校验。

历史记录因可追溯要求不做日常物理删除；用户删除资料库或明确执行数据删除流程属于单独操作，覆盖原始导入和附件的引用处理。

## 6. 行情、日历与数据版本

| 实体 | 关键字段 | 约束与含义 |
| --- | --- | --- |
| bar | instrument_id, timeframe, session, session_date, open_at, close_at, OHLCV, source, adjustment, is_final, valid_from_version, valid_to_version | `adjustment` 为 `raw` / `split_adjusted` / `total_return_adjusted`，规范存储与估值输入为 `raw`，复权序列由公司行动因子派生；修订保留旧行并以有效版本区间区分，`dataset_version` 不复制行情行；`session_date` 按交易所本地日期归属 |
| corporate_action | instrument_id, action_type, ex_date, pay_date, ratio_or_amount, announced_at, source, factor_version | 记录时间与生效时间分开；供应商按后续拆股调整过的分红金额须还原后保存 |
| fx_rate | base_currency, quote_currency, rate, effective_at, observed_at, source, quality, dataset_version | 明确方向：1 base 等于 rate quote；稳定币对与法币对同表但资产独立；非发布日使用规则见金融规则 |
| calendar_session | venue, session_date, timezone, open_at, close_at, kind, version | 假期、半日市、夏令时；不把 weekday 当完整日历；超出快照覆盖范围为 `calendar_unknown` |
| dataset_version | id, manifest_hash, source, terms_class, acquired_at, coverage, quality, temporal_quality | manifest 指向不可变内容；记录来源条款类别与是否支持历史可得性 |
| dataset_partition | version_id, instrument_range, time_range, location_kind, location, checksum | M1 `location_kind` 仅 `sqlite`；Parquet 等经 OSS-10 接入时不改上层查询 |
| coverage_gap | dataset_version, instrument_id, range, gap_kind, resolution | 区分休市、无成交、供应商缺失、日历未覆盖和未知 |
| data_quality_issue | dataset_version, instrument_id, session_date, kind, sources, detail | `price_mismatch`、`missing_corporate_action`、`data_revision` 等多源核验与修订诊断；与账户 `reconciliation_issue` 分开 |

`effective_at` 表示事实对应时刻，`observed_at/acquired_at` 表示取得时刻。历史下载不必然包含真实历史发布时间；没有可得性证据时，标为重建历史数据，不能宣称严格的 point-in-time 数据集。

时点股票池使用 instrument membership 有效区间；只有今天的股票池时保存当次成员列表与偏差说明。旧实验依赖的数据版本不得被后台修订覆盖。

## 7. 笔记、计划与图表

| 实体 | 关键字段 | 约束与含义 |
| --- | --- | --- |
| trade_plan | id, thesis, entry_rule, invalidation, risk_budget, created_at | 可关联真实或模拟上下文，但明确所属空间 |
| journal_entry / journal_revision | id, title, current_revision / body, structured_fields, saved_at | 自动保存与版本；保留交易前内容用于比较 |
| journal_link | journal_id, target_type, target_id, relation | 目标类型白名单并校验存在性；账户 owner 与 `review_date` 范围锚点和业务关联分别记录；删除用 tombstone 提示 |
| plan_fill_link | plan_id, fill_id, allocated_quantity | 同一成交拆到多个计划时分配总量不超过成交量 |
| chart_context | id, instrument_id, timeframe, visible_range, anchor_at, adjustment, indicators, drawing_refs, dataset_version | 可恢复；版本可选固定或 latest |
| attachment | id, hash, mime_type, size, relative_path | 内容寻址/去重；受资料库目录边界约束 |
| tag / journal_tag | id, name / journal_id, tag_id | 自动建议与用户确认标签区分 |

结构化 JSON 字段需有 schema_version，不把全部账本和查询关键字段塞入不受约束的 JSON。

M2 新笔记首次 scoped 保存时，在同一 savepoint 写入账户 owner 与 `target_type=review_date`、`target_id=as_of_date`、`relation=scope` 链接。复盘日期用于历史分析期间，实际 `saved_at` 继续记录知识写入时间；训练的 `visible_until` 同时检查两者，禁止后来写的历史复盘进入过去上下文。旧无期间锚点笔记按保存日期限制。查询对每项账户、成交、图表锚点和日期链接执行范围检查，不能因为一项合法关联就放行其他越界关联。

## 8. 训练、策略与实验

| 实体 | 关键字段 | 约束与含义 |
| --- | --- | --- |
| fee_profile_version | id, profile_key, version_num, market_category, venue, notional_rate, per_unit_fee, fixed_fee_per_order, min/max_fee_per_order, fee_currency_mode, rounding_mode/scale, charging_tier, slippage_mode/value, half_spread_bps, is_builtin, is_scenario_assumption, official_source_url/retrieved_at | **M4 已建立（Schema 5）**：内置或已被 `simulation_run` 引用的版本由 SQLite 触发器禁止更新/删除；非场景假设内置预设强制非空官方来源与日期 |
| simulation_run | run_id, kind, seed, dataset_version, engine_version, fee_profile_version_id, quote_currency, initial_cash, status, parent_run_id, latest_seq, latest_state_hash | **M4 已建立（Schema 5）**：`kind` 为 `training`/`backtest`，状态 `preparing`/`active`/`paused`/`finished`/`damaged`；重试新建运行并经 `parent_run_id` 关联原运行 |
| training_session | run_id, hidden_mode, market_category, display_symbol, real_instrument_id, candidate_pool_hash, redraw_count, warmup/history/train/reveal_at, visible_until, current_step_index, total_steps, revealed | **M4 已建立（Schema 5）**：触发器禁止启动后重抽、禁止回放时钟或步数倒退、禁止在 `finished` 前将 `revealed` 置 1 |
| sim_order | run_id, order_id, instrument_id, order_seq, order_type, side, tif, qty, limit_price, stop_price, parent_group_id, group_role, status, reject_code, cancel_reason, submitted_at, eligible_at, payload_json | **M4 已建立（Schema 5）**：主键 `(run_id, order_id)`，`(run_id, order_seq)` 唯一；与真实账本隔离 |
| sim_fill | run_id, fill_id, order_id, instrument_id, bar_close_at, side, qty, raw_price, fill_price, fee_amount, fee_currency, ambiguous, payload_json | **M4 已建立（Schema 5）**：永不写入真实 `fill` 表，不影响 `ledger_revision` |
| simulation_event | run_id, seq, event_kind, command_json, events_json, visible_until, state_hash, created_at | **M4 已建立（Schema 5）**：有序命令与引擎事件日志，每步单 savepoint 原子写入（`commit_simulation_step_atomic`） |
| sim_checkpoint | run_id, seq, reason, state_json, state_hash, created_at | **M4 已建立（Schema 5）**：`reason` 取 `initial`/`periodic_20`/`pause`/`finish`；恢复时重放其后命令并校验 `state_hash`，不一致标 `damaged` |
| training_note | note_id, run_id, bar_index, visible_until, rationale, emotion_tag, linked_order_id, archived_journal_note_id | **M4 已建立（Schema 5）**：训练中有无委托均可记录；结束后可归档至真实日志并标注“来自模拟训练” |
| training_session（M5 新增列） | timeframe (`1d`/`4h`/`1h`), practice_account_id, fill_rule_version | **M5 已建立（Schema 6）**：级别在开始后冻结（触发器）；`practice_account_id` 为空表示 M4 独立资金运行；`fill_rule_version` 随运行冻结（新运行 `m5-sim-2`，旧运行保持 `m4-sim-1`）。`simulation_run.status` 增加 `abandoned`（放弃也结算，不可恢复，可揭示） |
| practice_account | id (`PRACTICE:<币种>`), quote_currency (唯一), name, created_at | **M5 已建立（Schema 6）**：每个计价币种（`USD`、`USDT`）一个跨局练习账户，首次使用时以 100,000 初始入金创建 |
| practice_account_entry | (account_id, seq), kind (`deposit`/`withdrawal`/`run_allocation`/`run_settlement`/`delete_reversal`), amount, run_id, note | **M5 已建立（Schema 6）**：只追加（触发器禁止改删），余额＝分录之和；开局划出、结束/放弃按期末权益结算、删除已结束运行只追加冲销分录；同一账户同时只有一局未结束运行；取出不得超过可用余额 |
| training_drawing | (run_id, drawing_id), kind (`ray`/`horizontal`/`segment`), anchors_json（K 线序号＋价格）, color, line_style, deleted | **M5 已建立（Schema 6）**：画线随运行保存；锚点只用 K 线序号与价格，不保存真实日期，隐藏模式不泄露日期 |
| strategy / strategy_version | id, name / source_or_ir, params_schema, code_hash, runtime_lock | **M6 目标**：已运行版本不可覆盖 |
| experiment_run | run_id, strategy_version_id, universe_snapshot, parameters, benchmark, split_ranges | **M6 目标**：输入完整快照；支持取消/失败状态 |

实验 manifest 至少包括：策略哈希、参数、数据哈希、股票池、日历、复权、指标实现/预热、费用、撮合版本、随机种子、`Cargo.lock` 摘要、基准和运行时版本。

## 9. 分析、AI 与证据

| 实体 | 关键字段 | 约束与含义 |
| --- | --- | --- |
| analysis_result | id, scope_snapshot, metric, value, quality, inputs_hash, calculation_version | 可被 UI 与 AI 共用 |
| ai_session | id, library_id, schema_version, active_checkpoint_id, status | Rust/SQLite 拥有会话；UI 不维护第二套可编辑转录 |
| ai_message | id, session_id, run_id, turn_id, sequence, kind, payload, status, connection_ref | 消息/协议必要项有类型和来源；partial 不代表已完成 |
| ai_tool_call | id, run_id, call_id, args_hash, tool_name, result_ref, status | run/call_id 唯一；异参数重复拒绝，调用/回执成组 |
| ai_checkpoint | id, session_id, source_range, source_hash, summary, model_ref, template_version, context_version | 压缩成功事务切换入口；保留原始记录，失败保留旧入口 |
| ai_run | id, session_id, generation, scope_snapshot, tool_schema_hash, model_ref, budget, state, checkpoint_ref | 恢复/重试与晚到事件按代次隔离；状态正本见上下文设计 |
| analysis_snapshot | id, source_revisions, manifest_hash, data_refs, created_at | 支持恢复的不可变只读输入；不能以 latest 冒充旧修订 |
| analysis_report | id, report_type, scope, model_ref, prompt_version, status, created_at | 包含来源修订号；模型文本与计算结果分开 |
| evidence_ref | report_id, target_type, target_id, revision, sample_count | 引用固定版本；更正后提示旧证据 |
| ai_tool_run | report_id, tool_name, validated_args, result_ref, duration, status | 默认保留必要审计信息；敏感原文按设置保留 |
| model_connection | id, provider, endpoint, model_name, capabilities, credential_ref | 不把所有供应商看成同一协议能力 |

用户看到的引用由应用分配与解析，模型不能凭空制造有效交易链接。AI 报告不是财务事实表，不反向污染统计数据。

## 10. 事务、索引和迁移

导入提交在一个事务内写入事件、分录、来源映射和修订号。大量文件先在 staging 中解析，最终分批提交需明确批次边界和完成状态；失败重试依靠幂等键。

索引至少覆盖账户＋事件时间、标的＋时间、来源业务主键、行情复合键、笔记全文和任务状态。全文搜索先采用 SQLite FTS5，并验证中文检索；必要时加适当分词或关键词索引，不先部署搜索服务。

数据库迁移采用有序版本脚本，应用校验 schema_version；迁移失败还原新资料库，旧库保持可恢复。业务规则变化增加计算/分录版本并重建派生数据，不只修改旧缓存数值。

## 11. M1–M5 实际持久化契约

当前 SQLite schema 为 6（M5：从 schema 5 升级前先由 SQLite Backup API 自动生成 `before-schema-5-*` 一致性备份，新增列、`simulation_run` 状态约束重写、3 张新表与索引在同一 savepoint 内执行，故障注入自动回滚不留半写库，旧 `m4-sim-1` 运行重放哈希不变；schema 4 → 5 同理生成 `before-schema-4-*`；旧版读取器与 `schema > 6` 明确拒绝），规范化 Decimal 存 TEXT。`library.id` 独立生成，不再共用 `LIB-DEFAULT`。M1–M4 提供账本、账户与统计组合（嵌套防环去重）、手工资产/负债估值、日线、FX、公司行动、自选组、交易计划、图表上下文、Markdown 笔记修订/附件/FTS5 `trigram` 索引、AI 会话与单事务压缩检查点、质量诊断与报告，以及第 8 节的 8 张 K 线训练模拟表与 M5 的练习账户、练习账户分录与训练画线 3 张表；策略实验（M6）仍属后续目标。

| 实体 | 当前关键字段 / 不变量 |
| --- | --- |
| event_book_fx | `(event_id,currency)` 主键，`rate/source_date/dataset_version`；固定事件记账采用的汇率，市场 FX 后续修订不改变已提交成本 |
| journal_transaction / posting | journal 带 `ledger_revision`、`posting_rule_version=v3` 与 `reversal_of`；旧修订和冲销分录保留，批次/持仓为可重建派生值 |
| source_record | 可靠源 ID 绑定 provider/account/业务分类和内容；买卖统一 trade、现金充提统一 cash_movement、换汇统一 cash_exchange，源内容变化需显式更正 |
| dataset_publication | 只有完整事务成功后封存版本；发布后不接受该版本的 bar/FX/action mutation；未知版本拒绝；manifest 哈希覆盖实际数据和元数据 |
| analysis_report | scope 保存账户快照、as-of/cutoff、记账及报表币种、FIFO、费用口径、估值源、`m1-ledger-3` / `m2-ledger-1`；身份包含 scope，事件更正使旧报告标为 stale 并提供重算入口 |
| portfolio_group_link / manual_valuation | 统计组合支持嵌套子组合并在解析时防环去重；手工估值记录 `as_of` 与 `method` |
| note / note_revision / note_link / attachment / note_fts | 笔记修订只追加、保存校验期望修订，失败不提交部分链接；owner 与 `review_date` 定义账户/期间范围；附件存于 `attachments/` 并校验 SHA-256 与磁盘存在性；FTS5 `trigram`（3 字及以上）与有界 `LIKE` 回退（1～2 字），候选 10,000/返回 100 上限以 Partial 提示 |
| model_connection / ai_session / ai_run / ai_message / ai_tool_call / ai_checkpoint | 凭据引用（`credential://`，DPAPI 加密文件，D-32）绑定通道，account 由 `(library.id, connection.id)` 哈希派生；`ai_tool_call` 按 `(run_id, call_id)` 唯一幂等；run 保存完整连接指纹；会话压缩在单事务内写入 `ai_checkpoint` 并切换 `active_checkpoint_id`，故障自动回滚保留上一有效检查点 |
| provider_connection / dataset_version | 实际端点、capabilities 和 source/terms_class；条款取 public_open / official_free_personal / unofficial_personal；限额为 0 表示尚无确定每分钟配额，不表示无限量 |
| bar（M5 多级别） | 日线行 ID 保持 `session_date` 键；`4h`/`1h` 行 ID 与质量问题键使用 UTC 开盘时刻（`%Y-%m-%dT%H:%MZ`）。索引 `idx_bar_training_port (instrument_id, timeframe, adjustment, open_at)` 支撑训练端口按窗口范围扫描；训练查询在精确 `strftime` 谓词前加等价的 `open_at` 区间预过滤，结果行集不变（`M5-K02`） |
| Schema 5/6 模拟与训练表（8＋3 张） | `SCHEMA_5_TABLES` 与 `SCHEMA_6_TABLES` 全量纳入 `LibraryManifest::table_row_counts` 一致性备份/恢复核验与开放导出（`simulation/simulation_bundle.json`＋各表 `simulation/*.csv`，含练习账户与分录）；`preview_delete_training_run` / `delete_training_run` 在单事务内按 `run_id` 预览并级联清理，真实账本 `ledger_revision` 全程不变 |

资金/持仓在途投影保存两端账户、原始 lot 日期与成本。整库 scope 由实际事件账户和登记 active 账户组成；外部目的地不自动加入。未知历史成本贯穿处置，损益不可用；未知成本处置的 journal 差额进入 COST_PENDING 清算项，不是已实现收益。

v1/v2 升级前创建一致性备份，未来 schema 明确拒绝；旧业务分类迁移和旧分析失效同事务。报告的历史 ledger revision 保留用于审计，当前应用查询不宣称提供任意旧 ledger revision 的重新估值接口。

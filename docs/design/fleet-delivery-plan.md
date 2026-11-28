# Fleet current delivery plan

Updated 2026-11-28 after the operator requested a TODO reorganization following the engineering review. This is the current scheduling/scope index. It does not replace historical verification reports or change product authorization, protocol contracts, timeouts, failed-run classifications, or release evidence.

## Current baseline

- Canonical development workspace: `3dv0:/mnt/data/space/ferroc/repos/ferroc`.
- Git base HEAD: `235724a51546966000d5dac656929f36935472ca`, with uncommitted changes. HEAD alone does not identify current product bytes.
- Current local frozen candidate #86:226 Rust/Cargo inputs /450 archived files, archive `2b12a2690be50040ae546c977d1ce65da4dea4c10aa340032ae7706bef5f96dc`, manifest `d13601b662df201e74d79135c3cf4d01273e33d905959a5e298514165357cad7`. Same native Rust1.100 release-profile matrices passed Linux1189/0/30 and Windows1290/0/44 (17 targets each), default1 each, docs7+99/7+103, verifier31 each. Local packages independently passed; tagCI Rust1.98/signing/publication are not run. The only v1→v2 Rust change caches canonical creation-time text in a Windows cfg(test) observer; no product behavior changed. See [the exact current report](../verification/release-current226-freeze.md).
- Previous full-regression increment: #146, 226 Rust/Cargo inputs, manifest `6d128626c5dcaa9ea77456f515381c2ee309fa4604369362996931208ded3d3d`; Linux17=1186/0/30 and an explicit MSVC compile check, per [the stdio report](../verification/fleet-history-stdio-mcp.md).
- The preceding 225-input release-profile matrix was Linux1182/0/30 and Windows1283/0/44. It is historical evidence for those bytes, not current226 Windows qualification. See [the exact report](../verification/release-current225-full-opt.md).
- Already implemented: explicit single-file transfer, bounded named-stage repeated recovery, source persistent history, authenticated target-history query, explicit history retry, GUI HTTP and stdio history actions. Specific platform/topology/size qualifications stay with their reports.

## Release boundary and order

Deliver a bounded relay-only preview first. The complete directory, QUIC/NAT, production-scale and automatic-recovery roadmap remains open; those claims are excluded from the preview until separately verified. Existing security checks and implemented features are preserved.

Current WIP is #34 preparation: #86 local frozen candidate, #78 explicit operator workflow, #24 bounded manual GUI acceptance, #89 original restricted-storage/local-failure contract and #147 shared verification tools are complete. #86 has independently recalculated native matrices, eight oracle calls, actual GNU2.17 userspace RPC validation and Windows resource/controlled startup checks;1004Linux and1044Windows closed originals were replayed across hosts. Its packages remain unsigned/local candidates, not results of tag CI. Next prepare exact commit inventory, source/credential/license audit, release notes, tag/toolchain/signing decision and rollback materials; execute commit/push/tag/signing or production replacement only with explicit authorization. Current local Rust1.100 is separate from the pinned tagCI1.98. Physical-media/powerloss/uncontrolledlatewriteback and untested schedules remain documented exclusions; no new unlimited preconditions are added to completed#89. #148/#80 retain disposal and remote cleanup, #149/#132 TLS authorization/testing, directory/QUIC/automatic recovery remain later batches.

## Reorganized tasks

Completed entries below were narrowed to already-evidenced capabilities; their former residual requirements are explicitly assigned to the remaining tasks. The original descriptions and metadata are retained in the pre-reorganization snapshot. Previously completed tasks not listed remain historical evidence with their original IDs; their old dependencies are historical provenance, not active scheduling blockers.

| Task | Scope | Status | Technical prerequisites |
|---|---|---|---|
| #78 | [已验收/限定流程] 双端本机批准、两机传输与显式交接 | completed | 无技术前置 |
| #89 | [已验收/限定矩阵] 真实容量与既有失败/取消状态 | completed | 无技术前置 |
| #149 | [决策准备] HistorySession现有TLS路由变更与回滚方案 | pending | 无技术前置 |
| #147 | [已完成/工程] 本地/tag CI共用native验证合同 | completed | 无技术前置 |
| #86 | [已验收/本地候选] 当前226双平台native及分发包门禁 | completed | #78, #89, #147已完成 |
| #34 | [交付/预览] relay-only候选的正式tag验证与授权发布 | in_progress | #86已完成；发布操作须授权 |
| #148 | [后续/运维] 本机stage处置与容量满操作流程 | pending | 无技术前置 |
| #80 | [后续/取消] 双端取消确认及安全清理竞态 | pending | #148 |
| #132 | [等待外部条件] 双主机公网TLS HistorySession验收 | pending | #149 |
| #81 | [下一批/目录] 双端远程只读扫描与可审核planId | pending | 无技术前置 |
| #82 | [下一批/目录] 审批planId并受控逐文件apply | pending | #81 |
| #83 | [下一批/目录] 空目录、mtime与精度协商 | pending | #82 |
| #24 | [已验收/人工单机] 真实目标审批与托盘/暂停/恢复/退出 | completed | 无技术前置 |
| #90 | [后续/目录规模] 十万文件网络apply与真实数据验收 | pending | #83 |
| #77 | [后续/恢复] 下一代选择、重新批准与DATA有界重连编排 | pending | #76, #78 |
| #84 | [后续/直连] 认证QUIC、候选/STUN与路由策略 | pending | 无技术前置 |
| #85 | [后续/直连] 同任务回落与NAT/代理故障矩阵 | pending | #84 |
| #91 | [休眠/待证据] Linux347 readiness历史837/1/24失败 | pending | 无技术前置 |
| #76 | [已完成/限定能力] 显式多代崩溃恢复与源端持久代次记录 | completed | 无技术前置 |
| #88 | [已验收/历史矩阵] 显式MCP及GUI跨机TLS多代恢复 | completed | 无技术前置 |
| #79 | [已实现/限定能力] 持久任务查询与认证目标历史结算对账 | completed | 无技术前置 |
| #125 | [已完成/接线] HistorySession CLI、HTTP与stdio查询及显式重试 | completed | 无技术前置 |
| #95 | [维护收口] 现役能力索引与todo执行规则 | completed | 无技术前置 |

## Next batches and blocked work

- #148 local stage/debt handling and full-capacity operating procedure precedes #80 remote cancellation/cleanup. No deletion of substitute/published objects, no automatic debt forgiveness, no spent-history clearing.
- #81→#82→#83→#90 is the directory batch. Read-only scanning can use existing native approval APIs without waiting for manual GUI acceptance. Apply must implement its own bounded batching/scope update; it need not wait for every #148 cleanup operation.
- #77 holds the residual automatic DATA recovery orchestration. Existing history-query retry is not DATA retry. #84→#85 is later QUIC/direct fallback; same-process switching need not wait for automatic cross-process recovery.
- #24 is complete for actual human idle pause/resume, tray close/show, stop/start/exit and separate TARGET approval→131073B transfer. Same-host source/target/relay were separate real processes; the GUI is the real target. Human input is independently distinguished from the still-unresolved CUA session issue. No two-host manual, source-GUI manual approval, active drain or release qualification is inferred.
- #132 waits for the #149 reviewed routing plan plus actual authorization and usable infrastructure. The 2026-11-27 [reachability report](../verification/history-tls-reachability-v1.md) is a dated observation, not perpetual connectivity. Do not keep repeating unchanged probes or add permanent services.
- #54/#66/#67 were removed from the TODO queue at the operator’s explicit request on 2026-11-28; original failures, reports and ledgers are preserved and are not reclassified. #91 remains pending/dormant, with investigation resumed only for relevant new evidence or a discriminating hypothesis.

## Execution and verification rules

1. Work on one delivery objective at a time. Before adding a subtask, prefer updating the existing bounded task; add one only for a distinct output or independent blocker.
2. Activity is not completion. Define outcome, next action, acceptance and evidence link in each task. Do not copy multi-page historical logs into parent descriptions.
3. Run risk-appropriate directed checks for edits, relevant integration checks for a feature batch, and full native/ABI/package gates for a frozen release candidate. Crypto, publication, migration, lock and cancellation changes can require broader early testing. Do not relax assertions or relabel failed runs.
4. Reuse versioned runner/schema/image-mapping code. Keep child logs separate, preserve actual exits, reject empty selections, and bind exact source/features/target/toolchain/images. Pure documentation or audit-summary changes do not launch another product full run.
5. Historical signatures/receipts remain historical. Source authenticated target-history reports can resolve historical settlement while original DATA ACK delivery remains Unknown. No further confirmation layers are required to close the basic query capability.
6. Publish nothing automatically: prepare concrete commit/tag/signing/deployment materials first, then execute only within explicit operator authorization. Keep tag-only CI and consolidate into existing infrastructure.
7. Parent task closure never grants current-source release qualification. #76/#79/#88/#125 now describe their completed bounded capabilities; future automation is #77, public history verification #132 and new candidate verification #86. Completed manual GUI #24 remains bounded by its human acceptance report.
8. Source/task scope changes update this index and the affected report once per batch. Historical ledgers, raw failures and source archives remain unchanged.

## Reorganization recovery

Controller deliverables: `E:/inter/Desktop/WIP/2026/10/25/ferroc-todos-reorganization-20261128.json` (all146 original records, later after-state and changes), `ferroc-todo-update-plan-20261128.json`, and `ferroc-engineering-review-20261128.md`.

Pinned managed backup of the complete before-state: `backup-b0461eca-5c57-4fd5-ae5a-08b2a71f049e`. No original task is permanently removed. Scope changes and removed dependency edges are recoverable from the snapshot; old completed-task edges are retained as historical metadata.

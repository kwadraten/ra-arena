# 工程师接力的离线证据

在仓库根目录运行，只读本方公开日志。可传单局目录或每个场景的根目录，支持后续沿用相同 schema 的任意批次。每局需要 summary.json、ares.tsv 和 ares.jsonl。省略 --json 输出简报和每场景最远阶段计数。--json 每行一局，包含 timeline、counts、claims 和赛果。超时仍能验证操作，单独看 outcome，不能按最远阶段判断胜败。

```powershell
$roots = Get-ChildItem runs -Directory | Where-Object Name -Match '^ares-(entry-|courier-)'
python -B sparring/rust/ares/research/human/check_relay.py $roots.FullName --json
python -B -m unittest discover -s sparring/rust/ares/research/human -p test_relay.py
```

## 核验层次

- 区分 invalid（裁判无效）、unfinished（未生成摘要）、unusable（缺失或不匹配的观测）、not_triggered（没有可核验动作）。不完整对局不要并入触发率。复用 review.parse 核对每 16 帧的 TSV 与诊断，校验摘要样本数、余额、坐标与工程师及载具数量。达到 48 条截断边界判不可核验。
- claims 仅计技能自报。invalidation_claims 只统计 lost、interrupted、abort、unconfirmed 类报告，不假设人员死亡。attempt_expired 标记超过 1600 帧仍无产权证据的目标，unconfirmed_targets 记录末帧仍在等的目标。同坐标同类型多次提交按最近一次重新计时。
- foot_attempt 表示实际提交的普通建筑 capture 尚无接力或车运关联。它无法证明全程步行，也不证明当前对象必然是敌军。排除 CA 前缀科技建筑以减少油井等干扰。意图来自 ledger.intents，不能拿技能自报补齐。
- 对 TSV 的 board-，要求附近 6 格内仅一组工程师与未具备卸车许可的载具可对应。随后每步以同类 5 格内唯一匹配续跟。320 帧内工程师数下降且车具备卸车许可才记 aboard_inferred，记录 FV 的 mode。卸车命令后 128 帧内许可消失、全局同类人数上涨且车旁 3 格出现一人、前一帧无近完工同类才记 near_unload。再于 480 帧内提交 15 格内的同类接管归 ride_attempt。仅有工程师消失、车消失或卸车许可不推断成功。相近多车、乘员替换和同类单位碰巧死亡仍有漏判或误判风险。
- capture_owned 需提交后新出现同名同格资产，并排除近 320 帧自产落地指令。nearby_drop 是资产入账前 5 格内观察到工程师且同类总数下降。barracks_owned 只针对三国兵营。post_primary_order 表示主厂指令已提交，无法直接读取主厂设置是否生效，切到其他兵营记 other_primary_order。
- door_birth 要求切主后有 produce 指令，上一帧同类步兵队列进度至少 75 且下一帧离开高进度，门口 3 格与全局同类各净增一人，排除近期卸车和附近另一个兵营。采用窄半径，可能漏记绕门出生。仅靠技能报告或远程出生不计入。
- chain_strong 用 640 帧内的门口增员作一次性名额，要求 20 格内另一个目标有后续 capture，480 帧内获得该资产、人员近处净减且 10 格内没有同时变更的其他新增资产。前线兵营此时可以已经丢失。没有跨帧真实单位 ID，因此只是强关联证据。多名同类工程师同时在场时，born 是最早仍可解释此行动的出生帧，并非确定身份。
- sell_order 后 320 帧内同一资产消失记 gone_after_sell，仍不能排除同时遭摧毁。post_lost 单独记录。defense_place 需明确提交，之后同格同型入账才有 defense_observed，near_post 要求当时仍持有距其 9 格内的接管兵营。防御存在不能证明其开火或挽救兵营。

## 已观察到的边界

普通场景已有拿兵营后仅过 16 帧就失去刚出兵的前哨，也有单局继续取得基地和电厂。人工投放载具的场景应按 intervention 分层，不能混入普通开局成功率。既有防空履带车场景出现完整交接后超时，多功能车也有卸车后提交接管却未获资产的记录。工具有意分开动作、局部成果与最终赛果。未使用真实对局作为测试夹具。

新版 ledger.runners 允许同时列出间谍和坦克，只对工程师与运输车核验数量。可选 crossings 表中载具的 move_target 记为 crossing_order，另列本帧 guards 是否有该目标、是否能卸车和是否已有工程师上车推断。near_unload 还保留车旁 6 格内已记录的步兵，小范围列表为空不证明无人，旧记录缺失为 null。技能登记、经过格与敌人消失都不能证明碾压击杀。

crossing_gap 额外要求有当帧穿越指令，此后 128 帧内持续见到同格同型步兵，直至连续两观测的对应载具位置连线经过该格，并且结束时该格步兵不在未截断的局部 guards 内。loaded_consistent 只说明上车推断存在且前后都有卸车候选。这个指标不排除步兵自己移动、被其他部队打死或丢失视野。

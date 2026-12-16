# Rust 首满回矿的固定开局对照

[手动返矿准入](UNLOAD.md)验证公开协议的边界，[回款模型](SETTLEMENT.md)给出条件时间估计。本组直接由本地裁判运行冻结的 Ares fixture 构建，验证技能能否正确接管。

**两军各一对，四局全部正常到帧限。** 交接时唯一赠车刚采到第一斗。盟军提前 32 帧得到 500，苏军提前 112 帧得到 1000。对照也到账后余额重新相等。只验证了提前回款，未验证增加产量、避免断产或提高胜率。

| 车辆 | 第一斗交接 | 交接至满载 | 首满 | 开启组执行 Enter 的 tick | 开启组清空 | 关闭组清空 | 开启组到账时余额，开 / 关 | 关闭组到账时余额，开 / 关 |
|---|---|---|---|---|---|---|---|---|
| CMIN | 2176 | 528 | 2704 | 2705 | 2768 | 2800 | 5819 / 5319 | 5782 / 5782 |
| HARV | 1968 | 1088 | 3056 | 3057 | 3504 | 3616 | 4650 / 3650 | 4178 / 4178 |

## 实验与证据

- 与 UNLOAD 的 judge-fire 同一对程序和原版 PCOFDUNE.MAP。起点 0，盟军 side 0 或苏军 side 5，另一席 side 6 起点 1 待机。初始 10000，零初兵，黑幕，种子 42，16 帧决策。裁判直接启动冻结程序，trace=none。另一席不参与判断。
- 两席的实验与对照配置固定，比较默认与 --ablate unload。程序启动参数见 [脚本](unload_handoff.py)，--prelude 只执行本席当步候选，顺序为展开、造电厂、放电厂、造矿厂、放矿厂。交接时冷启动正常策略，使用 --record-economy，无预载矿车历史。运行参数保持 balanced、asymmetric、96 节点、4 自由单位。
- 预试四局在 f2048、1888 交接，车仍为空，记录第一斗时间作为正式交接帧。Rust 的放置指令选第一个可用位置，得到 GAREFN (48,73)、NAREFN (47,73)。这与 Python live-full 人工择近落点不同，不能混用两组帧差。正式四局使用另一个输出目录。脚本不修改地图数据。
- 日志中开启组仅在首满帧有一次 miner_first_full。实发单独核验裁判 results.jsonl 的 ordersByKind 及裁判自动生成的小型指令回放。己方 owner 0 的 MegaMission Enter 在首满后下一执行 tick 恰一次，关闭组零次。前置回放逐帧一致，直到对照清空为止，除这一次 Enter 外己方命令相同。回放只用于赛后审计。
- 交付需本席 ledger.harvest 中唯一车辆满载后抵达对应矿厂的泊位并清为零，且有 miner_emptied。采样误差最多一段观察间隔。两组生产队列每步相同。生产同时扣费，故采用同帧钱包差，盟军连续 2 个样本多 500，苏军连续 7 个样本多 1000，其余样本至对照回款时差额为零。之后不再约束策略完全相同，苏军 f3649 的占领命令已出现不同的执行实体。

## 复现

脚本核对本机冻结快照 SHA256 为 26F14B31B67451FFD4AC3E70076B8B9754EB562DB124E4332EA8BC83CABDADA6。二进制和运行输出均不提交。使用新输出目录，四局依次运行。已有本地结果可直接用 --audit 复核，不重新开局。

~~~powershell
$r="sparring/rust/ares/research/rules"
python -B -m unittest discover -s $r -p test_unload_handoff.py
python -B "$r/unload_handoff.py" --out runs/unload-handoff-check
python -B "$r/unload_handoff.py" --audit --out runs/unload-handoff-check
~~~

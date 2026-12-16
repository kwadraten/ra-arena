# 原版游戏接触与控制状态

本页与 [移动和部署](MOBILITY.md) 共用原版静态索引。用法从 RA Arena 根目录执行。只读可信本机零售数据，含逐对象特征的 JSON 留在 runtime。

```powershell
python -B -m unittest discover -s sparring/rust/ares/research/rules -v
New-Item -ItemType Directory -Force runtime/ares/rules | Out-Null
python -B sparring/rust/ares/research/rules/interactions.py ini/rulesmd.ini third_party/vera20k/tools/spatial_oracle/capture_overload_update.json --records | Set-Content -Encoding utf8 runtime/ares/rules/interactions.json
```

用输入文件 SHA-256 连接 index、mobility、interactions。保持 559 个 ID，553 个有定义，另 6 个为 null。国家科技资格、是否在场、当前动作合法性仍要单独判断。下面的谓词只覆盖原版 YR 的局部分支，不包含扩展规则、自定义地图、运行时模块免疫覆盖、完整目标筛选或命令执行。

## 碾压并非单一属性

[字段读取](../../../../../third_party/vera20k/src/rules/object_type/reader.rs#L1091)对未写 Crushable 的步兵默认取真，其他类别取假。配置注释写的通用默认值不能代替真实读取路径。DeployedCrushable 默认真，部署保护要等步兵完成对应状态切换。俯卧、请求部署和已生效是不同状态。不能单凭移动区域名判断能力。

在已接触的条件下，按 [原版接触判断](../../../../../third_party/vera20k/src/sim/movement/bump_crush.rs#L598) 构造两个分支。普通分支要求目标可碾压且部署保护未生效。特殊分支要求己方 OmniCrusher、目标非建筑且无 OmniCrushResistant。两者取并集，另要求己方有 Crusher 或 OmniCrusher、不是友方对象、目标没有铁幕状态。特殊分支不成立时仍须检查普通分支。实际接触、实体高度、可达性和后续结算在此模型之外。

| 原版 ID 组合 | 未部署 | 目标部署后 | 反例意义 |
|---|---|---|---|
| HTNK / GGI | 是 | 否 | 部署改变普通分支 |
| HTNK / E1 | 是 | 是 | 部署并非统一免疫 |
| BFRT / GGI | 是 | 是 | 特殊分支与普通分支不同 |
| BFRT / BFRT | 否 | 不适用 | 特殊分支仍有例外 |

这是读取当前配置并执行局部谓词的结果，尚未用这四组完整实局逐一验证。全索引中 29 个对象标记 Crusher，1 个标记 OmniCrusher，6 个标记 OmniCrushResistant。统计包含不可生产对象，不能视为可用单位清单。

## 控制链接、归属与过载

依据 [控制器初始化](../../../../../third_party/vera20k/src/sim/capture_manager.rs#L984)，原版 YR 的普通首槽若引用 MindControl 效果，其 Damage 在此解释为链接容量。与通用 HP 结算分开。使用者自身等级变化不自动重建该管理器。

| 对象 | 原版容量参数 | 容量已满时的局部判断 |
|---|---:|---|
| YURI、PTROOP、YURIPR | 1 | 可替换旧链接，归还事件单独记账 |
| YAPSYT | 3 | 有限容量，满时拒绝 |
| MIND | 3，InfiniteMindControl | 容量门放行，仍运行过载检查 |

[对象条件](../../../../../third_party/vera20k/src/sim/capture_manager.rs#L841)还要检查同主、免疫、已装入坦克碉堡的载具、已有控制关系、触发器接管、保护状态和当前建造或出售任务。建筑 ImmuneToPsionics 缺省真，其他类型缺省假。模型返回 admit、replace、full、blocked 或 unknown_or_no_manager。admit 只说明通过管理器局部判断，不能证明当前能够下令。收益按[经济模型](ECONOMY.md)单列使用权、归还、回收和损耗。

### 过载时钟的独立对照

从 rulesmd.ini 的 [CombatDamage] 读取 OverloadCount、OverloadDamage 和 OverloadFrames。选第一个能容纳当前数量的上界，超出末项时仍用末项。初始倒计时 30 来自实现，正数时只递减，到零后的下一次管理器更新才检查。一次检查后重置为本档间隔。未模拟视觉效果、随机数和生命结算。

| 持续链接数量 | 名义 HP 事件 | 重装计数 |
|---|---:|---:|
| 0–3 | 0 | 30 |
| 4–6 | 50 | 60 |
| 7–10 | 100 | 60 |
| 11 及以上 | 500 | 60 |

例如持续 4 条链接，事件发生在第 31、92 次更新，间隔 61 次。直接按 60 次周期计算会错一拍。模型与仓库 [22 条原生轨迹](../../../../../third_party/vera20k/tools/spatial_oracle/capture_overload_update.json) 的事件序列和数值逐条一致。样本包含边界、数量变化、停用无限模式及自定义表。死亡输入来自样本，不能据此声称可独立预测死亡。管理器更新次数与外部 Bot 决策号不同。

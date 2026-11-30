# Iron：FFA 战役决策

Iron 在提供公开席位名册的 VERA 混战中，把现有宏观和微操用于一个有退出条件的主攻任务。没有名册，或只有一名对手时，继续使用原有策略路径。

| 层 | 职责 |
| --- | --- |
| `lib/state.lua`、`lib/world.lua` | 按 House 聚合本步可见对象，按位置保存建筑情报，降低过时情报的权重；禁用已战败对手的情报。不跨迷雾保存敌军对象别名，也不把第三方部队在场当作交战证据。 |
| `lib/strategy.lua` | 估算主攻目标的现有兵力与产能、己方可投入兵力和预算，提出生产需求。 |
| `lib/mission.lua` | 从可见情报选择主攻席位，保持集结、交战或撤回阶段；保护生产队列并限制非必要支出。目标被击败、局势恶化或行动停滞时结束任务或撤回，随后可重新选目标。 |
| `lib/squad.lua`、`tac/` | 负责具体编组、集火与移动。优先处理当前任务目标，但允许还击附近的第三方威胁。战略计算休眠期间，轻量路径仍可用本步合法动作撤回受重创的突击单位。 |

### 验证

```powershell
python tests/check-iron-mission.py
python tests/check-iron-ffa.py
python tests/check-iron-budget.py
dotnet run --project dotnet/Arena -c Release -- run --config examples/iron-plot-ffa-cheese.json --out runs/iron-missions-ffa --trace-bot iron
```

在复盘时用 `mission` trace 统计目标选择、集结至交战的帧数、已清除的目标据点和退出原因。将这些指标与同一地图、种子、兵种阵营和出生点的旧版本比较；单局无故障或按时限结束，并不能证明胜率提高。席位和归属字段见 [Bot API](bot-api.md#24-敌方与中立对象)。

# RA Arena 公开自测的赛后 JSON 复盘

C++ 和 WASM 自测共用同一条命令。用当前版本的 RaArena 和 ra-arena-vera 运行公开自测，在原有 `run` 参数中加 `--review`。该开关默认关闭。复盘只在本局结束、回放逐帧复算并核对结果后发布。比赛期间仍按本席视野决策，SDK、决策间隔与操作预算不变。

~~~powershell
RaArena run --config examples/cpp-vs-brutal.json --out runs/practice --review
RaArena review --run runs/practice --round 1 --stats
RaArena review --run runs/practice --round 1 --charts
RaArena review --run runs/practice --round 1 --time 00:20
RaArena review --run runs/practice --round 1 --time end --player p2 --category building
RaArena review --run runs/practice --round 1 --time 00:20 --area 40,40,80,80
RaArena review --run runs/practice --round 1 --orders --from 00:00 --to 00:20 --player p1
~~~

已有独立复盘包时，把 `--run` 指向含 `review/` 的目录。在该目录运行可省略 `--run`。每次成功查询只向标准输出写一个 JSON 对象。无需游戏资源、Viewer、图片或视频。轮次按本次自测编号选择。`p1`、`p2` 等指当前局座次，换边后会变。`MM:SS` 按回放 `hz` 换算，分钟可超过 59。

## 快照

`--time` 返回不晚于指定时刻的最近全图快照。采样点包括开局、每 10 秒和终局。`requestedFrame` 是请求帧，`frame` 是实际帧。超过终局的时间会报错，取终局用 `--time end`。

- `players` 按席位列出资金 `credits`、电力 `power`（供给、消耗）、生产队列 `production`（类别、类型、状态、进度百分比）、超武剩余逻辑帧 `superweaponFrames` 与场上对象 `objects`。队列中排队的每一件产品占一行。
- `objects` 每行是 `[类型,x,y,血量百分比,等级,类别]`。血量以 5% 为一档，等级 0、1、3 分别为新兵、老兵、精英。只列出各席在场对象，不展开运输载荷、地下单位和内部占位对象。对象没有跨快照编号，数组顺序也不表示身份。
- `resources` 每行是 `[x,y,ore或gems]`。`--area x1,y1,x2,y2` 按格筛选对象和资源，包含边界。`--category infantry|vehicle|naval|aircraft|building` 只列相应类别的对象，省略资源。`--player p2` 只返回指定席位的状态。

## 操作

`--orders --from MM:SS` 默认查询随后 10 秒，`--to MM:SS` 指定结束时间。按下单帧筛选，包含起点，不包含终点。支持 `--player` 和 `--kind`，例如 `force_attack_cell`、`force_attack_target`、`attack`、`attack_move`、`march`、`place`。每页默认 128 条，用 `--limit 1` 到 `--limit 512` 调整。下一页沿用筛选条件并传 `--offset`，值取上页 `nextOffset`，空值表示已结束。

记录包含 `issuedFrame`、`executeFrame`、`player`、从零开始的 `batchIndex`、`kind` 和 `status`。按指令需要给出 `actor`、`target`、产品或超武 `type`。对象仅描述下单时的所属席位、类型和坐标。战略移动目标经过调整时，`target.cell` 仍是请求坐标，`commandCell` 为提交给引擎的坐标。`admitted` 表示引擎已接纳，不能据此断定操作成功、单位到达或发生伤害。同帧不同席位的显示次序没有先后手含义。

只显示实际接纳的玩家指令。内置 AI 的自主行为没有对应的 Arena 下单流，`coverage` 显示 `unavailable`。连续移动保持为独立操作。当前 VR1 没有计划模式入口，不推测路径点、单位实际路线或战术意图。

## 统计

`--stats` 提供局长、结果和胜方席位。击毁、损失、生产数沿用引擎结算计数，建筑易手可计入战损，不计分类型不计入生产。`producedByType` 按类型汇总。`spent` 是引擎支出，`netInflows` 为资金相对开局的变化加支出增量，包含退款、资金转移等调整，不能当作纯采矿收入。`peakSampledUnits` 取快照中的最高在场单位数。`orders` 按接纳的 Arena 指令计数，多单位展开后逐条计入，排除等待和自动出厂。`apm` 用该数除以对局分钟数，内置 AI 不给出此值。

`--charts` 默认每 30 秒列出各席资金、净流入、支出、场上部队与建筑的基础造价之和、累计击毁和损失数量，并补终局采样。所有输出均为数据，不包含复盘结论。

## 使用范围

仅适用于公开非排名 VERA 自测。隐藏席位、可信外部程序、排名赛、混合资格评测和未验证目标场景不能启用。未完成、未通过校验或未启用复盘的旧对局没有可查询的复盘包。旧引擎回放可能把对象强攻与普通攻击合并，不能可靠恢复下单意图。
